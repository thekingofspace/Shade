use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::index::{Package, PackageVersion, valid_file_path, valid_name};
use super::source::{Downloaded, verify_file};
use crate::checksum::{sha256_bytes, sha256_file};
use crate::error::{Error, Result};

pub const LOCK_FILE: &str = "packages.lock.json";
pub const LOCK_SCHEMA: u32 = 1;
pub const EXTENSIONS_DIR: &str = "extensions";
pub const PROJECT_DATA_DIR: &str = ".shade";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lockfile {
    pub schema: u32,
    #[serde(default)]
    pub packages: BTreeMap<String, LockedPackage>,
}

impl Default for Lockfile {
    fn default() -> Self {
        Self { schema: LOCK_SCHEMA, packages: BTreeMap::new() }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LockedPackage {
    pub version: String,
    #[serde(rename = "crate", default)]
    pub crate_name: String,
    #[serde(default)]
    pub source: String,
    pub files: Vec<LockedFile>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LockedFile {
    pub path: String,
    pub sha256: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub installed: Option<String>,
}

impl LockedFile {
    pub fn on_disk(&self) -> &str {
        self.installed.as_deref().unwrap_or(&self.sha256)
    }
}

pub fn lock_path(project: &Path) -> PathBuf {
    project.join(EXTENSIONS_DIR).join(LOCK_FILE)
}

pub fn package_dir(project: &Path, name: &str) -> PathBuf {
    project.join(EXTENSIONS_DIR).join(name)
}

fn join_relative(base: &Path, relative: &str) -> PathBuf {
    relative.split('/').fold(base.to_path_buf(), |path, component| path.join(component))
}

fn stamp() -> u128 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|elapsed| elapsed.as_millis()).unwrap_or_default()
}

pub fn trash_dir(project: &Path, stamp: u128) -> PathBuf {
    project.join(PROJECT_DATA_DIR).join("trash").join("packages").join(stamp.to_string())
}

fn free_trash(project: &Path, stamp: u128, name: &str) -> PathBuf {
    (stamp..).map(|candidate| trash_dir(project, candidate).join(name)).find(|path| !path.exists()).unwrap_or_else(|| trash_dir(project, stamp).join(name))
}

impl Lockfile {
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let lock: Lockfile = serde_json::from_slice(bytes).map_err(|error| Error::new(format!("{EXTENSIONS_DIR}/{LOCK_FILE} is not valid: {error}")))?;
        if lock.schema > LOCK_SCHEMA {
            return Err(Error::new(format!("{EXTENSIONS_DIR}/{LOCK_FILE} was written by a newer Shade (format {}). Update Shade to manage these packages.", lock.schema)));
        }
        for (name, locked) in &lock.packages {
            if !valid_name(name) {
                return Err(Error::new(format!("{EXTENSIONS_DIR}/{LOCK_FILE} lists an invalid package name {name:?}.")));
            }
            if let Some(file) = locked.files.iter().find(|file| !valid_file_path(&file.path)) {
                return Err(Error::new(format!("{EXTENSIONS_DIR}/{LOCK_FILE} lists an unsafe path {:?} for {name}.", file.path)));
            }
        }
        Ok(lock)
    }

    pub fn load(project: &Path) -> Result<Self> {
        match std::fs::read(lock_path(project)) {
            Ok(bytes) => Self::parse(&bytes),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(Error::new(format!("Could not read {EXTENSIONS_DIR}/{LOCK_FILE}: {error}"))),
        }
    }

    pub fn to_json(&self) -> String {
        let mut text = serde_json::to_string_pretty(self).unwrap_or_default();
        text.push('\n');
        text
    }

