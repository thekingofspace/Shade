use super::class::ClassMeta;
use super::parts::{MODEL, ModelState};
use super::props::{state_handle, tracked_fields};
use super::{ClassDescriptor, Instance, InstanceError, PropertyDescriptor, PropertyKind, Variant};
use crate::datatypes::{CFrame, Color3, Vector3};
use crate::enums::{LAYER_SHAPE, LayerShape, ShadeEnum};

pub const OVERLAP_BOX_NAME: &str = "OverlapBox";
pub const LAYER_INSTANCE_NAME: &str = "LayerInstance";
pub const BASE_LAYER_NAME: &str = "Layer1";
pub const STARTER_LAYER_NAME: &str = "Layer2";

#[derive(Clone, Debug, PartialEq)]
pub struct OverlapBoxState {
    pub enabled: bool,
    pub clip_collisions: bool,
}

impl Default for OverlapBoxState {
    fn default() -> Self {
        Self { enabled: true, clip_collisions: true }
    }
}

tracked_fields!(OverlapBoxState {
    enabled => "Enabled",
    clip_collisions => "ClipCollisions",
});

#[derive(Clone, Debug, PartialEq)]
pub struct LayerState {
    pub base: bool,
    pub size: Vector3,
    pub shape: LayerShape,
    pub priority: f32,
    pub edge_width: f32,
    pub edge_color: Color3,
    pub edge_glow: f32,
    pub edge_feather: bool,
    pub edge_shader: String,
}

impl Default for LayerState {
    fn default() -> Self {
        Self {
            base: false,
            size: Vector3::new(16.0, 16.0, 16.0),
            shape: LayerShape::Box,
            priority: 0.0,
            edge_width: 0.0,
            edge_color: Color3::new(1.0, 0.6, 0.2),
            edge_glow: 0.0,
            edge_feather: false,
            edge_shader: String::new(),
        }
    }
}

tracked_fields!(LayerState {
    base => "IsBase",
    size => "Size",
    shape => "Shape",
    priority => "Priority",
    edge_width => "EdgeWidth",
    edge_color => "EdgeColor",
    edge_glow => "EdgeGlow",
    edge_feather => "EdgeFeather",
    edge_shader => "EdgeShader",
});

fn box_settings<R>(instance: &Instance, reader: impl FnOnce(&OverlapBoxState) -> R) -> R {
    match instance.with_state(|model: &ModelState| model.overlap.is_some()) {
        Some(true) => instance.with_state(|model: &ModelState| reader(model.overlap.as_deref().expect("checked above"))).expect("checked above"),
        _ => reader(&OverlapBoxState::default()),
    }
}

fn update_box(instance: &Instance, writer: impl FnOnce(&mut OverlapBoxState)) -> Result<(), InstanceError> {
    super::classes::write(instance, |model: &mut ModelState| writer(model.overlap.get_or_insert_with(Default::default)))
}

fn layer_settings<R>(instance: &Instance, reader: impl FnOnce(&LayerState) -> R) -> R {
    match instance.with_state(|model: &ModelState| model.layer.is_some()) {
        Some(true) => instance.with_state(|model: &ModelState| reader(model.layer.as_deref().expect("checked above"))).expect("checked above"),
        _ => reader(&LayerState::default()),
    }
}

fn update_layer(instance: &Instance, writer: impl FnOnce(&mut LayerState)) -> Result<(), InstanceError> {
    super::classes::write(instance, |model: &mut ModelState| writer(model.layer.get_or_insert_with(Default::default)))
}

fn finite(name: &str, value: Variant) -> Result<f32, InstanceError> {
    let number = value.number_value()? as f32;
    if number.is_finite() { Ok(number) } else { Err(InstanceError::InvalidValue(format!("{name} must be a finite number"))) }
}

macro_rules! layer_number {
    ($name:literal, $category:literal, $field:ident, $min:expr, $max:expr) => {
        PropertyDescriptor {
            name: $name,
            kind: PropertyKind::Number,
            category: $category,
            read_only: false,
            serialized: true,
            get: |instance| Variant::Number(layer_settings(instance, |state| state.$field) as f64),
            set: Some(|instance, value| {
                let number = finite($name, value)?.clamp($min, $max);
                update_layer(instance, |state| state.$field = number)
            }),
        }
    };
}

pub static OVERLAP_BOX: ClassDescriptor = ClassDescriptor {
    name: OVERLAP_BOX_NAME,
    superclass: Some(&MODEL),
    is_abstract: false,
    meta: ClassMeta::new("🔳").creatable("Rendering"),
    properties: &[
        PropertyDescriptor {
            name: "Enabled",
            kind: PropertyKind::Bool,
            category: "Overlap",
            read_only: false,
            serialized: true,
            get: |instance| Variant::Bool(box_settings(instance, |state| state.enabled)),
            set: Some(|instance, value| {
                let flag = value.bool_value()?;
                update_box(instance, |state| state.enabled = flag)
            }),
        },
        PropertyDescriptor {
            name: "ClipCollisions",
            kind: PropertyKind::Bool,
            category: "Overlap",
            read_only: false,
            serialized: true,
            get: |instance| Variant::Bool(box_settings(instance, |state| state.clip_collisions)),
            set: Some(|instance, value| {
                let flag = value.bool_value()?;
                update_box(instance, |state| state.clip_collisions = flag)
            }),
        },
    ],
    new_state: || Box::new(ModelState { overlap: Some(Box::default()), ..ModelState::default() }),
};

