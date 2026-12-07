use std::collections::BTreeSet;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};

pub const SCHEMA: u32 = 1;
pub const INDEX_FILE: &str = "index.json";
pub const MANIFEST_FILE: &str = "shade-package.json";
pub const PLATFORMS: &[&str] = &["linux", "windows"];
pub const MAX_FILE_SIZE: u64 = 16 * 1024 * 1024;
pub const MAX_PACKAGE_SIZE: u64 = 64 * 1024 * 1024;
pub const MAX_FILES: usize = 2000;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Index {
    pub schema: u32,
    #[serde(default)]
    pub packages: Vec<Package>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Package {
    pub name: String,
    pub display_name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub license: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub homepage: String,
    pub path: String,
    #[serde(rename = "crate")]
    pub crate_name: String,
    pub latest: String,
    pub versions: Vec<PackageVersion>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackageVersion {
    pub version: String,
    pub min_shade: String,
    pub platforms: Vec<String>,
    #[serde(default, rename = "ref", skip_serializing_if = "Option::is_none")]
    pub git_ref: Option<String>,
    pub files: Vec<PackageFile>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackageFile {
    pub path: String,
    pub size: u64,
    pub sha256: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PackageManifest {
    pub name: String,
    pub display_name: String,
    pub description: String,
    pub author: String,
    pub license: String,
    pub tags: Vec<String>,
    pub homepage: String,
    pub min_shade: String,
    pub platforms: Vec<String>,
}

pub fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name.starts_with(|character: char| character.is_ascii_lowercase() || character.is_ascii_digit())
        && name.chars().all(|character| character.is_ascii_lowercase() || character.is_ascii_digit() || character == '-' || character == '_')
}

fn reserved_on_windows(component: &str) -> bool {
    let stem = component.split('.').next().unwrap_or(component).to_ascii_uppercase();
    matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (stem.len() == 4 && (stem.starts_with("COM") || stem.starts_with("LPT")) && stem.as_bytes()[3].is_ascii_digit())
}

pub fn valid_file_path(path: &str) -> bool {
    if path.is_empty() || path.len() > 240 || path.starts_with('/') {
        return false;
    }
    let components: Vec<&str> = path.split('/').collect();
    if components.first() == Some(&"target") || components.len() > 16 {
        return false;
    }
    components.iter().all(|component| {
        !component.is_empty()
            && !component.starts_with('.')
            && !component.ends_with(' ')
            && !component.ends_with('.')
            && !reserved_on_windows(component)
            && component.chars().all(|character| !character.is_control() && !matches!(character, '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|'))
    })
}

pub fn is_sha256(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn valid_ref(text: &str) -> bool {
    !text.is_empty() && text.len() <= 64 && text.chars().all(|character| character.is_ascii_alphanumeric() || matches!(character, '.' | '-' | '_'))
}

impl Index {
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let value: serde_json::Value = serde_json::from_slice(bytes).map_err(|error| Error::new(format!("The package index is not valid JSON: {error}")))?;
        let schema = value.get("schema").and_then(serde_json::Value::as_u64).unwrap_or(0);
        if schema > u64::from(SCHEMA) {
            return Err(Error::new(format!("The package index uses format {schema}, but this Shade reads format {SCHEMA}. Update Shade to see these packages.")));
        }
        if schema != u64::from(SCHEMA) {
            return Err(Error::new(format!("The package index has no supported \"schema\" (found {schema}, expected {SCHEMA}).")));
        }
        let index: Index = serde_json::from_value(value).map_err(|error| Error::new(format!("The package index is malformed: {error}")))?;
        index.validate()?;
        Ok(index)
    }

    pub fn validate(&self) -> Result<()> {
        let mut names = BTreeSet::new();
        for package in &self.packages {
            package.validate()?;
            if !names.insert(package.name.as_str()) {
                return Err(Error::new(format!("The package index lists {} twice.", package.name)));
            }
        }
        Ok(())
    }

    pub fn to_json(&self) -> String {
        let mut text = serde_json::to_string_pretty(self).unwrap_or_default();
        text.push('\n');
        text
    }

    pub fn find(&self, name: &str) -> Option<&Package> {
        self.packages.iter().find(|package| package.name == name)
    }

    pub fn tags(&self) -> Vec<String> {
        let tags: BTreeSet<&String> = self.packages.iter().flat_map(|package| &package.tags).collect();
        tags.into_iter().cloned().collect()
    }
}

impl Package {
    pub fn validate(&self) -> Result<()> {
        let name = &self.name;
        if !valid_name(name) {
            return Err(Error::new(format!("Package name {name:?} is not allowed: use lowercase letters, digits, - and _.")));
        }
        if !valid_file_path(&self.path) {
            return Err(Error::new(format!("Package {name} has an unsafe folder path {:?}.", self.path)));
        }
        if self.crate_name.is_empty() || !self.crate_name.chars().all(|character| character.is_ascii_alphanumeric() || character == '_' || character == '-') {
            return Err(Error::new(format!("Package {name} has an invalid crate name {:?}.", self.crate_name)));
        }
        if self.versions.is_empty() {
            return Err(Error::new(format!("Package {name} lists no versions.")));
        }
        let mut seen = BTreeSet::new();
        for version in &self.versions {
            version.validate(name)?;
            if !seen.insert(crate::version::normalize(&version.version)) {
                return Err(Error::new(format!("Package {name} lists version {} twice.", version.version)));
            }
        }
        let latest = self.latest_version().ok_or_else(|| Error::new(format!("Package {name} says its latest version is {}, but that version is not listed.", self.latest)))?;
        if latest.git_ref.is_some() {
            return Err(Error::new(format!("Package {name}: the latest version must be served from the index folder, not a git ref.")));
        }
        Ok(())
    }

    pub fn version(&self, version: &str) -> Option<&PackageVersion> {
        self.versions.iter().find(|candidate| crate::version::same(&candidate.version, version))
    }

    pub fn latest_version(&self) -> Option<&PackageVersion> {
        self.version(&self.latest)
    }

    pub fn matches(&self, query: &str, tag: Option<&str>) -> bool {
        if let Some(tag) = tag
            && !self.tags.iter().any(|candidate| candidate.eq_ignore_ascii_case(tag))
        {
            return false;
        }
        let query = query.trim().to_lowercase();
        query.is_empty()
            || query.split_whitespace().all(|word| {
                [&self.name, &self.display_name, &self.description, &self.author].iter().any(|field| field.to_lowercase().contains(word))
                    || self.tags.iter().any(|tag| tag.to_lowercase().contains(word))
            })
    }
}

impl PackageVersion {
    fn validate(&self, name: &str) -> Result<()> {
        if crate::version::parse(&self.version).is_none() {
            return Err(Error::new(format!("Package {name} has a version {:?} that is not semver.", self.version)));
        }
        if !self.min_shade.is_empty() && crate::version::parse(&self.min_shade).is_none() {
            return Err(Error::new(format!("Package {name} {} has a min_shade {:?} that is not semver.", self.version, self.min_shade)));
        }
        if let Some(platform) = self.platforms.iter().find(|platform| !PLATFORMS.contains(&platform.as_str())) {
            return Err(Error::new(format!("Package {name} {} lists an unknown platform {platform:?}.", self.version)));
        }
        if let Some(git_ref) = &self.git_ref
            && !valid_ref(git_ref)
        {
            return Err(Error::new(format!("Package {name} {} has an invalid ref {git_ref:?}.", self.version)));
        }
        if self.files.is_empty() || self.files.len() > MAX_FILES {
            return Err(Error::new(format!("Package {name} {} must list between 1 and {MAX_FILES} files.", self.version)));
        }
        let mut paths = BTreeSet::new();
        let mut total = 0u64;
        for file in &self.files {
            if !valid_file_path(&file.path) {
                return Err(Error::new(format!("Package {name} {} lists an unsafe file path {:?}.", self.version, file.path)));
            }
            if !is_sha256(&file.sha256) {
                return Err(Error::new(format!("Package {name} {}: {} has no valid lowercase SHA-256.", self.version, file.path)));
            }
            if file.size > MAX_FILE_SIZE {
                return Err(Error::new(format!("Package {name} {}: {} is larger than {} MB.", self.version, file.path, MAX_FILE_SIZE / 1024 / 1024)));
            }
            if !paths.insert(file.path.to_ascii_lowercase()) {
                return Err(Error::new(format!("Package {name} {} lists {} twice (paths are compared without case).", self.version, file.path)));
            }
            total += file.size;
        }
        if total > MAX_PACKAGE_SIZE {
            return Err(Error::new(format!("Package {name} {} is larger than {} MB.", self.version, MAX_PACKAGE_SIZE / 1024 / 1024)));
        }
        if !self.files.iter().any(|file| file.path == "Cargo.toml") {
            return Err(Error::new(format!("Package {name} {} has no Cargo.toml.", self.version)));
        }
        Ok(())
    }

    pub fn supports(&self, platform: &str) -> bool {
        self.platforms.is_empty() || self.platforms.iter().any(|candidate| candidate == platform)
    }

    pub fn incompatibility(&self, shade_version: &str, platform: &str) -> Option<String> {
        if !self.min_shade.is_empty() && crate::version::is_newer(&self.min_shade, shade_version) {
            return Some(format!("needs Shade {} or newer (this is {})", crate::version::normalize(&self.min_shade), crate::version::normalize(shade_version)));
        }
        if !self.supports(platform) {
            return Some(format!("doesn't support {platform} (only {})", self.platforms.join(", ")));
        }
        None
    }

    pub fn total_size(&self) -> u64 {
        self.files.iter().map(|file| file.size).sum()
    }
}

pub fn current_platform() -> &'static str {
    if cfg!(windows) { "windows" } else { "linux" }
}

pub fn manifest_value(text: &str, section: &str, key: &str) -> Option<String> {
    let mut inside = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            inside = line == format!("[{section}]");
            continue;
        }
        if !inside {
            continue;
        }
        let Some((name, value)) = line.split_once('=') else {
            continue;
        };
        if name.trim() == key {
            let value = value.trim();
            let value = value.split_once(" #").map_or(value, |(value, _)| value).trim();
            return Some(value.trim_matches('"').trim_matches('\'').to_string());
        }
    }
    None
}

