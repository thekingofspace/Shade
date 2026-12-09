use std::collections::{BTreeSet, HashMap, HashSet};

use uuid::Uuid;

use crate::instance::{ClassDescriptor, ClassExt, Instance, PropertyDescriptor, PropertyKind, SerializedValue, Variant, class_registry};
use crate::project::{PendingReference, SerializedInstance, apply, build_node, resolve_references, serialize_node};
use crate::shading::parameters::{ShaderParameter, edit_shader_data, read_shader_data};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TreeKind {
    Scene,
    Shared,
    Server,
    Custom,
    Model,
}

impl TreeKind {
    fn data_model(self) -> bool {
        self != Self::Model
    }

    fn admits(self, data: &SerializedInstance) -> bool {
        if !self.data_model() {
            return true;
        }
        let Some(class) = class_registry().get(&data.class) else {
            return true;
        };
        if !class.is_service() {
            return true;
        }
        let scope = class.meta.scope;
        match self {
            Self::Scene => scope.in_scene(),
            Self::Shared => scope.in_shared(),
            Self::Server => scope.in_server(),
            Self::Custom => class.meta.custom.is_some(),
            Self::Model => true,
        }
    }
}

pub enum TreeChange {
    Parent { instance: Instance, from: Option<Instance>, from_index: Option<usize>, to: Option<Instance>, to_index: Option<usize> },
    Order { parent: Instance, from: Vec<Instance>, to: Vec<Instance> },
    Property { instance: Instance, property: &'static str, from: Variant, to: Variant },
    Attribute { instance: Instance, name: String, from: Option<Variant>, to: Option<Variant> },
    Tag { instance: Instance, tag: String, added: bool },
    ShaderParameter { instance: Instance, name: String, from: Option<ShaderParameter>, to: Option<ShaderParameter> },
    ShaderTexture { instance: Instance, name: String, from: Option<String>, to: Option<String> },
}

#[derive(Default)]
pub struct Merged {
    pub changes: Vec<TreeChange>,
    pub conflicts: Vec<String>,
}

impl Merged {
    pub fn is_empty(&self) -> bool {
        self.changes.is_empty()
    }

    pub fn removed(&self) -> impl Iterator<Item = &Instance> {
        self.changes.iter().filter_map(|change| match change {
            TreeChange::Parent { instance, from: Some(_), to: None, .. } => Some(instance),
            _ => None,
        })
    }
}

const ROOT: Uuid = Uuid::nil();

struct Node<'a> {
    data: &'a SerializedInstance,
    parent: Uuid,
}

#[derive(Default)]
struct Flat<'a> {
    nodes: HashMap<Uuid, Node<'a>>,
    order: Vec<Uuid>,
    children: HashMap<Uuid, Vec<Uuid>>,
}

fn flatten(root: &SerializedInstance, kind: TreeKind) -> Flat<'_> {
    let mut flat = Flat::default();
    flat.nodes.insert(ROOT, Node { data: root, parent: ROOT });
    let mut stack: Vec<(&SerializedInstance, Uuid)> = root.children.iter().rev().filter(|child| kind.admits(child)).map(|child| (child, ROOT)).collect();
    while let Some((data, parent)) = stack.pop() {
        if data.uuid == ROOT || flat.nodes.contains_key(&data.uuid) {
            continue;
        }
        flat.nodes.insert(data.uuid, Node { data, parent });
        flat.order.push(data.uuid);
        flat.children.entry(parent).or_default().push(data.uuid);
        stack.extend(data.children.iter().rev().map(|child| (child, data.uuid)));
    }
    flat
}

fn fields_equal(a: &SerializedInstance, b: &SerializedInstance) -> bool {
    a.class == b.class
        && a.name == b.name
        && a.properties == b.properties
        && a.tags == b.tags
        && a.attributes == b.attributes
        && a.shader_parameters == b.shader_parameters
        && a.shader_textures == b.shader_textures
}

