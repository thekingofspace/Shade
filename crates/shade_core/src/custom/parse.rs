use std::fmt;

use crate::instance::CustomReach;

#[derive(Clone, Debug, PartialEq)]
pub struct ClassError {
    pub line: u32,
    pub message: String,
}

impl ClassError {
    pub fn new(line: u32, message: impl Into<String>) -> Self {
        Self { line, message: message.into() }
    }
}

impl fmt::Display for ClassError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.line, self.message)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TypeDecl {
    Named { name: String, optional: bool },
    Enum(String),
    Asset(Option<String>),
}

impl TypeDecl {
    pub fn text(&self) -> String {
        match self {
            Self::Named { name, optional } => format!("{name}{}", if *optional { "?" } else { "" }),
            Self::Enum(name) => format!("Enum.{name}"),
            Self::Asset(None) => String::from("AssetRef"),
            Self::Asset(Some(filter)) => format!("AssetRef<{filter}>"),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Param {
    pub name: String,
    pub ty: String,
}

impl Param {
    pub fn is_variadic(&self) -> bool {
        self.name == "..."
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct PropertyDecl {
    pub name: String,
    pub ty: TypeDecl,
    pub default: Option<String>,
    pub read_only: bool,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub line: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MethodDecl {
    pub name: String,
    pub params: Vec<Param>,
    pub returns: Option<String>,
    pub line: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct EventDecl {
    pub name: String,
    pub params: Vec<Param>,
    pub line: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServiceDecl {
    Both,
    Client,
    Server,
    Shared,
    Custom(CustomReach),
}

fn parse_service(text: &str, line: u32) -> Result<ServiceDecl, ClassError> {
    let words: Vec<&str> = text.split_whitespace().collect();
    match words.as_slice() {
        [] | ["both"] => Ok(ServiceDecl::Both),
        ["client"] => Ok(ServiceDecl::Client),
        ["server"] => Ok(ServiceDecl::Server),
        ["shared"] => Ok(ServiceDecl::Shared),
        ["custom"] | ["custom", "both"] => Ok(ServiceDecl::Custom(CustomReach::Both)),
        ["custom", "client"] => Ok(ServiceDecl::Custom(CustomReach::Client)),
        ["custom", "server"] => Ok(ServiceDecl::Custom(CustomReach::Server)),
        ["custom", ..] => Err(ClassError::new(line, format!("`service custom` takes nothing or one of client, server, both, not \"{}\"", words[1..].join(" ")))),
        _ => Err(ClassError::new(line, format!("`service` takes nothing, one of client, server, shared, both, or custom followed by an optional client, server or both, not \"{text}\""))),
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DeclKind {
    #[default]
    Class,
    Trait,
}

impl DeclKind {
    pub fn keyword(self) -> &'static str {
        match self {
            Self::Class => "class",
            Self::Trait => "trait",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RuleKind {
    Parents,
    Children,
    Descendants,
}

impl RuleKind {
    pub fn keyword(self) -> &'static str {
        match self {
            Self::Parents => "parents",
            Self::Children => "children",
            Self::Descendants => "descendants",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RuleDecl {
    pub kind: RuleKind,
    pub names: Vec<String>,
    pub line: u32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ClassDecl {
    pub kind: DeclKind,
    pub name: String,
    pub line: u32,
    pub inherits: Option<(String, u32)>,
    pub behaviour: Option<(bool, u32)>,
    pub service: Option<(ServiceDecl, u32)>,
    pub internal: Option<u32>,
    pub implements: Option<(Vec<String>, u32)>,
    pub rules: Vec<RuleDecl>,
    pub properties: Vec<PropertyDecl>,
    pub methods: Vec<MethodDecl>,
    pub events: Vec<EventDecl>,
}

impl ClassDecl {
    pub fn behaviour_allowed(&self) -> bool {
        self.behaviour.is_none_or(|(allowed, _)| allowed)
    }

    pub fn member_line(&self, name: &str) -> Option<u32> {
        self.properties
            .iter()
            .find(|property| property.name == name)
            .map(|property| property.line)
            .or_else(|| self.methods.iter().find(|method| method.name == name).map(|method| method.line))
            .or_else(|| self.events.iter().find(|event| event.name == name).map(|event| event.line))
    }
}

pub const MAX_NAME_LENGTH: usize = 64;
pub const READ_ONLY: &str = "readonly";
pub const INTERNAL: &str = "internal";

pub fn is_identifier(text: &str) -> bool {
    let mut characters = text.chars();
    characters.next().is_some_and(|first| first.is_ascii_alphabetic() || first == '_')
        && characters.all(|character| character.is_ascii_alphanumeric() || character == '_')
        && text.len() <= MAX_NAME_LENGTH
}

fn strip_comment(line: &str) -> &str {
    let mut quote: Option<char> = None;
    let mut escaped = false;
    let bytes: Vec<(usize, char)> = line.char_indices().collect();
    for (index, (offset, character)) in bytes.iter().enumerate() {
        if let Some(open) = quote {
            if escaped {
                escaped = false;
            } else if *character == '\\' {
                escaped = true;
            } else if *character == open {
                quote = None;
            }
            continue;
        }
        match character {
            '"' | '\'' | '`' => quote = Some(*character),
            '-' if bytes.get(index + 1).is_some_and(|(_, next)| *next == '-') => return &line[..*offset],
            _ => {}
        }
    }
    line
}

fn depth_change(text: &str) -> i32 {
    let mut depth = 0;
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
            '"' | '\'' | '`' => quote = Some(character),
            '(' | '{' | '[' => depth += 1,
            ')' | '}' | ']' => depth -= 1,
            _ => {}
        }
    }
    depth
}

fn statements(source: &str) -> Result<Vec<(u32, String)>, ClassError> {
    let mut out = Vec::new();
    let mut pending: Option<(u32, String, i32)> = None;
    for (index, raw) in source.lines().enumerate() {
        let number = index as u32 + 1;
        let line = strip_comment(raw).trim();
        if line.is_empty() {
            continue;
        }
        let (start, mut text, mut depth) = pending.take().unwrap_or((number, String::new(), 0));
        if !text.is_empty() {
            text.push(' ');
        }
        text.push_str(line);
        depth += depth_change(line);
        if depth < 0 {
            return Err(ClassError::new(number, "unbalanced closing bracket"));
        }
        if depth > 0 {
            pending = Some((start, text, depth));
        } else {
            out.push((start, text));
        }
    }
    if let Some((start, _, _)) = pending {
        return Err(ClassError::new(start, "this declaration never closes its brackets"));
    }
    Ok(out)
}

fn split_top_level(text: &str, separator: char) -> Vec<String> {
    let mut parts = Vec::new();
    let mut current = String::new();
    let mut depth = 0;
    let mut quote: Option<char> = None;
    for character in text.chars() {
        if let Some(open) = quote {
            current.push(character);
            if character == open {
                quote = None;
            }
            continue;
        }
        match character {
            '"' | '\'' => {
                quote = Some(character);
                current.push(character);
            }
            '(' | '{' | '[' | '<' => {
                depth += 1;
                current.push(character);
            }
            ')' | '}' | ']' | '>' => {
                depth -= 1;
                current.push(character);
            }
            _ if character == separator && depth == 0 => parts.push(std::mem::take(&mut current)),
            _ => current.push(character),
        }
    }
    parts.push(current);
    parts
}

fn find_top_level(text: &str, target: char) -> Option<usize> {
    let mut depth = 0;
    let mut quote: Option<char> = None;
    for (offset, character) in text.char_indices() {
        if let Some(open) = quote {
            if character == open {
                quote = None;
            }
            continue;
        }
        match character {
            '"' | '\'' => quote = Some(character),
            '(' | '{' | '[' | '<' => depth += 1,
            ')' | '}' | ']' | '>' => depth -= 1,
            _ if character == target && depth == 0 => return Some(offset),
            _ => {}
        }
    }
    None
}

fn matching_paren(text: &str, open: usize) -> Option<usize> {
    let mut depth = 0;
    let mut quote: Option<char> = None;
    for (offset, character) in text[open..].char_indices() {
        if let Some(opened) = quote {
            if character == opened {
                quote = None;
            }
            continue;
        }
        match character {
            '"' | '\'' => quote = Some(character),
            '(' | '{' | '[' => depth += 1,
            ')' | '}' | ']' => {
                depth -= 1;
                if depth == 0 {
                    return Some(open + offset);
                }
            }
            _ => {}
        }
    }
    None
}

fn parse_params(text: &str, line: u32, context: &str) -> Result<Vec<Param>, ClassError> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }
    let parts = split_top_level(trimmed, ',');
    let count = parts.len();
    let mut params: Vec<Param> = Vec::new();
    for (index, part) in parts.into_iter().enumerate() {
        let part = part.trim();
        if part.is_empty() {
            return Err(ClassError::new(line, format!("{context} has an empty parameter")));
        }
        let (name, ty) = match find_top_level(part, ':') {
            Some(colon) => (part[..colon].trim(), part[colon + 1..].trim()),
            None => (part, "any"),
        };
        if name == "..." {
            if index + 1 != count {
                return Err(ClassError::new(line, format!("{context}: `...` must be the last parameter")));
            }
        } else if !is_identifier(name) {
            return Err(ClassError::new(line, format!("{context}: \"{name}\" is not a valid parameter name")));
        } else if name == "self" {
            return Err(ClassError::new(line, format!("{context}: leave out `self`; methods receive it automatically")));
        }
        if ty.is_empty() {
            return Err(ClassError::new(line, format!("{context}: parameter {name} is missing its type after `:`")));
        }
        if params.iter().any(|existing| existing.name == name) {
            return Err(ClassError::new(line, format!("{context}: parameter {name} is listed twice")));
        }
        params.push(Param { name: name.to_string(), ty: ty.to_string() });
    }
    Ok(params)
}

fn split_signature<'a>(text: &'a str, line: u32, keyword: &str) -> Result<(&'a str, &'a str, &'a str), ClassError> {
    let open = text.find('(').ok_or_else(|| ClassError::new(line, format!("{keyword} declarations look like `{keyword} Name(parameter: type)`")))?;
    let close = matching_paren(text, open).ok_or_else(|| ClassError::new(line, format!("{keyword} parameters are missing a closing `)`")))?;
    Ok((text[..open].trim(), &text[open + 1..close], text[close + 1..].trim()))
}

fn check_name(name: &str, line: u32, what: &str) -> Result<(), ClassError> {
    if name.is_empty() {
        return Err(ClassError::new(line, format!("{what} is missing its name")));
    }
    if !is_identifier(name) {
        return Err(ClassError::new(line, format!("\"{name}\" is not a valid {what} name (use letters, digits and _, starting with a letter, up to {MAX_NAME_LENGTH} characters)")));
    }
    Ok(())
}

pub fn parse_type(text: &str, line: u32) -> Result<TypeDecl, ClassError> {
    let text = text.trim();
    if text.is_empty() {
        return Err(ClassError::new(line, "missing type after `:`"));
    }
    if let Some(rest) = text.strip_prefix("Enum.") {
        if !is_identifier(rest) {
            return Err(ClassError::new(line, format!("\"{text}\" is not a valid enum type")));
        }
        return Ok(TypeDecl::Enum(rest.to_string()));
    }
    let (body, optional) = match text.strip_suffix('?') {
        Some(body) => (body.trim(), true),
        None => (text, false),
    };
    if let Some(rest) = body.strip_prefix("AssetRef") {
        let rest = rest.trim();
        if rest.is_empty() {
            return Ok(TypeDecl::Asset(None));
        }
        if let Some(filter) = rest.strip_prefix('<').and_then(|rest| rest.strip_suffix('>')) {
            let filter = filter.trim();
            if is_identifier(filter) {
                return Ok(TypeDecl::Asset(Some(filter.to_string())));
            }
        }
        return Err(ClassError::new(line, format!("\"{text}\" is not a valid asset type; use AssetRef or AssetRef<Image>")));
    }
    if !is_identifier(body) {
        return Err(ClassError::new(
            line,
            format!("\"{text}\" is not a property type; use a value type (number, string, boolean, Vector3, Color3, ...), Enum.Name, AssetRef or a class name"),
        ));
    }
    Ok(TypeDecl::Named { name: body.to_string(), optional })
}

fn read_only_prefix(rest: &str) -> (bool, &str) {
    match rest.strip_prefix(READ_ONLY) {
        Some(after) if after.starts_with(char::is_whitespace) && !after.trim_start().starts_with(':') => (true, after.trim_start()),
        _ => (false, rest),
    }
}

fn find_keyword(text: &str, keyword: &str) -> Option<usize> {
    let mut depth = 0;
    let mut quote: Option<char> = None;
    let characters: Vec<(usize, char)> = text.char_indices().collect();
    for (position, (offset, character)) in characters.iter().enumerate() {
        if let Some(open) = quote {
            if *character == open {
                quote = None;
            }
            continue;
        }
        match character {
            '"' | '\'' => quote = Some(*character),
            '(' | '{' | '[' | '<' => depth += 1,
            ')' | '}' | ']' | '>' => depth -= 1,
            _ if depth == 0 && character.is_whitespace() => {
                let after = &text[offset + character.len_utf8()..];
                if let Some(rest) = after.strip_prefix(keyword)
                    && (rest.is_empty() || rest.starts_with(char::is_whitespace))
                    && characters.get(position + 1).is_some_and(|(_, next)| !next.is_whitespace())
                {
                    return Some(*offset);
                }
            }
            _ => {}
        }
    }
    None
}

type Range = (Option<f64>, Option<f64>);

fn split_range<'a>(text: &'a str, line: u32, name: &str) -> Result<(&'a str, Range), ClassError> {
    let start = [find_keyword(text, "min"), find_keyword(text, "max")].into_iter().flatten().min();
    let Some(start) = start else {
        return Ok((text, (None, None)));
    };
    let mut tokens = text[start..].split_whitespace();
    let (mut min, mut max) = (None, None);
    while let Some(keyword) = tokens.next() {
        let slot = match keyword {
            "min" => &mut min,
            "max" => &mut max,
            other => return Err(ClassError::new(line, format!("property {name}: unexpected \"{other}\" in its range; ranges look like `min 0 max 100`"))),
        };
        if slot.is_some() {
            return Err(ClassError::new(line, format!("property {name} has `{keyword}` twice")));
        }
        let value = tokens.next().ok_or_else(|| ClassError::new(line, format!("property {name}: `{keyword}` needs a number after it")))?;
        match super::literal::parse(value) {
            Ok(crate::instance::Variant::Number(number)) if !number.is_nan() => *slot = Some(number),
            _ => return Err(ClassError::new(line, format!("property {name}: `{keyword} {value}` needs a number"))),
        }
    }
    if let (Some(low), Some(high)) = (min, max)
        && low > high
    {
        return Err(ClassError::new(line, format!("property {name}: min {low} is greater than max {high}")));
    }
    Ok((text[..start].trim_end(), (min, max)))
}

fn parse_property(rest: &str, line: u32) -> Result<Result<PropertyDecl, EventDecl>, ClassError> {
    let (read_only, rest) = read_only_prefix(rest);
    let colon = find_top_level(rest, ':').ok_or_else(|| ClassError::new(line, "properties look like `property Name: type = default`"))?;
    let name = rest[..colon].trim();
    check_name(name, line, "property")?;
    let (after, (min, max)) = split_range(rest[colon + 1..].trim(), line, name)?;
    let (type_text, default) = match find_top_level(after, '=') {
        Some(equals) => (after[..equals].trim(), Some(after[equals + 1..].trim().to_string())),
        None => (after, None),
    };
    if default.as_deref() == Some("") {
        return Err(ClassError::new(line, format!("property {name} has `=` but no default value")));
    }
    if let Some(signature) = type_text.strip_prefix("signal") {
        let signature = signature.trim();
        if signature.is_empty() || signature.starts_with('(') {
            if default.is_some() {
                return Err(ClassError::new(line, format!("signal property {name} can't have a default value")));
            }
            if read_only {
                return Err(ClassError::new(line, format!("signal property {name} can't be {READ_ONLY}; signals are never assigned")));
            }
            if min.is_some() || max.is_some() {
                return Err(ClassError::new(line, format!("signal property {name} can't have a range")));
            }
            let inner = if signature.is_empty() {
                ""
            } else {
                let close = matching_paren(signature, 0).ok_or_else(|| ClassError::new(line, format!("signal {name} is missing a closing `)`")))?;
                if !signature[close + 1..].trim().is_empty() {
                    return Err(ClassError::new(line, format!("unexpected text after signal(...) in property {name}")));
                }
                &signature[1..close]
            };
            let params = parse_params(inner, line, &format!("signal {name}"))?;
            return Ok(Err(EventDecl { name: name.to_string(), params, line }));
        }
    }
    let ty = parse_type(type_text, line)?;
    Ok(Ok(PropertyDecl { name: name.to_string(), ty, default, read_only, min, max, line }))
}

fn parse_method(rest: &str, line: u32) -> Result<MethodDecl, ClassError> {
    let (name, params, tail) = split_signature(rest, line, "method")?;
    check_name(name, line, "method")?;
    let params = parse_params(params, line, &format!("method {name}"))?;
    let returns = if tail.is_empty() {
        None
    } else {
        let returns = tail.strip_prefix(':').ok_or_else(|| ClassError::new(line, format!("method {name}: expected `: ReturnType` after the parameters")))?.trim();
        if returns.is_empty() {
            return Err(ClassError::new(line, format!("method {name} is missing its return type after `:`")));
        }
        Some(returns.to_string())
    };
    Ok(MethodDecl { name: name.to_string(), params, returns, line })
}

fn parse_event(rest: &str, line: u32) -> Result<EventDecl, ClassError> {
    let rest = rest.trim();
    if is_identifier(rest) {
        return Ok(EventDecl { name: rest.to_string(), params: Vec::new(), line });
    }
    let (name, params, tail) = split_signature(rest, line, "event")?;
    check_name(name, line, "event")?;
    if !tail.is_empty() {
        return Err(ClassError::new(line, format!("event {name} can't declare a return type")));
    }
    let params = parse_params(params, line, &format!("event {name}"))?;
    Ok(EventDecl { name: name.to_string(), params, line })
}

fn parse_names(rest: &str, line: u32, what: &str) -> Result<Vec<String>, ClassError> {
    let mut names: Vec<String> = Vec::new();
    for part in rest.split(',') {
        let name = part.trim();
        if name.is_empty() {
            return Err(ClassError::new(line, format!("`{what}` has an empty name in its list")));
        }
        check_name(name, line, what)?;
        if names.iter().any(|existing| existing == name) {
            return Err(ClassError::new(line, format!("`{what}` lists {name} twice")));
        }
        names.push(name.to_string());
    }
    Ok(names)
}

fn parse_rule(kind: RuleKind, rest: &str, line: u32) -> Result<RuleDecl, ClassError> {
    let keyword = kind.keyword();
    let inner = rest
        .strip_prefix('[')
        .and_then(|inner| inner.strip_suffix(']'))
        .ok_or_else(|| ClassError::new(line, format!("`{keyword}` takes a list in brackets, like `{keyword} [Model, Folder]`")))?;
    if inner.trim().is_empty() {
        return Err(ClassError::new(line, format!("`{keyword}` needs at least one class or trait in its list")));
    }
    Ok(RuleDecl { kind, names: parse_names(inner, line, keyword)?, line })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GlobalDecl {
    pub name: String,
    pub ty: String,
    pub line: u32,
    pub deferred: Option<u32>,
}

pub const DEFERRED: &str = "deferred";

pub fn parse_global(source: &str) -> Result<GlobalDecl, Vec<ClassError>> {
    let statements = statements(source).map_err(|error| vec![error])?;
    let mut decl: Option<GlobalDecl> = None;
    let mut deferred: Option<u32> = None;
    let mut errors = Vec::new();
    for (line, text) in statements {
        let (keyword, rest) = match text.find(char::is_whitespace) {
            Some(space) => (&text[..space], text[space..].trim()),
            None => (text.as_str(), ""),
        };
        if keyword == DEFERRED {
            match (deferred, rest) {
                (Some(first), _) => errors.push(ClassError::new(line, format!("`{DEFERRED}` appears twice (first on line {first})"))),
                (None, "") => deferred = Some(line),
                (None, other) => errors.push(ClassError::new(line, format!("`{DEFERRED}` takes no value, got \"{other}\""))),
            }
            continue;
        }
        if keyword != "global" {
            errors.push(ClassError::new(line, format!("unexpected \"{keyword}\"; a .global file has `global Name: Type` and optionally `{DEFERRED}`")));
            continue;
        }
        if let Some(first) = &decl {
            errors.push(ClassError::new(line, format!("`global` appears twice (first on line {})", first.line)));
            continue;
        }
        let (name, ty) = match rest.split_once(':') {
            Some((name, ty)) => (name.trim(), ty.trim()),
            None => (rest, "any"),
        };
        if let Err(error) = check_name(name, line, "global") {
            errors.push(error);
            continue;
        }
        if ty.is_empty() {
            errors.push(ClassError::new(line, format!("global {name} is missing its type after `:`")));
            continue;
        }
        decl = Some(GlobalDecl { name: name.to_string(), ty: ty.to_string(), line, deferred: None });
    }
    match decl {
        Some(decl) if errors.is_empty() => Ok(GlobalDecl { deferred, ..decl }),
        None if errors.is_empty() => Err(vec![ClassError::new(1, "missing `global <Name>: <Type>`")]),
        _ => {
            errors.sort_by_key(|error| error.line);
            Err(errors)
        }
    }
}

pub fn parse(source: &str) -> Result<ClassDecl, Vec<ClassError>> {
    parse_as(source, DeclKind::Class)
}

pub fn parse_trait(source: &str) -> Result<ClassDecl, Vec<ClassError>> {
    parse_as(source, DeclKind::Trait)
}

fn parse_as(source: &str, kind: DeclKind) -> Result<ClassDecl, Vec<ClassError>> {
    let statements = statements(source).map_err(|error| vec![error])?;
    let mut decl = ClassDecl { kind, ..ClassDecl::default() };
    let mut errors = Vec::new();
    let mut named = false;
    let header = kind.keyword();
    for (line, text) in statements {
        let (keyword, rest) = match text.find(char::is_whitespace) {
            Some(space) => (&text[..space], text[space..].trim()),
            None => (text.as_str(), ""),
        };
        if !named && keyword != header {
            errors.push(ClassError::new(line, format!("a .{header} file starts with `{header} <Name>`")));
            named = true;
            continue;
        }
        if kind == DeclKind::Trait && matches!(keyword, "behaviour" | "behavior" | "service" | INTERNAL | "implements" | "parents" | "children" | "descendants") {
            errors.push(ClassError::new(line, format!("`{keyword}` belongs in a .class file; traits only declare members and `requires`")));
            continue;
        }
        let result: Result<(), ClassError> = match keyword {
            _ if keyword == header && named => Err(ClassError::new(line, format!("`{header}` appears twice (first on line {})", decl.line))),
            _ if keyword == header => {
                named = true;
                check_name(rest, line, header).map(|()| {
                    decl.name = rest.to_string();
                    decl.line = line;
                })
            }
            "requires" | "inherits" | "extends" if kind == DeclKind::Trait => match &decl.implements {
                Some((_, first)) => Err(ClassError::new(line, format!("`requires` appears twice (first on line {first})"))),
                None => parse_names(rest, line, "requires").map(|names| decl.implements = Some((names, line))),
            },
            "implements" => match &decl.implements {
                Some((_, first)) => Err(ClassError::new(line, format!("`implements` appears twice (first on line {first})"))),
                None => parse_names(rest, line, "implements").map(|names| decl.implements = Some((names, line))),
            },
            "parents" | "children" | "descendants" => {
                let rule = match keyword {
                    "parents" => RuleKind::Parents,
                    "children" => RuleKind::Children,
                    _ => RuleKind::Descendants,
                };
                match decl.rules.iter().find(|existing| existing.kind == rule) {
                    Some(existing) => Err(ClassError::new(line, format!("`{keyword}` appears twice (first on line {})", existing.line))),
                    None => parse_rule(rule, rest, line).map(|rule| decl.rules.push(rule)),
                }
            }
            "inherits" | "extends" => match &decl.inherits {
                Some((_, first)) => Err(ClassError::new(line, format!("`inherits` appears twice (first on line {first})"))),
                None => check_name(rest, line, "parent class").map(|()| decl.inherits = Some((rest.to_string(), line))),
            },
            "behaviour" | "behavior" => match (&decl.behaviour, rest) {
                (Some((_, first)), _) => Err(ClassError::new(line, format!("`behaviour` appears twice (first on line {first})"))),
                (None, "allowed") => {
                    decl.behaviour = Some((true, line));
                    Ok(())
                }
                (None, "denied") => {
                    decl.behaviour = Some((false, line));
                    Ok(())
                }
                (None, other) => Err(ClassError::new(line, format!("`behaviour` takes `allowed` or `denied`, not \"{other}\""))),
            },
            "service" => match (&decl.service, rest) {
                (Some((_, first)), _) => Err(ClassError::new(line, format!("`service` appears twice (first on line {first})"))),
                (None, scope) => parse_service(scope, line).map(|scope| decl.service = Some((scope, line))),
            },
            INTERNAL => match (decl.internal, rest) {
                (Some(first), _) => Err(ClassError::new(line, format!("`{INTERNAL}` appears twice (first on line {first})"))),
                (None, "") => {
                    decl.internal = Some(line);
                    Ok(())
                }
                (None, other) => Err(ClassError::new(line, format!("`{INTERNAL}` takes no value, got \"{other}\""))),
            },
            "property" => parse_property(rest, line).map(|parsed| match parsed {
                Ok(property) => decl.properties.push(property),
                Err(event) => decl.events.push(event),
            }),
            "method" => parse_method(rest, line).map(|method| decl.methods.push(method)),
            "event" | "signal" => parse_event(rest, line).map(|event| decl.events.push(event)),
            other if kind == DeclKind::Trait => Err(ClassError::new(line, format!("unknown declaration \"{other}\"; expected trait, requires, property, method or event"))),
            other => Err(ClassError::new(line, format!("unknown declaration \"{other}\"; expected class, inherits, implements, behaviour, service, internal, parents, children, descendants, property, method or event"))),
        };
        if let Err(error) = result {
            errors.push(error);
        }
    }
    if !named || decl.name.is_empty() && errors.is_empty() {
        errors.push(ClassError::new(1, format!("missing `{header} <Name>`")));
    }
    let mut seen: Vec<(&str, u32)> = Vec::new();
    for (name, line) in decl
        .properties
        .iter()
        .map(|property| (property.name.as_str(), property.line))
        .chain(decl.methods.iter().map(|method| (method.name.as_str(), method.line)))
        .chain(decl.events.iter().map(|event| (event.name.as_str(), event.line)))
    {
        match seen.iter().find(|(existing, _)| *existing == name) {
            Some((_, first)) => errors.push(ClassError::new(line, format!("{name} is declared twice (first on line {first})"))),
            None => seen.push((name, line)),
        }
    }
    if errors.is_empty() {
        Ok(decl)
    } else {
        errors.sort_by_key(|error| error.line);
        Err(errors)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const INVENTORY: &str = "class Inventory\ninherits Container\nbehaviour allowed\n\nproperty Capacity: number = 10\nproperty Owner: string = \"\"\nmethod AddItem(item: string, count: number?): boolean\nmethod GetItems(): { string }\nevent ItemAdded(item: string, count: number)\n";

    fn errors(source: &str) -> Vec<(u32, String)> {
        parse(source).expect_err("source should not parse").into_iter().map(|error| (error.line, error.message)).collect()
    }

    #[test]
    fn parses_the_documented_example() {
        let decl = parse(INVENTORY).unwrap();
        assert_eq!(decl.name, "Inventory");
        assert_eq!(decl.line, 1);
        assert_eq!(decl.inherits, Some((String::from("Container"), 2)));
        assert_eq!(decl.behaviour, Some((true, 3)));
        assert_eq!(decl.properties.len(), 2);
        assert_eq!(decl.properties[0].name, "Capacity");
        assert_eq!(decl.properties[0].ty, TypeDecl::Named { name: String::from("number"), optional: false });
        assert_eq!(decl.properties[0].default.as_deref(), Some("10"));
        assert_eq!(decl.properties[0].line, 5);
        assert_eq!(decl.properties[1].default.as_deref(), Some("\"\""));
        assert_eq!(decl.methods[0].name, "AddItem");
        assert_eq!(decl.methods[0].params, vec![Param { name: "item".into(), ty: "string".into() }, Param { name: "count".into(), ty: "number?".into() }]);
        assert_eq!(decl.methods[0].returns.as_deref(), Some("boolean"));
        assert_eq!(decl.methods[1].returns.as_deref(), Some("{ string }"));
        assert_eq!(decl.methods[1].line, 8);
        assert_eq!(decl.events[0].name, "ItemAdded");
        assert_eq!(decl.events[0].params.len(), 2);
        assert_eq!(decl.events[0].line, 9);
    }

    #[test]
    fn defaults_to_allowed_behaviours_and_instance_base() {
        let decl = parse("class Plain").unwrap();
        assert!(decl.behaviour_allowed());
        assert!(decl.inherits.is_none());
        assert!(!parse("class Locked\nbehaviour denied").unwrap().behaviour_allowed());
    }

    #[test]
    fn comments_blank_lines_and_continuations() {
        let decl = parse("-- header\nclass Bag -- trailing\n\nproperty Label: string = \"a -- b\"\nmethod Pack(\n  items: { string },\n  slot: number\n): boolean\n").unwrap();
        assert_eq!(decl.properties[0].default.as_deref(), Some("\"a -- b\""));
        assert_eq!(decl.methods[0].line, 5);
        assert_eq!(decl.methods[0].params[0].ty, "{ string }");
    }

    #[test]
    fn types_cover_values_enums_assets_instances_and_signals() {
        let decl = parse(
            "class Kit\nproperty Tint: Color3\nproperty Look: Enum.Material = Enum.Material.Plastic\nproperty Picture: AssetRef<Image>\nproperty Any: AssetRef\nproperty Target: BasePart?\nproperty Holder: Instance\nproperty Activated: signal(player: Instance)\nproperty Ping: signal\nevent Done\nmethod Spread(...: number): ()",
        )
        .unwrap();
        let types: Vec<String> = decl.properties.iter().map(|property| property.ty.text()).collect();
        assert_eq!(types, ["Color3", "Enum.Material", "AssetRef<Image>", "AssetRef", "BasePart?", "Instance"]);
        let events: Vec<&str> = decl.events.iter().map(|event| event.name.as_str()).collect();
        assert_eq!(events, ["Activated", "Ping", "Done"]);
        assert_eq!(decl.events[0].params[0].ty, "Instance");
        assert!(decl.methods[0].params[0].is_variadic());
    }

    #[test]
    fn reports_every_error_with_its_line() {
        assert_eq!(errors(""), vec![(1, String::from("missing `class <Name>`"))]);
        assert_eq!(errors("property X: number"), vec![(1, String::from("a .class file starts with `class <Name>`"))]);
        assert_eq!(errors("class 9Lives")[0].0, 1);
        assert!(errors("class 9Lives")[0].1.contains("not a valid class name"));
        assert!(errors("class A\nclass B")[0].1.contains("`class` appears twice"));
        assert_eq!(errors("class A\ninherits B\ninherits C")[0].0, 3);
        assert_eq!(errors("class A\nbehaviour maybe"), vec![(2, String::from("`behaviour` takes `allowed` or `denied`, not \"maybe\""))]);
        assert_eq!(errors("class A\nbehaviour denied\nbehaviour allowed")[0].0, 3);
        assert!(errors("class A\n\nwidget Foo")[0].1.contains("unknown declaration \"widget\""));
        assert_eq!(errors("class A\n\nwidget Foo")[0].0, 3);
        assert_eq!(errors("class A\nproperty Count number")[0].0, 2);
        assert!(errors("class A\nproperty Count: = 3")[0].1.contains("missing type"));
        assert!(errors("class A\nproperty Count: number =")[0].1.contains("no default value"));
        assert!(errors("class A\nproperty 1x: number")[0].1.contains("not a valid property name"));
        assert!(errors("class A\nproperty X: {number}")[0].1.contains("is not a property type"));
        assert!(errors("class A\nproperty X: AssetRef<>")[0].1.contains("not a valid asset type"));
        assert!(errors("class A\nproperty Fire: signal(x: number) = 2")[0].1.contains("can't have a default"));
        assert!(errors("class A\nmethod Go")[0].1.contains("method declarations look like"));
        assert!(errors("class A\nmethod Go(self, x: number)")[0].1.contains("leave out `self`"));
        assert!(errors("class A\nmethod Go(x: number, x: string)")[0].1.contains("listed twice"));
        assert!(errors("class A\nmethod Go(...: number, x: string)")[0].1.contains("must be the last"));
        assert!(errors("class A\nmethod Go() boolean")[0].1.contains("expected `: ReturnType`"));
        assert!(errors("class A\nevent Hit(x: number): boolean")[0].1.contains("can't declare a return type"));
        assert_eq!(errors("class A\nproperty X: number\nmethod X()"), vec![(3, String::from("X is declared twice (first on line 2)"))]);
        assert_eq!(errors("class A\nmethod Go(\nx: number"), vec![(2, String::from("this declaration never closes its brackets"))]);
        assert_eq!(errors("class A\nmethod Go))"), vec![(2, String::from("unbalanced closing bracket"))]);
    }

    #[test]
    fn readonly_marks_properties() {
        let decl = parse("class Unit\nproperty readonly Health: number = 100\nproperty Speed: number\nproperty readonly Owner: Instance?").unwrap();
        assert!(decl.properties[0].read_only);
        assert_eq!(decl.properties[0].name, "Health");
        assert_eq!(decl.properties[0].default.as_deref(), Some("100"));
        assert!(!decl.properties[1].read_only);
        assert!(decl.properties[2].read_only);
        let named = parse("class Odd\nproperty readonly: string").unwrap();
        assert_eq!(named.properties[0].name, "readonly");
        assert!(!named.properties[0].read_only);
        assert_eq!(errors("class A\nproperty readonly Fire: signal()"), vec![(2, String::from("signal property Fire can't be readonly; signals are never assigned"))]);
        assert!(errors("class A\nproperty readonly 3d: number")[0].1.contains("not a valid property name"));
    }

    #[test]
    fn service_lines_take_an_optional_scope() {
        assert_eq!(parse("class A").unwrap().service, None);
        for (line, scope) in [
            ("service", ServiceDecl::Both),
            ("service both", ServiceDecl::Both),
            ("service client", ServiceDecl::Client),
            ("service server", ServiceDecl::Server),
            ("service shared", ServiceDecl::Shared),
            ("service custom", ServiceDecl::Custom(CustomReach::Both)),
            ("service custom both", ServiceDecl::Custom(CustomReach::Both)),
            ("service  custom   client", ServiceDecl::Custom(CustomReach::Client)),
            ("service custom server", ServiceDecl::Custom(CustomReach::Server)),
        ] {
            assert_eq!(parse(&format!("class A\n\n{line}")).unwrap().service, Some((scope, 3)), "{line}");
        }
        assert_eq!(errors("class A\nservice\nservice client"), [(3, String::from("`service` appears twice (first on line 2)"))]);
        assert_eq!(errors("class A\nservice custom\nservice custom server"), [(3, String::from("`service` appears twice (first on line 2)"))]);
        assert_eq!(
            errors("class A\nservice everywhere"),
            [(2, String::from("`service` takes nothing, one of client, server, shared, both, or custom followed by an optional client, server or both, not \"everywhere\""))]
        );
        assert_eq!(errors("class A\nservice client custom"), [(2, String::from("`service` takes nothing, one of client, server, shared, both, or custom followed by an optional client, server or both, not \"client custom\""))]);
        assert_eq!(errors("class A\nservice custom shared"), [(2, String::from("`service custom` takes nothing or one of client, server, both, not \"shared\""))]);
        assert_eq!(errors("class A\nservice custom client server"), [(2, String::from("`service custom` takes nothing or one of client, server, both, not \"client server\""))]);
    }

    #[test]
    fn internal_marks_classes_only_class_code_creates() {
        assert_eq!(parse("class A").unwrap().internal, None);
        assert_eq!(parse("class A\ninternal").unwrap().internal, Some(2));
        assert_eq!(errors("class A\ninternal\n\ninternal"), [(4, String::from("`internal` appears twice (first on line 2)"))]);
        assert_eq!(errors("class A\ninternal yes"), [(2, String::from("`internal` takes no value, got \"yes\""))]);
    }

    #[test]
    fn properties_take_optional_ranges() {
        let decl = parse("class A\nproperty Health: number = 100 min 0 max 100\nproperty Speed: number max 16\nproperty Floor: number min -5\nproperty Label: string = \"min max\"\nproperty readonly Level: number = 1 max math.huge min 1").unwrap();
        let ranges: Vec<(Option<f64>, Option<f64>)> = decl.properties.iter().map(|property| (property.min, property.max)).collect();
        assert_eq!(ranges, [(Some(0.0), Some(100.0)), (None, Some(16.0)), (Some(-5.0), None), (None, None), (Some(1.0), Some(f64::INFINITY))]);
        assert_eq!(decl.properties[0].default.as_deref(), Some("100"));
        assert_eq!(decl.properties[3].default.as_deref(), Some("\"min max\""));
        assert!(decl.properties[4].read_only);
        assert_eq!(errors("class A\nproperty H: number = 5 min 10 max 1"), [(2, String::from("property H: min 10 is greater than max 1"))]);
        assert_eq!(errors("class A\nproperty H: number min 1 min 2"), [(2, String::from("property H has `min` twice"))]);
        assert_eq!(errors("class A\nproperty H: number min"), [(2, String::from("property H: `min` needs a number after it"))]);
        assert_eq!(errors("class A\nproperty H: number max \"x\""), [(2, String::from("property H: `max \"x\"` needs a number"))]);
        assert_eq!(errors("class A\nproperty H: number min 1 step 2"), [(2, String::from("property H: unexpected \"step\" in its range; ranges look like `min 0 max 100`"))]);
        assert_eq!(errors("class A\n\nproperty Fire: signal() min 1"), [(3, String::from("signal property Fire can't have a range"))]);
    }

    #[test]
    fn classes_implement_traits_and_declare_hierarchy_rules() {
        let decl = parse("class Chest\nimplements Damageable, Burnable\nparents [Model, Folder]\nchildren [Coin, Gem]\ndescendants [Valuable]").unwrap();
        assert_eq!(decl.implements, Some((vec![String::from("Damageable"), String::from("Burnable")], 2)));
        let rules: Vec<(RuleKind, Vec<&str>, u32)> = decl.rules.iter().map(|rule| (rule.kind, rule.names.iter().map(String::as_str).collect(), rule.line)).collect();
        assert_eq!(rules, [(RuleKind::Parents, vec!["Model", "Folder"], 3), (RuleKind::Children, vec!["Coin", "Gem"], 4), (RuleKind::Descendants, vec!["Valuable"], 5)]);
        assert_eq!(errors("class A\nimplements X\nimplements Y"), [(3, String::from("`implements` appears twice (first on line 2)"))]);
        assert_eq!(errors("class A\nimplements X, X"), [(2, String::from("`implements` lists X twice"))]);
        assert_eq!(errors("class A\nimplements X,"), [(2, String::from("`implements` has an empty name in its list"))]);
        assert!(errors("class A\nimplements 9x")[0].1.contains("not a valid implements name"));
        assert_eq!(errors("class A\nparents Model"), [(2, String::from("`parents` takes a list in brackets, like `parents [Model, Folder]`"))]);
        assert_eq!(errors("class A\nchildren []"), [(2, String::from("`children` needs at least one class or trait in its list"))]);
        assert_eq!(errors("class A\ndescendants [A]\ndescendants [B]"), [(3, String::from("`descendants` appears twice (first on line 2)"))]);
        assert_eq!(errors("class A\nparents [Model, Model]"), [(2, String::from("`parents` lists Model twice"))]);
    }

    #[test]
    fn trait_files_declare_members_and_requirements() {
        let decl = parse_trait("-- things that can be hurt\ntrait Damageable\nrequires Living, Visible\nproperty Health: number = 100 min 0 max 100\nmethod TakeDamage(amount: number)\nevent Died()").unwrap();
        assert_eq!(decl.kind, DeclKind::Trait);
        assert_eq!(decl.name, "Damageable");
        assert_eq!(decl.line, 2);
        assert_eq!(decl.implements, Some((vec![String::from("Living"), String::from("Visible")], 3)));
        assert_eq!((decl.properties.len(), decl.methods.len(), decl.events.len()), (1, 1, 1));
        assert_eq!(parse_trait("trait T\ninherits U").unwrap().implements, Some((vec![String::from("U")], 2)));
        assert_eq!(errors_trait("class T"), [(1, String::from("a .trait file starts with `trait <Name>`"))]);
        assert_eq!(errors_trait(""), [(1, String::from("missing `trait <Name>`"))]);
        assert_eq!(errors_trait("trait T\nservice"), [(2, String::from("`service` belongs in a .class file; traits only declare members and `requires`"))]);
        assert_eq!(errors_trait("trait T\nparents [Model]"), [(2, String::from("`parents` belongs in a .class file; traits only declare members and `requires`"))]);
        assert_eq!(errors_trait("trait T\nrequires A\nrequires B"), [(3, String::from("`requires` appears twice (first on line 2)"))]);
        assert!(errors_trait("trait T\nwidget X")[0].1.contains("expected trait, requires, property, method or event"));
        assert_eq!(errors_trait("trait T\nproperty X: number\nmethod X()"), [(3, String::from("X is declared twice (first on line 2)"))]);
    }

    fn errors_trait(source: &str) -> Vec<(u32, String)> {
        parse_trait(source).expect_err("source should not parse").into_iter().map(|error| (error.line, error.message)).collect()
    }

    #[test]
    fn global_files_declare_one_name_and_type() {
        let decl = parse_global("-- shortcut\nglobal Players: PlayerService\n").unwrap();
        assert_eq!(decl, GlobalDecl { name: String::from("Players"), ty: String::from("PlayerService"), line: 2, deferred: None });
        assert_eq!(parse_global("global Boss: Model\n\ndeferred").unwrap().deferred, Some(3));
        let table = parse_global("global Settings: {\n\tVolume: number, -- 0 to 1\n\tGreet: (name: string) -> string,\n}").unwrap();
        assert_eq!(table.ty, "{ Volume: number, Greet: (name: string) -> string, }");
        assert_eq!(parse_global("global Anything").unwrap().ty, "any");
        let errors = |source: &str| parse_global(source).expect_err("should not parse").into_iter().map(|error| (error.line, error.message)).collect::<Vec<_>>();
        assert_eq!(errors(""), [(1, String::from("missing `global <Name>: <Type>`"))]);
        assert_eq!(errors("global A: number\nglobal B: number"), [(2, String::from("`global` appears twice (first on line 1)"))]);
        assert_eq!(errors("global A: number\nproperty X: number"), [(2, String::from("unexpected \"property\"; a .global file has `global Name: Type` and optionally `deferred`"))]);
        assert_eq!(errors("global A: number\ndeferred\ndeferred"), [(3, String::from("`deferred` appears twice (first on line 2)"))]);
        assert_eq!(errors("global A: number\ndeferred yes"), [(2, String::from("`deferred` takes no value, got \"yes\""))]);
        assert_eq!(errors("global A:"), [(1, String::from("global A is missing its type after `:`"))]);
        assert!(errors("global 9A: number")[0].1.contains("not a valid global name"));
        assert!(errors("global A.B: number")[0].1.contains("not a valid global name"));
    }

    #[test]
    fn collects_several_errors_in_line_order() {
        let found = errors("class A\nproperty X: \nmethod Y\nevent 2Z");
        assert_eq!(found.iter().map(|(line, _)| *line).collect::<Vec<_>>(), [2, 3, 4]);
    }
}
