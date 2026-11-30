use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::fs::{File, OpenOptions};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering as AtomicOrdering};
use std::sync::{Arc, LazyLock};

use parking_lot::Mutex;
use regex::Regex;
use serde::{Deserialize, Serialize};

mod codec;
use codec::Record;
use serde_json::{Map, Value as Json};

pub const ID: &str = "_id";
pub const MAX_DOCUMENT_BYTES: usize = 4 * 1024 * 1024;
const LOG_FILE: &str = "documents.shds";
const LEGACY_LOG_FILE: &str = "documents.log";
const LEGACY_META_FILE: &str = "indexes.json";
const LOCK_FILE: &str = "lock";
const SECTIONS_DIR: &str = "sections";

#[derive(Clone, Debug)]
pub enum Filter {
    All,
    And(Vec<Filter>),
    Or(Vec<Filter>),
    Nor(Vec<Filter>),
    Not(Box<Filter>),
    Field(String, Condition),
}

#[derive(Clone, Debug)]
pub enum Condition {
    Eq(Json),
    Ne(Json),
    Gt(Json),
    Gte(Json),
    Lt(Json),
    Lte(Json),
    In(Vec<Json>),
    NotIn(Vec<Json>),
    Exists(bool),
    Contains(Json),
    ContainsAll(Vec<Json>),
    Size(usize),
    ElemMatch(Box<Filter>),
    ElemIs(Box<Condition>),
    StartsWith(String),
    EndsWith(String),
    Includes(String),
    Match(Regex),
    Not(Box<Condition>),
    AllOf(Vec<Condition>),
    AnyOf(Vec<Condition>),
    NoneOf(Vec<Condition>),
}

#[derive(Clone, Debug)]
pub enum Change {
    Set(Json),
    Unset,
    Inc(f64),
    Mul(f64),
    Min(Json),
    Max(Json),
    Push(Vec<Json>),
    AddToSet(Vec<Json>),
    Pull(Condition),
    PopFirst,
    PopLast,
}

#[derive(Clone, Debug, Default)]
pub struct Update(pub Vec<(String, Change)>);

#[derive(Clone, Debug, Default)]
pub struct FindOptions {
    pub sort: Vec<(String, bool)>,
    pub skip: usize,
    pub limit: Option<usize>,
    pub fields: Projection,
}

#[derive(Clone, Debug, Default)]
pub enum Projection {
    #[default]
    Everything,
    Only(Vec<String>, bool),
    Without(Vec<String>),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct UpdateResult {
    pub matched: usize,
    pub modified: usize,
    pub upserted: Option<Json>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct IndexInfo {
    pub field: String,
    pub unique: bool,
}

pub fn type_rank(value: &Json) -> u8 {
    match value {
        Json::Null => 0,
        Json::Number(_) => 1,
        Json::String(_) => 2,
        Json::Object(_) => 3,
        Json::Array(_) => 4,
        Json::Bool(_) => 5,
    }
}

pub fn compare(a: &Json, b: &Json) -> Ordering {
    match (a, b) {
        (Json::Number(x), Json::Number(y)) => x.as_f64().unwrap_or(0.0).partial_cmp(&y.as_f64().unwrap_or(0.0)).unwrap_or(Ordering::Equal),
        (Json::String(x), Json::String(y)) => x.cmp(y),
        (Json::Bool(x), Json::Bool(y)) => x.cmp(y),
        (Json::Array(x), Json::Array(y)) => {
            for (left, right) in x.iter().zip(y) {
                let order = compare(left, right);
                if order != Ordering::Equal {
                    return order;
                }
            }
            x.len().cmp(&y.len())
        }
        (Json::Object(x), Json::Object(y)) => {
            let mut left: Vec<_> = x.iter().collect();
            let mut right: Vec<_> = y.iter().collect();
            left.sort_by(|a, b| a.0.cmp(b.0));
            right.sort_by(|a, b| a.0.cmp(b.0));
            for ((key_a, value_a), (key_b, value_b)) in left.iter().zip(&right) {
                let order = key_a.cmp(key_b).then_with(|| compare(value_a, value_b));
                if order != Ordering::Equal {
                    return order;
                }
            }
            left.len().cmp(&right.len())
        }
        _ => type_rank(a).cmp(&type_rank(b)),
    }
}

pub fn equal(a: &Json, b: &Json) -> bool {
    type_rank(a) == type_rank(b) && compare(a, b) == Ordering::Equal
}

fn path_parts(path: &str) -> Vec<&str> {
    path.split('.').collect()
}

fn resolve<'a>(value: &'a Json, parts: &[&str], out: &mut Vec<&'a Json>) {
    let Some((first, rest)) = parts.split_first() else {
        out.push(value);
        return;
    };
    match value {
        Json::Object(map) => {
            if let Some(child) = map.get(*first) {
                resolve(child, rest, out);
            }
        }
        Json::Array(items) => {
            if let Ok(index) = first.parse::<usize>() {
                if let Some(child) = items.get(index) {
                    resolve(child, rest, out);
                }
            } else {
                for item in items {
                    if item.is_object() {
                        resolve(item, parts, out);
                    }
                }
            }
        }
        _ => {}
    }
}

pub fn values_at<'a>(document: &'a Json, path: &str) -> Vec<&'a Json> {
    let mut out = Vec::new();
    resolve(document, &path_parts(path), &mut out);
    out
}