    pub fn save(&self, project: &Path) -> Result<()> {
        let path = lock_path(project);
        if self.packages.is_empty() {
            return match std::fs::remove_file(&path) {
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(Error::new(format!("Could not update {}: {error}", path.display()))),
                _ => Ok(()),
            };
        }
        crate::layout::write_atomic(&path, self.to_json().as_bytes()).map_err(|error| Error::new(format!("Could not write {}: {error}", path.display())))
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LocalState {
    pub present: bool,
    pub modified: Vec<String>,
    pub missing: Vec<String>,
}

impl LocalState {
    pub fn clean(&self) -> bool {
        self.present && self.modified.is_empty() && self.missing.is_empty()
    }
}

pub fn local_state(project: &Path, name: &str, locked: &LockedPackage) -> LocalState {
    let folder = package_dir(project, name);
    let mut state = LocalState { present: folder.is_dir(), ..Default::default() };
    for file in &locked.files {
        match sha256_file(&join_relative(&folder, &file.path)) {
            Ok(hash) if hash == file.on_disk() => {}
            Ok(_) => state.modified.push(file.path.clone()),
            Err(_) => state.missing.push(file.path.clone()),
        }
    }
    state
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProjectPackages {
    pub lock: Lockfile,
    pub states: BTreeMap<String, LocalState>,
}

pub fn scan(project: &Path) -> Result<ProjectPackages> {
    let lock = Lockfile::load(project)?;
    let states = lock.packages.iter().map(|(name, locked)| (name.clone(), local_state(project, name, locked))).collect();
    Ok(ProjectPackages { lock, states })
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Diff {
    pub name: String,
    pub from: Option<String>,
    pub to: String,
    pub added: Vec<String>,
    pub changed: Vec<String>,
    pub removed: Vec<String>,
    pub modified: Vec<String>,
    pub missing: Vec<String>,
    pub unmanaged: bool,
}

impl Diff {
    pub fn needs_overwrite(&self) -> bool {
        self.unmanaged || !self.modified.is_empty()
    }

    pub fn summary(&self) -> String {
        let mut parts = Vec::new();
        for (count, label) in [(self.changed.len(), "changed"), (self.added.len(), "added"), (self.removed.len(), "removed")] {
            if count > 0 {
                parts.push(format!("{count} {label}"));
            }
        }
        let files = if parts.is_empty() { String::from("no file changes") } else { format!("files: {}", parts.join(", ")) };
        match &self.from {
            Some(from) => format!("{} {from} → {}: {files}", self.name, self.to),
            None => format!("{} {}: {} files", self.name, self.to, self.added.len()),
        }
    }
}

fn folder_has_files(folder: &Path) -> bool {
    std::fs::read_dir(folder).map(|mut entries| entries.next().is_some()).unwrap_or(false)
}

pub fn diff(project: &Path, lock: &Lockfile, package: &Package, version: &PackageVersion) -> Diff {
    let folder = package_dir(project, &package.name);
    let mut result = Diff { name: package.name.clone(), to: version.version.clone(), ..Default::default() };
    let Some(locked) = lock.packages.get(&package.name) else {
        result.added = version.files.iter().map(|file| file.path.clone()).collect();
        result.unmanaged = folder.exists() && folder_has_files(&folder);
        return result;
    };
    result.from = Some(locked.version.clone());
    let old: BTreeMap<&str, &str> = locked.files.iter().map(|file| (file.path.as_str(), file.sha256.as_str())).collect();
    let new: BTreeMap<&str, &str> = version.files.iter().map(|file| (file.path.as_str(), file.sha256.as_str())).collect();
    for (path, hash) in &new {
        match old.get(path) {
            None => result.added.push(path.to_string()),
            Some(previous) if previous != hash => result.changed.push(path.to_string()),
            Some(_) => {}
        }
    }
    result.removed = old.keys().filter(|path| !new.contains_key(*path)).map(|path| path.to_string()).collect();
    let state = local_state(project, &package.name, locked);
    result.modified = state.modified;
    result.missing = state.missing;
    result
}

pub fn localize_manifest(text: &str, engine_root: &Path) -> String {
    let crates = engine_root.join("crates");
    let mut section = String::new();
    let mut output = String::with_capacity(text.len() + 64);
    for line in text.split_inclusive('\n') {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            section = trimmed.to_string();
            output.push_str(line);
            continue;
        }
        let dependencies = matches!(section.as_str(), "[dependencies]" | "[dev-dependencies]" | "[build-dependencies]")
            || (section.starts_with("[target.") && section.ends_with("dependencies]"));
        match dependencies.then(|| rewrite_dependency(line, &crates)).flatten() {
            Some(rewritten) => output.push_str(&rewritten),
            None => output.push_str(line),
        }
    }
    output
}

fn toml_string(path: &Path) -> String {
    let text = path.display().to_string();
    if text.contains('\'') || text.contains('\n') { format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\"")) } else { format!("'{text}'") }
}

fn rewrite_dependency(line: &str, crates: &Path) -> Option<String> {
    let (key, value) = line.split_once('=')?;
    let name = key.trim().trim_matches('"');
    if !name.starts_with("shade_") || !name.chars().all(|character| character.is_ascii_alphanumeric() || character == '_') {
        return None;
    }
    let engine_crate = crates.join(name);
    if !engine_crate.join("Cargo.toml").is_file() {
        return None;
    }
    let value_start = key.len() + 1;
    let path_key = value.find("path")?;
    let after_key = &value[path_key + 4..];
    let equals = after_key.find('=')?;
    if !after_key[..equals].trim().is_empty() {
        return None;
    }
    let after_equals = &after_key[equals + 1..];
    let skipped = after_equals.len() - after_equals.trim_start().len();
    let quote = after_equals.trim_start().chars().next().filter(|character| *character == '"' || *character == '\'')?;
    let open = value_start + path_key + 4 + equals + 1 + skipped;
    let close = line[open + 1..].find(quote)? + open + 1;
    Some(format!("{}{}{}", &line[..open], toml_string(&engine_crate), &line[close + 1..]))
}

fn walk_files(folder: &Path, prefix: &str, files: &mut Vec<String>) {
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if prefix.is_empty() && name == "target" {
            continue;
        }
        let relative = if prefix.is_empty() { name } else { format!("{prefix}/{name}") };
        let path = entry.path();
        if path.is_dir() {
            walk_files(&path, &relative, files);
        } else if path.is_file() {
            files.push(relative);
        }
    }
}

