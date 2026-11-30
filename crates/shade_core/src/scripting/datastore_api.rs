use std::path::{Path, PathBuf};

use mlua::{Function, Lua, MultiValue, Table, Thread, Value};
use serde_json::Value as Json;

use super::runtime_handle;
use super::scheduler::ResumeArgs;
use crate::datastore::{GLOBAL, ORDERED, Record, Snapshot, Store, list_stores};

const MAX_DEPTH: usize = 64;

pub fn lua_to_json(value: &Value, depth: usize) -> Result<Json, String> {
    if depth > MAX_DEPTH {
        return Err(String::from("the value is nested too deeply to save"));
    }
    Ok(match value {
        Value::Nil => Json::Null,
        Value::Boolean(flag) => Json::Bool(*flag),
        Value::Integer(number) => Json::from(*number),
        Value::Number(number) => {
            if !number.is_finite() {
                return Err(String::from("NaN and infinity can't be saved"));
            }
            if number.fract() == 0.0 && number.abs() < 9.0e15 { Json::from(*number as i64) } else { Json::from(*number) }
        }
        Value::String(text) => Json::String(text.to_str().map_err(|_| String::from("strings must be valid UTF-8 to be saved"))?.to_string()),
        Value::Table(table) => {
            let table = &super::unproxy(table);
            let length = table.raw_len();
            let count = table.clone().pairs::<Value, Value>().count();
            if length > 0 && count == length {
                let mut items = Vec::with_capacity(length);
                for index in 1..=length {
                    items.push(lua_to_json(&table.raw_get::<Value>(index).map_err(|error| error.to_string())?, depth + 1)?);
                }
                Json::Array(items)
            } else {
                let mut map = serde_json::Map::new();
                for pair in table.clone().pairs::<Value, Value>() {
                    let (key, item) = pair.map_err(|error| error.to_string())?;
                    let Value::String(key) = key else {
                        return Err(String::from("tables can only be saved with string keys or as arrays"));
                    };
                    let key = key.to_str().map_err(|_| String::from("keys must be valid UTF-8"))?.to_string();
                    map.insert(key, lua_to_json(&item, depth + 1)?);
                }
                Json::Object(map)
            }
        }
        other => return Err(format!("a {} can't be saved in a DataStore", other.type_name())),
    })
}

pub fn json_to_lua(lua: &Lua, value: &Json) -> mlua::Result<Value> {
    Ok(match value {
        Json::Null => Value::Nil,
        Json::Bool(flag) => Value::Boolean(*flag),
        Json::Number(number) => match number.as_i64() {
            Some(integer) => Value::Number(integer as f64),
            None => Value::Number(number.as_f64().unwrap_or(0.0)),
        },
        Json::String(text) => Value::String(lua.create_string(text)?),
        Json::Array(items) => {
            let table = lua.create_table_with_capacity(items.len(), 0)?;
            for (index, item) in items.iter().enumerate() {
                table.raw_set(index + 1, json_to_lua(lua, item)?)?;
            }
            Value::Table(table)
        }
        Json::Object(map) => {
            let table = lua.create_table_with_capacity(0, map.len())?;
            for (key, item) in map {
                table.raw_set(key.as_str(), json_to_lua(lua, item)?)?;
            }
            Value::Table(table)
        }
    })
}

enum Reply {
    Value(Option<Record>),
    Info(Record),
    Swap(Result<Record, Option<Record>>),
    Number(Record),
    Keys(Vec<String>, Option<usize>),
    Sorted(Vec<(String, f64)>, Option<usize>),
    Versions(Vec<Snapshot>),
    Snapshot(Option<Snapshot>),
    Nothing,
}

fn info_table(lua: &Lua, record: &Record) -> mlua::Result<Value> {
    let table = lua.create_table()?;
    table.set("version", record.version)?;
    table.set("created", record.created)?;
    table.set("updated", record.updated)?;
    table.set("userIds", record.user_ids.clone())?;
    table.set("metadata", json_to_lua(lua, &record.metadata)?)?;
    Ok(Value::Table(table))
}

fn cursor_value(cursor: Option<usize>) -> Value {
    cursor.map(|cursor| Value::Number(cursor as f64)).unwrap_or(Value::Nil)
}