pub fn align_uuids(tree: &SerializedInstance, live: &Instance) -> HashMap<Uuid, Uuid> {
    let mut map = HashMap::new();
    let mut stack = vec![(tree, live.clone())];
    while let Some((data, instance)) = stack.pop() {
        if data.class != instance.class_name() {
            continue;
        }
        map.insert(data.uuid, instance.uuid());
        let children: Vec<Instance> = instance.children().into_iter().filter(Instance::archivable).collect();
        if children.len() != data.children.len() {
            continue;
        }
        stack.extend(data.children.iter().zip(children));
    }
    map
}

pub fn remap_uuids(tree: &mut SerializedInstance, map: &HashMap<Uuid, Uuid>) {
    if map.is_empty() {
        return;
    }
    let remap = |uuid: &mut Uuid| {
        if let Some(mapped) = map.get(uuid) {
            *uuid = *mapped;
        }
    };
    let mut stack = vec![tree];
    while let Some(node) = stack.pop() {
        remap(&mut node.uuid);
        for value in node.properties.values_mut() {
            if let SerializedValue::Instance(Some(target)) = value {
                remap(target);
            }
        }
        stack.extend(node.children.iter_mut());
    }
}

pub fn merge(root: &Instance, base: &SerializedInstance, theirs: &SerializedInstance, kind: TreeKind) -> Merged {
    let mut merger = Merger {
        root: root.clone(),
        kind,
        live: live_map(root),
        defaults: HashMap::new(),
        merged: Merged::default(),
        created: Vec::new(),
        references: Vec::new(),
        links: Vec::new(),
        skipped: HashSet::new(),
    };
    merger.run(base, theirs);
    merger.merged
}

fn live_map(root: &Instance) -> HashMap<Uuid, Instance> {
    let mut map = HashMap::new();
    for instance in root.descendants() {
        map.entry(instance.uuid()).or_insert(instance);
    }
    map.insert(ROOT, root.clone());
    map
}

struct Link {
    instance: Instance,
    property: &'static PropertyDescriptor,
    target: Option<Uuid>,
}

struct Merger {
    root: Instance,
    kind: TreeKind,
    live: HashMap<Uuid, Instance>,
    defaults: HashMap<&'static str, Instance>,
    merged: Merged,
    created: Vec<Instance>,
    references: Vec<PendingReference>,
    links: Vec<Link>,
    skipped: HashSet<Uuid>,
}

impl Merger {
    fn run(&mut self, base: &SerializedInstance, theirs: &SerializedInstance) {
        let before = flatten(base, self.kind);
        let after = flatten(theirs, self.kind);
        if !self.kind.data_model() {
            let root = self.root.clone();
            self.update(&root, base, theirs, true);
        }
        for uuid in &after.order {
            let node = &after.nodes[uuid];
            self.place(*uuid, node, before.nodes.get(uuid));
        }
        self.reorder(&before, &after);
        self.resolve_links();
        self.remove_missing(&before, &after);
        for instance in &self.created {
            crate::instance::overlap::normalize(instance);
        }
    }

    fn conflict(&mut self, message: String) {
        self.merged.conflicts.push(message);
    }

