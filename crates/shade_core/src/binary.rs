use std::collections::{BTreeMap, HashMap};

use uuid::Uuid;

use crate::instance::SerializedValue;
use crate::net::protocol::{ByteReader, ByteWriter, ProtocolError};
use crate::project::SerializedInstance;

pub const MAGIC: &[u8; 4] = b"SHDB";
const VERSION: u8 = 4;
const FIRST_VERSION_WITH_ATTRIBUTES: u8 = 2;
const FIRST_VERSION_WITH_SHADER_DATA: u8 = 3;
const FIRST_VERSION_WITH_TAGS: u8 = 4;
const COMPRESSION_LZ4: u8 = 1;

const VALUE_BOOL: u8 = 0;
const VALUE_NUMBER: u8 = 1;
const VALUE_STRING: u8 = 2;
const VALUE_VECTOR3: u8 = 3;
const VALUE_CFRAME: u8 = 4;
const VALUE_ENUM: u8 = 5;
const VALUE_INSTANCE: u8 = 6;
const VALUE_NIL_INSTANCE: u8 = 7;
const VALUE_UUID: u8 = 8;
const VALUE_COLOR3: u8 = 9;
const VALUE_VECTOR2: u8 = 10;
const VALUE_UDIM: u8 = 11;
const VALUE_UDIM2: u8 = 12;
const VALUE_RECT: u8 = 13;
const VALUE_COLOR_SEQUENCE: u8 = 14;
const VALUE_NUMBER_SEQUENCE: u8 = 15;

pub fn is_binary(bytes: &[u8]) -> bool {
    bytes.starts_with(MAGIC)
}

#[derive(Default)]
struct StringTable {
    indices: HashMap<String, u32>,
    strings: Vec<String>,
}

impl StringTable {
    fn intern(&mut self, value: &str) -> u32 {
        if let Some(index) = self.indices.get(value) {
            return *index;
        }
        let index = self.strings.len() as u32;
        self.strings.push(value.to_string());
        self.indices.insert(value.to_string(), index);
        index
    }

    fn collect(&mut self, instance: &SerializedInstance) {
        self.intern(&instance.class);
        self.intern(&instance.name);
        for tag in &instance.tags {
            self.intern(tag);
        }
        for (name, path) in &instance.shader_textures {
            self.intern(name);
            self.intern(path);
        }
        for (name, value) in instance.properties.iter().chain(&instance.attributes).chain(&instance.shader_parameters) {
            self.intern(name);
            if let SerializedValue::String(text) | SerializedValue::Enum(text) = value {
                self.intern(text);
            }
        }
        for child in &instance.children {
            self.collect(child);
        }
    }
}

fn write_uuid(writer: &mut ByteWriter, uuid: &Uuid) {
    writer.0.extend_from_slice(uuid.as_bytes());
}

fn write_value(writer: &mut ByteWriter, table: &StringTable, value: &SerializedValue) {
    match value {
        SerializedValue::Bool(value) => {
            writer.u8(VALUE_BOOL);
            writer.u8(*value as u8);
        }
        SerializedValue::Number(value) => {
            writer.u8(VALUE_NUMBER);
            writer.f64(*value);
        }
        SerializedValue::String(value) => {
            writer.u8(VALUE_STRING);
            writer.u32(table.indices[value]);
        }
        SerializedValue::Vector3(components) => {
            writer.u8(VALUE_VECTOR3);
            components.iter().for_each(|component| writer.f32(*component));
        }
        SerializedValue::CFrame(components) => {
            writer.u8(VALUE_CFRAME);
            components.iter().for_each(|component| writer.f32(*component));
        }
        SerializedValue::Color3(components) => {
            writer.u8(VALUE_COLOR3);
            components.iter().for_each(|component| writer.f32(*component));
        }
        SerializedValue::Vector2(components) => {
            writer.u8(VALUE_VECTOR2);
            components.iter().for_each(|component| writer.f32(*component));
        }
        SerializedValue::UDim(components) => {
            writer.u8(VALUE_UDIM);
            components.iter().for_each(|component| writer.f32(*component));
        }
        SerializedValue::UDim2(components) => {
            writer.u8(VALUE_UDIM2);
            components.iter().for_each(|component| writer.f32(*component));
        }
        SerializedValue::Rect(components) => {
            writer.u8(VALUE_RECT);
            components.iter().for_each(|component| writer.f32(*component));
        }
        SerializedValue::ColorSequence(keypoints) => {
            writer.u8(VALUE_COLOR_SEQUENCE);
            writer.u32(keypoints.len() as u32);
            keypoints.iter().flatten().for_each(|component| writer.f32(*component));
        }
        SerializedValue::NumberSequence(keypoints) => {
            writer.u8(VALUE_NUMBER_SEQUENCE);
            writer.u32(keypoints.len() as u32);
            keypoints.iter().flatten().for_each(|component| writer.f32(*component));
        }
        SerializedValue::Enum(value) => {
            writer.u8(VALUE_ENUM);
            writer.u32(table.indices[value]);
        }
        SerializedValue::Instance(Some(uuid)) => {
            writer.u8(VALUE_INSTANCE);
            write_uuid(writer, uuid);
        }
        SerializedValue::Instance(None) => writer.u8(VALUE_NIL_INSTANCE),
        SerializedValue::Uuid(uuid) => {
            writer.u8(VALUE_UUID);
            write_uuid(writer, uuid);
        }
    }
}