impl Reply {
    fn into_lua(self, lua: &Lua) -> mlua::Result<MultiValue> {
        let values = match self {
            Reply::Value(Some(record)) => vec![json_to_lua(lua, &record.value)?, info_table(lua, &record)?],
            Reply::Value(None) | Reply::Snapshot(None) | Reply::Nothing => vec![Value::Nil, Value::Nil],
            Reply::Info(record) => vec![info_table(lua, &record)?],
            Reply::Swap(Ok(record)) => vec![Value::Boolean(true), info_table(lua, &record)?],
            Reply::Swap(Err(_)) => vec![Value::Boolean(false)],
            Reply::Number(record) => vec![json_to_lua(lua, &record.value)?, info_table(lua, &record)?],
            Reply::Keys(keys, cursor) => vec![Value::Table(lua.create_sequence_from(keys)?), cursor_value(cursor)],
            Reply::Sorted(entries, cursor) => {
                let list = lua.create_table_with_capacity(entries.len(), 0)?;
                for (index, (key, value)) in entries.into_iter().enumerate() {
                    let entry = lua.create_table()?;
                    entry.set("key", key)?;
                    entry.set("value", value)?;
                    list.raw_set(index + 1, entry)?;
                }
                vec![Value::Table(list), cursor_value(cursor)]
            }
            Reply::Versions(snapshots) => {
                let list = lua.create_table_with_capacity(snapshots.len(), 0)?;
                for (index, snapshot) in snapshots.iter().enumerate() {
                    let entry = lua.create_table()?;
                    entry.set("version", snapshot.version)?;
                    entry.set("updated", snapshot.updated)?;
                    entry.set("deleted", snapshot.deleted)?;
                    list.raw_set(index + 1, entry)?;
                }
                vec![Value::Table(list)]
            }
            Reply::Snapshot(Some(snapshot)) => {
                let info = lua.create_table()?;
                info.set("version", snapshot.version)?;
                info.set("created", snapshot.updated)?;
                info.set("updated", snapshot.updated)?;
                vec![json_to_lua(lua, &snapshot.value)?, Value::Table(info)]
            }
        };
        Ok(MultiValue::from_vec(values))
    }
}

type Job = Box<dyn FnOnce(&Path) -> Result<Reply, String> + Send>;

pub(crate) fn root_of(lua: &Lua) -> mlua::Result<PathBuf> {
    let runtime = runtime_handle(lua)?;
    Ok(if runtime.is_studio { runtime.project_root.join(".shade").join("datastore") } else { runtime.project_root.join("datastore") })
}

fn primitive(lua: &Lua, wrap_yielding: &Function, prepare: impl Fn(&[Value]) -> Result<Job, String> + Send + 'static) -> mlua::Result<Function> {
    let implementation = lua.create_function(move |lua, (thread, args): (Thread, MultiValue)| {
        let args: Vec<Value> = args.into_vec();
        let job = prepare(&args).map_err(mlua::Error::runtime)?;
        let root = root_of(lua)?;
        let remote = runtime_handle(lua)?.scheduler.remote();
        crate::tasks::spawn_blocking(move || {
            let args = match job(&root) {
                Ok(reply) => ResumeArgs::success(ResumeArgs::Callback(Box::new(move |lua| reply.into_lua(lua)))),
                Err(message) => ResumeArgs::Failure(message),
            };
            remote.resume(thread, args);
        });
        Ok(false)
    })?;
    wrap_yielding.call(implementation)
}

fn text(args: &[Value], index: usize, label: &str) -> Result<String, String> {
    match args.get(index) {
        Some(Value::String(value)) => value.to_str().map(|value| value.to_string()).map_err(|_| format!("{label} must be valid UTF-8")),
        Some(Value::Integer(value)) => Ok(value.to_string()),
        Some(Value::Number(value)) => Ok(value.to_string()),
        _ => Err(format!("{label} must be a string")),
    }
}

fn number(args: &[Value], index: usize) -> Option<f64> {
    match args.get(index) {
        Some(Value::Integer(value)) => Some(*value as f64),
        Some(Value::Number(value)) => Some(*value),
        _ => None,
    }
}

fn user_ids(args: &[Value], index: usize) -> Result<Option<Vec<i64>>, String> {
    match args.get(index) {
        None | Some(Value::Nil) => Ok(None),
        Some(value @ Value::Table(_)) => match lua_to_json(value, 0)? {
            Json::Array(items) => items.iter().map(|item| item.as_i64().ok_or_else(|| String::from("user IDs must be whole numbers"))).collect::<Result<Vec<_>, _>>().map(Some),
            Json::Object(map) if map.is_empty() => Ok(Some(Vec::new())),
            _ => Err(String::from("user IDs must be an array of numbers")),
        },
        Some(_) => Err(String::from("user IDs must be an array of numbers")),
    }
}

fn metadata(args: &[Value], index: usize) -> Result<Json, String> {
    match args.get(index) {
        None | Some(Value::Nil) => Ok(Json::Null),
        Some(value) => lua_to_json(value, 0),
    }
}

fn store_of(args: &[Value]) -> Result<(String, String, String), String> {
    let kind = text(args, 0, "kind")?;
    if kind != GLOBAL && kind != ORDERED {
        return Err(String::from("unknown DataStore kind"));
    }
    Ok((kind, text(args, 1, "DataStore name")?, text(args, 2, "Scope")?))
}

