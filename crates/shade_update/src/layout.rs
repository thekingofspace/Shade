use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::platform::Platform;

pub const BIN: &str = "bin";
pub const CLI: &str = "cli";
pub const SOURCE: &str = "source";
pub const VERSION_FILE: &str = "version";
pub const RECORD_FILE: &str = "install.json";
pub const ICON_FILE: &str = "shade-studio.ico";
pub const STAGING: &str = ".staging";
pub const TRASH: &str = ".trash";
pub const STUDIO: &str = "shade_studio";
pub const INSTALLER: &str = "shade_installer";
pub const SAR: &str = "shade-sar";
const REMEMBERED_FILE: &str = "install.json";

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct InstallRecord {
    pub version: String,
    pub tag: String,
    pub installed_at: u64,
    pub source: String,
    pub shortcuts: Vec<PathBuf>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub studio: Option<bool>,
    pub sar: bool,
    pub sar_version: String,
}

impl InstallRecord {
    pub fn has_studio(&self) -> bool {
        self.studio.unwrap_or(!self.version.is_empty())
    }

    pub fn clear_studio(&mut self) {
        self.studio = Some(false);
        self.version.clear();
        self.tag.clear();
        self.source.clear();
        self.shortcuts.clear();
    }

    pub fn clear_sar(&mut self) {
        self.sar = false;
        self.sar_version.clear();
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Components {
    pub studio: Option<String>,
    pub sar: Option<String>,
}

impl Components {
    pub fn any(&self) -> bool {
        self.studio.is_some() || self.sar.is_some()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct InstallDir {
    pub root: PathBuf,
}

fn env_path(name: &str) -> Option<PathBuf> {
    std::env::var_os(name).filter(|value| !value.is_empty()).map(PathBuf::from)
}

pub(crate) fn home() -> Option<PathBuf> {
    env_path("HOME").or_else(|| env_path("USERPROFILE"))
}

pub(crate) fn data_home() -> Option<PathBuf> {
    env_path("XDG_DATA_HOME").filter(|path| path.is_absolute()).or_else(|| home().map(|home| home.join(".local").join("share")))
}

pub(crate) fn write_atomic(path: &Path, contents: &[u8]) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut temporary = path.as_os_str().to_owned();
    temporary.push(".tmp");
    let temporary = PathBuf::from(temporary);
    fs::write(&temporary, contents)?;
    fs::rename(&temporary, path)
}

pub(crate) fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|duration| duration.as_secs()).unwrap_or_default()
}

impl InstallDir {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn platform_default_root() -> Option<PathBuf> {
        if cfg!(windows) {
            env_path("LOCALAPPDATA").map(|path| path.join("Shade"))
        } else {
            data_home().map(|path| path.join("shade"))
        }
    }

    pub fn preferred_root() -> Option<PathBuf> {
        if let Some(root) = env_path("SHADE_INSTALL_DIR") {
            return Some(root);
        }
        if let Some(root) = remembered_root()
            && Self::new(&root).is_installed()
        {
            return Some(root);
        }
        Self::platform_default_root()
    }

    pub fn bin(&self) -> PathBuf {
        self.root.join(BIN)
    }

    pub fn source(&self) -> PathBuf {
        self.root.join(SOURCE)
    }

    pub fn studio(&self) -> PathBuf {
        self.bin().join(Platform::current().executable(STUDIO))
    }

    pub fn installer(&self) -> PathBuf {
        self.bin().join(Platform::current().executable(INSTALLER))
    }

    pub fn cli(&self) -> PathBuf {
        self.root.join(CLI)
    }

    pub fn sar_folder(&self) -> PathBuf {
        self.root.join(Platform::current().sar_folder())
    }

    pub fn sar(&self) -> PathBuf {
        self.sar_folder().join(Platform::current().executable(SAR))
    }

    pub fn version_file(&self) -> PathBuf {
        self.root.join(VERSION_FILE)
    }

    pub fn record_file(&self) -> PathBuf {
        self.root.join(RECORD_FILE)
    }

    pub fn icon(&self) -> PathBuf {
        self.root.join(ICON_FILE)
    }

