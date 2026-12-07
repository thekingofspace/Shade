use std::collections::HashMap;
use std::sync::{Arc, OnceLock, Weak};

use crossbeam_channel::{Receiver, Sender, unbounded};
use parking_lot::{Mutex, RwLock};

use crate::vfs::Vfs;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AssetKind {
    Image,
    Audio,
    Model,
    Mesh,
    Text,
    Video,
    Binary,
}

impl AssetKind {
    pub fn from_extension(extension: &str) -> Self {
        match extension.to_ascii_lowercase().as_str() {
            "png" | "jpg" | "jpeg" | "webp" | "bmp" | "tga" | "gif" | "hdr" | "exr" => Self::Image,
            "wav" | "ogg" | "mp3" | "flac" => Self::Audio,
            "shademodel" => Self::Model,
            "glb" | "gltf" | "obj" | "fbx" => Self::Mesh,
            "txt" | "json" | "luau" | "lua" | "csv" | "md" => Self::Text,
            "webm" | "mkv" => Self::Video,
            _ => Self::Binary,
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.name().eq_ignore_ascii_case(name))
    }

    pub const ALL: [AssetKind; 7] = [Self::Image, Self::Audio, Self::Model, Self::Mesh, Self::Text, Self::Video, Self::Binary];

    pub fn name(self) -> &'static str {
        match self {
            Self::Image => "Image",
            Self::Audio => "Audio",
            Self::Model => "Model",
            Self::Mesh => "Mesh",
            Self::Text => "Text",
            Self::Video => "Video",
            Self::Binary => "Binary",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AssetSource {
    File(String),
    Network,
    Script,
    External(String),
}

impl AssetSource {
    pub fn name(&self) -> String {
        match self {
            Self::File(path) => format!("File:{path}"),
            Self::Network => String::from("Network"),
            Self::Script => String::from("Script"),
            Self::External(provider) => format!("External:{provider}"),
        }
    }
}

struct AssetData {
    id: String,
    kind: AssetKind,
    bytes: Arc<[u8]>,
    source: AssetSource,
}

#[derive(Clone)]
pub struct Asset(Arc<AssetData>);

impl Asset {
    pub fn new(id: impl Into<String>, kind: AssetKind, bytes: impl Into<Arc<[u8]>>, source: AssetSource) -> Self {
        Self(Arc::new(AssetData { id: id.into(), kind, bytes: bytes.into(), source }))
    }

    pub fn id(&self) -> &str {
        &self.0.id
    }

    pub fn kind(&self) -> AssetKind {
        self.0.kind
    }

    pub fn bytes(&self) -> &Arc<[u8]> {
        &self.0.bytes
    }

    pub fn source(&self) -> &AssetSource {
        &self.0.source
    }

    pub fn same_as(&self, other: &Asset) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

enum Slot {
    Owned(Asset),
    Borrowed(Weak<AssetData>),
}

impl Slot {
    fn live(&self) -> Option<Asset> {
        match self {
            Slot::Owned(asset) => Some(asset.clone()),
            Slot::Borrowed(weak) => weak.upgrade().map(Asset),
        }
    }
}

#[derive(Default)]
pub struct AssetStore {
    assets: RwLock<HashMap<String, Slot>>,
    listeners: Mutex<Vec<Sender<Asset>>>,
}

impl AssetStore {
    pub fn insert(&self, asset: Asset) -> Asset {
        let slot = match asset.source() {
            AssetSource::File(_) => Slot::Borrowed(Arc::downgrade(&asset.0)),
            _ => Slot::Owned(asset.clone()),
        };
        {
            let mut assets = self.assets.write();
            assets.retain(|_, slot| slot.live().is_some());
            assets.insert(asset.id().to_string(), slot);
        }
        self.listeners.lock().retain(|listener| listener.send(asset.clone()).is_ok());
        asset
    }

    pub fn resident_bytes(&self) -> usize {
        self.assets.read().values().filter_map(Slot::live).map(|asset| asset.bytes().len()).sum()
    }

    pub fn insert_bytes(&self, id: impl Into<String>, kind: AssetKind, bytes: impl Into<Arc<[u8]>>, source: AssetSource) -> Asset {
        self.insert(Asset::new(id, kind, bytes, source))
    }

    pub fn get(&self, id: &str) -> Option<Asset> {
        self.assets.read().get(id).and_then(Slot::live)
    }

    pub fn remove(&self, id: &str) -> bool {
        self.assets.write().remove(id).is_some()
    }

    pub fn ids(&self) -> Vec<String> {
        let mut ids: Vec<String> =
            self.assets.read().iter().filter(|(_, slot)| slot.live().is_some()).map(|(id, _)| id.clone()).collect();
        ids.sort();
        ids
    }

    pub fn subscribe(&self) -> Receiver<Asset> {
        let (sender, receiver) = unbounded();
        self.listeners.lock().push(sender);
        receiver
    }

    pub async fn load_file(&self, vfs: &Vfs, path: &str) -> Result<Asset, String> {
        if let Some(existing) = self.get(path) {
            return Ok(existing);
        }
        let entry = vfs.find(path).ok_or_else(|| format!("Asset {path} was not found"))?;
        if entry.is_dir {
            return Err(format!("{path} is a folder, not an asset"));
        }
        let bytes = vfs.read(&entry.path).await.map_err(|error| format!("Could not read {path}: {error}"))?;
        let kind = AssetKind::from_extension(&entry.extension);
        Ok(self.insert(Asset::new(entry.path.clone(), kind, bytes, AssetSource::File(entry.path))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_assets_are_released_when_unused_but_created_assets_stay() {
        let store = AssetStore::default();
        let file = store.insert(Asset::new("textures/a.png", AssetKind::Image, vec![0u8; 1024], AssetSource::File("textures/a.png".into())));
        store.insert(Asset::new("made", AssetKind::Text, vec![1u8; 16], AssetSource::Script));
        assert_eq!(store.resident_bytes(), 1040);
        assert!(store.get("textures/a.png").is_some());
        drop(file);
        assert!(store.get("textures/a.png").is_none());
        assert_eq!(store.ids(), vec![String::from("made")]);
        assert_eq!(store.resident_bytes(), 16);
    }
}

pub fn store() -> &'static AssetStore {
    static STORE: OnceLock<AssetStore> = OnceLock::new();
    STORE.get_or_init(AssetStore::default)
}
