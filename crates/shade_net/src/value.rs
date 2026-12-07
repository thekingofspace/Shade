use std::collections::HashMap;
use std::fmt;

use crate::packet::Packet;
use crate::varint::{DecodeError, Reader, put, zigzag};

pub const MAX_DEPTH: usize = 32;
pub const MAX_DICTIONARY: usize = 65_536;
pub const MIN_DICTIONARY_STRING: usize = 2;
pub const MAX_DICTIONARY_STRING: usize = 255;
pub const MAX_TUPLE: usize = 4096;
const MAX_SAFE_INTEGER: f64 = 9_007_199_254_740_992.0;

pub const TAG_NIL: u8 = 0x00;
pub const TAG_FALSE: u8 = 0x01;
pub const TAG_TRUE: u8 = 0x02;
pub const TAG_INT: u8 = 0x03;
pub const TAG_F32: u8 = 0x04;
pub const TAG_F64: u8 = 0x05;
pub const TAG_STRING: u8 = 0x06;
pub const TAG_STRING_REF: u8 = 0x07;
pub const TAG_BUFFER: u8 = 0x08;
pub const TAG_TABLE: u8 = 0x09;
pub const TAG_VECTOR2: u8 = 0x0a;
pub const TAG_VECTOR3: u8 = 0x0b;
pub const TAG_CFRAME: u8 = 0x0c;
pub const TAG_CFRAME_POSITION: u8 = 0x0d;
pub const TAG_COLOR3: u8 = 0x0e;
pub const TAG_UDIM: u8 = 0x0f;
pub const TAG_UDIM2: u8 = 0x10;
pub const TAG_RECT: u8 = 0x11;
pub const TAG_RAY: u8 = 0x12;
pub const TAG_COLOR_SEQUENCE: u8 = 0x13;
pub const TAG_NUMBER_SEQUENCE: u8 = 0x14;
pub const TAG_ENUM_ITEM: u8 = 0x15;
pub const TAG_PACKET: u8 = 0x16;
pub const TAG_ALLOC: u8 = 0x17;
pub const TAG_ASSET: u8 = 0x18;

const IDENTITY_ROTATION: [f32; 9] = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValueError(pub String);

