use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde_json::Value;

use crate::tree::{Child, Node, check_model, reuuid, source_paths};
use crate::{Contents, FORMAT_VERSION, Manifest, VERSION, safe_path};

pub const MANIFEST_FILE: &str = "sar.json";
pub const ASSETS_DIR: &str = "assets";
pub const WRITER: &str = "shade-sar";
const SCRIPT_SUFFIX: &str = ".script.luau";
const MODULE_SUFFIX: &str = ".luau";
const MODEL_SUFFIX: &str = ".shademodel";
const UNSUPPORTED_SCRIPTS: [(&str, &str); 3] = [(".Server.luau", "ServerScript"), (".S.luau", "SpawnableScript"), (".b.luau", "BehaviourScript")];
const ROOT_NOTES: [&str; 3] = ["readme", "license", "changelog"];

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FolderManifest {
    pub name: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub description: String,
    pub entry: String,
    #[serde(default)]
    pub references: BTreeMap<String, String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diagnostic {
    pub file: String,
    pub line: Option<usize>,
    pub message: String,
}

impl Diagnostic {
    fn at(file: &str, line: Option<usize>, message: impl Into<String>) -> Self {
        Self { file: file.to_string(), line, message: message.into() }
    }

    pub fn located(&self, folder: &Path) -> String {
        let file = if self.file.is_empty() { folder.to_path_buf() } else { folder.join(&self.file) };
        match self.line {
            Some(line) => format!("{}:{line}: {}", file.display(), self.message),
            None => format!("{}: {}", file.display(), self.message),
        }
    }
}

impl std::fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.line {
            Some(line) => write!(f, "{}:{line}: {}", self.file, self.message),
            None => write!(f, "{}: {}", self.file, self.message),
        }
    }
}

pub struct Built {
    pub contents: Contents,
    pub instances: usize,
    pub warnings: Vec<Diagnostic>,
}

struct ScriptFile {
    uuid: String,
    names: Vec<String>,
    class: &'static str,
}

struct Walk<'a> {
    folder: &'a Path,
    errors: Vec<Diagnostic>,
    warnings: Vec<Diagnostic>,
    scripts: BTreeMap<String, Vec<u8>>,
    files: HashMap<String, ScriptFile>,
}

fn join(base: &str, name: &str) -> String {
    if base.is_empty() { name.to_string() } else { format!("{base}/{name}") }
}

fn line_of(text: &str, needle: &str) -> Option<usize> {
    let quoted = format!("\"{needle}\"");
    text.find(&quoted).map(|at| text[..at].matches('\n').count() + 1)
}

fn serde_message(error: &serde_json::Error) -> String {
    let text = error.to_string();
    match text.rfind(" at line ") {
        Some(at) => text[..at].to_string(),
        None => text,
    }
}

fn sorted_entries(directory: &Path) -> std::io::Result<Vec<(String, PathBuf, bool)>> {
    let mut entries: Vec<(String, PathBuf, bool)> = std::fs::read_dir(directory)?
        .flatten()
        .map(|entry| {
            let is_dir = entry.file_type().map(|kind| kind.is_dir()).unwrap_or(false);
            (entry.file_name().to_string_lossy().to_string(), entry.path(), is_dir)
        })
        .filter(|(name, _, _)| !name.starts_with('.'))
        .collect();
    entries.sort();
    Ok(entries)
}