    fn place(&mut self, uuid: Uuid, node: &Node, before: Option<&Node>) {
        if self.skipped.contains(&node.parent) {
            self.skipped.insert(uuid);
            return;
        }
        let Some(parent) = self.live.get(&node.parent).cloned() else {
            self.conflict(format!("{} was not added because its parent no longer exists", node.data.name));
            self.skipped.insert(uuid);
            return;
        };
        let existing = self.live.get(&uuid).cloned();
        match (before, existing) {
            (Some(before), Some(instance)) if instance.class_name() == node.data.class => {
                if before.data.class == node.data.class {
                    self.update(&instance, before.data, node.data, false);
                } else {
                    let current = serialize_node(&instance);
                    self.update(&instance, &current, node.data, false);
                }
                if before.parent != node.parent {
                    if instance.parent().as_ref() != self.live.get(&before.parent) {
                        self.conflict(format!("{} was moved both in Studio and in the file; the file's parent wins", node.data.name));
                    }
                    self.move_into(&instance, &parent);
                }
            }
            (Some(_), Some(instance)) => {
                let index = instance.child_index();
                let old_parent = instance.parent();
                self.detach(&instance);
                self.live.remove(&uuid);
                if let Some(created) = self.create(node.data, &parent)
                    && old_parent.as_ref() == Some(&parent)
                {
                    self.position(&created, &parent, index);
                }
            }
            (None, Some(instance)) if instance.class_name() == node.data.class => {
                let current = serialize_node(&instance);
                self.update(&instance, &current, node.data, false);
                if instance.parent().as_ref() != Some(&parent) {
                    self.move_into(&instance, &parent);
                }
            }
            (None, Some(_)) => {
                if self.create(node.data, &parent).is_none() {
                    self.skipped.insert(uuid);
                }
            }
            (Some(before), None) => {
                if !fields_equal(before.data, node.data) || before.parent != node.parent {
                    self.conflict(format!("{} was deleted in Studio but changed in the file; it stays deleted", node.data.name));
                }
                self.skipped.insert(uuid);
            }
            (None, None) => {
                if node.parent == ROOT
                    && self.kind.data_model()
                    && class_registry().get(&node.data.class).is_some_and(|class| class.is_service())
                    && let Some(service) = self.root.find_first_child_of_class(&node.data.class)
                {
                    self.live.insert(uuid, service.clone());
                    let current = serialize_node(&service);
                    self.update(&service, &current, node.data, false);
                    return;
                }
                if self.create(node.data, &parent).is_none() {
                    self.skipped.insert(uuid);
                }
            }
        }
    }

    fn position(&mut self, instance: &Instance, parent: &Instance, index: Option<usize>) {
        let Some(index) = index else {
            return;
        };
        let from = parent.children();
        instance.attach_unchecked_at(parent, Some(index));
        let to = parent.children();
        if from != to {
            self.merged.changes.push(TreeChange::Order { parent: parent.clone(), from, to });
        }
    }

    fn create(&mut self, data: &SerializedInstance, parent: &Instance) -> Option<Instance> {
        let taken = self.live.contains_key(&data.uuid);
        let mut by_uuid = HashMap::new();
        let Some(instance) = build_node(data, taken.then(Uuid::new_v4), &mut by_uuid, &mut self.references) else {
            self.conflict(format!("{} could not be created: {} is not a class Studio can load", data.name, data.class));
            return None;
        };
        instance.attach_unchecked_at(parent, None);
        self.live.insert(data.uuid, instance.clone());
        self.merged.changes.push(TreeChange::Parent { instance: instance.clone(), from: None, from_index: None, to: Some(parent.clone()), to_index: instance.child_index() });
        self.created.push(instance.clone());
        Some(instance)
    }

    fn move_into(&mut self, instance: &Instance, parent: &Instance) {
        if instance.is_service() || instance.is_data_model() || parent == instance || parent.is_descendant_of(instance) {
            return;
        }
        let from = instance.parent();
        let from_index = instance.child_index();
        instance.attach_unchecked_at(parent, None);
        if instance.parent().as_ref() == Some(parent) {
            self.merged.changes.push(TreeChange::Parent { instance: instance.clone(), from, from_index, to: Some(parent.clone()), to_index: instance.child_index() });
        }
    }

    fn detach(&mut self, instance: &Instance) {
        let from = instance.parent();
        let from_index = instance.child_index();
        instance.reparent_detached();
        if from.is_some() && instance.parent().is_none() {
            self.merged.changes.push(TreeChange::Parent { instance: instance.clone(), from, from_index, to: None, to_index: None });
        }
    }

    fn default_value(&mut self, class: &'static ClassDescriptor, property: &'static PropertyDescriptor) -> Option<SerializedValue> {
        let prototype = self.defaults.entry(class.name).or_insert_with(|| Instance::with_uuid(class, Uuid::new_v4()));
        SerializedValue::from_variant(&(property.get)(prototype))
    }

    fn update(&mut self, instance: &Instance, before: &SerializedInstance, after: &SerializedInstance, root: bool) {
        if !root && before.name != after.name {
            let current = instance.name();
            if current != before.name && current != after.name {
                self.conflict(format!("{} was renamed both in Studio ({current}) and in the file; the file's name wins", before.name));
            }
            self.set_property(instance, "Name", Variant::String(after.name.clone()));
        }
        self.update_properties(instance, before, after);
        self.update_attributes(instance, before, after);
        self.update_tags(instance, before, after);
        self.update_shader_data(instance, before, after);
    }

