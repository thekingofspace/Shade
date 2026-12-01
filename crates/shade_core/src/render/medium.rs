use std::collections::{HashMap, HashSet};
use std::path::Path;

use bevy::asset::{Handle, uuid_handle};
use bevy::core_pipeline::prepass::DepthPrepass;
use bevy::light::{NotShadowCaster, NotShadowReceiver};
use bevy::mesh::MeshVertexBufferLayoutRef;
use bevy::pbr::{MaterialPipeline, MaterialPipelineKey, MaterialPlugin, MeshPipelineKey};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, CompareFunction, Face, RenderPipelineDescriptor, ShaderType, SpecializedMeshPipelineError};
use bevy::shader::{Shader, ShaderRef};

use super::ActiveGame;
use super::parts::{map_path, shader_parameters, shader_textures, texture_mask};
use super::shad::{MEDIUM_SHADERS, ShadKey, ShaderGraphs};
use super::textures::TextureCache;
use crate::instance::Instance;
use crate::instance::medium::EffectMediumState;
use crate::scene::ActiveProject;
use crate::shading::parameters::MAX_PARAMETERS;
use crate::shading::{MEDIUM_TEMPLATE, compile_code};

const DEFAULT_MEDIUM_SHADER: Handle<Shader> = uuid_handle!("8d41b6c2-0f7e-4a39-95d1-6e2b7c3a9f14");

#[derive(Clone, Copy, Debug, Default, PartialEq, ShaderType)]
pub struct MediumUniform {
    pub color: Vec4,
    pub settings: Vec4,
    pub size: Vec4,
    pub world_to_local: Mat4,
    pub local_to_world: Mat4,
    pub params: [Vec4; MAX_PARAMETERS],
}

#[derive(Asset, TypePath, AsBindGroup, Clone, Debug)]
#[bind_group_data(ShadKey)]
pub struct MediumMaterial {
    #[uniform(0)]
    pub uniform: MediumUniform,
    #[texture(1)]
    #[sampler(2)]
    pub texture_0: Option<Handle<Image>>,
    #[texture(3)]
    #[sampler(4)]
    pub texture_1: Option<Handle<Image>>,
    #[texture(5)]
    #[sampler(6)]
    pub texture_2: Option<Handle<Image>>,
    #[texture(7)]
    #[sampler(8)]
    pub texture_3: Option<Handle<Image>>,
    #[texture(9)]
    #[sampler(10)]
    pub foam: Option<Handle<Image>>,
    pub shader: u64,
}

impl From<&MediumMaterial> for ShadKey {
    fn from(material: &MediumMaterial) -> Self {
        Self { shader: material.shader }
    }
}

impl MediumMaterial {
    fn new(look: &MediumLook) -> Self {
        let [texture_0, texture_1, texture_2, texture_3] = look.textures.clone();
        Self { uniform: look.uniform, texture_0, texture_1, texture_2, texture_3, foam: Some(super::water::FOAM_MAP), shader: look.shader }
    }
}

impl Material for MediumMaterial {
    fn fragment_shader() -> ShaderRef {
        ShaderRef::Handle(DEFAULT_MEDIUM_SHADER)
    }

    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Premultiplied
    }

    fn specialize(
        _pipeline: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _layout: &MeshVertexBufferLayoutRef,
        key: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        let prepass = descriptor
            .vertex
            .shader_defs
            .iter()
            .any(|definition| matches!(definition, bevy::shader::ShaderDefVal::Bool(name, true) if name == "PREPASS_PIPELINE"));
        if prepass {
            return Ok(());
        }
        descriptor.primitive.cull_mode = Some(Face::Front);
        if key.mesh_key.contains(MeshPipelineKey::DEPTH_PREPASS)
            && let Some(depth) = descriptor.depth_stencil.as_mut()
        {
            depth.depth_compare = Some(CompareFunction::Always);
        }
        if let Some(handle) = MEDIUM_SHADERS.read().get(&key.bind_group_data.shader)
            && let Some(fragment) = descriptor.fragment.as_mut()
        {
            fragment.shader = handle.clone();
        }
        Ok(())
    }
}

#[derive(Component)]
pub struct MediumVisual;

#[derive(Clone, PartialEq)]
struct MediumLook {
    shader: u64,
    uniform: MediumUniform,
    textures: [Option<Handle<Image>>; 4],
}

struct Medium {
    entity: Entity,
    material: Handle<MediumMaterial>,
    look: Option<MediumLook>,
}

#[derive(Resource, Default)]
pub struct MediumRenderer {
    mesh: Option<Handle<Mesh>>,
    media: HashMap<usize, Medium>,
}

fn collect(game: &Instance) -> Vec<Instance> {
    let Some(workspace) = game.find_first_child_of_class("Workspace") else {
        return Vec::new();
    };
    workspace.cached_matching("media", |instance| instance.class_name() == "EffectMedium").to_vec()
}