enum FileKind {
    Script(&'static str, String),
    Model(String),
    Unsupported(&'static str),
    Unknown,
}

fn classify(name: &str) -> FileKind {
    for (suffix, class) in UNSUPPORTED_SCRIPTS {
        if name.ends_with(suffix) {
            return FileKind::Unsupported(class);
        }
    }
    if let Some(stem) = name.strip_suffix(SCRIPT_SUFFIX) {
        return FileKind::Script("Script", stem.to_string());
    }
    if let Some(stem) = name.strip_suffix(MODULE_SUFFIX) {
        return FileKind::Script("ModuleScript", stem.to_string());
    }
    if let Some(stem) = name.strip_suffix(MODEL_SUFFIX) {
        return FileKind::Model(stem.to_string());
    }
    FileKind::Unknown
}

impl Walk<'_> {
    fn add_script(&mut self, node: &mut Node, relative: &str, path: &Path, names: Vec<String>) {
        match std::fs::read(path) {
            Ok(bytes) if std::str::from_utf8(&bytes).is_ok() => {
                node.string("SourcePath", relative);
                self.files.insert(relative.to_string(), ScriptFile { uuid: node.uuid.clone(), names, class: node.class });
                self.scripts.insert(relative.to_string(), bytes);
            }
            Ok(_) => self.errors.push(Diagnostic::at(relative, None, "scripts must be UTF-8 text")),
            Err(error) => self.errors.push(Diagnostic::at(relative, None, format!("could not read: {error}"))),
        }
    }

    fn push(&mut self, parent: &mut Node, relative: &str, child: Child) {
        let name = child.name();
        if parent.has_child(&name) {
            self.errors.push(Diagnostic::at(
                relative,
                None,
                format!("another file or folder next to it is also named \"{name}\"; names must be unique among siblings"),
            ));
            return;
        }
        parent.children.push(child);
    }

    fn embed_model(&mut self, relative: &str, path: &Path, stem: &str) -> Option<Child> {
        let bytes = match std::fs::read(path) {
            Ok(bytes) => bytes,
            Err(error) => {
                self.errors.push(Diagnostic::at(relative, None, format!("could not read: {error}")));
                return None;
            }
        };
        if bytes.starts_with(b"SHDB") {
            self.errors.push(Diagnostic::at(relative, None, "this is a compiled (binary) model; save it from Studio as a JSON .shademodel"));
            return None;
        }
        let mut model: Value = match serde_json::from_slice(&bytes) {
            Ok(model) => model,
            Err(error) => {
                self.errors.push(Diagnostic::at(relative, Some(error.line()), serde_message(&error)));
                return None;
            }
        };
        if let Err(message) = check_model(&model) {
            self.errors.push(Diagnostic::at(relative, None, message));
            return None;
        }
        reuuid(&mut model, relative);
        if let Value::Object(object) = &mut model {
            object.insert(String::from("name"), Value::String(stem.to_string()));
        }
        for (script, source) in source_paths(&mut model) {
            if self.scripts.contains_key(&source) {
                continue;
            }
            match std::fs::read(self.folder.join(&source)) {
                Ok(bytes) if safe_path(&source, true) && std::str::from_utf8(&bytes).is_ok() => {
                    self.scripts.insert(source, bytes);
                }
                _ => self.warnings.push(Diagnostic::at(
                    relative,
                    None,
                    format!("script {script} has SourcePath {source}, which is not in the mod folder; it won't run"),
                )),
            }
        }
        Some(Child::Raw(model))
    }

    fn directory(&mut self, directory: &Path, relative: &str, node: &mut Node, names: &[String], root: bool) {
        let entries = match sorted_entries(directory) {
            Ok(entries) => entries,
            Err(error) => {
                self.errors.push(Diagnostic::at(relative, None, format!("could not read the folder: {error}")));
                return;
            }
        };
        for (name, path, is_dir) in entries {
            let child_relative = join(relative, &name);
            if root {
                let lower = name.to_ascii_lowercase();
                if name == MANIFEST_FILE || (name == ASSETS_DIR && is_dir) {
                    continue;
                }
                if !is_dir && (lower.ends_with(".sar") || ROOT_NOTES.iter().any(|note| lower == *note || lower.starts_with(&format!("{note}.")))) {
                    continue;
                }
            }
            if is_dir {
                self.folder_entry(&path, &child_relative, &name, node, names);
                continue;
            }
            let stem = name.split('.').next().unwrap_or_default();
            if stem == "init" {
                let message = if root {
                    "the mod folder itself becomes the SarFolder, so it can't have an init script; give the script another name"
                } else {
                    "init scripts are handled by their folder"
                };
                if root {
                    self.errors.push(Diagnostic::at(&child_relative, None, message));
                }
                continue;
            }
            match classify(&name) {
                FileKind::Script(class, stem) => {
                    let mut child_names = names.to_vec();
                    child_names.push(stem.clone());
                    let mut child = Node::new(class, &stem, &format!("file:{child_relative}"));
                    self.add_script(&mut child, &child_relative, &path, child_names);
                    self.push(node, &child_relative, Child::Node(child));
                }
                FileKind::Model(stem) => {
                    if let Some(model) = self.embed_model(&child_relative, &path, &stem) {
                        self.push(node, &child_relative, model);
                    }
                }
                FileKind::Unsupported(class) => self.errors.push(Diagnostic::at(
                    &child_relative,
                    None,
                    format!("{class}s can't be built by shade-sar; use Name.script.luau for a Script or Name.luau for a ModuleScript"),
                )),
                FileKind::Unknown => self.errors.push(Diagnostic::at(
                    &child_relative,
                    None,
                    "unknown file: scripts end in .script.luau or .luau, models in .shademodel, and data files belong in assets/",
                )),
            }
        }
    }

    fn folder_entry(&mut self, path: &Path, relative: &str, name: &str, parent: &mut Node, names: &[String]) {
        let inits: Vec<(String, FileKind)> = sorted_entries(path)
            .unwrap_or_default()
            .into_iter()
            .filter(|(file, _, is_dir)| !is_dir && file.split('.').next() == Some("init"))
            .map(|(file, _, _)| {
                let kind = classify(&file);
                (file, kind)
            })
            .collect();
        let mut child_names = names.to_vec();
        child_names.push(name.to_string());
        let mut node = match inits.as_slice() {
            [] => Node::new("Folder", name, &format!("folder:{relative}")),
            [(file, FileKind::Script(class, _))] => {
                let mut node = Node::new(class, name, &format!("file:{relative}/{file}"));
                let file_relative = join(relative, file);
                self.add_script(&mut node, &file_relative, &path.join(file), child_names.clone());
                node
            }
            [(file, _)] => {
                self.errors.push(Diagnostic::at(&join(relative, file), None, "init files must be init.script.luau or init.luau"));
                return;
            }
            _ => {
                let files: Vec<&str> = inits.iter().map(|(file, _)| file.as_str()).collect();
                self.errors.push(Diagnostic::at(relative, None, format!("has more than one init script: {}", files.join(", "))));
                return;
            }
        };
        self.directory(path, relative, &mut node, &child_names, false);
        self.push(parent, relative, Child::Node(node));
    }
}

fn assets(folder: &Path, errors: &mut Vec<Diagnostic>) -> BTreeMap<String, Vec<u8>> {
    let mut found = BTreeMap::new();
    let mut stack = vec![(folder.join(ASSETS_DIR), String::new())];
    while let Some((directory, prefix)) = stack.pop() {
        let Ok(entries) = sorted_entries(&directory) else {
            continue;
        };
        for (name, path, is_dir) in entries {
            let relative = join(&prefix, &name);
            if is_dir {
                stack.push((path, relative));
                continue;
            }
            if !safe_path(&relative, false) {
                errors.push(Diagnostic::at(&join(ASSETS_DIR, &relative), None, "asset paths can't contain ':' or '\\'"));
                continue;
            }
            match std::fs::read(&path) {
                Ok(bytes) => {
                    found.insert(relative, bytes);
                }
                Err(error) => errors.push(Diagnostic::at(&join(ASSETS_DIR, &relative), None, format!("could not read: {error}"))),
            }
        }
    }
    found
}

fn normalize(path: &str) -> String {
    let path = path.trim().replace('\\', "/");
    let path = path.trim_start_matches("./").trim_matches('/');
    path.to_string()
}

fn place_reference(root: &mut Node, path: &str, asset: &str) -> Result<(), String> {
    let parts: Vec<&str> = path.split('/').filter(|part| !part.is_empty()).collect();
    let Some((last, folders)) = parts.split_last() else {
        return Err(String::from("reference names can't be empty"));
    };
    let mut node = root;
    let mut walked = String::new();
    for part in folders {
        walked = join(&walked, part);
        if node.child_mut(part).is_none() {
            if node.has_child(part) {
                return Err(format!("{walked} is an embedded model; references can't be placed inside it"));
            }
            node.children.push(Child::Node(Node::new("Folder", part, &format!("folder:{walked}"))));
        }
        node = node.child_mut(part).expect("the folder was just found or added");
    }
    if node.has_child(last) {
        return Err(format!("{path} already exists; pick another name for the reference"));
    }
    let mut reference = Node::new("AssetReference", last, &format!("reference:{path}"));
    reference.string("Asset", asset);
    node.children.push(Child::Node(reference));
    Ok(())
}

pub fn build(folder: &Path) -> Result<Built, Vec<Diagnostic>> {
    let manifest_path = folder.join(MANIFEST_FILE);
    let text = match std::fs::read_to_string(&manifest_path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Err(vec![Diagnostic::at(MANIFEST_FILE, None, "missing: every mod folder needs a sar.json manifest (shade-sar new makes one)")]);
        }
        Err(error) => return Err(vec![Diagnostic::at(MANIFEST_FILE, None, format!("could not read: {error}"))]),
    };
    let manifest: FolderManifest = match serde_json::from_str(&text) {
        Ok(manifest) => manifest,
        Err(error) => return Err(vec![Diagnostic::at(MANIFEST_FILE, Some(error.line()), serde_message(&error))]),
    };
    let mut errors = Vec::new();
    let name = manifest.name.trim().to_string();
    if name.is_empty() {
        errors.push(Diagnostic::at(MANIFEST_FILE, line_of(&text, "name"), "\"name\" can't be empty"));
    }
    let mut root = Node::new("SarFolder", &name, &format!("root:{name}"));
    root.string("Version", &manifest.version);
    root.string("Author", &manifest.author);
    root.string("Description", &manifest.description);
    let mut walk = Walk { folder, errors, warnings: Vec::new(), scripts: BTreeMap::new(), files: HashMap::new() };
    walk.directory(folder, "", &mut root, &[], true);
    let mut errors = std::mem::take(&mut walk.errors);
    let entry = normalize(&manifest.entry);
    let entry_line = line_of(&text, "entry");
    let entry_file = [entry.clone(), format!("{entry}/init.script.luau")].into_iter().find(|candidate| walk.files.contains_key(candidate));
    let mut entry_point = Vec::new();
    match entry_file.as_ref().and_then(|file| walk.files.get(file)) {
        Some(script) if script.class == "Script" => {
            root.reference("EntryPoint", &script.uuid);
            entry_point = script.names.clone();
        }
        Some(_) => errors.push(Diagnostic::at(MANIFEST_FILE, entry_line, format!("\"entry\" {entry} is a ModuleScript; the entry point must be a Script (Name.script.luau)"))),
        None if entry.is_empty() => errors.push(Diagnostic::at(MANIFEST_FILE, entry_line, "\"entry\" can't be empty; set it to the mod's main Name.script.luau")),
        None => errors.push(Diagnostic::at(
            MANIFEST_FILE,
            entry_line,
            format!("\"entry\" {entry} was not found; it must name a Name.script.luau file in the mod folder"),
        )),
    }
    let assets = assets(folder, &mut errors);
    for (path, asset) in &manifest.references {
        let line = line_of(&text, path);
        let asset = normalize(asset);
        if !assets.contains_key(&asset) {
            errors.push(Diagnostic::at(MANIFEST_FILE, line, format!("reference {path}: {asset} is not a file in assets/")));
            continue;
        }
        if let Err(message) = place_reference(&mut root, &normalize(path), &asset) {
            errors.push(Diagnostic::at(MANIFEST_FILE, line, format!("reference {path}: {message}")));
        }
    }
    if !errors.is_empty() {
        return Err(errors);
    }
    let instances = root.count();
    let tree = serde_json::to_vec(&root.to_value()).map_err(|error| vec![Diagnostic::at("", None, error.to_string())])?;
    let contents = Contents {
        manifest: Manifest {
            name,
            version: manifest.version,
            author: manifest.author,
            description: manifest.description,
            entry_point,
            shade_version: VERSION.to_string(),
            writer: WRITER.to_string(),
            format_version: FORMAT_VERSION,
        },
        tree,
        scripts: walk.scripts,
        assets,
    };
    Ok(Built { contents, instances, warnings: walk.warnings })
}

