pub mod animation;
mod class;
pub mod classes;
pub mod game;
pub mod gui;
mod handles;
pub mod lighting;
pub mod medium;
pub mod voxel;
pub mod physics_object;
pub mod editable;
pub mod parts;
pub mod plugin;
pub mod sound;
pub mod collection;
pub mod collision;
pub mod detector;
pub mod shadable;
pub mod texture;
mod props;
mod variant;

use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::hash::{Hash, Hasher};
use std::sync::{Arc, Weak};

use parking_lot::{Mutex, RwLock};
use uuid::Uuid;

pub use class::{
    ChildResolver, ClassDescriptor, ClassExt, ClassMeta, ClassRegistry, ClassState, InstanceModel, MethodTable,
    PropertyDescriptor, ServiceScope, class_registry, creatable_classes, register_classes, service_classes,
};
pub use handles::{
    BaseScript, Camera, ClassHandle, DataModel, FileAsset, FileDirectory, FileStorage, Folder, GameModuleService,
    GameScriptService,
    GameUI, LightingService, ModuleScript, NetworkingService, RenderedStorage, Script, ServerScriptService,
    ServiceInstance, Skybox, SoundService, Workspace,
};
pub use animation::{Animation, Animator, Bone};
pub use lighting::{Atmosphere, Clouds, Highlight, Light, LightManager, PartLight, PointLight, PostProcessing, SpotLight, SurfaceLight, TimeOfDay};
pub use parts::{BasePart, Material, MeshPart, Model, Part, Union, Weld};
pub use sound::{Sound, SoundEmitter, SoundOutput, WiredSound, Wire};
pub use shadable::Shadable;
pub use texture::Texture;
pub use variant::{AssetFilter, PropertyKind, SerializedValue, Variant};

use crate::signal::GameBindableInput;

static STRUCTURE_LOCK: Mutex<()> = Mutex::new(());

pub trait TrackedState: Clone + 'static {
    fn changed_properties(before: &Self, after: &Self) -> Vec<&'static str>;
}

#[derive(Clone, Debug, PartialEq)]
pub enum InstanceError {
    UnknownClass(String),
    NotCreatable(String),
    UnknownMember { class: &'static str, member: String },
    ReadOnly { class: &'static str, property: &'static str },
    InvalidValue(String),
    ParentLocked(String),
    CircularParent(String),
    CannotDestroy(String),
    CannotClone(String),
}

impl InstanceError {
    pub fn invalid_value(expected: &str, got: &Variant) -> Self {
        Self::InvalidValue(format!("{expected} expected, got {}", got.type_name()))
    }
}

impl fmt::Display for InstanceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownClass(name) => write!(f, "Unable to create an Instance of type \"{name}\""),
            Self::NotCreatable(name) => write!(f, "Unable to create an Instance of type \"{name}\": class is not creatable"),
            Self::UnknownMember { class, member } => write!(f, "{member} is not a valid member of {class}"),
            Self::ReadOnly { class, property } => write!(f, "Unable to assign property {property} of {class}: property is read only"),
            Self::InvalidValue(message) => write!(f, "Invalid value: {message}"),
            Self::ParentLocked(message) => write!(f, "{message}"),
            Self::CircularParent(message) => write!(f, "{message}"),
            Self::CannotDestroy(message) => write!(f, "{message}"),
            Self::CannotClone(message) => write!(f, "{message}"),
        }
    }
}

impl std::error::Error for InstanceError {}

fn release_runtime_state(instance: &Instance) {
    if instance.class_name() == "Animator" {
        crate::animation::release_animator(instance);
    }
    if crate::sound::is_source(instance) {
        crate::sound::release(instance);
    }
    if instance.class_name() == "UISink" {
        crate::gui::input::release(instance);
    }
    if instance.is_a("BasePart") {
        crate::physics::release_touch_signals(instance);
    }
    if instance.class_name() == "InputSinkDetector" {
        crate::detector::release(instance);
    }
}