pub static LAYER_INSTANCE: ClassDescriptor = ClassDescriptor {
    name: LAYER_INSTANCE_NAME,
    superclass: Some(&MODEL),
    is_abstract: false,
    meta: ClassMeta::new("◩").creatable("Rendering").strict_parents(&[OVERLAP_BOX_NAME]),
    properties: &[
        PropertyDescriptor {
            name: "IsBase",
            kind: PropertyKind::Bool,
            category: "Region",
            read_only: true,
            serialized: true,
            get: |instance| Variant::Bool(layer_settings(instance, |state| state.base)),
            set: Some(|instance, value| {
                let flag = value.bool_value()?;
                update_layer(instance, |state| state.base = flag)
            }),
        },
        PropertyDescriptor {
            name: "CFrame",
            kind: PropertyKind::CFrame,
            category: "Region",
            read_only: false,
            serialized: false,
            get: |instance| Variant::CFrame(layer_region(instance).unwrap_or(CFrame::IDENTITY)),
            set: Some(|instance, value| {
                let cframe = value.cframe_value()?;
                super::classes::write(instance, |state: &mut ModelState| state.world_pivot = Some(cframe))
            }),
        },
        PropertyDescriptor {
            name: "Position",
            kind: PropertyKind::Vector3,
            category: "Region",
            read_only: false,
            serialized: false,
            get: |instance| Variant::Vector3(layer_region(instance).unwrap_or(CFrame::IDENTITY).position()),
            set: Some(|instance, value| {
                let position = value.vector3_value()?;
                super::classes::write(instance, |state: &mut ModelState| state.world_pivot = Some(state.world_pivot.unwrap_or(CFrame::IDENTITY).with_position(position)))
            }),
        },
        PropertyDescriptor {
            name: "Size",
            kind: PropertyKind::Vector3,
            category: "Region",
            read_only: false,
            serialized: true,
            get: |instance| Variant::Vector3(layer_settings(instance, |state| state.size)),
            set: Some(|instance, value| {
                let size = value.vector3_value()?;
                if !(size.x.is_finite() && size.y.is_finite() && size.z.is_finite()) {
                    return Err(InstanceError::InvalidValue(String::from("Size must be finite")));
                }
                let size = Vector3::new(size.x.max(0.0), size.y.max(0.0), size.z.max(0.0));
                update_layer(instance, |state| state.size = size)
            }),
        },
        PropertyDescriptor {
            name: "Shape",
            kind: PropertyKind::Enum(&LAYER_SHAPE),
            category: "Region",
            read_only: false,
            serialized: true,
            get: |instance| Variant::Enum(layer_settings(instance, |state| state.shape).to_item()),
            set: Some(|instance, value| {
                let item = value.enum_value()?;
                let shape = LayerShape::from_item(item).ok_or_else(|| InstanceError::InvalidValue(format!("{item} is not a LayerShape")))?;
                update_layer(instance, |state| state.shape = shape)
            }),
        },
        layer_number!("Priority", "Region", priority, -1.0e6, 1.0e6),
        layer_number!("EdgeWidth", "Edge", edge_width, 0.0, 1.0e4),
        PropertyDescriptor {
            name: "EdgeColor",
            kind: PropertyKind::Color3,
            category: "Edge",
            read_only: false,
            serialized: true,
            get: |instance| Variant::Color3(layer_settings(instance, |state| state.edge_color)),
            set: Some(|instance, value| {
                let color = value.color3_value()?;
                update_layer(instance, |state| state.edge_color = color)
            }),
        },
        layer_number!("EdgeGlow", "Edge", edge_glow, 0.0, 1000.0),
        PropertyDescriptor {
            name: "EdgeFeather",
            kind: PropertyKind::Bool,
            category: "Edge",
            read_only: false,
            serialized: true,
            get: |instance| Variant::Bool(layer_settings(instance, |state| state.edge_feather)),
            set: Some(|instance, value| {
                let flag = value.bool_value()?;
                update_layer(instance, |state| state.edge_feather = flag)
            }),
        },
        PropertyDescriptor {
            name: "EdgeShader",
            kind: PropertyKind::Asset(super::AssetFilter::Shader),
            category: "Edge",
            read_only: false,
            serialized: true,
            get: |instance| Variant::String(layer_settings(instance, |state| state.edge_shader.clone())),
            set: Some(|instance, value| {
                let path = match value {
                    Variant::Nil => String::new(),
                    other => other.string_value()?.trim().replace('\\', "/"),
                };
                update_layer(instance, |state| state.edge_shader = path)
            }),
        },
    ],
    new_state: || Box::new(ModelState { world_pivot: Some(CFrame::IDENTITY), layer: Some(Box::default()), ..ModelState::default() }),
};

