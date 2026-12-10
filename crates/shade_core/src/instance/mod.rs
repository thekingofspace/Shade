pub mod animation;
pub mod changes;
mod class;
pub mod classes;
pub mod game;
pub mod gui;
mod handles;
pub mod lighting;
pub mod light_effects;
pub mod medium;
pub mod nanite;
pub mod overlap;
pub mod post_volume;
pub mod voxel;
pub mod physics_object;
pub mod editable;
pub mod parts;
pub mod plugin;
pub mod sar;
pub mod sound;
pub mod collection;
pub mod collision;
pub mod structure;
pub mod walks;
pub mod detector;
pub mod shadable;
pub mod sky;
pub mod texture;
pub mod trail;
mod props;
mod variant;

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::fmt;
use std::hash::{Hash, Hasher};
use std::sync::{Arc, Weak};

use parking_lot::{Mutex, RwLock};
use uuid::Uuid;

pub use class::{
    ChildResolver, ClassDescriptor, ClassExt, ClassMeta, ClassRegistry, ClassState, CustomReach, InstanceModel, MethodTable,
    PropertyDescriptor, ServiceScope, any_live, class_registry, creatable_classes, is_builtin_class, live_count, register_classes, service_classes, set_custom_classes,
};
pub use handles::{
    BaseScript, Camera, ClassHandle, DataModel, FileAsset, FileDirectory, FileStorage, Folder, GameModuleService,
    GameScriptService, GameStorage,
    GameUI, LightingService, ModuleScript, NetworkingService, RenderedStorage, Script, ServerScript, ServerScriptService,
    ServiceInstance, Skybox, SoundService, SpawnableScript, Workspace,
};
pub use animation::{Animation, Animator, Bone};
pub use lighting::{Atmosphere, Clouds, Highlight, Light, LightManager, PartLight, PointLight, PostProcessing, SpotLight, SurfaceLight, TimeOfDay};
pub use parts::{BasePart, Material, MeshPart, Model, Part, Union, Weld};
pub use sound::{Sound, SoundEmitter, SoundOutput, WiredSound, Wire};
pub use shadable::Shadable;
pub use sky::{SkyImage, VolumetricClouds};
pub use nanite::NaniteGroup;
pub use post_volume::{PostEffect, PostProcessingVolume};
pub use texture::Texture;
pub use sar::{AssetReference, SarFolder};
pub use trail::Trail;
pub use variant::{AssetFilter, PropertyKind, SerializedValue, Variant};

use crate::signal::GameBindableInput;

static STRUCTURE_LOCK: Mutex<()> = Mutex::new(());
static LIVE_INSTANCES: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

