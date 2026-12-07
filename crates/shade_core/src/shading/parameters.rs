use std::collections::BTreeMap;

use crate::datatypes::{Color3, Vector2, Vector3};
use crate::instance::gui::GuiObjectState;
use crate::instance::medium::EffectMediumState;
use crate::instance::parts::MaterialState;
use crate::instance::post_volume::PostEffectState;
use crate::instance::shadable::ShadableState;
use crate::instance::{Instance, Variant};

pub const MAX_PARAMETERS: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParameterKind {
    Number,
    Bool,
    Vector2,
    Vector3,
    Color3,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShaderParameter {
    pub kind: ParameterKind,
    pub value: [f32; 4],
}

impl ParameterKind {
    pub const ALL: [ParameterKind; 5] = [ParameterKind::Number, ParameterKind::Bool, ParameterKind::Vector2, ParameterKind::Vector3, ParameterKind::Color3];

    pub fn name(self) -> &'static str {
        match self {
            ParameterKind::Number => "Number",
            ParameterKind::Bool => "Bool",
            ParameterKind::Vector2 => "Vector2",
            ParameterKind::Vector3 => "Vector3",
            ParameterKind::Color3 => "Color3",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text.trim().to_ascii_lowercase().as_str() {
            "number" | "float" | "f32" => Some(ParameterKind::Number),
            "bool" | "boolean" => Some(ParameterKind::Bool),
            "vector2" | "vec2" => Some(ParameterKind::Vector2),
            "vector3" | "vec3" => Some(ParameterKind::Vector3),
            "color3" | "color" | "colour" => Some(ParameterKind::Color3),
            _ => None,
        }
    }

    pub fn infer(name: &str, components: usize) -> Self {
        let lower = name.to_ascii_lowercase();
        let colorish = ["color", "colour", "tint"].iter().any(|word| lower.contains(word));
        match components {
            0 | 1 if colorish => ParameterKind::Color3,
            0 | 1 => ParameterKind::Number,
            2 => ParameterKind::Vector2,
            3 if colorish => ParameterKind::Color3,
            3 => ParameterKind::Vector3,
            _ if colorish => ParameterKind::Color3,
            _ => ParameterKind::Vector3,
        }
    }

    pub fn infer_from_default(name: &str, default: [f32; 4]) -> Self {
        let used = default.iter().rposition(|value| *value != 0.0).map(|index| index + 1).unwrap_or(1);
        Self::infer(name, used)
    }
}

impl ShaderParameter {
    pub fn new(kind: ParameterKind, value: [f32; 4]) -> Self {
        Self { kind, value }
    }

    pub fn to_variant(&self) -> Variant {
        let [x, y, z, _] = self.value;
        match self.kind {
            ParameterKind::Number => Variant::Number(x as f64),
            ParameterKind::Bool => Variant::Bool(x > 0.5),
            ParameterKind::Vector2 => Variant::Vector2(Vector2::new(x, y)),
            ParameterKind::Vector3 => Variant::Vector3(Vector3::new(x, y, z)),
            ParameterKind::Color3 => Variant::Color3(Color3::new(x, y, z)),
        }
    }

    pub fn from_variant(value: &Variant) -> Option<Self> {
        Some(match value {
            Variant::Number(number) => Self::new(ParameterKind::Number, [*number as f32, 0.0, 0.0, 0.0]),
            Variant::Bool(on) => Self::new(ParameterKind::Bool, [if *on { 1.0 } else { 0.0 }, 0.0, 0.0, 0.0]),
            Variant::Vector2(vector) => Self::new(ParameterKind::Vector2, [vector.x, vector.y, 0.0, 0.0]),
            Variant::Vector3(vector) => Self::new(ParameterKind::Vector3, [vector.x, vector.y, vector.z, 0.0]),
            Variant::Color3(color) => Self::new(ParameterKind::Color3, [color.r, color.g, color.b, 1.0]),
            _ => return None,
        })
    }
}

pub type ShaderParameters = BTreeMap<String, ShaderParameter>;

pub type ShaderTextures = BTreeMap<String, String>;

pub fn values_for(declared: &[(String, [f32; 4])], set: Option<&ShaderParameters>) -> [[f32; 4]; MAX_PARAMETERS] {
    let mut values = [[0.0; 4]; MAX_PARAMETERS];
    for (slot, (name, default)) in declared.iter().enumerate().take(MAX_PARAMETERS) {
        values[slot] = set.and_then(|set| set.get(name)).map(|parameter| parameter.value).unwrap_or(*default);
    }
    values
}

pub fn has_shader_data(instance: &Instance) -> bool {
    matches!(instance.class_name(), "Material" | "Shadable" | "EffectMedium" | "EffectMedium2D" | "ShaderEffect" | "TerrainGenerator")
}

pub fn read_shader_data<R>(instance: &Instance, reader: impl FnOnce(&ShaderParameters, &ShaderTextures) -> R) -> Option<R> {
    match instance.class_name() {
        "Material" => instance.with_state(|state: &MaterialState| reader(&state.parameters, &state.textures)),
        "Shadable" => instance.with_state(|state: &ShadableState| reader(&state.parameters, &state.textures)),
        "EffectMedium" => instance.with_state(|state: &EffectMediumState| reader(&state.parameters, &state.textures)),
        "EffectMedium2D" => instance.with_state(|state: &GuiObjectState| reader(&state.parameters, &state.textures)),
        "ShaderEffect" => instance.with_state(|state: &PostEffectState| reader(&state.parameters, &state.textures)),
        "TerrainGenerator" => instance.with_state(|state: &crate::instance::voxel::TerrainGeneratorState| reader(&state.parameters, &state.textures)),
        _ => None,
    }
}

pub fn edit_shader_data<R>(instance: &Instance, action: impl FnOnce(&mut ShaderParameters, &mut ShaderTextures) -> R) -> Option<R> {
    match instance.class_name() {
        "Material" => instance.update_state(|state: &mut MaterialState| action(&mut state.parameters, &mut state.textures)),
        "Shadable" => instance.update_state(|state: &mut ShadableState| action(&mut state.parameters, &mut state.textures)),
        "EffectMedium" => instance.update_state(|state: &mut EffectMediumState| action(&mut state.parameters, &mut state.textures)),
        "EffectMedium2D" => instance.update_state(|state: &mut GuiObjectState| action(&mut state.parameters, &mut state.textures)),
        "ShaderEffect" => instance.update_state(|state: &mut PostEffectState| action(&mut state.parameters, &mut state.textures)),
        "TerrainGenerator" => instance.update_state(|state: &mut crate::instance::voxel::TerrainGeneratorState| action(&mut state.parameters, &mut state.textures)),
        _ => None,
    }
}

pub fn shader_path(instance: &Instance) -> Option<String> {
    match instance.class_name() {
        "Material" => instance.with_state(|state: &MaterialState| state.shader.clone()),
        "Shadable" => instance.with_state(|state: &ShadableState| state.shader.clone()),
        "EffectMedium" => instance.with_state(|state: &EffectMediumState| state.shader.clone()),
        "EffectMedium2D" => instance.with_state(|state: &GuiObjectState| state.medium_shader.clone()),
        "ShaderEffect" => instance.with_state(|state: &PostEffectState| state.shader.clone()),
        _ => None,
    }
    .filter(|path| !path.trim().is_empty())
}
