use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::LazyLock;

use parking_lot::Mutex;

use crate::instance::{ClassDescriptor, ClassMeta, ClassState, ServiceScope, Instance, InstanceError, PropertyDescriptor, PropertyKind, SerializedValue, Variant, WeakInstance};

pub const MAX_SLOTS: usize = 256;
pub const CATEGORY: &str = "Custom";

pub struct Slot {
    pub name: &'static str,
    pub kind: PropertyKind,
    pub default: Variant,
    pub range: Option<(f64, f64)>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Rules {
    pub parents: Vec<Vec<&'static str>>,
    pub children: Vec<Vec<&'static str>>,
    pub descendants: Vec<Vec<&'static str>>,
}

impl Rules {
    pub fn is_empty(&self) -> bool {
        self.parents.is_empty() && self.children.is_empty() && self.descendants.is_empty()
    }
}

pub struct CustomShape {
    pub name: &'static str,
    pub slots: Vec<Slot>,
    pub traits: Vec<&'static str>,
    pub rules: Rules,
    pub behaviour: bool,
    pub placeholder: bool,
    pub service: Option<ServiceScope>,
    pub internal: bool,
}

impl CustomShape {
    pub fn slot(&self, name: &str) -> Option<&Slot> {
        self.slots.iter().find(|slot| slot.name == name)
    }
}

#[derive(Clone, Debug)]
pub enum Stored {
    Value(Variant),
    Reference(WeakInstance),
    Raw(SerializedValue),
}

impl Stored {
    pub fn from_variant(value: Variant) -> Self {
        match value {
            Variant::Instance(target) => Self::Reference(target.as_ref().into()),
            other => Self::Value(other),
        }
    }

    pub fn to_variant(&self) -> Variant {
        match self {
            Self::Value(value) => value.clone(),
            Self::Reference(target) => Variant::Instance(target.upgrade().filter(|target| !target.is_destroyed())),
            Self::Raw(value) => value.clone().into_variant(|_| None),
        }
    }

    fn serialized(&self) -> Option<SerializedValue> {
        match self {
            Self::Raw(value) => Some(value.clone()),
            other => SerializedValue::from_variant(&other.to_variant()),
        }
    }