pub fn live_instances() -> usize {
    LIVE_INSTANCES.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn live_instances_by_class() -> Vec<(&'static str, usize)> {
    let mut counts: Vec<(&'static str, usize)> = class_registry().all().iter().filter(|class| class.meta.live() > 0).map(|class| (class.name, class.meta.live())).collect();
    counts.sort_unstable();
    counts
}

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
    Service(String),
    Internal(String),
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
            Self::Service(name) => write!(f, "{name} is a service; get it with game:GetService(\"{name}\") instead of creating one"),
            Self::Internal(name) => write!(f, "{name} can only be created by class code"),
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
    if crate::video::is_video(instance) {
        crate::video::release(instance);
    }
    if instance.is_a("BasePart") {
        crate::physics::release_touch_signals(instance);
    }
    if instance.class_name() == "InputSinkDetector" {
        crate::detector::release(instance);
    }
    if instance.class_name() == "EditableMesh" {
        crate::editable::mesh::release(instance);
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
    property_signals: std::sync::atomic::AtomicBool,
    attribute_signals: std::sync::atomic::AtomicBool,
    changed_bound: std::sync::atomic::AtomicBool,
}

impl InstanceSignals {
    pub const NAMES: [&'static str; 5] = ["Destroying", "ChildAdded", "ChildRemoved", "Changed", "AttributeChanged"];

    fn new(owner: std::sync::Weak<InstanceInner>) -> Self {
        Self {
            destroying: GameBindableInput::new("Destroying"),
            child_added: GameBindableInput::new("ChildAdded"),
            child_removed: GameBindableInput::new("ChildRemoved"),
            changed: GameBindableInput::watched("Changed", owner),
            child_renamed: GameBindableInput::new("ChildRenamed"),
            attribute_changed: GameBindableInput::new("AttributeChanged"),
            attributes: Mutex::new(HashMap::new()),
            properties: Mutex::new(HashMap::new()),
            custom: Mutex::new(HashMap::new()),
            property_signals: std::sync::atomic::AtomicBool::new(false),
            attribute_signals: std::sync::atomic::AtomicBool::new(false),
            changed_bound: std::sync::atomic::AtomicBool::new(false),
        }
    }

    fn has_changed_bindings(&self) -> bool {
        self.changed_bound.load(std::sync::atomic::Ordering::Acquire) && self.changed.has_bindings()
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
        let mut properties = self.properties.lock();
        self.property_signals.store(true, std::sync::atomic::Ordering::Release);
        properties.entry(name.to_string()).or_insert_with(|| GameBindableInput::new("PropertyChangedSignal")).clone()
    }

    fn property_signal(&self, name: &str) -> Option<GameBindableInput> {
        if !self.property_signals.load(std::sync::atomic::Ordering::Acquire) {
            return None;
        }
        self.properties.lock().get(name).filter(|signal| signal.has_bindings()).cloned()
    }

    fn wants_changes(&self) -> bool {
        self.has_changed_bindings() || (self.property_signals.load(std::sync::atomic::Ordering::Acquire) && self.properties.lock().values().any(GameBindableInput::has_bindings))
    }

    pub fn named(&self, name: &str) -> GameBindableInput {
        self.custom.lock().entry(name.to_string()).or_insert_with(|| GameBindableInput::new("ScriptSignal")).clone()
    }

    pub fn event(&self, name: &'static str) -> GameBindableInput {
        self.custom.lock().entry(name.to_string()).or_insert_with(|| GameBindableInput::new(name)).clone()
    }

    pub fn class_hook(&self) -> GameBindableInput {
        self.custom.lock().entry(CLASS_HOOK.to_string()).or_insert_with(|| GameBindableInput::new("ClassHook")).clone()
    }

    fn bound_class_hook(&self) -> Option<GameBindableInput> {
        self.custom.lock().get(CLASS_HOOK).filter(|signal| signal.has_bindings()).cloned()
    }

    pub fn existing(&self, name: &str) -> Option<GameBindableInput> {
        self.custom.lock().get(name).cloned()
    }

    pub fn attribute(&self, name: &str) -> GameBindableInput {
        let mut attributes = self.attributes.lock();
        self.attribute_signals.store(true, std::sync::atomic::Ordering::Release);
        attributes.entry(name.to_string()).or_insert_with(|| GameBindableInput::new("AttributeChangedSignal")).clone()
    }

    fn attribute_signal(&self, name: &str) -> Option<GameBindableInput> {
        if !self.attribute_signals.load(std::sync::atomic::Ordering::Acquire) {
            return None;
        }
        self.attributes.lock().get(name).cloned()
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

const CLASS_HOOK: &str = "\u{1}ClassHook";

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
    children: VecDeque<Instance>,
    destroyed: bool,
    state: Box<dyn ClassState>,
    attributes: BTreeMap<String, Variant>,
    tags: Vec<String>,
    behaviour: Option<WeakInstance>,
    awake: bool,
    behaviour_expose: String,
    deny_external_editing: bool,
}

static STRUCTURE_REVISION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);


pub fn uuid_seed(uuid: Uuid) -> u32 {
    let value = uuid.as_u128();
    let mut mixed = (value as u64) ^ ((value >> 64) as u64).rotate_left(29);
    mixed ^= mixed >> 33;
    mixed = mixed.wrapping_mul(0xff51_afd7_ed55_8ccd);
    mixed ^= mixed >> 33;
    mixed = mixed.wrapping_mul(0xc4ce_b9fe_1a85_ec53);
    mixed ^= mixed >> 33;
    (mixed ^ (mixed >> 32)) as u32
}

static EMPTY_LIST: std::sync::LazyLock<std::sync::Arc<Vec<Instance>>> = std::sync::LazyLock::new(|| std::sync::Arc::new(Vec::new()));

pub fn empty_list() -> std::sync::Arc<Vec<Instance>> {
    EMPTY_LIST.clone()
}

pub fn structure_revision() -> u64 {
    STRUCTURE_REVISION.load(std::sync::atomic::Ordering::Acquire)
}

type Extra = Box<dyn std::any::Any + Send + Sync>;

struct InstanceInner {
    class: std::sync::atomic::AtomicPtr<ClassDescriptor>,
    uuid: Uuid,
    seed: u32,
    data: RwLock<InstanceData>,
    signals: InstanceSignals,
    revision: std::sync::atomic::AtomicU64,
    subtree: std::sync::atomic::AtomicU64,
    watch: std::sync::atomic::AtomicU8,
    queued: std::sync::atomic::AtomicU8,
    walked: std::sync::atomic::AtomicBool,
    extras: Mutex<Vec<Extra>>,
}

struct DataWrite<'a> {
    guard: Option<parking_lot::RwLockWriteGuard<'a, InstanceData>>,
    instance: &'a Instance,
}

impl std::ops::Deref for DataWrite<'_> {
    type Target = InstanceData;

    fn deref(&self) -> &InstanceData {
        match &self.guard {
            Some(guard) => guard,
            None => unreachable!(),
        }
    }
}

impl std::ops::DerefMut for DataWrite<'_> {
    fn deref_mut(&mut self) -> &mut InstanceData {
        match &mut self.guard {
            Some(guard) => guard,
            None => unreachable!(),
        }
    }
}

impl Drop for DataWrite<'_> {
    fn drop(&mut self) {
        self.guard.take();
        let inner = &self.instance.0;
        inner.revision.fetch_add(1, std::sync::atomic::Ordering::Release);
        let class = inner.class();
        if class.inherits(&parts::BASE_PART) {
            crate::raycast::part_written(self.instance.ptr_id());
        } else if class.inherits(&parts::MODEL) && (class.inherits(&overlap::LAYER_INSTANCE) || class.inherits(&overlap::OVERLAP_BOX)) {
            crate::overlap_box::written();
        }
        let watch = inner.watch.load(std::sync::atomic::Ordering::Acquire);
        if watch != 0 {
            changes::notify(self.instance, watch);
        }
    }
}

