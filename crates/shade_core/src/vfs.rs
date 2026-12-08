use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use parking_lot::{Mutex, RwLock};

use crate::instance::classes::FileStorageState;
use crate::instance::{ClassHandle, FileAsset, FileDirectory, Instance};
use crate::project::{MODEL_EXTENSION, ProjectError, load_model_bytes};
use crate::tasks::spawn_blocking;

const RESCAN_COOLDOWN: Duration = Duration::from_secs(1);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VfsEntry {
    pub path: String,
    pub parent: String,
    pub name: String,
    pub extension: String,
    pub is_dir: bool,
}

struct VfsInner {
    root: PathBuf,
    entries: RwLock<Arc<Vec<VfsEntry>>>,
    last_scan: Mutex<Option<Instant>>,
    scanning: AtomicBool,
}

#[derive(Clone)]
pub struct Vfs(Arc<VfsInner>);

impl Vfs {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        let vfs = Self::empty(root);
        vfs.rescan_now();
        vfs
    }

    pub fn empty(root: impl Into<PathBuf>) -> Self {
        Self(Arc::new(VfsInner {
            root: root.into(),
            entries: RwLock::new(Arc::new(Vec::new())),
            last_scan: Mutex::new(None),
            scanning: AtomicBool::new(false),
        }))
    }

    pub fn root(&self) -> &Path {
        &self.0.root
    }

    pub fn rescan_now(&self) {
        let entries = scan(&self.0.root);
        *self.0.entries.write() = Arc::new(entries);
        *self.0.last_scan.lock() = Some(Instant::now());
    }

    pub fn rescan_in_background(&self) {
        if self.0.scanning.swap(true, Ordering::SeqCst) {
            return;
        }
        let vfs = self.clone();
        spawn_blocking(move || {
            vfs.rescan_now();
            vfs.0.scanning.store(false, Ordering::SeqCst);
        });
    }

    pub fn entries(&self) -> Arc<Vec<VfsEntry>> {
        self.0.entries.read().clone()
    }

    fn refresh_on_miss(&self) {
        let stale = self.0.last_scan.lock().is_none_or(|last| last.elapsed() > RESCAN_COOLDOWN);
        if stale {
            self.rescan_in_background();
        }
    }

    pub fn child(&self, directory: &str, name: &str) -> Option<VfsEntry> {
        let entries = self.entries();
        let found = entries
            .iter()
            .filter(|entry| entry.parent == directory)
            .find(|entry| entry.name == name || entry.path.rsplit('/').next() == Some(name))
            .cloned();
        if found.is_none() {
            self.refresh_on_miss();
        }
        found
    }

    pub fn children(&self, directory: &str) -> Vec<VfsEntry> {
        self.entries().iter().filter(|entry| entry.parent == directory).cloned().collect()
    }

    pub fn find(&self, name: &str) -> Option<VfsEntry> {
        let normalized = name.replace('\\', "/");
        if normalized.starts_with(crate::sar::MOUNT_DIR) {
            return crate::sar::vfs_entry(&normalized);
        }
        let entries = self.entries();
        let found = entries
            .iter()
            .find(|entry| entry.path == normalized)
            .or_else(|| entries.iter().find(|entry| !entry.is_dir && entry.name == normalized))
            .cloned();
        if found.is_none() {
            self.refresh_on_miss();
        }
        found
    }

    pub fn absolute(&self, path: &str) -> PathBuf {
        self.0.root.join(path)
    }

    pub async fn read(&self, path: &str) -> io::Result<Vec<u8>> {
        let absolute = self.absolute(path);
        crate::tasks::spawn_blocking(move || crate::pack::read(&absolute)).await.map_err(io::Error::other)?
    }

    pub fn read_now(&self, path: &str) -> io::Result<Vec<u8>> {
        crate::pack::read(&self.absolute(path))
    }

    pub fn materialize(&self, entry: &VfsEntry) -> Result<Instance, ProjectError> {
        let instance = if entry.is_dir {
            FileDirectory::new(self.clone(), entry.path.clone()).into_instance()
        } else if entry.extension == MODEL_EXTENSION {
            load_model_bytes(&self.read_now(&entry.path)?)?
        } else if crate::mesh::is_model_path(&entry.path) {
            let model = crate::mesh::load_blocking(&self.root().join(&entry.path)).map_err(|error| ProjectError::Io(io::Error::other(error)))?;
            crate::mesh::import::build_asset(&entry.path, &entry.name, &model)
        } else {
            FileAsset::new(entry.path.clone()).into_instance()
        };
        instance.set_name_raw(entry.name.clone());
        instance.set_archivable_raw(false);
        Ok(instance)
    }
}

