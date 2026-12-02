use super::kind::{Class, Kind};

pub const MAX_DEPTH: usize = 16;
pub const MAX_FIELDS: usize = 256;
pub const MAX_NAME: usize = 128;
pub const MAX_FIXED_COUNT: usize = 1 << 20;
pub const MAX_ITEM_BYTES: usize = 16 << 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Item {
    Scalar(Kind),
    Record(u32),
    Array(u32),
}

#[derive(Debug)]
pub struct Field {
    pub name: Box<str>,
    pub key: usize,
    pub offset: usize,
    pub item: Item,
}

#[derive(Debug)]
pub struct Record {
    pub fields: Box<[Field]>,
    pub size: usize,
    lookup: Box<[(usize, u32)]>,
}

const SCAN_LIMIT: usize = 8;

#[derive(Debug)]
pub struct FixedArray {
    pub item: Item,
    pub count: usize,
    pub stride: usize,
}

#[derive(Debug)]
pub enum Schema {
    Kind(Kind),
    Record(Vec<SchemaField>),
    Array(Box<Schema>, usize),
}

#[derive(Debug)]
pub struct SchemaField {
    pub name: String,
    pub key: usize,
    pub schema: Schema,
}

#[derive(Debug, Default)]
pub struct Layout {
    pub records: Vec<Record>,
    pub arrays: Vec<FixedArray>,
}

impl Layout {
    pub fn build(schema: Schema) -> Result<(Layout, Item), String> {
        let mut layout = Layout::default();
        let item = layout.add(schema)?;
        Ok((layout, item))
    }

    fn add(&mut self, schema: Schema) -> Result<Item, String> {
        match schema {
            Schema::Kind(kind) => Ok(Item::Scalar(kind)),
            Schema::Array(element, count) => {
                let item = self.add(*element)?;
                let stride = self.size(item);
                let total = stride.checked_mul(count).filter(|total| *total <= MAX_ITEM_BYTES);
                if total.is_none() {
                    return Err(format!("a fixed array of {count} elements is larger than {} MiB", MAX_ITEM_BYTES >> 20));
                }
                self.arrays.push(FixedArray { item, count, stride });
                Ok(Item::Array((self.arrays.len() - 1) as u32))
            }
            Schema::Record(mut fields) => {
                fields.sort_by(|a, b| a.name.cmp(&b.name));
                let mut placed = Vec::with_capacity(fields.len());
                let mut offset = 0usize;
                for field in fields {
                    let item = self.add(field.schema)?;
                    let size = self.size(item);
                    placed.push(Field { name: field.name.into_boxed_str(), key: field.key, offset, item });
                    offset = offset.checked_add(size).filter(|end| *end <= MAX_ITEM_BYTES).ok_or_else(|| {
                        format!("a record is larger than {} MiB", MAX_ITEM_BYTES >> 20)
                    })?;
                }
                let mut lookup: Vec<(usize, u32)> = placed.iter().enumerate().map(|(index, field)| (field.key, index as u32)).collect();
                lookup.sort_unstable();
                self.records.push(Record { fields: placed.into_boxed_slice(), size: offset, lookup: lookup.into_boxed_slice() });
                Ok(Item::Record((self.records.len() - 1) as u32))
            }
        }
    }

    #[inline]
    pub fn record(&self, id: u32) -> Option<&Record> {
        self.records.get(id as usize)
    }

    #[inline]
    pub fn array(&self, id: u32) -> Option<&FixedArray> {
        self.arrays.get(id as usize)
    }

    pub fn size(&self, item: Item) -> usize {
        match item {
            Item::Scalar(kind) => kind.size(),
            Item::Record(id) => self.record(id).map_or(0, |record| record.size),
            Item::Array(id) => self.array(id).map_or(0, |array| array.stride * array.count),
        }
    }

    #[inline]
    pub fn field(&self, record: u32, key: usize) -> Option<&Field> {
        let record = self.record(record)?;
        if record.fields.len() <= SCAN_LIMIT {
            return record.fields.iter().find(|field| field.key == key);
        }
        let found = record.lookup.binary_search_by_key(&key, |(pinned, _)| *pinned).ok()?;
        record.fields.get(record.lookup.get(found)?.1 as usize)
    }

    pub fn field_named(&self, record: u32, name: &str) -> Option<&Field> {
        self.record(record)?.fields.iter().find(|field| &*field.name == name)
    }

    pub fn zero_default(&self, item: Item) -> bool {
        match item {
            Item::Scalar(kind) => kind.zero_default(),
            Item::Record(id) => self.record(id).is_none_or(|record| record.fields.iter().all(|field| self.zero_default(field.item))),
            Item::Array(id) => self.array(id).is_none_or(|array| self.zero_default(array.item)),
        }
    }

    pub fn write_default(&self, item: Item, out: &mut [u8]) {
        match item {
            Item::Scalar(kind) => kind.write_default(out),
            Item::Record(id) => {
                if let Some(record) = self.record(id) {
                    for field in record.fields.iter() {
                        if let Some(slot) = out.get_mut(field.offset..) {
                            self.write_default(field.item, slot);
                        }
                    }
                }
            }
            Item::Array(id) => {
                if let Some(array) = self.array(id) {
                    for index in 0..array.count {
                        if let Some(slot) = out.get_mut(index * array.stride..) {
                            self.write_default(array.item, slot);
                        }
                    }
                }
            }
        }
    }

    pub fn default_bytes(&self, item: Item) -> Vec<u8> {
        let mut bytes = vec![0u8; self.size(item)];
        if !self.zero_default(item) {
            self.write_default(item, &mut bytes);
        }
        bytes
    }

    pub fn same(&self, a: Item, other: &Layout, b: Item) -> bool {
        match (a, b) {
            (Item::Scalar(x), Item::Scalar(y)) => x == y || (x.class() == Class::Float64 && y.class() == Class::Float64),
            (Item::Record(x), Item::Record(y)) => match (self.record(x), other.record(y)) {
                (Some(x), Some(y)) => {
                    x.size == y.size
                        && x.fields.len() == y.fields.len()
                        && x.fields.iter().zip(y.fields.iter()).all(|(x, y)| x.name == y.name && x.offset == y.offset && self.same(x.item, other, y.item))
                }
                _ => false,
            },
            (Item::Array(x), Item::Array(y)) => match (self.array(x), other.array(y)) {
                (Some(x), Some(y)) => x.count == y.count && self.same(x.item, other, y.item),
                _ => false,
            },
            _ => false,
        }
    }

    pub fn describe(&self, item: Item) -> String {
        match item {
            Item::Scalar(kind) => kind.item_name(),
            Item::Record(id) => match self.record(id) {
                Some(record) => {
                    let names: Vec<&str> = record.fields.iter().map(|field| &*field.name).collect();
                    format!("record {{{}}}", names.join(", "))
                }
                None => "record".into(),
            },
            Item::Array(id) => match self.array(id) {
                Some(array) => format!("array of {} {}", array.count, self.describe(array.item)),
                None => "array".into(),
            },
        }
    }
}