pub struct InstanceSignals {
    pub destroying: GameBindableInput,
    pub child_added: GameBindableInput,
    pub child_removed: GameBindableInput,
    pub changed: GameBindableInput,
    pub child_renamed: GameBindableInput,
    pub attribute_changed: GameBindableInput,
    attributes: Mutex<HashMap<String, GameBindableInput>>,
    properties: Mutex<HashMap<String, GameBindableInput>>,
    custom: Mutex<HashMap<String, GameBindableInput>>,
}

impl InstanceSignals {
    pub const NAMES: [&'static str; 5] = ["Destroying", "ChildAdded", "ChildRemoved", "Changed", "AttributeChanged"];

    fn new() -> Self {
        Self {
            destroying: GameBindableInput::new("Destroying"),
            child_added: GameBindableInput::new("ChildAdded"),
            child_removed: GameBindableInput::new("ChildRemoved"),
            changed: GameBindableInput::new("Changed"),
            child_renamed: GameBindableInput::new("ChildRenamed"),
            attribute_changed: GameBindableInput::new("AttributeChanged"),
            attributes: Mutex::new(HashMap::new()),
            properties: Mutex::new(HashMap::new()),
            custom: Mutex::new(HashMap::new()),
        }
    }

    pub fn by_name(&self, name: &str) -> Option<&GameBindableInput> {
        match name {
            "Destroying" => Some(&self.destroying),
            "ChildAdded" => Some(&self.child_added),
            "ChildRemoved" => Some(&self.child_removed),
            "Changed" => Some(&self.changed),
            "AttributeChanged" => Some(&self.attribute_changed),
            _ => None,
        }
    }

    pub fn property(&self, name: &str) -> GameBindableInput {
        self.properties.lock().entry(name.to_string()).or_insert_with(|| GameBindableInput::new("PropertyChangedSignal")).clone()
    }

    fn property_signal(&self, name: &str) -> Option<GameBindableInput> {
        self.properties.lock().get(name).filter(|signal| signal.has_bindings()).cloned()
    }

    fn wants_changes(&self) -> bool {
        self.changed.has_bindings() || self.properties.lock().values().any(GameBindableInput::has_bindings)
    }

    pub fn named(&self, name: &str) -> GameBindableInput {
        self.custom.lock().entry(name.to_string()).or_insert_with(|| GameBindableInput::new("ScriptSignal")).clone()
    }

    pub fn existing(&self, name: &str) -> Option<GameBindableInput> {
        self.custom.lock().get(name).cloned()
    }

    pub fn attribute(&self, name: &str) -> GameBindableInput {
        self.attributes.lock().entry(name.to_string()).or_insert_with(|| GameBindableInput::new("AttributeChangedSignal")).clone()
    }

    fn disconnect_all(&self) {
        self.destroying.disconnect_all();
        self.child_added.disconnect_all();
        self.child_removed.disconnect_all();
        self.changed.disconnect_all();
        self.child_renamed.disconnect_all();
        self.attribute_changed.disconnect_all();
        for signal in self.attributes.lock().drain().map(|(_, signal)| signal) {
            signal.disconnect_all();
        }
        for signal in self.properties.lock().drain().map(|(_, signal)| signal) {
            signal.disconnect_all();
        }
        for signal in self.custom.lock().drain().map(|(_, signal)| signal) {
            signal.disconnect_all();
        }
    }
}

pub const MAX_ATTRIBUTE_NAME: usize = 100;

pub fn validate_attribute_name(name: &str) -> Result<(), InstanceError> {
    let valid = !name.is_empty() && name.len() <= MAX_ATTRIBUTE_NAME && name.chars().all(|character| character.is_ascii_alphanumeric() || character == '_');
    if valid {
        Ok(())
    } else {
        Err(InstanceError::InvalidValue(format!("attribute names use letters, digits and _ (up to {MAX_ATTRIBUTE_NAME} characters), got \"{name}\"")))
    }
}

pub fn attribute_value_allowed(value: &Variant) -> bool {
    match value {
        Variant::Number(number) => number.is_finite(),
        Variant::Bool(_) | Variant::String(_) | Variant::Vector3(_) | Variant::Color3(_) | Variant::CFrame(_) | Variant::Nil => true,
        _ => false,
    }
}

struct InstanceData {
    name: String,
    archivable: bool,
    parent: Option<WeakInstance>,
    children: Vec<Instance>,
    destroyed: bool,
    state: Box<dyn ClassState>,
    attributes: BTreeMap<String, Variant>,
    tags: Vec<String>,
    behaviour: Option<WeakInstance>,
    awake: bool,
    behaviour_expose: String,
    deny_external_editing: bool,
}

struct InstanceInner {
    class: &'static ClassDescriptor,
    uuid: Uuid,
    data: RwLock<InstanceData>,
    signals: InstanceSignals,
}

#[derive(Clone)]
pub struct Instance(Arc<InstanceInner>);

#[derive(Clone, Default)]
pub struct WeakInstance(Weak<InstanceInner>);

impl WeakInstance {
    pub fn new() -> Self {
        Self(Weak::new())
    }