state_handle!(OverlapBox: super::Model => OVERLAP_BOX, ModelState);
state_handle!(LayerInstance: super::Model => LAYER_INSTANCE, ModelState);

pub static OVERLAP_CLASSES: [&ClassDescriptor; 2] = [&OVERLAP_BOX, &LAYER_INSTANCE];

pub fn is_overlap_box(instance: &Instance) -> bool {
    instance.class().inherits(&OVERLAP_BOX)
}

pub fn is_layer(instance: &Instance) -> bool {
    instance.class().inherits(&LAYER_INSTANCE)
}

pub fn is_base_layer(instance: &Instance) -> bool {
    is_layer(instance) && instance.with_state(|model: &ModelState| model.layer.as_ref().is_some_and(|layer| layer.base)).unwrap_or(false)
}

pub fn layer_state(instance: &Instance) -> Option<LayerState> {
    if !is_layer(instance) {
        return None;
    }
    instance.with_state(|model: &ModelState| model.layer.as_deref().cloned().unwrap_or_default())
}

pub fn box_state(instance: &Instance) -> Option<OverlapBoxState> {
    if !is_overlap_box(instance) {
        return None;
    }
    instance.with_state(|model: &ModelState| model.overlap.as_deref().cloned().unwrap_or_default())
}

pub fn layer_region(instance: &Instance) -> Option<CFrame> {
    if !is_layer(instance) {
        return None;
    }
    instance.with_state(|model: &ModelState| model.world_pivot.unwrap_or(CFrame::IDENTITY))
}

pub fn set_region(instance: &Instance, cframe: CFrame) {
    if is_layer(instance) {
        instance.update_state(|model: &mut ModelState| model.world_pivot = Some(cframe));
    }
}

pub fn layers(overlap: &Instance) -> Vec<Instance> {
    overlap.children().into_iter().filter(is_layer).collect()
}

pub fn base_layer(overlap: &Instance) -> Option<Instance> {
    overlap.children().into_iter().find(is_base_layer)
}

pub fn owning_box(layer: &Instance) -> Option<Instance> {
    layer.parent().filter(is_overlap_box)
}

pub fn inner_layers(model: &Instance) -> Vec<Instance> {
    if OVERLAP_BOX.meta.live() == 0 || is_layer(model) {
        return Vec::new();
    }
    model.cached_matching("overlap_layers", is_layer).to_vec()
}

pub fn move_regions(model: &Instance, delta: CFrame) {
    for layer in inner_layers(model) {
        if let Some(region) = layer_region(&layer) {
            set_region(&layer, (delta * region).orthonormalize());
        }
    }
}

pub fn scale_regions(model: &Instance, origin: bevy::math::Vec3, factor: f32) {
    for layer in inner_layers(model) {
        let Some(region) = layer_region(&layer) else {
            continue;
        };
        layer.update_state(|model: &mut ModelState| {
            model.world_pivot = Some(CFrame::from_parts(origin + (region.position - origin) * factor, region.rotation));
            if let Some(state) = model.layer.as_mut() {
                state.size = state.size * factor;
            }
        });
    }
}

fn make_layer(name: &str, base: bool) -> Instance {
    let layer = Instance::new_of(&LAYER_INSTANCE);
    layer.set_name_raw(name.to_string());
    layer.update_state(|model: &mut ModelState| {
        if let Some(state) = model.layer.as_mut() {
            state.base = base;
        }
    });
    layer
}

pub fn create_starter_layers(overlap: &Instance) {
    make_layer(BASE_LAYER_NAME, true).attach_unchecked(overlap);
    make_layer(STARTER_LAYER_NAME, false).attach_unchecked(overlap);
}

pub fn demote(layer: &Instance) {
    layer.update_state(|model: &mut ModelState| {
        if let Some(state) = model.layer.as_mut() {
            state.base = false;
        }
    });
}

pub fn normalize(overlap: &Instance) {
    if !is_overlap_box(overlap) {
        return;
    }
    let mut found = false;
    for layer in layers(overlap) {
        if is_base_layer(&layer) {
            if found {
                demote(&layer);
            }
            found = true;
        }
    }
    if !found {
        make_layer(BASE_LAYER_NAME, true).attach_unchecked(overlap);
    }
}

pub fn check_reparent(instance: &Instance, parent: Option<&Instance>) -> Result<(), InstanceError> {
    if !is_base_layer(instance) {
        return Ok(());
    }
    if instance.parent().is_some() {
        return Err(InstanceError::ParentLocked(format!("{} is the base layer of its OverlapBox and can't be moved or removed", instance.full_name())));
    }
    if let Some(parent) = parent
        && base_layer(parent).is_some()
    {
        return Err(InstanceError::ParentLocked(format!("{} already has a base layer", parent.full_name())));
    }
    Ok(())
}

pub fn locked_reason(instance: &Instance) -> Option<String> {
    (is_base_layer(instance) && instance.parent().is_some()).then(|| format!("{} is the base layer of {} and can't be deleted, moved or renamed", instance.name(), instance.parent().map(|parent| parent.name()).unwrap_or_default()))
}

#[cfg(test)]
mod tests;
