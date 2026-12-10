use std::ops::Deref;

use super::class::ClassMeta;
use super::classes::{BASE_INSTANCE, read, write};
use super::{ClassDescriptor, ClassHandle, Instance, InstanceError, PropertyDescriptor, PropertyKind, TrackedState, Variant, WeakInstance};
use crate::datatypes::{CFrame, Color3, Vector3};
use crate::enums::{PART_SHAPE, PartShape, ShadeEnum};

pub const MIN_PART_SIZE: f32 = 0.001;

#[derive(Clone)]
pub struct BasePartState {
    pub cframe: CFrame,
    pub size: Vector3,
    pub color: Color3,
    pub transparency: f32,
    pub anchored: bool,
    pub locked: bool,
    pub can_collide: bool,
    pub can_touch: bool,
    pub can_query: bool,
    pub collision_group: String,
    pub cast_shadow: bool,
    pub material: WeakInstance,
    pub velocity: Vector3,
    pub shape: PartShape,
    pub force: Vector3,
    pub pivot: CFrame,
    pub impulse: Vector3,
    pub angular_impulse: Vector3,
    pub use_part_color: bool,
    pub mesh_id: String,
    pub mesh_hold: Option<std::sync::Arc<crate::mesh::MeshHold>>,
    pub texture_id: String,
    pub mesh_size: Vector3,
}

impl Default for BasePartState {
    fn default() -> Self {
        Self {
            cframe: CFrame::IDENTITY,
            size: Vector3::new(4.0, 1.0, 2.0),
            color: Color3::MEDIUM_STONE_GREY,
            transparency: 0.0,
            anchored: false,
            locked: false,
            can_collide: true,
            can_touch: true,
            can_query: true,
            collision_group: String::from(super::collision::DEFAULT_GROUP),
            cast_shadow: true,
            material: WeakInstance::new(),
            velocity: Vector3::ZERO,
            shape: PartShape::Block,
            force: Vector3::ZERO,
            pivot: CFrame::IDENTITY,
            impulse: Vector3::ZERO,
            angular_impulse: Vector3::ZERO,
            use_part_color: false,
            mesh_id: String::new(),
            mesh_hold: None,
            texture_id: String::new(),
            mesh_size: Vector3::ZERO,
        }
    }
}

impl BasePartState {
    pub fn material(&self) -> Option<Instance> {
        self.material.upgrade().filter(|material| !material.is_destroyed())
    }

    pub fn world_pivot(&self) -> CFrame {
        self.cframe * self.pivot
    }

    pub fn set_mesh_id(&mut self, id: String) {
        self.mesh_hold = crate::mesh::hold_mesh(&id);
        self.mesh_id = id;
    }
}

impl TrackedState for BasePartState {
    fn changed_properties(before: &Self, after: &Self) -> Vec<&'static str> {
        let mut changed = Vec::new();
        if before.cframe != after.cframe {
            changed.push("CFrame");
            if before.cframe.position != after.cframe.position {
                changed.push("Position");
            }
            if before.cframe.rotation != after.cframe.rotation {
                changed.push("Orientation");
            }
        }
        let checks: [(&'static str, bool); 19] = [
            ("Size", before.size != after.size),
            ("Locked", before.locked != after.locked),
            ("Color", before.color != after.color),
            ("Transparency", before.transparency != after.transparency),
            ("Anchored", before.anchored != after.anchored),
            ("CanCollide", before.can_collide != after.can_collide),
            ("CanTouch", before.can_touch != after.can_touch),
            ("CanQuery", before.can_query != after.can_query),
            ("CollisionGroup", before.collision_group != after.collision_group),
            ("CastShadow", before.cast_shadow != after.cast_shadow),
            ("Material", before.material() != after.material()),
            ("AssemblyLinearVelocity", before.velocity != after.velocity),
            ("Shape", before.shape != after.shape),
            ("Force", before.force != after.force),
            ("Pivot", before.pivot != after.pivot),
            ("UsePartColor", before.use_part_color != after.use_part_color),
            ("MeshId", before.mesh_id != after.mesh_id),
            ("TextureId", before.texture_id != after.texture_id),
            ("MeshSize", before.mesh_size != after.mesh_size),
        ];
        changed.extend(checks.into_iter().filter(|(_, differs)| *differs).map(|(name, _)| name));
        changed
    }
}

pub fn set_part_cframe(instance: &Instance, cframe: CFrame) -> Result<(), InstanceError> {
    let cframe = cframe
        .rigid()
        .ok_or_else(|| InstanceError::InvalidValue(String::from("CFrame has NaN or infinite components, or a rotation that has collapsed")))?;
    let previous = instance
        .with_state_mut(|state: &mut BasePartState| std::mem::replace(&mut state.cframe, cframe))
        .ok_or_else(|| InstanceError::InvalidValue(format!("{} is not a BasePart", instance.class_name())))?;
    if instance.child_count() > 0 {
        move_attached(instance, cframe * previous.inverse());
    }
    Ok(())
}

pub fn move_attached(instance: &Instance, delta: CFrame) {
    if delta == CFrame::IDENTITY {
        return;
    }
    let Some(delta) = delta.rigid() else {
        return;
    };
    for descendant in instance.descendants() {
        if descendant.is_a(BASE_PART.name) {
            descendant.update_state(|state: &mut BasePartState| {
                if let Some(moved) = (delta * state.cframe).rigid() {
                    state.cframe = moved;
                }
            });
        }
    }
}

fn part<R>(instance: &Instance, reader: impl FnOnce(&BasePartState) -> R) -> R {
    read(instance, reader)
}

fn orientation_degrees(cframe: &CFrame) -> Vector3 {
    let (rx, ry, rz) = cframe.to_orientation();
    Vector3::new(rx.to_degrees(), ry.to_degrees(), rz.to_degrees())
}

pub fn cframe_from_orientation(position: Vector3, degrees: Vector3) -> CFrame {
    CFrame::from_euler_angles_yxz(degrees.x.to_radians(), degrees.y.to_radians(), degrees.z.to_radians()).with_position(position)
}

fn clamp_size(size: Vector3) -> Vector3 {
    Vector3::new(size.x.max(MIN_PART_SIZE), size.y.max(MIN_PART_SIZE), size.z.max(MIN_PART_SIZE))
}