fn scan_packed(files: Vec<String>) -> Vec<VfsEntry> {
    let mut entries: Vec<VfsEntry> = Vec::new();
    let mut directories = std::collections::BTreeSet::new();
    for file in files {
        let mut parent = String::new();
        let segments: Vec<&str> = file.split('/').collect();
        for (index, segment) in segments.iter().enumerate() {
            let path = if parent.is_empty() { segment.to_string() } else { format!("{parent}/{segment}") };
            let last = index + 1 == segments.len();
            if !last && directories.insert(path.clone()) {
                entries.push(VfsEntry { path: path.clone(), parent: parent.clone(), name: segment.to_string(), extension: String::new(), is_dir: true });
            }
            if last {
                let as_path = Path::new(segment);
                let name = as_path.file_stem().map(|stem| stem.to_string_lossy().to_string()).unwrap_or_else(|| segment.to_string());
                let extension = as_path.extension().map(|ext| ext.to_string_lossy().to_lowercase()).unwrap_or_default();
                entries.push(VfsEntry { path: path.clone(), parent: parent.clone(), name, extension, is_dir: false });
            }
            parent = path;
        }
    }
    entries.sort_by(|a, b| a.path.cmp(&b.path));
    entries
}

pub const EXTENSION_ASSETS_DIR: &str = "assets";

pub fn extension_asset_crates(assets_root: &Path) -> Vec<(String, PathBuf)> {
    if assets_root.file_name().is_none_or(|name| name != crate::project::ASSETS_DIR) {
        return Vec::new();
    }
    let Some(project) = assets_root.parent() else {
        return Vec::new();
    };
    let mut crates: Vec<(String, PathBuf)> = std::fs::read_dir(project.join(crate::project::EXTENSIONS_DIR))
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| (entry.file_name().to_string_lossy().to_string(), entry.path().join(EXTENSION_ASSETS_DIR)))
        .filter(|(name, assets)| !name.starts_with('.') && assets.is_dir())
        .collect();
    crates.sort();
    crates
}

pub fn is_extension_asset(relative: &str) -> bool {
    let parts: Vec<&str> = relative.split('/').filter(|part| !part.is_empty()).collect();
    parts.len() >= 3 && parts[0] == crate::project::EXTENSIONS_DIR
}

pub fn extension_asset_file(path: &Path) -> Option<PathBuf> {
    use std::path::Component;
    let parts: Vec<Component> = path.components().collect();
    let assets = std::ffi::OsStr::new(crate::project::ASSETS_DIR);
    let extensions = std::ffi::OsStr::new(crate::project::EXTENSIONS_DIR);
    let index = (0..parts.len().saturating_sub(3))
        .rev()
        .find(|&index| parts[index] == Component::Normal(assets) && parts[index + 1] == Component::Normal(extensions))?;
    let Component::Normal(crate_name) = parts[index + 2] else {
        return None;
    };
    let rest = &parts[index + 3..];
    if rest.iter().any(|part| !matches!(part, Component::Normal(_))) {
        return None;
    }
    let mut file: PathBuf = parts[..index].iter().collect();
    file.push(extensions);
    file.push(crate_name);
    file.push(EXTENSION_ASSETS_DIR);
    file.extend(rest);
    file.exists().then_some(file)
}

pub fn modified(path: &Path) -> Option<std::time::SystemTime> {
    std::fs::metadata(path)
        .ok()
        .or_else(|| extension_asset_file(path).and_then(|file| std::fs::metadata(file).ok()))
        .and_then(|metadata| metadata.modified().ok())
}

fn scan(root: &Path) -> Vec<VfsEntry> {
    if let Some(files) = crate::pack::files_under(root) {
        return scan_packed(files);
    }
    let mut entries = Vec::new();
    scan_directory(root, String::new(), &mut entries);
    let crates = extension_asset_crates(root);
    if !crates.is_empty() {
        let mut known: std::collections::HashSet<String> = entries.iter().map(|entry| entry.path.clone()).collect();
        let folder = |path: String, parent: &str, name: &str| VfsEntry { path, parent: parent.to_string(), name: name.to_string(), extension: String::new(), is_dir: true };
        let base = crate::project::EXTENSIONS_DIR;
        let mut mounted = Vec::new();
        if known.insert(base.to_string()) {
            mounted.push(folder(base.to_string(), "", base));
        }
        for (name, directory) in crates {
            let prefix = format!("{base}/{name}");
            if known.insert(prefix.clone()) {
                mounted.push(folder(prefix.clone(), base, &name));
            }
            let mut found = Vec::new();
            scan_directory(&directory, prefix, &mut found);
            mounted.extend(found.into_iter().filter(|entry| known.insert(entry.path.clone())));
        }
        entries.extend(mounted);
    }
    entries.sort_by(|a, b| a.path.cmp(&b.path));
    entries
}

fn scan_directory(root: &Path, base: String, entries: &mut Vec<VfsEntry>) {
    let mut stack = vec![(root.to_path_buf(), base)];
    while let Some((directory, prefix)) = stack.pop() {
        let Ok(read_dir) = std::fs::read_dir(&directory) else {
            continue;
        };
        for item in read_dir.flatten() {
            let file_name = item.file_name().to_string_lossy().to_string();
            if file_name.starts_with('.') {
                continue;
            }
            let path = if prefix.is_empty() { file_name.clone() } else { format!("{prefix}/{file_name}") };
            let is_dir = item.file_type().map(|kind| kind.is_dir()).unwrap_or(false);
            let as_path = Path::new(&file_name);
            let name = if is_dir {
                file_name.clone()
            } else {
                as_path.file_stem().map(|stem| stem.to_string_lossy().to_string()).unwrap_or(file_name.clone())
            };
            let extension = as_path.extension().map(|ext| ext.to_string_lossy().to_lowercase()).unwrap_or_default();
            if is_dir {
                stack.push((item.path(), path.clone()));
            }
            entries.push(VfsEntry { path, parent: prefix.clone(), name, extension, is_dir });
        }
    }
}

