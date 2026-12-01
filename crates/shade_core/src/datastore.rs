use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;

pub const MAX_NAME: usize = 50;
pub const MAX_KEY: usize = 50;
pub const MAX_VALUE_BYTES: usize = 4_000_000;
pub const KEEP_VERSIONS: usize = 10;
pub const ORDERED: &str = "ordered";
pub const GLOBAL: &str = "global";

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Snapshot {
    pub version: u64,
    pub updated: i64,
    pub value: Json,
    #[serde(default)]
    pub deleted: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Record {
    pub value: Json,
    pub version: u64,
    pub created: i64,
    pub updated: i64,
    #[serde(default)]
    pub user_ids: Vec<i64>,
    #[serde(default)]
    pub metadata: Json,
    #[serde(default)]
    pub deleted: bool,
    #[serde(default)]
    pub history: Vec<Snapshot>,
}

#[derive(Clone, Debug)]
pub struct Store {
    pub root: PathBuf,
    pub kind: String,
    pub name: String,
    pub scope: String,
}

const LOCK_STRIPES: usize = 64;

static LOCKS: [Mutex<()>; LOCK_STRIPES] = [const { Mutex::new(()) }; LOCK_STRIPES];

fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|elapsed| elapsed.as_millis() as i64).unwrap_or_default()
}

fn encode(text: &str) -> String {
    text.bytes().map(|byte| format!("{byte:02x}")).collect()
}

fn decode(hex: &str) -> Option<String> {
    if hex.len() % 2 != 0 {
        return None;
    }
    let bytes: Option<Vec<u8>> = (0..hex.len()).step_by(2).map(|index| u8::from_str_radix(&hex[index..index + 2], 16).ok()).collect();
    String::from_utf8(bytes?).ok()
}

pub fn validate_name(label: &str, value: &str, limit: usize) -> Result<(), String> {
    if value.is_empty() {
        return Err(format!("{label} can't be empty"));
    }
    if value.chars().count() > limit {
        return Err(format!("{label} can be at most {limit} characters"));
    }
    Ok(())
}

impl Store {
    pub fn new(root: &Path, kind: &str, name: &str, scope: &str) -> Result<Self, String> {
        validate_name("DataStore name", name, MAX_NAME)?;
        validate_name("Scope", scope, MAX_NAME)?;
        Ok(Self { root: root.to_path_buf(), kind: kind.to_string(), name: name.to_string(), scope: scope.to_string() })
    }

    fn directory(&self) -> PathBuf {
        self.root.join(&self.kind).join(encode(&self.name)).join(encode(&self.scope))
    }

    fn file(&self, key: &str) -> PathBuf {
        self.directory().join(format!("{}.json", encode(key)))
    }

    fn ordered(&self) -> bool {
        self.kind == ORDERED
    }