impl ValueError {
    pub fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

impl fmt::Display for ValueError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ValueError {}

impl From<DecodeError> for ValueError {
    fn from(error: DecodeError) -> Self {
        Self(error.0)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Table {
    pub array: Vec<Value>,
    pub map: Vec<(Value, Value)>,
}

impl Table {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn array(values: Vec<Value>) -> Self {
        Self { array: values, map: Vec::new() }
    }

    pub fn with(mut self, key: impl Into<Value>, value: impl Into<Value>) -> Self {
        self.map.push((key.into(), value.into()));
        self
    }

    pub fn get(&self, key: &str) -> Option<&Value> {
        self.map.iter().find(|(candidate, _)| candidate.as_str() == Some(key)).map(|(_, value)| value)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Nil,
    Bool(bool),
    Number(f64),
    String(Vec<u8>),
    Buffer(Vec<u8>),
    Vector2([f32; 2]),
    Vector3([f32; 3]),
    CFrame([f32; 12]),
    Color3([f32; 3]),
    UDim([f32; 2]),
    UDim2([f32; 4]),
    Rect([f32; 4]),
    Ray([f32; 6]),
    ColorSequence(Vec<[f32; 4]>),
    NumberSequence(Vec<[f32; 3]>),
    EnumItem { enum_name: String, value: u32 },
    Table(Table),
    Packet(Packet),
    Alloc { schema: Box<Value>, count: u64, bytes: Vec<u8> },
    Asset { id: String, kind: String, bytes: Vec<u8> },
}

impl Value {
    pub fn type_name(&self) -> &'static str {
        match self {
            Self::Nil => "nil",
            Self::Bool(_) => "boolean",
            Self::Number(_) => "number",
            Self::String(_) => "string",
            Self::Buffer(_) => "buffer",
            Self::Vector2(_) => "Vector2",
            Self::Vector3(_) => "Vector3",
            Self::CFrame(_) => "CFrame",
            Self::Color3(_) => "Color3",
            Self::UDim(_) => "UDim",
            Self::UDim2(_) => "UDim2",
            Self::Rect(_) => "Rect",
            Self::Ray(_) => "Ray",
            Self::ColorSequence(_) => "ColorSequence",
            Self::NumberSequence(_) => "NumberSequence",
            Self::EnumItem { .. } => "EnumItem",
            Self::Table(_) => "table",
            Self::Packet(_) => "Packet",
            Self::Alloc { .. } => "Alloc",
            Self::Asset { .. } => "Asset",
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::String(bytes) => std::str::from_utf8(bytes).ok(),
            _ => None,
        }
    }

    pub fn as_number(&self) -> Option<f64> {
        match self {
            Self::Number(number) => Some(*number),
            _ => None,
        }
    }

    pub fn as_bytes(&self) -> Option<&[u8]> {
        match self {
            Self::String(bytes) | Self::Buffer(bytes) => Some(bytes),
            _ => None,
        }
    }

    pub fn as_table(&self) -> Option<&Table> {
        match self {
            Self::Table(table) => Some(table),
            _ => None,
        }
    }
}

impl From<bool> for Value {
    fn from(value: bool) -> Self {
        Self::Bool(value)
    }
}

impl From<f64> for Value {
    fn from(value: f64) -> Self {
        Self::Number(value)
    }
}

impl From<i64> for Value {
    fn from(value: i64) -> Self {
        Self::Number(value as f64)
    }
}

impl From<i32> for Value {
    fn from(value: i32) -> Self {
        Self::Number(value as f64)
    }
}

impl From<&str> for Value {
    fn from(value: &str) -> Self {
        Self::String(value.as_bytes().to_vec())
    }
}

impl From<String> for Value {
    fn from(value: String) -> Self {
        Self::String(value.into_bytes())
    }
}

impl From<Table> for Value {
    fn from(value: Table) -> Self {
        Self::Table(value)
    }
}

impl From<Packet> for Value {
    fn from(value: Packet) -> Self {
        Self::Packet(value)
    }
}

fn eligible(text: &[u8]) -> bool {
    (MIN_DICTIONARY_STRING..=MAX_DICTIONARY_STRING).contains(&text.len())
}

pub struct Encoder {
    out: Vec<u8>,
    dictionary: HashMap<Box<[u8]>, u32>,
    depth: usize,
}

impl Default for Encoder {
    fn default() -> Self {
        Self::new()
    }
}

impl Encoder {
    pub fn new() -> Self {
        Self { out: Vec::new(), dictionary: HashMap::new(), depth: 0 }
    }

    pub fn with_buffer(out: Vec<u8>) -> Self {
        Self { out, dictionary: HashMap::new(), depth: 0 }
    }

    pub fn seeded(out: Vec<u8>, strings: &[&[u8]]) -> Self {
        let mut encoder = Self::with_buffer(out);
        for text in strings {
            if encoder.dictionary.len() < MAX_DICTIONARY {
                let index = encoder.dictionary.len() as u32;
                encoder.dictionary.entry(Box::from(*text)).or_insert(index);
            }
        }
        encoder
    }

    pub fn len(&self) -> usize {
        self.out.len()
    }

    pub fn is_empty(&self) -> bool {
        self.out.is_empty()
    }

    pub fn finish(self) -> Vec<u8> {
        self.out
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.out
    }

    pub fn varint(&mut self, value: u64) {
        put(&mut self.out, value);
    }

    fn tag(&mut self, tag: u8) {
        self.out.push(tag);
    }

    fn floats(&mut self, values: &[f32]) {
        for value in values {
            self.out.extend_from_slice(&value.to_le_bytes());
        }
    }

    fn raw_bytes(&mut self, bytes: &[u8]) {
        put(&mut self.out, bytes.len() as u64);
        self.out.extend_from_slice(bytes);
    }

    pub fn nil(&mut self) {
        self.tag(TAG_NIL);
    }

    pub fn boolean(&mut self, value: bool) {
        self.tag(if value { TAG_TRUE } else { TAG_FALSE });
    }

    pub fn number(&mut self, value: f64) {
        if value.fract() == 0.0 && value.abs() <= MAX_SAFE_INTEGER && !(value == 0.0 && value.is_sign_negative()) {
            self.tag(TAG_INT);
            put(&mut self.out, zigzag(value as i64));
        } else if value.is_nan() || (value as f32) as f64 == value {
            self.tag(TAG_F32);
            self.out.extend_from_slice(&(value as f32).to_le_bytes());
        } else {
            self.tag(TAG_F64);
            self.out.extend_from_slice(&value.to_le_bytes());
        }
    }

    pub fn string(&mut self, text: &[u8]) {
        if let Some(index) = self.dictionary.get(text).copied() {
            self.tag(TAG_STRING_REF);
            put(&mut self.out, index as u64);
            return;
        }
        self.tag(TAG_STRING);
        self.raw_bytes(text);
        if eligible(text) && self.dictionary.len() < MAX_DICTIONARY {
            let index = self.dictionary.len() as u32;
            self.dictionary.insert(Box::from(text), index);
        }
    }

    pub fn buffer(&mut self, bytes: &[u8]) {
        self.tag(TAG_BUFFER);
        self.raw_bytes(bytes);
    }

    pub fn vector2(&mut self, value: [f32; 2]) {
        self.tag(TAG_VECTOR2);
        self.floats(&value);
    }

    pub fn vector3(&mut self, value: [f32; 3]) {
        self.tag(TAG_VECTOR3);
        self.floats(&value);
    }

    pub fn cframe(&mut self, value: [f32; 12]) {
        if value[3..] == IDENTITY_ROTATION {
            self.tag(TAG_CFRAME_POSITION);
            self.floats(&value[..3]);
        } else {
            self.tag(TAG_CFRAME);
            self.floats(&value);
        }
    }

    pub fn color3(&mut self, value: [f32; 3]) {
        self.tag(TAG_COLOR3);
        self.floats(&value);
    }

    pub fn udim(&mut self, value: [f32; 2]) {
        self.tag(TAG_UDIM);
        self.floats(&value);
    }

    pub fn udim2(&mut self, value: [f32; 4]) {
        self.tag(TAG_UDIM2);
        self.floats(&value);
    }

    pub fn rect(&mut self, value: [f32; 4]) {
        self.tag(TAG_RECT);
        self.floats(&value);
    }

    pub fn ray(&mut self, value: [f32; 6]) {
        self.tag(TAG_RAY);
        self.floats(&value);
    }

    pub fn color_sequence(&mut self, keypoints: &[[f32; 4]]) {
        self.tag(TAG_COLOR_SEQUENCE);
        put(&mut self.out, keypoints.len() as u64);
        for keypoint in keypoints {
            self.floats(keypoint);
        }
    }

    pub fn number_sequence(&mut self, keypoints: &[[f32; 3]]) {
        self.tag(TAG_NUMBER_SEQUENCE);
        put(&mut self.out, keypoints.len() as u64);
        for keypoint in keypoints {
            self.floats(keypoint);
        }
    }

    pub fn enum_item(&mut self, enum_name: &str, value: u32) {
        self.tag(TAG_ENUM_ITEM);
        self.string(enum_name.as_bytes());
        put(&mut self.out, value as u64);
    }

    pub fn packet(&mut self, packet: &Packet) {
        self.tag(TAG_PACKET);
        self.raw_bytes(packet.as_bytes());
    }

    pub fn asset(&mut self, id: &str, kind: &str, bytes: &[u8]) {
        self.tag(TAG_ASSET);
        self.string(id.as_bytes());
        self.string(kind.as_bytes());
        self.raw_bytes(bytes);
    }

    pub fn begin_alloc(&mut self) -> Result<(), ValueError> {
        self.enter()?;
        self.tag(TAG_ALLOC);
        Ok(())
    }

    pub fn end_alloc(&mut self, count: u64, bytes: &[u8]) {
        put(&mut self.out, count);
        self.raw_bytes(bytes);
        self.depth -= 1;
    }

    fn enter(&mut self) -> Result<(), ValueError> {
        if self.depth >= MAX_DEPTH {
            return Err(ValueError::new(format!("value is nested more than {MAX_DEPTH} levels deep")));
        }
        self.depth += 1;
        Ok(())
    }

    pub fn begin_table(&mut self, array_count: usize) -> Result<(), ValueError> {
        self.enter()?;
        self.tag(TAG_TABLE);
        put(&mut self.out, array_count as u64);
        Ok(())
    }

    pub fn begin_map(&mut self, map_count: usize) {
        put(&mut self.out, map_count as u64);
    }

    pub fn end_table(&mut self) {
        self.depth = self.depth.saturating_sub(1);
    }

    pub fn value(&mut self, value: &Value) -> Result<(), ValueError> {
        match value {
            Value::Nil => self.nil(),
            Value::Bool(value) => self.boolean(*value),
            Value::Number(value) => self.number(*value),
            Value::String(text) => self.string(text),
            Value::Buffer(bytes) => self.buffer(bytes),
            Value::Vector2(value) => self.vector2(*value),
            Value::Vector3(value) => self.vector3(*value),
            Value::CFrame(value) => self.cframe(*value),
            Value::Color3(value) => self.color3(*value),
            Value::UDim(value) => self.udim(*value),
            Value::UDim2(value) => self.udim2(*value),
            Value::Rect(value) => self.rect(*value),
            Value::Ray(value) => self.ray(*value),
            Value::ColorSequence(keypoints) => self.color_sequence(keypoints),
            Value::NumberSequence(keypoints) => self.number_sequence(keypoints),
            Value::EnumItem { enum_name, value } => self.enum_item(enum_name, *value),
            Value::Packet(packet) => self.packet(packet),
            Value::Asset { id, kind, bytes } => self.asset(id, kind, bytes),
            Value::Alloc { schema, count, bytes } => {
                self.begin_alloc()?;
                self.value(schema)?;
                self.end_alloc(*count, bytes);
            }
            Value::Table(table) => {
                self.begin_table(table.array.len())?;
                for item in &table.array {
                    self.value(item)?;
                }
                self.begin_map(table.map.len());
                for (key, item) in &table.map {
                    if matches!(key, Value::Nil) {
                        return Err(ValueError::new("a table key cannot be nil"));
                    }
                    if matches!(key, Value::Number(number) if number.is_nan()) {
                        return Err(ValueError::new("a table key cannot be NaN"));
                    }
                    self.value(key)?;
                    self.value(item)?;
                }
                self.end_table();
            }
        }
        Ok(())
    }
}

pub struct Decoder<'a> {
    reader: Reader<'a>,
    dictionary: Vec<&'a [u8]>,
    depth: usize,
}

impl<'a> Decoder<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Self { reader: Reader::new(data), dictionary: Vec::new(), depth: 0 }
    }

