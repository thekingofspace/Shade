use std::collections::BTreeMap;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};

use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{ChaCha20Poly1305, Key, Nonce};
use parking_lot::RwLock;
use serde::{Deserialize, Serialize};

pub const PACK_FILE: &str = "data.shadepak";
const MAGIC: &[u8; 4] = b"SHPK";
const VERSION: u32 = 1;
const INDEX_LABEL: &[u8] = b"shade-pack-index";

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Entry {
    offset: u64,
    length: u64,
    nonce: [u8; 12],
}

struct Mounted {
    base: PathBuf,
    file: PathBuf,
    cipher: ChaCha20Poly1305,
    entries: BTreeMap<String, Entry>,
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

fn random_nonce() -> [u8; 12] {
    let mut nonce = [0u8; 12];
    getrandom::fill(&mut nonce).expect("the operating system provides randomness");
    nonce
}

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

pub fn write_pack(output: &Path, files: &BTreeMap<String, Vec<u8>>, key: [u8; 32]) -> io::Result<()> {
    let cipher = ChaCha20Poly1305::new(&Key::from(key));
    let mut blobs = Vec::new();
    let mut entries = BTreeMap::new();
    for (path, bytes) in files {
        let nonce = random_nonce();
        let compressed = lz4_flex::compress_prepend_size(bytes);
        let sealed = cipher
            .encrypt(&Nonce::from(nonce), Payload { msg: &compressed, aad: path.as_bytes() })
            .map_err(|_| invalid(format!("could not encrypt {path}")))?;
        entries.insert(path.clone(), Entry { offset: blobs.len() as u64, length: sealed.len() as u64, nonce });
        blobs.extend_from_slice(&sealed);
    }
    let index = serde_json::to_vec(&entries).map_err(|error| invalid(error.to_string()))?;
    let index_nonce = random_nonce();
    let sealed_index = cipher
        .encrypt(&Nonce::from(index_nonce), Payload { msg: &lz4_flex::compress_prepend_size(&index), aad: INDEX_LABEL })
        .map_err(|_| invalid("could not encrypt the pack index"))?;
    let mut out = Vec::with_capacity(blobs.len() + sealed_index.len() + 32);
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&VERSION.to_le_bytes());
    out.extend_from_slice(&index_nonce);
    out.extend_from_slice(&(sealed_index.len() as u64).to_le_bytes());
    out.extend_from_slice(&sealed_index);
    out.extend_from_slice(&blobs);
    crate::project::write_atomic(output, &out)
}

