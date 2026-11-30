use std::collections::HashMap;

use serde_json::{Map, Value as Json};

use super::IndexInfo;

pub const MAGIC: &[u8] = b"SHDS\x01";

const KEY: u8 = 1;
const PUT: u8 = 2;
const DEL: u8 = 3;
const INDEX: u8 = 4;
const DROP_INDEX: u8 = 5;

const NULL: u8 = 0;
const FALSE: u8 = 1;
const TRUE: u8 = 2;
const INTEGER: u8 = 3;
const FLOAT: u8 = 4;
const STRING: u8 = 5;
const ARRAY: u8 = 6;
const OBJECT: u8 = 7;

const MAX_DEPTH: usize = 128;

#[derive(Debug, PartialEq)]
pub enum Record {
    Put(Json),
    Del(Json),
    Index(IndexInfo),
    DropIndex(String),
}

#[derive(Default)]
pub struct Dictionary {
    ids: HashMap<String, u32>,
    names: Vec<String>,
}

fn write_varint(out: &mut Vec<u8>, mut value: u64) {
    while value >= 0x80 {
        out.push((value as u8) | 0x80);
        value >>= 7;
    }
    out.push(value as u8);
}

fn read_varint(bytes: &[u8], at: &mut usize) -> Option<u64> {
    let mut value = 0u64;
    for shift in (0..64).step_by(7) {
        let byte = *bytes.get(*at)?;
        *at += 1;
        value |= ((byte & 0x7f) as u64) << shift;
        if byte & 0x80 == 0 {
            return Some(value);
        }
    }
    None
}

fn frame(out: &mut Vec<u8>, kind: u8, payload: &[u8]) {
    out.push(kind);
    write_varint(out, payload.len() as u64);
    out.extend_from_slice(payload);
    let mut hasher = crc32fast::Hasher::new();
    hasher.update(&[kind]);
    hasher.update(payload);
    out.extend_from_slice(&hasher.finalize().to_le_bytes());
}

impl Dictionary {
    fn key(&mut self, name: &str, pending: &mut Vec<u32>) -> u32 {
        if let Some(id) = self.ids.get(name) {
            return *id;
        }
        let id = self.names.len() as u32;
        self.ids.insert(name.to_string(), id);
        self.names.push(name.to_string());
        pending.push(id);
        id
    }

    fn value(&mut self, value: &Json, out: &mut Vec<u8>, pending: &mut Vec<u32>, depth: usize) -> Result<(), String> {
        if depth > MAX_DEPTH {
            return Err(String::from("the document is nested too deeply"));
        }
        match value {
            Json::Null => out.push(NULL),
            Json::Bool(false) => out.push(FALSE),
            Json::Bool(true) => out.push(TRUE),
            Json::Number(number) => match number.as_i64() {
                Some(integer) => {
                    out.push(INTEGER);
                    write_varint(out, ((integer << 1) ^ (integer >> 63)) as u64);
                }
                None => {
                    out.push(FLOAT);
                    out.extend_from_slice(&number.as_f64().unwrap_or(0.0).to_le_bytes());
                }
            },
            Json::String(text) => {
                out.push(STRING);
                write_varint(out, text.len() as u64);
                out.extend_from_slice(text.as_bytes());
            }
            Json::Array(items) => {
                out.push(ARRAY);
                write_varint(out, items.len() as u64);
                for item in items {
                    self.value(item, out, pending, depth + 1)?;
                }
            }
            Json::Object(map) => {
                out.push(OBJECT);
                write_varint(out, map.len() as u64);
                for (key, item) in map {
                    let id = self.key(key, pending);
                    write_varint(out, id as u64);
                    self.value(item, out, pending, depth + 1)?;
                }
            }
        }
        Ok(())
    }

    pub fn encode(&mut self, record: &Record, out: &mut Vec<u8>, limit: usize) -> Result<usize, String> {
        let mut payload = Vec::new();
        let mut pending = Vec::new();
        let kind = match record {
            Record::Put(value) | Record::Del(value) => {
                let mark = self.names.len();
                if let Err(problem) = self.value(value, &mut payload, &mut pending, 0) {
                    self.rollback(mark);
                    return Err(problem);
                }
                if payload.len() > limit {
                    self.rollback(mark);
                    return Err(format!("documents can be at most {} MB, this one is {:.1} MB", limit / 1024 / 1024, payload.len() as f64 / 1024.0 / 1024.0));
                }
                if matches!(record, Record::Put(_)) { PUT } else { DEL }
            }
            Record::Index(info) => {
                payload.push(u8::from(info.unique));
                payload.extend_from_slice(info.field.as_bytes());
                INDEX
            }
            Record::DropIndex(field) => {
                payload.extend_from_slice(field.as_bytes());
                DROP_INDEX
            }
        };
        for id in pending {
            frame(out, KEY, self.names[id as usize].as_bytes());
        }
        frame(out, kind, &payload);
        Ok(payload.len())
    }

    fn rollback(&mut self, mark: usize) {
        for name in self.names.drain(mark..) {
            self.ids.remove(&name);
        }
    }