    pub fn staging(&self) -> PathBuf {
        self.root.join(STAGING)
    }

    pub fn trash(&self) -> PathBuf {
        self.root.join(TRASH)
    }

    fn file_version(&self) -> Option<String> {
        fs::read_to_string(self.version_file()).ok().map(|text| text.trim().to_string()).filter(|text| !text.is_empty())
    }

    pub fn version(&self) -> Option<String> {
        let record = self.record();
        if record.as_ref().and_then(|record| record.studio) == Some(false) {
            return None;
        }
        self.file_version().or_else(|| record.map(|record| record.version).filter(|version| !version.is_empty()))
    }

    pub fn record(&self) -> Option<InstallRecord> {
        let bytes = fs::read(self.record_file()).ok()?;
        serde_json::from_slice(bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&bytes)).ok()
    }

    pub fn current_record(&self) -> InstallRecord {
        let mut record = self.record().unwrap_or_default();
        if record.studio.is_none() {
            record.studio = Some(self.version_file().is_file() || !record.version.is_empty() || self.has_studio());
        }
        if record.studio == Some(true)
            && let Some(version) = self.file_version()
        {
            if !crate::version::same(&version, &record.tag) {
                record.tag = format!("v{}", crate::version::normalize(&version));
            }
            record.version = version;
        }
        if !record.sar {
            record.sar_version.clear();
        }
        record
    }

    pub fn components(&self) -> Components {
        let record = self.current_record();
        Components { studio: record.has_studio().then(|| record.version.clone()), sar: record.sar.then(|| record.sar_version.clone()) }
    }

