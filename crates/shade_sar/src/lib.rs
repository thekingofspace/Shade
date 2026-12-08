pub mod folder;
mod tree;

use std::collections::BTreeMap;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use serde::{Deserialize, Serialize};

pub const MAGIC: &[u8; 4] = b"SSAR";
pub const FORMAT_VERSION: u16 = 1;
pub const EXTENSION: &str = "sar";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const HEADER_LEN: usize = 16;
const MAX_INDEX: usize = 64 * 1024 * 1024;
const MAX_ENTRY: u64 = 512 * 1024 * 1024;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Manifest {
    pub name: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub entry_point: Vec<String>,
    #[serde(default)]
    pub shade_version: String,
    #[serde(default)]
    pub writer: String,
    #[serde(default)]
    pub format_version: u16,
}

impl Manifest {
    pub fn entry_point_path(&self) -> String {
        self.entry_point.join("/")
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
struct Entry {
    offset: u64,
    stored: u64,
    size: u64,
    crc32: u32,
    #[serde(default)]
    lz4: bool,
}

#[derive(Serialize, Deserialize)]
struct Index {
    manifest: Manifest,
    tree: Entry,
    #[serde(default)]
    scripts: BTreeMap<String, Entry>,
    #[serde(default)]
    assets: BTreeMap<String, Entry>,
}

#[derive(Clone, Debug, Default)]
pub struct Contents {
    pub manifest: Manifest,
    pub tree: Vec<u8>,
    pub scripts: BTreeMap<String, Vec<u8>>,
    pub assets: BTreeMap<String, Vec<u8>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntryKind {
    Tree,
    Script,
    Asset,
}

impl EntryKind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Tree => "tree",
            Self::Script => "script",
            Self::Asset => "asset",
        }
    }
}

#[derive(Clone, Debug)]
pub struct EntryInfo {
    pub kind: EntryKind,
    pub path: String,
    pub size: u64,
    pub stored: u64,
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut hasher = crc32fast::Hasher::new();
    hasher.update(bytes);
    hasher.finalize()
}

pub fn fnv64(bytes: &[u8], seed: u64) -> u64 {
    bytes.iter().fold(seed, |hash, byte| (hash ^ *byte as u64).wrapping_mul(0x0100_0000_01b3))
}

pub const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

pub fn safe_path(path: &str, allow_hidden: bool) -> bool {
    !path.is_empty()
        && !path.starts_with('/')
        && !path.contains(['\\', ':', '\0'])
        && path.split('/').all(|part| !part.is_empty() && part != "." && part != ".." && (allow_hidden || !part.starts_with('.')))
}

fn add_blob(data: &mut Vec<u8>, bytes: &[u8]) -> Entry {
    let compressed = lz4_flex::block::compress(bytes);
    let lz4 = compressed.len() < bytes.len();
    let stored: &[u8] = if lz4 { &compressed } else { bytes };
    let entry = Entry { offset: data.len() as u64, stored: stored.len() as u64, size: bytes.len() as u64, crc32: crc32(bytes), lz4 };
    data.extend_from_slice(stored);
    entry
}

pub fn encode(contents: &Contents) -> Result<Vec<u8>, String> {
    if let Some(bad) = contents.scripts.keys().find(|key| !safe_path(key, true)) {
        return Err(format!("unsafe script path {bad}"));
    }
    if let Some(bad) = contents.assets.keys().find(|key| !safe_path(key, false)) {
        return Err(format!("unsafe asset path {bad}: asset paths can't be absolute, climb with .. or contain hidden parts"));
    }
    let mut data = Vec::new();
    let tree = add_blob(&mut data, &contents.tree);
    let scripts = contents.scripts.iter().map(|(path, source)| (path.clone(), add_blob(&mut data, source))).collect();
    let assets = contents.assets.iter().map(|(path, bytes)| (path.clone(), add_blob(&mut data, bytes))).collect();
    let manifest = Manifest { format_version: FORMAT_VERSION, ..contents.manifest.clone() };
    let index = serde_json::to_vec(&Index { manifest, tree, scripts, assets }).map_err(|error| error.to_string())?;
    let index = lz4_flex::compress_prepend_size(&index);
    if index.len() > MAX_INDEX {
        return Err(String::from("the SAR index is too large"));
    }
    let mut out = Vec::with_capacity(HEADER_LEN + index.len() + data.len());
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&FORMAT_VERSION.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&(index.len() as u32).to_le_bytes());
    out.extend_from_slice(&crc32(&index).to_le_bytes());
    out.extend_from_slice(&index);
    out.extend_from_slice(&data);
    Ok(out)
}