fn medium_look(state: &EffectMediumState, cframe: crate::datatypes::CFrame, compiled: &crate::shading::CompiledShader, textures: &mut TextureCache, root: &Path) -> (MediumLook, Transform) {
    let mut transform = cframe.to_transform();
    transform.scale = state.size.to_vec3().max(Vec3::splat(0.001));
    let local_to_world = transform.to_matrix();
    let color = state.color.to_bevy().to_linear();
    let images = shader_textures(compiled, Some(&state.textures), textures, root);
    let look = MediumLook {
        shader: compiled.id,
        uniform: MediumUniform {
            color: Vec4::new(color.red, color.green, color.blue, 1.0 - state.transparency.clamp(0.0, 1.0)),
            settings: Vec4::new(state.steps.clamp(1, 256) as f32, state.density.max(0.0), 0.0, texture_mask(&images)),
            size: transform.scale.extend(0.0),
            world_to_local: local_to_world.inverse(),
            local_to_world,
            params: shader_parameters(compiled, Some(&state.parameters)),
        },
        textures: images,
    };
    (look, transform)
}

#[allow(clippy::too_many_arguments)]
pub fn render_media(
    mut commands: Commands,
    game: Res<ActiveGame>,
    project: Option<Res<ActiveProject>>,
    mut renderer: ResMut<MediumRenderer>,
    mut textures: ResMut<TextureCache>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<MediumMaterial>>,
    mut graphs: ResMut<ShaderGraphs>,
    mut shaders: ResMut<Assets<Shader>>,
    mut visuals: Query<(&mut Transform, &mut Visibility), With<MediumVisual>>,
    cameras: Query<Entity, (With<super::GameCamera>, Without<DepthPrepass>)>,
) {
    let media = game.0.as_ref().map(collect).unwrap_or_default();
    let root = project.as_ref().map(|project| project.vfs.root().to_path_buf());
    let renderer = &mut *renderer;
    let mesh = renderer.mesh.get_or_insert_with(|| meshes.add(Cuboid::new(1.0, 1.0, 1.0))).clone();
    let mut seen = HashSet::with_capacity(media.len());
    for instance in media {
        let Some(state) = instance.with_state(|state: &EffectMediumState| state.clone()) else {
            continue;
        };
        let key = instance.ptr_id();
        seen.insert(key);
        let compiled = root
            .as_deref()
            .and_then(|root| map_path(root, &state.shader))
            .and_then(|path| graphs.get(&path, root.as_deref(), &mut shaders))
            .filter(|compiled| !compiled.medium_source.is_empty());
        let medium = renderer.media.entry(key).or_insert_with(|| {
            let material = materials.add(MediumMaterial::new(&MediumLook { shader: 0, uniform: MediumUniform::default(), textures: Default::default() }));
            let entity = commands
                .spawn((
                    MediumVisual,
                    Mesh3d(mesh.clone()),
                    MeshMaterial3d(material.clone()),
                    Transform::default(),
                    Visibility::Hidden,
                    NotShadowCaster,
                    NotShadowReceiver,
                ))
                .id();
            Medium { entity, material, look: None }
        });
        let Ok((mut transform, mut visibility)) = visuals.get_mut(medium.entity) else {
            continue;
        };
        let shown = match (&compiled, root.as_deref()) {
            (Some(compiled), Some(root)) if state.enabled && state.transparency < 1.0 => {
                let cframe = crate::instance::medium::world_cframe(&instance, state.cframe);
                let (look, target) = medium_look(&state, cframe, compiled, &mut textures, root);
                if *transform != target {
                    *transform = target;
                }
                if medium.look.as_ref() != Some(&look) {
                    if let Some(mut material) = materials.get_mut(&medium.material) {
                        *material = MediumMaterial::new(&look);
                    }
                    medium.look = Some(look);
                }
                true
            }
            _ => false,
        };
        let wanted = if shown { Visibility::Inherited } else { Visibility::Hidden };
        if *visibility != wanted {
            *visibility = wanted;
        }
    }
    renderer.media.retain(|key, medium| {
        let keep = seen.contains(key);
        if !keep {
            commands.entity(medium.entity).despawn();
            materials.remove(&medium.material);
        }
        keep
    });
    if !renderer.media.is_empty() {
        for camera in &cameras {
            commands.entity(camera).insert(DepthPrepass);
        }
    }
}

pub struct MediumPlugin;

impl Plugin for MediumPlugin {
    fn build(&self, app: &mut App) {
        let default = compile_code(MEDIUM_TEMPLATE).expect("the medium template compiles");
        app.world_mut()
            .resource_mut::<Assets<Shader>>()
            .insert(DEFAULT_MEDIUM_SHADER.id(), Shader::from_wesl(default.medium_source, "shade_graphs/default_medium.wesl"))
            .expect("default medium shader handle is free");
        app.add_plugins(MaterialPlugin::<MediumMaterial>::default());
    }
}