    fn set_property(&mut self, instance: &Instance, property: &'static str, value: Variant) {
        let Ok(from) = instance.get_property(property) else {
            return;
        };
        if instance.set_property(property, value).is_ok()
            && let Ok(to) = instance.get_property(property)
            && to != from
        {
            self.merged.changes.push(TreeChange::Property { instance: instance.clone(), property, from, to });
        }
    }

    fn update_properties(&mut self, instance: &Instance, before: &SerializedInstance, after: &SerializedInstance) {
        let class = instance.class();
        let keys: BTreeSet<&String> = before.properties.keys().chain(after.properties.keys()).collect();
        for key in keys {
            let (from, to) = (before.properties.get(key), after.properties.get(key));
            if from == to || key == "Parent" {
                continue;
            }
            let Some(property) = class.find_property(key) else {
                if class.meta.custom.is_some() {
                    match to {
                        Some(SerializedValue::Instance(target)) => {
                            let target = target.and_then(|uuid| self.live.get(&uuid).cloned());
                            crate::custom::store_raw(instance, key, Variant::Instance(target));
                        }
                        Some(value) => crate::custom::store_serialized(instance, key, value.clone()),
                        None => {}
                    }
                }
                continue;
            };
            let target = match to {
                Some(value) => value.clone(),
                None => match self.default_value(class, property) {
                    Some(value) => value,
                    None => continue,
                },
            };
            let current = SerializedValue::from_variant(&(property.get)(instance));
            if current.as_ref() == Some(&target) {
                continue;
            }
            if current.as_ref() != from {
                self.conflict(format!("{}.{} was changed both in Studio and in the file; the file's value wins", instance.name(), property.name));
            }
            match (property.kind, target) {
                (PropertyKind::Instance(_), SerializedValue::Instance(target)) => self.links.push(Link { instance: instance.clone(), property, target }),
                (_, target) => {
                    let previous = (property.get)(instance);
                    apply(instance, property, target.into_variant(|_| None));
                    let now = (property.get)(instance);
                    if now != previous {
                        self.merged.changes.push(TreeChange::Property { instance: instance.clone(), property: property.name, from: previous, to: now });
                    }
                }
            }
        }
    }

    fn update_attributes(&mut self, instance: &Instance, before: &SerializedInstance, after: &SerializedInstance) {
        let keys: BTreeSet<&String> = before.attributes.keys().chain(after.attributes.keys()).collect();
        for key in keys {
            let (from, to) = (before.attributes.get(key), after.attributes.get(key));
            if from == to {
                continue;
            }
            let previous = instance.attribute(key);
            let value = to.cloned().map(|value| value.into_variant(|_| None)).unwrap_or(Variant::Nil);
            if instance.set_attribute(key, value).is_ok() {
                let now = instance.attribute(key);
                if now != previous {
                    self.merged.changes.push(TreeChange::Attribute { instance: instance.clone(), name: key.clone(), from: previous, to: now });
                }
            }
        }
    }

    fn update_tags(&mut self, instance: &Instance, before: &SerializedInstance, after: &SerializedInstance) {
        for tag in before.tags.iter().filter(|tag| !after.tags.contains(tag)) {
            if instance.remove_tag(tag) {
                self.merged.changes.push(TreeChange::Tag { instance: instance.clone(), tag: tag.clone(), added: false });
            }
        }
        for tag in after.tags.iter().filter(|tag| !before.tags.contains(tag)) {
            if instance.add_tag(tag).unwrap_or(false) {
                self.merged.changes.push(TreeChange::Tag { instance: instance.clone(), tag: tag.clone(), added: true });
            }
        }
    }