pub static BASE_PART: ClassDescriptor = ClassDescriptor {
    name: "BasePart",
    superclass: Some(&BASE_INSTANCE),
    is_abstract: true,
    meta: ClassMeta::new("🧱"),
    properties: &[
        PropertyDescriptor {
            name: "CFrame",
            kind: PropertyKind::CFrame,
            category: "Transform",
            read_only: false,
            serialized: true,
            get: |instance| Variant::CFrame(part(instance, |state| state.cframe)),
            set: Some(|instance, value| set_part_cframe(instance, value.cframe_value()?)),
        },
        PropertyDescriptor {
            name: "Position",
            kind: PropertyKind::Vector3,
            category: "Transform",
            read_only: false,
            serialized: false,
            get: |instance| Variant::Vector3(part(instance, |state| state.cframe.position())),
            set: Some(|instance, value| {
                let position = value.vector3_value()?;
                let cframe = part(instance, |state| state.cframe.with_position(position));
                set_part_cframe(instance, cframe)
            }),
        },
        PropertyDescriptor {
            name: "Orientation",
            kind: PropertyKind::Vector3,
            category: "Transform",
            read_only: false,
            serialized: false,
            get: |instance| Variant::Vector3(part(instance, |state| orientation_degrees(&state.cframe))),
            set: Some(|instance, value| {
                let degrees = value.vector3_value()?;
                let position = part(instance, |state| state.cframe.position());
                set_part_cframe(instance, cframe_from_orientation(position, degrees))
            }),
        },
        PropertyDescriptor {
            name: "Pivot",
            kind: PropertyKind::CFrame,
            category: "Transform",
            read_only: false,
            serialized: true,
            get: |instance| Variant::CFrame(part(instance, |state| state.pivot)),
            set: Some(|instance, value| {
                let pivot = value.cframe_value()?;
                write(instance, |state: &mut BasePartState| state.pivot = pivot)
            }),
        },
        PropertyDescriptor {
            name: "Size",
            kind: PropertyKind::Vector3,
            category: "Transform",
            read_only: false,
            serialized: true,
            get: |instance| Variant::Vector3(part(instance, |state| state.size)),
            set: Some(|instance, value| {
                let size = clamp_size(value.vector3_value()?);
                let previous = part(instance, |state| state.size);
                write(instance, |state: &mut BasePartState| state.size = size)?;
                if instance.class_name() == UNION.name {
                    scale_union_sources(instance, previous, size);
                }
                Ok(())
            }),
        },
        PropertyDescriptor {
            name: "Color",
            kind: PropertyKind::Color3,
            category: "Appearance",
            read_only: false,
            serialized: true,
            get: |instance| Variant::Color3(part(instance, |state| state.color)),
            set: Some(|instance, value| {
                let color = value.color3_value()?;
                write(instance, |state: &mut BasePartState| state.color = color)
            }),
        },
        PropertyDescriptor {
            name: "Transparency",
            kind: PropertyKind::Number,
            category: "Appearance",
            read_only: false,
            serialized: true,
            get: |instance| Variant::Number(part(instance, |state| state.transparency) as f64),
            set: Some(|instance, value| {
                let transparency = value.number_value()?.clamp(0.0, 1.0) as f32;
                write(instance, |state: &mut BasePartState| state.transparency = transparency)
            }),
        },
        PropertyDescriptor {
            name: "Material",
            kind: PropertyKind::Instance("Material"),
            category: "Appearance",
            read_only: false,
            serialized: true,
            get: |instance| Variant::Instance(part(instance, |state| state.material())),
            set: Some(|instance, value| {
                let material = value.instance_value()?;
                write(instance, |state: &mut BasePartState| {
                    state.material = material.as_ref().map(Instance::downgrade).unwrap_or_default();
                })
            }),
        },
        PropertyDescriptor {
            name: "CastShadow",
            kind: PropertyKind::Bool,
            category: "Appearance",
            read_only: false,
            serialized: true,
            get: |instance| Variant::Bool(part(instance, |state| state.cast_shadow)),
            set: Some(|instance, value| {
                let cast = value.bool_value()?;
                write(instance, |state: &mut BasePartState| state.cast_shadow = cast)
            }),
        },
        PropertyDescriptor {
            name: "Anchored",
            kind: PropertyKind::Bool,
            category: "Physics",
            read_only: false,
            serialized: true,
            get: |instance| Variant::Bool(part(instance, |state| state.anchored)),
            set: Some(|instance, value| {
                let anchored = value.bool_value()?;
                write(instance, |state: &mut BasePartState| state.anchored = anchored)
            }),
        },
        PropertyDescriptor {
            name: "Locked",
            kind: PropertyKind::Bool,
            category: "Behavior",
            read_only: false,
            serialized: true,
            get: |instance| Variant::Bool(part(instance, |state| state.locked)),
            set: Some(|instance, value| {
                let locked = value.bool_value()?;
                write(instance, |state: &mut BasePartState| state.locked = locked)
            }),
        },
        PropertyDescriptor {
            name: "CanCollide",
            kind: PropertyKind::Bool,
            category: "Physics",
            read_only: false,
            serialized: true,
            get: |instance| Variant::Bool(part(instance, |state| state.can_collide)),
            set: Some(|instance, value| {
                let collide = value.bool_value()?;
                write(instance, |state: &mut BasePartState| state.can_collide = collide)
            }),
        },
        PropertyDescriptor {
            name: "CanTouch",
            kind: PropertyKind::Bool,
            category: "Physics",
            read_only: false,
            serialized: true,
            get: |instance| Variant::Bool(part(instance, |state| state.can_touch)),
            set: Some(|instance, value| {
                let touch = value.bool_value()?;
                write(instance, |state: &mut BasePartState| state.can_touch = touch)
            }),
        },
        PropertyDescriptor {
            name: "CanQuery",
            kind: PropertyKind::Bool,
            category: "Physics",
            read_only: false,
            serialized: true,
            get: |instance| Variant::Bool(part(instance, |state| state.can_query)),
            set: Some(|instance, value| {
                let query = value.bool_value()?;
                write(instance, |state: &mut BasePartState| state.can_query = query)
            }),
        },
        PropertyDescriptor {
            name: "CollisionGroup",
            kind: PropertyKind::String,
            category: "Physics",
            read_only: false,
            serialized: true,
            get: |instance| Variant::String(part(instance, |state| state.collision_group.clone())),
            set: Some(|instance, value| {
                let group = value.string_value()?.trim().to_string();
                let group = if group.is_empty() { String::from(super::collision::DEFAULT_GROUP) } else { group };
                super::collision::validate_group_name(&group)?;
                write(instance, |state: &mut BasePartState| state.collision_group = group)
            }),
        },
        PropertyDescriptor {
            name: "AssemblyLinearVelocity",
            kind: PropertyKind::Vector3,
            category: "Physics",
            read_only: false,
            serialized: false,
            get: |instance| Variant::Vector3(part(instance, |state| state.velocity)),
            set: Some(|instance, value| {
                let velocity = value.vector3_value()?;
                write(instance, |state: &mut BasePartState| state.velocity = velocity)
            }),
        },
        PropertyDescriptor {
            name: "Force",
            kind: PropertyKind::Vector3,
            category: "Physics",
            read_only: false,
            serialized: true,
            get: |instance| Variant::Vector3(part(instance, |state| state.force)),
            set: Some(|instance, value| {
                let force = value.vector3_value()?;
                write(instance, |state: &mut BasePartState| state.force = force)
            }),
        },
    ],
    new_state: || Box::new(BasePartState::default()),
};

