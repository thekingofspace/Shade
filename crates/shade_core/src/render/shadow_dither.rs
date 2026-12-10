use bevy::asset::{Handle, uuid_handle};
use bevy::mesh::MeshVertexBufferLayoutRef;
use bevy::pbr::{ExtendedMaterial, MaterialExtension, MaterialExtensionKey, MaterialExtensionPipeline, MaterialPlugin};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, RenderPipelineDescriptor, SpecializedMeshPipelineError};
use bevy::shader::{Shader, ShaderRef};

const SHADER: Handle<Shader> = uuid_handle!("2d7f4c19-8e5b-4a36-b0d2-71c9e3a85f14");
const COLOR_SHADER: Handle<Shader> = uuid_handle!("8f1e6a42-3c57-4d09-9b2e-5a7d4c1f0e63");
const TAG_TINT: u32 = 1 << 31;
pub const PART_DATA: Handle<bevy::render::storage::ShaderBuffer> = uuid_handle!("6c0cdc97-ee9a-421e-996f-bdc1c682aa33");

pub fn color_tag(color: crate::datatypes::Color3) -> u32 {
    let channel = |value: f32| ((value.clamp(0.0, 1.0) * 1023.0).round() as u32) & 1023;
    TAG_TINT | (channel(color.r) << 20) | (channel(color.g) << 10) | channel(color.b)
}

pub type PartMaterial = ExtendedMaterial<StandardMaterial, ShadowDither>;

pub const PART_COLOR_SOURCE: &str = concat!(include_str!("part_color.wesl"), include_str!("part_maps.wesl"));
pub const PREPASS_SOURCE: &str = concat!(include_str!("shadow_dither.wesl"), include_str!("part_maps.wesl"));

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct ShadowDitherKey {
    pub triplanar: bool,
    pub organic: bool,
    pub overlap: bool,
    pub instanced: bool,
}

#[derive(Asset, TypePath, AsBindGroup, Clone, Debug)]
#[bind_group_data(ShadowDitherKey)]
pub struct ShadowDither {
    pub triplanar: bool,
    pub organic: bool,
    pub overlap: bool,
    pub instanced: bool,
    #[uniform(100)]
    pub overlap_key: UVec4,
    #[storage(101, read_only)]
    pub overlap_data: Handle<bevy::render::storage::ShaderBuffer>,
    #[storage(102, read_only)]
    pub part_data: Handle<bevy::render::storage::ShaderBuffer>,
}

impl Default for ShadowDither {
    fn default() -> Self {
        Self { triplanar: false, organic: false, overlap: false, instanced: false, overlap_key: UVec4::ZERO, overlap_data: super::overlap_box::OVERLAP_DATA, part_data: PART_DATA }
    }
}

impl From<&ShadowDither> for ShadowDitherKey {
    fn from(extension: &ShadowDither) -> Self {
        Self { triplanar: extension.triplanar, organic: extension.organic, overlap: extension.overlap, instanced: extension.instanced }
    }
}

fn is_prepass(descriptor: &RenderPipelineDescriptor) -> bool {
    descriptor
        .vertex
        .shader_defs
        .iter()
        .any(|definition| matches!(definition, bevy::shader::ShaderDefVal::Bool(name, true) if name == "PREPASS_PIPELINE"))
}

impl MaterialExtension for ShadowDither {
    fn fragment_shader() -> ShaderRef {
        ShaderRef::Handle(COLOR_SHADER)
    }

    fn prepass_fragment_shader() -> ShaderRef {
        ShaderRef::Handle(SHADER)
    }

    fn deferred_fragment_shader() -> ShaderRef {
        ShaderRef::Handle(COLOR_SHADER)
    }

    fn specialize(
        _pipeline: &MaterialExtensionPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _layout: &MeshVertexBufferLayoutRef,
        key: MaterialExtensionKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        let prepass = is_prepass(descriptor);
        if let Some(fragment) = descriptor.fragment.as_mut() {
            if key.bind_group_data.triplanar {
                fragment.shader_defs.push("SHADE_TRIPLANAR".into());
            }
            if key.bind_group_data.organic {
                fragment.shader_defs.push("SHADE_ORGANIC".into());
            }
            if key.bind_group_data.instanced {
                fragment.shader_defs.push("SHADE_PART_DATA".into());
            }
            if key.bind_group_data.overlap {
                fragment.shader_defs.push("SHADE_OVERLAP".into());
                fragment.shader = if prepass { super::overlap_box::PART_PREPASS_SHADER } else { super::overlap_box::PART_COLOR_SHADER };
            }
        }
        Ok(())
    }
}

pub fn part_material(base: StandardMaterial) -> PartMaterial {
    ExtendedMaterial { base, extension: ShadowDither::default() }
}

pub struct ShadowDitherPlugin;

impl Plugin for ShadowDitherPlugin {
    fn build(&self, app: &mut App) {
        app.world_mut()
            .resource_mut::<Assets<Shader>>()
            .insert(SHADER.id(), Shader::from_wesl(PREPASS_SOURCE, "shade/shadow_dither.wesl"))
            .expect("shadow dither shader handle is free");
        app.world_mut()
            .resource_mut::<Assets<Shader>>()
            .insert(COLOR_SHADER.id(), Shader::from_wesl(PART_COLOR_SOURCE, "shade/part_color.wesl"))
            .expect("part color shader handle is free");
        app.world_mut()
            .resource_mut::<Assets<bevy::render::storage::ShaderBuffer>>()
            .insert(PART_DATA.id(), super::shad::ShadParts::initial_data())
            .expect("part data handle is free");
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