pub struct Generated {
    pub index: Index,
    pub warnings: Vec<String>,
}

fn collect_files(directory: &Path, prefix: &str, files: &mut Vec<PackageFile>) -> Result<()> {
    let mut entries: Vec<_> = std::fs::read_dir(directory).map_err(|error| Error::new(format!("Could not read {}: {error}", directory.display())))?.flatten().collect();
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with('.') || (prefix.is_empty() && (name == "target" || name == "Cargo.lock")) {
            continue;
        }
        let relative = if prefix.is_empty() { name } else { format!("{prefix}/{name}") };
        let path = entry.path();
        if path.is_dir() {
            collect_files(&path, &relative, files)?;
        } else if path.is_file() {
            let bytes = std::fs::read(&path).map_err(|error| Error::new(format!("Could not read {}: {error}", path.display())))?;
            files.push(PackageFile { path: relative, size: bytes.len() as u64, sha256: crate::checksum::sha256_bytes(&bytes) });
        }
    }
    Ok(())
}

pub fn read_package(directory: &Path) -> Result<(PackageManifest, String, String, Vec<PackageFile>)> {
    let folder = directory.file_name().map(|name| name.to_string_lossy().to_string()).unwrap_or_default();
    let manifest_path = directory.join(MANIFEST_FILE);
    let bytes = std::fs::read(&manifest_path).map_err(|error| Error::new(format!("{folder}: could not read {MANIFEST_FILE}: {error}")))?;
    let manifest: PackageManifest = serde_json::from_slice(&bytes).map_err(|error| Error::new(format!("{folder}/{MANIFEST_FILE} is not valid: {error}")))?;
    if manifest.name != folder {
        return Err(Error::new(format!("{folder}/{MANIFEST_FILE} names the package {:?}; it must match the folder name.", manifest.name)));
    }
    let cargo = std::fs::read_to_string(directory.join("Cargo.toml")).map_err(|error| Error::new(format!("{folder}: could not read Cargo.toml: {error}")))?;
    let version = manifest_value(&cargo, "package", "version").ok_or_else(|| Error::new(format!("{folder}/Cargo.toml has no [package] version.")))?;
    let crate_name = manifest_value(&cargo, "package", "name").ok_or_else(|| Error::new(format!("{folder}/Cargo.toml has no [package] name.")))?;
    let mut files = Vec::new();
    collect_files(directory, "", &mut files)?;
    Ok((manifest, version, crate_name, files))
}

