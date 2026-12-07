use std::collections::HashSet;
use std::ffi::c_void;
use std::sync::Arc;

use mlua::{Error, Lua, MultiValue, Value, WeakLua};

use super::ray_api::Ray;
use crate::instance::Variant;
use crate::signal::SignalArgs;

pub const MAX_DEPTH: usize = 32;
pub const MAX_ENTRIES: usize = 1_000_000;
pub const MAX_BYTES: usize = 256 << 20;

#[derive(Clone, Debug)]
pub enum Message {
    Nil,
    Bool(bool),
    Number(f64),
    Vector(f32, f32, f32),
    String(Arc<[u8]>),
    Buffer(Arc<[u8]>),
    Value(Variant),
    Ray(Ray),
    Table(Arc<[(Message, Message)]>),
    Alloc(Arc<super::alloc_api::AllocSnapshot>),
    Packet(Arc<[u8]>),
}


#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Strict,
    Lossy,
}

struct Capture {
    mode: Mode,
    entries: usize,
    bytes: usize,
    path: HashSet<*const c_void>,
}

impl Capture {
    fn new(mode: Mode) -> Self {
        Self { mode, entries: 0, bytes: 0, path: HashSet::new() }
    }

    fn refuse(&self, message: String) -> mlua::Result<Message> {
        match self.mode {
            Mode::Strict => Err(Error::runtime(message)),
            Mode::Lossy => Ok(Message::Nil),
        }
    }

    fn charge(&mut self, bytes: usize) -> mlua::Result<()> {
        self.entries += 1;
        self.bytes = self.bytes.saturating_add(bytes);
        if self.entries > MAX_ENTRIES || self.bytes > MAX_BYTES {
            return Err(Error::runtime(format!("the message is too large (at most {MAX_ENTRIES} values and {} MiB)", MAX_BYTES >> 20)));
        }
        Ok(())
    }

    fn value(&mut self, lua: &Lua, value: &Value, depth: usize) -> mlua::Result<Message> {
        if depth > MAX_DEPTH {
            return Err(Error::runtime(format!("the message is nested more than {MAX_DEPTH} tables deep")));
        }
        Ok(match value {
            Value::Nil => Message::Nil,
            Value::Boolean(value) => Message::Bool(*value),
            Value::Integer(value) => Message::Number(*value as f64),
            Value::Number(value) => Message::Number(*value),
            Value::Vector(vector) => Message::Vector(vector.x(), vector.y(), vector.z()),
            Value::String(text) => {
                let bytes = text.as_bytes();
                self.charge(bytes.len())?;
                Message::String(Arc::from(&bytes[..]))
            }
            Value::Buffer(buffer) => {
                let bytes = buffer.to_vec();
                self.charge(bytes.len())?;
                Message::Buffer(Arc::from(bytes))
            }
            Value::Table(table) => {
                let table = super::unproxy(table);
                let pointer = table.to_pointer();
                if !self.path.insert(pointer) {
                    return self.refuse(String::from("messages can't contain a table that contains itself"));
                }
                let mut pairs = Vec::new();
                for pair in table.pairs::<Value, Value>() {
                    let (key, value) = pair?;
                    self.charge(16)?;
                    let key = self.value(lua, &key, depth + 1)?;
                    if matches!(key, Message::Nil) {
                        continue;
                    }
                    let value = self.value(lua, &value, depth + 1)?;
                    pairs.push((key, value));
                }
                self.path.remove(&pointer);
                Message::Table(Arc::from(pairs))
            }
            Value::UserData(userdata) => {
                self.charge(32)?;
                if let Some(variant) = super::convert::userdata_variant(userdata) {
                    return Ok(Message::Value(variant));
                }
                if let Ok(ray) = userdata.borrow::<Ray>() {
                    return Ok(Message::Ray(*ray));
                }
                if let Ok(packet) = userdata.borrow::<super::connection_api::LuaPacket>() {
                    self.charge(packet.0.len())?;
                    return Ok(Message::Packet(Arc::from(packet.0.as_bytes())));
                }
                if let Some(snapshot) = super::alloc_api::snapshot(lua, value) {
                    return match snapshot {
                        Ok(snapshot) => {
                            self.charge(snapshot.size())?;
                            Ok(Message::Alloc(Arc::new(snapshot)))
                        }
                        Err(error) => match self.mode {
                            Mode::Strict => Err(error),
                            Mode::Lossy => Ok(Message::Nil),
                        },
                    };
                }
                let name = userdata.type_name().map(|name| name.to_string_lossy()).unwrap_or_else(|_| String::from("userdata"));
                return self.refuse(format!("messages can't contain a {name}"));
            }
            other => return self.refuse(format!("messages can't contain a {}", other.type_name())),
        })
    }
}

pub fn capture(lua: &Lua, value: &Value, mode: Mode) -> mlua::Result<Message> {
    Capture::new(mode).value(lua, value, 0)
}

pub fn capture_all<'a>(lua: &Lua, values: impl IntoIterator<Item = &'a Value>, mode: Mode) -> mlua::Result<Vec<Message>> {
    let mut capture = Capture::new(mode);
    values.into_iter().map(|value| capture.value(lua, value, 0)).collect()
}