impl crate::signal::BindWatcher for InstanceInner {
    fn bound(&self) {
        self.signals.changed_bound.store(true, std::sync::atomic::Ordering::Release);
    }
}

impl InstanceInner {
    fn class(&self) -> &'static ClassDescriptor {
        unsafe { &*self.class.load(std::sync::atomic::Ordering::Acquire) }
    }
}

impl Drop for InstanceInner {
    fn drop(&mut self) {
        LIVE_INSTANCES.fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
        self.class().meta.count_live(false);
    }
}

fn remove_child(children: &mut VecDeque<Instance>, child: &Instance) {
    let count = children.len();
    for offset in 0..count.div_ceil(2) {
        if children[offset] == *child {
            children.remove(offset);
            break;
        }
        let back = count - 1 - offset;
        if children[back] == *child {
            children.remove(back);
            break;
        }
    }
    if children.capacity() > 64 && children.len() * 4 < children.capacity() {
        children.shrink_to(children.len() * 2);
    }
}

fn merged_order(current: &[Instance], order: &[Instance]) -> Vec<Instance> {
    let present: std::collections::HashSet<usize> = current.iter().map(Instance::ptr_id).collect();
    let mut listed: Vec<&Instance> = Vec::with_capacity(order.len());
    let mut chosen = std::collections::HashSet::new();
    for child in order {
        if present.contains(&child.ptr_id()) && chosen.insert(child.ptr_id()) {
            listed.push(child);
        }
    }
    let mut leading = Vec::new();
    let mut following: HashMap<usize, Vec<Instance>> = HashMap::new();
    let mut anchor = None;
    for child in current {
        if chosen.contains(&child.ptr_id()) {
            anchor = Some(child.ptr_id());
        } else {
            match anchor {
                Some(anchor) => following.entry(anchor).or_default().push(child.clone()),
                None => leading.push(child.clone()),
            }
        }
    }
    let mut result = leading;
    for child in listed {
        result.push(child.clone());
        result.extend(following.remove(&child.ptr_id()).unwrap_or_default());
    }
    result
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

    pub fn is_alive(&self) -> bool {
        self.0.strong_count() > 0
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
        if class.meta.custom.is_some() && class.is_service() {
            return Err(InstanceError::Service(class_name.to_string()));
        }
        if class.meta.custom.is_some_and(|shape| shape.internal) {
            return Err(InstanceError::Internal(class_name.to_string()));
        }
        if !class.creatable() {
            return Err(InstanceError::NotCreatable(class_name.to_string()));
        }
        let instance = Self::new_of(class);
        if overlap::is_overlap_box(&instance) {
            overlap::create_starter_layers(&instance);
        }
        Ok(instance)
    }

    pub fn new_of(class: &'static ClassDescriptor) -> Instance {
        Self::with_uuid(class, Uuid::new_v4())
    }

    pub fn with_uuid(class: &'static ClassDescriptor, uuid: Uuid) -> Instance {
        Self::from_parts(class, uuid, uuid_seed(uuid), class.name.to_string(), true, (class.new_state)())
    }

    fn from_parts(
        class: &'static ClassDescriptor,
        uuid: Uuid,
        seed: u32,
        name: String,
        archivable: bool,
        state: Box<dyn ClassState>,
    ) -> Instance {
        LIVE_INSTANCES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        class.meta.count_live(true);
        let instance = Instance(Arc::new_cyclic(|owner| InstanceInner {
            class: std::sync::atomic::AtomicPtr::new(std::ptr::from_ref(class).cast_mut()),
            uuid,
            seed,
            data: RwLock::new(InstanceData {
                name,
                archivable,
                parent: None,
                children: VecDeque::new(),
                destroyed: false,
                state,
                attributes: BTreeMap::new(),
                tags: Vec::new(),
                behaviour: None,
                awake: true,
                behaviour_expose: String::new(),
                deny_external_editing: true,
            }),
            signals: InstanceSignals::new(owner.clone()),
            revision: std::sync::atomic::AtomicU64::new(0),
            subtree: std::sync::atomic::AtomicU64::new(0),
            watch: std::sync::atomic::AtomicU8::new(0),
            queued: std::sync::atomic::AtomicU8::new(0),
            walked: std::sync::atomic::AtomicBool::new(false),
            extras: Mutex::new(Vec::new()),
        }));
        if class.meta.custom.is_some() {
            crate::custom::track(&instance);
        }
        if class.inherits(&parts::MODEL) && (class.inherits(&overlap::OVERLAP_BOX) || class.inherits(&overlap::LAYER_INSTANCE)) {
            crate::overlap_box::track(&instance);
        }
        instance
    }

    pub(crate) fn retarget_class(&self, class: &'static ClassDescriptor) {
        let previous = self.0.class.swap(std::ptr::from_ref(class).cast_mut(), std::sync::atomic::Ordering::AcqRel);
        if !std::ptr::eq(previous, class) {
            unsafe { &*previous }.meta.count_live(false);
            class.meta.count_live(true);
            self.0.revision.fetch_add(1, std::sync::atomic::Ordering::Release);
        }
    }

    pub fn with_extra<T: Default + Send + Sync + 'static, R>(&self, action: impl FnOnce(&mut T) -> R) -> R {
        let mut extras = self.0.extras.lock();
        let index = match extras.iter().position(|extra| extra.is::<T>()) {
            Some(index) => index,
            None => {
                extras.push(Box::<T>::default());
                extras.len() - 1
            }
        };
        let extra = extras[index].downcast_mut::<T>().expect("extras are stored by type");
        action(extra)
    }

    pub fn existing_extra<T: 'static, R>(&self, action: impl FnOnce(&mut T) -> R) -> Option<R> {
        let mut extras = self.0.extras.lock();
        extras.iter_mut().find_map(|extra| extra.downcast_mut::<T>()).map(action)
    }

    pub fn take_extra<T: 'static>(&self) -> Option<T> {
        let mut extras = self.0.extras.lock();
        let index = extras.iter().position(|extra| extra.is::<T>())?;
        extras.swap_remove(index).downcast::<T>().ok().map(|extra| *extra)
    }

    pub fn strong_count(&self) -> usize {
        Arc::strong_count(&self.0)
    }

    pub fn subtree_size(&self, limit: usize) -> usize {
        let mut count = 1;
        let mut stack = vec![self.clone()];
        while let Some(next) = stack.pop() {
            let children = next.0.data.read().children.iter().cloned().collect::<Vec<_>>();
            for child in children {
                count += 1;
                if count >= limit {
                    return count;
                }
                stack.push(child);
            }
        }
        count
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
            let mut data = self.data_mut();
            match value {
                Variant::Nil => data.attributes.remove(name).is_some(),
                value => match data.attributes.get_mut(name) {
                    Some(existing) => *existing != value && {
                        *existing = value;
                        true
                    },
                    None => {
                        data.attributes.insert(name.to_string(), value);
                        true
                    }
                },
            }
        };
        if changed {
            if self.0.signals.attribute_changed.has_bindings() {
                self.0.signals.attribute_changed.fire(vec![Variant::String(name.to_string())]);
            }
            let named = self.0.signals.attribute_signal(name);
            if let Some(signal) = named {
                signal.fire(Vec::new());
            }
            if let Some(hook) = self.class_hook() {
                self.fire_hook(&hook, "AttributeChanged", vec![Variant::String(name.to_string()), self.attribute(name).unwrap_or(Variant::Nil)]);
            }
        }
        Ok(())
    }

    pub fn behaviour(&self) -> Option<Instance> {
        self.0.data.read().behaviour.as_ref().and_then(WeakInstance::upgrade).filter(|script| !script.is_destroyed())
    }

    pub fn set_behaviour(&self, behaviour: Option<&Instance>) {
        let changed = {
            let mut data = self.data_mut();
            let current = data.behaviour.as_ref().and_then(WeakInstance::upgrade);
            if current.as_ref() == behaviour {
                false
            } else {
                data.behaviour = behaviour.map(Instance::downgrade);
                data.behaviour_expose.clear();
                data.deny_external_editing = true;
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
            let mut data = self.data_mut();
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
            let mut data = self.data_mut();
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
        let mut data = self.data_mut();
        data.behaviour_expose = expose;
        data.deny_external_editing = deny;
    }

    pub fn awake(&self) -> bool {
        self.0.data.read().awake
    }

    pub fn set_awake(&self, awake: bool) {
        let changed = {
            let mut data = self.data_mut();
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
            let mut data = self.data_mut();
            if data.tags.iter().any(|existing| existing == tag) {
                false
            } else {
                data.tags.push(tag.to_string());
                true
            }
        };
        if added {
            collection::tagged(self, tag, true);
            if let Some(hook) = self.class_hook() {
                self.fire_hook(&hook, "TagAdded", vec![Variant::String(tag.to_string())]);
            }
        }
        Ok(added)
    }

    pub fn remove_tag(&self, tag: &str) -> bool {
        let removed = {
            let mut data = self.data_mut();
            let before = data.tags.len();
            data.tags.retain(|existing| existing != tag);
            data.tags.len() != before
        };
        if removed {
            collection::tagged(self, tag, false);
            if let Some(hook) = self.class_hook() {
                self.fire_hook(&hook, "TagRemoved", vec![Variant::String(tag.to_string())]);
            }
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
        self.0.class()
    }

    pub fn class_name(&self) -> &'static str {
        self.0.class().name
    }

    pub fn is_a(&self, class_name: &str) -> bool {
        let class = self.0.class();
        class.is_a(class_name) || class.meta.custom.is_some_and(|shape| shape.traits.contains(&class_name))
    }

    pub fn implements(&self, trait_name: &str) -> bool {
        self.0.class().meta.custom.is_some_and(|shape| shape.traits.contains(&trait_name))
    }

    pub fn is_service(&self) -> bool {
        self.0.class().is_service()
    }

    pub fn is_data_model(&self) -> bool {
        std::ptr::eq(self.0.class(), &classes::DATA_MODEL)
    }

    pub fn uuid(&self) -> Uuid {
        self.0.uuid
    }

    pub fn seed(&self) -> u32 {
        self.0.seed
    }

    fn data_mut(&self) -> DataWrite<'_> {
        DataWrite { guard: Some(self.0.data.write()), instance: self }
    }

    pub fn revision(&self) -> u64 {
        self.0.revision.load(std::sync::atomic::Ordering::Acquire)
    }

    pub fn subtree_revision(&self) -> u64 {
        self.0.subtree.load(std::sync::atomic::Ordering::Acquire)
    }

    fn bump_subtree(&self) {
        let mut node = Some(self.clone());
        while let Some(current) = node {
            current.0.subtree.fetch_add(1, std::sync::atomic::Ordering::Release);
            node = current.parent();
        }
    }

    pub fn children_revision(&self) -> u64 {
        self.0.data.read().children.iter().fold(0u64, |total, child| total.wrapping_add(child.revision()))
    }

    pub fn with_state_quiet<T: 'static, R>(&self, write: impl FnOnce(&mut T) -> R) -> Option<R> {
        let mut data = self.0.data.write();
        data.state.as_any_mut().downcast_mut::<T>().map(write)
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
        self.data_mut().name = name;
    }

    pub fn archivable(&self) -> bool {
        self.0.data.read().archivable
    }

    pub fn set_archivable(&self, archivable: bool) -> Result<(), InstanceError> {
        self.set_property("Archivable", Variant::Bool(archivable))
    }

    pub(crate) fn set_archivable_raw(&self, archivable: bool) {
        self.data_mut().archivable = archivable;
    }

    pub fn is_destroyed(&self) -> bool {
        self.0.data.read().destroyed
    }

    pub fn parent(&self) -> Option<Instance> {
        self.0.data.read().parent.as_ref().and_then(WeakInstance::upgrade)
    }

    pub fn children(&self) -> Vec<Instance> {
        self.0.data.read().children.iter().cloned().collect()
    }

    pub fn child_count(&self) -> usize {
        self.0.data.read().children.len()
    }

    pub fn cached_descendants(&self) -> std::sync::Arc<Vec<Instance>> {
        walks::descendants(self)
    }

    pub fn cached_matching(&self, name: &'static str, filter: fn(&Instance) -> bool) -> std::sync::Arc<Vec<Instance>> {
        walks::matching(self, name, filter)
    }

    pub fn cached_class_matching(&self, name: &'static str, classes: &[&'static str], filter: fn(&Instance) -> bool) -> std::sync::Arc<Vec<Instance>> {
        if !any_live(classes) {
            return empty_list();
        }
        self.cached_matching(name, filter)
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

    fn name_is(&self, name: &str) -> bool {
        self.0.data.read().name == name
    }

    fn find_descendant(&self, matches: impl Fn(&Instance) -> bool) -> Option<Instance> {
        let mut stack: Vec<Instance> = self.children().into_iter().rev().collect();
        while let Some(next) = stack.pop() {
            if matches(&next) {
                return Some(next);
            }
            stack.extend(next.children().into_iter().rev());
        }
        None
    }

    fn find_named_child(&self, name: &str) -> Option<Option<Instance>> {
        let data = self.0.data.read();
        for child in &data.children {
            let named = child.0.data.try_read()?.name == name;
            if named {
                return Some(Some(child.clone()));
            }
        }
        Some(None)
    }

    pub fn find_first_child(&self, name: &str, recursive: bool) -> Option<Instance> {
        if recursive {
            return self.find_descendant(|child| child.name_is(name));
        }
        match self.find_named_child(name) {
            Some(found) => found,
            None => self.children().into_iter().find(|child| child.name_is(name)),
        }
    }

    pub fn find_first_child_of_class(&self, class_name: &str) -> Option<Instance> {
        self.0.data.read().children.iter().find(|child| child.class_name() == class_name).cloned()
    }

    pub fn find_first_child_which_is_a(&self, class_name: &str, recursive: bool) -> Option<Instance> {
        if recursive {
            return self.find_descendant(|child| child.is_a(class_name));
        }
        self.0.data.read().children.iter().find(|child| child.is_a(class_name)).cloned()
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

    pub fn set_parent_at(&self, parent: Option<&Instance>, index: usize) -> Result<(), InstanceError> {
        if self.is_service() || self.is_data_model() {
            return Err(InstanceError::ParentLocked(format!("The Parent property of {} is locked", self.full_name())));
        }
        self.reparent_at(parent, false, Some(index))
    }

    pub fn move_service(&self, parent: Option<&Instance>, index: Option<usize>) -> Result<(), InstanceError> {
        if !self.is_service() {
            return Err(InstanceError::ParentLocked(format!("{} is not a service", self.full_name())));
        }
        if let Some(parent) = parent {
            if !parent.is_data_model() {
                return Err(InstanceError::ParentLocked(format!("{} can only be parented to a DataModel root", self.full_name())));
            }
            if parent.children().iter().any(|child| child != self && child.class_name() == self.class_name()) {
                return Err(InstanceError::ParentLocked(format!("{} already has a {}", parent.name(), self.class_name())));
            }
        }
        self.reparent_at(parent, true, index)
    }

    pub(crate) fn attach_unchecked_at(&self, parent: &Instance, index: Option<usize>) {
        let _ = self.reparent_at(Some(parent), true, index);
    }

    pub fn child_index(&self) -> Option<usize> {
        let parent = self.parent()?;
        let data = parent.0.data.read();
        data.children.iter().position(|child| child == self)
    }

    pub fn reorder_children(&self, order: &[Instance]) -> bool {
        let changed = {
            let _guard = STRUCTURE_LOCK.lock();
            let current: Vec<Instance> = self.0.data.read().children.iter().cloned().collect();
            let wanted = merged_order(&current, order);
            if wanted == current {
                false
            } else {
                self.data_mut().children = wanted.into();
                true
            }
        };
        if changed {
            self.bump_subtree();
            STRUCTURE_REVISION.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
        }
        changed
    }

    pub fn reparent_detached(&self) {
        let _ = self.reparent(None, true);
    }

    pub(crate) fn attach_unchecked(&self, parent: &Instance) {
        let _ = self.reparent(Some(parent), true);
    }

    fn reparent(&self, parent: Option<&Instance>, force: bool) -> Result<(), InstanceError> {
        self.reparent_at(parent, force, None)
    }

    fn reparent_at(&self, parent: Option<&Instance>, force: bool, index: Option<usize>) -> Result<(), InstanceError> {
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
                if !force && crate::custom::rules_active() {
                    crate::custom::check_move(self, parent).map_err(InstanceError::ParentLocked)?;
                }
                if !force {
                    overlap::check_reparent(self, Some(parent))?;
                }
                if !force && self.class().meta.strict_parents && !self.class().accepts_parent(parent) {
                    return Err(InstanceError::ParentLocked(format!(
                        "{} can only be parented to a {}, not {}",
                        self.class_name(),
                        self.class().meta.parents.join(" or "),
                        parent.class_name()
                    )));
                }
            }
            let old_parent = self.parent();
            if old_parent.as_ref() == parent {
                if let (Some(parent), Some(index)) = (parent, index) {
                    let moved = {
                        let mut data = parent.data_mut();
                        let current = data.children.iter().position(|child| child == self);
                        match current {
                            Some(current) if current != index.min(data.children.len() - 1) => {
                                data.children.remove(current);
                                let target = index.min(data.children.len());
                                data.children.insert(target, self.clone());
                                true
                            }
                            _ => false,
                        }
                    };
                    if moved {
                        parent.bump_subtree();
                        STRUCTURE_REVISION.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
                    }
                }
                return Ok(());
            }
            if !force && parent.is_none() {
                overlap::check_reparent(self, None)?;
            }
            if let Some(old) = &old_parent {
                remove_child(&mut old.data_mut().children, self);
            }
            if let Some(parent) = parent {
                let mut data = parent.data_mut();
                match index {
                    Some(index) => {
                        let target = index.min(data.children.len());
                        data.children.insert(target, self.clone());
                    }
                    None => data.children.push_back(self.clone()),
                }
            }
            self.data_mut().parent = parent.map(Instance::downgrade);
            if let Some(old) = &old_parent {
                old.bump_subtree();
            }
            if let Some(parent) = parent {
                parent.bump_subtree();
            }
            STRUCTURE_REVISION.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
            if walks::logging() {
                walks::log(self, old_parent.as_ref(), parent);
            }
            old_parent
        };
        if structure::listening() {
            structure::record(self, old_parent.as_ref(), parent);
        }
        if collection::any_tagged() {
            collection::moved(self, old_parent.as_ref().map(Instance::root), parent.map(Instance::root));
        }
        if crate::scripting::behaviour::any_used() {
            crate::scripting::behaviour::touched(self);
        }
        if parent.is_none() && old_parent.is_some() && !self.is_destroyed() {
            crate::gc::note(self, self.subtree_size(crate::memory::DETACH_COUNT_LIMIT), crate::gc::Reason::Detached);
        }
        let payload = || vec![Variant::Instance(Some(self.clone()))];
        if let Some(old) = &old_parent {
            old.signals().child_removed.fire(payload());
        }
        if let Some(parent) = parent {
            parent.signals().child_added.fire(payload());
        }
        self.fire_changed("Parent");
        if crate::custom::hooks_active() {
            self.fire_move_hooks(old_parent.as_ref(), parent);
        }
        Ok(())
    }

    fn class_hook(&self) -> Option<GameBindableInput> {
        self.class().meta.custom?;
        self.signals().bound_class_hook()
    }

    fn fire_hook(&self, hook: &GameBindableInput, name: &'static str, args: Vec<Variant>) {
        let mut values = Vec::with_capacity(args.len() + 2);
        values.push(Variant::Instance(Some(self.clone())));
        values.push(Variant::String(name.to_string()));
        values.extend(args);
        hook.fire(values);
    }

    fn fire_move_hooks(&self, old_parent: Option<&Instance>, parent: Option<&Instance>) {
        let new_parent = Variant::Instance(parent.cloned());
        if let Some(hook) = self.class_hook() {
            self.fire_hook(&hook, "Changed", vec![Variant::String(String::from("Parent")), new_parent.clone(), Variant::Instance(old_parent.cloned())]);
        }
        if let Some(old) = old_parent
            && let Some(hook) = old.class_hook()
        {
            old.fire_hook(&hook, "ChildRemoved", vec![Variant::Instance(Some(self.clone()))]);
        }
        if let Some(parent) = parent
            && let Some(hook) = parent.class_hook()
        {
            parent.fire_hook(&hook, "ChildAdded", vec![Variant::Instance(Some(self.clone()))]);
        }
        for instance in std::iter::once(self.clone()).chain(self.descendants()) {
            if let Some(hook) = instance.class_hook() {
                instance.fire_hook(&hook, "AncestryChanged", vec![Variant::Instance(Some(self.clone())), new_parent.clone()]);
            }
        }
    }

    pub fn destroy(&self) -> Result<(), InstanceError> {
        if self.is_service() || self.is_data_model() {
            return Err(InstanceError::CannotDestroy(format!("Cannot destroy {}", self.full_name())));
        }
        if let Some(reason) = overlap::locked_reason(self) {
            return Err(InstanceError::CannotDestroy(reason));
        }
        let destroyed = self.destroy_internal();
        if destroyed > 0 {
            crate::gc::note(self, destroyed, crate::gc::Reason::Destroyed);
        }
        Ok(())
    }

    fn destroy_internal(&self) -> usize {
        {
            let mut data = self.data_mut();
            if data.destroyed {
                return 0;
            }
            data.destroyed = true;
        }
        self.signals().destroying.fire(vec![]);
        if let Some(hook) = self.class_hook() {
            self.fire_hook(&hook, "Destroying", Vec::new());
        }
        let mut destroyed = 1;
        for child in self.children() {
            destroyed += child.destroy_internal();
        }
        let _ = self.reparent(None, true);
        release_runtime_state(self);
        self.signals().disconnect_all();
        destroyed
    }

    pub fn clear_all_children(&self) {
        for child in self.children() {
            if !child.is_service() && !overlap::is_base_layer(&child) {
                let destroyed = child.destroy_internal();
                if destroyed > 0 {
                    crate::gc::note(&child, destroyed, crate::gc::Reason::Destroyed);
                }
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
        self.deep_clone_with(false)
    }

    pub fn deep_clone_keeping_seeds(&self) -> Instance {
        self.deep_clone_with(true)
    }

    fn deep_clone_with(&self, keep_seeds: bool) -> Instance {
        let mut clones = HashMap::new();
        let root = self.clone_recursive(&mut clones, keep_seeds);
        if overlap::is_base_layer(&root) {
            overlap::demote(&root);
        }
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

    fn clone_recursive(&self, clones: &mut HashMap<usize, Instance>, keep_seeds: bool) -> Instance {
        let (name, archivable, state, children, attributes, tags, behaviour, awake, behaviour_expose, deny_external_editing) = {
            let data = self.0.data.read();
            (data.name.clone(), data.archivable, data.state.clone_state(), data.children.clone(), data.attributes.clone(), data.tags.clone(), data.behaviour.clone(), data.awake, data.behaviour_expose.clone(), data.deny_external_editing)
        };
        let uuid = Uuid::new_v4();
        let seed = if keep_seeds { self.0.seed } else { uuid_seed(uuid) };
        let copy = Self::from_parts(self.class(), uuid, seed, name, archivable, state);
        {
            let mut data = copy.data_mut();
            data.attributes = attributes;
            data.tags = tags;
            data.behaviour = behaviour;
            data.awake = awake;
            data.behaviour_expose = behaviour_expose;
            data.deny_external_editing = deny_external_editing;
        }
        clones.insert(self.ptr_id(), copy.clone());
        let copied_children: VecDeque<Instance> = children.iter().map(|child| child.clone_recursive(clones, keep_seeds)).collect();
        {
            let mut data = copy.data_mut();
            data.children = copied_children.clone();
        }
        for child in copied_children {
            child.data_mut().parent = Some(copy.downgrade());
        }
        copy
    }

    pub fn is_identity_locked(&self) -> bool {
        self.is_service() || self.is_data_model()
    }

    pub fn is_property_writable(&self, property: &PropertyDescriptor) -> bool {
        property.is_writable()
            && !(self.is_identity_locked() && matches!(property.name, "Name" | "Archivable" | "Parent"))
            && !(matches!(property.name, "Name" | "Parent") && overlap::locked_reason(self).is_some())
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
        let hook = if property.name == "Parent" { None } else { self.class_hook() };
        let old = hook.as_ref().map(|_| (property.get)(self));
        setter(self, value)?;
        if property.name == "Name"
            && let Some(parent) = self.parent()
        {
            parent.signals().child_renamed.fire(vec![Variant::Instance(Some(self.clone()))]);
        }
        if property.name != "Parent" {
            self.fire_changed(property.name);
        }
        if let (Some(hook), Some(old)) = (hook, old) {
            self.fire_hook(&hook, "Changed", vec![Variant::String(property.name.to_string()), (property.get)(self), old]);
        }
        Ok(())
    }

    fn fire_changed(&self, property: &str) {
        if self.signals().has_changed_bindings() {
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
            let mut data = self.data_mut();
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
        let mut data = self.data_mut();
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
    fn stale_cached_walks_release_their_items() {
        let root = Instance::new("Folder").unwrap();
        let part = Instance::new("Part").unwrap();
        part.set_parent(Some(&root)).unwrap();
        let weak = part.downgrade();
        drop(part);
        assert_eq!(root.cached_descendants().len(), 1);
        assert_eq!(root.cached_matching("stale-walk-test", |instance| instance.is_a("BasePart")).len(), 1);
        drop(root);
        walks::maintain();
        assert!(weak.upgrade().is_none(), "walks of a dropped root no longer keep its descendants alive");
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
    fn seeds_follow_the_uuid_and_survive_game_composition() {
        let uuid = Uuid::parse_str("6f1c2d3e-4b5a-4978-8c6d-5e4f3a2b1c0d").unwrap();
        assert_eq!(uuid_seed(uuid), uuid_seed(uuid));
        assert_eq!(uuid_seed(uuid), 0xAF56_9012);
        let part = Instance::with_uuid(&parts::PART, uuid);
        assert_eq!(part.seed(), uuid_seed(uuid));
        let seeds: std::collections::HashSet<u32> = (0..4096).map(|_| uuid_seed(Uuid::new_v4())).collect();
        assert!(seeds.len() > 4090);
        let offsets: std::collections::HashSet<u32> = (0..512u128).map(|index| uuid_seed(Uuid::from_u128(index)) & 0xFFF).collect();
        assert!(offsets.len() > 450);
        let scene = DataModel::new(None);
        let workspace = scene.find_first_child_of_class("Workspace").unwrap();
        part.set_parent(Some(&workspace)).unwrap();
        let copy = part.deep_clone();
        assert_ne!(copy.seed(), part.seed());
        assert_eq!(copy.seed(), uuid_seed(copy.uuid()));
        let game = game::compose_client_game(&scene, &game::new_shared_tree(), &game::new_custom_tree(), None);
        let played = game.find_first_child_of_class("Workspace").unwrap().find_first_child("Part", false).unwrap();
        assert_ne!(played.uuid(), part.uuid());
        assert_eq!(played.seed(), part.seed());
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
    fn runtime_signals_die_with_their_instance() {
        let part = Instance::new("Part").unwrap();
        let touched = crate::physics::touch_signal(&part, "Touched").unwrap();
        let binding = touched.bind_native(None, |_| {});
        drop(touched);
        assert!(binding.is_connected());
        part.set_parent(Some(&Instance::new("Folder").unwrap())).unwrap();
        drop(part);
        assert!(!binding.is_connected(), "the Touched signal is freed with its part");

        let sound = Instance::new("Sound").unwrap();
        let played = crate::sound::signal(&sound, "Played").unwrap();
        let binding = played.bind_native(None, |_| {});
        drop(played);
        drop(sound);
        assert!(!binding.is_connected(), "sound signals are freed with the sound");

        let sink = Instance::new("UISink").unwrap();
        let clicked = crate::gui::input::sink_signal(&sink, "Activated").unwrap();
        let binding = clicked.bind_native(None, |_| {});
        drop(clicked);
        drop(sink);
        assert!(!binding.is_connected());
    }

    #[test]
    fn live_counts_follow_instances() {
        let lights: Vec<Instance> = (0..50).map(|_| Instance::new("PointLight").unwrap()).collect();
        let held = class_registry().get("PointLight").unwrap().meta.live();
        assert!(held >= 50);
        assert!(live_instances() >= 50);
        assert!(live_instances_by_class().iter().any(|(class, count)| *class == "PointLight" && *count >= 50));
        drop(lights);
        assert_eq!(class_registry().get("PointLight").unwrap().meta.live(), held - 50);
    }

    #[test]
    fn removing_children_keeps_order_from_either_end() {
        let parent = Instance::new("Folder").unwrap();
        let children: Vec<Instance> = (0..10)
            .map(|index| {
                let child = Instance::new("Folder").unwrap();
                child.set_name(index.to_string()).unwrap();
                child.set_parent(Some(&parent)).unwrap();
                child
            })
            .collect();
        for index in [0, 9, 5, 2] {
            children[index].set_parent(None).unwrap();
        }
        let names: Vec<String> = parent.children().iter().map(Instance::name).collect();
        assert_eq!(names, ["1", "3", "4", "6", "7", "8"]);
        let big = Instance::new("Folder").unwrap();
        for _ in 0..20_000 {
            Instance::new("Folder").unwrap().set_parent(Some(&big)).unwrap();
        }
        let started = std::time::Instant::now();
        big.clear_all_children();
        assert_eq!(big.child_count(), 0);
        assert!(started.elapsed() < std::time::Duration::from_secs(20));
    }

    #[test]
    fn extras_are_typed_per_instance() {
        let folder = Instance::new("Folder").unwrap();
        assert_eq!(folder.existing_extra(|value: &mut u32| *value), None);
        folder.with_extra(|value: &mut u32| *value = 7);
        assert_eq!(folder.existing_extra(|value: &mut u32| *value), Some(7));
        assert_eq!(folder.take_extra::<u32>(), Some(7));
        assert_eq!(folder.take_extra::<u32>(), None);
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