    fn read(&self, kind: PropertyKind) -> Option<Variant> {
        match (self, kind) {
            (Self::Reference(target), PropertyKind::Instance(_)) => Some(Variant::Instance(target.upgrade().filter(|target| !target.is_destroyed()))),
            (Self::Value(value), kind) if fits(value, kind) => Some(value.clone()),
            _ => None,
        }
    }
}

pub fn fits(value: &Variant, kind: PropertyKind) -> bool {
    matches!(
        (kind, value),
        (PropertyKind::Bool, Variant::Bool(_))
            | (PropertyKind::Number, Variant::Number(_))
            | (PropertyKind::String | PropertyKind::Asset(_), Variant::String(_))
            | (PropertyKind::Vector3, Variant::Vector3(_))
            | (PropertyKind::CFrame, Variant::CFrame(_))
            | (PropertyKind::Color3, Variant::Color3(_))
            | (PropertyKind::Vector2, Variant::Vector2(_))
            | (PropertyKind::UDim, Variant::UDim(_))
            | (PropertyKind::UDim2, Variant::UDim2(_))
            | (PropertyKind::Rect, Variant::Rect(_))
            | (PropertyKind::ColorSequence, Variant::ColorSequence(_))
            | (PropertyKind::NumberSequence, Variant::NumberSequence(_))
            | (PropertyKind::Uuid, Variant::Uuid(_))
    ) || matches!((kind, value), (PropertyKind::Enum(descriptor), Variant::Enum(item)) if std::ptr::eq(item.enum_type(), descriptor))
}

#[derive(Clone, Debug, Default)]
pub struct CustomState {
    pub values: BTreeMap<String, Stored>,
}

fn new_state() -> Box<dyn ClassState> {
    Box::new(CustomState::default())
}

fn read_slot(instance: &Instance, index: usize) -> Variant {
    let Some(slot) = instance.class().meta.custom.and_then(|shape| shape.slots.get(index)) else {
        return Variant::Nil;
    };
    instance
        .with_state(|state: &CustomState| state.values.get(slot.name).and_then(|stored| stored.read(slot.kind)))
        .flatten()
        .unwrap_or_else(|| slot.default.clone())
}

fn write_slot(instance: &Instance, index: usize, value: Variant) -> Result<(), InstanceError> {
    let Some(slot) = instance.class().meta.custom.and_then(|shape| shape.slots.get(index)) else {
        return Err(InstanceError::InvalidValue(format!("{} has no custom property slot {index}", instance.class_name())));
    };
    let value = value.coerce(slot.kind).map_err(|message| InstanceError::InvalidValue(format!("Unable to assign property {}. {message}", slot.name)))?;
    crate::instance::classes::write(instance, |state: &mut CustomState| {
        let value = match (value, slot.range) {
            (Variant::Number(number), Some((low, high))) => Variant::Number(number.clamp(low, high)),
            (value, _) => value,
        };
        state.values.insert(slot.name.to_string(), Stored::from_variant(value));
    })
}

fn get_slot<const N: usize>(instance: &Instance) -> Variant {
    read_slot(instance, N)
}

fn set_slot<const N: usize>(instance: &Instance, value: Variant) -> Result<(), InstanceError> {
    write_slot(instance, N, value)
}

type Getter = fn(&Instance) -> Variant;
type Setter = fn(&Instance, Variant) -> Result<(), InstanceError>;

macro_rules! slot_row {
    ($function:ident, $kind:ty, $row:literal) => {
        [
            $function::<{ $row * 16 }> as $kind,
            $function::<{ $row * 16 + 1 }> as $kind,
            $function::<{ $row * 16 + 2 }> as $kind,
            $function::<{ $row * 16 + 3 }> as $kind,
            $function::<{ $row * 16 + 4 }> as $kind,
            $function::<{ $row * 16 + 5 }> as $kind,
            $function::<{ $row * 16 + 6 }> as $kind,
            $function::<{ $row * 16 + 7 }> as $kind,
            $function::<{ $row * 16 + 8 }> as $kind,
            $function::<{ $row * 16 + 9 }> as $kind,
            $function::<{ $row * 16 + 10 }> as $kind,
            $function::<{ $row * 16 + 11 }> as $kind,
            $function::<{ $row * 16 + 12 }> as $kind,
            $function::<{ $row * 16 + 13 }> as $kind,
            $function::<{ $row * 16 + 14 }> as $kind,
            $function::<{ $row * 16 + 15 }> as $kind,
        ]
    };
}

macro_rules! slot_table {
    ($function:ident, $kind:ty) => {
        [
            slot_row!($function, $kind, 0),
            slot_row!($function, $kind, 1),
            slot_row!($function, $kind, 2),
            slot_row!($function, $kind, 3),
            slot_row!($function, $kind, 4),
            slot_row!($function, $kind, 5),
            slot_row!($function, $kind, 6),
            slot_row!($function, $kind, 7),
            slot_row!($function, $kind, 8),
            slot_row!($function, $kind, 9),
            slot_row!($function, $kind, 10),
            slot_row!($function, $kind, 11),
            slot_row!($function, $kind, 12),
            slot_row!($function, $kind, 13),
            slot_row!($function, $kind, 14),
            slot_row!($function, $kind, 15),
        ]
    };
}

static GETTERS: [[Getter; 16]; 16] = slot_table!(get_slot, Getter);
static SETTERS: [[Setter; 16]; 16] = slot_table!(set_slot, Setter);

fn getter(index: usize) -> Getter {
    GETTERS[index / 16][index % 16]
}

fn setter(index: usize) -> Setter {
    SETTERS[index / 16][index % 16]
}

static NAMES: LazyLock<Mutex<HashSet<&'static str>>> = LazyLock::new(|| Mutex::new(HashSet::new()));

pub fn intern(name: &str) -> &'static str {
    let mut names = NAMES.lock();
    if let Some(existing) = names.get(name) {
        return existing;
    }
    let leaked: &'static str = Box::leak(name.to_string().into_boxed_str());
    names.insert(leaked);
    leaked
}

