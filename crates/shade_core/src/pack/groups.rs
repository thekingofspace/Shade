use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use serde::Deserialize;

pub const META_FILE: &str = ".meta";
pub const NAME_LIMIT: usize = 64;
const RESERVED: [&str; 4] = ["con", "prn", "aux", "nul"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PakGroup {
    pub folder: String,
    pub name: String,
    pub required: bool,
    pub meta: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MetaError {
    pub file: PathBuf,
    pub shown: String,
    pub line: u32,
    pub message: String,
}

impl std::fmt::Display for MetaError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}:{}: {}", self.shown, self.line, self.message)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MetaSource {
    pub folder: String,
    pub file: PathBuf,
    pub shown: String,
    pub text: String,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct MetaFile {
    name: Option<String>,
    required: Option<bool>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PakGroups {
    groups: BTreeMap<String, PakGroup>,
}

impl PakGroups {
    pub fn resolve(mut sources: Vec<MetaSource>) -> Result<Self, Vec<MetaError>> {
        sources.sort_by(|a, b| a.folder.cmp(&b.folder));
        let mut errors = Vec::new();
        let mut groups: BTreeMap<String, PakGroup> = BTreeMap::new();
        let mut names: HashMap<String, (String, u32)> = HashMap::new();
        for source in &sources {
            let error = |line: u32, message: String| MetaError { file: source.file.clone(), shown: source.shown.clone(), line, message };
            let meta = if source.text.trim().is_empty() {
                MetaFile::default()
            } else {
                match serde_json::from_str::<MetaFile>(&source.text) {
                    Ok(meta) => meta,
                    Err(problem) => {
                        errors.push(error(problem.line().max(1) as u32, format!("not a valid .meta file: {problem}")));
                        continue;
                    }
                }
            };
            if groups.contains_key(&source.folder) {
                errors.push(error(1, format!("{} already has a .meta file", source.folder)));
                continue;
            }
            let name_line = line_of_key(&source.text, "name");
            let name = match &meta.name {
                Some(name) => match check_name(name) {
                    Ok(()) => name.clone(),
                    Err(message) => {
                        errors.push(error(name_line, message));
                        continue;
                    }
                },
                None => automatic_name(&source.folder),
            };
            let parent = parent_group(&groups, &source.folder);
            let required = meta.required.or(parent.map(|parent| parent.required)).unwrap_or(true);
            match names.get(&name.to_ascii_lowercase()) {
                Some((other, _)) => {
                    let described = if meta.name.is_some() { format!("pak name {name:?}") } else { format!("the automatic pak name {name:?}") };
                    errors.push(error(name_line, format!("{described} is already used by {other}; give one of the folders its own \"name\"")));
                    continue;
                }
                None => {
                    names.insert(name.to_ascii_lowercase(), (source.shown.clone(), name_line));
                }
            }
            groups.insert(source.folder.clone(), PakGroup { folder: source.folder.clone(), name, required, meta: source.shown.clone() });
        }
        if errors.is_empty() { Ok(Self { groups }) } else { Err(errors) }
    }

    pub fn group_of(&self, path: &str) -> Option<&PakGroup> {
        if self.groups.is_empty() {
            return None;
        }
        let mut folder = path;
        while let Some((parent, _)) = folder.rsplit_once('/') {
            if let Some(group) = self.groups.get(parent) {
                return Some(group);
            }
            folder = parent;
        }
        None
    }

    pub fn groups(&self) -> impl Iterator<Item = &PakGroup> {
        self.groups.values()
    }

    pub fn is_empty(&self) -> bool {
        self.groups.is_empty()
    }
}

fn parent_group<'a>(groups: &'a BTreeMap<String, PakGroup>, folder: &str) -> Option<&'a PakGroup> {
    let mut current = folder;
    while let Some((parent, _)) = current.rsplit_once('/') {
        if let Some(group) = groups.get(parent) {
            return Some(group);
        }
        current = parent;
    }
    None
}

fn line_of_key(text: &str, key: &str) -> u32 {
    let quoted = format!("\"{key}\"");
    text.find(&quoted).map_or(1, |offset| text[..offset].matches('\n').count() as u32 + 1)
}

pub fn check_name(name: &str) -> Result<(), String> {
    if name.is_empty() {
        return Err(String::from("the pak \"name\" is empty"));
    }
    if name.len() > NAME_LIMIT {
        return Err(format!("the pak name {name:?} is longer than {NAME_LIMIT} characters"));
    }
    if let Some(bad) = name.chars().find(|character| !(character.is_ascii_alphanumeric() || *character == '_' || *character == '-')) {
        return Err(format!("the pak name {name:?} contains {bad:?}; use letters, digits, _ and -"));
    }
    if name.chars().all(|character| character.is_ascii_digit()) {
        return Err(format!("the pak name {name:?} is only digits, which numbered paks use"));
    }
    let lower = name.to_ascii_lowercase();
    let device = RESERVED.contains(&lower.as_str())
        || ((lower.starts_with("com") || lower.starts_with("lpt")) && lower.len() == 4 && lower.as_bytes()[3].is_ascii_digit());
    if device {
        return Err(format!("the pak name {name:?} is reserved on Windows"));
    }
    Ok(())
}

pub fn automatic_name(folder: &str) -> String {
    let relative = folder.strip_prefix(crate::project::ASSETS_DIR).map(|rest| rest.trim_start_matches('/')).unwrap_or(folder);
    let mut name = String::from(crate::project::ASSETS_DIR);
    for part in relative.split('/').filter(|part| !part.is_empty()) {
        name.push('-');
        name.extend(part.chars().map(|character| if character.is_ascii_alphanumeric() || character == '_' || character == '-' { character } else { '_' }));
    }
    if name.len() > NAME_LIMIT {
        let hash = blake3::hash(folder.as_bytes()).to_hex();
        name.truncate(NAME_LIMIT - 9);
        name.push('-');
        name.push_str(&hash[..8]);
    }
    name
}

pub fn find_meta_files(root: &Path, prefix: &str, skip: &dyn Fn(&Path) -> bool) -> Vec<(String, PathBuf)> {
    let mut found = Vec::new();
    let mut stack = vec![(root.to_path_buf(), prefix.to_string())];
    while let Some((directory, key)) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&directory) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();
            if name == META_FILE && path.is_file() {
                found.push((key.clone(), path));
            } else if !name.starts_with('.') && path.is_dir() && !skip(&path) {
                stack.push((path, format!("{key}/{name}")));
            }
        }
    }
    found.sort();
    found
}
