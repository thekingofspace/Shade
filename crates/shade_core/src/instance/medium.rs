use super::class::ClassMeta;
use super::classes::{BASE_INSTANCE, read, write};
use super::props::{asset_property, bool_property, cframe_property, color_property, int_property, number_property, state_handle, tracked_fields, vector3_property};
use super::{ClassDescriptor, Instance, PropertyDescriptor, PropertyKind, Variant};
use crate::datatypes::{CFrame, Color3, Vector3};
use crate::shading::parameters::{ShaderParameters, ShaderTextures};

pub const DEFAULT_STEPS: i32 = 48;

#[derive(Clone, Debug, PartialEq)]
pub struct EffectMediumState {
    pub cframe: CFrame,
    pub size: Vector3,
    pub shader: String,
    pub enabled: bool,
    pub color: Color3,
    pub transparency: f32,
    pub density: f32,
    pub steps: i32,
    pub parameters: ShaderParameters,
    pub textures: ShaderTextures,
}

impl Default for EffectMediumState {
    fn default() -> Self {
        Self {
            cframe: CFrame::IDENTITY,
            size: Vector3::new(8.0, 8.0, 8.0),
            shader: String::new(),
            enabled: true,
            color: Color3::WHITE,
            transparency: 0.0,
            density: 1.0,
            steps: DEFAULT_STEPS,
            parameters: ShaderParameters::new(),
            textures: ShaderTextures::new(),
        }
    }
}

tracked_fields!(EffectMediumState {
    cframe => "CFrame",
    size => "Size",
    shader => "Shader",
    enabled => "Enabled",
    color => "Color",
    transparency => "Transparency",
    density => "Density",
    steps => "Steps",
});

pub static EFFECT_MEDIUM: ClassDescriptor = ClassDescriptor {
    name: "EffectMedium",
    superclass: Some(&BASE_INSTANCE),
    is_abstract: false,
    meta: ClassMeta::new("🌫").creatable("Rendering"),
    properties: &[
        cframe_property!(EffectMediumState, "CFrame", "Transform", cframe),
        PropertyDescriptor {
            name: "Position",
            kind: PropertyKind::Vector3,
            category: "Transform",
            read_only: false,
            serialized: false,
            get: |instance| Variant::Vector3(read(instance, |state: &EffectMediumState| state.cframe.position())),
            set: Some(|instance, value| {
                let position = value.vector3_value()?;
                write(instance, |state: &mut EffectMediumState| state.cframe = state.cframe.with_position(position))
            }),
        },
        vector3_property!(EffectMediumState, "Size", "Transform", size),
        asset_property!(EffectMediumState, "Shader", "Shader", shader, Shader),
        bool_property!(EffectMediumState, "Enabled", "Shader", enabled),
        color_property!(EffectMediumState, "Color", "Shader", color),
        number_property!(EffectMediumState, "Transparency", "Shader", transparency, 0.0, 1.0),
        number_property!(EffectMediumState, "Density", "Shader", density, 0.0, 1000.0),
        int_property!(EffectMediumState, "Steps", "Shader", steps, 1, 256),
    ],
    new_state: || Box::new(EffectMediumState::default()),
};

state_handle!(EffectMedium: Instance => EFFECT_MEDIUM, EffectMediumState, creatable);

pub static MEDIUM_CLASSES: [&ClassDescriptor; 1] = [&EFFECT_MEDIUM];

pub fn world_cframe(instance: &Instance, local: CFrame) -> CFrame {
    let Some(parent) = instance.parent() else {
        return local;
    };
    if super::overlap::is_layer(&parent) {
        return local;
    }
    let base = if let Some(part) = parent.cast::<super::BasePart>() {
        Some(part.read(|state| state.cframe))
    } else if let Some(bone) = parent.cast::<crate::instance::animation::Bone>() {
        Some(crate::animation::rig::bone_world(&bone))
    } else if let Some(model) = parent.cast::<super::Model>() {
        Some(model.pivot())
    } else if parent.class_name() == "EffectMedium" {
        parent.with_state(|state: &EffectMediumState| state.cframe).map(|cframe| world_cframe(&parent, cframe))
    } else {
        None
    };
    base.map(|base| base * local).unwrap_or(local)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::instance::{ClassHandle, Part};

    #[test]
    fn media_follow_their_parent() {
        let part = Part::new();
        part.update(|state| state.cframe = CFrame::from_position(10.0, 0.0, 0.0));
        let medium = Instance::new("EffectMedium").unwrap();
        let offset = CFrame::from_position(0.0, 2.0, 0.0);
        assert_eq!(world_cframe(&medium, offset).position(), Vector3::new(0.0, 2.0, 0.0));
        medium.set_parent(Some(part.instance())).unwrap();
        assert_eq!(world_cframe(&medium, offset).position(), Vector3::new(10.0, 2.0, 0.0));
        let folder = Instance::new("Folder").unwrap();
        medium.set_parent(Some(&folder)).unwrap();
        assert_eq!(world_cframe(&medium, offset).position(), Vector3::new(0.0, 2.0, 0.0));
    }
}
