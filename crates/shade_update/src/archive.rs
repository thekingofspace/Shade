use std::fs::{self, File};
use std::io::{self, BufReader, Read, Seek, SeekFrom, Write};
use std::path::{Component, Path, PathBuf};

use flate2::read::{DeflateDecoder, GzDecoder};

use crate::error::{Context, Error, Result};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArchiveKind {
    TarGz,
    Zip,
}

impl ArchiveKind {
    pub fn from_name(name: &str) -> Option<Self> {
        let lower = name.to_ascii_lowercase();
        if lower.ends_with(".tar.gz") || lower.ends_with(".tgz") {
            Some(Self::TarGz)
        } else if lower.ends_with(".zip") {
            Some(Self::Zip)
        } else {
            None
        }
    }
}

pub fn extract(archive: &Path, kind: ArchiveKind, destination: &Path, strip: usize) -> Result<usize> {
    fs::create_dir_all(destination).context(|| format!("Could not create {}", destination.display()))?;
    let result = match kind {
        ArchiveKind::TarGz => extract_tar_gz(archive, destination, strip),
        ArchiveKind::Zip => extract_zip(archive, destination, strip),
    };
    result.map_err(|error| Error::new(format!("Could not unpack {}: {error}", archive.file_name().map(|name| name.to_string_lossy().to_string()).unwrap_or_default())))
}

pub(crate) fn stripped(path: &Path, strip: usize) -> Option<PathBuf> {
    let mut parts = Vec::new();
    for component in path.components() {
        match component {
            Component::Normal(part) => parts.push(part),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    if parts.len() <= strip {
        return None;
    }
    Some(parts[strip..].iter().collect())
}

fn extract_tar_gz(archive: &Path, destination: &Path, strip: usize) -> io::Result<usize> {
    let file = File::open(archive)?;
    let mut tar = tar::Archive::new(GzDecoder::new(BufReader::new(file)));
    tar.set_overwrite(true);
    let mut count = 0;
    for entry in tar.entries()? {
        let mut entry = entry?;
        let kind = entry.header().entry_type();
        let path = entry.path()?.into_owned();
        let Some(relative) = stripped(&path, strip) else {
            continue;
        };
        let target = destination.join(relative);
        if kind.is_dir() {
            fs::create_dir_all(&target)?;
        } else if kind.is_file() {
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)?;
            }
            entry.unpack(&target)?;
            count += 1;
        }
    }
    Ok(count)
}

const END_OF_DIRECTORY: u32 = 0x0605_4b50;
const ZIP64_LOCATOR: u32 = 0x0706_4b50;
const ZIP64_END: u32 = 0x0606_4b50;
const CENTRAL_ENTRY: u32 = 0x0201_4b50;
const LOCAL_ENTRY: u32 = 0x0403_4b50;
const MAX_DIRECTORY: u64 = 256 * 1024 * 1024;

struct ZipEntry {
    name: String,
    method: u16,
    crc: u32,
    compressed: u64,
    size: u64,
    offset: u64,
    mode: Option<u32>,
}

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

fn bytes_at<const N: usize>(data: &[u8], at: usize) -> io::Result<[u8; N]> {
    data.get(at..at + N).and_then(|slice| slice.try_into().ok()).ok_or_else(|| invalid("the zip file is cut short"))
}

fn u16_at(data: &[u8], at: usize) -> io::Result<u16> {
    bytes_at(data, at).map(u16::from_le_bytes)
}

fn u32_at(data: &[u8], at: usize) -> io::Result<u32> {
    bytes_at(data, at).map(u32::from_le_bytes)
}

fn u64_at(data: &[u8], at: usize) -> io::Result<u64> {
    bytes_at(data, at).map(u64::from_le_bytes)
}

fn read_exact_at(file: &mut File, offset: u64, length: usize) -> io::Result<Vec<u8>> {
    file.seek(SeekFrom::Start(offset))?;
    let mut data = vec![0; length];
    file.read_exact(&mut data)?;
    Ok(data)
}