fn open(root: &Path, kind: &str, name: &str, scope: &str) -> Result<Store, String> {
    Store::new(root, kind, name, scope)
}

fn primitives(lua: &Lua, wrap_yielding: &Function) -> mlua::Result<Table> {
    let table = lua.create_table()?;
    table.set(
        "get",
        primitive(lua, wrap_yielding, |args| {
            let (kind, name, scope) = store_of(args)?;
            let key = text(args, 3, "Key")?;
            Ok(Box::new(move |root| open(root, &kind, &name, &scope)?.get(&key).map(Reply::Value)))
        })?,
    )?;
    table.set(
        "set",
        primitive(lua, wrap_yielding, |args| {
            let (kind, name, scope) = store_of(args)?;
            let key = text(args, 3, "Key")?;
            let value = lua_to_json(args.get(4).unwrap_or(&Value::Nil), 0)?;
            let ids = user_ids(args, 5)?.unwrap_or_default();
            let meta = metadata(args, 6)?;
            Ok(Box::new(move |root| match open(root, &kind, &name, &scope)?.write(&key, value, ids, meta, None)? {
                Ok(record) => Ok(Reply::Info(record)),
                Err(_) => Err(String::from("SetAsync could not save")),
            }))
        })?,
    )?;
    table.set(
        "swap",
        primitive(lua, wrap_yielding, |args| {
            let (kind, name, scope) = store_of(args)?;
            let key = text(args, 3, "Key")?;
            let value = lua_to_json(args.get(4).unwrap_or(&Value::Nil), 0)?;
            let expected = number(args, 5).unwrap_or(0.0).max(0.0) as u64;
            let ids = user_ids(args, 6)?.unwrap_or_default();
            let meta = metadata(args, 7)?;
            Ok(Box::new(move |root| open(root, &kind, &name, &scope)?.write(&key, value, ids, meta, Some(expected)).map(Reply::Swap)))
        })?,
    )?;
    table.set(
        "remove",
        primitive(lua, wrap_yielding, |args| {
            let (kind, name, scope) = store_of(args)?;
            let key = text(args, 3, "Key")?;
            Ok(Box::new(move |root| open(root, &kind, &name, &scope)?.remove(&key).map(Reply::Value)))
        })?,
    )?;
    table.set(
        "increment",
        primitive(lua, wrap_yielding, |args| {
            let (kind, name, scope) = store_of(args)?;
            let key = text(args, 3, "Key")?;
            let delta = number(args, 4).unwrap_or(1.0);
            let ids = user_ids(args, 5)?;
            Ok(Box::new(move |root| open(root, &kind, &name, &scope)?.increment(&key, delta, ids).map(Reply::Number)))
        })?,
    )?;
    table.set(
        "listKeys",
        primitive(lua, wrap_yielding, |args| {
            let (kind, name, scope) = store_of(args)?;
            let prefix = text(args, 3, "Prefix").unwrap_or_default();
            let cursor = number(args, 4).unwrap_or(0.0).max(0.0) as usize;
            let size = number(args, 5).unwrap_or(50.0).max(1.0) as usize;
            Ok(Box::new(move |root| {
                let (keys, next) = open(root, &kind, &name, &scope)?.list_keys(&prefix, cursor, size);
                Ok(Reply::Keys(keys, next))
            }))
        })?,
    )?;
    table.set(
        "sorted",
        primitive(lua, wrap_yielding, |args| {
            let name = text(args, 0, "DataStore name")?;
            let scope = text(args, 1, "Scope")?;
            let ascending = matches!(args.get(2), Some(Value::Boolean(true)));
            let size = number(args, 3).unwrap_or(50.0).max(1.0) as usize;
            let minimum = number(args, 4);
            let maximum = number(args, 5);
            let cursor = number(args, 6).unwrap_or(0.0).max(0.0) as usize;
            Ok(Box::new(move |root| {
                let (entries, next) = open(root, ORDERED, &name, &scope)?.sorted(ascending, size, minimum, maximum, cursor);
                Ok(Reply::Sorted(entries, next))
            }))
        })?,
    )?;
    table.set(
        "versions",
        primitive(lua, wrap_yielding, |args| {
            let (kind, name, scope) = store_of(args)?;
            let key = text(args, 3, "Key")?;
            Ok(Box::new(move |root| open(root, &kind, &name, &scope)?.versions(&key).map(Reply::Versions)))
        })?,
    )?;
    table.set(
        "version",
        primitive(lua, wrap_yielding, |args| {
            let (kind, name, scope) = store_of(args)?;
            let key = text(args, 3, "Key")?;
            let version = number(args, 4).ok_or("Version must be a number")?.max(0.0) as u64;
            Ok(Box::new(move |root| open(root, &kind, &name, &scope)?.version(&key, version).map(Reply::Snapshot)))
        })?,
    )?;
    table.set(
        "removeVersion",
        primitive(lua, wrap_yielding, |args| {
            let (kind, name, scope) = store_of(args)?;
            let key = text(args, 3, "Key")?;
            let version = number(args, 4).ok_or("Version must be a number")?.max(0.0) as u64;
            Ok(Box::new(move |root| open(root, &kind, &name, &scope)?.remove_version(&key, version).map(|_| Reply::Nothing)))
        })?,
    )?;
    table.set(
        "listStores",
        primitive(lua, wrap_yielding, |args| {
            let prefix = text(args, 0, "Prefix").unwrap_or_default();
            let cursor = number(args, 1).unwrap_or(0.0).max(0.0) as usize;
            let size = number(args, 2).unwrap_or(50.0).max(1.0) as usize;
            Ok(Box::new(move |root| {
                let (names, next) = list_stores(root, &prefix, cursor, size);
                Ok(Reply::Keys(names, next))
            }))
        })?,
    )?;
    Ok(table)
}