fn first_at<'a>(document: &'a Json, path: &str) -> Option<&'a Json> {
    let mut current = document;
    for part in path_parts(path) {
        current = match current {
            Json::Object(map) => map.get(part)?,
            Json::Array(items) => items.get(part.parse::<usize>().ok()?)?,
            _ => return None,
        };
    }
    Some(current)
}

fn scalar_matches(value: &Json, condition: &Condition) -> bool {
    match condition {
        Condition::Eq(expected) => equal(value, expected),
        Condition::Gt(bound) => type_rank(value) == type_rank(bound) && compare(value, bound) == Ordering::Greater,
        Condition::Gte(bound) => type_rank(value) == type_rank(bound) && compare(value, bound) != Ordering::Less,
        Condition::Lt(bound) => type_rank(value) == type_rank(bound) && compare(value, bound) == Ordering::Less,
        Condition::Lte(bound) => type_rank(value) == type_rank(bound) && compare(value, bound) != Ordering::Greater,
        Condition::In(options) => options.iter().any(|option| equal(value, option)),
        Condition::StartsWith(prefix) => value.as_str().is_some_and(|text| text.starts_with(prefix.as_str())),
        Condition::EndsWith(suffix) => value.as_str().is_some_and(|text| text.ends_with(suffix.as_str())),
        Condition::Includes(part) => value.as_str().is_some_and(|text| text.contains(part.as_str())),
        Condition::Match(pattern) => value.as_str().is_some_and(|text| pattern.is_match(text)),
        _ => false,
    }
}

fn candidate_matches(value: &Json, condition: &Condition) -> bool {
    if scalar_matches(value, condition) {
        return true;
    }
    match value {
        Json::Array(items) => items.iter().any(|item| scalar_matches(item, condition)),
        _ => false,
    }
}

pub fn condition_matches(values: &[&Json], condition: &Condition) -> bool {
    match condition {
        Condition::Exists(wanted) => values.is_empty() != *wanted,
        Condition::Ne(value) => !condition_matches(values, &Condition::Eq(value.clone())),
        Condition::NotIn(options) => !condition_matches(values, &Condition::In(options.clone())),
        Condition::Not(inner) => !condition_matches(values, inner),
        Condition::AllOf(list) => list.iter().all(|inner| condition_matches(values, inner)),
        Condition::AnyOf(list) => list.iter().any(|inner| condition_matches(values, inner)),
        Condition::NoneOf(list) => !list.iter().any(|inner| condition_matches(values, inner)),
        Condition::Eq(Json::Null) => values.is_empty() || values.iter().any(|value| value.is_null()),
        Condition::Contains(item) => values.iter().any(|value| value.as_array().is_some_and(|items| items.iter().any(|entry| equal(entry, item)))),
        Condition::ContainsAll(items) => values.iter().any(|value| value.as_array().is_some_and(|entries| items.iter().all(|item| entries.iter().any(|entry| equal(entry, item))))),
        Condition::Size(size) => values.iter().any(|value| value.as_array().is_some_and(|items| items.len() == *size)),
        Condition::ElemMatch(filter) => values.iter().any(|value| value.as_array().is_some_and(|items| items.iter().any(|item| matches(item, filter)))),
        Condition::ElemIs(inner) => values.iter().any(|value| value.as_array().is_some_and(|items| items.iter().any(|item| condition_matches(&[item], inner)))),
        other => values.iter().any(|value| candidate_matches(value, other)),
    }
}

pub fn matches(document: &Json, filter: &Filter) -> bool {
    match filter {
        Filter::All => true,
        Filter::And(list) => list.iter().all(|inner| matches(document, inner)),
        Filter::Or(list) => list.iter().any(|inner| matches(document, inner)),
        Filter::Nor(list) => !list.iter().any(|inner| matches(document, inner)),
        Filter::Not(inner) => !matches(document, inner),
        Filter::Field(path, condition) => condition_matches(&values_at(document, path), condition),
    }
}

fn parent_mut<'a>(document: &'a mut Map<String, Json>, path: &str, create: bool) -> Result<Option<(&'a mut Json, String)>, String> {
    let parts = path_parts(path);
    if parts.iter().any(|part| part.is_empty()) {
        return Err(format!("\"{path}\" is not a valid field path"));
    }
    let (last, parents) = parts.split_last().ok_or("empty field path")?;
    let Some((first, rest)) = parents.split_first() else {
        return Ok(None);
    };
    if !create && !document.contains_key(*first) {
        return Ok(None);
    }
    let mut current: &mut Json = document.entry(first.to_string()).or_insert_with(|| Json::Object(Map::new()));
    for part in rest {
        let present = match &*current {
            Json::Object(map) => map.contains_key(*part),
            Json::Array(items) => part.parse::<usize>().is_ok_and(|index| index < items.len()),
            _ => false,
        };
        if !present && !(create && current.is_object()) {
            return if create { Err(format!("\"{path}\" goes through a value that is not a table or past the end of an array")) } else { Ok(None) };
        }
        current = match current {
            Json::Object(map) => map.entry(part.to_string()).or_insert_with(|| Json::Object(Map::new())),
            Json::Array(items) => &mut items[part.parse::<usize>().expect("checked above")],
            _ => unreachable!("checked above"),
        };
    }
    Ok(Some((current, last.to_string())))
}

fn get_mut_at<'a>(document: &'a mut Map<String, Json>, path: &str) -> Result<Option<&'a mut Json>, String> {
    if !path.contains('.') {
        return Ok(document.get_mut(path));
    }
    match parent_mut(document, path, false)? {
        None => Ok(None),
        Some((parent, key)) => Ok(match parent {
            Json::Object(map) => map.get_mut(&key),
            Json::Array(items) => key.parse::<usize>().ok().and_then(|index| items.get_mut(index)),
            _ => None,
        }),
    }
}

