use std::collections::{BTreeSet, HashMap, HashSet};
use std::fmt::Write;
use std::path::Path;
use std::sync::Arc;

use super::{CLASSES_DIR, ClassSource, Diagnostic, compile_unit_source, current, error_line, intern, parse, unit_path_for};
use crate::scripting::Chunk;

pub const GLOBAL_EXTENSION: &str = "global";

pub const ENGINE_GLOBALS: &[&str] = &[
    "_G",
    "_VERSION",
    "assert",
    "bit32",
    "buffer",
    "collectgarbage",
    "coroutine",
    "debug",
    "error",
    "gcinfo",
    "getfenv",
    "getmetatable",
    "integer",
    "ipairs",
    "loadstring",
    "math",
    "newproxy",
    "next",
    "os",
    "pairs",
    "pcall",
    "print",
    "rawequal",
    "rawget",
    "rawlen",
    "rawset",
    "require",
    "select",
    "setfenv",
    "setmetatable",
    "string",
    "table",
    "tonumber",
    "tostring",
    "type",
    "typeof",
    "unpack",
    "utf8",
    "vector",
    "xpcall",
    "warn",
    "game",
    "workspace",
    "script",
    "plugin",
    "shared",
    "class",
    "trait",
    "Enum",
    "Instance",
    "task",
    "heap",
    "Alloc",
    "Dealloc",
    "DataQuery",
    "Random",
    "RaycastParams",
    "OverlapParams",
    "Vector3",
    "Vector2",
    "CFrame",
    "Color3",
    "UDim",
    "UDim2",
    "Rect",
    "Ray",
    "ColorSequence",
    "ColorSequenceKeypoint",
    "NumberSequence",
    "NumberSequenceKeypoint",
    "MemoryService",
    "Globals",
];

const BUILTIN_TYPES: &[&str] = &[
    "any", "unknown", "never", "nil", "number", "string", "boolean", "thread", "buffer", "vector", "true", "false", "keyof", "rawkeyof", "index", "rawget", "getmetatable", "setmetatable",
];

#[derive(Debug)]
pub struct CustomGlobal {
    pub name: &'static str,
    pub type_text: String,
    pub path: String,
    pub line: u32,
    pub unit_path: String,
    pub unit: Option<Chunk>,
    pub after: Vec<&'static str>,
    pub deferred: bool,
}

pub(super) struct Context {
    reserved: HashSet<String>,
    types: HashSet<String>,
}

pub(super) struct Declared<'a> {
    pub classes: &'a [String],
    pub traits: &'a [String],
    pub enums: &'a [String],
}

fn declared_names(definitions: &str) -> (HashSet<String>, HashSet<String>) {
    let mut globals = HashSet::new();
    let mut types = HashSet::new();
    let word = |text: &str| -> String { text.chars().take_while(|character| character.is_ascii_alphanumeric() || *character == '_').collect() };
    for line in definitions.lines() {
        if let Some(rest) = line.strip_prefix("declare extern type ").or_else(|| line.strip_prefix("declare class ")).or_else(|| line.strip_prefix("export type ")).or_else(|| line.strip_prefix("type ")) {
            types.insert(word(rest));
        } else if let Some(rest) = line.strip_prefix("declare function ") {
            globals.insert(word(rest));
        } else if let Some(rest) = line.strip_prefix("declare ") {
            globals.insert(word(rest));
        }
    }
    globals.remove("");
    types.remove("");
    (globals, types)
}

pub(super) fn context(declared: &Declared) -> Context {
    let (mut reserved, mut types) = declared_names(&crate::typedefs::generate_base());
    reserved.extend(ENGINE_GLOBALS.iter().map(|name| name.to_string()));
    let previous = current();
    for class in &previous.classes {
        types.remove(class.name);
        types.remove(&format!("{}Class", class.name));
    }
    for trait_ in &previous.traits {
        types.remove(trait_.name);
        types.remove(&format!("{}Trait", trait_.name));
    }
    for custom in &previous.enums {
        types.remove(&format!("Enum{}", custom.name));
        types.remove(&format!("Enum{}_INTERNAL", custom.name));
    }
    types.remove("ShadeClass");
    types.remove("ShadeTrait");
    for name in declared.classes {
        types.insert(name.clone());
        types.insert(format!("{name}Class"));
    }
    for name in declared.traits {
        types.insert(name.clone());
        types.insert(format!("{name}Trait"));
    }
    for name in declared.enums {
        types.insert(format!("Enum{name}"));
    }
    if !declared.classes.is_empty() {
        types.insert(String::from("ShadeClass"));
    }
    if !declared.traits.is_empty() {
        types.insert(String::from("ShadeTrait"));
    }
    types.extend(BUILTIN_TYPES.iter().map(|name| name.to_string()));
    Context { reserved, types }
}