pub fn generate(root: &Path, previous: Option<&Index>, history: &mut dyn FnMut(&str, &PackageVersion) -> Option<String>) -> Result<Generated> {
    let mut warnings = Vec::new();
    let mut packages = Vec::new();
    let mut folders: Vec<_> = std::fs::read_dir(root).map_err(|error| Error::new(format!("Could not read {}: {error}", root.display())))?.flatten().filter(|entry| entry.path().is_dir()).collect();
    folders.sort_by_key(|entry| entry.file_name());
    for entry in folders {
        let folder = entry.file_name().to_string_lossy().to_string();
        if folder.starts_with('.') || folder == "target" {
            continue;
        }
        if !entry.path().join(MANIFEST_FILE).is_file() {
            warnings.push(format!("{folder}: skipped, it has no {MANIFEST_FILE}"));
            continue;
        }
        let (manifest, version, crate_name, files) = read_package(&entry.path())?;
        let platforms = if manifest.platforms.is_empty() { PLATFORMS.iter().map(|platform| platform.to_string()).collect() } else { manifest.platforms.clone() };
        let current = PackageVersion { version: version.clone(), min_shade: manifest.min_shade.clone(), platforms, git_ref: None, files };
        let mut versions = vec![current.clone()];
        if let Some(old) = previous.and_then(|index| index.find(&manifest.name)) {
            for listed in &old.versions {
                if crate::version::same(&listed.version, &version) {
                    if listed.git_ref.is_none() && listed.files != current.files {
                        warnings.push(format!("{}: files changed but the version is still {version}; installed copies won't be offered an update", manifest.name));
                    }
                    continue;
                }
                if listed.git_ref.is_some() {
                    versions.push(listed.clone());
                    continue;
                }
                match history(&old.path, listed) {
                    Some(git_ref) => versions.push(PackageVersion { git_ref: Some(git_ref), ..listed.clone() }),
                    None => warnings.push(format!("{} {}: dropped from the versions list, no git commit holds exactly those files", manifest.name, listed.version)),
                }
            }
        }
        versions.sort_by(|a, b| match (crate::version::parse(&b.version), crate::version::parse(&a.version)) {
            (Some(b), Some(a)) => b.cmp(&a),
            _ => b.version.cmp(&a.version),
        });
        let package = Package {
            name: manifest.name.clone(),
            display_name: if manifest.display_name.is_empty() { manifest.name.clone() } else { manifest.display_name.clone() },
            description: manifest.description,
            author: manifest.author,
            license: manifest.license,
            tags: manifest.tags,
            homepage: manifest.homepage,
            path: folder,
            crate_name,
            latest: version,
            versions,
        };
        package.validate()?;
        packages.push(package);
    }
    let index = Index { schema: SCHEMA, packages };
    index.validate()?;
    Ok(Generated { index, warnings })
}