const API: &str = include_str!("datastore.luau");

pub fn datastore_methods(lua: &Lua, wrap_yielding: &Function) -> mlua::Result<Vec<(&'static str, Function)>> {
    let primitives = primitives(lua, wrap_yielding)?;
    let api: Table = lua.load(API).set_name("=DataStoreService").call(primitives)?;
    let mut methods: Vec<(&'static str, Function)> = ["GetDataStore", "GetGlobalDataStore", "GetOrderedDataStore", "ListDataStoresAsync", "GetRequestBudgetForRequestType"]
        .into_iter()
        .map(|name| api.get::<Function>(name).map(|function| (name, function)))
        .collect::<mlua::Result<_>>()?;
    methods.push(("GetDataSection", super::datasection_api::get_data_section(lua, wrap_yielding)?));
    Ok(methods)
}

crate::luau_types!(
    crate::typedefs::TypeSection::Declarations,
    40,
    r#"
export type DataStoreKeyInfo = {
	Version: string,
	CreatedTime: number,
	UpdatedTime: number,
	GetUserIds: (self: DataStoreKeyInfo) -> { number },
	GetMetadata: (self: DataStoreKeyInfo) -> { [string]: any },
}
export type DataStorePages<T> = {
	IsFinished: boolean,
	GetCurrentPage: (self: DataStorePages<T>) -> { T },
	AdvanceToNextPageAsync: (self: DataStorePages<T>) -> (),
}
export type DataStoreSetOptions = { Metadata: { [string]: any }? }
export type DataStore = {
	Name: string,
	Scope: string,
	GetAsync: (self: DataStore, key: string) -> (any, DataStoreKeyInfo?),
	SetAsync: (self: DataStore, key: string, value: any, userIds: { number }?, options: DataStoreSetOptions?) -> string,
	UpdateAsync: (self: DataStore, key: string, transform: (any, DataStoreKeyInfo?) -> (any, { number }?, { [string]: any }?)) -> (any, DataStoreKeyInfo?),
	IncrementAsync: (self: DataStore, key: string, delta: number?, userIds: { number }?) -> number,
	RemoveAsync: (self: DataStore, key: string) -> (any, DataStoreKeyInfo?),
	ListKeysAsync: (self: DataStore, prefix: string?, pageSize: number?, cursor: number?) -> DataStorePages<{ KeyName: string }>,
	ListVersionsAsync: (self: DataStore, key: string, sortDirection: any?, minDate: number?, maxDate: number?, pageSize: number?) -> DataStorePages<{ Version: string, CreatedTime: number, IsDeleted: boolean }>,
	GetVersionAsync: (self: DataStore, key: string, version: string) -> (any, DataStoreKeyInfo?),
	RemoveVersionAsync: (self: DataStore, key: string, version: string) -> (),
}
export type OrderedDataStore = DataStore & {
	GetSortedAsync: (self: OrderedDataStore, ascending: boolean, pageSize: number, minValue: number?, maxValue: number?) -> DataStorePages<{ key: string, value: number }>,
}
"#
);

crate::luau_types!(
    crate::typedefs::TypeSection::ClassMembers("DataStoreService"),
    0,
    r#"
function GetDataStore(self, name: string, scope: string?): DataStore
function GetGlobalDataStore(self): DataStore
function GetOrderedDataStore(self, name: string, scope: string?): OrderedDataStore
function ListDataStoresAsync(self, prefix: string?, pageSize: number?, cursor: number?): DataStorePages<{ DataStoreName: string }>
function GetRequestBudgetForRequestType(self, requestType: any): number
"#
);