    pub fn write_record(&self, record: &InstallRecord) -> io::Result<()> {
        let bytes = serde_json::to_vec_pretty(record).map_err(io::Error::other)?;
        write_atomic(&self.record_file(), &bytes)?;
        if !record.has_studio() {
            match fs::remove_file(self.version_file()) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
                _ => return Ok(()),
            }
        }
        if record.version.is_empty() {
            return Ok(());
        }
        write_atomic(&self.version_file(), format!("{}\n", record.version).as_bytes())
    }

    pub fn has_studio(&self) -> bool {
        self.studio().is_file()
    }

    pub fn is_installed(&self) -> bool {
        self.version_file().is_file() || self.record_file().is_file() || self.has_studio()
    }

    pub fn from_executable(executable: &Path) -> Result<Self, String> {
        let executable = executable.canonicalize().unwrap_or_else(|_| executable.to_path_buf());
        let bin = executable.parent().ok_or_else(|| String::from("Studio's own folder could not be found."))?;
        let folder = bin.display().to_string();
        let not_installed = || format!("Updates are managed by your build. This Studio runs from {folder}, which is not a Shade install, so there is nothing safe to replace.");
        if bin.file_name().and_then(|name| name.to_str()) != Some(BIN) {
            return Err(not_installed());
        }
        let install = Self::new(bin.parent().ok_or_else(not_installed)?);
        if !(install.version_file().is_file() || install.record_file().is_file()) || !install.source().is_dir() {
            return Err(not_installed());
        }
        for folder in [&install.root, &install.bin()] {
            if let Err(error) = probe_writable(folder) {
                return Err(format!("Updates are managed outside Studio here: {error}"));
            }
        }
        Ok(install)
    }

    pub fn clean_trash(&self) {
        if self.trash().exists() {
            let _ = fs::remove_dir_all(self.trash());
        }
    }

    pub fn clean_staging(&self) {
        let _ = crate::replace::remove_tree(&self.staging());
    }

    pub fn clean_leftovers(&self) {
        for folder in [self.trash(), self.staging()] {
            if folder.exists() {
                let _ = fs::remove_dir_all(&folder);
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FolderState {
    Missing,
    Empty,
    Installed { version: Option<String> },
    Occupied { conflicts: Vec<String> },
    NotDirectory,
    Unreadable(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FolderCheck {
    pub state: FolderState,
    pub writable: Result<(), String>,
}

impl FolderCheck {
    pub fn blocked(&self) -> Option<String> {
        if let Err(error) = &self.writable {
            return Some(error.clone());
        }
        match &self.state {
            FolderState::NotDirectory => Some(String::from("This path is a file, not a folder.")),
            FolderState::Unreadable(error) => Some(format!("This folder can't be read: {error}")),
            FolderState::Occupied { conflicts } if !conflicts.is_empty() => Some(format!(
                "This folder already has {} that Shade didn't create. Choose an empty folder or a new subfolder.",
                conflicts.join(" and ")
            )),
            _ => None,
        }
    }

    pub fn needs_confirmation(&self) -> bool {
        matches!(&self.state, FolderState::Occupied { conflicts } if conflicts.is_empty())
    }
}

fn probe_writable(folder: &Path) -> Result<(), String> {
    let probe = folder.join(format!(".shade-write-test-{}-{}", std::process::id(), now()));
    fs::create_dir(&probe).map_err(|error| format!("Can't write to {}: {error}", folder.display()))?;
    let _ = fs::remove_dir(&probe);
    Ok(())
}

pub fn check_folder(root: &Path) -> FolderCheck {
    if root.as_os_str().is_empty() || !root.is_absolute() {
        return FolderCheck { state: FolderState::Missing, writable: Err(String::from("Enter a full folder path.")) };
    }
    match fs::metadata(root) {
        Ok(metadata) if !metadata.is_dir() => FolderCheck { state: FolderState::NotDirectory, writable: Ok(()) },
        Ok(_) => {
            let install = InstallDir::new(root);
            let state = if install.is_installed() {
                FolderState::Installed { version: install.version() }
            } else {
                match fs::read_dir(root) {
                    Err(error) => FolderState::Unreadable(error.to_string()),
                    Ok(mut entries) => {
                        if entries.next().is_none() {
                            FolderState::Empty
                        } else {
                            let conflicts = [BIN, CLI, SOURCE, VERSION_FILE, RECORD_FILE, ICON_FILE]
                                .into_iter()
                                .filter(|name| root.join(name).exists())
                                .map(|name| format!("a {name} {}", if root.join(name).is_dir() { "folder" } else { "file" }))
                                .collect();
                            FolderState::Occupied { conflicts }
                        }
                    }
                }
            };
            FolderCheck { state, writable: probe_writable(root) }
        }
        Err(_) => {
            let ancestor = root.ancestors().skip(1).find(|ancestor| ancestor.exists());
            let writable = match ancestor {
                Some(ancestor) if ancestor.is_dir() => probe_writable(ancestor),
                Some(ancestor) => Err(format!("{} is a file, so the folder can't be created.", ancestor.display())),
                None => Err(String::from("No part of this path exists.")),
            };
            FolderCheck { state: FolderState::Missing, writable }
        }
    }
}

pub fn ensure_writable(root: &Path) -> crate::Result<()> {
    fs::create_dir_all(root).map_err(|error| crate::Error::new(format!("Can't create {}: {error}", root.display())))?;
    probe_writable(root).map_err(crate::Error::new)
}

pub fn installer_config_dir() -> Option<PathBuf> {
    if let Some(path) = env_path("SHADE_INSTALLER_CONFIG") {
        return Some(path);
    }
    if cfg!(windows) {
        env_path("APPDATA").map(|path| path.join("ShadeInstaller"))
    } else {
        env_path("XDG_CONFIG_HOME")
            .filter(|path| path.is_absolute())
            .or_else(|| home().map(|home| home.join(".config")))
            .map(|path| path.join("shade-installer"))
    }
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Remembered {
    root: Option<PathBuf>,
}

pub fn remembered_root() -> Option<PathBuf> {
    let path = installer_config_dir()?.join(REMEMBERED_FILE);
    let remembered: Remembered = serde_json::from_slice(&fs::read(path).ok()?).ok()?;
    remembered.root
}

pub fn remember_root(root: Option<&Path>) -> io::Result<()> {
    let Some(directory) = installer_config_dir() else {
        return Ok(());
    };
    let bytes = serde_json::to_vec_pretty(&Remembered { root: root.map(Path::to_path_buf) }).map_err(io::Error::other)?;
    write_atomic(&directory.join(REMEMBERED_FILE), &bytes)
}
