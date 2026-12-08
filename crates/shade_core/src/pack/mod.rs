use std::collections::BTreeMap;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{ChaCha20Poly1305, Key, Nonce};
use parking_lot::{Mutex, RwLock};
use serde::{Deserialize, Serialize};

mod build;
mod groups;
mod layout;
#[cfg(test)]
mod tests;

pub use build::{PackBuild, PackReport, PackSource, build_packs, size_text, write_pack};
pub use groups::{META_FILE, MetaError, MetaSource, PakGroup, PakGroups, automatic_name, check_name, find_meta_files};
pub use layout::{
    EntryRecord, Item, LARGE_ASSET, LAYOUT_FORMAT, Lane, Layout, MEDIUM_PAK, PakRecord, Plan, PlannedPak, SMALL_ASSET, SMALL_PAK, Stamp, Tier, plan,
};

pub const PACK_FILE: &str = "data.shadepak";
pub const PAK_DIRECTORY: &str = "paks";
pub const PAK_EXTENSION: &str = "shadepak";
pub const PAK_HEADER: u64 = 40;
const MAGIC: &[u8; 4] = b"SHPK";
const PAK_MAGIC: &[u8; 4] = b"SHPA";
const SINGLE_FILE_VERSION: u32 = 1;
const VERSION: u32 = 2;
const PAK_VERSION: u32 = 1;
const INDEX_HEADER: usize = 4 + 4 + 12 + 8;
const INDEX_LABEL: &[u8] = b"shade-pack-index";
const NONCE_CONTEXT: &str = "Shade 2026-12-07 pack blob nonce";
const CONTENT_CONTEXT: &str = "Shade 2026-12-07 pak content id";
const FINGERPRINT_CONTEXT: &str = "Shade 2026-12-07 pack key fingerprint";
const PRESENCE_TTL: Duration = Duration::from_secs(1);

