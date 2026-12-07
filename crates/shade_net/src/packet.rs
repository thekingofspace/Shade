use std::collections::HashMap;
use std::fmt;
use std::sync::Arc;

use crate::value::{Decoder, Encoder, MAX_DICTIONARY, MAX_DICTIONARY_STRING, MIN_DICTIONARY_STRING, Value, ValueError};
use crate::varint::{Reader, put};

pub const PACKET_MARKER: u8 = 0xc5;
pub const PACKET_VERSION: u8 = 1;
pub const MAX_PACKET_BYTES: usize = 16 * 1024 * 1024;

#[derive(Clone, PartialEq, Eq, Hash)]
pub struct Packet(Arc<[u8]>);

impl fmt::Debug for Packet {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Packet({} bytes)", self.0.len())
    }
}

fn eligible(text: &[u8]) -> bool {
    (MIN_DICTIONARY_STRING..=MAX_DICTIONARY_STRING).contains(&text.len())
}

fn count_strings<'a>(value: &'a Value, counts: &mut HashMap<&'a [u8], (usize, usize)>) {
    let mut note = |text: &'a [u8]| {
        if eligible(text) {
            let order = counts.len();
            counts.entry(text).or_insert((0, order)).0 += 1;
        }
    };
    match value {
        Value::String(text) => note(text),
        Value::EnumItem { enum_name, .. } => note(enum_name.as_bytes()),
        Value::Asset { id, kind, .. } => {
            note(id.as_bytes());
            note(kind.as_bytes());
        }
        Value::Alloc { schema, .. } => count_strings(schema, counts),
        Value::Table(table) => {
            for item in &table.array {
                count_strings(item, counts);
            }
            for (key, item) in &table.map {
                count_strings(key, counts);
                count_strings(item, counts);
            }
        }
        _ => {}
    }
}

impl Packet {
    pub fn encode(value: &Value) -> Result<Self, ValueError> {
        let mut counts: HashMap<&[u8], (usize, usize)> = HashMap::new();
        count_strings(value, &mut counts);
        let mut table: Vec<(&[u8], usize, usize)> =
            counts.into_iter().filter(|(_, (count, _))| *count >= 2).map(|(text, (count, order))| (text, count, order)).collect();
        table.sort_by(|a, b| b.1.cmp(&a.1).then(a.2.cmp(&b.2)));
        table.truncate(MAX_DICTIONARY);
        let strings: Vec<&[u8]> = table.into_iter().map(|(text, _, _)| text).collect();
        let mut header = vec![PACKET_MARKER, PACKET_VERSION];
        put(&mut header, strings.len() as u64);
        for text in &strings {
            put(&mut header, text.len() as u64);
            header.extend_from_slice(text);
        }
        let mut encoder = Encoder::seeded(header, &strings);
        encoder.value(value)?;
        let bytes = encoder.finish();
        if bytes.len() > MAX_PACKET_BYTES {
            return Err(ValueError::new(format!("a packet is {} bytes; the limit is {MAX_PACKET_BYTES}", bytes.len())));
        }
        Ok(Self(bytes.into()))
    }

    pub fn from_bytes(bytes: impl Into<Vec<u8>>) -> Result<Self, ValueError> {
        let bytes: Vec<u8> = bytes.into();
        if bytes.len() > MAX_PACKET_BYTES {
            return Err(ValueError::new(format!("a packet is {} bytes; the limit is {MAX_PACKET_BYTES}", bytes.len())));
        }
        Self::header(&bytes)?;
        Ok(Self(bytes.into()))
    }

    fn header(bytes: &[u8]) -> Result<(Reader<'_>, Vec<&[u8]>), ValueError> {
        let mut reader = Reader::new(bytes);
        if reader.u8().map_err(|_| ValueError::new("a packet is empty"))? != PACKET_MARKER {
            return Err(ValueError::new("these bytes are not a packet"));
        }
        let version = reader.u8()?;
        if version != PACKET_VERSION {
            return Err(ValueError::new(format!("packet format version {version} is not supported (this build reads version {PACKET_VERSION})")));
        }
        let count = reader.count(1)?;
        if count > MAX_DICTIONARY {
            return Err(ValueError::new("a packet's string table is too large"));
        }
        let mut strings = Vec::with_capacity(count);
        for _ in 0..count {
            strings.push(reader.bytes()?);
        }
        Ok((reader, strings))
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }

    pub fn shared_bytes(&self) -> Arc<[u8]> {
        self.0.clone()
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn version(&self) -> u8 {
        self.0.get(1).copied().unwrap_or(0)
    }

    pub fn string_count(&self) -> usize {
        Self::header(&self.0).map(|(_, strings)| strings.len()).unwrap_or(0)
    }

    pub fn decode(&self) -> Result<Value, ValueError> {
        let (reader, strings) = Self::header(&self.0)?;
        let mut decoder = Decoder::from_reader(reader, strings);
        let value = decoder.value()?;
        if !decoder.is_empty() {
            return Err(ValueError::new("trailing bytes after the packet's value"));
        }
        Ok(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::value::{Table, encode_value};

    fn inventory() -> Value {
        let items: Vec<Value> = (0..20)
            .map(|index| {
                Value::Table(
                    Table::new()
                        .with("ItemName", format!("Item{}", index % 3))
                        .with("Durability", index * 5)
                        .with("Rarity", Value::EnumItem { enum_name: "Rarity".into(), value: (index % 4) as u32 })
                        .with("Color", Value::Color3([1.0, 0.5, 0.0])),
                )
            })
            .collect();
        Value::Table(Table::new().with("Owner", "Tester").with("Items", Table::array(items)).with("Version", 3))
    }

    #[test]
    fn packets_round_trip_with_a_string_table() {
        let value = inventory();
        let packet = Packet::encode(&value).unwrap();
        assert_eq!(packet.as_bytes()[0], PACKET_MARKER);
        assert_eq!(packet.version(), PACKET_VERSION);
        assert!(packet.string_count() >= 4);
        assert_eq!(packet.decode().unwrap(), value);
        let copy = Packet::from_bytes(packet.as_bytes().to_vec()).unwrap();
        assert_eq!(copy, packet);
        assert_eq!(copy.decode().unwrap(), value);
        assert!(packet.len() < encode_value(&value).unwrap().len() + 64);
        let nested = Value::Table(Table::new().with("Inner", packet.clone()));
        let outer = Packet::encode(&nested).unwrap();
        match outer.decode().unwrap() {
            Value::Table(table) => assert_eq!(table.get("Inner"), Some(&Value::Packet(packet))),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn packet_versions_and_corruption_are_checked() {
        let packet = Packet::encode(&inventory()).unwrap();
        let mut future = packet.as_bytes().to_vec();
        future[1] = PACKET_VERSION + 1;
        let error = Packet::from_bytes(future).unwrap_err();
        assert!(error.0.contains("version"), "{error}");
        assert!(Packet::from_bytes(vec![1, 2, 3]).is_err());
        assert!(Packet::from_bytes(Vec::new()).is_err());
        let truncated = packet.as_bytes()[..packet.len() - 3].to_vec();
        assert!(Packet::from_bytes(truncated).unwrap().decode().is_err());
    }
}