pub static PART: ClassDescriptor = ClassDescriptor {
    name: "Part",
    superclass: Some(&BASE_PART),
    is_abstract: false,
    meta: ClassMeta::new("🧱").creatable("Parts"),
    properties: &[PropertyDescriptor {
        name: "Shape",
        kind: PropertyKind::Enum(&PART_SHAPE),
        category: "Appearance",
        read_only: false,
        serialized: true,
        get: |instance| Variant::Enum(part(instance, |state| state.shape.to_item())),
        set: Some(|instance, value| {
            let item = value.enum_value()?;
            let shape = PartShape::from_item(item).ok_or_else(|| InstanceError::InvalidValue(format!("{item} is not a PartShape")))?;
            write(instance, |state: &mut BasePartState| state.shape = shape)
        }),
    }],
    new_state: || Box::new(BasePartState::default()),
};

pub static MESH_PART: ClassDescriptor = ClassDescriptor {
    name: "MeshPart",
    superclass: Some(&BASE_PART),
    is_abstract: false,
    meta: ClassMeta::new("🗿").creatable("Parts"),
    properties: &[
        PropertyDescriptor {
            name: "MeshId",
            kind: PropertyKind::Asset(super::AssetFilter::Mesh),
            category: "Mesh",
            read_only: false,
            serialized: true,
            get: |instance| Variant::String(part(instance, |state| state.mesh_id.clone())),
            set: Some(|instance, value| {
                let id = match value {
                    Variant::Nil => String::new(),
                    other => other.string_value()?.trim().replace('\\', "/"),
                };
                write(instance, |state: &mut BasePartState| {
                    if state.mesh_id != id {
                        state.set_mesh_id(id);
                        state.mesh_size = Vector3::ZERO;
                    }
                })
            }),
        },
        super::props::asset_property!(BasePartState, "TextureId", "Mesh", texture_id, Image),
        PropertyDescriptor {
            name: "MeshSize",
            kind: PropertyKind::Vector3,
            category: "Mesh",
            read_only: true,
            serialized: true,
            get: |instance| Variant::Vector3(part(instance, |state| state.mesh_size)),
            set: Some(|instance, value| {
                let size = value.vector3_value()?;
                write(instance, |state: &mut BasePartState| state.mesh_size = size)
            }),
        },
    ],
    new_state: || Box::new(BasePartState::default()),
};

#[derive(Clone)]
pub struct ModelState {
    pub primary_part: WeakInstance,
    pub world_pivot: Option<CFrame>,
    pub scale: f32,
    pub nanite: Option<Box<super::nanite::NaniteGroupState>>,
    pub overlap: Option<Box<super::overlap::OverlapBoxState>>,
    pub layer: Option<Box<super::overlap::LayerState>>,
}

impl Default for ModelState {
    fn default() -> Self {
        Self { primary_part: WeakInstance::new(), world_pivot: None, scale: 1.0, nanite: None, overlap: None, layer: None }
    }
}

impl TrackedState for ModelState {
    fn changed_properties(before: &Self, after: &Self) -> Vec<&'static str> {
        let mut changed = Vec::new();
        if before.primary_part.upgrade() != after.primary_part.upgrade() {
            changed.push("PrimaryPart");
        }
        if before.world_pivot != after.world_pivot {
            changed.push("WorldPivot");
            if after.layer.is_some() {
                changed.push("CFrame");
                changed.push("Position");
            }
        }
        if before.scale != after.scale {
            changed.push("Scale");
        }
        if let (Some(before), Some(after)) = (&before.nanite, &after.nanite) {
            changed.extend(<super::nanite::NaniteGroupState as TrackedState>::changed_properties(before, after));
        }
        if let (Some(before), Some(after)) = (&before.overlap, &after.overlap) {
            changed.extend(<super::overlap::OverlapBoxState as TrackedState>::changed_properties(before, after));
        }
        if let (Some(before), Some(after)) = (&before.layer, &after.layer) {
            changed.extend(<super::overlap::LayerState as TrackedState>::changed_properties(before, after));
        }
        changed
    }
}

fn model_handle(instance: &Instance) -> Result<Model, InstanceError> {
    instance.cast::<Model>().ok_or_else(|| InstanceError::InvalidValue(format!("{} is not a Model", instance.class_name())))
}

pub static MODEL: ClassDescriptor = ClassDescriptor {
    name: "Model",
    superclass: Some(&BASE_INSTANCE),
    is_abstract: false,
    meta: ClassMeta::new("📦").creatable("Containers"),
    properties: &[
        PropertyDescriptor {
            name: "PrimaryPart",
            kind: PropertyKind::Instance("BasePart"),
            category: "Model",
            read_only: false,
            serialized: true,
            get: |instance| Variant::Instance(read(instance, |state: &ModelState| state.primary_part.upgrade().filter(|part| !part.is_destroyed()))),
            set: Some(|instance, value| {
                let target = value.instance_value()?;
                if let Some(target) = &target
                    && !target.is_a(BASE_PART.name)
                {
                    return Err(InstanceError::InvalidValue(String::from("PrimaryPart must be a BasePart")));
                }
                write(instance, |state: &mut ModelState| state.primary_part = target.as_ref().map(Instance::downgrade).unwrap_or_default())
            }),
        },
        PropertyDescriptor {
            name: "Scale",
            kind: PropertyKind::Number,
            category: "Transform",
            read_only: false,
            serialized: true,
            get: |instance| Variant::Number(read(instance, |state: &ModelState| state.scale) as f64),
            set: Some(|instance, value| {
                let scale = value.number_value()? as f32;
                model_handle(instance)?.scale_to(scale);
                Ok(())
            }),
        },
        PropertyDescriptor {
            name: "WorldPivot",
            kind: PropertyKind::CFrame,
            category: "Pivot",
            read_only: false,
            serialized: true,
            get: |instance| Variant::CFrame(model_handle(instance).map(|model| model.pivot()).unwrap_or(CFrame::IDENTITY)),
            set: Some(|instance, value| {
                let pivot = value.cframe_value()?;
                write(instance, |state: &mut ModelState| state.world_pivot = Some(pivot))
            }),
        },
    ],
    new_state: || Box::new(ModelState::default()),
};