    fn lock(&self, key: &str) -> &'static Mutex<()> {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        self.file(key).hash(&mut hasher);
        &LOCKS[hasher.finish() as usize % LOCK_STRIPES]
    }

    fn load(&self, key: &str) -> Result<Option<Record>, String> {
        let path = self.file(key);
        match std::fs::read(&path) {
            Ok(bytes) => serde_json::from_slice(&bytes).map(Some).map_err(|error| format!("{} is corrupt: {error}", path.display())),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error.to_string()),
        }
    }

    fn save(&self, key: &str, record: &Record) -> Result<(), String> {
        let path = self.file(key);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        let bytes = serde_json::to_vec(record).map_err(|error| error.to_string())?;
        crate::project::write_atomic(&path, &bytes).map_err(|error| error.to_string())
    }

    fn check_value(&self, value: &Json) -> Result<(), String> {
        if self.ordered() && !value.as_f64().is_some_and(|number| number.fract() == 0.0) {
            return Err(String::from("OrderedDataStore values must be whole numbers"));
        }
        let size = serde_json::to_vec(value).map(|bytes| bytes.len()).unwrap_or(usize::MAX);
        if size > MAX_VALUE_BYTES {
            return Err(format!("the value is {size} bytes; the limit is {MAX_VALUE_BYTES}"));
        }
        Ok(())
    }

    pub fn get(&self, key: &str) -> Result<Option<Record>, String> {
        validate_name("Key", key, MAX_KEY)?;
        Ok(self.load(key)?.filter(|record| !record.deleted))
    }

    pub fn write(&self, key: &str, value: Json, user_ids: Vec<i64>, metadata: Json, expected: Option<u64>) -> Result<Result<Record, Option<Record>>, String> {
        validate_name("Key", key, MAX_KEY)?;
        self.check_value(&value)?;
        let lock = self.lock(key);
        let _guard = lock.lock();
        let existing = self.load(key)?;
        let live_version = existing.as_ref().filter(|record| !record.deleted).map(|record| record.version).unwrap_or(0);
        if let Some(expected) = expected
            && expected != live_version
        {
            return Ok(Err(existing.filter(|record| !record.deleted)));
        }
        let time = now();
        let record = match existing {
            Some(mut record) => {
                record.history.push(Snapshot { version: record.version, updated: record.updated, value: record.value.clone(), deleted: record.deleted });
                let excess = record.history.len().saturating_sub(KEEP_VERSIONS);
                record.history.drain(..excess);
                if record.deleted {
                    record.created = time;
                }
                record.value = value;
                record.version += 1;
                record.updated = time;
                record.user_ids = user_ids;
                record.metadata = metadata;
                record.deleted = false;
                record
            }
            None => Record { value, version: 1, created: time, updated: time, user_ids, metadata, deleted: false, history: Vec::new() },
        };
        self.save(key, &record)?;
        Ok(Ok(record))
    }

    pub fn remove(&self, key: &str) -> Result<Option<Record>, String> {
        validate_name("Key", key, MAX_KEY)?;
        let lock = self.lock(key);
        let _guard = lock.lock();
        let Some(mut record) = self.load(key)?.filter(|record| !record.deleted) else {
            return Ok(None);
        };
        let previous = record.clone();
        record.history.push(Snapshot { version: record.version, updated: record.updated, value: record.value.clone(), deleted: false });
        let excess = record.history.len().saturating_sub(KEEP_VERSIONS);
        record.history.drain(..excess);
        record.version += 1;
        record.updated = now();
        record.value = Json::Null;
        record.deleted = true;
        self.save(key, &record)?;
        Ok(Some(previous))
    }

    pub fn increment(&self, key: &str, delta: f64, user_ids: Option<Vec<i64>>) -> Result<Record, String> {
        validate_name("Key", key, MAX_KEY)?;
        if !delta.is_finite() || (self.ordered() && delta.fract() != 0.0) {
            return Err(String::from("IncrementAsync needs a finite whole number"));
        }
        loop {
            let current = self.get(key)?;
            let base = match current.as_ref().map(|record| &record.value) {
                None | Some(Json::Null) => 0.0,
                Some(value) => value.as_f64().ok_or("IncrementAsync can only add to numbers")?,
            };
            let total = base + delta;
            let number = if total.fract() == 0.0 && total.abs() < 9.0e15 { Json::from(total as i64) } else { Json::from(total) };
            let expected = current.as_ref().map(|record| record.version).unwrap_or(0);
            let user_ids = user_ids.clone().unwrap_or_else(|| current.as_ref().map(|record| record.user_ids.clone()).unwrap_or_default());
            let metadata = current.as_ref().map(|record| record.metadata.clone()).unwrap_or(Json::Null);
            if let Ok(record) = self.write(key, number, user_ids, metadata, Some(expected))? {
                return Ok(record);
            }
        }
    }

    fn live_keys(&self) -> Vec<(String, Record)> {
        let Ok(entries) = std::fs::read_dir(self.directory()) else {
            return Vec::new();
        };
        let mut keys: Vec<(String, Record)> = entries
            .flatten()
            .filter_map(|entry| {
                let name = entry.file_name().to_string_lossy().strip_suffix(".json")?.to_string();
                let key = decode(&name)?;
                let record = self.load(&key).ok().flatten().filter(|record| !record.deleted)?;
                Some((key, record))
            })
            .collect();
        keys.sort_by(|a, b| a.0.cmp(&b.0));
        keys
    }

    pub fn list_keys(&self, prefix: &str, cursor: usize, page_size: usize) -> (Vec<String>, Option<usize>) {
        let keys: Vec<String> = self.live_keys().into_iter().map(|(key, _)| key).filter(|key| key.starts_with(prefix)).collect();
        page(keys, cursor, page_size)
    }

    pub fn sorted(&self, ascending: bool, page_size: usize, minimum: Option<f64>, maximum: Option<f64>, cursor: usize) -> (Vec<(String, f64)>, Option<usize>) {
        let mut entries: Vec<(String, f64)> = self
            .live_keys()
            .into_iter()
            .filter_map(|(key, record)| record.value.as_f64().map(|value| (key, value)))
            .filter(|(_, value)| minimum.is_none_or(|minimum| *value >= minimum) && maximum.is_none_or(|maximum| *value <= maximum))
            .collect();
        entries.sort_by(|a, b| a.1.total_cmp(&b.1).then_with(|| a.0.cmp(&b.0)));
        if !ascending {
            entries.reverse();
        }
        page(entries, cursor, page_size)
    }

    pub fn versions(&self, key: &str) -> Result<Vec<Snapshot>, String> {
        validate_name("Key", key, MAX_KEY)?;
        let Some(record) = self.load(key)? else {
            return Ok(Vec::new());
        };
        let mut all = record.history.clone();
        all.push(Snapshot { version: record.version, updated: record.updated, value: record.value.clone(), deleted: record.deleted });
        Ok(all)
    }

    pub fn version(&self, key: &str, version: u64) -> Result<Option<Snapshot>, String> {
        Ok(self.versions(key)?.into_iter().find(|snapshot| snapshot.version == version))
    }

    pub fn remove_version(&self, key: &str, version: u64) -> Result<(), String> {
        validate_name("Key", key, MAX_KEY)?;
        let lock = self.lock(key);
        let _guard = lock.lock();
        let Some(mut record) = self.load(key)? else {
            return Ok(());
        };
        if record.version == version {
            return Err(String::from("the latest version can't be removed; use RemoveAsync"));
        }
        record.history.retain(|snapshot| snapshot.version != version);
        self.save(key, &record)
    }
}

