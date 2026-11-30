use super::class::ClassMeta;
use super::classes::BASE_INSTANCE;
use super::props::{asset_property, bool_property, color_property, number_property, state_handle};
use super::{ClassDescriptor, Instance};
use crate::datatypes::Color3;
use crate::shading::parameters::{ShaderParameters, ShaderTextures};

#[derive(Clone, Debug, PartialEq)]
pub struct ShadableState {
    pub shader: String,
    pub enabled: bool,
    pub color: Color3,
    pub transparency: f32,
    pub inflate: f32,
    pub parameters: ShaderParameters,
    pub textures: ShaderTextures,
}

impl Default for ShadableState {
    fn default() -> Self {
        Self { shader: String::new(), enabled: true, color: Color3::WHITE, transparency: 0.0, inflate: 0.01, parameters: ShaderParameters::new(), textures: ShaderTextures::new() }
    }
}

super::props::tracked_fields!(ShadableState {
    shader => "Shader",
    enabled => "Enabled",
    color => "Color",
    transparency => "Transparency",
    inflate => "Inflate",
});

pub static SHADABLE: ClassDescriptor = ClassDescriptor {
    name: "Shadable",
    superclass: Some(&BASE_INSTANCE),
    is_abstract: false,
    meta: ClassMeta::new("✨").creatable("Rendering").parents(&["BasePart", "GuiObject", "BladeModifier"]),
    properties: &[
        asset_property!(ShadableState, "Shader", "Shader", shader, Shader),
        bool_property!(ShadableState, "Enabled", "Shader", enabled),
        color_property!(ShadableState, "Color", "Shader", color),
        number_property!(ShadableState, "Transparency", "Shader", transparency, 0.0, 1.0),
        number_property!(ShadableState, "Inflate", "Shader", inflate, 0.0, 10.0),
    ],
    new_state: || Box::new(ShadableState::default()),
};

state_handle!(Shadable: Instance => SHADABLE, ShadableState, creatable);

pub static SHADABLE_CLASSES: [&ClassDescriptor; 1] = [&SHADABLE];
