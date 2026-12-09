use std::sync::{Arc, LazyLock};

use parking_lot::RwLock;

pub use shade_class::{ClassState, Model, no_state};

use super::{Instance, InstanceError, PropertyKind, Variant, classes};

pub type ChildResolver = fn(&Instance, &str) -> Option<Instance>;

pub type PropertyToggle = (&'static str, &'static [&'static str]);

pub struct InstanceModel;

impl Model for InstanceModel {
    type Object = Instance;
    type Value = Variant;
    type Kind = PropertyKind;
    type Error = InstanceError;
    type Meta = ClassMeta;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ServiceScope {
    Client,
    Server,
    Both,
    Shared,
    Studio,
    Custom(CustomReach),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CustomReach {
    Client,
    Server,
    Both,
}

impl CustomReach {
    pub fn client(self) -> bool {
        matches!(self, Self::Client | Self::Both)
    }

    pub fn server(self) -> bool {
        matches!(self, Self::Server | Self::Both)
    }
}

impl ServiceScope {
    pub fn in_scene(self) -> bool {
        matches!(self, Self::Client | Self::Both)
    }

    pub fn in_server(self) -> bool {
        matches!(self, Self::Server | Self::Both)
    }

    pub fn in_shared(self) -> bool {
        self == Self::Shared
    }

    pub fn in_custom(self) -> bool {
        matches!(self, Self::Custom(_))
    }

    pub fn custom_reach(self) -> Option<CustomReach> {
        match self {
            Self::Custom(reach) => Some(reach),
            _ => None,
        }
    }
}

pub struct ClassMeta {
    pub creatable: bool,
    pub icon: &'static str,
    pub category: &'static str,
    pub hidden: bool,
    pub resolve_child: Option<ChildResolver>,
    pub scope: ServiceScope,
    pub parents: &'static [&'static str],
    pub strict_parents: bool,
    pub leaf: bool,
    pub toggles: &'static [PropertyToggle],
    pub custom: Option<&'static crate::custom::CustomShape>,
    live: std::sync::atomic::AtomicUsize,
}

impl ClassMeta {
    pub const fn new(icon: &'static str) -> Self {
        Self {
            creatable: false,
            icon,
            category: "Other",
            hidden: false,
            resolve_child: None,
            scope: ServiceScope::Client,
            parents: &[],
            strict_parents: false,
            leaf: false,
            toggles: &[],
            custom: None,
            live: std::sync::atomic::AtomicUsize::new(0),
        }
    }

    pub fn live(&self) -> usize {
        self.live.load(std::sync::atomic::Ordering::Relaxed)
    }

    pub(super) fn count_live(&self, created: bool) {
        if created {
            self.live.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        } else {
            self.live.fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
        }
    }

    pub const fn creatable(mut self, category: &'static str) -> Self {
        self.creatable = true;
        self.category = category;
        self
    }

    pub const fn scope(mut self, scope: ServiceScope) -> Self {
        self.scope = scope;
        self
    }

    pub const fn hidden(mut self) -> Self {
        self.hidden = true;
        self
    }

    pub const fn parents(mut self, parents: &'static [&'static str]) -> Self {
        self.parents = parents;
        self
    }

    pub const fn strict_parents(mut self, parents: &'static [&'static str]) -> Self {
        self.parents = parents;
        self.strict_parents = true;
        self
    }

    pub const fn toggles(mut self, toggles: &'static [PropertyToggle]) -> Self {
        self.toggles = toggles;
        self
    }

    pub const fn leaf(mut self) -> Self {
        self.leaf = true;
        self
    }

    pub const fn resolver(mut self, resolver: ChildResolver) -> Self {
        self.resolve_child = Some(resolver);
        self
    }

    pub const fn custom(mut self, shape: &'static crate::custom::CustomShape) -> Self {
        self.custom = Some(shape);
        self
    }
}

pub type ClassDescriptor = shade_class::Class<InstanceModel>;
pub type PropertyDescriptor = shade_class::Property<InstanceModel>;
pub type ClassRegistry = shade_class::Registry<InstanceModel>;
pub type MethodTable<F> = shade_class::MethodTable<F>;

pub trait ClassExt {
    fn creatable(&self) -> bool;
    fn icon(&self) -> &'static str;
    fn category(&self) -> &'static str;
    fn hidden(&self) -> bool;
    fn is_service(&'static self) -> bool;
    fn child_resolver(&'static self) -> Option<ChildResolver>;
    fn required_parents(&self) -> &'static [&'static str];
    fn accepts_parent(&self, parent: &Instance) -> bool;
    fn property_shown(&'static self, instance: &Instance, property: &str) -> bool;
    fn is_custom(&self) -> bool;
}

impl ClassExt for ClassDescriptor {
    fn creatable(&self) -> bool {
        self.meta.creatable && !self.is_abstract
    }

    fn icon(&self) -> &'static str {
        self.meta.icon
    }

    fn category(&self) -> &'static str {
        self.meta.category
    }

    fn hidden(&self) -> bool {
        self.meta.hidden
    }

    fn is_service(&'static self) -> bool {
        self.meta.custom.is_some_and(|shape| shape.service.is_some()) || self.superclasses().any(|class| std::ptr::eq(class, &classes::SERVICE_INSTANCE))
    }

    fn child_resolver(&'static self) -> Option<ChildResolver> {
        self.find_in_chain(|class| class.meta.resolve_child)
    }

    fn required_parents(&self) -> &'static [&'static str] {
        self.meta.parents
    }

    fn accepts_parent(&self, parent: &Instance) -> bool {
        !parent.class().meta.leaf && (self.meta.parents.is_empty() || self.meta.parents.iter().any(|class| parent.is_a(class)))
    }

    fn property_shown(&'static self, instance: &Instance, property: &str) -> bool {
        self.ancestry()
            .flat_map(|class| class.meta.toggles.iter())
            .filter(|(_, shown)| shown.contains(&property))
            .all(|(switch, _)| instance.get_property(switch).is_ok_and(|value| value == Variant::Bool(true)))
    }

    fn is_custom(&self) -> bool {
        self.meta.custom.is_some()
    }
}

