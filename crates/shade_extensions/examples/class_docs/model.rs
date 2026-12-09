use std::collections::HashMap;

use shade_core::datatypes::CFrame;
use shade_core::instance::{ClassDescriptor, ClassExt, Instance, PropertyDescriptor, PropertyKind, ServiceScope, Variant, class_registry};

use crate::luau::{self, Event, Field, Member, Method};

pub struct Property {
    pub descriptor: &'static PropertyDescriptor,
    pub overrides: Option<&'static str>,
    pub default: String,
}

pub struct ClassInfo {
    pub class: &'static ClassDescriptor,
    pub chain: Vec<&'static ClassDescriptor>,
    pub subclasses: Vec<&'static str>,
    pub properties: Vec<Property>,
    pub methods: Vec<Method>,
    pub events: Vec<Event>,
    pub fields: Vec<Field>,
    pub overridden_members: Vec<(String, &'static str)>,
    pub inherited_defaults: Vec<(&'static str, &'static str, String)>,
    pub extension: Option<&'static str>,
    pub group: &'static str,
}

impl ClassInfo {
    pub fn name(&self) -> &'static str {
        self.class.name
    }

    pub fn superclass(&self) -> Option<&'static ClassDescriptor> {
        self.class.superclass
    }

    pub fn is_service(&self) -> bool {
        self.class.is_service()
    }

    pub fn kind(&self) -> String {
        if self.class.is_abstract {
            String::from("Abstract")
        } else if self.is_service() {
            format!("Service ({})", scope_label(self.class.meta.scope).0)
        } else if self.class.creatable() {
            String::from("Creatable")
        } else {
            String::from("Engine-made")
        }
    }

    pub fn overrides(&self, member: &str) -> Option<&'static str> {
        self.overridden_members.iter().find(|(name, _)| name == member).map(|(_, class)| *class)
    }
}

pub fn scope_label(scope: ServiceScope) -> (&'static str, &'static str) {
    match scope {
        ServiceScope::Both | ServiceScope::Shared => ("Shared", "game and server scripts"),
        ServiceScope::Client => ("Game", "game (client) scripts only"),
        ServiceScope::Server => ("Server", "server scripts only"),
        ServiceScope::Studio => ("Studio", "Studio plugins only"),
        ServiceScope::Custom(_) => ("Custom", "the runtimes its `service custom` line names"),
    }
}

pub struct World {
    pub classes: Vec<ClassInfo>,
}

impl World {
    pub fn service_scopes(&self) -> std::collections::BTreeMap<&'static str, &'static str> {
        self.classes.iter().filter(|info| info.is_service() && !info.class.is_abstract).map(|info| (info.name(), scope_label(info.class.meta.scope).0)).collect()
    }

    pub fn get(&self, name: &str) -> Option<&ClassInfo> {
        self.classes.iter().find(|info| info.name() == name)
    }

    pub fn contains(&self, name: &str) -> bool {
        self.get(name).is_some()
    }
}