fn set_at(document: &mut Map<String, Json>, path: &str, value: Json) -> Result<(), String> {
    match parent_mut(document, path, true)? {
        None => {
            document.insert(path.to_string(), value);
        }
        Some((parent, key)) => match parent {
            Json::Object(map) => {
                map.insert(key, value);
            }
            Json::Array(items) => {
                let index: usize = key.parse().map_err(|_| format!("\"{path}\" sets an array item with a non-number index"))?;
                if index > items.len() + 1024 {
                    return Err(format!("\"{path}\" is too far past the end of the array"));
                }
                while items.len() <= index {
                    items.push(Json::Null);
                }
                items[index] = value;
            }
            _ => return Err(format!("\"{path}\" goes through a value that is not a table")),
        },
    }
    Ok(())
}

fn unset_at(document: &mut Map<String, Json>, path: &str) -> Result<(), String> {
    match parent_mut(document, path, false)? {
        None => {
            document.remove(path);
        }
        Some((parent, key)) => match parent {
            Json::Object(map) => {
                map.remove(&key);
            }
            Json::Array(items) => {
                if let Some(item) = key.parse::<usize>().ok().and_then(|index| items.get_mut(index)) {
                    *item = Json::Null;
                }
            }
            _ => {}
        },
    }
    Ok(())
}

fn number(value: f64) -> Json {
    if value.fract() == 0.0 && value.abs() < 9.0e15 { Json::from(value as i64) } else { serde_json::Number::from_f64(value).map(Json::Number).unwrap_or(Json::Null) }
}

pub fn apply(document: &mut Map<String, Json>, update: &Update) -> Result<(), String> {
    for (path, change) in &update.0 {
        if path == ID || path.starts_with("_id.") {
            if matches!(change, Change::Set(value) if document.get(ID) == Some(value)) {
                continue;
            }
            return Err(String::from("_id can't be changed"));
        }
        match change {
            Change::Set(value) => set_at(document, path, value.clone())?,
            Change::Unset => unset_at(document, path)?,
            Change::Inc(amount) | Change::Mul(amount) => {
                let current = get_mut_at(document, path)?.map(|value| value.clone());
                let base = match &current {
                    None | Some(Json::Null) => {
                        if matches!(change, Change::Inc(_)) {
                            0.0
                        } else {
                            set_at(document, path, Json::from(0))?;
                            continue;
                        }
                    }
                    Some(Json::Number(number)) => number.as_f64().unwrap_or(0.0),
                    Some(_) => return Err(format!("\"{path}\" is not a number, so it can't be changed by a number")),
                };
                let result = if matches!(change, Change::Inc(_)) { base + amount } else { base * amount };
                if !result.is_finite() {
                    return Err(format!("\"{path}\" would stop being a finite number"));
                }
                set_at(document, path, number(result))?;
            }
            Change::Min(value) | Change::Max(value) => {
                let current = first_at(&Json::Object(document.clone()), path).cloned();
                let replace = match &current {
                    None => true,
                    Some(existing) => {
                        let order = compare(value, existing);
                        if matches!(change, Change::Min(_)) { order == Ordering::Less } else { order == Ordering::Greater }
                    }
                };
                if replace {
                    set_at(document, path, value.clone())?;
                }
            }
            Change::Push(items) | Change::AddToSet(items) => {
                let current = get_mut_at(document, path)?;
                match current {
                    None | Some(Json::Null) => {
                        let mut list = Vec::new();
                        for item in items {
                            if matches!(change, Change::Push(_)) || !list.iter().any(|existing| equal(existing, item)) {
                                list.push(item.clone());
                            }
                        }
                        set_at(document, path, Json::Array(list))?;
                    }
                    Some(Json::Array(list)) => {
                        for item in items {
                            if matches!(change, Change::Push(_)) || !list.iter().any(|existing| equal(existing, item)) {
                                list.push(item.clone());
                            }
                        }
                    }
                    Some(_) => return Err(format!("\"{path}\" is not an array, so nothing can be pushed to it")),
                }
            }
            Change::Pull(condition) => {
                if let Some(value) = get_mut_at(document, path)? {
                    match value {
                        Json::Array(list) => list.retain(|item| !condition_matches(&[item], condition)),
                        Json::Null => {}
                        _ => return Err(format!("\"{path}\" is not an array, so nothing can be pulled from it")),
                    }
                }
            }
            Change::PopFirst | Change::PopLast => {
                if let Some(value) = get_mut_at(document, path)? {
                    match value {
                        Json::Array(list) => {
                            if !list.is_empty() {
                                if matches!(change, Change::PopFirst) {
                                    list.remove(0);
                                } else {
                                    list.pop();
                                }
                            }
                        }
                        Json::Null => {}
                        _ => return Err(format!("\"{path}\" is not an array, so nothing can be popped from it")),
                    }
                }
            }
        }
    }
    Ok(())
}