#[derive(Clone)]
pub struct OwnProperty {
    pub name: &'static str,
    pub kind: PropertyKind,
    pub default: Variant,
    pub category: &'static str,
    pub range: Option<(f64, f64)>,
    pub read_only: bool,
}

static DESCRIPTORS: LazyLock<Mutex<HashMap<String, &'static ClassDescriptor>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

pub struct Flags {
    pub behaviour: bool,
    pub placeholder: bool,
    pub traits: Vec<&'static str>,
    pub rules: Rules,
    pub service: Option<ServiceScope>,
    pub internal: bool,
}

fn shape_key(name: &str, parent: &'static ClassDescriptor, own: &[OwnProperty], flags: &Flags) -> String {
    let mut key = format!("{name}|{:p}|{}|{}|{:?}|{}|{:?}|{:?}", parent, flags.behaviour, flags.placeholder, flags.service, flags.internal, flags.traits, flags.rules);
    for property in own {
        key.push_str(&format!("|{}{}:{:?}={:?}@{}{:?}", if property.read_only { "readonly " } else { "" }, property.name, property.kind, property.default, property.category, property.range));
    }
    key
}

pub fn descriptor(name: &'static str, parent: &'static ClassDescriptor, own: Vec<OwnProperty>, flags: Flags) -> Result<&'static ClassDescriptor, String> {
    let key = shape_key(name, parent, &own, &flags);
    let Flags { behaviour, placeholder, traits, rules, service, internal } = flags;
    if let Some(existing) = DESCRIPTORS.lock().get(&key) {
        return Ok(existing);
    }
    let inherited = parent.meta.custom.map(|shape| shape.slots.len()).unwrap_or(0);
    if inherited + own.len() > MAX_SLOTS {
        return Err(format!("{name} has {} properties including inherited ones; the limit is {MAX_SLOTS}", inherited + own.len()));
    }
    let mut slots: Vec<Slot> = parent
        .meta
        .custom
        .map(|shape| shape.slots.iter().map(|slot| Slot { name: slot.name, kind: slot.kind, default: slot.default.clone(), range: slot.range }).collect())
        .unwrap_or_default();
    let properties: Vec<PropertyDescriptor> = own
        .iter()
        .enumerate()
        .map(|(index, property)| PropertyDescriptor {
            name: property.name,
            kind: property.kind,
            category: property.category,
            read_only: property.read_only,
            serialized: true,
            get: getter(inherited + index),
            set: Some(setter(inherited + index)),
        })
        .collect();
    slots.extend(own.into_iter().map(|property| Slot { name: property.name, kind: property.kind, default: property.default, range: property.range }));
    let shape: &'static CustomShape = Box::leak(Box::new(CustomShape { name, slots, traits, rules, behaviour, placeholder, service, internal }));
    let meta = match (placeholder, service, internal) {
        (true, _, _) => ClassMeta::new("◇").hidden().custom(shape),
        (false, Some(scope), _) => ClassMeta::new("◇").scope(scope).custom(shape),
        (false, None, true) => ClassMeta::new("◇").custom(shape),
        (false, None, false) => ClassMeta::new("◇").creatable(CATEGORY).custom(shape),
    };
    let descriptor: &'static ClassDescriptor = Box::leak(Box::new(ClassDescriptor {
        name,
        superclass: Some(parent),
        is_abstract: false,
        meta,
        properties: Box::leak(properties.into_boxed_slice()),
        new_state,
    }));
    DESCRIPTORS.lock().insert(key, descriptor);
    Ok(descriptor)
}