struct Registries {
    base: Vec<&'static ClassDescriptor>,
    custom: Vec<&'static ClassDescriptor>,
    current: Arc<ClassRegistry>,
}

static REGISTRY: LazyLock<RwLock<Registries>> = LazyLock::new(|| {
    let base = classes::all_classes();
    let current = Arc::new(ClassRegistry::new(&base).expect("built-in class hierarchy is valid"));
    RwLock::new(Registries { base, custom: Vec::new(), current })
});

pub fn class_registry() -> Arc<ClassRegistry> {
    REGISTRY.read().current.clone()
}

pub fn register_classes(new_classes: &[&'static ClassDescriptor]) -> Result<(), shade_class::RegistryError> {
    let mut registry = REGISTRY.write();
    let mut base = registry.base.clone();
    for class in new_classes {
        if !base.iter().any(|existing| std::ptr::eq(*existing, *class)) {
            base.push(class);
        }
    }
    let all: Vec<&'static ClassDescriptor> = base.iter().chain(registry.custom.iter()).copied().collect();
    registry.current = Arc::new(ClassRegistry::new(&all)?);
    registry.base = base;
    Ok(())
}

pub fn set_custom_classes(custom: Vec<&'static ClassDescriptor>) -> Result<(), shade_class::RegistryError> {
    let mut registry = REGISTRY.write();
    let all: Vec<&'static ClassDescriptor> = registry.base.iter().chain(custom.iter()).copied().collect();
    registry.current = Arc::new(ClassRegistry::new(&all)?);
    registry.custom = custom;
    Ok(())
}

type LiveSets = Option<(Arc<ClassRegistry>, std::collections::HashMap<&'static str, Vec<&'static ClassDescriptor>>)>;

static LIVE_SETS: parking_lot::Mutex<LiveSets> = parking_lot::Mutex::new(None);

pub fn live_count(class_name: &'static str) -> usize {
    let registry = class_registry();
    let mut sets = LIVE_SETS.lock();
    if sets.as_ref().is_none_or(|(current, _)| !Arc::ptr_eq(current, &registry)) {
        *sets = Some((registry.clone(), std::collections::HashMap::new()));
    }
    let Some((_, classes)) = sets.as_mut() else {
        return 0;
    };
    classes
        .entry(class_name)
        .or_insert_with(|| registry.all().iter().copied().filter(|class| class.is_a(class_name)).collect())
        .iter()
        .map(|class| class.meta.live())
        .sum()
}

pub fn any_live(class_names: &[&'static str]) -> bool {
    class_names.iter().any(|name| live_count(name) > 0)
}

pub fn is_builtin_class(name: &str) -> bool {
    REGISTRY.read().base.iter().any(|class| class.name == name)
}

pub fn creatable_classes() -> Vec<&'static ClassDescriptor> {
    class_registry().all().iter().copied().filter(|class| class.creatable()).collect()
}

pub fn service_classes(include: impl Fn(ServiceScope) -> bool) -> Vec<&'static ClassDescriptor> {
    class_registry()
        .all()
        .iter()
        .copied()
        .filter(|class| class.is_service() && !class.is_abstract && include(class.meta.scope))
        .collect()
}