pub static UNION: ClassDescriptor = ClassDescriptor {
    name: "Union",
    superclass: Some(&BASE_PART),
    is_abstract: false,
    meta: ClassMeta::new("🧩"),
    properties: &[PropertyDescriptor {
        name: "UsePartColor",
        kind: PropertyKind::Bool,
        category: "Appearance",
        read_only: false,
        serialized: true,
        get: |instance| Variant::Bool(part(instance, |state| state.use_part_color)),
        set: Some(|instance, value| {
            let flag = value.bool_value()?;
            write(instance, |state: &mut BasePartState| state.use_part_color = flag)
        }),
    }],
    new_state: || Box::new(BasePartState::default()),
};

fn axis_scale(rotation: &bevy::math::Mat3, factor: bevy::math::Vec3) -> bevy::math::Vec3 {
    let column = |index: usize| {
        let axis = rotation.col(index);
        ((axis.x * factor.x).powi(2) + (axis.y * factor.y).powi(2) + (axis.z * factor.z).powi(2)).sqrt()
    };
    bevy::math::Vec3::new(column(0), column(1), column(2))
}

pub fn scale_union_sources(union: &Instance, previous: Vector3, size: Vector3) {
    let factor = bevy::math::Vec3::new(size.x / previous.x.max(MIN_PART_SIZE), size.y / previous.y.max(MIN_PART_SIZE), size.z / previous.z.max(MIN_PART_SIZE));
    if (factor - bevy::math::Vec3::ONE).abs().max_element() < 1e-6 {
        return;
    }
    let frame = part(union, |state| state.cframe);
    let inverse = frame.inverse();
    for source in union.descendants() {
        if !source.is_a(BASE_PART.name) {
            continue;
        }
        source.update_state(|state: &mut BasePartState| {
            let local = inverse * state.cframe;
            let position = local.position * factor;
            let scale = axis_scale(&local.rotation, factor);
            state.cframe = frame * CFrame::from_parts(position, local.rotation);
            state.size = clamp_size(Vector3::new(state.size.x * scale.x, state.size.y * scale.y, state.size.z * scale.z));
        });
    }
}

pub fn union_ancestor(instance: &Instance) -> Option<Instance> {
    instance.ancestors().filter(|ancestor| ancestor.class_name() == UNION.name).last()
}

pub fn bounding_box(parts: &[BasePart]) -> Option<(Vector3, Vector3)> {
    let mut min = bevy::math::Vec3::splat(f32::INFINITY);
    let mut max = bevy::math::Vec3::splat(f32::NEG_INFINITY);
    for part in parts {
        let (cframe, size) = part.read(|state| (state.cframe, state.size));
        let half = size.to_vec3() * 0.5;
        for corner in 0..8 {
            let local = bevy::math::Vec3::new(
                if corner & 1 == 0 { -half.x } else { half.x },
                if corner & 2 == 0 { -half.y } else { half.y },
                if corner & 4 == 0 { -half.z } else { half.z },
            );
            let world = cframe.position + cframe.rotation * local;
            min = min.min(world);
            max = max.max(world);
        }
    }
    min.x.is_finite().then(|| (Vector3::from_vec3((min + max) * 0.5), Vector3::from_vec3(max - min)))
}

pub fn create_union(sources: &[BasePart]) -> Result<Union, InstanceError> {
    let primary = sources.first().ok_or_else(|| InstanceError::InvalidValue(String::from("Union needs at least one part")))?;
    let (center, size) = bounding_box(sources).ok_or_else(|| InstanceError::InvalidValue(String::from("Union needs parts")))?;
    let union = Union::wrap_unchecked(Instance::new_of(&UNION));
    let (color, anchored, material, can_collide) = primary.read(|state| (state.color, state.anchored, state.material.clone(), state.can_collide));
    union.update(|state| {
        state.cframe = CFrame::new(center);
        state.size = size;
        state.color = color;
        state.anchored = anchored || sources.iter().any(BasePart::anchored);
        state.material = material;
        state.can_collide = can_collide;
    });
    union.set_parent(primary.parent().as_ref())?;
    for source in sources {
        source.set_parent(Some(union.instance()))?;
    }
    Ok(union)
}

pub fn separate_union(union: &Union) -> Result<Vec<BasePart>, InstanceError> {
    let parent = union.parent();
    let sources: Vec<BasePart> = union.children().iter().filter_map(|child| child.cast::<BasePart>()).collect();
    for source in &sources {
        source.set_parent(parent.as_ref())?;
    }
    union.set_parent(None)?;
    Ok(sources)
}

#[derive(Clone, PartialEq)]
pub struct MaterialState {
    pub color: Color3,
    pub roughness: f32,
    pub metalness: f32,
    pub emissive: Color3,
    pub emissive_strength: f32,
    pub color_map: String,
    pub normal_map: String,
    pub roughness_map: String,
    pub metalness_map: String,
    pub height_map: String,
    pub height_scale: f32,
    pub occlusion_map: String,
    pub emissive_map: String,
    pub shader: String,
    pub repeat: f32,
    pub color_mode: crate::enums::MaterialColorMode,
    pub mapping: crate::enums::TextureMapping,
    pub pattern: crate::enums::MaterialPattern,
    pub random_offset: bool,
    pub random_rotation: bool,
    pub transmission: f32,
    pub ior: f32,
    pub thickness: f32,
    pub attenuation_color: Color3,
    pub attenuation_distance: f32,
    pub glow: f32,
    pub parameters: crate::shading::parameters::ShaderParameters,
    pub textures: crate::shading::parameters::ShaderTextures,
}

pub const EMISSIVE_KNEE: f32 = 250.0;

pub fn emissive_luminance(strength: f32) -> f32 {
    let strength = strength.max(0.0);
    strength * EMISSIVE_KNEE / (EMISSIVE_KNEE + strength)
}

impl MaterialState {
    pub fn emits(&self) -> bool {
        self.emissive_strength > 0.0 && (self.emissive.r > 0.0 || self.emissive.g > 0.0 || self.emissive.b > 0.0)
    }
}

impl Default for MaterialState {
    fn default() -> Self {
        Self {
            color: Color3::WHITE,
            roughness: 0.5,
            metalness: 0.0,
            emissive: Color3::BLACK,
            emissive_strength: 0.0,
            color_map: String::new(),
            normal_map: String::new(),
            roughness_map: String::new(),
            metalness_map: String::new(),
            height_map: String::new(),
            height_scale: 0.05,
            occlusion_map: String::new(),
            emissive_map: String::new(),
            shader: String::new(),
            repeat: 1.0,
            color_mode: crate::enums::MaterialColorMode::Multiply,
            mapping: crate::enums::TextureMapping::Tiled,
            pattern: crate::enums::MaterialPattern::Regular,
            random_offset: true,
            random_rotation: false,
            transmission: 0.0,
            ior: 1.5,
            thickness: 0.5,
            attenuation_color: Color3::WHITE,
            attenuation_distance: 0.0,
            glow: 0.0,
            parameters: Default::default(),
            textures: Default::default(),
        }
    }
}

