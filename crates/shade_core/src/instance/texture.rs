use super::class::ClassMeta;
use super::classes::BASE_INSTANCE;
use super::props::{asset_property, color_property, enum_property, number_property, state_handle};
use super::{ClassDescriptor, Instance};
use crate::datatypes::Color3;
use crate::enums::{TEXTURE_MAPPING, TextureMapping};

#[derive(Clone, Debug, PartialEq)]
pub struct TextureState {
    pub color: Color3,
    pub color_map: String,
    pub normal_map: String,
    pub roughness_map: String,
    pub metalness_map: String,
    pub emissive_map: String,
    pub occlusion_map: String,
    pub height_map: String,
    pub height_scale: f32,
    pub repeat: f32,
    pub mapping: TextureMapping,
}

impl Default for TextureState {
    fn default() -> Self {
        Self {
            color: Color3::WHITE,
            color_map: String::new(),
            normal_map: String::new(),
            roughness_map: String::new(),
            metalness_map: String::new(),
            emissive_map: String::new(),
            occlusion_map: String::new(),
            height_map: String::new(),
            height_scale: 0.05,
            repeat: 1.0,
            mapping: TextureMapping::Tiled,
        }
    }
}

impl crate::instance::TrackedState for TextureState {
    fn changed_properties(before: &Self, after: &Self) -> Vec<&'static str> {
        if before == after { Vec::new() } else { vec!["Appearance"] }
    }
}

pub static TEXTURE: ClassDescriptor = ClassDescriptor {
    name: "Texture",
    superclass: Some(&BASE_INSTANCE),
    is_abstract: false,
    meta: ClassMeta::new("🖼").creatable("Rendering").parents(&["BasePart"]),
    properties: &[
        color_property!(TextureState, "Color", "Appearance", color),
        enum_property!(TextureState, "Mapping", "Appearance", mapping, TextureMapping, TEXTURE_MAPPING),
        number_property!(TextureState, "Repeat", "Appearance", repeat, 0.01, 1000.0),
        asset_property!(TextureState, "ColorMap", "Maps", color_map, Image),
        asset_property!(TextureState, "NormalMap", "Maps", normal_map, Image),
        asset_property!(TextureState, "RoughnessMap", "Maps", roughness_map, Image),
        asset_property!(TextureState, "MetalnessMap", "Maps", metalness_map, Image),
        asset_property!(TextureState, "EmissiveMap", "Maps", emissive_map, Image),
        asset_property!(TextureState, "OcclusionMap", "Maps", occlusion_map, Image),
        asset_property!(TextureState, "HeightMap", "Maps", height_map, Image),
        number_property!(TextureState, "HeightScale", "Maps", height_scale, 0.0, 1.0),
    ],
    new_state: || Box::new(TextureState::default()),
};

state_handle!(Texture: Instance => TEXTURE, TextureState, creatable);

pub static TEXTURE_CLASSES: [&ClassDescriptor; 1] = [&TEXTURE];