impl Message {
    pub fn to_lua(&self, lua: &Lua) -> mlua::Result<Value> {
        Ok(match self {
            Self::Nil => Value::Nil,
            Self::Bool(value) => Value::Boolean(*value),
            Self::Number(value) => Value::Number(*value),
            Self::Vector(x, y, z) => Value::Vector(mlua::Vector::new(*x, *y, *z)),
            Self::String(bytes) => Value::String(lua.create_string(&bytes[..])?),
            Self::Buffer(bytes) => Value::Buffer(lua.create_buffer(&bytes[..])?),
            Self::Value(variant) => super::convert::variant_to_lua(lua, variant.clone())?,
            Self::Ray(ray) => Value::UserData(lua.create_userdata(*ray)?),
            Self::Table(pairs) => {
                let table = lua.create_table_with_capacity(0, pairs.len())?;
                for (key, value) in pairs.iter() {
                    table.raw_set(key.to_lua(lua)?, value.to_lua(lua)?)?;
                }
                Value::Table(table)
            }
            Self::Alloc(snapshot) => super::alloc_api::restore(lua, snapshot)?,
            Self::Packet(bytes) => match shade_net::Packet::from_bytes(bytes.to_vec()) {
                Ok(packet) => super::connection_api::packet_value(lua, packet)?,
                Err(_) => Value::Buffer(lua.create_buffer(&bytes[..])?),
            },
        })
    }

    pub fn weight(&self) -> usize {
        match self {
            Self::String(bytes) | Self::Buffer(bytes) | Self::Packet(bytes) => 16 + bytes.len(),
            Self::Table(pairs) => 16 + pairs.iter().map(|(key, value)| key.weight() + value.weight()).sum::<usize>(),
            Self::Alloc(snapshot) => 64 + snapshot.size(),
            _ => 16,
        }
    }
}

pub fn restore_all(lua: &Lua, messages: &[Message]) -> mlua::Result<MultiValue> {
    messages.iter().map(|message| message.to_lua(lua)).collect::<mlua::Result<Vec<_>>>().map(MultiValue::from_vec)
}

pub fn builder(messages: Arc<[Message]>) -> SignalArgs {
    SignalArgs::Builder(Arc::new(move |lua| restore_all(lua, &messages)))
}

pub fn portable_args(origin: &WeakLua, args: &SignalArgs) -> SignalArgs {
    let SignalArgs::Lua(values) = args else {
        return args.clone();
    };
    let Some(lua) = origin.try_upgrade() else {
        return SignalArgs::Variants(Vec::new());
    };
    match capture_all(&lua, values.iter(), Mode::Lossy) {
        Ok(messages) => builder(Arc::from(messages)),
        Err(_) => SignalArgs::Variants(Vec::new()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::datatypes::{CFrame, Vector3};

    #[test]
    fn messages_round_trip_between_states() {
        let source = Lua::new();
        let target = Lua::new();
        let table = source.create_table().unwrap();
        table.set("name", "lobby").unwrap();
        table.set("port", 1111).unwrap();
        table.set("spawn", CFrame::from_position(1.0, 2.0, 3.0)).unwrap();
        table.set("blob", source.create_buffer([1u8, 2, 3]).unwrap()).unwrap();
        let nested = source.create_table().unwrap();
        nested.push(true).unwrap();
        nested.push("two").unwrap();
        table.set("list", nested).unwrap();
        let message = capture(&source, &Value::Table(table), Mode::Strict).unwrap();
        let Value::Table(copy) = message.to_lua(&target).unwrap() else {
            panic!("expected a table");
        };
        assert_eq!(copy.get::<String>("name").unwrap(), "lobby");
        assert_eq!(copy.get::<f64>("port").unwrap(), 1111.0);
        assert_eq!(copy.get::<CFrame>("spawn").unwrap().position(), Vector3::new(1.0, 2.0, 3.0));
        let Value::Buffer(blob) = copy.get::<Value>("blob").unwrap() else {
            panic!("expected a buffer");
        };
        assert_eq!(blob.to_vec(), vec![1, 2, 3]);
        assert_eq!(copy.get::<mlua::Table>("list").unwrap().get::<String>(2).unwrap(), "two");
    }

    #[test]
    fn strict_messages_refuse_functions_and_cycles() {
        let lua = Lua::new();
        let function = lua.create_function(|_, ()| Ok(())).unwrap();
        assert!(capture(&lua, &Value::Function(function.clone()), Mode::Strict).is_err());
        assert!(matches!(capture(&lua, &Value::Function(function), Mode::Lossy).unwrap(), Message::Nil));
        let looped = lua.create_table().unwrap();
        looped.set("self", &looped).unwrap();
        assert!(capture(&lua, &Value::Table(looped), Mode::Strict).is_err());
        let shared = lua.create_table().unwrap();
        let twice = lua.create_table().unwrap();
        twice.set("a", &shared).unwrap();
        twice.set("b", &shared).unwrap();
        assert!(capture(&lua, &Value::Table(twice), Mode::Strict).is_ok());
    }
}