struct Samples {
    instances: HashMap<(&'static str, usize), Instance>,
    shown: HashMap<(&'static str, &'static str), String>,
}

const PER_INSTANCE: &str = "Different for every instance";

impl Samples {
    fn sample(&mut self, class: &'static ClassDescriptor, copy: usize, property: &'static PropertyDescriptor) -> Option<Variant> {
        let instance = self.instances.entry((class.name, copy)).or_insert_with(|| Instance::new_of(class)).clone();
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| (property.get)(&instance))).ok()
    }

    fn value(&mut self, class: &'static ClassDescriptor, property: &'static PropertyDescriptor) -> Option<Variant> {
        let first = self.sample(class, 0, property);
        let second = self.sample(class, 1, property);
        if first == second { first } else { Some(Variant::String(String::from(PER_INSTANCE))) }
    }

    fn shown_default(&mut self, class: &'static ClassDescriptor, property: &'static PropertyDescriptor, registry: &[&'static ClassDescriptor]) -> String {
        if let Some(shown) = self.shown.get(&(class.name, property.name)) {
            return shown.clone();
        }
        let shown = self.compute_default(class, property, registry);
        self.shown.insert((class.name, property.name), shown.clone());
        shown
    }

    fn compute_default(&mut self, class: &'static ClassDescriptor, property: &'static PropertyDescriptor, registry: &[&'static ClassDescriptor]) -> String {
        if matches!(property.kind, PropertyKind::Uuid) {
            return String::from("A new random id");
        }
        let concrete: Vec<&'static ClassDescriptor> =
            registry.iter().copied().filter(|candidate| !candidate.is_abstract && candidate.inherits(class)).collect();
        if concrete.is_empty() {
            return String::from("—");
        }
        let values: Vec<(&'static ClassDescriptor, Option<Variant>)> = concrete.iter().map(|candidate| (*candidate, self.value(candidate, property))).collect();
        if values.iter().all(|(candidate, value)| matches!(value, Some(Variant::String(text)) if text == candidate.name)) {
            return String::from("The class name");
        }
        let asset = matches!(property.kind, PropertyKind::Asset(_));
        let shown: Vec<String> = values
            .iter()
            .map(|(_, value)| match value {
                Some(Variant::String(text)) if text == PER_INSTANCE => String::from(PER_INSTANCE),
                Some(Variant::String(path)) if asset && path.is_empty() => String::from("`nil`"),
                Some(value) => format!("`{}`", format_variant(value)),
                None => String::from("—"),
            })
            .collect();
        if shown.iter().all(|value| *value == shown[0]) { shown[0].clone() } else { String::from("Varies by class") }
    }
}

pub fn build() -> World {
    let registry_arc = class_registry();
    let registry: Vec<&'static ClassDescriptor> = registry_arc.all().to_vec();
    let mut extension_of: HashMap<&'static str, &'static str> = HashMap::new();
    for extension in shade_core::extension::linked_extensions() {
        for class in extension.classes() {
            extension_of.insert(class.name, extension.name());
        }
    }
    let previous_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let mut samples = Samples { instances: HashMap::new(), shown: HashMap::new() };
    let mut members_by_class: HashMap<&'static str, Vec<Member>> = registry.iter().map(|class| (class.name, luau::class_members(class.name))).collect();
    let member_names: HashMap<&'static str, Vec<String>> =
        members_by_class.iter().map(|(class, members)| (*class, members.iter().map(|member| member.name().to_string()).collect())).collect();
    let mut classes = Vec::new();
    for class in &registry {
        let class: &'static ClassDescriptor = class;
        let mut chain: Vec<&'static ClassDescriptor> = class.ancestry().collect();
        chain.reverse();
        let mut subclasses: Vec<&'static str> =
            registry.iter().filter(|candidate| candidate.superclass.is_some_and(|superclass| std::ptr::eq(superclass, class))).map(|candidate| candidate.name).collect();
        subclasses.sort_unstable();
        let properties = class
            .properties
            .iter()
            .map(|descriptor| Property {
                descriptor,
                overrides: class.superclass.and_then(|superclass| superclass.find_property(descriptor.name)).map(|_| {
                    class.superclasses().find(|ancestor| ancestor.declares_property(descriptor.name)).map(|ancestor| ancestor.name).unwrap_or("")
                }),
                default: samples.shown_default(class, descriptor, &registry),
            })
            .collect();
        let mut inherited_defaults = Vec::new();
        for ancestor in class.superclasses() {
            for descriptor in ancestor.properties {
                if class.declares_property(descriptor.name) || chain.iter().rev().skip(1).take_while(|between| !std::ptr::eq(**between, ancestor)).any(|between| between.declares_property(descriptor.name)) {
                    continue;
                }
                let here = samples.shown_default(class, descriptor, &registry);
                let there = samples.shown_default(ancestor, descriptor, &registry);
                if here != there {
                    inherited_defaults.push((descriptor.name, ancestor.name, here));
                }
            }
        }
        inherited_defaults.sort_by_key(|(name, ancestor, _)| (chain.iter().position(|class| class.name == *ancestor), *name));
        let mut members = members_by_class.remove(class.name).unwrap_or_default();
        if class.name == "DataModel" {
            members.push(Member::Method(Method {
                name: String::from("GetService"),
                params: vec![luau::Param { name: String::from("className"), ty: String::from("string") }],
                returns: String::from("Instance"),
            }));
        }
        let mut overridden_members = Vec::new();
        for member in &members {
            if let Some(ancestor) =
                class.superclasses().find(|ancestor| member_names.get(ancestor.name).is_some_and(|names| names.iter().any(|other| other == member.name())))
            {
                overridden_members.push((member.name().to_string(), ancestor.name));
            }
        }
        let mut methods = Vec::new();
        let mut events = Vec::new();
        let mut fields = Vec::new();
        for member in members {
            match member {
                Member::Method(method) => methods.push(method),
                Member::Event(event) => events.push(event),
                Member::Field(field) => fields.push(field),
            }
        }
        classes.push(ClassInfo {
            class,
            chain,
            subclasses,
            properties,
            methods,
            events,
            fields,
            overridden_members,
            inherited_defaults,
            extension: extension_of.get(class.name).copied(),
            group: "",
        });
    }
    std::panic::set_hook(previous_hook);
    let groups: Vec<&'static str> = classes.iter().map(|info| group_of(info.class, &registry)).collect();
    for (info, group) in classes.iter_mut().zip(groups) {
        info.group = group;
    }
    classes.sort_by_key(|info| info.name());
    World { classes }
}

pub const GROUPS: &[&str] = &["Core", "Services", "3D", "UI", "Scripting", "Lighting", "Animation", "Sound", "Voxels", "Utility", "Studio", "Other"];

fn group_of(class: &'static ClassDescriptor, registry: &[&'static ClassDescriptor]) -> &'static str {
    if class.superclass.is_none() || matches!(class.name, "DataModel") {
        return "Core";
    }
    match class.name {
        "Model" => return "3D",
        "Folder" | "SyncFolder" | "FileAsset" | "FileDirectory" => return "Utility",
        _ => {}
    }
    if (class.is_service() && class.meta.scope == ServiceScope::Studio) || class.name.starts_with("Plugin") {
        return "Studio";
    }
    if class.is_service() || class.name == "ServiceInstance" {
        return "Services";
    }
    for (ancestor, group) in [
        ("BaseScript", "Scripting"),
        ("BasePart", "3D"),
        ("Light", "Lighting"),
        ("SoundModifier", "Sound"),
        ("GuiBase2d", "UI"),
        ("UIComponent", "UI"),
        ("VoxelModifier", "Voxels"),
    ] {
        if class.is_a(ancestor) {
            return group;
        }
    }
    if let Some(group) = category_group(class.meta.category).filter(|_| class.meta.creatable) {
        return group;
    }
    match class.name {
        "Skybox" | "TimeOfDay" | "Clouds" | "Atmosphere" | "PostProcessing" | "LightManager" => return "Lighting",
        _ => {}
    }
    for candidate in registry {
        if !candidate.is_abstract && !std::ptr::eq(*candidate, class) && candidate.inherits(class) && candidate.meta.creatable
            && let Some(group) = category_group(candidate.meta.category)
        {
            return group;
        }
    }
    "Other"
}