impl TrackedState for MaterialState {
    fn changed_properties(before: &Self, after: &Self) -> Vec<&'static str> {
        let same = before.color == after.color
            && before.roughness == after.roughness
            && before.metalness == after.metalness
            && before.emissive == after.emissive
            && before.emissive_strength == after.emissive_strength
            && before.color_map == after.color_map
            && before.normal_map == after.normal_map
            && before.roughness_map == after.roughness_map
            && before.metalness_map == after.metalness_map
            && before.height_map == after.height_map
            && before.height_scale == after.height_scale
            && before.occlusion_map == after.occlusion_map
            && before.emissive_map == after.emissive_map
            && before.shader == after.shader
            && before.repeat == after.repeat
            && before.color_mode == after.color_mode
            && before.mapping == after.mapping
            && before.pattern == after.pattern
            && before.random_offset == after.random_offset
            && before.random_rotation == after.random_rotation
            && before.transmission == after.transmission
            && before.ior == after.ior
            && before.thickness == after.thickness
            && before.attenuation_color == after.attenuation_color
            && before.attenuation_distance == after.attenuation_distance
            && before.glow == after.glow;
        if same { Vec::new() } else { vec!["Appearance"] }
    }
}

macro_rules! material_number {
    ($name:literal, $field:ident, $category:literal, $min:expr, $max:expr) => {
        PropertyDescriptor {
            name: $name,
            kind: PropertyKind::Number,
            category: $category,
            read_only: false,
            serialized: true,
            get: |instance| Variant::Number(read(instance, |state: &MaterialState| state.$field) as f64),
            set: Some(|instance, value| {
                let number = (value.number_value()? as f32).clamp($min, $max);
                write(instance, |state: &mut MaterialState| state.$field = number)
            }),
        }
    };
}

macro_rules! material_color {
    ($name:literal, $field:ident) => {
        PropertyDescriptor {
            name: $name,
            kind: PropertyKind::Color3,
            category: "Surface",
            read_only: false,
            serialized: true,
            get: |instance| Variant::Color3(read(instance, |state: &MaterialState| state.$field)),
            set: Some(|instance, value| {
                let color = value.color3_value()?;
                write(instance, |state: &mut MaterialState| state.$field = color)
            }),
        }
    };
}

macro_rules! material_map {
    ($name:literal, $field:ident) => {
        super::props::asset_property!(MaterialState, $name, "Maps", $field, Image)
    };
}

pub static MATERIAL: ClassDescriptor = ClassDescriptor {
    name: "Material",
    superclass: Some(&BASE_INSTANCE),
    is_abstract: false,
    meta: ClassMeta::new("🎨").creatable("Rendering"),
    properties: &[
        material_color!("Color", color),
        super::props::enum_property!(MaterialState, "ColorMode", "Surface", color_mode, crate::enums::MaterialColorMode, crate::enums::MATERIAL_COLOR_MODE),
        material_number!("Roughness", roughness, "Surface", 0.0, 1.0),
        material_number!("Metalness", metalness, "Surface", 0.0, 1.0),
        material_color!("Emissive", emissive),
        material_number!("EmissiveStrength", emissive_strength, "Surface", 0.0, 1000.0),
        material_number!("Glow", glow, "Surface", 0.0, 10.0),
        material_number!("Transmission", transmission, "Transmission", 0.0, 1.0),
        material_number!("IOR", ior, "Transmission", 1.0, 3.0),
        material_number!("Thickness", thickness, "Transmission", 0.0, 100.0),
        super::props::color_property!(MaterialState, "AttenuationColor", "Transmission", attenuation_color),
        material_number!("AttenuationDistance", attenuation_distance, "Transmission", 0.0, 10000.0),
        material_map!("ColorMap", color_map),
        material_map!("NormalMap", normal_map),
        material_map!("RoughnessMap", roughness_map),
        material_map!("MetalnessMap", metalness_map),
        material_map!("HeightMap", height_map),
        material_number!("HeightScale", height_scale, "Maps", 0.0, 1.0),
        super::props::enum_property!(MaterialState, "Mapping", "Maps", mapping, crate::enums::TextureMapping, crate::enums::TEXTURE_MAPPING),
        material_number!("Repeat", repeat, "Maps", 0.01, 1000.0),
        super::props::enum_property!(MaterialState, "Pattern", "Maps", pattern, crate::enums::MaterialPattern, crate::enums::MATERIAL_PATTERN),
        super::props::bool_property!(MaterialState, "RandomOffset", "Maps", random_offset),
        super::props::bool_property!(MaterialState, "RandomRotation", "Maps", random_rotation),
        material_map!("OcclusionMap", occlusion_map),
        material_map!("EmissiveMap", emissive_map),
        super::props::asset_property!(MaterialState, "Shader", "Shader", shader, Shader),
    ],
    new_state: || Box::new(MaterialState::default()),
};

#[derive(Clone)]
pub struct WeldState {
    pub part0: WeakInstance,
    pub part1: WeakInstance,
    pub c0: CFrame,
    pub c1: CFrame,
    pub enabled: bool,
}

impl Default for WeldState {
    fn default() -> Self {
        Self { part0: WeakInstance::new(), part1: WeakInstance::new(), c0: CFrame::IDENTITY, c1: CFrame::IDENTITY, enabled: true }
    }
}

impl WeldState {
    pub fn parts(&self) -> Option<(Instance, Instance)> {
        let part0 = self.part0.upgrade().filter(|part| !part.is_destroyed())?;
        let part1 = self.part1.upgrade().filter(|part| !part.is_destroyed())?;
        (part0 != part1).then_some((part0, part1))
    }
}

impl TrackedState for WeldState {
    fn changed_properties(before: &Self, after: &Self) -> Vec<&'static str> {
        let mut changed = Vec::new();
        if before.part0.upgrade() != after.part0.upgrade() {
            changed.push("Part0");
        }
        if before.part1.upgrade() != after.part1.upgrade() {
            changed.push("Part1");
        }
        if before.c0 != after.c0 {
            changed.push("C0");
        }
        if before.c1 != after.c1 {
            changed.push("C1");
        }
        if before.enabled != after.enabled {
            changed.push("Enabled");
        }
        changed
    }
}