#[derive(Clone, Debug, PartialEq)]
enum Token {
    Name(String),
    Ellipsis,
    Arrow,
    Symbol(char),
}

fn tokens(text: &str) -> Vec<Token> {
    let characters: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut index = 0;
    while index < characters.len() {
        let character = characters[index];
        if character.is_whitespace() {
            index += 1;
        } else if character == '"' || character == '\'' {
            index += 1;
            while index < characters.len() && characters[index] != character {
                index += if characters[index] == '\\' { 2 } else { 1 };
            }
            index += 1;
        } else if character.is_ascii_alphabetic() || character == '_' {
            let start = index;
            while index < characters.len() && (characters[index].is_ascii_alphanumeric() || characters[index] == '_') {
                index += 1;
            }
            out.push(Token::Name(characters[start..index].iter().collect()));
        } else if character == '.' && characters.get(index + 1) == Some(&'.') && characters.get(index + 2) == Some(&'.') {
            out.push(Token::Ellipsis);
            index += 3;
        } else if character == '-' && characters.get(index + 1) == Some(&'>') {
            out.push(Token::Arrow);
            index += 2;
        } else {
            out.push(Token::Symbol(character));
            index += 1;
        }
    }
    out
}

fn generic_names(tokens: &[Token], open: usize, generics: &mut HashSet<String>) -> usize {
    let mut depth = 0;
    let mut expecting = true;
    for (index, token) in tokens.iter().enumerate().skip(open) {
        match token {
            Token::Symbol('<') => {
                depth += 1;
                if depth == 1 {
                    expecting = true;
                    continue;
                }
            }
            Token::Symbol('>') => {
                depth -= 1;
                if depth == 0 {
                    return index;
                }
            }
            Token::Symbol(',') if depth == 1 => {
                expecting = true;
                continue;
            }
            Token::Name(name) if depth == 1 && expecting => {
                generics.insert(name.clone());
            }
            _ => {}
        }
        expecting = false;
    }
    tokens.len()
}

pub(super) fn unknown_types(text: &str, known: &HashSet<String>) -> Result<Vec<String>, String> {
    let tokens = tokens(text);
    let mut generics = HashSet::new();
    let mut references: Vec<String> = Vec::new();
    let mut index = 0;
    while index < tokens.len() {
        let previous = index.checked_sub(1).map(|before| &tokens[before]);
        let next = tokens.get(index + 1);
        match &tokens[index] {
            Token::Symbol('<') if !matches!(previous, Some(Token::Name(_))) => {
                index = generic_names(&tokens, index, &mut generics) + 1;
                continue;
            }
            Token::Name(name) => {
                if name == "typeof" {
                    return Err(String::from("typeof(...) can't be used in a global's type; write the type out (a table or function type, a class name or a type from types.d.luau)"));
                }
                if matches!(next, Some(Token::Symbol('.'))) {
                    let member = match tokens.get(index + 2) {
                        Some(Token::Name(member)) => member.as_str(),
                        _ => "",
                    };
                    let hint = if name == "Enum" { format!("; enum types are written Enum{member}") } else { String::new() };
                    return Err(format!("{name}.{member} is not a type name here{hint}"));
                }
                let field = matches!(next, Some(Token::Symbol(':'))) && !matches!(tokens.get(index + 2), Some(Token::Symbol(':')));
                let modifier = matches!(name.as_str(), "read" | "write") && matches!(next, Some(Token::Name(_)) | Some(Token::Symbol('[')));
                if !field && !modifier && !references.contains(name) {
                    references.push(name.clone());
                }
            }
            _ => {}
        }
        index += 1;
    }
    Ok(references.into_iter().filter(|name| !generics.contains(name) && !known.contains(name)).collect())
}