    fn update_shader_data(&mut self, instance: &Instance, before: &SerializedInstance, after: &SerializedInstance) {
        if before.shader_parameters == after.shader_parameters && before.shader_textures == after.shader_textures {
            return;
        }
        let Some((parameters, textures)) = read_shader_data(instance, |parameters, textures| (parameters.clone(), textures.clone())) else {
            return;
        };
        let keys: BTreeSet<&String> = before.shader_parameters.keys().chain(after.shader_parameters.keys()).collect();
        for key in keys {
            if before.shader_parameters.get(key) == after.shader_parameters.get(key) {
                continue;
            }
            let from = parameters.get(key).copied();
            let to = after.shader_parameters.get(key).and_then(|value| ShaderParameter::from_variant(&value.clone().into_variant(|_| None)));
            if from == to {
                continue;
            }
            edit_shader_data(instance, |parameters, _| match to {
                Some(value) => {
                    parameters.insert(key.clone(), value);
                }
                None => {
                    parameters.remove(key);
                }
            });
            self.merged.changes.push(TreeChange::ShaderParameter { instance: instance.clone(), name: key.clone(), from, to });
        }
        let keys: BTreeSet<&String> = before.shader_textures.keys().chain(after.shader_textures.keys()).collect();
        for key in keys {
            if before.shader_textures.get(key) == after.shader_textures.get(key) {
                continue;
            }
            let from = textures.get(key).cloned();
            let to = after.shader_textures.get(key).cloned();
            if from == to {
                continue;
            }
            edit_shader_data(instance, |_, textures| match &to {
                Some(value) => {
                    textures.insert(key.clone(), value.clone());
                }
                None => {
                    textures.remove(key);
                }
            });
            self.merged.changes.push(TreeChange::ShaderTexture { instance: instance.clone(), name: key.clone(), from, to });
        }
    }

    fn reorder(&mut self, before: &Flat, after: &Flat) {
        for (parent_uuid, wanted) in &after.children {
            if before.children.get(parent_uuid) == Some(wanted) {
                continue;
            }
            let Some(parent) = self.live.get(parent_uuid).cloned() else {
                continue;
            };
            let order: Vec<Instance> = wanted.iter().filter_map(|uuid| self.live.get(uuid)).filter(|child| child.parent().as_ref() == Some(&parent)).cloned().collect();
            let from = parent.children();
            if parent.reorder_children(&order) {
                self.merged.changes.push(TreeChange::Order { parent: parent.clone(), from, to: parent.children() });
            }
        }
    }

    fn resolve_links(&mut self) {
        let live = &self.live;
        resolve_references(live, std::mem::take(&mut self.references));
        for link in std::mem::take(&mut self.links) {
            let target = link.target.and_then(|uuid| self.live.get(&uuid).cloned());
            let previous = (link.property.get)(&link.instance);
            if link.property.name == "Behaviour" {
                if target.as_ref().is_none_or(|target| target.class_name() == "BehaviourScript") && !link.instance.is_a("BaseScript") && crate::custom::behaviour_allowed(&link.instance) {
                    link.instance.restore_behaviour(target.as_ref());
                }
            } else {
                apply(&link.instance, link.property, Variant::Instance(target));
            }
            let now = (link.property.get)(&link.instance);
            if now != previous {
                self.merged.changes.push(TreeChange::Property { instance: link.instance.clone(), property: link.property.name, from: previous, to: now });
            }
        }
    }

    fn remove_missing(&mut self, before: &Flat, after: &Flat) {
        let doomed: Vec<Instance> = before
            .order
            .iter()
            .filter(|uuid| !after.nodes.contains_key(uuid))
            .filter_map(|uuid| self.live.get(uuid).cloned())
            .filter(|instance| !instance.is_service() && !instance.is_data_model() && instance.archivable() && instance.is_descendant_of(&self.root))
            .collect();
        let marked: HashSet<Instance> = doomed.iter().cloned().collect();
        for instance in doomed {
            if instance.ancestors().any(|ancestor| marked.contains(&ancestor)) {
                continue;
            }
            let unsaved = instance.descendants().into_iter().filter(|descendant| descendant.archivable() && !before.nodes.contains_key(&descendant.uuid())).count();
            if unsaved > 0 {
                self.conflict(format!("{} was removed in the file; {unsaved} unsaved instance(s) inside it went with it (Ctrl+Z restores them)", instance.name()));
            }
            self.detach(&instance);
        }
    }
}

#[cfg(test)]
mod tests;