fn zip_directory(file: &mut File) -> io::Result<Vec<ZipEntry>> {
    let length = file.metadata()?.len();
    let tail_length = length.min(22 + 65_535 + 20);
    let tail = read_exact_at(file, length - tail_length, tail_length as usize)?;
    let end = (0..=tail.len().saturating_sub(22))
        .rev()
        .find(|&at| u32_at(&tail, at).is_ok_and(|signature| signature == END_OF_DIRECTORY))
        .ok_or_else(|| invalid("not a zip file"))?;
    let mut count = u16_at(&tail, end + 10)? as u64;
    let mut size = u32_at(&tail, end + 12)? as u64;
    let mut offset = u32_at(&tail, end + 16)? as u64;
    if count == 0xFFFF || size == 0xFFFF_FFFF || offset == 0xFFFF_FFFF {
        let locator = end.checked_sub(20).filter(|&at| u32_at(&tail, at).is_ok_and(|signature| signature == ZIP64_LOCATOR)).ok_or_else(|| invalid("a zip64 file without its locator"))?;
        let record = read_exact_at(file, u64_at(&tail, locator + 8)?, 56)?;
        if u32_at(&record, 0)? != ZIP64_END {
            return Err(invalid("a damaged zip64 directory"));
        }
        count = u64_at(&record, 32)?;
        size = u64_at(&record, 40)?;
        offset = u64_at(&record, 48)?;
    }
    if size > MAX_DIRECTORY || offset.saturating_add(size) > length {
        return Err(invalid("a damaged zip directory"));
    }
    let directory = read_exact_at(file, offset, size as usize)?;
    let mut entries = Vec::new();
    let mut at = 0;
    for _ in 0..count {
        if u32_at(&directory, at)? != CENTRAL_ENTRY {
            return Err(invalid("a damaged zip directory entry"));
        }
        let made_by = u16_at(&directory, at + 4)?;
        if u16_at(&directory, at + 8)? & 1 != 0 {
            return Err(invalid("an encrypted zip file"));
        }
        let method = u16_at(&directory, at + 10)?;
        let crc = u32_at(&directory, at + 16)?;
        let mut compressed = u32_at(&directory, at + 20)? as u64;
        let mut size = u32_at(&directory, at + 24)? as u64;
        let name_length = u16_at(&directory, at + 28)? as usize;
        let extra_length = u16_at(&directory, at + 30)? as usize;
        let comment_length = u16_at(&directory, at + 32)? as usize;
        let external = u32_at(&directory, at + 38)?;
        let mut offset = u32_at(&directory, at + 42)? as u64;
        let name = directory.get(at + 46..at + 46 + name_length).ok_or_else(|| invalid("the zip file is cut short"))?;
        let extra = directory.get(at + 46 + name_length..at + 46 + name_length + extra_length).ok_or_else(|| invalid("the zip file is cut short"))?;
        let mut field = 0;
        while field + 4 <= extra.len() {
            let id = u16_at(extra, field)?;
            let length = u16_at(extra, field + 2)? as usize;
            if id == 1 {
                let mut cursor = field + 4;
                for value in [&mut size, &mut compressed, &mut offset] {
                    if *value == 0xFFFF_FFFF {
                        *value = u64_at(extra, cursor)?;
                        cursor += 8;
                    }
                }
            }
            field += 4 + length;
        }
        let mode = (made_by >> 8 == 3).then_some(external >> 16).filter(|mode| *mode != 0);
        entries.push(ZipEntry { name: String::from_utf8_lossy(name).replace('\\', "/"), method, crc, compressed, size, offset, mode });
        at += 46 + name_length + extra_length + comment_length;
    }
    Ok(entries)
}

fn copy_counted(mut reader: impl Read, output: &mut File) -> io::Result<(u64, u32)> {
    let mut hasher = crc32fast::Hasher::new();
    let mut buffer = vec![0u8; 64 * 1024];
    let mut total = 0u64;
    loop {
        let read = reader.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
        output.write_all(&buffer[..read])?;
        total += read as u64;
    }
    Ok((total, hasher.finalize()))
}

fn extract_zip(archive: &Path, destination: &Path, strip: usize) -> io::Result<usize> {
    let mut file = File::open(archive)?;
    let entries = zip_directory(&mut file)?;
    let mut count = 0;
    for entry in entries {
        let kind = entry.mode.map(|mode| mode & 0o170_000);
        let Some(relative) = stripped(Path::new(&entry.name), strip) else {
            continue;
        };
        let target = destination.join(relative);
        if entry.name.ends_with('/') || kind == Some(0o040_000) {
            fs::create_dir_all(&target)?;
            continue;
        }
        if kind == Some(0o120_000) {
            continue;
        }
        let header = read_exact_at(&mut file, entry.offset, 30)?;
        if u32_at(&header, 0)? != LOCAL_ENTRY {
            return Err(invalid(format!("{} has a damaged header", entry.name)));
        }
        let data = entry.offset + 30 + u16_at(&header, 26)? as u64 + u16_at(&header, 28)? as u64;
        file.seek(SeekFrom::Start(data))?;
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut output = File::create(&target)?;
        let compressed = (&mut file).take(entry.compressed);
        let (size, crc) = match entry.method {
            0 => copy_counted(compressed, &mut output)?,
            8 => copy_counted(DeflateDecoder::new(compressed), &mut output)?,
            other => return Err(invalid(format!("{} uses compression method {other}, which Shade can't unpack", entry.name))),
        };
        if size != entry.size || crc != entry.crc {
            return Err(invalid(format!("{} is damaged", entry.name)));
        }
        #[cfg(unix)]
        if let Some(mode) = entry.mode {
            use std::os::unix::fs::PermissionsExt;
            output.set_permissions(fs::Permissions::from_mode(mode & 0o777))?;
        }
        count += 1;
    }
    Ok(count)
}
