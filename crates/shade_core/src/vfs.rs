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

fn scan(root: &Path) -> Vec<VfsEntry> {
    if let Some(files) = crate::pack::files_under(root) {
        return scan_packed(files);
    }
    let mut entries = Vec::new();
    let mut stack = vec![(root.to_path_buf(), String::new())];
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
    entries.sort_by(|a, b| a.path.cmp(&b.path));
    entries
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
