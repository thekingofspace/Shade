use super::class::ClassMeta;
use super::parts::{MODEL, ModelState};
use super::props::{state_handle, tracked_fields};
use super::{ClassDescriptor, Instance, InstanceError, PropertyDescriptor, PropertyKind, Variant, WeakInstance};
use crate::datatypes::NumberSequence;
use crate::enums::{QUALITY_FALLOFF, QualityFalloff, ShadeEnum};

pub const NANITE_GROUP_NAME: &str = "NaniteGroup";
pub const MAX_LEVELS: i32 = 8;
pub const QUALITY_ATTRIBUTE: &str = "NaniteQuality";
pub const IGNORE_ATTRIBUTE: &str = "NaniteIgnore";

#[derive(Clone, Debug, PartialEq)]
pub struct NaniteGroupState {
    pub enabled: bool,
    pub tracker: WeakInstance,
    pub update_interval: f32,
    pub manual_quality: f32,
    pub full_quality_distance: f32,
    pub lowest_quality_distance: f32,
    pub falloff: QualityFalloff,
    pub quality_curve: NumberSequence,
    pub hysteresis: f32,
    pub cull_distance: f32,
    pub primitive_distance_scale: f32,
    pub mesh_distance_scale: f32,
    pub size_factor: f32,
    pub size_reference: f32,
    pub levels: i32,
    pub minimum_quality: f32,
    pub default_quality: f32,
    pub shadow_cutoff: f32,
    pub lowest_mesh_detail: f32,
    pub face_culling: bool,
    pub affect_primitives: bool,
    pub affect_meshes: bool,
    pub use_original_hitbox: bool,
    pub collision_quality: f32,
}

impl Default for NaniteGroupState {
    fn default() -> Self {
        Self {
            enabled: true,
            tracker: WeakInstance::new(),
            update_interval: 0.25,
            manual_quality: -1.0,
            full_quality_distance: 64.0,
            lowest_quality_distance: 1024.0,
            falloff: QualityFalloff::Smooth,
            quality_curve: NumberSequence::between(1.0, 0.0),
            hysteresis: 8.0,
            cull_distance: 0.0,
            primitive_distance_scale: 1.0,
            mesh_distance_scale: 1.0,
            size_factor: 0.0,
            size_reference: 4.0,
            levels: 4,
            minimum_quality: 0.0,
            default_quality: 1.0,
            shadow_cutoff: 0.25,
            lowest_mesh_detail: 0.1,
            face_culling: true,
            affect_primitives: true,
            affect_meshes: true,
            use_original_hitbox: true,
            collision_quality: 0.5,
        }
    }
}

tracked_fields!(NaniteGroupState {
    enabled => "Enabled",
    tracker => "Tracker",
    update_interval => "UpdateInterval",
    manual_quality => "ManualQuality",
    full_quality_distance => "FullQualityDistance",
    lowest_quality_distance => "LowestQualityDistance",
    falloff => "Falloff",
    quality_curve => "QualityCurve",
    hysteresis => "Hysteresis",
    cull_distance => "CullDistance",
    primitive_distance_scale => "PrimitiveDistanceScale",
    mesh_distance_scale => "MeshDistanceScale",
    size_factor => "SizeFactor",
    size_reference => "SizeReference",
    levels => "Levels",
    minimum_quality => "MinimumQuality",
    default_quality => "DefaultQuality",
    shadow_cutoff => "ShadowCutoff",
    lowest_mesh_detail => "LowestMeshDetail",
    face_culling => "FaceCulling",
    affect_primitives => "AffectPrimitives",
    affect_meshes => "AffectMeshes",
    use_original_hitbox => "UseOriginalHitbox",
    collision_quality => "CollisionQuality",
});

pub fn read_settings<R>(instance: &Instance, reader: impl FnOnce(&NaniteGroupState) -> R) -> Option<R> {
    instance.with_state(|model: &ModelState| model.nanite.as_deref().map(reader)).flatten()
}

pub fn group_state(instance: &Instance) -> Option<NaniteGroupState> {
    read_settings(instance, Clone::clone)
}

fn settings<R>(instance: &Instance, reader: impl FnOnce(&NaniteGroupState) -> R) -> R {
    match instance.with_state(|model: &ModelState| model.nanite.is_some()) {
        Some(true) => read_settings(instance, reader).expect("checked above"),
        _ => reader(&NaniteGroupState::default()),
    }
}

fn update(instance: &Instance, writer: impl FnOnce(&mut NaniteGroupState)) -> Result<(), InstanceError> {
    super::classes::write(instance, |model: &mut ModelState| writer(model.nanite.get_or_insert_with(Default::default)))
}

macro_rules! nanite_number {
    ($name:literal, $category:literal, $field:ident, $min:expr, $max:expr) => {
        PropertyDescriptor {
            name: $name,
            kind: PropertyKind::Number,
            category: $category,
            read_only: false,
            serialized: true,
            get: |instance| Variant::Number(settings(instance, |state| state.$field) as f64),
            set: Some(|instance, value| {
                let number = value.number_value()? as f32;
                if !number.is_finite() {
                    return Err(InstanceError::InvalidValue(format!("{} must be a finite number", $name)));
                }
                let number = number.clamp($min, $max);
                update(instance, |state| state.$field = number)
            }),
        }
    };
}

macro_rules! nanite_bool {
    ($name:literal, $category:literal, $field:ident) => {
        PropertyDescriptor {
            name: $name,
            kind: PropertyKind::Bool,
            category: $category,
            read_only: false,
            serialized: true,
            get: |instance| Variant::Bool(settings(instance, |state| state.$field)),
            set: Some(|instance, value| {
                let flag = value.bool_value()?;
                update(instance, |state| state.$field = flag)
            }),
        }
    };
}