    pub fn from_reader(reader: Reader<'a>, dictionary: Vec<&'a [u8]>) -> Self {
        Self { reader, dictionary, depth: 0 }
    }

    pub fn reader(&mut self) -> &mut Reader<'a> {
        &mut self.reader
    }

    pub fn is_empty(&self) -> bool {
        self.reader.is_empty()
    }

    fn string_bytes(&mut self) -> Result<&'a [u8], ValueError> {
        match self.reader.u8()? {
            TAG_STRING => self.literal(),
            TAG_STRING_REF => self.reference(),
            other => Err(ValueError::new(format!("expected a string, found tag {other:#04x}"))),
        }
    }

    fn literal(&mut self) -> Result<&'a [u8], ValueError> {
        let text = self.reader.bytes()?;
        if eligible(text) && self.dictionary.len() < MAX_DICTIONARY {
            self.dictionary.push(text);
        }
        Ok(text)
    }

    fn reference(&mut self) -> Result<&'a [u8], ValueError> {
        let index = self.reader.varint()?;
        self.dictionary
            .get(index as usize)
            .copied()
            .ok_or_else(|| ValueError::new(format!("string reference {index} is not in the dictionary")))
    }

    fn utf8(bytes: &[u8]) -> Result<String, ValueError> {
        String::from_utf8(bytes.to_vec()).map_err(|_| ValueError::new("name is not valid UTF-8"))
    }

    fn enter(&mut self) -> Result<(), ValueError> {
        if self.depth >= MAX_DEPTH {
            return Err(ValueError::new(format!("value is nested more than {MAX_DEPTH} levels deep")));
        }
        self.depth += 1;
        Ok(())
    }

    pub fn value(&mut self) -> Result<Value, ValueError> {
        let tag = self.reader.u8()?;
        Ok(match tag {
            TAG_NIL => Value::Nil,
            TAG_FALSE => Value::Bool(false),
            TAG_TRUE => Value::Bool(true),
            TAG_INT => Value::Number(self.reader.zigzag()? as f64),
            TAG_F32 => Value::Number(self.reader.f32()? as f64),
            TAG_F64 => Value::Number(self.reader.f64()?),
            TAG_STRING => Value::String(self.literal()?.to_vec()),
            TAG_STRING_REF => Value::String(self.reference()?.to_vec()),
            TAG_BUFFER => Value::Buffer(self.reader.bytes()?.to_vec()),
            TAG_VECTOR2 => Value::Vector2(self.reader.f32s()?),
            TAG_VECTOR3 => Value::Vector3(self.reader.f32s()?),
            TAG_CFRAME => Value::CFrame(self.reader.f32s()?),
            TAG_CFRAME_POSITION => {
                let [x, y, z] = self.reader.f32s()?;
                let mut components = [0.0; 12];
                components[..3].copy_from_slice(&[x, y, z]);
                components[3..].copy_from_slice(&IDENTITY_ROTATION);
                Value::CFrame(components)
            }
            TAG_COLOR3 => Value::Color3(self.reader.f32s()?),
            TAG_UDIM => Value::UDim(self.reader.f32s()?),
            TAG_UDIM2 => Value::UDim2(self.reader.f32s()?),
            TAG_RECT => Value::Rect(self.reader.f32s()?),
            TAG_RAY => Value::Ray(self.reader.f32s()?),
            TAG_COLOR_SEQUENCE => {
                let count = self.reader.count(16)?;
                let mut keypoints = Vec::with_capacity(count);
                for _ in 0..count {
                    keypoints.push(self.reader.f32s()?);
                }
                Value::ColorSequence(keypoints)
            }
            TAG_NUMBER_SEQUENCE => {
                let count = self.reader.count(12)?;
                let mut keypoints = Vec::with_capacity(count);
                for _ in 0..count {
                    keypoints.push(self.reader.f32s()?);
                }
                Value::NumberSequence(keypoints)
            }
            TAG_ENUM_ITEM => {
                let enum_name = Self::utf8(self.string_bytes()?)?;
                let value = self.reader.varint_u32()?;
                Value::EnumItem { enum_name, value }
            }
            TAG_PACKET => Value::Packet(Packet::from_bytes(self.reader.bytes()?.to_vec())?),
            TAG_ASSET => {
                let id = Self::utf8(self.string_bytes()?)?;
                let kind = Self::utf8(self.string_bytes()?)?;
                let bytes = self.reader.bytes()?.to_vec();
                Value::Asset { id, kind, bytes }
            }
            TAG_ALLOC => {
                self.enter()?;
                let schema = Box::new(self.value()?);
                let count = self.reader.varint()?;
                let bytes = self.reader.bytes()?.to_vec();
                self.depth -= 1;
                Value::Alloc { schema, count, bytes }
            }
            TAG_TABLE => {
                self.enter()?;
                let array_count = self.reader.count(1)?;
                let mut array = Vec::with_capacity(array_count);
                for _ in 0..array_count {
                    array.push(self.value()?);
                }
                let map_count = self.reader.count(2)?;
                let mut map = Vec::with_capacity(map_count);
                for _ in 0..map_count {
                    let key = self.value()?;
                    if matches!(key, Value::Nil) {
                        return Err(ValueError::new("a table key is nil"));
                    }
                    let value = self.value()?;
                    map.push((key, value));
                }
                self.depth -= 1;
                Value::Table(Table { array, map })
            }
            other => return Err(ValueError::new(format!("unknown value tag {other:#04x}"))),
        })
    }

    pub fn set_depth(&mut self, depth: usize) {
        self.depth = depth;
    }
}