pub struct InstallOptions<'a> {
    pub engine_root: Option<&'a Path>,
    pub overwrite: bool,
    pub source: &'a str,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Installed {
    pub name: String,
    pub version: String,
    pub previous: Option<String>,
    pub folder: PathBuf,
    pub trashed: Option<PathBuf>,
    pub kept: Vec<String>,
}

fn io(context: impl std::fmt::Display) -> impl FnOnce(std::io::Error) -> Error {
    move |error| Error::new(format!("{context}: {error}"))
}

fn stage(staging: &Path, files: &[Downloaded], engine_root: Option<&Path>, carry: &[(PathBuf, String)]) -> Result<Vec<LockedFile>> {
    let mut locked = Vec::with_capacity(files.len());
    for downloaded in files {
        let target = join_relative(staging, &downloaded.file.path);
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent).map_err(io(format!("Could not create {}", parent.display())))?;
        }
        let localized = match (downloaded.file.path.as_str(), engine_root) {
            ("Cargo.toml", Some(engine_root)) => Some(localize_manifest(&String::from_utf8_lossy(&downloaded.bytes), engine_root).into_bytes()),
            _ => None,
        };
        let bytes = localized.as_deref().unwrap_or(&downloaded.bytes);
        std::fs::write(&target, bytes).map_err(io(format!("Could not write {}", target.display())))?;
        let written = sha256_bytes(bytes);
        let installed = (written != downloaded.file.sha256).then_some(written);
        locked.push(LockedFile { path: downloaded.file.path.clone(), sha256: downloaded.file.sha256.clone(), installed });
    }
    for (from, relative) in carry {
        let target = join_relative(staging, relative);
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent).map_err(io(format!("Could not create {}", parent.display())))?;
        }
        std::fs::copy(from, &target).map_err(io(format!("Could not keep {relative}")))?;
    }
    Ok(locked)
}