fn category_group(category: &str) -> Option<&'static str> {
    Some(match category {
        "Parts" | "World" | "Physics" | "Constraints" | "Rendering" | "Interaction" => "3D",
        "Lighting" | "Lights" => "Lighting",
        "Animation" => "Animation",
        "Sound" => "Sound",
        "GUI" => "UI",
        "Voxels" => "Voxels",
        "Scripting" | "Modding" => "Scripting",
        "Containers" | "Organization" => "Utility",
        _ => return None,
    })
}

pub fn number(value: f64) -> String {
    if value.is_infinite() {
        return String::from(if value > 0.0 { "math.huge" } else { "-math.huge" });
    }
    if value == 0.0 {
        return String::from("0");
    }
    let single = value as f32;
    let text = if single as f64 == value { format!("{single}") } else { format!("{value}") };
    if text.len() > 12 && value.abs() >= 1e6 { format!("{value:e}") } else { text }
}

fn color(color: &shade_core::datatypes::Color3) -> String {
    let scaled = [color.r, color.g, color.b].map(|channel| channel as f64 * 255.0);
    if scaled.iter().all(|channel| (channel - channel.round()).abs() < 1e-3 && (0.0..=255.0).contains(channel)) {
        format!("Color3.fromRGB({}, {}, {})", scaled[0].round(), scaled[1].round(), scaled[2].round())
    } else {
        format!("Color3.new({}, {}, {})", number(color.r as f64), number(color.g as f64), number(color.b as f64))
    }
}