pub fn project(document: &Json, projection: &Projection) -> Json {
    match projection {
        Projection::Everything => document.clone(),
        Projection::Only(fields, keep_id) => {
            let mut out = Map::new();
            if *keep_id && let Some(id) = document.get(ID) {
                out.insert(ID.to_string(), id.clone());
            }
            for field in fields {
                if let Some(value) = first_at(document, field) {
                    let _ = set_at(&mut out, field, value.clone());
                }
            }
            Json::Object(out)
        }
        Projection::Without(fields) => {
            let Json::Object(map) = document else {
                return document.clone();
            };
            let mut out = map.clone();
            for field in fields {
                let _ = unset_at(&mut out, field);
            }
            Json::Object(out)
        }
    }
}

fn sort_documents(documents: &mut [Json], sort: &[(String, bool)]) {
    if sort.is_empty() {
        return;
    }
    documents.sort_by(|a, b| {
        for (path, ascending) in sort {
            let left = first_at(a, path).unwrap_or(&Json::Null);
            let right = first_at(b, path).unwrap_or(&Json::Null);
            let order = compare(left, right);
            if order != Ordering::Equal {
                return if *ascending { order } else { order.reverse() };
            }
        }
        Ordering::Equal
    });
}

fn index_key(value: &Json) -> String {
    match value {
        Json::Number(number) => format!("n{}", number.as_f64().unwrap_or(0.0)),
        other => format!("{}{}", type_rank(other), other),
    }
}

struct Index {
    info: IndexInfo,
    entries: HashMap<String, HashSet<usize>>,
}

impl Index {
    fn keys(&self, document: &Json) -> Vec<String> {
        let mut keys: Vec<String> = values_at(document, &self.info.field).into_iter().map(index_key).collect();
        keys.sort();
        keys.dedup();
        keys
    }

    fn insert(&mut self, slot: usize, document: &Json) {
        for key in self.keys(document) {
            self.entries.entry(key).or_default().insert(slot);
        }
    }

    fn remove(&mut self, slot: usize, document: &Json) {
        for key in self.keys(document) {
            if let Some(slots) = self.entries.get_mut(&key) {
                slots.remove(&slot);
                if slots.is_empty() {
                    self.entries.remove(&key);
                }
            }
        }
    }

    fn conflict(&self, slot: Option<usize>, document: &Json) -> bool {
        self.info.unique && self.keys(document).iter().any(|key| self.entries.get(key).is_some_and(|slots| slots.iter().any(|other| Some(*other) != slot)))
    }
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "lowercase")]
enum LegacyEntry {
    Put { doc: Json },
    Del { id: Json },
}

struct State {
    documents: Vec<Option<Json>>,
    ids: HashMap<String, usize>,
    live: usize,
    log: BufWriter<File>,
    log_entries: usize,
    indexes: Vec<Index>,
    dictionary: codec::Dictionary,
    _lock: File,
}

fn replay(record: Record, documents: &mut Vec<Option<Json>>, ids: &mut HashMap<String, usize>, infos: &mut Vec<IndexInfo>) {
    match record {
        Record::Put(document) => {
            let Some(key) = document.get(ID).and_then(|id| id_key(id).ok()) else {
                return;
            };
            match ids.get(&key) {
                Some(slot) => documents[*slot] = Some(document),
                None => {
                    ids.insert(key, documents.len());
                    documents.push(Some(document));
                }
            }
        }
        Record::Del(id) => {
            if let Some(slot) = id_key(&id).ok().and_then(|key| ids.remove(&key)) {
                documents[slot] = None;
            }
        }
        Record::Index(info) => {
            infos.retain(|existing| existing.field != info.field);
            infos.push(info);
        }
        Record::DropIndex(field) => infos.retain(|existing| existing.field != field),
    }
}

fn legacy_records(directory: &Path) -> Option<Vec<Record>> {
    let text = std::fs::read_to_string(directory.join(LEGACY_LOG_FILE)).ok();
    let meta = std::fs::read(directory.join(LEGACY_META_FILE)).ok();
    if text.is_none() && meta.is_none() {
        return None;
    }
    let mut records: Vec<Record> = text
        .unwrap_or_default()
        .lines()
        .filter_map(|line| serde_json::from_str::<LegacyEntry>(line).ok())
        .map(|entry| match entry {
            LegacyEntry::Put { doc } => Record::Put(doc),
            LegacyEntry::Del { id } => Record::Del(id),
        })
        .collect();
    let infos: Vec<IndexInfo> = meta.and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default();
    records.extend(infos.into_iter().map(Record::Index));
    Some(records)
}

pub struct Section {
    directory: PathBuf,
    state: Mutex<Option<State>>,
}

static OPEN: LazyLock<Mutex<HashMap<PathBuf, Arc<Section>>>> = LazyLock::new(Default::default);
static COUNTER: AtomicU64 = AtomicU64::new(0);

fn hex(text: &str) -> String {
    text.bytes().map(|byte| format!("{byte:02x}")).collect()
}

pub fn section_directory(root: &Path, name: &str, scope: &str) -> PathBuf {
    root.join(SECTIONS_DIR).join(hex(name)).join(hex(scope))
}

pub fn open(root: &Path, name: &str, scope: &str) -> Arc<Section> {
    let directory = section_directory(root, name, scope);
    OPEN.lock().entry(directory.clone()).or_insert_with(|| Arc::new(Section { directory, state: Mutex::new(None) })).clone()
}

pub fn close_all() {
    let sections: Vec<Arc<Section>> = OPEN.lock().drain().map(|(_, section)| section).collect();
    for section in sections {
        let mut state = section.state.lock();
        if let Some(state) = state.as_mut() {
            let _ = state.log.flush();
        }
        *state = None;
    }
}

