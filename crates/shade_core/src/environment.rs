use std::collections::BTreeMap;
use std::fmt;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{ChaCha20Poly1305, Key, Nonce};
use parking_lot::RwLock;
use serde::{Deserialize, Serialize};

use crate::net::NetworkRole;
use crate::project::write_atomic;

pub const ENVIRONMENT_FILE: &str = "environment.shadeenv";
pub const KEY_DIRECTORY: &str = ".shade";
pub const KEY_FILE: &str = "environment.key";
pub const KEY_VARIABLE: &str = "SHADE_ENVIRONMENT_KEY";
const FORMAT_VERSION: u32 = 1;
const KEY_BYTES: usize = 32;
const NONCE_BYTES: usize = 12;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum EnvironmentScope {
    Client,
    Server,
    Both,
}

impl EnvironmentScope {
    pub const ALL: [EnvironmentScope; 3] = [Self::Client, Self::Server, Self::Both];

    pub fn visible_to(self, role: NetworkRole) -> bool {
        matches!(
            (self, role),
            (Self::Both, _) | (Self::Client, NetworkRole::Client) | (Self::Server, NetworkRole::Server)
        )
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Client => "Client",
            Self::Server => "Server",
            Self::Both => "Both",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SealedValue {
    pub scope: EnvironmentScope,
    pub nonce: String,
    pub ciphertext: String,
}

#[derive(Default, Serialize, Deserialize)]
struct EnvironmentFile {
    format: u32,
    entries: BTreeMap<String, SealedValue>,
}

#[derive(Clone)]
pub struct EnvironmentKey([u8; KEY_BYTES]);

impl fmt::Debug for EnvironmentKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("EnvironmentKey(redacted)")
    }
}

impl EnvironmentKey {
    pub fn generate() -> io::Result<Self> {
        let mut bytes = [0u8; KEY_BYTES];
        getrandom::fill(&mut bytes).map_err(|error| io::Error::other(error.to_string()))?;
        Ok(Self(bytes))
    }

    pub fn from_hex(text: &str) -> Option<Self> {
        let bytes = hex::decode(text.trim()).ok()?;
        Some(Self(bytes.try_into().ok()?))
    }

    pub fn to_hex(&self) -> String {
        hex::encode(self.0)
    }

    pub fn key_path(project_root: &Path) -> PathBuf {
        project_root.join(KEY_DIRECTORY).join(KEY_FILE)
    }

    pub fn load(project_root: &Path) -> Option<Self> {
        if let Ok(value) = std::env::var(KEY_VARIABLE)
            && let Some(key) = Self::from_hex(&value)
        {
            return Some(key);
        }
        Self::from_hex(&std::fs::read_to_string(Self::key_path(project_root)).ok()?)
    }

    pub fn load_or_create(project_root: &Path) -> io::Result<Self> {
        if let Some(key) = Self::load(project_root) {
            return Ok(key);
        }
        let key = Self::generate()?;
        let path = Self::key_path(project_root);
        if let Some(directory) = path.parent() {
            std::fs::create_dir_all(directory)?;
        }
        write_atomic(&path, key.to_hex().as_bytes())?;
        ensure_ignored(project_root)?;
        Ok(key)
    }

    fn cipher(&self) -> ChaCha20Poly1305 {
        ChaCha20Poly1305::new(&Key::from(self.0))
    }
}

pub fn ensure_ignored(project_root: &Path) -> io::Result<()> {
    let path = project_root.join(".gitignore");
    let existing = std::fs::read_to_string(&path).unwrap_or_default();
    let entry = format!("{KEY_DIRECTORY}/");
    if existing.lines().any(|line| line.trim() == entry) {
        return Ok(());
    }
    let mut contents = existing;
    if !contents.is_empty() && !contents.ends_with('\n') {
        contents.push('\n');
    }
    contents.push_str(&entry);
    contents.push('\n');
    std::fs::write(path, contents)
}

struct EnvironmentInner {
    entries: RwLock<BTreeMap<String, SealedValue>>,
    key: RwLock<Option<EnvironmentKey>>,
}

#[derive(Clone)]
pub struct Environment(Arc<EnvironmentInner>);

impl Default for Environment {
    fn default() -> Self {
        Self(Arc::new(EnvironmentInner { entries: RwLock::new(BTreeMap::new()), key: RwLock::new(None) }))
    }
}

impl Environment {
    pub fn load(project_root: &Path) -> Result<Self, String> {
        let environment = Self::default();
        let path = project_root.join(ENVIRONMENT_FILE);
        if path.exists() {
            let bytes = std::fs::read(&path).map_err(|error| error.to_string())?;
            let file: EnvironmentFile = serde_json::from_slice(&bytes).map_err(|error| error.to_string())?;
            *environment.0.entries.write() = file.entries;
        }
        *environment.0.key.write() = EnvironmentKey::load(project_root);
        Ok(environment)
    }

    pub fn encode(&self) -> Result<Vec<u8>, String> {
        let file = EnvironmentFile { format: FORMAT_VERSION, entries: self.0.entries.read().clone() };
        serde_json::to_vec_pretty(&file).map_err(|error| error.to_string())
    }