    pub fn upgrade(&self) -> Option<Instance> {
        self.0.upgrade().map(Instance)
    }
}

impl PartialEq for WeakInstance {
    fn eq(&self, other: &Self) -> bool {
        Weak::ptr_eq(&self.0, &other.0)
    }
}

impl std::fmt::Debug for WeakInstance {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.upgrade() {
            Some(instance) => write!(f, "WeakInstance({})", instance.name()),
            None => f.write_str("WeakInstance(nil)"),
        }
    }
}

impl From<Option<&Instance>> for WeakInstance {
    fn from(instance: Option<&Instance>) -> Self {
        instance.map(Instance::downgrade).unwrap_or_default()
    }
}

impl PartialEq for Instance {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for Instance {}

impl Hash for Instance {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.ptr_id().hash(state);
    }
}

impl fmt::Debug for Instance {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}({})", self.class_name(), self.full_name())
    }
}

impl Instance {
    pub fn new(class_name: &str) -> Result<Instance, InstanceError> {
        let class = class_registry()
            .get(class_name)
            .ok_or_else(|| InstanceError::UnknownClass(class_name.to_string()))?;
        if !class.creatable() {
            return Err(InstanceError::NotCreatable(class_name.to_string()));
        }
        Ok(Self::new_of(class))
    }

    pub fn new_of(class: &'static ClassDescriptor) -> Instance {
        Self::with_uuid(class, Uuid::new_v4())
    }

    pub fn with_uuid(class: &'static ClassDescriptor, uuid: Uuid) -> Instance {
        Self::from_parts(class, uuid, class.name.to_string(), true, (class.new_state)())
    }

    fn from_parts(
        class: &'static ClassDescriptor,
        uuid: Uuid,
        name: String,
        archivable: bool,
        state: Box<dyn ClassState>,
    ) -> Instance {
        Instance(Arc::new(InstanceInner {
            class,
            uuid,
            data: RwLock::new(InstanceData {
                name,
                archivable,
                parent: None,
                children: Vec::new(),
                destroyed: false,
                state,
                attributes: BTreeMap::new(),
                tags: Vec::new(),
                behaviour: None,
                awake: true,
                behaviour_expose: String::new(),
                deny_external_editing: false,
            }),
            signals: InstanceSignals::new(),
        }))
    }

    pub fn attribute(&self, name: &str) -> Option<Variant> {
        self.0.data.read().attributes.get(name).cloned()
    }

    pub fn attributes(&self) -> Vec<(String, Variant)> {
        self.0.data.read().attributes.iter().map(|(name, value)| (name.clone(), value.clone())).collect()
    }

    pub fn set_attribute(&self, name: &str, value: Variant) -> Result<(), InstanceError> {
        validate_attribute_name(name)?;
        if !attribute_value_allowed(&value) {
            return Err(InstanceError::InvalidValue(format!("{} can't be stored in an attribute", value.type_name())));
        }
        let changed = {
            let mut data = self.0.data.write();
            match value {
                Variant::Nil => data.attributes.remove(name).is_some(),
                value => data.attributes.insert(name.to_string(), value.clone()).as_ref() != Some(&value),
            }
        };
        if changed {
            self.0.signals.attribute_changed.fire(vec![Variant::String(name.to_string())]);
            let named = self.0.signals.attributes.lock().get(name).cloned();
            if let Some(signal) = named {
                signal.fire(Vec::new());
            }
        }
        Ok(())
    }

