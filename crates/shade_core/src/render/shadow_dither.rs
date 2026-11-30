use bevy::asset::{Handle, uuid_handle};
use bevy::pbr::{ExtendedMaterial, MaterialExtension, MaterialPlugin};
use bevy::prelude::*;
use bevy::render::render_resource::AsBindGroup;
use bevy::shader::{Shader, ShaderRef};

const SHADER: Handle<Shader> = uuid_handle!("2d7f4c19-8e5b-4a36-b0d2-71c9e3a85f14");

pub type PartMaterial = ExtendedMaterial<StandardMaterial, ShadowDither>;

#[derive(Asset, TypePath, AsBindGroup, Clone, Debug, Default)]
pub struct ShadowDither {}

impl MaterialExtension for ShadowDither {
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
        app.add_plugins(MaterialPlugin::<PartMaterial>::default());
    }
}