#[derive(Clone, Debug, Serialize, Deserialize)]
struct SingleFileEntry {
    offset: u64,
    length: u64,
    nonce: [u8; 12],
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Index {
    paks: Vec<IndexPak>,
    entries: BTreeMap<String, IndexEntry>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct IndexPak {
    id: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    required: bool,
    length: u64,
    #[serde(with = "hex")]
    content: [u8; 32],
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct IndexEntry {
    pak: u32,
    offset: u64,
    length: u64,
    #[serde(with = "hex")]
    nonce: [u8; 12],
}

struct Located {
    file: usize,
    offset: u64,
    length: u64,
    nonce: [u8; 12],
}

struct PakFile {
    path: PathBuf,
    label: String,
    name: String,
    required: bool,
    presence: Mutex<Option<(Instant, bool)>>,
}

impl PakFile {
    fn new(base: &Path, path: PathBuf, name: String, required: bool) -> Self {
        let label = path.strip_prefix(base).unwrap_or(&path).to_string_lossy().replace('\\', "/");
        Self { path, label, name, required, presence: Mutex::new(None) }
    }

    fn installed(&self) -> bool {
        if self.required {
            return true;
        }
        let mut presence = self.presence.lock();
        if let Some((checked, present)) = *presence
            && checked.elapsed() < PRESENCE_TTL
        {
            return present;
        }
        let present = std::fs::metadata(&self.path).is_ok_and(|metadata| metadata.is_file());
        *presence = Some((Instant::now(), present));
        present
    }
}

struct Mounted {
    base: PathBuf,
    paks: Vec<PakFile>,
    cipher: ChaCha20Poly1305,
    entries: BTreeMap<String, Located>,
}

impl Mounted {
    fn available(&self, entry: &Located) -> bool {
        self.paks[entry.file].installed()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PakInfo {
    pub name: String,
    pub required: bool,
    pub installed: bool,
}

static MOUNTED: LazyLock<RwLock<Option<Arc<Mounted>>>> = LazyLock::new(|| RwLock::new(None));

pub fn combine_key(first: [u8; 32], second: [u8; 32]) -> [u8; 32] {
    std::array::from_fn(|index| first[index] ^ second[index])
}

pub fn random_key() -> [u8; 32] {
    let mut key = [0u8; 32];
    getrandom::fill(&mut key).expect("the operating system provides randomness");
    key
}

pub fn key_fingerprint(key: &[u8; 32]) -> [u8; 32] {
    blake3::derive_key(FINGERPRINT_CONTEXT, key)
}

pub fn pak_stem(id: u32, name: Option<&str>) -> String {
    name.map_or_else(|| format!("{id:04}"), str::to_string)
}

pub fn pak_file_name(id: u32, name: Option<&str>) -> String {
    format!("{}.{PAK_EXTENSION}", pak_stem(id, name))
}

pub fn pak_path(data: &Path, id: u32, name: Option<&str>) -> PathBuf {
    data.join(PAK_DIRECTORY).join(pak_file_name(id, name))
}

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

struct Sealer {
    cipher: ChaCha20Poly1305,
    nonce_key: [u8; 32],
    content_key: [u8; 32],
}

impl Sealer {
    fn new(key: [u8; 32]) -> Self {
        Self { cipher: ChaCha20Poly1305::new(&Key::from(key)), nonce_key: blake3::derive_key(NONCE_CONTEXT, &key), content_key: blake3::derive_key(CONTENT_CONTEXT, &key) }
    }

    fn nonce(&self, label: &[u8], message: &[u8]) -> [u8; 12] {
        let mut hasher = blake3::Hasher::new_keyed(&self.nonce_key);
        hasher.update(&(label.len() as u64).to_le_bytes());
        hasher.update(label);
        hasher.update(message);
        let hash = hasher.finalize();
        hash.as_bytes()[..12].try_into().expect("twelve bytes")
    }

    fn seal(&self, label: &[u8], plain: &[u8]) -> io::Result<(Vec<u8>, [u8; 12])> {
        let compressed = lz4_flex::compress_prepend_size(plain);
        let nonce = self.nonce(label, &compressed);
        let sealed = self
            .cipher
            .encrypt(&Nonce::from(nonce), Payload { msg: &compressed, aad: label })
            .map_err(|_| invalid(format!("could not encrypt {}", String::from_utf8_lossy(label))))?;
        Ok((sealed, nonce))
    }

    fn content(&self) -> blake3::Hasher {
        blake3::Hasher::new_keyed(&self.content_key)
    }
}

fn open_sealed(cipher: &ChaCha20Poly1305, nonce: [u8; 12], label: &[u8], sealed: &[u8], damaged: impl FnOnce() -> io::Error) -> io::Result<Vec<u8>> {
    let compressed = cipher.decrypt(&Nonce::from(nonce), Payload { msg: sealed, aad: label }).map_err(|_| damaged())?;
    lz4_flex::decompress_size_prepended(&compressed).map_err(|error| invalid(error.to_string()))
}

fn pak_header(content: &[u8; 32]) -> [u8; PAK_HEADER as usize] {
    let mut header = [0u8; PAK_HEADER as usize];
    header[..4].copy_from_slice(PAK_MAGIC);
    header[4..8].copy_from_slice(&PAK_VERSION.to_le_bytes());
    header[8..].copy_from_slice(content);
    header
}

pub fn read_pak_header(path: &Path) -> io::Result<[u8; 32]> {
    let mut header = [0u8; PAK_HEADER as usize];
    std::fs::File::open(path)?.read_exact(&mut header)?;
    if &header[..4] != PAK_MAGIC {
        return Err(invalid("not a Shade pak"));
    }
    if u32::from_le_bytes(header[4..8].try_into().expect("four bytes")) != PAK_VERSION {
        return Err(invalid("unsupported pak version"));
    }
    Ok(header[8..].try_into().expect("thirty-two bytes"))
}

fn write_index(path: &Path, index: &Index, sealer: &Sealer) -> io::Result<()> {
    let plain = serde_json::to_vec(index).map_err(|error| invalid(error.to_string()))?;
    let (sealed, nonce) = sealer.seal(INDEX_LABEL, &plain)?;
    let mut out = Vec::with_capacity(INDEX_HEADER + sealed.len());
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&VERSION.to_le_bytes());
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&(sealed.len() as u64).to_le_bytes());
    out.extend_from_slice(&sealed);
    crate::project::write_atomic(path, &out)
}

pub fn mount(base: &Path, key: [u8; 32]) -> io::Result<usize> {
    let file = base.join(PACK_FILE);
    let mut reader = std::fs::File::open(&file)?;
    let mut header = [0u8; INDEX_HEADER];
    reader.read_exact(&mut header)?;
    if &header[..4] != MAGIC {
        return Err(invalid("not a Shade pack"));
    }
    let version = u32::from_le_bytes(header[4..8].try_into().expect("four bytes"));
    if version != SINGLE_FILE_VERSION && version != VERSION {
        return Err(invalid("unsupported pack version"));
    }
    let nonce: [u8; 12] = header[8..20].try_into().expect("twelve bytes");
    let length = u64::from_le_bytes(header[20..28].try_into().expect("eight bytes")) as usize;
    let mut sealed = vec![0u8; length];
    reader.read_exact(&mut sealed)?;
    drop(reader);
    let cipher = ChaCha20Poly1305::new(&Key::from(key));
    let index = open_sealed(&cipher, nonce, INDEX_LABEL, &sealed, || invalid("the pack key does not match this build"))?;
    let (paks, entries) = if version == SINGLE_FILE_VERSION {
        let entries: BTreeMap<String, SingleFileEntry> = serde_json::from_slice(&index).map_err(|error| invalid(error.to_string()))?;
        let data_start = (INDEX_HEADER + length) as u64;
        let entries = entries
            .into_iter()
            .map(|(name, entry)| (name, Located { file: 0, offset: entry.offset + data_start, length: entry.length, nonce: entry.nonce }))
            .collect();
        (vec![PakFile::new(base, file, String::from("data"), true)], entries)
    } else {
        let index: Index = serde_json::from_slice(&index).map_err(|error| invalid(error.to_string()))?;
        if let Some(name) = index.paks.iter().filter_map(|pak| pak.name.as_deref()).find(|name| check_name(name).is_err()) {
            return Err(invalid(format!("the game data lists a pak with an invalid name: {name:?}")));
        }
        let slots: BTreeMap<u32, usize> = index.paks.iter().enumerate().map(|(slot, pak)| (pak.id, slot)).collect();
        let paks: Vec<PakFile> =
            index.paks.iter().map(|pak| PakFile::new(base, pak_path(base, pak.id, pak.name.as_deref()), pak_stem(pak.id, pak.name.as_deref()), pak.required)).collect();
        if let Some(missing) = paks.iter().find(|pak| pak.required && !std::fs::metadata(&pak.path).is_ok_and(|metadata| metadata.is_file())) {
            return Err(io::Error::new(io::ErrorKind::NotFound, format!("Game data is incomplete: {} is missing. Verify the game files.", missing.label)));
        }
        let mut entries = BTreeMap::new();
        for (name, entry) in index.entries {
            let file = *slots.get(&entry.pak).ok_or_else(|| invalid(format!("{name} is in pak {} that the game data does not list", entry.pak)))?;
            entries.insert(name, Located { file, offset: entry.offset, length: entry.length, nonce: entry.nonce });
        }
        (paks, entries)
    };
    let count = entries.len();
    *MOUNTED.write() = Some(Arc::new(Mounted { base: base.to_path_buf(), paks, cipher, entries }));
    Ok(count)
}

pub fn is_mounted() -> bool {
    MOUNTED.read().is_some()
}

pub fn is_packed(path: &Path) -> bool {
    MOUNTED.read().as_ref().is_some_and(|mounted| relative(mounted, path).is_some())
}

fn relative(mounted: &Mounted, path: &Path) -> Option<String> {
    let relative = path.strip_prefix(&mounted.base).ok()?;
    Some(relative.to_string_lossy().replace('\\', "/"))
}

fn read_entry(mounted: &Mounted, name: &str, entry: &Located) -> io::Result<Vec<u8>> {
    let pak = &mounted.paks[entry.file];
    let mut reader = std::fs::File::open(&pak.path).map_err(|error| {
        let message = if pak.required || error.kind() != io::ErrorKind::NotFound {
            format!("{name}: the game data file {} could not be opened: {error}", pak.label)
        } else {
            format!("{name} is in {}, which is not installed", pak.label)
        };
        io::Error::new(error.kind(), message)
    })?;
    reader.seek(SeekFrom::Start(entry.offset))?;
    let mut sealed = vec![0u8; entry.length as usize];
    reader.read_exact(&mut sealed).map_err(|error| io::Error::new(error.kind(), format!("{name} is damaged: {error}")))?;
    open_sealed(&mounted.cipher, entry.nonce, name.as_bytes(), &sealed, || invalid(format!("{name} is damaged")))
}

pub fn read(path: &Path) -> io::Result<Vec<u8>> {
    if let Some(result) = crate::sar::read_virtual(path) {
        return result;
    }
    let mounted = MOUNTED.read().clone();
    if let Some(mounted) = mounted
        && let Some(name) = relative(&mounted, path)
    {
        if let Some(entry) = mounted.entries.get(&name) {
            return read_entry(&mounted, &name, entry);
        }
        if !path.exists() {
            return Err(io::Error::new(io::ErrorKind::NotFound, format!("{name} is not in the game data")));
        }
    }
    match std::fs::read(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => match crate::vfs::extension_asset_file(path) {
            Some(file) => std::fs::read(file),
            None => Err(error),
        },
        other => other,
    }
}

pub fn read_to_string(path: &Path) -> io::Result<String> {
    String::from_utf8(read(path)?).map_err(|_| invalid(format!("{} is not UTF-8", path.display())))
}

fn under<'a>(entries: &'a BTreeMap<String, Located>, prefix: &'a str) -> impl Iterator<Item = (&'a str, &'a Located)> + 'a {
    entries
        .range::<str, _>((std::ops::Bound::Included(prefix), std::ops::Bound::Unbounded))
        .map(|(key, entry)| (key.as_str(), entry))
        .take_while(move |(key, _)| key.starts_with(prefix))
}

pub fn exists(path: &Path) -> bool {
    if let Some(found) = crate::sar::exists_virtual(path) {
        return found;
    }
    let mounted = MOUNTED.read().clone();
    if let Some(mounted) = mounted
        && let Some(name) = relative(&mounted, path)
        && (mounted.entries.get(&name).is_some_and(|entry| mounted.available(entry)) || under(&mounted.entries, &format!("{name}/")).any(|(_, entry)| mounted.available(entry)))
    {
        return true;
    }
    path.exists() || crate::vfs::extension_asset_file(path).is_some()
}

pub fn is_file(path: &Path) -> bool {
    if let Some(found) = crate::sar::is_file_virtual(path) {
        return found;
    }
    let mounted = MOUNTED.read().clone();
    if let Some(mounted) = mounted
        && let Some(name) = relative(&mounted, path)
        && let Some(entry) = mounted.entries.get(&name)
    {
        return mounted.available(entry);
    }
    path.is_file() || crate::vfs::extension_asset_file(path).is_some_and(|file| file.is_file())
}

pub fn missing_pak(path: &Path) -> Option<String> {
    let mounted = MOUNTED.read().clone()?;
    let name = relative(&mounted, path)?;
    let pak = &mounted.paks[mounted.entries.get(&name)?.file];
    (!pak.installed()).then(|| pak.label.clone())
}

pub fn files_under(directory: &Path) -> Option<Vec<String>> {
    let mounted = MOUNTED.read().clone()?;
    let name = relative(&mounted, directory)?;
    let prefix = if name.is_empty() { String::new() } else { format!("{name}/") };
    Some(under(&mounted.entries, &prefix).filter(|(_, entry)| mounted.available(entry)).map(|(key, _)| key[prefix.len()..].to_string()).collect())
}

pub fn paks() -> Vec<PakInfo> {
    let Some(mounted) = MOUNTED.read().clone() else {
        return Vec::new();
    };
    mounted.paks.iter().map(|pak| PakInfo { name: pak.name.clone(), required: pak.required, installed: pak.installed() }).collect()
}

pub fn is_pak_installed(name: &str) -> bool {
    MOUNTED.read().clone().is_some_and(|mounted| mounted.paks.iter().any(|pak| pak.name == name && pak.installed()))
}