pub fn placeholder(name: &str) -> &'static ClassDescriptor {
    let name = intern(name);
    descriptor(name, &crate::instance::classes::BASE_INSTANCE, Vec::new(), Flags { behaviour: true, placeholder: true, traits: Vec::new(), rules: Rules::default(), service: None, internal: false }).expect("placeholders have no properties")
}

pub fn store_raw(instance: &Instance, name: &str, value: Variant) {
    instance.with_state_quiet(|state: &mut CustomState| {
        state.values.insert(name.to_string(), Stored::from_variant(value));
    });
}

pub fn store_serialized(instance: &Instance, name: &str, value: SerializedValue) {
    instance.with_state_quiet(|state: &mut CustomState| {
        state.values.insert(name.to_string(), Stored::Raw(value));
    });
}

pub fn extra_values(instance: &Instance) -> Vec<(String, SerializedValue)> {
    let Some(shape) = instance.class().meta.custom else {
        return Vec::new();
    };
    instance
        .with_state(|state: &CustomState| {
            state
                .values
                .iter()
                .filter(|(name, _)| shape.slot(name).is_none())
                .filter_map(|(name, stored)| stored.serialized().map(|value| (name.clone(), value)))
                .collect()
        })
        .unwrap_or_default()
}

pub struct Mismatch {
    pub class: &'static str,
    pub property: &'static str,
    pub kind: PropertyKind,
}

pub fn migrate(instance: &Instance, target: &'static ClassDescriptor) -> Vec<Mismatch> {
    let Some(shape) = target.meta.custom else {
        return Vec::new();
    };
    let mut mismatches = Vec::new();
    instance.with_state_quiet(|state: &mut CustomState| {
        for slot in &shape.slots {
            let Some(stored) = state.values.get(slot.name) else {
                continue;
            };
            if stored.read(slot.kind).is_some() {
                if let (Stored::Reference(target), PropertyKind::Instance(class)) = (stored, slot.kind)
                    && target.upgrade().is_some_and(|target| !target.is_a(class))
                {
                    state.values.remove(slot.name);
                    mismatches.push(Mismatch { class: shape.name, property: slot.name, kind: slot.kind });
                }
                continue;
            }
            let converted = match stored {
                Stored::Value(value) => value.clone().coerce(slot.kind).ok(),
                Stored::Raw(value) => match (value.clone().into_variant(|_| None), slot.kind) {
                    (Variant::Instance(_), _) | (_, PropertyKind::Instance(_)) => None,
                    (value, kind) => value.coerce(kind).ok(),
                },
                Stored::Reference(_) => None,
            };
            match converted {
                Some(value) => {
                    state.values.insert(slot.name.to_string(), Stored::from_variant(value));
                }
                None => {
                    state.values.remove(slot.name);
                    mismatches.push(Mismatch { class: shape.name, property: slot.name, kind: slot.kind });
                }
            }
        }
    });
    instance.with_state_quiet(|state: &mut CustomState| {
        for slot in &shape.slots {
            if let (Some((low, high)), Some(Stored::Value(Variant::Number(number)))) = (slot.range, state.values.get(slot.name)) {
                let clamped = number.clamp(low, high);
                state.values.insert(slot.name.to_string(), Stored::Value(Variant::Number(clamped)));
            }
        }
    });
    instance.retarget_class(target);
    mismatches
}

static LIVE: LazyLock<Mutex<(Vec<WeakInstance>, usize)>> = LazyLock::new(|| Mutex::new((Vec::new(), 64)));

pub fn track(instance: &Instance) {
    let mut live = LIVE.lock();
    if live.0.len() >= live.1 {
        live.0.retain(WeakInstance::is_alive);
        live.1 = (live.0.len() * 2).max(64);
    }
    live.0.push(instance.downgrade());
}

pub fn live_instances() -> Vec<Instance> {
    let mut live = LIVE.lock();
    live.0.retain(WeakInstance::is_alive);
    live.1 = (live.0.len() * 2).max(64);
    live.0.iter().filter_map(WeakInstance::upgrade).collect()
}
