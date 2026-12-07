use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::index::{INDEX_FILE, Index, MAX_FILE_SIZE, Package, PackageFile, PackageVersion};
use crate::checksum::sha256_bytes;
use crate::error::{Error, Result};
use crate::http::Conditional;

pub const ENV_INDEX: &str = "SHADE_PACKAGES_INDEX";
pub const DEFAULT_INDEX: &str = "https://raw.githubusercontent.com/thekingofspace/Shade/HEAD/packages";
const RAW_HOST: &str = "https://raw.githubusercontent.com/";
const MAX_INDEX_SIZE: u64 = 8 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    Remote(String),
    Local(PathBuf),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    Default,
    Setting,
    Environment,
}

impl Origin {
    pub fn describe(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::Setting => "Studio setting",
            Self::Environment => ENV_INDEX,
        }
    }
}

fn decode_percent(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%'
            && index + 2 < bytes.len()
            && let Some(byte) = std::str::from_utf8(&bytes[index + 1..index + 3]).ok().and_then(|hex| u8::from_str_radix(hex, 16).ok())
        {
            decoded.push(byte);
            index += 3;
            continue;
        }
        decoded.push(bytes[index]);
        index += 1;
    }
    String::from_utf8_lossy(&decoded).to_string()
}

fn file_url_path(rest: &str) -> PathBuf {
    let rest = rest.strip_prefix("localhost").unwrap_or(rest);
    let decoded = decode_percent(rest);
    let bytes = decoded.as_bytes();
    if bytes.len() >= 3 && bytes[0] == b'/' && bytes[1].is_ascii_alphabetic() && bytes[2] == b':' {
        return PathBuf::from(&decoded[1..]);
    }
    PathBuf::from(decoded)
}

fn encode_segment(segment: &str) -> String {
    let mut encoded = String::with_capacity(segment.len());
    for byte in segment.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            encoded.push(byte as char);
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

fn encode_path(path: &str) -> String {
    path.split('/').map(encode_segment).collect::<Vec<_>>().join("/")
}

impl Source {
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        if text.is_empty() {
            return None;
        }
        let lower = text.to_ascii_lowercase();
        if lower.starts_with("http://") || lower.starts_with("https://") {
            let mut base = text.trim_end_matches('/').to_string();
            if base.to_ascii_lowercase().ends_with(".json")
                && let Some((parent, _)) = base.rsplit_once('/')
            {
                base = parent.to_string();
            }
            return Some(Self::Remote(base));
        }
        let path = if lower.starts_with("file://") { file_url_path(&text[7..]) } else { PathBuf::from(text) };
        let path = if path.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("json")) { path.parent().map(Path::to_path_buf).unwrap_or(path) } else { path };
        Some(Self::Local(path))
    }

    pub fn resolve(setting: &str) -> (Self, Origin) {
        if let Ok(value) = std::env::var(ENV_INDEX)
            && let Some(source) = Self::parse(&value)
        {
            return (source, Origin::Environment);
        }
        if let Some(source) = Self::parse(setting) {
            return (source, Origin::Setting);
        }
        (Self::Remote(DEFAULT_INDEX.to_string()), Origin::Default)
    }

    pub fn label(&self) -> String {
        match self {
            Self::Remote(base) => base.clone(),
            Self::Local(path) => path.display().to_string(),
        }
    }

    pub fn index_location(&self) -> String {
        match self {
            Self::Remote(base) => format!("{base}/{INDEX_FILE}"),
            Self::Local(path) => path.join(INDEX_FILE).display().to_string(),
        }
    }

    pub fn for_version(&self, version: &PackageVersion) -> Result<Self> {
        let Some(git_ref) = &version.git_ref else {
            return Ok(self.clone());
        };
        if let Self::Remote(base) = self
            && let Some(rest) = base.strip_prefix(RAW_HOST)
        {
            let parts: Vec<&str> = rest.splitn(4, '/').collect();
            if parts.len() >= 3 {
                let tail = parts.get(3).map(|tail| format!("/{tail}")).unwrap_or_default();
                return Ok(Self::Remote(format!("{RAW_HOST}{}/{}/{git_ref}{tail}", parts[0], parts[1])));
            }
        }
        Err(Error::new(format!(
            "Version {} is kept in git commit {git_ref}, which only a raw.githubusercontent.com index can serve. Install the latest version instead.",
            version.version
        )))
    }

    pub fn file_location(&self, package_path: &str, file_path: &str) -> String {
        match self {
            Self::Remote(base) => format!("{base}/{}/{}", encode_path(package_path), encode_path(file_path)),
            Self::Local(path) => path.join(package_path).join(file_path).display().to_string(),
        }
    }

    fn read_file(&self, package_path: &str, file: &PackageFile) -> Result<Vec<u8>> {
        let location = self.file_location(package_path, &file.path);
        match self {
            Self::Remote(_) => match crate::http::get_bytes(&location, None, MAX_FILE_SIZE + 1)? {
                Conditional::Body { bytes, .. } => Ok(bytes),
                Conditional::NotModified => Err(Error::new(format!("{location} answered 304 to an unconditional request."))),
            },
            Self::Local(path) => {
                let path = path.join(package_path).join(&file.path);
                let size = std::fs::metadata(&path).map_err(|error| Error::new(format!("Could not read {}: {error}", path.display())))?.len();
                if size > MAX_FILE_SIZE {
                    return Err(Error::new(format!("{} is larger than {} MB.", path.display(), MAX_FILE_SIZE / 1024 / 1024)));
                }
                std::fs::read(&path).map_err(|error| Error::new(format!("Could not read {}: {error}", path.display())))
            }
        }
    }
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct IndexCache {
    location: String,
    etag: Option<String>,
    fetched_at: u64,
    body: String,
}