fn write_instance(writer: &mut ByteWriter, table: &StringTable, instance: &SerializedInstance) {
    writer.u32(table.indices[&instance.class]);
    write_uuid(writer, &instance.uuid);
    writer.u32(table.indices[&instance.name]);
    writer.u32(instance.properties.len() as u32);
    for (name, value) in &instance.properties {
        writer.u32(table.indices[name]);
        write_value(writer, table, value);
    }
    writer.u32(instance.attributes.len() as u32);
    for (name, value) in &instance.attributes {
        writer.u32(table.indices[name]);
        write_value(writer, table, value);
    }
    writer.u32(instance.shader_parameters.len() as u32);
    for (name, value) in &instance.shader_parameters {
        writer.u32(table.indices[name]);
        write_value(writer, table, value);
    }
    writer.u32(instance.shader_textures.len() as u32);
    for (name, path) in &instance.shader_textures {
        writer.u32(table.indices[name]);
        writer.u32(table.indices[path]);
    }
    writer.u32(instance.tags.len() as u32);
    for tag in &instance.tags {
        writer.u32(table.indices[tag]);
    }
    writer.u32(instance.children.len() as u32);
    for child in &instance.children {
        write_instance(writer, table, child);
    }
}

pub fn encode(root: &SerializedInstance) -> Vec<u8> {
    let mut table = StringTable::default();
    table.collect(root);
    let mut body = ByteWriter::default();
    body.u32(table.strings.len() as u32);
    for string in &table.strings {
        body.string(string);
    }
    write_instance(&mut body, &table, root);
    let mut out = Vec::with_capacity(body.0.len() / 2 + 8);
    out.extend_from_slice(MAGIC);
    out.push(VERSION);
    out.push(COMPRESSION_LZ4);
    out.extend_from_slice(&lz4_flex::compress_prepend_size(&body.0));
    out
}

fn read_uuid(reader: &mut ByteReader) -> Result<Uuid, ProtocolError> {
    let mut bytes = [0u8; 16];
    for byte in &mut bytes {
        *byte = reader.u8()?;
    }
    Ok(Uuid::from_bytes(bytes))
}

fn lookup(strings: &[String], reader: &mut ByteReader) -> Result<String, ProtocolError> {
    let index = reader.u32()? as usize;
    strings.get(index).cloned().ok_or_else(|| ProtocolError(format!("string index {index} out of range")))
}

