use super::class::ClassMeta;
use super::classes::BASE_INSTANCE;
use super::props::{asset_property, cframe_property, state_handle, tracked_fields};
use super::{ClassDescriptor, Instance};
use crate::animation::AnimatorState;
use crate::datatypes::CFrame;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AnimationState {
    pub animation_id: String,
}

tracked_fields!(AnimationState { animation_id => "AnimationId" });

pub static ANIMATION: ClassDescriptor = ClassDescriptor {
    name: "Animation",
    superclass: Some(&BASE_INSTANCE),
    is_abstract: false,
    meta: ClassMeta::new("🎬").creatable("Animation"),
    properties: &[asset_property!(AnimationState, "AnimationId", "Animation", animation_id, Animation)],
    new_state: || Box::new(AnimationState::default()),
};

pub static ANIMATION_CONTROLLER: ClassDescriptor = ClassDescriptor {
    name: "AnimationController",
    superclass: Some(&BASE_INSTANCE),
    is_abstract: false,
    meta: ClassMeta::new("🕹").creatable("Animation").parents(&["Model"]),
    properties: &[],
    new_state: super::class::no_state,
};

pub static ANIMATOR: ClassDescriptor = ClassDescriptor {
    name: "Animator",
    superclass: Some(&BASE_INSTANCE),
    is_abstract: false,
    meta: ClassMeta::new("⏯").creatable("Animation").parents(&["AnimationController"]),
    properties: &[],
    new_state: || Box::new(AnimatorState::default()),
};

#[derive(Clone, Debug, PartialEq)]
pub struct BoneState {
    pub cframe: CFrame,
    pub transform: CFrame,
}

impl Default for BoneState {
    fn default() -> Self {
        Self { cframe: CFrame::IDENTITY, transform: CFrame::IDENTITY }
    }
}

tracked_fields!(BoneState { cframe => "CFrame", transform => "Transform" });

macro_rules! bone_world_property {
    ($name:literal, $get:expr) => {
        super::PropertyDescriptor {
            name: $name,
            kind: super::PropertyKind::CFrame,
            category: "Bone",
            read_only: true,
            serialized: false,
            get: |instance| super::Variant::CFrame($get(instance)),
            set: None,
        }
    };
}

fn bone_frames(instance: &Instance) -> (CFrame, CFrame, CFrame, CFrame) {
    let (cframe, transform) = super::classes::read(instance, |state: &BoneState| (state.cframe, state.transform));
    let parent = match instance.parent() {
        Some(parent) if parent.class_name() == "Bone" => {
            let (_, _, _, world) = bone_frames(&parent);
            world
        }
        Some(parent) => parent.cast::<super::BasePart>().map(|part| part.cframe()).unwrap_or(CFrame::IDENTITY),
        None => CFrame::IDENTITY,
    };
    (cframe, cframe * transform, parent * cframe, parent * cframe * transform)
}

pub static BONE: ClassDescriptor = ClassDescriptor {
    name: "Bone",
    superclass: Some(&BASE_INSTANCE),
    is_abstract: false,
    meta: ClassMeta::new("🦴").creatable("Animation").parents(&["BasePart", "Bone"]),
    properties: &[
        cframe_property!(BoneState, "CFrame", "Bone", cframe),
        super::PropertyDescriptor { serialized: false, ..cframe_property!(BoneState, "Transform", "Bone", transform) },
        bone_world_property!("TransformedCFrame", |instance| bone_frames(instance).1),
        bone_world_property!("WorldCFrame", |instance| bone_frames(instance).2),
        bone_world_property!("TransformedWorldCFrame", |instance| bone_frames(instance).3),
        super::PropertyDescriptor {
            name: "WorldPosition",
            kind: super::PropertyKind::Vector3,
            category: "Bone",
            read_only: true,
            serialized: false,
            get: |instance| super::Variant::Vector3(crate::datatypes::Vector3::from_vec3(bone_frames(instance).2.position)),
            set: None,
        },
    ],
    new_state: || Box::new(BoneState::default()),
};

state_handle!(Animation: Instance => ANIMATION, AnimationState, creatable);
state_handle!(Animator: Instance => ANIMATOR, AnimatorState, creatable);
state_handle!(Bone: Instance => BONE, BoneState, creatable);

pub static ANIMATION_CLASSES: [&ClassDescriptor; 4] = [&ANIMATION, &ANIMATION_CONTROLLER, &ANIMATOR, &BONE];