pub fn install(project: &Path, package: &Package, version: &PackageVersion, files: Vec<Downloaded>, options: &InstallOptions) -> Result<Installed> {
    package.validate()?;
    let name = package.name.clone();
    let expected: BTreeSet<&str> = version.files.iter().map(|file| file.path.as_str()).collect();
    let received: BTreeSet<&str> = files.iter().map(|downloaded| downloaded.file.path.as_str()).collect();
    if expected != received {
        return Err(Error::new(format!("{name} {}: the downloaded files don't match the index. Nothing was installed.", version.version)));
    }
    for downloaded in &files {
        let listed = version.files.iter().find(|file| file.path == downloaded.file.path).ok_or_else(|| Error::new("unlisted file"))?;
        verify_file(&name, &version.version, listed, &downloaded.bytes)?;
    }
    let mut lock = Lockfile::load(project)?;
    let changes = diff(project, &lock, package, version);
    if !options.overwrite {
        if changes.unmanaged {
            return Err(Error::new(format!(
                "{EXTENSIONS_DIR}/{name} already exists and wasn't installed from the package index. Confirm to replace it (the old folder moves to {PROJECT_DATA_DIR}/trash/packages)."
            )));
        }
        if !changes.modified.is_empty() {
            return Err(Error::new(format!(
                "{name} has local changes the update would replace: {}. Confirm to overwrite them (the old folder moves to {PROJECT_DATA_DIR}/trash/packages).",
                changes.modified.join(", ")
            )));
        }
    }
    let folder = package_dir(project, &name);
    let mut kept = Vec::new();
    let mut carry = Vec::new();
    if let Some(locked) = lock.packages.get(&name)
        && folder.is_dir()
    {
        let owned: BTreeSet<String> = locked.files.iter().map(|file| file.path.to_ascii_lowercase()).chain(expected.iter().map(|path| path.to_ascii_lowercase())).collect();
        let mut existing = Vec::new();
        walk_files(&folder, "", &mut existing);
        existing.sort();
        for relative in existing {
            if !owned.contains(&relative.to_ascii_lowercase()) {
                carry.push((join_relative(&folder, &relative), relative.clone()));
                kept.push(relative);
            }
        }
    }
    let stamp = stamp();
    let data = project.join(PROJECT_DATA_DIR).join("packages");
    let staging = data.join(format!("staging-{name}-{stamp}"));
    let _ = std::fs::remove_dir_all(&staging);
    std::fs::create_dir_all(&staging).map_err(io(format!("Could not create {}", staging.display())))?;
    let locked_files = match stage(&staging, &files, options.engine_root, &carry) {
        Ok(locked) => locked,
        Err(error) => {
            let _ = std::fs::remove_dir_all(&staging);
            return Err(error);
        }
    };
    let trashed = if folder.exists() {
        let trash = free_trash(project, stamp, &name);
        let moved = trash.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::rename(&folder, &trash));
        if let Err(error) = moved {
            let _ = std::fs::remove_dir_all(&staging);
            return Err(Error::new(format!("Could not move the old {EXTENSIONS_DIR}/{name} aside (is a file in it open?): {error}. Nothing was changed.")));
        }
        Some(trash)
    } else {
        None
    };
    let placed = folder.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::rename(&staging, &folder));
    if let Err(error) = placed {
        if let Some(trash) = &trashed {
            let _ = std::fs::rename(trash, &folder);
        }
        let _ = std::fs::remove_dir_all(&staging);
        return Err(Error::new(format!("Could not place {EXTENSIONS_DIR}/{name}: {error}. Nothing was changed.")));
    }
    let previous = lock.packages.get(&name).map(|locked| locked.version.clone());
    lock.packages.insert(name.clone(), LockedPackage { version: version.version.clone(), crate_name: package.crate_name.clone(), source: options.source.to_string(), files: locked_files });
    lock.save(project).map_err(|error| Error::new(format!("{name} {} was installed, but {error}", version.version)))?;
    let _ = std::fs::remove_dir(&data);
    Ok(Installed { name, version: version.version.clone(), previous, folder, trashed, kept })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Removed {
    pub name: String,
    pub version: String,
    pub trashed: Option<PathBuf>,
}

pub fn remove(project: &Path, name: &str) -> Result<Removed> {
    if !valid_name(name) {
        return Err(Error::new(format!("{name:?} is not a package name.")));
    }
    let mut lock = Lockfile::load(project)?;
    let locked = lock
        .packages
        .remove(name)
        .ok_or_else(|| Error::new(format!("{name} wasn't installed from the package index (it is not in {EXTENSIONS_DIR}/{LOCK_FILE}).")))?;
    let folder = package_dir(project, name);
    let trashed = if folder.exists() {
        let trash = free_trash(project, stamp(), name);
        trash
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| std::fs::rename(&folder, &trash))
            .map_err(|error| Error::new(format!("Could not move {EXTENSIONS_DIR}/{name} to the trash (is a file in it open?): {error}")))?;
        Some(trash)
    } else {
        None
    };
    lock.save(project)?;
    Ok(Removed { name: name.to_string(), version: locked.version, trashed })
}