    pub fn save(&self, project_root: &Path) -> io::Result<()> {
        let bytes = self.encode().map_err(io::Error::other)?;
        write_atomic(&project_root.join(ENVIRONMENT_FILE), &bytes)
    }

    pub fn filtered(&self, keep: impl Fn(EnvironmentScope) -> bool) -> Environment {
        let entries = self.0.entries.read().iter().filter(|(_, value)| keep(value.scope)).map(|(name, value)| (name.clone(), value.clone())).collect();
        Self(Arc::new(EnvironmentInner { entries: RwLock::new(entries), key: RwLock::new(self.0.key.read().clone()) }))
    }

    pub fn has_key(&self) -> bool {
        self.0.key.read().is_some()
    }

    pub fn set_key(&self, key: EnvironmentKey) {
        *self.0.key.write() = Some(key);
    }

    pub fn entries(&self) -> Vec<(String, EnvironmentScope)> {
        self.0.entries.read().iter().map(|(name, value)| (name.clone(), value.scope)).collect()
    }

    pub fn names_for(&self, role: NetworkRole) -> Vec<String> {
        self.0
            .entries
            .read()
            .iter()
            .filter(|(_, value)| value.scope.visible_to(role))
            .map(|(name, _)| name.clone())
            .collect()
    }

    pub fn scope_of(&self, name: &str) -> Option<EnvironmentScope> {
        self.0.entries.read().get(name).map(|value| value.scope)
    }

    pub fn set(&self, name: &str, value: &str, scope: EnvironmentScope) -> Result<(), String> {
        if name.trim().is_empty() {
            return Err("Environment variable names cannot be empty".into());
        }
        let key = self.0.key.read().clone().ok_or("No environment key is available")?;
        let mut nonce = [0u8; NONCE_BYTES];
        getrandom::fill(&mut nonce).map_err(|error| error.to_string())?;
        let ciphertext = key
            .cipher()
            .encrypt(&Nonce::from(nonce), Payload { msg: value.as_bytes(), aad: name.as_bytes() })
            .map_err(|_| "Encryption failed".to_string())?;
        self.0.entries.write().insert(
            name.to_string(),
            SealedValue { scope, nonce: hex::encode(nonce), ciphertext: hex::encode(ciphertext) },
        );
        Ok(())
    }

    pub fn set_scope(&self, name: &str, scope: EnvironmentScope) {
        if let Some(value) = self.0.entries.write().get_mut(name) {
            value.scope = scope;
        }
    }

    pub fn remove(&self, name: &str) -> bool {
        self.0.entries.write().remove(name).is_some()
    }

    pub fn decrypt(&self, name: &str) -> Result<Option<String>, String> {
        let Some(sealed) = self.0.entries.read().get(name).cloned() else {
            return Ok(None);
        };
        let key = self.0.key.read().clone().ok_or_else(|| format!("{KEY_VARIABLE} is not set; cannot decrypt {name}"))?;
        let nonce: [u8; NONCE_BYTES] = hex::decode(&sealed.nonce)
            .ok()
            .and_then(|bytes| bytes.try_into().ok())
            .ok_or_else(|| format!("{name} is corrupted"))?;
        let ciphertext = hex::decode(&sealed.ciphertext).map_err(|_| format!("{name} is corrupted"))?;
        let plaintext = key
            .cipher()
            .decrypt(&Nonce::from(nonce), Payload { msg: &ciphertext, aad: name.as_bytes() })
            .map_err(|_| format!("{name} could not be decrypted with this key"))?;
        String::from_utf8(plaintext).map(Some).map_err(|_| format!("{name} is not valid text"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_round_trip_and_stay_encrypted() {
        let directory = std::env::temp_dir().join(format!("shade-env-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&directory).unwrap();
        let environment = Environment::default();
        environment.set_key(EnvironmentKey::load_or_create(&directory).unwrap());
        environment.set("API_TOKEN", "super-secret", EnvironmentScope::Server).unwrap();
        environment.save(&directory).unwrap();
        let stored = std::fs::read_to_string(directory.join(ENVIRONMENT_FILE)).unwrap();
        assert!(!stored.contains("super-secret"));
        assert!(std::fs::read_to_string(directory.join(".gitignore")).unwrap().contains(".shade/"));

        let loaded = Environment::load(&directory).unwrap();
        assert_eq!(loaded.decrypt("API_TOKEN").unwrap().as_deref(), Some("super-secret"));
        assert!(loaded.names_for(NetworkRole::Client).is_empty());
        assert_eq!(loaded.names_for(NetworkRole::Server), ["API_TOKEN"]);
        assert_eq!(loaded.decrypt("MISSING").unwrap(), None);

        let tampered = stored.replace("API_TOKEN", "OTHER_NAME");
        std::fs::write(directory.join(ENVIRONMENT_FILE), tampered).unwrap();
        let swapped = Environment::load(&directory).unwrap();
        assert!(swapped.decrypt("OTHER_NAME").is_err());
        std::fs::remove_dir_all(directory).unwrap();
    }
}