    fn decode_value(&self, bytes: &[u8], at: &mut usize, depth: usize) -> Option<Json> {
        if depth > MAX_DEPTH {
            return None;
        }
        let tag = *bytes.get(*at)?;
        *at += 1;
        Some(match tag {
            NULL => Json::Null,
            FALSE => Json::Bool(false),
            TRUE => Json::Bool(true),
            INTEGER => {
                let raw = read_varint(bytes, at)?;
                Json::from(((raw >> 1) as i64) ^ -((raw & 1) as i64))
            }
            FLOAT => {
                let slice: [u8; 8] = bytes.get(*at..*at + 8)?.try_into().ok()?;
                *at += 8;
                serde_json::Number::from_f64(f64::from_le_bytes(slice)).map(Json::Number).unwrap_or(Json::Null)
            }
            STRING => {
                let length = read_varint(bytes, at)? as usize;
                let text = std::str::from_utf8(bytes.get(*at..at.checked_add(length)?)?).ok()?.to_string();
                *at += length;
                Json::String(text)
            }
            ARRAY => {
                let count = read_varint(bytes, at)? as usize;
                let mut items = Vec::with_capacity(count.min(bytes.len()));
                for _ in 0..count {
                    items.push(self.decode_value(bytes, at, depth + 1)?);
                }
                Json::Array(items)
            }
            OBJECT => {
                let count = read_varint(bytes, at)? as usize;
                let mut map = Map::new();
                for _ in 0..count {
                    let id = read_varint(bytes, at)? as usize;
                    let key = self.names.get(id)?.clone();
                    let value = self.decode_value(bytes, at, depth + 1)?;
                    map.insert(key, value);
                }
                Json::Object(map)
            }
            _ => return None,
        })
    }

    pub fn decode(&mut self, bytes: &[u8]) -> (Vec<Record>, usize) {
        let mut records = Vec::new();
        if !bytes.starts_with(MAGIC) {
            return (records, 0);
        }
        let mut at = MAGIC.len();
        let mut good = at;
        while at < bytes.len() {
            let Some(&kind) = bytes.get(at) else {
                break;
            };
            at += 1;
            let Some(length) = read_varint(bytes, &mut at) else {
                break;
            };
            let Some(end) = at.checked_add(length as usize).filter(|end| end + 4 <= bytes.len()) else {
                break;
            };
            let payload = &bytes[at..end];
            let stored = u32::from_le_bytes(bytes[end..end + 4].try_into().expect("four bytes"));
            let mut hasher = crc32fast::Hasher::new();
            hasher.update(&[kind]);
            hasher.update(payload);
            if hasher.finalize() != stored {
                break;
            }
            let record = match kind {
                KEY => match std::str::from_utf8(payload) {
                    Ok(name) => {
                        self.ids.insert(name.to_string(), self.names.len() as u32);
                        self.names.push(name.to_string());
                        None
                    }
                    Err(_) => break,
                },
                PUT | DEL => {
                    let mut cursor = 0;
                    match self.decode_value(payload, &mut cursor, 0).filter(|_| cursor == payload.len()) {
                        Some(value) if kind == PUT => Some(Record::Put(value)),
                        Some(value) => Some(Record::Del(value)),
                        None => break,
                    }
                }
                INDEX => match payload.split_first() {
                    Some((unique, field)) => match std::str::from_utf8(field) {
                        Ok(field) => Some(Record::Index(IndexInfo { field: field.to_string(), unique: *unique != 0 })),
                        Err(_) => break,
                    },
                    None => break,
                },
                DROP_INDEX => match std::str::from_utf8(payload) {
                    Ok(field) => Some(Record::DropIndex(field.to_string())),
                    Err(_) => break,
                },
                _ => break,
            };
            if let Some(record) = record {
                records.push(record);
            }
            at = end + 4;
            good = at;
        }
        (records, good)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn records_round_trip_and_stop_at_damage() {
        let mut writer = Dictionary::default();
        let mut bytes = MAGIC.to_vec();
        let first = json!({"_id": "a", "name": "Ann", "level": 12, "ratio": 0.25, "tags": ["x", true, null], "stats": {"kills": -4}});
        let second = json!({"_id": "b", "name": "Bob", "level": 3});
        writer.encode(&Record::Put(first.clone()), &mut bytes, usize::MAX).unwrap();
        writer.encode(&Record::Put(second.clone()), &mut bytes, usize::MAX).unwrap();
        writer.encode(&Record::Index(IndexInfo { field: "name".into(), unique: true }), &mut bytes, usize::MAX).unwrap();
        writer.encode(&Record::Del(json!("a")), &mut bytes, usize::MAX).unwrap();
        assert!(writer.encode(&Record::Put(json!({"huge": "x".repeat(100)})), &mut bytes, 50).is_err());
        assert!(!writer.ids.contains_key("huge"));
        let mut many = MAGIC.to_vec();
        let mut sizing = Dictionary::default();
        let mut json_size = 0;
        for index in 0..200 {
            let player = json!({"_id": format!("player{index}"), "userId": 1000 + index, "name": format!("Player{index}"), "level": index % 50, "coins": index * 37, "inventory": ["Sword", "Shield"], "stats": {"kills": index, "deaths": index / 2}});
            json_size += serde_json::to_vec(&player).unwrap().len() + 1;
            sizing.encode(&Record::Put(player), &mut many, usize::MAX).unwrap();
        }
        assert!(many.len() * 10 < json_size * 7, "{} vs {json_size}", many.len());
        let mut reader = Dictionary::default();
        let (records, good) = reader.decode(&bytes);
        assert_eq!(good, bytes.len());
        assert_eq!(records, vec![Record::Put(first), Record::Put(second.clone()), Record::Index(IndexInfo { field: "name".into(), unique: true }), Record::Del(json!("a"))]);
        let mut damaged = bytes.clone();
        let last = damaged.len() - 2;
        damaged[last] ^= 0xff;
        let (records, good) = Dictionary::default().decode(&damaged);
        assert_eq!(records.len(), 3);
        assert!(good < damaged.len());
    }
}