pub fn file_name(name: &str) -> String {
    let cleaned: String = name.chars().map(|character| if character.is_alphanumeric() || matches!(character, '-' | '_' | '.' | ' ') { character } else { '_' }).collect();
    let cleaned = cleaned.trim().trim_matches('.').to_string();
    format!("{}.{}", if cleaned.is_empty() { "mod" } else { &cleaned }, crate::EXTENSION)
}

pub fn scaffold(parent: &Path, name: &str) -> Result<PathBuf, String> {
    let name = name.trim();
    if name.is_empty() || name.contains(['/', '\\', ':']) || name.starts_with('.') {
        return Err(format!("\"{name}\" can't be a mod folder name"));
    }
    let folder = parent.join(name);
    if std::fs::read_dir(&folder).is_ok_and(|mut entries| entries.next().is_some()) {
        return Err(format!("{} already exists and isn't empty", folder.display()));
    }
    let manifest = serde_json::json!({
        "name": name,
        "version": "0.1.0",
        "author": "",
        "description": "",
        "entry": "Main.script.luau",
        "references": {},
    });
    let files: [(&str, String); 3] = [
        (MANIFEST_FILE, format!("{}\n", serde_json::to_string_pretty(&manifest).map_err(|error| error.to_string())?)),
        (
            "Main.script.luau",
            String::from(
                "local Greeting = require(script.Parent.lib.Greeting)\n\nprint(Greeting.hello(script.Parent.Name))\n",
            ),
        ),
        (
            "lib/Greeting.luau",
            String::from("local Greeting = {}\n\nfunction Greeting.hello(name: string): string\n\treturn `{name} loaded`\nend\n\nreturn Greeting\n"),
        ),
    ];
    for (relative, contents) in files {
        let path = folder.join(relative);
        if let Some(directory) = path.parent() {
            std::fs::create_dir_all(directory).map_err(|error| format!("could not create {}: {error}", directory.display()))?;
        }
        std::fs::write(&path, contents).map_err(|error| format!("could not write {}: {error}", path.display()))?;
    }
    std::fs::create_dir_all(folder.join(ASSETS_DIR)).map_err(|error| format!("could not create {}: {error}", folder.join(ASSETS_DIR).display()))?;
    Ok(folder)
}
