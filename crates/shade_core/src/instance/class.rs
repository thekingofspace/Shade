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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServiceScope {
    Client,
    Server,
    Both,
    Shared,
    Studio,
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
        self.superclasses().any(|class| std::ptr::eq(class, &classes::SERVICE_INSTANCE))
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
}

static REGISTRY: LazyLock<RwLock<Arc<ClassRegistry>>> = LazyLock::new(|| {
    RwLock::new(Arc::new(
        ClassRegistry::new(&classes::all_classes()).expect("built-in class hierarchy is valid"),
    ))
});

pub fn class_registry() -> Arc<ClassRegistry> {
    REGISTRY.read().clone()
}

pub fn register_classes(new_classes: &[&'static ClassDescriptor]) -> Result<(), shade_class::RegistryError> {
    let mut registry = REGISTRY.write();
    let mut all = registry.all().to_vec();
    for class in new_classes {
        if !all.iter().any(|existing| std::ptr::eq(*existing, *class)) {
            all.push(class);
        }
    }
    *registry = Arc::new(ClassRegistry::new(&all)?);
    Ok(())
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
