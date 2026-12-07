use super::class::ClassMeta;
use super::classes::BASE_INSTANCE;
use super::props::{asset_property, bool_property, color_property, instance_ref_property, int_property, number_property, state_handle, tracked_fields};
use super::{ClassDescriptor, WeakInstance};
use crate::datatypes::Color3;
use crate::shading::parameters::{ShaderParameters, ShaderTextures};

pub const VOLUME_NAME: &str = "PostProcessingVolume";
pub const EFFECT_NAME: &str = "PostEffect";
pub const VOLUME_PARENTS: &[&str] = &["Workspace", "Model", "Folder", "BasePart"];
pub const EFFECT_PARENTS: &[&str] = &[VOLUME_NAME];
pub const MAX_THICKNESS: f32 = 16.0;
pub const MAX_BLUR_RADIUS: f32 = 32.0;

#[derive(Clone, Debug, PartialEq)]
pub struct PostProcessingVolumeState {
    pub adornee: WeakInstance,
    pub enabled: bool,
}

impl Default for PostProcessingVolumeState {
    fn default() -> Self {
        Self { adornee: WeakInstance::new(), enabled: true }
    }
}

tracked_fields!(PostProcessingVolumeState {
    adornee => "Adornee",
    enabled => "Enabled",
});

pub static POST_PROCESSING_VOLUME: ClassDescriptor = ClassDescriptor {
    name: VOLUME_NAME,
    superclass: Some(&BASE_INSTANCE),
    is_abstract: false,
    meta: ClassMeta::new("🎞").creatable("Lighting").parents(VOLUME_PARENTS),
    properties: &[
        instance_ref_property!(PostProcessingVolumeState, "Adornee", "Volume", adornee, "BaseInstance"),
        bool_property!(PostProcessingVolumeState, "Enabled", "Volume", enabled),
    ],
    new_state: || Box::new(PostProcessingVolumeState::default()),
};

#[derive(Clone, Debug, PartialEq)]
pub struct PostEffectState {
    pub enabled: bool,
    pub intensity: f32,
    pub color: Color3,
    pub thickness: f32,
    pub depth_threshold: f32,
    pub normal_threshold: f32,
    pub bands: i32,
    pub smoothness: f32,
    pub shadow_tint: Color3,
    pub levels: i32,
    pub pixel_size: i32,
    pub exposure: f32,
    pub brightness: f32,
    pub contrast: f32,
    pub saturation: f32,
    pub temperature: f32,
    pub tint: f32,
    pub hue: f32,
    pub tint_color: Color3,
    pub radius: f32,
    pub shader: String,
    pub parameters: ShaderParameters,
    pub textures: ShaderTextures,
}

impl Default for PostEffectState {
    fn default() -> Self {
        Self {
            enabled: true,
            intensity: 1.0,
            color: Color3::BLACK,
            thickness: 2.0,
            depth_threshold: 0.05,
            normal_threshold: 40.0,
            bands: 3,
            smoothness: 0.08,
            shadow_tint: Color3::new(0.72, 0.74, 0.92),
            levels: 5,
            pixel_size: 6,
            exposure: 0.0,
            brightness: 0.0,
            contrast: 0.0,
            saturation: 0.0,
            temperature: 0.0,
            tint: 0.0,
            hue: 0.0,
            tint_color: Color3::WHITE,
            radius: 6.0,
            shader: String::new(),
            parameters: ShaderParameters::new(),
            textures: ShaderTextures::new(),
        }
    }
}

tracked_fields!(PostEffectState {
    enabled => "Enabled",
    intensity => "Intensity",
    color => "Color",
    thickness => "Thickness",
    depth_threshold => "DepthThreshold",
    normal_threshold => "NormalThreshold",
    bands => "Bands",
    smoothness => "Smoothness",
    shadow_tint => "ShadowTint",
    levels => "Levels",
    pixel_size => "PixelSize",
    exposure => "Exposure",
    brightness => "Brightness",
    contrast => "Contrast",
    saturation => "Saturation",
    temperature => "Temperature",
    tint => "Tint",
    hue => "Hue",
    tint_color => "TintColor",
    radius => "Radius",
    shader => "Shader",
});