fn capture_offset(instance: &Instance) {
    let parts = read(instance, |state: &WeldState| state.parts());
    if let Some((part0, part1)) = parts {
        let offset = part(&part0, |state| state.cframe).inverse() * part(&part1, |state| state.cframe);
        let _ = write(instance, |state: &mut WeldState| {
            state.c0 = offset;
            state.c1 = CFrame::IDENTITY;
        });
    }
}

fn weld_part(instance: &Instance, value: Variant, first: bool) -> Result<(), InstanceError> {
    let target = value.instance_value()?.map(|part| part.downgrade()).unwrap_or_default();
    write(instance, |state: &mut WeldState| {
        if first {
            state.part0 = target;
        } else {
            state.part1 = target;
        }
    })?;
    capture_offset(instance);
    Ok(())
}

pub static WELD: ClassDescriptor = ClassDescriptor {
    name: "Weld",
    superclass: Some(&BASE_INSTANCE),
    is_abstract: false,
    meta: ClassMeta::new("🔗").creatable("Constraints"),
    properties: &[
        PropertyDescriptor {
            name: "Part0",
            kind: PropertyKind::Instance("BasePart"),
            category: "Parts",
            read_only: false,
            serialized: true,
            get: |instance| Variant::Instance(read(instance, |state: &WeldState| state.part0.upgrade())),
            set: Some(|instance, value| weld_part(instance, value, true)),
        },
        PropertyDescriptor {
            name: "Part1",
            kind: PropertyKind::Instance("BasePart"),
            category: "Parts",
            read_only: false,
            serialized: true,
            get: |instance| Variant::Instance(read(instance, |state: &WeldState| state.part1.upgrade())),
            set: Some(|instance, value| weld_part(instance, value, false)),
        },
        PropertyDescriptor {
            name: "C0",
            kind: PropertyKind::CFrame,
            category: "Offsets",
            read_only: false,
            serialized: true,
            get: |instance| Variant::CFrame(read(instance, |state: &WeldState| state.c0)),
            set: Some(|instance, value| {
                let offset = value.cframe_value()?;
                write(instance, |state: &mut WeldState| state.c0 = offset)
            }),
        },
        PropertyDescriptor {
            name: "C1",
            kind: PropertyKind::CFrame,
            category: "Offsets",
            read_only: false,
            serialized: true,
            get: |instance| Variant::CFrame(read(instance, |state: &WeldState| state.c1)),
            set: Some(|instance, value| {
                let offset = value.cframe_value()?;
                write(instance, |state: &mut WeldState| state.c1 = offset)
            }),
        },
        PropertyDescriptor {
            name: "Enabled",
            kind: PropertyKind::Bool,
            category: "Behavior",
            read_only: false,
            serialized: true,
            get: |instance| Variant::Bool(read(instance, |state: &WeldState| state.enabled)),
            set: Some(|instance, value| {
                let enabled = value.bool_value()?;
                write(instance, |state: &mut WeldState| state.enabled = enabled)
            }),
        },
    ],
    new_state: || Box::new(WeldState::default()),
};

macro_rules! part_handle {
    ($handle:ident : $parent:ty => $descriptor:path) => {
        #[derive(Clone, Debug, PartialEq, Eq, Hash)]
        pub struct $handle($parent);

        impl ClassHandle for $handle {
            fn descriptor() -> &'static ClassDescriptor {
                &$descriptor
            }

            fn wrap_unchecked(instance: Instance) -> Self {
                Self(<$parent as ClassHandle>::wrap_unchecked(instance))
            }

            fn instance(&self) -> &Instance {
                self.0.instance()
            }
        }

        impl Deref for $handle {
            type Target = $parent;

            fn deref(&self) -> &$parent {
                &self.0
            }
        }
    };
}

part_handle!(BasePart: Instance => BASE_PART);
part_handle!(Part: BasePart => PART);
part_handle!(Material: Instance => MATERIAL);
part_handle!(Weld: Instance => WELD);
part_handle!(Union: BasePart => UNION);
part_handle!(MeshPart: BasePart => MESH_PART);
part_handle!(Model: Instance => MODEL);

impl MeshPart {
    pub fn new() -> Self {
        Self::wrap_unchecked(Instance::new_of(&MESH_PART))
    }

    pub fn mesh_id(&self) -> String {
        self.read(|state| state.mesh_id.clone())
    }
}

impl Default for MeshPart {
    fn default() -> Self {
        Self::new()
    }
}

impl Model {
    pub fn new() -> Self {
        Self::wrap_unchecked(Instance::new_of(&MODEL))
    }

    pub fn primary_part(&self) -> Option<BasePart> {
        self.with_state(|state: &ModelState| state.primary_part.upgrade()).flatten().filter(|part| !part.is_destroyed()).and_then(|part| part.cast())
    }

    pub fn set_primary_part(&self, part: Option<&BasePart>) {
        self.update_state(|state: &mut ModelState| state.primary_part = part.map(|part| part.downgrade()).unwrap_or_default());
    }

    pub fn parts(&self) -> Vec<BasePart> {
        self.descendants().iter().filter_map(|instance| instance.cast::<BasePart>()).collect()
    }

    pub fn top_level_parts(&self) -> Vec<BasePart> {
        let parts = self.parts();
        parts.iter().filter(|part| !parts.iter().any(|other| other != *part && part.is_descendant_of(other.instance()))).cloned().collect()
    }

    pub fn bounding_box(&self) -> Option<(Vector3, Vector3)> {
        bounding_box(&self.parts())
    }

    pub fn pivot(&self) -> CFrame {
        if let Some(region) = super::overlap::layer_region(self.instance()) {
            return region;
        }
        if let Some(primary) = self.primary_part() {
            return primary.pivot();
        }
        if let Some(pivot) = self.with_state(|state: &ModelState| state.world_pivot).flatten() {
            return pivot;
        }
        self.bounding_box().map(|(center, _)| CFrame::new(center)).unwrap_or(CFrame::IDENTITY)
    }

    pub fn set_world_pivot(&self, pivot: CFrame) {
        let Some(pivot) = pivot.rigid() else {
            return;
        };
        self.update_state(|state: &mut ModelState| state.world_pivot = Some(pivot));
    }

    pub fn pivot_to(&self, target: CFrame) {
        let Some(target) = target.rigid() else {
            return;
        };
        if super::overlap::is_layer(self.instance()) {
            self.set_world_pivot(target);
            return;
        }
        let pivot = self.pivot().rigid().unwrap_or(CFrame::new(self.pivot().position()));
        let Some(delta) = (target * pivot.inverse()).rigid() else {
            return;
        };
        super::overlap::move_regions(self.instance(), delta);
        for part in self.top_level_parts() {
            part.set_cframe(delta * part.cframe());
        }
        if self.primary_part().is_none() {
            self.set_world_pivot(target);
        }
    }