#[derive(Clone, Debug)]
pub struct FetchedIndex {
    pub index: Index,
    pub fetched_at: u64,
    pub stale: Option<String>,
}

fn location_hash(text: &str) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for byte in text.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

fn read_cache(path: &Path) -> Option<IndexCache> {
    std::fs::read(path).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok())
}

fn write_cache(path: &Path, cache: &IndexCache) {
    if let Ok(bytes) = serde_json::to_vec(cache) {
        let _ = crate::layout::write_atomic(path, &bytes);
    }
}

pub fn fetch_index(source: &Source, cache: Option<&Path>) -> Result<FetchedIndex> {
    let location = source.index_location();
    let Source::Remote(_) = source else {
        let path = PathBuf::from(&location);
        let bytes = std::fs::read(&path).map_err(|error| Error::new(format!("Could not read the package index {}: {error}", path.display())))?;
        return Ok(FetchedIndex { index: Index::parse(&bytes)?, fetched_at: crate::layout::now(), stale: None });
    };
    let cache_file = cache.map(|directory| directory.join(format!("index-{:016x}.json", location_hash(&location))));
    let cached = cache_file.as_deref().and_then(read_cache).filter(|cached| cached.location == location && !cached.body.is_empty());
    let etag = cached.as_ref().and_then(|cached| cached.etag.clone());
    match crate::http::get_bytes(&location, etag.as_deref(), MAX_INDEX_SIZE) {
        Ok(Conditional::NotModified) => {
            let mut cached = cached.ok_or_else(|| Error::new("The index server reported no change, but nothing was cached."))?;
            let index = Index::parse(cached.body.as_bytes())?;
            cached.fetched_at = crate::layout::now();
            if let Some(path) = &cache_file {
                write_cache(path, &cached);
            }
            Ok(FetchedIndex { index, fetched_at: cached.fetched_at, stale: None })
        }
        Ok(Conditional::Body { bytes, etag }) => {
            let index = Index::parse(&bytes)?;
            let fetched_at = crate::layout::now();
            if let Some(path) = &cache_file {
                write_cache(path, &IndexCache { location: location.clone(), etag, fetched_at, body: String::from_utf8_lossy(&bytes).to_string() });
            }
            Ok(FetchedIndex { index, fetched_at, stale: None })
        }
        Err(error) => match cached {
            Some(cached) => Ok(FetchedIndex { index: Index::parse(cached.body.as_bytes())?, fetched_at: cached.fetched_at, stale: Some(error.to_string()) }),
            None => Err(error),
        },
    }
}

#[derive(Clone, Debug)]
pub struct Downloaded {
    pub file: PackageFile,
    pub bytes: Vec<u8>,
}

pub fn verify_file(package: &str, version: &str, file: &PackageFile, bytes: &[u8]) -> Result<()> {
    if bytes.len() as u64 != file.size {
        return Err(Error::new(format!(
            "{package} {version}: {} is {} bytes, but the index lists {}. It was changed or damaged in transit; nothing was installed.",
            file.path,
            bytes.len(),
            file.size
        )));
    }
    let actual = sha256_bytes(bytes);
    if actual != file.sha256 {
        return Err(Error::new(format!(
            "{package} {version}: {} failed its checksum (SHA-256 {actual}, the index lists {}). It was changed or tampered with; nothing was installed.",
            file.path, file.sha256
        )));
    }
    Ok(())
}

pub fn download(source: &Source, package: &Package, version: &PackageVersion, cache: Option<&Path>, progress: &mut dyn FnMut(usize, usize)) -> Result<Vec<Downloaded>> {
    let source = source.for_version(version)?;
    let files = cache.map(|directory| directory.join("files"));
    let total = version.files.len();
    let mut downloaded = Vec::with_capacity(total);
    for (position, file) in version.files.iter().enumerate() {
        progress(position, total);
        let cached = files.as_ref().and_then(|directory| std::fs::read(directory.join(&file.sha256)).ok()).filter(|bytes| sha256_bytes(bytes) == file.sha256);
        let bytes = match cached {
            Some(bytes) => bytes,
            None => {
                let bytes = source.read_file(&package.path, file).map_err(|error| Error::new(format!("{} {}: {error}", package.name, version.version)))?;
                verify_file(&package.name, &version.version, file, &bytes)?;
                if let Some(directory) = &files {
                    let _ = crate::layout::write_atomic(&directory.join(&file.sha256), &bytes);
                }
                bytes
            }
        };
        downloaded.push(Downloaded { file: file.clone(), bytes });
    }
    progress(total, total);
    Ok(downloaded)
}