pub fn storage_location(instance: &Instance) -> Option<(Vfs, String)> {
    instance
        .with_state(|state: &FileStorageState| state.vfs.clone().map(|vfs| (vfs, state.path.clone())))
        .flatten()
}

pub fn lookup(instance: &Instance, name: &str) -> Option<(Vfs, VfsEntry)> {
    let (vfs, directory) = storage_location(instance)?;
    let entry = vfs
        .child(&directory, name)
        .or_else(|| if directory.is_empty() { vfs.find(name) } else { None })?;
    Some((vfs, entry))
}

pub fn resolve_file_storage_child(storage: &Instance, name: &str) -> Option<Instance> {
    let (vfs, entry) = lookup(storage, name)?;
    match vfs.materialize(&entry) {
        Ok(instance) => {
            crate::gc::note(&instance, instance.subtree_size(crate::gc::WEIGHT_LIMIT), crate::gc::Reason::FileStorage);
            Some(instance)
        }
        Err(error) => {
            bevy::log::warn!("could not load asset {}: {error}", entry.path);
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("shade-vfs-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        for directory in ["assets/textures", "extensions/radar/assets/icons", "extensions/radar/assets/server", "extensions/radar/src", "extensions/plain/src"] {
            std::fs::create_dir_all(root.join(directory)).unwrap();
        }
        std::fs::write(root.join("assets/textures/brick.png"), b"brick").unwrap();
        std::fs::write(root.join("extensions/radar/assets/icons/blip.png"), b"blip").unwrap();
        std::fs::write(root.join("extensions/radar/assets/server/table.json"), b"{}").unwrap();
        root
    }

    #[test]
    fn extension_assets_mount_under_extensions() {
        let root = project("mount");
        let vfs = Vfs::new(root.join("assets"));
        let paths: Vec<String> = vfs.entries().iter().map(|entry| entry.path.clone()).collect();
        for expected in ["textures/brick.png", "extensions", "extensions/radar", "extensions/radar/icons", "extensions/radar/icons/blip.png", "extensions/radar/server/table.json"] {
            assert!(paths.iter().any(|path| path == expected), "missing {expected}: {paths:?}");
        }
        assert!(!paths.iter().any(|path| path.starts_with("extensions/plain")), "{paths:?}");
        let blip = vfs.find("extensions/radar/icons/blip.png").unwrap();
        assert_eq!((blip.name.as_str(), blip.extension.as_str(), blip.parent.as_str()), ("blip", "png", "extensions/radar/icons"));
        assert_eq!(vfs.read_now("extensions/radar/icons/blip.png").unwrap(), b"blip");
        assert!(crate::pack::exists(&root.join("assets/extensions/radar/icons/blip.png")));
        assert!(!crate::pack::exists(&root.join("assets/extensions/radar/icons/missing.png")));
        assert_eq!(crate::pack::read(&root.join("assets/extensions/radar/server/table.json")).unwrap(), b"{}");
        assert_eq!(crate::extension::asset_file(&root, "radar", "icons/blip.png"), root.join("assets").join("extensions").join("radar").join("icons").join("blip.png"));
        assert_eq!(crate::extension::asset_path("radar", "/icons/blip.png"), "extensions/radar/icons/blip.png");
        assert!(modified(&root.join("assets/extensions/radar/icons/blip.png")).is_some());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn real_assets_win_and_paths_cannot_escape() {
        let root = project("shadow");
        std::fs::create_dir_all(root.join("assets/extensions/radar/icons")).unwrap();
        std::fs::write(root.join("assets/extensions/radar/icons/blip.png"), b"project copy").unwrap();
        assert_eq!(crate::pack::read(&root.join("assets/extensions/radar/icons/blip.png")).unwrap(), b"project copy");
        let vfs = Vfs::new(root.join("assets"));
        assert_eq!(vfs.entries().iter().filter(|entry| entry.path == "extensions/radar/icons/blip.png").count(), 1);
        assert!(extension_asset_file(&root.join("assets/extensions/radar/../radar/server/table.json")).is_none());
        assert!(extension_asset_file(&root.join("assets/extensions/radar")).is_none());
        assert!(extension_asset_file(&root.join("other/extensions/radar/server/table.json")).is_none());
        assert!(extension_asset_file(&root.join("assets/extensions/radar/server/table.json")).is_some());
        assert!(Vfs::new(root.join("extensions")).entries().iter().all(|entry| !entry.path.starts_with("extensions/")));
        assert!(is_extension_asset("extensions/radar/icons/blip.png"));
        assert!(!is_extension_asset("extensions/readme.txt"));
        assert!(!is_extension_asset("textures/brick.png"));
        let _ = std::fs::remove_dir_all(&root);
    }
}