fn new_id() -> Json {
    let millis = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|time| time.as_millis() as u64).unwrap_or(0);
    let count = COUNTER.fetch_add(1, AtomicOrdering::Relaxed);
    let random = uuid::Uuid::new_v4().as_u128() as u32;
    Json::String(format!("{millis:011x}{:06x}{random:08x}", count & 0xff_ffff))
}

fn id_key(id: &Json) -> Result<String, String> {
    match id {
        Json::String(text) => Ok(format!("s{text}")),
        Json::Number(number) => Ok(format!("n{}", number.as_f64().unwrap_or(0.0))),
        _ => Err(String::from("_id must be a string or a number")),
    }
}

impl State {
    fn load(directory: &Path) -> Result<State, String> {
        std::fs::create_dir_all(directory).map_err(|error| format!("could not create {}: {error}", directory.display()))?;
        let lock = OpenOptions::new().create(true).truncate(false).write(true).open(directory.join(LOCK_FILE)).map_err(|error| error.to_string())?;
        lock.try_lock().map_err(|_| String::from("this DataSection is open in another process"))?;
        let log_path = directory.join(LOG_FILE);
        let bytes = std::fs::read(&log_path).unwrap_or_default();
        let mut dictionary = codec::Dictionary::default();
        let (mut records, good) = dictionary.decode(&bytes);
        let legacy = if bytes.is_empty() { legacy_records(directory) } else { None };
        let upgrade = legacy.is_some();
        if let Some(legacy) = legacy {
            records = legacy;
        }
        if bytes.is_empty() || good < codec::MAGIC.len() {
            std::fs::write(&log_path, codec::MAGIC).map_err(|error| format!("could not create {}: {error}", log_path.display()))?;
        } else if good < bytes.len() {
            let file = OpenOptions::new().write(true).open(&log_path).map_err(|error| error.to_string())?;
            file.set_len(good as u64).map_err(|error| format!("could not repair {}: {error}", log_path.display()))?;
        }
        let mut documents: Vec<Option<Json>> = Vec::new();
        let mut ids: HashMap<String, usize> = HashMap::new();
        let mut infos: Vec<IndexInfo> = Vec::new();
        let entries = records.len();
        for record in records {
            replay(record, &mut documents, &mut ids, &mut infos);
        }
        let log = OpenOptions::new().append(true).open(&log_path).map_err(|error| format!("could not open {}: {error}", log_path.display()))?;
        let live = documents.iter().flatten().count();
        let mut state = State { documents, ids, live, log: BufWriter::new(log), log_entries: entries, indexes: Vec::new(), dictionary, _lock: lock };
        for info in infos {
            state.build_index(info)?;
        }
        if upgrade {
            state.compact(directory)?;
            let _ = std::fs::remove_file(directory.join(LEGACY_LOG_FILE));
            let _ = std::fs::remove_file(directory.join(LEGACY_META_FILE));
        } else {
            state.compact_if_needed(directory)?;
        }
        Ok(state)
    }

    fn build_index(&mut self, info: IndexInfo) -> Result<(), String> {
        let mut index = Index { info, entries: HashMap::new() };
        for (slot, document) in self.documents.iter().enumerate() {
            if let Some(document) = document {
                if index.conflict(None, document) {
                    return Err(format!("can't make \"{}\" unique: two documents share a value", index.info.field));
                }
                index.insert(slot, document);
            }
        }
        self.indexes.retain(|existing| existing.info.field != index.info.field);
        self.indexes.push(index);
        Ok(())
    }

    fn write(&mut self, record: &Record) -> Result<(), String> {
        let mut bytes = Vec::new();
        self.dictionary.encode(record, &mut bytes, MAX_DOCUMENT_BYTES)?;
        self.log.write_all(&bytes).map_err(|error| format!("could not save: {error}"))?;
        self.log_entries += 1;
        Ok(())
    }

    fn flush(&mut self) -> Result<(), String> {
        self.log.flush().map_err(|error| format!("could not save: {error}"))
    }

    fn compact_if_needed(&mut self, directory: &Path) -> Result<(), String> {
        if self.log_entries <= self.live * 2 + 1000 {
            return Ok(());
        }
        self.compact(directory)
    }

    fn compact(&mut self, directory: &Path) -> Result<(), String> {
        self.flush()?;
        let temporary = directory.join(format!("{LOG_FILE}.tmp"));
        let mut dictionary = codec::Dictionary::default();
        {
            let mut writer = BufWriter::new(File::create(&temporary).map_err(|error| error.to_string())?);
            writer.write_all(codec::MAGIC).map_err(|error| error.to_string())?;
            let mut bytes = Vec::new();
            for document in self.documents.iter().flatten() {
                bytes.clear();
                dictionary.encode(&Record::Put(document.clone()), &mut bytes, usize::MAX)?;
                writer.write_all(&bytes).map_err(|error| error.to_string())?;
            }
            for index in &self.indexes {
                bytes.clear();
                dictionary.encode(&Record::Index(index.info.clone()), &mut bytes, usize::MAX)?;
                writer.write_all(&bytes).map_err(|error| error.to_string())?;
            }
            writer.flush().map_err(|error| error.to_string())?;
            writer.get_ref().sync_all().map_err(|error| error.to_string())?;
        }
        let path = directory.join(LOG_FILE);
        std::fs::rename(&temporary, &path).map_err(|error| error.to_string())?;
        let log = OpenOptions::new().append(true).open(&path).map_err(|error| error.to_string())?;
        self.log = BufWriter::new(log);
        self.dictionary = dictionary;
        let mut documents = Vec::with_capacity(self.live);
        let mut ids = HashMap::with_capacity(self.live);
        for document in self.documents.drain(..).flatten() {
            if let Some(key) = document.get(ID).and_then(|id| id_key(id).ok()) {
                ids.insert(key, documents.len());
                documents.push(Some(document));
            }
        }
        self.documents = documents;
        self.ids = ids;
        self.log_entries = self.live + self.indexes.len();
        let infos: Vec<IndexInfo> = self.indexes.drain(..).map(|index| index.info).collect();
        for info in infos {
            self.build_index(info)?;
        }
        Ok(())
    }

