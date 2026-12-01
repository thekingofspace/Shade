use bevy::asset::{Handle, uuid_handle};
use bevy::pbr::{ExtendedMaterial, MaterialExtension, MaterialPlugin};
use bevy::prelude::*;
use bevy::render::render_resource::AsBindGroup;
use bevy::shader::{Shader, ShaderRef};

const SHADER: Handle<Shader> = uuid_handle!("2d7f4c19-8e5b-4a36-b0d2-71c9e3a85f14");
const COLOR_SHADER: Handle<Shader> = uuid_handle!("8f1e6a42-3c57-4d09-9b2e-5a7d4c1f0e63");
const TAG_TINT: u32 = 1 << 31;

pub fn color_tag(color: crate::datatypes::Color3) -> u32 {
    let channel = |value: f32| ((value.clamp(0.0, 1.0) * 1023.0).round() as u32) & 1023;
    TAG_TINT | (channel(color.r) << 20) | (channel(color.g) << 10) | channel(color.b)
}

pub type PartMaterial = ExtendedMaterial<StandardMaterial, ShadowDither>;

#[derive(Asset, TypePath, AsBindGroup, Clone, Debug, Default)]
pub struct ShadowDither {}

impl MaterialExtension for ShadowDither {
    fn fragment_shader() -> ShaderRef {
        ShaderRef::Handle(COLOR_SHADER)
    }

    fn prepass_fragment_shader() -> ShaderRef {
        ShaderRef::Handle(SHADER)
    }
}

pub fn part_material(base: StandardMaterial) -> PartMaterial {
    ExtendedMaterial { base, extension: ShadowDither {} }
}

pub struct ShadowDitherPlugin;

impl Plugin for ShadowDitherPlugin {
    fn build(&self, app: &mut App) {
        app.world_mut()
            .resource_mut::<Assets<Shader>>()
            .insert(SHADER.id(), Shader::from_wesl(include_str!("shadow_dither.wesl"), "shade/shadow_dither.wesl"))
            .expect("shadow dither shader handle is free");
        app.world_mut()
            .resource_mut::<Assets<Shader>>()
            .insert(COLOR_SHADER.id(), Shader::from_wesl(include_str!("part_color.wesl"), "shade/part_color.wesl"))
            .expect("part color shader handle is free");
        app.add_plugins(MaterialPlugin::<PartMaterial>::default());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn color_tags_pack_ten_bit_srgb_channels() {
        let tag = color_tag(crate::datatypes::Color3::new(1.0, 0.0, 0.5));
        assert_eq!(tag & TAG_TINT, TAG_TINT);
        assert_eq!((tag >> 20) & 1023, 1023);
        assert_eq!((tag >> 10) & 1023, 0);
        assert_eq!(tag & 1023, 512);
    }
}