fn balanced(text: &str) -> bool {
    let mut depth = 0i32;
    let mut quote: Option<char> = None;
    let mut escaped = false;
    for character in text.chars() {
        if let Some(open) = quote {
            if escaped {
                escaped = false;
            } else if character == '\\' {
                escaped = true;
            } else if character == open {
                quote = None;
            }
            continue;
        }
        match character {
            '"' | '\'' => quote = Some(character),
            '(' | '{' | '[' => depth += 1,
            ')' | '}' | ']' => {
                depth -= 1;
                if depth < 0 {
                    return false;
                }
            }
            _ => {}
        }
    }
    depth == 0 && quote.is_none()
}

fn check_syntax(ty: &str) -> Result<(), String> {
    if !balanced(ty) {
        return Err(String::from("its brackets or quotes don't match"));
    }
    let probe = format!("type ShadeGlobalProbe = ({ty})\n");
    crate::scripting::luau_compiler().compile(probe.as_bytes()).map(|_| ()).map_err(|error| error_line(&crate::scripting::scheduler::error_message(&error)).1)
}

fn read_varint(data: &[u8], offset: &mut usize) -> Option<usize> {
    let mut result: usize = 0;
    let mut shift = 0;
    loop {
        let byte = *data.get(*offset)?;
        *offset += 1;
        result |= ((byte & 0x7f) as usize).checked_shl(shift)?;
        if byte & 0x80 == 0 {
            return Some(result);
        }
        shift += 7;
        if shift > 35 {
            return None;
        }
    }
}

pub fn string_constants(bytecode: &[u8]) -> Vec<&[u8]> {
    let mut strings = Vec::new();
    let Some(&version) = bytecode.first() else {
        return strings;
    };
    if version == 0 {
        return strings;
    }
    let mut offset = if version >= 4 { 2 } else { 1 };
    let Some(count) = read_varint(bytecode, &mut offset) else {
        return strings;
    };
    for _ in 0..count {
        let Some(length) = read_varint(bytecode, &mut offset) else {
            break;
        };
        let Some(text) = bytecode.get(offset..offset + length) else {
            break;
        };
        strings.push(text);
        offset += length;
    }
    strings
}

struct Accepted {
    decl: parse::GlobalDecl,
    source: ClassSource,
}

pub(super) fn build(sources: Vec<ClassSource>, taken: &HashMap<String, String>, context: &Context, diagnostics: &mut Vec<Diagnostic>) -> Vec<Arc<CustomGlobal>> {
    let mut accepted: Vec<Accepted> = Vec::new();
    for source in sources {
        let path = source.class_path.clone();
        let text = match &source.declaration {
            Ok(text) => text,
            Err(error) => {
                diagnostics.push(Diagnostic::error(&path, 1, format!("could not read the global: {error}")));
                continue;
            }
        };
        let decl = match parse::parse_global(text) {
            Ok(decl) => decl,
            Err(errors) => {
                diagnostics.extend(errors.into_iter().map(|error| Diagnostic::error(&path, error.line, error.message)));
                continue;
            }
        };
        let error = |message: String| Diagnostic::error(&path, decl.line, message);
        if decl.name != source.name {
            diagnostics.push(error(format!("this file declares global {}, but its name says {}; the global name must match the file name", decl.name, source.name)));
            continue;
        }
        if context.reserved.contains(&decl.name) {
            diagnostics.push(error(format!("{} is already an engine global; pick another name", decl.name)));
            continue;
        }
        if let Some(other) = taken.get(&decl.name) {
            diagnostics.push(error(format!("{} is already declared in {other}; globals, classes and traits share names (and the {}/{} folder)", decl.name, decl.name, super::UNIT_FILE)));
            continue;
        }
        if let Some(existing) = accepted.iter().find(|other| other.decl.name == decl.name) {
            diagnostics.push(error(format!("global {} is already declared in {}", decl.name, existing.source.class_path)));
            continue;
        }
        if let Err(message) = check_syntax(&decl.ty) {
            diagnostics.push(error(format!("global {}: the type doesn't parse: {message}", decl.name)));
            continue;
        }
        match unknown_types(&decl.ty, &context.types) {
            Ok(unknown) if unknown.is_empty() => {}
            Ok(unknown) => {
                let list = unknown.join(", ");
                let noun = if unknown.len() == 1 { "type" } else { "types" };
                diagnostics.push(error(format!("global {}: unknown {noun} {list}; use built-in types, class names or types from types.d.luau (an unknown type would stop types.d.luau from loading)", decl.name)));
                continue;
            }
            Err(message) => {
                diagnostics.push(error(format!("global {}: {message}", decl.name)));
                continue;
            }
        }
        accepted.push(Accepted { decl, source });
    }
    accepted.sort_by(|a, b| a.decl.name.cmp(&b.decl.name));
    let names: Vec<&str> = accepted.iter().map(|entry| entry.decl.name.as_str()).collect();
    let mut globals: Vec<CustomGlobal> = Vec::new();
    for entry in &accepted {
        if entry.source.unit.is_none() {
            diagnostics.push(Diagnostic::warning(&entry.source.class_path, entry.decl.line, format!("global {} has no {}, so it stays nil; the unit returns its value", entry.decl.name, entry.source.unit_path)));
        }
        let unit = compile_unit_source(&entry.source, diagnostics);
        let mentioned: HashSet<&[u8]> = unit.as_ref().map(|chunk| string_constants(chunk).into_iter().collect()).unwrap_or_default();
        let after = names.iter().filter(|other| **other != entry.decl.name && mentioned.contains(other.as_bytes())).map(|other| intern(other)).collect();
        globals.push(CustomGlobal {
            name: intern(&entry.decl.name),
            type_text: entry.decl.ty.clone(),
            path: entry.source.class_path.clone(),
            line: entry.decl.line,
            unit_path: entry.source.unit_path.clone(),
            unit,
            after,
            deferred: entry.decl.deferred.is_some(),
        });
    }
    order(globals, diagnostics)
}