pub static POST_EFFECT: ClassDescriptor = ClassDescriptor {
    name: EFFECT_NAME,
    superclass: Some(&BASE_INSTANCE),
    is_abstract: true,
    meta: ClassMeta::new("🎞").parents(EFFECT_PARENTS),
    properties: &[bool_property!(PostEffectState, "Enabled", "Effect", enabled), number_property!(PostEffectState, "Intensity", "Effect", intensity, 0.0, 1.0)],
    new_state: || Box::new(PostEffectState::default()),
};

macro_rules! effect {
    ($static:ident, $name:literal, [$($property:expr),* $(,)?], $state:expr) => {
        pub static $static: ClassDescriptor = ClassDescriptor {
            name: $name,
            superclass: Some(&POST_EFFECT),
            is_abstract: false,
            meta: ClassMeta::new("🎞").creatable("Lighting").parents(EFFECT_PARENTS),
            properties: &[$($property),*],
            new_state: || Box::new($state),
        };
    };
}

effect!(OUTLINE_EFFECT, "OutlineEffect", [
    color_property!(PostEffectState, "Color", "Outline", color),
    number_property!(PostEffectState, "Thickness", "Outline", thickness, 0.0, MAX_THICKNESS),
    number_property!(PostEffectState, "DepthThreshold", "Outline", depth_threshold, 0.0, 1.0),
    number_property!(PostEffectState, "NormalThreshold", "Outline", normal_threshold, 0.0, 180.0),
], PostEffectState::default());

effect!(CEL_SHADING_EFFECT, "CelShadingEffect", [
    int_property!(PostEffectState, "Bands", "Cel Shading", bands, 2, 16),
    number_property!(PostEffectState, "Smoothness", "Cel Shading", smoothness, 0.0, 1.0),
    color_property!(PostEffectState, "ShadowTint", "Cel Shading", shadow_tint),
], PostEffectState::default());

effect!(POSTERIZE_EFFECT, "PosterizeEffect", [
    int_property!(PostEffectState, "Levels", "Posterize", levels, 2, 64),
], PostEffectState::default());

effect!(PIXELATE_EFFECT, "PixelateEffect", [
    int_property!(PostEffectState, "PixelSize", "Pixelate", pixel_size, 1, 64),
], PostEffectState::default());

effect!(COLOR_GRADE_EFFECT, "ColorGradeEffect", [
    number_property!(PostEffectState, "Exposure", "Color", exposure, -8.0, 8.0),
    number_property!(PostEffectState, "Brightness", "Color", brightness, -1.0, 1.0),
    number_property!(PostEffectState, "Contrast", "Color", contrast, -1.0, 1.0),
    number_property!(PostEffectState, "Saturation", "Color", saturation, -1.0, 1.0),
    number_property!(PostEffectState, "Temperature", "Color", temperature, -1.0, 1.0),
    number_property!(PostEffectState, "Tint", "Color", tint, -1.0, 1.0),
    number_property!(PostEffectState, "Hue", "Color", hue, -180.0, 180.0),
    color_property!(PostEffectState, "TintColor", "Color", tint_color),
], PostEffectState::default());

effect!(BLUR_EFFECT, "BlurEffect", [
    number_property!(PostEffectState, "Radius", "Blur", radius, 0.0, MAX_BLUR_RADIUS),
], PostEffectState::default());

effect!(SHADER_EFFECT, "ShaderEffect", [
    asset_property!(PostEffectState, "Shader", "Shader", shader, Shader),
], PostEffectState::default());

state_handle!(PostProcessingVolume: super::Instance => POST_PROCESSING_VOLUME, PostProcessingVolumeState, creatable);
state_handle!(PostEffect: super::Instance => POST_EFFECT, PostEffectState);

pub static POST_VOLUME_CLASSES: [&ClassDescriptor; 9] = [
    &POST_PROCESSING_VOLUME,
    &POST_EFFECT,
    &OUTLINE_EFFECT,
    &CEL_SHADING_EFFECT,
    &POSTERIZE_EFFECT,
    &PIXELATE_EFFECT,
    &COLOR_GRADE_EFFECT,
    &BLUR_EFFECT,
    &SHADER_EFFECT,
];