fn cframe(value: &CFrame) -> String {
    let components = value.components();
    let identity_rotation = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
    let rotation_is_identity = components[3..].iter().zip(identity_rotation).all(|(component, expected)| (component - expected).abs() < 1e-6);
    let position = components[..3].iter().map(|component| number(*component as f64)).collect::<Vec<_>>().join(", ");
    if rotation_is_identity {
        if components[..3].iter().all(|component| *component == 0.0) { String::from("CFrame.identity") } else { format!("CFrame.new({position})") }
    } else {
        let rounded = components.iter().map(|component| number(((*component as f64) * 1000.0).round() / 1000.0)).collect::<Vec<_>>().join(", ");
        format!("CFrame.new({rounded})")
    }
}

pub fn format_variant(value: &Variant) -> String {
    match value {
        Variant::Nil => String::from("nil"),
        Variant::Bool(value) => value.to_string(),
        Variant::Number(value) => number(*value),
        Variant::String(text) => format!("{text:?}"),
        Variant::Vector3(vector) => format!("Vector3.new({}, {}, {})", number(vector.x as f64), number(vector.y as f64), number(vector.z as f64)),
        Variant::Vector2(vector) => format!("Vector2.new({}, {})", number(vector.x as f64), number(vector.y as f64)),
        Variant::CFrame(value) => cframe(value),
        Variant::Color3(value) => color(value),
        Variant::UDim(udim) => format!("UDim.new({}, {})", number(udim.scale as f64), number(udim.offset as f64)),
        Variant::UDim2(udim) => format!(
            "UDim2.new({}, {}, {}, {})",
            number(udim.x.scale as f64),
            number(udim.x.offset as f64),
            number(udim.y.scale as f64),
            number(udim.y.offset as f64)
        ),
        Variant::Rect(rect) => format!(
            "Rect.new({}, {}, {}, {})",
            number(rect.min.x as f64),
            number(rect.min.y as f64),
            number(rect.max.x as f64),
            number(rect.max.y as f64)
        ),
        Variant::ColorSequence(sequence) => match sequence.keypoints.first() {
            Some(first) if sequence.keypoints.iter().all(|keypoint| keypoint.value == first.value) => format!("ColorSequence.new({})", color(&first.value)),
            _ => format!("ColorSequence with {} keypoints", sequence.keypoints.len()),
        },
        Variant::NumberSequence(sequence) => match sequence.keypoints.first() {
            Some(first) if sequence.keypoints.iter().all(|keypoint| keypoint.value == first.value && keypoint.envelope == 0.0) => {
                format!("NumberSequence.new({})", number(first.value as f64))
            }
            _ => format!("NumberSequence with {} keypoints", sequence.keypoints.len()),
        },
        Variant::Enum(item) => item.full_name(),
        Variant::Instance(None) => String::from("nil"),
        Variant::Instance(Some(instance)) => format!("a {}", instance.class_name()),
        Variant::Uuid(_) => String::from("A new random id"),
    }
}