fn page<T>(items: Vec<T>, cursor: usize, page_size: usize) -> (Vec<T>, Option<usize>) {
    let size = page_size.clamp(1, 100);
    let total = items.len();
    let end = (cursor + size).min(total);
    let next = (end < total).then_some(end);
    (items.into_iter().skip(cursor).take(size).collect(), next)
}

pub fn list_stores(root: &Path, prefix: &str, cursor: usize, page_size: usize) -> (Vec<String>, Option<usize>) {
    let mut names: Vec<String> = std::fs::read_dir(root.join(GLOBAL))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| decode(&entry.file_name().to_string_lossy()))
        .filter(|name| name.starts_with(prefix))
        .collect();
    names.sort();
    page(names, cursor, page_size)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stores_version_increment_and_sort() {
        let root = std::env::temp_dir().join(format!("shade-datastore-{}", uuid::Uuid::new_v4()));
        let store = Store::new(&root, GLOBAL, "Players", "global").unwrap();
        let first = store.write("player_1", serde_json::json!({ "coins": 5 }), vec![1], Json::Null, None).unwrap().unwrap();
        assert_eq!(first.version, 1);
        assert!(store.write("player_1", serde_json::json!({ "coins": 9 }), vec![1], Json::Null, Some(7)).unwrap().is_err(), "a stale version conflicts");
        let second = store.write("player_1", serde_json::json!({ "coins": 9 }), vec![1], Json::Null, Some(1)).unwrap().unwrap();
        assert_eq!(second.version, 2);
        assert_eq!(store.versions("player_1").unwrap().len(), 2);
        assert_eq!(store.increment("visits", 3.0, None).unwrap().value, serde_json::json!(3));
        assert_eq!(store.increment("visits", 2.0, None).unwrap().value, serde_json::json!(5));
        assert_eq!(store.list_keys("p", 0, 10).0, vec![String::from("player_1")]);
        assert!(store.remove("player_1").unwrap().is_some());
        assert!(store.get("player_1").unwrap().is_none());
        let board = Store::new(&root, ORDERED, "Wins", "global").unwrap();
        for (key, wins) in [("a", 3), ("b", 10), ("c", 7)] {
            board.write(key, serde_json::json!(wins), Vec::new(), Json::Null, None).unwrap().unwrap();
        }
        assert!(board.write("d", serde_json::json!(1.5), Vec::new(), Json::Null, None).is_err(), "ordered stores need whole numbers");
        let (top, next) = board.sorted(false, 2, None, None, 0);
        assert_eq!(top, vec![(String::from("b"), 10.0), (String::from("c"), 7.0)]);
        assert_eq!(board.sorted(false, 2, None, None, next.unwrap()).0, vec![(String::from("a"), 3.0)]);
        assert_eq!(list_stores(&root, "", 0, 10).0, vec![String::from("Players")]);
        std::fs::remove_dir_all(root).unwrap();
    }
}