pub fn write(path: &Path, contents: &Contents) -> Result<usize, String> {
    let bytes = encode(contents)?;
    if let Some(parent) = path.parent().filter(|parent| !parent.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent).map_err(|error| format!("could not create {}: {error}", parent.display()))?;
    }
    let mut temporary = path.as_os_str().to_owned();
    temporary.push(".partial");
    let temporary = PathBuf::from(temporary);
    std::fs::write(&temporary, &bytes).map_err(|error| format!("could not write {}: {error}", temporary.display()))?;
    std::fs::rename(&temporary, path).map_err(|error| {
        let _ = std::fs::remove_file(&temporary);
        format!("could not write {}: {error}", path.display())
    })?;
    Ok(bytes.len())
}

pub fn is_sar(bytes: &[u8]) -> bool {
    bytes.starts_with(MAGIC)
}

pub struct Archive {
    id: String,
    file: PathBuf,
    manifest: Manifest,
    tree: Entry,
    scripts: BTreeMap<String, Entry>,
    assets: BTreeMap<String, Entry>,
    data_start: u64,
    reads: AtomicUsize,
}

impl std::fmt::Debug for Archive {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Archive").field("id", &self.id).field("file", &self.file).field("name", &self.manifest.name).finish()
    }
}

impl Archive {
    pub fn open(file: &Path) -> Result<Archive, String> {
        let shown = file.display();
        let mut reader = std::fs::File::open(file).map_err(|error| format!("could not open {shown}: {error}"))?;
        let mut header = [0u8; HEADER_LEN];
        reader.read_exact(&mut header).map_err(|_| format!("{shown} is not a SAR file (it is too short)"))?;
        if &header[..4] != MAGIC {
            return Err(format!("{shown} is not a SAR file"));
        }
        let version = u16::from_le_bytes([header[4], header[5]]);
        if version == 0 || version > FORMAT_VERSION {
            return Err(format!(
                "{shown} uses SAR format version {version}, but this build reads up to version {FORMAT_VERSION}; update Shade (or shade-sar) to load it"
            ));
        }
        let length = u32::from_le_bytes(header[8..12].try_into().expect("four bytes")) as usize;
        if length > MAX_INDEX {
            return Err(format!("{shown} has an index that is too large"));
        }
        let mut stored = vec![0u8; length];
        reader.read_exact(&mut stored).map_err(|_| format!("{shown} is cut short: its index is incomplete"))?;
        if crc32(&stored) != u32::from_le_bytes(header[12..16].try_into().expect("four bytes")) {
            return Err(format!("{shown} is damaged: its index checksum does not match"));
        }
        let index = lz4_flex::decompress_size_prepended(&stored).map_err(|error| format!("{shown} is damaged: {error}"))?;
        let index: Index = serde_json::from_slice(&index).map_err(|error| format!("{shown} has an unreadable index: {error}"))?;
        if let Some(bad) = index.scripts.keys().find(|key| !safe_path(key, true)).or_else(|| index.assets.keys().find(|key| !safe_path(key, false))) {
            return Err(format!("{shown} has an unsafe file path: {bad}"));
        }
        Ok(Archive {
            id: format!("{:016x}", fnv64(&stored, FNV_OFFSET)),
            file: file.to_path_buf(),
            manifest: index.manifest,
            tree: index.tree,
            scripts: index.scripts,
            assets: index.assets,
            data_start: (HEADER_LEN + length) as u64,
            reads: AtomicUsize::new(0),
        })
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn file(&self) -> &Path {
        &self.file
    }

    pub fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    pub fn scripts(&self) -> impl Iterator<Item = &str> {
        self.scripts.keys().map(String::as_str)
    }

    pub fn assets(&self) -> impl Iterator<Item = &str> {
        self.assets.keys().map(String::as_str)
    }

    pub fn has_script(&self, path: &str) -> bool {
        self.scripts.contains_key(path)
    }

    pub fn has_asset(&self, path: &str) -> bool {
        self.assets.contains_key(path)
    }

    pub fn has_script_folder(&self, folder: &str) -> bool {
        has_folder(&self.scripts, folder)
    }

    pub fn has_asset_folder(&self, folder: &str) -> bool {
        has_folder(&self.assets, folder)
    }

    pub fn entries(&self) -> Vec<EntryInfo> {
        let info = |kind, path: &str, entry: &Entry| EntryInfo { kind, path: path.to_string(), size: entry.size, stored: entry.stored };
        std::iter::once(info(EntryKind::Tree, "tree", &self.tree))
            .chain(self.scripts.iter().map(|(path, entry)| info(EntryKind::Script, path, entry)))
            .chain(self.assets.iter().map(|(path, entry)| info(EntryKind::Asset, path, entry)))
            .collect()
    }

    pub fn blob_reads(&self) -> usize {
        self.reads.load(Ordering::Relaxed)
    }

    fn read_entry(&self, name: &str, entry: &Entry) -> io::Result<Vec<u8>> {
        if entry.size > MAX_ENTRY || entry.stored > MAX_ENTRY {
            return Err(invalid(format!("{name} is too large")));
        }
        let mut reader = std::fs::File::open(&self.file)
            .map_err(|error| io::Error::new(error.kind(), format!("could not open {}: {error}", self.file.display())))?;
        reader.seek(SeekFrom::Start(self.data_start + entry.offset))?;
        let mut stored = vec![0u8; entry.stored as usize];
        reader
            .read_exact(&mut stored)
            .map_err(|_| invalid(format!("{name} is cut short in {}", self.file.display())))?;
        self.reads.fetch_add(1, Ordering::Relaxed);
        let bytes = if entry.lz4 {
            lz4_flex::block::decompress(&stored, entry.size as usize).map_err(|error| invalid(format!("{name} is damaged: {error}")))?
        } else {
            stored
        };
        if bytes.len() as u64 != entry.size || crc32(&bytes) != entry.crc32 {
            return Err(invalid(format!("{name} is damaged in {} (was the file changed after it was opened?)", self.file.display())));
        }
        Ok(bytes)
    }

    pub fn read_tree(&self) -> io::Result<Vec<u8>> {
        self.read_entry("the instance tree", &self.tree)
    }

    pub fn read_script(&self, path: &str) -> io::Result<Vec<u8>> {
        let entry = self.scripts.get(path).ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, format!("{path} is not in the SAR")))?;
        self.read_entry(path, entry)
    }

    pub fn read_asset(&self, path: &str) -> io::Result<Vec<u8>> {
        let entry = self.assets.get(path).ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, format!("{path} is not in the SAR")))?;
        self.read_entry(path, entry)
    }
}