pub fn mount(base: &Path, key: [u8; 32]) -> io::Result<usize> {
    let file = base.join(PACK_FILE);
    let mut reader = std::fs::File::open(&file)?;
    let mut header = [0u8; 4 + 4 + 12 + 8];
    reader.read_exact(&mut header)?;
    if &header[..4] != MAGIC {
        return Err(invalid("not a Shade pack"));
    }
    if u32::from_le_bytes(header[4..8].try_into().expect("four bytes")) != VERSION {
        return Err(invalid("unsupported pack version"));
    }
    let nonce: [u8; 12] = header[8..20].try_into().expect("twelve bytes");
    let length = u64::from_le_bytes(header[20..28].try_into().expect("eight bytes")) as usize;
    let mut sealed = vec![0u8; length];
    reader.read_exact(&mut sealed)?;
    let cipher = ChaCha20Poly1305::new(&Key::from(key));
    let compressed = cipher
        .decrypt(&Nonce::from(nonce), Payload { msg: &sealed, aad: INDEX_LABEL })
        .map_err(|_| invalid("the pack key does not match this build"))?;
    let index = lz4_flex::decompress_size_prepended(&compressed).map_err(|error| invalid(error.to_string()))?;
    let mut entries: BTreeMap<String, Entry> = serde_json::from_slice(&index).map_err(|error| invalid(error.to_string()))?;
    let data_start = (header.len() + length) as u64;
    for entry in entries.values_mut() {
        entry.offset += data_start;
    }
    let count = entries.len();
    *MOUNTED.write() = Some(Arc::new(Mounted { base: base.to_path_buf(), file, cipher, entries }));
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

fn read_entry(mounted: &Mounted, name: &str, entry: &Entry) -> io::Result<Vec<u8>> {
    let mut reader = std::fs::File::open(&mounted.file)?;
    reader.seek(SeekFrom::Start(entry.offset))?;
    let mut sealed = vec![0u8; entry.length as usize];
    reader.read_exact(&mut sealed)?;
    let compressed = mounted
        .cipher
        .decrypt(&Nonce::from(entry.nonce), Payload { msg: &sealed, aad: name.as_bytes() })
        .map_err(|_| invalid(format!("{name} is damaged")))?;
    lz4_flex::decompress_size_prepended(&compressed).map_err(|error| invalid(error.to_string()))
}

pub fn read(path: &Path) -> io::Result<Vec<u8>> {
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

pub fn exists(path: &Path) -> bool {
    let mounted = MOUNTED.read().clone();
    if let Some(mounted) = mounted
        && let Some(name) = relative(&mounted, path)
        && (mounted.entries.contains_key(&name) || mounted.entries.keys().any(|key| key.starts_with(&format!("{name}/"))))
    {
        return true;
    }
    path.exists() || crate::vfs::extension_asset_file(path).is_some()
}

pub fn files_under(directory: &Path) -> Option<Vec<String>> {
    let mounted = MOUNTED.read().clone()?;
    let name = relative(&mounted, directory)?;
    let prefix = if name.is_empty() { String::new() } else { format!("{name}/") };
    Some(mounted.entries.keys().filter_map(|key| key.strip_prefix(&prefix).map(str::to_string)).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    static MOUNTING: parking_lot::Mutex<()> = parking_lot::Mutex::new(());

    #[test]
    fn opening_a_packed_game_writes_nothing() {
        let _mounting = MOUNTING.lock();
        let folder = std::env::temp_dir().join(format!("shade-packed-{}", uuid::Uuid::new_v4()));
        let project = crate::project::Project::create(folder.join("source"), "Packed").unwrap();
        let data = folder.join("game");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::copy(project.file_path(), data.join(crate::project::PROJECT_FILE)).unwrap();
        let scene = project.scene_path(project.start_scene());
        let mut files = BTreeMap::new();
        files.insert(project.relative_path(&scene).unwrap(), std::fs::read(&scene).unwrap());
        files.insert(String::from(crate::project::SHARED_FILE), std::fs::read(project.shared_path()).unwrap());
        let key = random_key();
        write_pack(&data.join(PACK_FILE), &files, key).unwrap();
        mount(&data, key).unwrap();
        let opened = crate::project::Project::open(&data);
        let scenes = opened.as_ref().map(|opened| opened.scene_names()).unwrap_or_default();
        let loaded = opened.as_ref().is_ok_and(|opened| opened.load_scene(opened.start_scene(), None).is_ok());
        *MOUNTED.write() = None;
        let mut entries: Vec<String> = std::fs::read_dir(&data).unwrap().flatten().map(|entry| entry.file_name().to_string_lossy().to_string()).collect();
        entries.sort();
        let _ = std::fs::remove_dir_all(&folder);
        assert!(opened.is_ok());
        assert_eq!(scenes, vec![String::from("Main")]);
        assert!(loaded);
        assert_eq!(entries, vec![String::from(PACK_FILE), String::from(crate::project::PROJECT_FILE)]);
    }

    #[test]
    fn packed_games_read_custom_classes_without_icons() {
        let _mounting = MOUNTING.lock();
        let folder = std::env::temp_dir().join(format!("shade-packed-classes-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&folder).unwrap();
        let mut files = BTreeMap::new();
        files.insert(String::from("classes/PackedCrate.class"), b"class PackedCrate\nproperty Size: number = 4\nmethod Open(): string\n".to_vec());
        files.insert(String::from("classes/PackedCrate/unit.luau"), crate::scripting::compile_bytecode(b"function class.Open(self) return 'open' end").unwrap());
        files.insert(String::from("classes/Nested/PackedGem.class"), b"class PackedGem\ninherits PackedCrate\nproperty Grade: Enum.PackedGrade = High\n".to_vec());
        files.insert(String::from("classes/Nested/PackedGrade.enum"), b"enum PackedGrade\nLow\nHigh\n".to_vec());
        let key = random_key();
        write_pack(&folder.join(PACK_FILE), &files, key).unwrap();
        std::fs::create_dir_all(folder.join("classes/PackedCrate")).unwrap();
        std::fs::write(folder.join("classes/PackedCrate/icon.svg"), "<svg/>").unwrap();
        mount(&folder, key).unwrap();
        let sources = crate::custom::read_sources(&folder);
        *MOUNTED.write() = None;
        let _ = std::fs::remove_dir_all(&folder);
        let names: Vec<&str> = sources.classes.iter().map(|source| source.class_path.as_str()).collect();
        assert_eq!(names, ["classes/Nested/PackedGem.class", "classes/PackedCrate.class"]);
        assert_eq!(sources.enums.iter().map(|source| source.path.as_str()).collect::<Vec<_>>(), ["classes/Nested/PackedGrade.enum"]);
        assert!(sources.classes.iter().all(|source| source.icon_path.is_none()));
        let built = crate::custom::build(sources);
        assert!(built.diagnostics.is_empty(), "{:?}", built.diagnostics);
        let crate_class = built.classes.iter().find(|class| class.name == "PackedCrate").unwrap();
        assert!(crate_class.unit.is_some());
        assert_eq!(built.classes.iter().map(|class| class.name).collect::<Vec<_>>(), ["PackedCrate", "PackedGem"]);
    }

    #[test]
    fn packed_project_settings_win_and_gate_the_splash() {
        let _mounting = MOUNTING.lock();
        let folder = std::env::temp_dir().join(format!("shade-packed-splash-{}", uuid::Uuid::new_v4()));
        let mut project = crate::project::Project::create(folder.join("source"), "Splash").unwrap();
        assert!(project.settings().show_splash);
        assert!(!crate::render::splash::wanted(&project));
        let data = folder.join("game");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::copy(project.file_path(), data.join(crate::project::PROJECT_FILE)).unwrap();
        let mut pack = |show_splash: bool| {
            project.set_settings(crate::project::ProjectSettings { show_splash, ..project.settings().clone() }).unwrap();
            let mut files = BTreeMap::new();
            files.insert(String::from(crate::project::PROJECT_FILE), std::fs::read(project.file_path()).unwrap());
            let key = random_key();
            write_pack(&data.join(PACK_FILE), &files, key).unwrap();
            mount(&data, key).unwrap();
            let opened = crate::project::Project::open(&data).unwrap();
            (opened.settings().show_splash, crate::render::splash::wanted(&opened))
        };
        let off = pack(false);
        let on = pack(true);
        *MOUNTED.write() = None;
        let unpacked = crate::project::Project::open(&data).unwrap();
        let _ = std::fs::remove_dir_all(&folder);
        assert_eq!(off, (false, false));
        assert_eq!(on, (true, true));
        assert!(unpacked.settings().show_splash);
        assert!(!crate::render::splash::wanted(&unpacked));
    }

    #[test]
    fn packs_round_trip_and_reject_wrong_keys() {
        let _mounting = MOUNTING.lock();
        let folder = std::env::temp_dir().join(format!("shade-pack-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&folder).unwrap();
        let mut files = BTreeMap::new();
        files.insert(String::from("assets/textures/rock.png"), vec![7u8; 4096]);
        files.insert(String::from("scripts/Main/Main.luau"), b"print('hi')".to_vec());
        let key = random_key();
        write_pack(&folder.join(PACK_FILE), &files, key).unwrap();
        let raw = std::fs::read(folder.join(PACK_FILE)).unwrap();
        assert!(!raw.windows(11).any(|window| window == b"print('hi')"));
        assert!(mount(&folder, random_key()).is_err());
        assert_eq!(mount(&folder, key).unwrap(), 2);
        assert_eq!(read(&folder.join("scripts/Main/Main.luau")).unwrap(), b"print('hi')");
        assert_eq!(read(&folder.join("assets/textures/rock.png")).unwrap().len(), 4096);
        assert!(exists(&folder.join("assets/textures")));
        assert_eq!(files_under(&folder.join("assets")).unwrap(), vec![String::from("textures/rock.png")]);
        assert!(read(&folder.join("assets/missing.png")).is_err());
        *MOUNTED.write() = None;
        let _ = std::fs::remove_dir_all(&folder);
    }
}