    fn equality_hint(&self, filter: &Filter) -> Option<Vec<usize>> {
        let conditions: Vec<&Filter> = match filter {
            Filter::And(list) => list.iter().collect(),
            other => vec![other],
        };
        for condition in conditions {
            let Filter::Field(path, Condition::Eq(value)) = condition else {
                continue;
            };
            if path == ID {
                let key = id_key(value).ok()?;
                return Some(self.ids.get(&key).copied().into_iter().collect());
            }
            if value.is_array() || value.is_object() || value.is_null() {
                continue;
            }
            if let Some(index) = self.indexes.iter().find(|index| &index.info.field == path) {
                let mut slots: Vec<usize> = index.entries.get(&index_key(value)).map(|slots| slots.iter().copied().collect()).unwrap_or_default();
                slots.sort_unstable();
                return Some(slots);
            }
        }
        None
    }

    fn matching(&self, filter: &Filter) -> Vec<usize> {
        match self.equality_hint(filter) {
            Some(slots) => slots.into_iter().filter(|slot| self.documents[*slot].as_ref().is_some_and(|document| matches(document, filter))).collect(),
            None => self.documents.iter().enumerate().filter_map(|(slot, document)| document.as_ref().filter(|document| matches(document, filter)).map(|_| slot)).collect(),
        }
    }

    fn ordered(&self, filter: &Filter, sort: &[(String, bool)]) -> Vec<usize> {
        let mut slots = self.matching(filter);
        if !sort.is_empty() {
            slots.sort_by(|a, b| {
                let (left, right) = (self.documents[*a].as_ref().unwrap_or(&Json::Null), self.documents[*b].as_ref().unwrap_or(&Json::Null));
                for (path, ascending) in sort {
                    let order = compare(first_at(left, path).unwrap_or(&Json::Null), first_at(right, path).unwrap_or(&Json::Null));
                    if order != Ordering::Equal {
                        return if *ascending { order } else { order.reverse() };
                    }
                }
                a.cmp(b)
            });
        }
        slots
    }

    fn check_unique(&self, slot: Option<usize>, document: &Json) -> Result<(), String> {
        for index in &self.indexes {
            if index.conflict(slot, document) {
                return Err(format!("another document already has this \"{}\"", index.info.field));
            }
        }
        Ok(())
    }

    fn insert(&mut self, mut document: Map<String, Json>) -> Result<Json, String> {
        let id = match document.get(ID) {
            Some(id) => id.clone(),
            None => {
                let id = new_id();
                document.insert(ID.to_string(), id.clone());
                id
            }
        };
        let key = id_key(&id)?;
        if self.ids.contains_key(&key) {
            return Err(format!("a document with _id {id} already exists"));
        }
        let document = Json::Object(document);
        self.check_unique(None, &document)?;
        self.write(&Record::Put(document.clone()))?;
        let slot = self.documents.len();
        for index in &mut self.indexes {
            index.insert(slot, &document);
        }
        self.documents.push(Some(document));
        self.ids.insert(key, slot);
        self.live += 1;
        Ok(id)
    }

    fn replace_slot(&mut self, slot: usize, document: Json) -> Result<bool, String> {
        let previous = self.documents[slot].clone().unwrap_or(Json::Null);
        if previous == document {
            return Ok(false);
        }
        self.check_unique(Some(slot), &document)?;
        self.write(&Record::Put(document.clone()))?;
        for index in &mut self.indexes {
            index.remove(slot, &previous);
            index.insert(slot, &document);
        }
        self.documents[slot] = Some(document);
        Ok(true)
    }

    fn delete_slot(&mut self, slot: usize) -> Result<Option<Json>, String> {
        let Some(document) = self.documents[slot].take() else {
            return Ok(None);
        };
        let id = document.get(ID).cloned().unwrap_or(Json::Null);
        if let Err(error) = self.write(&Record::Del(id.clone())) {
            self.documents[slot] = Some(document);
            return Err(error);
        }
        if let Ok(key) = id_key(&id) {
            self.ids.remove(&key);
        }
        for index in &mut self.indexes {
            index.remove(slot, &document);
        }
        self.live -= 1;
        Ok(Some(document))
    }

    fn update_slot(&mut self, slot: usize, update: &Update) -> Result<(bool, Json), String> {
        let Some(Json::Object(mut document)) = self.documents[slot].clone() else {
            return Err(String::from("the document is gone"));
        };
        apply(&mut document, update)?;
        let document = Json::Object(document);
        let modified = self.replace_slot(slot, document.clone())?;
        Ok((modified, document))
    }
}

fn seed_from_filter(filter: &Filter, document: &mut Map<String, Json>) {
    match filter {
        Filter::And(list) => {
            for inner in list {
                seed_from_filter(inner, document);
            }
        }
        Filter::Field(path, Condition::Eq(value)) => {
            let _ = set_at(document, path, value.clone());
        }
        _ => {}
    }
}