    pub fn behaviour(&self) -> Option<Instance> {
        self.0.data.read().behaviour.as_ref().and_then(WeakInstance::upgrade).filter(|script| !script.is_destroyed())
    }

    pub fn set_behaviour(&self, behaviour: Option<&Instance>) {
        let changed = {
            let mut data = self.0.data.write();
            let current = data.behaviour.as_ref().and_then(WeakInstance::upgrade);
            if current.as_ref() == behaviour {
                false
            } else {
                data.behaviour = behaviour.map(Instance::downgrade);
                data.behaviour_expose.clear();
                data.deny_external_editing = false;
                true
            }
        };
        if changed {
            crate::scripting::behaviour::touched(self);
            self.fire_changed("Behaviour");
        }
    }

    pub fn behaviour_expose(&self) -> String {
        self.0.data.read().behaviour_expose.clone()
    }

    pub fn set_behaviour_expose(&self, text: String) {
        let changed = {
            let mut data = self.0.data.write();
            std::mem::replace(&mut data.behaviour_expose, text.clone()) != text
        };
        if changed {
            self.fire_changed("BehaviourExpose");
        }
    }

    pub fn deny_external_editing(&self) -> bool {
        self.0.data.read().deny_external_editing
    }

    pub fn set_deny_external_editing(&self, deny: bool) {
        let changed = {
            let mut data = self.0.data.write();
            std::mem::replace(&mut data.deny_external_editing, deny) != deny
        };
        if changed {
            self.fire_changed("DenyExternalEditing");
        }
    }

    pub fn restore_behaviour(&self, behaviour: Option<&Instance>) {
        let (expose, deny) = {
            let data = self.0.data.read();
            (data.behaviour_expose.clone(), data.deny_external_editing)
        };
        self.set_behaviour(behaviour);
        let mut data = self.0.data.write();
        data.behaviour_expose = expose;
        data.deny_external_editing = deny;
    }

    pub fn awake(&self) -> bool {
        self.0.data.read().awake
    }

    pub fn set_awake(&self, awake: bool) {
        let changed = {
            let mut data = self.0.data.write();
            std::mem::replace(&mut data.awake, awake) != awake
        };
        if changed {
            crate::scripting::behaviour::touched(self);
            self.fire_changed("Awake");
        }
    }

    pub fn tags(&self) -> Vec<String> {
        self.0.data.read().tags.clone()
    }

    pub fn has_tag(&self, tag: &str) -> bool {
        self.0.data.read().tags.iter().any(|existing| existing == tag)
    }

    pub fn has_any_tag(&self) -> bool {
        !self.0.data.read().tags.is_empty()
    }

    pub fn add_tag(&self, tag: &str) -> Result<bool, InstanceError> {
        collection::validate_tag(tag)?;
        let added = {
            let mut data = self.0.data.write();
            if data.tags.iter().any(|existing| existing == tag) {
                false
            } else {
                data.tags.push(tag.to_string());
                true
            }
        };
        if added {
            collection::tagged(self, tag, true);
        }
        Ok(added)
    }

    pub fn remove_tag(&self, tag: &str) -> bool {
        let removed = {
            let mut data = self.0.data.write();
            let before = data.tags.len();
            data.tags.retain(|existing| existing != tag);
            data.tags.len() != before
        };
        if removed {
            collection::tagged(self, tag, false);
        }
        removed
    }

    pub fn attribute_changed_signal(&self, name: &str) -> GameBindableInput {
        self.0.signals.attribute(name)
    }

    pub fn ptr_id(&self) -> usize {
        Arc::as_ptr(&self.0) as usize
    }

    pub fn downgrade(&self) -> WeakInstance {
        WeakInstance(Arc::downgrade(&self.0))
    }

