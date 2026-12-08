use std::collections::HashMap;

use serde_json::{Map, Value, json};

use crate::{FNV_OFFSET, fnv64};

const SECOND_BASIS: u64 = 0x6c62_272e_07bb_0142;

pub fn uuid_for(seed: &str) -> String {
    let mut bytes = [0u8; 16];
    bytes[..8].copy_from_slice(&fnv64(seed.as_bytes(), FNV_OFFSET).to_be_bytes());
    bytes[8..].copy_from_slice(&fnv64(seed.as_bytes(), SECOND_BASIS).to_be_bytes());
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    format!("{}-{}-{}-{}-{}", &hex[0..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..32])
}

pub enum Child {
    Node(Node),
    Raw(Value),
}

impl Child {
    pub fn name(&self) -> String {
        match self {
            Child::Node(node) => node.name.clone(),
            Child::Raw(value) => value.get("name").and_then(Value::as_str).unwrap_or_default().to_string(),
        }
    }
}

pub struct Node {
    pub class: &'static str,
    pub name: String,
    pub uuid: String,
    pub properties: Map<String, Value>,
    pub children: Vec<Child>,
}

impl Node {
    pub fn new(class: &'static str, name: &str, seed: &str) -> Self {
        Self { class, name: name.to_string(), uuid: uuid_for(seed), properties: Map::new(), children: Vec::new() }
    }

    pub fn string(&mut self, property: &str, value: &str) {
        self.properties.insert(property.to_string(), json!({ "type": "String", "value": value }));
    }

    pub fn reference(&mut self, property: &str, uuid: &str) {
        self.properties.insert(property.to_string(), json!({ "type": "Instance", "value": uuid }));
    }

    pub fn child_mut(&mut self, name: &str) -> Option<&mut Node> {
        self.children.iter_mut().find_map(|child| match child {
            Child::Node(node) if node.name == name => Some(node),
            _ => None,
        })
    }

    pub fn has_child(&self, name: &str) -> bool {
        self.children.iter().any(|child| child.name() == name)
    }

    pub fn count(&self) -> usize {
        1 + self
            .children
            .iter()
            .map(|child| match child {
                Child::Node(node) => node.count(),
                Child::Raw(value) => count_raw(value),
            })
            .sum::<usize>()
    }

    pub fn to_value(&self) -> Value {
        let mut object = Map::new();
        object.insert(String::from("class"), Value::String(self.class.to_string()));
        object.insert(String::from("uuid"), Value::String(self.uuid.clone()));
        object.insert(String::from("name"), Value::String(self.name.clone()));
        if !self.properties.is_empty() {
            object.insert(String::from("properties"), Value::Object(self.properties.clone()));
        }
        if !self.children.is_empty() {
            let children = self
                .children
                .iter()
                .map(|child| match child {
                    Child::Node(node) => node.to_value(),
                    Child::Raw(value) => value.clone(),
                })
                .collect();
            object.insert(String::from("children"), Value::Array(children));
        }
        Value::Object(object)
    }
}

fn nodes_mut(value: &mut Value, visit: &mut dyn FnMut(&mut Map<String, Value>)) {
    if let Value::Object(object) = value {
        visit(object);
        if let Some(Value::Array(children)) = object.get_mut("children") {
            for child in children {
                nodes_mut(child, visit);
            }
        }
    }
}

fn count_raw(value: &Value) -> usize {
    1 + value.get("children").and_then(Value::as_array).map(|children| children.iter().map(count_raw).sum()).unwrap_or(0)
}

pub fn check_model(value: &Value) -> Result<(), String> {
    let Value::Object(object) = value else {
        return Err(String::from("a model file must hold one instance object"));
    };
    for field in ["class", "name", "uuid"] {
        if !object.get(field).is_some_and(Value::is_string) {
            return Err(format!("the instance has no \"{field}\" string"));
        }
    }
    if let Some(children) = object.get("children") {
        let Value::Array(children) = children else {
            return Err(String::from("\"children\" must be a list"));
        };
        for child in children {
            check_model(child)?;
        }
    }
    Ok(())
}

pub fn reuuid(model: &mut Value, seed: &str) {
    let mut mapping: HashMap<String, String> = HashMap::new();
    nodes_mut(model, &mut |node| {
        if let Some(old) = node.get("uuid").and_then(Value::as_str) {
            mapping.insert(old.to_string(), uuid_for(&format!("{seed}#{old}")));
        }
    });
    nodes_mut(model, &mut |node| {
        if let Some(new) = node.get("uuid").and_then(Value::as_str).and_then(|old| mapping.get(old)).cloned() {
            node.insert(String::from("uuid"), Value::String(new));
        }
        for table in ["properties", "attributes"] {
            let Some(Value::Object(values)) = node.get_mut(table) else {
                continue;
            };
            for value in values.values_mut() {
                if value.get("type").and_then(Value::as_str) != Some("Instance") {
                    continue;
                }
                let target = value.get("value").and_then(Value::as_str).and_then(|old| mapping.get(old)).cloned();
                if let Value::Object(slot) = value {
                    slot.insert(String::from("value"), target.map(Value::String).unwrap_or(Value::Null));
                }
            }
        }
    });
}

pub fn source_paths(model: &mut Value) -> Vec<(String, String)> {
    let mut found = Vec::new();
    nodes_mut(model, &mut |node| {
        let path = node.get("properties").and_then(|properties| properties.get("SourcePath")).and_then(|value| value.get("value")).and_then(Value::as_str);
        if let Some(path) = path.filter(|path| !path.is_empty()) {
            let name = node.get("name").and_then(Value::as_str).unwrap_or_default().to_string();
            found.push((name, path.to_string()));
        }
    });
    found
}