pub static NANITE_GROUP: ClassDescriptor = ClassDescriptor {
    name: NANITE_GROUP_NAME,
    superclass: Some(&MODEL),
    is_abstract: false,
    meta: ClassMeta::new("🔻").creatable("Rendering"),
    properties: &[
        nanite_bool!("Enabled", "Tracking", enabled),
        PropertyDescriptor {
            name: "Tracker",
            kind: PropertyKind::Instance("BasePart"),
            category: "Tracking",
            read_only: false,
            serialized: true,
            get: |instance| Variant::Instance(settings(instance, |state| state.tracker.upgrade()).filter(|tracker| !tracker.is_destroyed())),
            set: Some(|instance, value| {
                let target = value.instance_value()?;
                if let Some(target) = &target
                    && !target.is_a("BasePart")
                {
                    return Err(InstanceError::InvalidValue(format!("Tracker must be a BasePart, got a {}", target.class_name())));
                }
                update(instance, |state| state.tracker = target.as_ref().into())
            }),
        },
        nanite_number!("UpdateInterval", "Tracking", update_interval, 0.0, 60.0),
        nanite_number!("ManualQuality", "Tracking", manual_quality, -1.0, 1.0),
        nanite_number!("FullQualityDistance", "Distance", full_quality_distance, 0.0, 1.0e7),
        nanite_number!("LowestQualityDistance", "Distance", lowest_quality_distance, 0.0, 1.0e7),
        PropertyDescriptor {
            name: "Falloff",
            kind: PropertyKind::Enum(&QUALITY_FALLOFF),
            category: "Distance",
            read_only: false,
            serialized: true,
            get: |instance| Variant::Enum(settings(instance, |state| state.falloff).to_item()),
            set: Some(|instance, value| {
                let item = value.enum_value()?;
                let falloff = QualityFalloff::from_item(item).ok_or_else(|| InstanceError::InvalidValue(format!("{item} is not a QualityFalloff")))?;
                update(instance, |state| state.falloff = falloff)
            }),
        },
        PropertyDescriptor {
            name: "QualityCurve",
            kind: PropertyKind::NumberSequence,
            category: "Distance",
            read_only: false,
            serialized: true,
            get: |instance| Variant::NumberSequence(settings(instance, |state| state.quality_curve.clone())),
            set: Some(|instance, value| {
                let curve = value.number_sequence_value()?;
                update(instance, |state| state.quality_curve = curve)
            }),
        },
        nanite_number!("Hysteresis", "Distance", hysteresis, 0.0, 1.0e5),
        nanite_number!("CullDistance", "Distance", cull_distance, 0.0, 1.0e7),
        nanite_number!("PrimitiveDistanceScale", "Distance", primitive_distance_scale, 0.01, 100.0),
        nanite_number!("MeshDistanceScale", "Distance", mesh_distance_scale, 0.01, 100.0),
        nanite_number!("SizeFactor", "Distance", size_factor, 0.0, 4.0),
        nanite_number!("SizeReference", "Distance", size_reference, 0.01, 1.0e5),
        PropertyDescriptor {
            name: "Levels",
            kind: PropertyKind::Number,
            category: "Quality",
            read_only: false,
            serialized: true,
            get: |instance| Variant::Number(settings(instance, |state| state.levels) as f64),
            set: Some(|instance, value| {
                let number = value.number_value()?;
                let levels = if number.is_finite() { number.round().clamp(2.0, MAX_LEVELS as f64) as i32 } else { 4 };
                update(instance, |state| state.levels = levels)
            }),
        },
        nanite_number!("MinimumQuality", "Quality", minimum_quality, 0.0, 1.0),
        nanite_number!("DefaultQuality", "Quality", default_quality, 0.0, 1.0),
        nanite_number!("ShadowCutoff", "Quality", shadow_cutoff, 0.0, 1.0),
        nanite_number!("LowestMeshDetail", "Quality", lowest_mesh_detail, 0.01, 1.0),
        nanite_bool!("FaceCulling", "Members", face_culling),
        nanite_bool!("AffectPrimitives", "Members", affect_primitives),
        nanite_bool!("AffectMeshes", "Members", affect_meshes),
        nanite_bool!("UseOriginalHitbox", "Collision", use_original_hitbox),
        nanite_number!("CollisionQuality", "Collision", collision_quality, 0.0, 1.0),
    ],
    new_state: || Box::new(ModelState { nanite: Some(Box::default()), ..ModelState::default() }),
};

state_handle!(NaniteGroup: super::Model => NANITE_GROUP, ModelState, creatable);

pub static NANITE_CLASSES: [&ClassDescriptor; 1] = [&NANITE_GROUP];

pub fn is_nanite_group(instance: &Instance) -> bool {
    instance.is_a(NANITE_GROUP_NAME)
}

pub fn innermost_group(part: &Instance) -> Option<Instance> {
    part.ancestors().find(is_nanite_group)
}

pub fn ignored(part: &Instance) -> bool {
    part.attribute(IGNORE_ATTRIBUTE).is_some_and(|value| value == Variant::Bool(true))
}

pub fn quality_override(part: &Instance) -> Option<f32> {
    match part.attribute(QUALITY_ATTRIBUTE)? {
        Variant::Number(quality) if quality.is_finite() => Some((quality as f32).clamp(0.0, 1.0)),
        _ => None,
    }
}