fn has_folder(table: &BTreeMap<String, Entry>, folder: &str) -> bool {
    if folder.is_empty() {
        return !table.is_empty();
    }
    let prefix = format!("{folder}/");
    table.range(prefix.clone()..).next().is_some_and(|(path, _)| path.starts_with(&prefix))
}

pub fn extract(archive: &Archive, output: &Path) -> Result<usize, String> {
    let write = |relative: &Path, bytes: &[u8]| -> Result<(), String> {
        let target = output.join(relative);
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent).map_err(|error| format!("could not create {}: {error}", parent.display()))?;
        }
        std::fs::write(&target, bytes).map_err(|error| format!("could not write {}: {error}", target.display()))
    };
    let manifest = serde_json::to_vec_pretty(archive.manifest()).map_err(|error| error.to_string())?;
    write(Path::new("manifest.json"), &manifest)?;
    let tree = archive.read_tree().map_err(|error| error.to_string())?;
    let tree = match serde_json::from_slice::<serde_json::Value>(&tree) {
        Ok(value) => serde_json::to_vec_pretty(&value).unwrap_or(tree),
        Err(_) => tree,
    };
    write(Path::new("tree.shademodel"), &tree)?;
    let mut count = 2;
    for path in archive.scripts.keys() {
        let bytes = archive.read_script(path).map_err(|error| error.to_string())?;
        write(&Path::new("scripts").join(path), &bytes)?;
        count += 1;
    }
    for path in archive.assets.keys() {
        let bytes = archive.read_asset(path).map_err(|error| error.to_string())?;
        write(&Path::new("assets").join(path), &bytes)?;
        count += 1;
    }
    Ok(count)
}

#[cfg(test)]
mod tests;
