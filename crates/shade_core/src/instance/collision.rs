use std::collections::BTreeSet;

use super::class::{ClassMeta, ServiceScope};
use super::classes::{SERVICE_INSTANCE, read, write};
use super::{ClassDescriptor, Instance, InstanceError, PropertyDescriptor, PropertyKind, Variant};

pub const DEFAULT_GROUP: &str = "Default";
pub const MAX_GROUPS: usize = 32;
const MAX_NAME: usize = 50;

#[derive(Clone, Debug, PartialEq)]
pub struct CollisionGroups {
    names: Vec<String>,
    disabled: BTreeSet<(String, String)>,
}

impl Default for CollisionGroups {
    fn default() -> Self {
        Self { names: vec![DEFAULT_GROUP.to_string()], disabled: BTreeSet::new() }
    }
}

fn pair(a: &str, b: &str) -> (String, String) {
    if a <= b { (a.to_string(), b.to_string()) } else { (b.to_string(), a.to_string()) }
}

pub fn validate_group_name(name: &str) -> Result<(), InstanceError> {
    let valid = !name.is_empty()
        && name.len() <= MAX_NAME
        && name.trim() == name
        && name.chars().all(|character| character.is_ascii_alphanumeric() || matches!(character, '_' | ' ' | '-'));
    if valid {
        Ok(())
    } else {
        Err(InstanceError::InvalidValue(format!("collision group names use letters, digits, spaces, - and _ (up to {MAX_NAME} characters), got \"{name}\"")))
    }
}

impl CollisionGroups {
    pub fn names(&self) -> &[String] {
        &self.names
    }

    pub fn contains(&self, name: &str) -> bool {
        self.names.iter().any(|existing| existing == name)
    }

    pub fn index(&self, name: &str) -> usize {
        self.names.iter().position(|existing| existing == name).unwrap_or(0)
    }

    pub fn register(&mut self, name: &str) -> Result<(), InstanceError> {
        validate_group_name(name)?;
        if self.contains(name) {
            return Ok(());
        }
        if self.names.len() >= MAX_GROUPS {
            return Err(InstanceError::InvalidValue(format!("there can be at most {MAX_GROUPS} collision groups")));
        }
        self.names.push(name.to_string());
        Ok(())
    }

    pub fn unregister(&mut self, name: &str) -> Result<(), InstanceError> {
        if name == DEFAULT_GROUP {
            return Err(InstanceError::InvalidValue(String::from("the Default collision group can't be removed")));
        }
        self.names.retain(|existing| existing != name);
        self.disabled.retain(|(a, b)| a != name && b != name);
        Ok(())
    }

    pub fn rename(&mut self, from: &str, to: &str) -> Result<(), InstanceError> {
        validate_group_name(to)?;
        if from == DEFAULT_GROUP {
            return Err(InstanceError::InvalidValue(String::from("the Default collision group can't be renamed")));
        }
        if self.contains(to) {
            return Err(InstanceError::InvalidValue(format!("a collision group named {to} already exists")));
        }
        let Some(slot) = self.names.iter_mut().find(|existing| *existing == from) else {
            return Err(InstanceError::InvalidValue(format!("no collision group named {from}")));
        };
        *slot = to.to_string();
        self.disabled = self
            .disabled
            .iter()
            .map(|(a, b)| pair(if a == from { to } else { a }, if b == from { to } else { b }))
            .collect();
        Ok(())
    }

    pub fn set_collidable(&mut self, a: &str, b: &str, collidable: bool) -> Result<(), InstanceError> {
        for name in [a, b] {
            if !self.contains(name) {
                return Err(InstanceError::InvalidValue(format!("no collision group named {name}")));
            }
        }
        if collidable {
            self.disabled.remove(&pair(a, b));
        } else {
            self.disabled.insert(pair(a, b));
        }
        Ok(())
    }

    pub fn collidable(&self, a: &str, b: &str) -> bool {
        let a = if self.contains(a) { a } else { DEFAULT_GROUP };
        let b = if self.contains(b) { b } else { DEFAULT_GROUP };
        !self.disabled.contains(&pair(a, b))
    }

    pub fn masks(&self, group: &str) -> (u32, u32) {
        let group = if self.contains(group) { group } else { DEFAULT_GROUP };
        let membership = 1u32 << self.index(group);
        let filter = self
            .names
            .iter()
            .enumerate()
            .filter(|(_, other)| !self.disabled.contains(&pair(group, other)))
            .fold(0u32, |mask, (index, _)| mask | (1u32 << index));
        (membership, filter)
    }

    pub fn encode(&self) -> String {
        let pairs: Vec<String> = self.disabled.iter().map(|(a, b)| format!("{a}:{b}")).collect();
        format!("{};{}", self.names.join(","), pairs.join(","))
    }

    pub fn decode(text: &str) -> Self {
        let mut groups = Self::default();
        let (names, pairs) = text.split_once(';').unwrap_or((text, ""));
        for name in names.split(',').map(str::trim).filter(|name| !name.is_empty()) {
            let _ = groups.register(name);
        }
        for entry in pairs.split(',').filter_map(|entry| entry.split_once(':')) {
            let _ = groups.set_collidable(entry.0.trim(), entry.1.trim(), false);
        }
        groups
    }
}

impl crate::instance::TrackedState for CollisionGroups {
    fn changed_properties(before: &Self, after: &Self) -> Vec<&'static str> {
        if before == after { Vec::new() } else { vec!["CollisionGroupData"] }
    }
}

pub const GROUP_DATA_PROPERTY: &str = "CollisionGroupData";

pub static PHYSICS_SERVICE: ClassDescriptor = ClassDescriptor {
    name: "PhysicsService",
    superclass: Some(&SERVICE_INSTANCE),
    is_abstract: false,
    meta: ClassMeta::new("🧲").scope(ServiceScope::Client).hidden(),
    properties: &[PropertyDescriptor {
        name: GROUP_DATA_PROPERTY,
        kind: PropertyKind::String,
        category: "Hidden",
        read_only: false,
        serialized: true,
        get: |instance| Variant::String(read(instance, |groups: &CollisionGroups| groups.encode())),
        set: Some(|instance, value| {
            let groups = CollisionGroups::decode(&value.string_value()?);
            write(instance, |state: &mut CollisionGroups| *state = groups)
        }),
    }],
    new_state: || Box::new(CollisionGroups::default()),
};

pub fn groups_of(game: &Instance) -> CollisionGroups {
    super::game::get_service(game, PHYSICS_SERVICE.name).and_then(|service| service.with_state(|groups: &CollisionGroups| groups.clone())).unwrap_or_default()
}

pub static COLLISION_CLASSES: [&ClassDescriptor; 1] = [&PHYSICS_SERVICE];
