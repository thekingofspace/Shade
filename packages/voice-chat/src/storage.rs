use std::io;
use std::path::{Path, PathBuf};

use crate::recording::{Recording, check_id};

pub const FOLDER: &str = "voice-recordings";
const EXTENSION: &str = "opus";

pub fn root_for(project_root: &Path, studio: bool) -> PathBuf {
    if studio { project_root.join(".shade").join(FOLDER) } else { project_root.join(FOLDER) }
}

fn encode_name(id: &str) -> String {
    let mut name = String::with_capacity(id.len() * 2 + EXTENSION.len() + 1);
    for byte in id.as_bytes() {
        name.push_str(&format!("{byte:02x}"));
    }
    name.push('.');
    name.push_str(EXTENSION);
    name
}

fn decode_name(file: &str) -> Option<String> {
    let stem = file.strip_suffix(&format!(".{EXTENSION}"))?;
    if stem.is_empty() || stem.len() % 2 != 0 {
        return None;
    }
    let bytes: Option<Vec<u8>> = (0..stem.len()).step_by(2).map(|index| u8::from_str_radix(&stem[index..index + 2], 16).ok()).collect();
    String::from_utf8(bytes?).ok()
}

pub fn path_of(root: &Path, id: &str) -> Result<PathBuf, String> {
    check_id(id)?;
    Ok(root.join(encode_name(id)))
}

pub fn save(root: &Path, recording: &Recording, id: &str) -> Result<PathBuf, String> {
    let path = path_of(root, id)?;
    if shade_core::pack::is_packed(root) {
        return Err(format!("{} is inside the read-only game pack", root.display()));
    }
    let bytes = recording.to_ogg()?;
    std::fs::create_dir_all(root).map_err(|error| format!("could not create {}: {error}", root.display()))?;
    let temporary = root.join(format!(".{}.{}.tmp", encode_name(id), std::process::id()));
    std::fs::write(&temporary, &bytes).map_err(|error| format!("could not write {}: {error}", temporary.display()))?;
    if let Err(error) = std::fs::rename(&temporary, &path) {
        let _ = std::fs::remove_file(&temporary);
        return Err(format!("could not save {}: {error}", path.display()));
    }
    Ok(path)
}

pub fn load(root: &Path, id: &str) -> Result<Option<Recording>, String> {
    let path = path_of(root, id)?;
    let bytes = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("could not read {}: {error}", path.display())),
    };
    let recording = Recording::from_ogg(&bytes, Some(id))?;
    recording.set_id(id.to_string());
    Ok(Some(recording))
}

pub fn delete(root: &Path, id: &str) -> Result<bool, String> {
    let path = path_of(root, id)?;
    match std::fs::remove_file(&path) {
        Ok(()) => Ok(true),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(format!("could not delete {}: {error}", path.display())),
    }
}

pub fn list(root: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(root) else {
        return Vec::new();
    };
    let mut ids: Vec<String> = entries.filter_map(Result::ok).filter_map(|entry| entry.file_name().to_str().and_then(decode_name)).collect();
    ids.sort();
    ids
}