pub fn encode_value(value: &Value) -> Result<Vec<u8>, ValueError> {
    let mut encoder = Encoder::new();
    encoder.value(value)?;
    Ok(encoder.finish())
}

pub fn decode_value(bytes: &[u8]) -> Result<Value, ValueError> {
    let mut decoder = Decoder::new(bytes);
    let value = decoder.value()?;
    if !decoder.is_empty() {
        return Err(ValueError::new("trailing bytes after the value"));
    }
    Ok(value)
}

pub fn encode_tuple(values: &[Value]) -> Result<Vec<u8>, ValueError> {
    if values.len() > MAX_TUPLE {
        return Err(ValueError::new(format!("a message can carry at most {MAX_TUPLE} values, not {}", values.len())));
    }
    let mut encoder = Encoder::new();
    encoder.varint(values.len() as u64);
    for value in values {
        encoder.value(value)?;
    }
    Ok(encoder.finish())
}

pub fn decode_tuple(bytes: &[u8]) -> Result<Vec<Value>, ValueError> {
    let mut decoder = Decoder::new(bytes);
    let count = decoder.reader().count(1)?;
    if count > MAX_TUPLE {
        return Err(ValueError::new(format!("a message carries {count} values; the limit is {MAX_TUPLE}")));
    }
    let mut values = Vec::with_capacity(count);
    for _ in 0..count {
        values.push(decoder.value()?);
    }
    if !decoder.is_empty() {
        return Err(ValueError::new("trailing bytes after the values"));
    }
    Ok(values)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn every_kind() -> Vec<Value> {
        let inner = Packet::encode(&Value::Table(Table::new().with("Kind", "Inner").with("Level", 2))).unwrap();
        vec![
            Value::Nil,
            Value::Bool(true),
            Value::Bool(false),
            Value::Number(0.0),
            Value::Number(-0.0),
            Value::Number(42.0),
            Value::Number(-9_007_199_254_740_992.0),
            Value::Number(0.5),
            Value::Number(0.1),
            Value::Number(f64::INFINITY),
            Value::Number(1e300),
            Value::String(b"hello".to_vec()),
            Value::String(Vec::new()),
            Value::String(vec![0, 255, 7]),
            Value::Buffer(vec![1, 2, 3, 4]),
            Value::Vector2([1.0, -2.0]),
            Value::Vector3([1.5, 2.5, -3.5]),
            Value::CFrame([1.0, 2.0, 3.0, 0.0, -1.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0]),
            Value::CFrame([4.0, 5.0, 6.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0]),
            Value::Color3([1.0, 0.5, 0.25]),
            Value::UDim([0.5, 10.0]),
            Value::UDim2([0.5, 10.0, 1.0, -4.0]),
            Value::Rect([0.0, 1.0, 2.0, 3.0]),
            Value::Ray([0.0, 1.0, 2.0, 0.0, -1.0, 0.0]),
            Value::ColorSequence(vec![[0.0, 1.0, 0.0, 0.0], [1.0, 0.0, 0.0, 1.0]]),
            Value::NumberSequence(vec![[0.0, 1.0, 0.0], [1.0, 0.0, 0.5]]),
            Value::EnumItem { enum_name: "Material".into(), value: 3 },
            Value::Packet(inner),
            Value::Asset { id: "icon.png".into(), kind: "Image".into(), bytes: vec![9, 8, 7] },
            Value::Alloc { schema: Box::new(Value::EnumItem { enum_name: "Allocation".into(), value: 1 }), count: 2, bytes: vec![0; 16] },
            Value::Table(
                Table::array(vec![Value::Number(1.0), Value::String(b"two".to_vec())])
                    .with("Name", "Crate")
                    .with(Value::Number(2.5), Value::Bool(true))
                    .with(Value::Vector3([1.0, 2.0, 3.0]), "vector key")
                    .with("Nested", Table::new().with("Name", "Inner")),
            ),
        ]
    }

    #[test]
    fn every_value_kind_round_trips() {
        for value in every_kind() {
            let bytes = encode_value(&value).unwrap();
            let decoded = decode_value(&bytes).unwrap();
            match (&value, &decoded) {
                (Value::Number(a), Value::Number(b)) => assert!(a.to_bits() == b.to_bits(), "{a} != {b}"),
                _ => assert_eq!(decoded, value),
            }
        }
        let tuple = every_kind();
        assert_eq!(decode_tuple(&encode_tuple(&tuple).unwrap()).unwrap().len(), tuple.len());
        let nan = decode_value(&encode_value(&Value::Number(f64::NAN)).unwrap()).unwrap();
        assert!(nan.as_number().unwrap().is_nan());
    }

    #[test]
    fn numbers_pick_the_smallest_exact_form() {
        assert_eq!(encode_value(&Value::Number(5.0)).unwrap(), vec![TAG_INT, 10]);
        assert_eq!(encode_value(&Value::Number(0.5)).unwrap().len(), 5);
        assert_eq!(encode_value(&Value::Number(0.1)).unwrap().len(), 9);
        assert_eq!(encode_value(&Value::Number(-0.0)).unwrap()[0], TAG_F32);
    }

    #[test]
    fn repeated_strings_become_references() {
        let records: Vec<Value> =
            (0..10).map(|index| Value::Table(Table::new().with("Position", Value::Vector3([index as f32, 0.0, 0.0])).with("Health", 100))).collect();
        let bytes = encode_value(&Value::Table(Table::array(records.clone()))).unwrap();
        let literal_count = bytes.windows(8).filter(|window| window == b"Position").count();
        assert_eq!(literal_count, 1);
        assert_eq!(decode_value(&bytes).unwrap(), Value::Table(Table::array(records)));
    }

    #[test]
    fn malformed_data_is_rejected() {
        assert!(decode_value(&[TAG_STRING, 50, 1]).is_err());
        assert!(decode_value(&[TAG_STRING_REF, 0]).is_err());
        assert!(decode_value(&[0x7f]).is_err());
        assert!(decode_value(&[TAG_TABLE, 0xff, 0xff, 0xff, 0x0f]).is_err());
        let mut deep = Vec::new();
        for _ in 0..40 {
            deep.extend_from_slice(&[TAG_TABLE, 1]);
        }
        deep.push(TAG_NIL);
        for _ in 0..40 {
            deep.push(0);
        }
        assert!(decode_value(&deep).is_err());
        assert!(decode_value(&[TAG_TABLE, 0, 1, TAG_NIL, TAG_TRUE]).is_err());
        assert!(decode_value(&[TAG_NIL, TAG_NIL]).is_err());
        let mut nested = Value::Nil;
        for _ in 0..40 {
            nested = Value::Table(Table::array(vec![nested]));
        }
        assert!(encode_value(&nested).is_err());
    }
}