    pub fn class(&self) -> &'static ClassDescriptor {
        self.0.class
    }

    pub fn class_name(&self) -> &'static str {
        self.0.class.name
    }

    pub fn is_a(&self, class_name: &str) -> bool {
        self.0.class.is_a(class_name)
    }

    pub fn is_service(&self) -> bool {
        self.0.class.is_service()
    }

    pub fn is_data_model(&self) -> bool {
        std::ptr::eq(self.0.class, &classes::DATA_MODEL)
    }

    pub fn uuid(&self) -> Uuid {
        self.0.uuid
    }

    pub fn signals(&self) -> &InstanceSignals {
        &self.0.signals
    }

    pub fn name(&self) -> String {
        self.0.data.read().name.clone()
    }

    pub fn set_name(&self, name: impl Into<String>) -> Result<(), InstanceError> {
        self.set_property("Name", Variant::String(name.into()))
    }

    pub(crate) fn set_name_raw(&self, name: String) {
        self.0.data.write().name = name;
    }

    pub fn archivable(&self) -> bool {
        self.0.data.read().archivable
    }

    pub fn set_archivable(&self, archivable: bool) -> Result<(), InstanceError> {
        self.set_property("Archivable", Variant::Bool(archivable))
    }

    pub(crate) fn set_archivable_raw(&self, archivable: bool) {
        self.0.data.write().archivable = archivable;
    }

    pub fn is_destroyed(&self) -> bool {
        self.0.data.read().destroyed
    }

    pub fn parent(&self) -> Option<Instance> {
        self.0.data.read().parent.as_ref().and_then(WeakInstance::upgrade)
    }

    pub fn children(&self) -> Vec<Instance> {
        self.0.data.read().children.clone()
    }

    pub fn descendants(&self) -> Vec<Instance> {
        let mut result = Vec::new();
        let mut stack: Vec<Instance> = self.children().into_iter().rev().collect();
        while let Some(next) = stack.pop() {
            stack.extend(next.children().into_iter().rev());
            result.push(next);
        }
        result
    }

    pub fn ancestors(&self) -> impl Iterator<Item = Instance> {
        std::iter::successors(self.parent(), Instance::parent)
    }

    pub fn is_descendant_of(&self, other: &Instance) -> bool {
        self.ancestors().any(|ancestor| &ancestor == other)
    }

    pub fn is_ancestor_of(&self, other: &Instance) -> bool {
        other.is_descendant_of(self)
    }

    pub fn root(&self) -> Instance {
        self.ancestors().last().unwrap_or_else(|| self.clone())
    }

    pub fn full_name(&self) -> String {
        let mut names = vec![self.name()];
        for ancestor in self.ancestors() {
            if ancestor.is_data_model() {
                break;
            }
            names.push(ancestor.name());
        }
        names.reverse();
        names.join(".")
    }

    pub fn find_first_child(&self, name: &str, recursive: bool) -> Option<Instance> {
        if recursive {
            self.descendants().into_iter().find(|child| child.name() == name)
        } else {
            self.children().into_iter().find(|child| child.name() == name)
        }
    }

    pub fn find_first_child_of_class(&self, class_name: &str) -> Option<Instance> {
        self.children().into_iter().find(|child| child.class_name() == class_name)
    }

    pub fn find_first_child_which_is_a(&self, class_name: &str, recursive: bool) -> Option<Instance> {
        let candidates = if recursive { self.descendants() } else { self.children() };
        candidates.into_iter().find(|child| child.is_a(class_name))
    }

    pub fn find_first_ancestor(&self, name: &str) -> Option<Instance> {
        self.ancestors().find(|ancestor| ancestor.name() == name)
    }

    pub fn find_first_ancestor_of_class(&self, class_name: &str) -> Option<Instance> {
        self.ancestors().find(|ancestor| ancestor.class_name() == class_name)
    }

    pub fn find_first_ancestor_which_is_a(&self, class_name: &str) -> Option<Instance> {
        self.ancestors().find(|ancestor| ancestor.is_a(class_name))
    }

    pub fn resolve_child(&self, name: &str) -> Option<Instance> {
        self.find_first_child(name, false)
            .or_else(|| self.class().child_resolver().and_then(|resolver| resolver(self, name)))
    }

    pub fn set_parent(&self, parent: Option<&Instance>) -> Result<(), InstanceError> {
        if self.is_service() || self.is_data_model() {
            return Err(InstanceError::ParentLocked(format!(
                "The Parent property of {} is locked",
                self.full_name()
            )));
        }
        self.reparent(parent, false)
    }

    pub fn reparent_detached(&self) {
        let _ = self.reparent(None, true);
    }

    pub(crate) fn attach_unchecked(&self, parent: &Instance) {
        let _ = self.reparent(Some(parent), true);
    }

    fn reparent(&self, parent: Option<&Instance>, force: bool) -> Result<(), InstanceError> {
        let old_parent = {
            let _guard = STRUCTURE_LOCK.lock();
            if !force && self.is_destroyed() {
                return Err(InstanceError::ParentLocked(format!(
                    "The Parent property of {} is locked, current parent: NULL",
                    self.full_name()
                )));
            }
            if let Some(parent) = parent {
                if parent == self || parent.is_descendant_of(self) {
                    return Err(InstanceError::CircularParent(format!(
                        "Attempt to set parent of {} to {} would result in circular reference",
                        self.full_name(),
                        parent.full_name()
                    )));
                }
                if !force && parent.is_destroyed() {
                    return Err(InstanceError::ParentLocked(format!(
                        "Cannot parent {} to destroyed instance {}",
                        self.full_name(),
                        parent.full_name()
                    )));
                }
                if !force && parent.class().meta.leaf {
                    return Err(InstanceError::ParentLocked(format!("{} cannot have children", parent.class_name())));
                }
            }
            let old_parent = self.parent();
            if old_parent.as_ref() == parent {
                return Ok(());
            }
            if let Some(old) = &old_parent {
                old.0.data.write().children.retain(|child| child != self);
            }
            if let Some(parent) = parent {
                parent.0.data.write().children.push(self.clone());
            }
            self.0.data.write().parent = parent.map(Instance::downgrade);
            old_parent
        };
        if collection::any_tagged() {
            collection::moved(self, old_parent.as_ref().map(Instance::root), parent.map(Instance::root));
        }
        if crate::scripting::behaviour::any_used() {
            crate::scripting::behaviour::touched(self);
        }
        let payload = || vec![Variant::Instance(Some(self.clone()))];
        if let Some(old) = old_parent {
            old.signals().child_removed.fire(payload());
        }
        if let Some(parent) = parent {
            parent.signals().child_added.fire(payload());
        }
        self.fire_changed("Parent");
        Ok(())
    }

    pub fn destroy(&self) -> Result<(), InstanceError> {
        if self.is_service() || self.is_data_model() {
            return Err(InstanceError::CannotDestroy(format!("Cannot destroy {}", self.full_name())));
        }
        self.destroy_internal();
        Ok(())
    }

    fn destroy_internal(&self) {
        {
            let mut data = self.0.data.write();
            if data.destroyed {
                return;
            }
            data.destroyed = true;
        }
        self.signals().destroying.fire(vec![]);
        for child in self.children() {
            child.destroy_internal();
        }
        let _ = self.reparent(None, true);
        release_runtime_state(self);
        self.signals().disconnect_all();
    }

    pub fn clear_all_children(&self) {
        for child in self.children() {
            if !child.is_service() {
                child.destroy_internal();
            }
        }
    }

    pub fn clone_instance(&self) -> Result<Instance, InstanceError> {
        if self.is_service() || self.is_data_model() {
            return Err(InstanceError::CannotClone(format!("Cannot clone {}", self.full_name())));
        }
        Ok(self.deep_clone())
    }

    pub fn deep_clone(&self) -> Instance {
        let mut clones = HashMap::new();
        let root = self.clone_recursive(&mut clones);
        for copy in clones.values() {
            for property in copy.class().all_properties() {
                let (PropertyKind::Instance(_), Some(set)) = (property.kind, property.set) else {
                    continue;
                };
                if let Variant::Instance(Some(target)) = (property.get)(copy)
                    && let Some(mapped) = clones.get(&target.ptr_id())
                {
                    let _ = set(copy, Variant::Instance(Some(mapped.clone())));
                }
            }
        }
        root
    }

    fn clone_recursive(&self, clones: &mut HashMap<usize, Instance>) -> Instance {
        let (name, archivable, state, children, attributes, tags, behaviour, awake, behaviour_expose, deny_external_editing) = {
            let data = self.0.data.read();
            (data.name.clone(), data.archivable, data.state.clone_state(), data.children.clone(), data.attributes.clone(), data.tags.clone(), data.behaviour.clone(), data.awake, data.behaviour_expose.clone(), data.deny_external_editing)
        };
        let copy = Self::from_parts(self.class(), Uuid::new_v4(), name, archivable, state);
        {
            let mut data = copy.0.data.write();
            data.attributes = attributes;
            data.tags = tags;
            data.behaviour = behaviour;
            data.awake = awake;
            data.behaviour_expose = behaviour_expose;
            data.deny_external_editing = deny_external_editing;
        }
        clones.insert(self.ptr_id(), copy.clone());
        let copied_children: Vec<Instance> = children.iter().map(|child| child.clone_recursive(clones)).collect();
        {
            let mut data = copy.0.data.write();
            data.children = copied_children.clone();
        }
        for child in copied_children {
            child.0.data.write().parent = Some(copy.downgrade());
        }
        copy
    }

    pub fn is_identity_locked(&self) -> bool {
        self.is_service() || self.is_data_model()
    }

    pub fn is_property_writable(&self, property: &PropertyDescriptor) -> bool {
        property.is_writable() && !(self.is_identity_locked() && matches!(property.name, "Name" | "Archivable" | "Parent"))
    }

    pub fn get_property(&self, name: &str) -> Result<Variant, InstanceError> {
        let property = self.class().find_property(name).ok_or_else(|| InstanceError::UnknownMember {
            class: self.class_name(),
            member: name.to_string(),
        })?;
        Ok((property.get)(self))
    }

    pub fn set_property(&self, name: &str, value: Variant) -> Result<(), InstanceError> {
        let property = self.class().find_property(name).ok_or_else(|| InstanceError::UnknownMember {
            class: self.class_name(),
            member: name.to_string(),
        })?;
        let setter = match (self.is_property_writable(property), property.set) {
            (true, Some(setter)) => setter,
            _ => {
                return Err(InstanceError::ReadOnly { class: self.class_name(), property: property.name });
            }
        };
        let value = value.coerce(property.kind).map_err(|message| {
            InstanceError::InvalidValue(format!("Unable to assign property {}. {message}", property.name))
        })?;
        self.apply_checked(property, setter, value)
    }

    pub(crate) fn apply_coerced(&self, property: &'static PropertyDescriptor, value: Variant) -> Result<(), InstanceError> {
        let Some(setter) = property.set else {
            return Err(InstanceError::ReadOnly { class: self.class_name(), property: property.name });
        };
        self.apply_checked(property, setter, value)
    }

    fn apply_checked(&self, property: &'static PropertyDescriptor, setter: fn(&Instance, Variant) -> Result<(), InstanceError>, value: Variant) -> Result<(), InstanceError> {
        setter(self, value)?;
        if property.name == "Name"
            && let Some(parent) = self.parent()
        {
            parent.signals().child_renamed.fire(vec![Variant::Instance(Some(self.clone()))]);
        }
        if property.name != "Parent" {
            self.fire_changed(property.name);
        }
        Ok(())
    }

    fn fire_changed(&self, property: &str) {
        if self.signals().changed.has_bindings() {
            self.signals().changed.fire(vec![Variant::String(property.to_string())]);
        }
        if let Some(signal) = self.signals().property_signal(property) {
            signal.fire(Vec::new());
        }
    }

    pub fn cast<T: ClassHandle>(&self) -> Option<T> {
        T::cast(self)
    }

    pub fn update_state<T: TrackedState, R>(&self, update: impl FnOnce(&mut T) -> R) -> Option<R> {
        let track = self.signals().wants_changes();
        let (result, changed) = {
            let mut data = self.0.data.write();
            let state = data.state.as_any_mut().downcast_mut::<T>()?;
            if track {
                let before = state.clone();
                let result = update(state);
                let changed = T::changed_properties(&before, state);
                (result, changed)
            } else {
                (update(state), Vec::new())
            }
        };
        for property in changed {
            self.fire_changed(property);
        }
        Some(result)
    }

    pub fn set_properties<'a>(&self, values: impl IntoIterator<Item = (&'a str, Variant)>) -> Result<(), InstanceError> {
        for (name, value) in values {
            self.set_property(name, value)?;
        }
        Ok(())
    }

    pub fn with_state<T: 'static, R>(&self, read: impl FnOnce(&T) -> R) -> Option<R> {
        let data = self.0.data.read();
        data.state.as_any().downcast_ref::<T>().map(read)
    }

    pub fn with_state_mut<T: 'static, R>(&self, write: impl FnOnce(&mut T) -> R) -> Option<R> {
        let mut data = self.0.data.write();
        data.state.as_any_mut().downcast_mut::<T>().map(write)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::datatypes::{CFrame, Vector3};
    use crate::enums::{CameraType, ShadeEnum};

    #[test]
    fn inheritance_and_properties() {
        let camera = Instance::new("Camera").unwrap();
        assert!(camera.is_a("Camera"));
        assert!(camera.is_a("BaseInstance"));
        assert!(!camera.is_a("Folder"));
        assert_eq!(camera.name(), "Camera");
        camera.set_property("CameraType", Variant::String("Scriptable".into())).unwrap();
        assert_eq!(camera.get_property("CameraType").unwrap(), Variant::Enum(CameraType::Scriptable.to_item()));
        camera.set_property("Position", Variant::Vector3(Vector3::new(1.0, 2.0, 3.0))).unwrap();
        let typed = camera.cast::<Camera>().unwrap();
        assert_eq!(typed.position(), Vector3::new(1.0, 2.0, 3.0));
        assert!(camera.cast::<Folder>().is_none());
        assert!(matches!(camera.set_property("UUID", Variant::Nil), Err(InstanceError::ReadOnly { .. })));
        assert!(Instance::new("Workspace").is_err());
        assert!(Instance::new("BaseInstance").is_err());
    }

    #[test]
    fn parent_property_moves_between_services() {
        let game = DataModel::new(None);
        let folder = Folder::new();
        let rendered = game.rendered_storage().unwrap();
        folder.set_property("Parent", Variant::Instance(Some(rendered.instance().clone()))).unwrap();
        assert_eq!(folder.parent().as_ref(), Some(rendered.instance()));
        assert_eq!(folder.full_name(), "RenderedStorage.Folder");
        let workspace = game.workspace().unwrap();
        assert!(workspace.set_parent(Some(folder.instance())).is_err());
        assert!(folder.set_property("Parent", Variant::Instance(Some(folder.instance().clone()))).is_err());
    }

    #[test]
    fn parenting_and_destroy() {
        let root = Instance::new("Folder").unwrap();
        let child = Instance::new("Folder").unwrap();
        child.set_name("Child").unwrap();
        child.set_parent(Some(&root)).unwrap();
        assert_eq!(root.find_first_child("Child", false), Some(child.clone()));
        assert!(root.set_parent(Some(&child)).is_err());
        child.destroy().unwrap();
        assert!(root.children().is_empty());
        assert!(child.set_parent(Some(&root)).is_err());
    }

    #[test]
    fn clone_remaps_references() {
        let game = DataModel::new(None);
        let copy = game.deep_clone().cast::<DataModel>().unwrap();
        let camera = copy.current_camera().unwrap();
        assert!(camera.is_descendant_of(&copy));
        assert_ne!(camera.uuid(), game.current_camera().unwrap().uuid());
    }

    #[test]
    fn typed_bulk_update_fires_changed_once_per_property() {
        let camera = Camera::new();
        let fired = std::sync::Arc::new(Mutex::new(Vec::new()));
        let sink = fired.clone();
        camera.signals().changed.bind_native(None, move |args: &[Variant]| {
            sink.lock().push(args[0].display());
        });
        camera.update(|state| {
            state.cframe = CFrame::from_position(1.0, 2.0, 3.0);
            state.field_of_view = 90.0;
            state.field_of_view = 80.0;
        });
        assert_eq!(camera.field_of_view(), 80.0);
        assert_eq!(camera.get_property("FieldOfView").unwrap(), Variant::Number(80.0));
        assert_eq!(*fired.lock(), ["CFrame", "Position", "FieldOfView"]);
        camera.set_camera_type(CameraType::Scriptable);
        assert_eq!(camera.get_property("CameraType").unwrap().display(), "Enum.CameraType.Scriptable");
    }
}