impl Section {
    fn with<R>(&self, work: impl FnOnce(&mut State) -> Result<R, String>) -> Result<R, String> {
        let mut guard = self.state.lock();
        if guard.is_none() {
            *guard = Some(State::load(&self.directory)?);
        }
        let state = guard.as_mut().expect("loaded above");
        let result = work(state);
        let flushed = state.flush();
        let compacted = state.compact_if_needed(&self.directory);
        let value = result?;
        flushed?;
        compacted?;
        Ok(value)
    }

    pub fn insert_many(&self, documents: Vec<Map<String, Json>>) -> Result<Vec<Json>, String> {
        self.with(|state| {
            let mut seen = HashSet::new();
            for document in &documents {
                if let Some(id) = document.get(ID) {
                    let key = id_key(id)?;
                    if state.ids.contains_key(&key) || !seen.insert(key) {
                        return Err(format!("a document with _id {id} already exists"));
                    }
                }
                let candidate = Json::Object(document.clone());
                state.check_unique(None, &candidate)?;
            }
            documents.into_iter().map(|document| state.insert(document)).collect()
        })
    }

    pub fn find(&self, filter: &Filter, options: &FindOptions) -> Result<Vec<Json>, String> {
        self.with(|state| {
            let slots = state.ordered(filter, &options.sort);
            let limit = options.limit.unwrap_or(usize::MAX);
            Ok(slots
                .into_iter()
                .skip(options.skip)
                .take(limit)
                .filter_map(|slot| state.documents[slot].as_ref().map(|document| project(document, &options.fields)))
                .collect())
        })
    }

    pub fn count(&self, filter: &Filter) -> Result<usize, String> {
        self.with(|state| Ok(if matches!(filter, Filter::All) { state.live } else { state.matching(filter).len() }))
    }

    pub fn distinct(&self, path: &str, filter: &Filter) -> Result<Vec<Json>, String> {
        self.with(|state| {
            let mut values: Vec<Json> = Vec::new();
            for slot in state.matching(filter) {
                let Some(document) = &state.documents[slot] else {
                    continue;
                };
                for value in values_at(document, path) {
                    let items: Vec<&Json> = match value {
                        Json::Array(items) => items.iter().collect(),
                        other => vec![other],
                    };
                    for item in items {
                        if !values.iter().any(|existing| equal(existing, item)) {
                            values.push(item.clone());
                        }
                    }
                }
            }
            sort_documents(&mut values, &[]);
            values.sort_by(compare);
            Ok(values)
        })
    }

    pub fn update(&self, filter: &Filter, update: &Update, many: bool, upsert: bool) -> Result<UpdateResult, String> {
        self.with(|state| {
            let slots = state.matching(filter);
            let slots: Vec<usize> = if many { slots } else { slots.into_iter().take(1).collect() };
            let mut result = UpdateResult { matched: slots.len(), ..UpdateResult::default() };
            for slot in slots {
                if state.update_slot(slot, update)?.0 {
                    result.modified += 1;
                }
            }
            if result.matched == 0 && upsert {
                let mut document = Map::new();
                seed_from_filter(filter, &mut document);
                apply(&mut document, update)?;
                result.upserted = Some(state.insert(document)?);
            }
            Ok(result)
        })
    }

    pub fn replace(&self, filter: &Filter, mut replacement: Map<String, Json>, upsert: bool) -> Result<UpdateResult, String> {
        self.with(|state| {
            let slot = state.matching(filter).into_iter().next();
            match slot {
                Some(slot) => {
                    let id = state.documents[slot].as_ref().and_then(|document| document.get(ID)).cloned().unwrap_or(Json::Null);
                    if let Some(given) = replacement.get(ID)
                        && given != &id
                    {
                        return Err(String::from("_id can't be changed"));
                    }
                    replacement.insert(ID.to_string(), id);
                    let modified = state.replace_slot(slot, Json::Object(replacement))?;
                    Ok(UpdateResult { matched: 1, modified: usize::from(modified), upserted: None })
                }
                None if upsert => {
                    let mut document = Map::new();
                    seed_from_filter(filter, &mut document);
                    document.extend(replacement);
                    Ok(UpdateResult { matched: 0, modified: 0, upserted: Some(state.insert(document)?) })
                }
                None => Ok(UpdateResult::default()),
            }
        })
    }

    pub fn delete(&self, filter: &Filter, many: bool) -> Result<usize, String> {
        self.with(|state| {
            let slots = state.matching(filter);
            let slots: Vec<usize> = if many { slots } else { slots.into_iter().take(1).collect() };
            let mut removed = 0;
            for slot in slots {
                if state.delete_slot(slot)?.is_some() {
                    removed += 1;
                }
            }
            Ok(removed)
        })
    }

    pub fn find_one_and_update(&self, filter: &Filter, update: &Update, sort: &[(String, bool)], upsert: bool, return_new: bool, fields: &Projection) -> Result<Option<Json>, String> {
        self.with(|state| {
            match state.ordered(filter, sort).into_iter().next() {
                Some(slot) => {
                    let before = state.documents[slot].clone().unwrap_or(Json::Null);
                    let (_, after) = state.update_slot(slot, update)?;
                    Ok(Some(project(if return_new { &after } else { &before }, fields)))
                }
                None if upsert => {
                    let mut document = Map::new();
                    seed_from_filter(filter, &mut document);
                    apply(&mut document, update)?;
                    let id = state.insert(document)?;
                    let key = id_key(&id)?;
                    let slot = state.ids[&key];
                    Ok(if return_new { state.documents[slot].as_ref().map(|document| project(document, fields)) } else { None })
                }
                None => Ok(None),
            }
        })
    }