fn order(globals: Vec<CustomGlobal>, diagnostics: &mut Vec<Diagnostic>) -> Vec<Arc<CustomGlobal>> {
    let mut pending: Vec<CustomGlobal> = globals;
    let mut ordered: Vec<Arc<CustomGlobal>> = Vec::new();
    loop {
        let placed: HashSet<&str> = ordered.iter().map(|global| global.name).collect();
        let Some(position) = pending.iter().position(|global| global.after.iter().all(|name| placed.contains(name) || !pending.iter().any(|other| other.name == *name))) else {
            break;
        };
        ordered.push(Arc::new(pending.remove(position)));
    }
    let stuck: BTreeSet<&'static str> = pending.iter().map(|global| global.name).collect();
    for global in pending {
        let waits: Vec<&str> = global.after.iter().copied().filter(|name| stuck.contains(name)).collect();
        diagnostics.push(Diagnostic::warning(
            &global.path,
            global.line,
            format!("{}'s unit mentions {} and the other way round, so they set up in name order; a unit that reads a global set up after it sees nil", global.name, waits.join(", ")),
        ));
        ordered.push(Arc::new(global));
    }
    ordered
}

pub fn global_types() -> String {
    let set = current();
    let mut out = String::new();
    for global in &set.globals {
        let _ = writeln!(out, "\ndeclare {}: {}", global.name, global.type_text);
    }
    out
}

pub fn global_names() -> Vec<&'static str> {
    current().globals.iter().map(|global| global.name).collect()
}

pub fn global_template(name: &str) -> String {
    format!("global {name}: {{\n\tStarted: number,\n\tGreet: (name: string) -> string,\n}}\n")
}

pub fn global_unit_template(name: &str) -> String {
    format!(
        "local {name} = {{}}\n\n{name}.Started = os.clock()\n\nfunction {name}.Greet(name: string): string\n\treturn `Hello, {{name}}`\nend\n\nreturn {name}\n"
    )
}

pub fn create_global_files(root: &Path, name: &str) -> Result<String, String> {
    if !parse::is_identifier(name) {
        return Err(format!("\"{name}\" is not a valid global name; use letters, digits and _, starting with a letter"));
    }
    if ENGINE_GLOBALS.contains(&name) {
        return Err(format!("{name} is already an engine global"));
    }
    if super::name_taken(root, name) {
        return Err(format!("{name} already exists"));
    }
    let path = format!("{CLASSES_DIR}/{name}.{GLOBAL_EXTENSION}");
    std::fs::create_dir_all(root.join(CLASSES_DIR).join(name)).map_err(|error| error.to_string())?;
    std::fs::write(root.join(&path), global_template(name)).map_err(|error| error.to_string())?;
    let unit = unit_path_for(&path);
    if !root.join(&unit).exists() {
        std::fs::write(root.join(&unit), global_unit_template(name)).map_err(|error| error.to_string())?;
    }
    Ok(path)
}