    pub fn scale(&self) -> f32 {
        self.with_state(|state: &ModelState| state.scale).unwrap_or(1.0)
    }

    pub fn scale_to(&self, scale: f32) {
        let scale = scale.max(0.001);
        let factor = scale / self.scale().max(0.001);
        if super::overlap::is_layer(self.instance()) {
            self.update_state(|state: &mut ModelState| {
                if let Some(layer) = state.layer.as_mut() {
                    layer.size = layer.size * factor;
                }
                state.scale = scale;
            });
            return;
        }
        if (factor - 1.0).abs() > 1e-6 {
            let pivot = self.pivot();
            let origin = pivot.position;
            super::overlap::scale_regions(self.instance(), origin, factor);
            for part in self.parts() {
                part.update(|state| {
                    let offset = state.cframe.position - origin;
                    state.cframe = CFrame::from_parts(origin + offset * factor, state.cframe.rotation);
                    state.size = state.size * factor;
                    state.pivot = CFrame::from_parts(state.pivot.position * factor, state.pivot.rotation);
                });
            }
            if self.primary_part().is_none() {
                self.set_world_pivot(pivot);
            }
        }
        self.update_state(|state: &mut ModelState| state.scale = scale);
    }

    pub fn extents_size(&self) -> Vector3 {
        self.oriented_bounding_box().map(|(_, size)| size).unwrap_or(Vector3::ZERO)
    }

    pub fn oriented_bounding_box(&self) -> Option<(CFrame, Vector3)> {
        let parts = self.parts();
        if parts.is_empty() {
            return None;
        }
        let rotation = self.pivot().rotation;
        let inverse = rotation.transpose();
        let mut min = bevy::math::Vec3::splat(f32::INFINITY);
        let mut max = bevy::math::Vec3::splat(f32::NEG_INFINITY);
        for part in &parts {
            let (cframe, size) = part.read(|state| (state.cframe, state.size));
            let half = size.to_vec3() * 0.5;
            for corner in 0..8 {
                let local = bevy::math::Vec3::new(
                    if corner & 1 == 0 { -half.x } else { half.x },
                    if corner & 2 == 0 { -half.y } else { half.y },
                    if corner & 4 == 0 { -half.z } else { half.z },
                );
                let aligned = inverse * (cframe.position + cframe.rotation * local);
                min = min.min(aligned);
                max = max.max(aligned);
            }
        }
        let center = rotation * ((min + max) * 0.5);
        Some((CFrame::from_parts(center, rotation), Vector3::from_vec3(max - min)))
    }
}

impl Default for Model {
    fn default() -> Self {
        Self::new()
    }
}

impl BasePart {
    pub fn read<R>(&self, reader: impl FnOnce(&BasePartState) -> R) -> R {
        self.with_state(reader).expect("BasePart instances carry BasePartState")
    }

    pub fn update<R>(&self, update: impl FnOnce(&mut BasePartState) -> R) -> R {
        self.update_state(|state: &mut BasePartState| {
            let result = update(state);
            state.size = clamp_size(state.size);
            state.transparency = state.transparency.clamp(0.0, 1.0);
            result
        })
        .expect("BasePart instances carry BasePartState")
    }

    pub fn cframe(&self) -> CFrame {
        self.read(|state| state.cframe)
    }

    pub fn set_cframe(&self, cframe: CFrame) {
        let Some(cframe) = cframe.rigid() else {
            return;
        };
        let previous = self.update(|state| std::mem::replace(&mut state.cframe, cframe));
        if self.instance().child_count() > 0 {
            move_attached(self.instance(), cframe * previous.inverse());
        }
    }

    pub fn position(&self) -> Vector3 {
        self.read(|state| state.cframe.position())
    }

    pub fn set_position(&self, position: Vector3) {
        self.set_cframe(self.cframe().with_position(position));
    }

    pub fn size(&self) -> Vector3 {
        self.read(|state| state.size)
    }

    pub fn set_size(&self, size: Vector3) {
        self.update(|state| state.size = size);
    }

    pub fn color(&self) -> Color3 {
        self.read(|state| state.color)
    }

    pub fn set_color(&self, color: Color3) {
        self.update(|state| state.color = color);
    }

    pub fn anchored(&self) -> bool {
        self.read(|state| state.anchored)
    }

    pub fn locked(&self) -> bool {
        self.read(|state| state.locked)
    }

    pub fn set_locked(&self, locked: bool) {
        self.update(|state| state.locked = locked);
    }

    pub fn set_anchored(&self, anchored: bool) {
        self.update(|state| state.anchored = anchored);
    }

    pub fn material(&self) -> Option<Material> {
        self.read(BasePartState::material).and_then(|material| material.cast())
    }

    pub fn pivot(&self) -> CFrame {
        self.read(BasePartState::world_pivot)
    }

    pub fn pivot_to(&self, target: CFrame) {
        let Some(target) = target.rigid() else {
            return;
        };
        let offset = self.read(|state| state.pivot).rigid().unwrap_or(CFrame::IDENTITY);
        self.set_cframe(target * offset.inverse());
    }

    pub fn force(&self) -> Vector3 {
        self.read(|state| state.force)
    }

    pub fn set_force(&self, force: Vector3) {
        self.update(|state| state.force = force);
    }

    pub fn apply_impulse(&self, impulse: Vector3) {
        let _ = self.with_state_mut(|state: &mut BasePartState| state.impulse = state.impulse + impulse);
    }

    pub fn apply_angular_impulse(&self, impulse: Vector3) {
        let _ = self.with_state_mut(|state: &mut BasePartState| state.angular_impulse = state.angular_impulse + impulse);
    }

    pub fn take_angular_impulse(&self) -> Vector3 {
        self.with_state_quiet(|state: &mut BasePartState| std::mem::replace(&mut state.angular_impulse, Vector3::ZERO)).unwrap_or(Vector3::ZERO)
    }

    pub fn take_impulse(&self) -> Vector3 {
        self.with_state_quiet(|state: &mut BasePartState| std::mem::replace(&mut state.impulse, Vector3::ZERO)).unwrap_or(Vector3::ZERO)
    }

    pub fn set_material(&self, material: Option<&Material>) {
        self.update(|state| state.material = material.map(|material| material.downgrade()).unwrap_or_default());
    }
}

impl Part {
    pub fn new() -> Self {
        Self::wrap_unchecked(Instance::new_of(&PART))
    }

    pub fn shape(&self) -> PartShape {
        self.read(|state| state.shape)
    }

    pub fn set_shape(&self, shape: PartShape) {
        self.update(|state| state.shape = shape);
    }
}