    pub fn find_one_and_delete(&self, filter: &Filter, sort: &[(String, bool)], fields: &Projection) -> Result<Option<Json>, String> {
        self.with(|state| match state.ordered(filter, sort).into_iter().next() {
            Some(slot) => Ok(state.delete_slot(slot)?.map(|document| project(&document, fields))),
            None => Ok(None),
        })
    }

    pub fn create_index(&self, field: &str, unique: bool) -> Result<(), String> {
        if field.is_empty() || field.split('.').any(str::is_empty) {
            return Err(format!("\"{field}\" is not a valid field path"));
        }
        self.with(|state| {
            let info = IndexInfo { field: field.to_string(), unique };
            state.build_index(info.clone())?;
            state.write(&Record::Index(info))
        })
    }

    pub fn drop_index(&self, field: &str) -> Result<bool, String> {
        self.with(|state| {
            let before = state.indexes.len();
            state.indexes.retain(|index| index.info.field != field);
            let removed = before != state.indexes.len();
            if removed {
                state.write(&Record::DropIndex(field.to_string()))?;
            }
            Ok(removed)
        })
    }

    pub fn indexes(&self) -> Result<Vec<IndexInfo>, String> {
        self.with(|state| Ok(state.indexes.iter().map(|index| index.info.clone()).collect()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn object(value: Json) -> Map<String, Json> {
        match value {
            Json::Object(map) => map,
            _ => panic!("expected an object"),
        }
    }

    fn field(path: &str, condition: Condition) -> Filter {
        Filter::Field(path.into(), condition)
    }

    #[test]
    fn queries_updates_indexes_and_reload() {
        let root = std::env::temp_dir().join(format!("shade-section-{}", uuid::Uuid::new_v4()));
        let players = open(&root, "Players", "global");
        let ids = players
            .insert_many(vec![
                object(json!({"name": "Ann", "level": 12, "tags": ["vip", "pvp"], "stats": {"kills": 4}})),
                object(json!({"name": "Bob", "level": 3, "tags": ["pvp"]})),
                object(json!({"name": "Cid", "level": 40, "banned": true})),
            ])
            .unwrap();
        assert_eq!(ids.len(), 3);
        players.create_index("name", true).unwrap();
        assert!(players.insert_many(vec![object(json!({"name": "Ann"}))]).is_err());
        let high = players.find(&field("level", Condition::Gt(json!(10))), &FindOptions { sort: vec![("level".into(), false)], ..Default::default() }).unwrap();
        assert_eq!(high.iter().map(|document| document["name"].clone()).collect::<Vec<_>>(), vec![json!("Cid"), json!("Ann")]);
        assert_eq!(players.count(&field("tags", Condition::Eq(json!("pvp")))).unwrap(), 2);
        assert_eq!(players.count(&field("banned", Condition::Exists(false))).unwrap(), 2);
        assert_eq!(players.count(&Filter::Or(vec![field("level", Condition::Lt(json!(5))), field("banned", Condition::Eq(json!(true)))])).unwrap(), 2);
        assert_eq!(players.count(&field("name", Condition::Match(Regex::new("^[AB]").unwrap()))).unwrap(), 2);
        let result = players
            .update(&field("name", Condition::Eq(json!("Ann"))), &Update(vec![("stats.kills".into(), Change::Inc(2.0)), ("tags".into(), Change::AddToSet(vec![json!("vip"), json!("mod")]))]), false, false)
            .unwrap();
        assert_eq!(result, UpdateResult { matched: 1, modified: 1, upserted: None });
        let ann = players.find(&field("name", Condition::Eq(json!("Ann"))), &FindOptions::default()).unwrap().remove(0);
        assert_eq!(ann["stats"]["kills"], json!(6));
        assert_eq!(ann["tags"], json!(["vip", "pvp", "mod"]));
        let upserted = players.update(&field("name", Condition::Eq(json!("Dee"))), &Update(vec![("level".into(), Change::Inc(1.0))]), false, true).unwrap();
        assert!(upserted.upserted.is_some());
        let claimed = players
            .find_one_and_update(&field("level", Condition::Lt(json!(5))), &Update(vec![("claimed".into(), Change::Set(json!(true)))]), &[("level".into(), true)], false, true, &Projection::Only(vec!["name".into()], false))
            .unwrap();
        assert_eq!(claimed, Some(json!({"name": "Dee"})));
        assert_eq!(players.delete(&field("banned", Condition::Eq(json!(true))), true).unwrap(), 1);
        assert_eq!(players.distinct("tags", &Filter::All).unwrap(), vec![json!("mod"), json!("pvp"), json!("vip")]);
        close_all();
        let reopened = open(&root, "Players", "global");
        assert_eq!(reopened.count(&Filter::All).unwrap(), 3);
        assert_eq!(reopened.indexes().unwrap(), vec![IndexInfo { field: "name".into(), unique: true }]);
        assert!(reopened.insert_many(vec![object(json!({"name": "Bob"}))]).is_err());
        let ann = reopened.find(&field("_id", Condition::Eq(ids[0].clone())), &FindOptions::default()).unwrap();
        assert_eq!(ann[0]["stats"]["kills"], json!(6));
        close_all();
        let _ = std::fs::remove_dir_all(&root);
    }
}