fn read_value(reader: &mut ByteReader, strings: &[String]) -> Result<SerializedValue, ProtocolError> {
    Ok(match reader.u8()? {
        VALUE_BOOL => SerializedValue::Bool(reader.u8()? != 0),
        VALUE_NUMBER => SerializedValue::Number(reader.f64()?),
        VALUE_STRING => SerializedValue::String(lookup(strings, reader)?),
        VALUE_VECTOR3 => SerializedValue::Vector3([reader.f32()?, reader.f32()?, reader.f32()?]),
        VALUE_CFRAME => {
            let mut components = [0.0f32; 12];
            for component in &mut components {
                *component = reader.f32()?;
            }
            SerializedValue::CFrame(components)
        }
        VALUE_ENUM => SerializedValue::Enum(lookup(strings, reader)?),
        VALUE_COLOR3 => SerializedValue::Color3([reader.f32()?, reader.f32()?, reader.f32()?]),
        VALUE_VECTOR2 => SerializedValue::Vector2([reader.f32()?, reader.f32()?]),
        VALUE_UDIM => SerializedValue::UDim([reader.f32()?, reader.f32()?]),
        VALUE_UDIM2 => SerializedValue::UDim2([reader.f32()?, reader.f32()?, reader.f32()?, reader.f32()?]),
        VALUE_RECT => SerializedValue::Rect([reader.f32()?, reader.f32()?, reader.f32()?, reader.f32()?]),
        VALUE_COLOR_SEQUENCE => {
            let count = reader.u32()? as usize;
            if count > crate::datatypes::sequence_limit() {
                return Err(ProtocolError(format!("sequence has {count} keypoints")));
            }
            let mut keypoints = Vec::with_capacity(count);
            for _ in 0..count {
                keypoints.push([reader.f32()?, reader.f32()?, reader.f32()?, reader.f32()?]);
            }
            SerializedValue::ColorSequence(keypoints)
        }
        VALUE_NUMBER_SEQUENCE => {
            let count = reader.u32()? as usize;
            if count > crate::datatypes::sequence_limit() {
                return Err(ProtocolError(format!("sequence has {count} keypoints")));
            }
            let mut keypoints = Vec::with_capacity(count);
            for _ in 0..count {
                keypoints.push([reader.f32()?, reader.f32()?, reader.f32()?]);
            }
            SerializedValue::NumberSequence(keypoints)
        }
        VALUE_INSTANCE => SerializedValue::Instance(Some(read_uuid(reader)?)),
        VALUE_NIL_INSTANCE => SerializedValue::Instance(None),
        VALUE_UUID => SerializedValue::Uuid(read_uuid(reader)?),
        other => return Err(ProtocolError(format!("unknown value tag {other}"))),
    })
}

fn read_instance(reader: &mut ByteReader, strings: &[String], version: u8, depth: usize) -> Result<SerializedInstance, ProtocolError> {
    if depth > 512 {
        return Err(ProtocolError("instance tree is nested too deeply".into()));
    }
    let class = lookup(strings, reader)?;
    let uuid = read_uuid(reader)?;
    let name = lookup(strings, reader)?;
    let mut properties = BTreeMap::new();
    for _ in 0..reader.u32()? {
        let property = lookup(strings, reader)?;
        properties.insert(property, read_value(reader, strings)?);
    }
    let mut attributes = BTreeMap::new();
    if version >= FIRST_VERSION_WITH_ATTRIBUTES {
        for _ in 0..reader.u32()? {
            let attribute = lookup(strings, reader)?;
            attributes.insert(attribute, read_value(reader, strings)?);
        }
    }
    let mut shader_parameters = BTreeMap::new();
    let mut shader_textures = BTreeMap::new();
    if version >= FIRST_VERSION_WITH_SHADER_DATA {
        for _ in 0..reader.u32()? {
            let name = lookup(strings, reader)?;
            shader_parameters.insert(name, read_value(reader, strings)?);
        }
        for _ in 0..reader.u32()? {
            let name = lookup(strings, reader)?;
            shader_textures.insert(name, lookup(strings, reader)?);
        }
    }
    let mut tags = Vec::new();
    if version >= FIRST_VERSION_WITH_TAGS {
        for _ in 0..reader.u32()? {
            tags.push(lookup(strings, reader)?);
        }
    }
    let count = reader.u32()? as usize;
    let mut children = Vec::with_capacity(count.min(4096));
    for _ in 0..count {
        children.push(read_instance(reader, strings, version, depth + 1)?);
    }
    Ok(SerializedInstance { class, uuid, name, properties, tags, attributes, shader_parameters, shader_textures, children })
}

pub fn decode(bytes: &[u8]) -> Result<SerializedInstance, ProtocolError> {
    if !is_binary(bytes) || bytes.len() < 6 {
        return Err(ProtocolError("not a compiled Shade file".into()));
    }
    let version = bytes[4];
    if version == 0 || version > VERSION {
        return Err(ProtocolError(format!("unsupported compiled format version {version}")));
    }
    if bytes[5] != COMPRESSION_LZ4 {
        return Err(ProtocolError(format!("unsupported compression {}", bytes[5])));
    }
    let body = lz4_flex::decompress_size_prepended(&bytes[6..]).map_err(|error| ProtocolError(error.to_string()))?;
    let mut reader = ByteReader::new(&body);
    let count = reader.u32()? as usize;
    let mut strings = Vec::with_capacity(count.min(1 << 20));
    for _ in 0..count {
        strings.push(reader.string()?);
    }
    read_instance(&mut reader, &strings, version, 0)
}