impl Default for Part {
    fn default() -> Self {
        Self::new()
    }
}

impl Material {
    pub fn new() -> Self {
        Self::wrap_unchecked(Instance::new_of(&MATERIAL))
    }

    pub fn read<R>(&self, reader: impl FnOnce(&MaterialState) -> R) -> R {
        self.with_state(reader).expect("Material instances carry MaterialState")
    }

    pub fn update<R>(&self, update: impl FnOnce(&mut MaterialState) -> R) -> R {
        self.update_state(update).expect("Material instances carry MaterialState")
    }
}

impl Default for Material {
    fn default() -> Self {
        Self::new()
    }
}

impl Weld {
    pub fn new() -> Self {
        Self::wrap_unchecked(Instance::new_of(&WELD))
    }

    pub fn read<R>(&self, reader: impl FnOnce(&WeldState) -> R) -> R {
        self.with_state(reader).expect("Weld instances carry WeldState")
    }

    pub fn attach(&self, part0: &BasePart, part1: &BasePart) {
        self.update_state(|state: &mut WeldState| {
            state.part0 = part0.downgrade();
            state.part1 = part1.downgrade();
        });
        capture_offset(self.instance());
    }

    pub fn solve(&self) -> Option<(BasePart, CFrame)> {
        let (part0, part1, c0, c1, enabled) = self.read(|state| {
            let (part0, part1) = state.parts()?;
            Some((part0, part1, state.c0, state.c1, state.enabled))
        })?;
        if !enabled {
            return None;
        }
        let part0 = part0.cast::<BasePart>()?;
        let part1 = part1.cast::<BasePart>()?;
        Some((part1, part0.cframe() * c0 * c1.inverse()))
    }
}

impl Default for Weld {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn child_parts_follow_their_parent_and_welds_keep_offsets() {
        let parent = Part::new();
        let child = Part::new();
        child.set_parent(Some(parent.instance())).unwrap();
        child.set_position(Vector3::new(0.0, 2.0, 0.0));
        parent.set_property("Position", Variant::Vector3(Vector3::new(10.0, 0.0, 0.0))).unwrap();
        assert!(child.position().fuzzy_eq(Vector3::new(10.0, 2.0, 0.0), 1e-4));
        parent.set_property("Orientation", Variant::Vector3(Vector3::new(0.0, 90.0, 0.0))).unwrap();
        assert!(child.position().fuzzy_eq(Vector3::new(10.0, 2.0, 0.0), 1e-4));

        let base = Part::new();
        let attached = Part::new();
        attached.set_position(Vector3::new(0.0, 0.0, 5.0));
        let weld = Weld::new();
        weld.set_property("Part0", Variant::Instance(Some(base.instance().clone()))).unwrap();
        weld.set_property("Part1", Variant::Instance(Some(attached.instance().clone()))).unwrap();
        base.set_position(Vector3::new(3.0, 0.0, 0.0));
        let (target, cframe) = weld.solve().unwrap();
        assert_eq!(target.instance(), attached.instance());
        assert!(cframe.position().fuzzy_eq(Vector3::new(3.0, 0.0, 5.0), 1e-4));
        assert!(Part::new().set_property("Shape", Variant::String("Ball".into())).is_ok());

        let pivoted = Part::new();
        pivoted.set_property("Pivot", Variant::CFrame(CFrame::new(Vector3::new(0.0, -0.5, 0.0)))).unwrap();
        pivoted.pivot_to(CFrame::new(Vector3::new(5.0, 0.0, 0.0)));
        assert!(pivoted.position().fuzzy_eq(Vector3::new(5.0, 0.5, 0.0), 1e-4));
        assert!(pivoted.pivot().position().fuzzy_eq(Vector3::new(5.0, 0.0, 0.0), 1e-4));

        let left = Part::new();
        left.set_size(Vector3::new(2.0, 2.0, 2.0));
        left.set_position(Vector3::new(-2.0, 0.0, 0.0));
        let right = Part::new();
        right.set_size(Vector3::new(2.0, 2.0, 2.0));
        right.set_position(Vector3::new(2.0, 0.0, 0.0));
        let holder = Instance::new("Folder").unwrap();
        left.set_parent(Some(&holder)).unwrap();
        right.set_parent(Some(&holder)).unwrap();
        let union = create_union(&[(*left).clone(), (*right).clone()]).unwrap();
        assert_eq!(union.size(), Vector3::new(6.0, 2.0, 2.0));
        assert_eq!(left.parent().as_ref(), Some(union.instance()));
        union.set_property("Size", Variant::Vector3(Vector3::new(12.0, 2.0, 2.0))).unwrap();
        assert!(right.position().fuzzy_eq(Vector3::new(4.0, 0.0, 0.0), 1e-4));
        assert!(right.size().fuzzy_eq(Vector3::new(4.0, 2.0, 2.0), 1e-4));
        union.set_position(Vector3::new(0.0, 10.0, 0.0));
        assert!(left.position().fuzzy_eq(Vector3::new(-4.0, 10.0, 0.0), 1e-4));
        let separated = separate_union(&union).unwrap();
        assert_eq!(separated.len(), 2);
        assert_eq!(left.parent().as_ref(), Some(&holder));
        assert!(union.parent().is_none());

        let model = Model::new();
        let a = Part::new();
        a.set_size(Vector3::new(2.0, 2.0, 2.0));
        a.set_position(Vector3::new(-2.0, 1.0, 0.0));
        a.set_parent(Some(model.instance())).unwrap();
        let b = Part::new();
        b.set_size(Vector3::new(2.0, 2.0, 2.0));
        b.set_position(Vector3::new(2.0, 1.0, 0.0));
        b.set_parent(Some(model.instance())).unwrap();
        assert!(model.pivot().position().fuzzy_eq(Vector3::new(0.0, 1.0, 0.0), 1e-4));
        model.pivot_to(CFrame::new(Vector3::new(10.0, 1.0, 0.0)));
        assert!(a.position().fuzzy_eq(Vector3::new(8.0, 1.0, 0.0), 1e-4));
        model.set_property("Scale", Variant::Number(2.0)).unwrap();
        assert!(b.position().fuzzy_eq(Vector3::new(14.0, 1.0, 0.0), 1e-4));
        assert!(b.size().fuzzy_eq(Vector3::new(4.0, 4.0, 4.0), 1e-4));
        assert!(model.get_property("WorldPivot").unwrap().cframe_value().unwrap().position().fuzzy_eq(Vector3::new(10.0, 1.0, 0.0), 1e-4));
        model.set_property("Scale", Variant::Number(1.0)).unwrap();
        assert!(b.position().fuzzy_eq(Vector3::new(12.0, 1.0, 0.0), 1e-4));
    }
}
