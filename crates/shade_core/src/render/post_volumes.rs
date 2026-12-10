use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use bevy::asset::uuid_handle;
use bevy::camera::visibility::RenderLayers;
use bevy::camera::{Hdr, ImageRenderTarget, RenderTarget};
use bevy::core_pipeline::FullscreenShader;
use bevy::core_pipeline::schedule::{Core3d, Core3dSystems};
use bevy::core_pipeline::tonemapping::tonemapping;
use bevy::ecs::system::SystemParam;
use bevy::light::{NotShadowCaster, NotShadowReceiver};
use bevy::mesh::MeshVertexBufferLayoutRef;
use bevy::pbr::{MaterialPipeline, MaterialPipelineKey, MaterialPlugin};
use bevy::prelude::*;
use bevy::render::camera::ExtractedCamera;
use bevy::render::diagnostic::RecordDiagnostics;
use bevy::render::extract_component::{ExtractComponent, ExtractComponentPlugin};
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_resource::binding_types::{
    sampler, storage_buffer_read_only_sized, storage_buffer_sized, texture_2d, texture_depth_2d, texture_depth_2d_multisampled, uniform_buffer_sized,
};
use bevy::render::render_resource::{
    AddressMode, AsBindGroup, BindGroupEntries, BindGroupLayoutDescriptor, BindGroupLayoutEntries, Buffer, BufferDescriptor, BufferInitDescriptor, BufferUsages,
    CachedComputePipelineId, CachedRenderPipelineId, ColorTargetState, ColorWrites, ComputePassDescriptor, ComputePipelineDescriptor, FilterMode, FragmentState, Operations,
    PipelineCache, RenderPassColorAttachment, RenderPassDescriptor, RenderPipelineDescriptor, Sampler, SamplerBindingType, SamplerDescriptor, ShaderStages, ShaderType,
    SpecializedMeshPipelineError, TextureFormat, TextureSampleType, TextureUsages, TextureView, VertexState,
};
use bevy::render::renderer::{RenderContext, RenderDevice, ViewQuery};
use bevy::render::texture::{FallbackImage, GpuImage};
use bevy::render::view::{DebandDither, ExtractedView, Msaa, Tonemapping, ViewDepthStencilTexture, ViewTarget};
use bevy::render::{Render, RenderApp, RenderStartup, RenderSystems};
use bevy::shader::{Shader, ShaderRef};

use super::ActiveGame;
use super::batches::BatchedPart;
use super::parts::{PartRenderer, PartVisual};
use super::shad::ShaderGraphs;
use super::textures::TextureCache;
use crate::instance::ClassHandle;
use crate::output::OutputSink;
use crate::overlap_box::LayerKey;
use crate::post_volume::{Effect, EffectKind, Resolution, SlotTable, resolve, revision_key};
use crate::scene::ActiveProject;
use crate::shading::post::{COMMON, MULTISAMPLED_DEF};

const VOLUME_SHADER: Handle<Shader> = uuid_handle!("1fa1219a-8d3f-477e-8257-2596568daa70");
const TILE_SHADER: Handle<Shader> = uuid_handle!("5c0b7e2d-91a4-4f63-b8d2-3e6f0a9c4b17");
const TILE: u32 = 16;
const MASK_SHADER: Handle<Shader> = uuid_handle!("db826e7a-1966-4b14-96ce-10660e1c1d13");
const MASK_OVERLAP_SHADER: Handle<Shader> = uuid_handle!("b4393035-17b5-48bd-8857-a0a50051c001");
const MASK_SOURCE: &str = include_str!("post_mask.wesl");
const MASK_DATA_BINDING: u32 = 1;
pub const MASK_LAYER: usize = 27;
pub const SLOTS: usize = 32;
const VIEW_VECS: usize = 10;

pub const KIND_OUTLINE: f32 = 1.0;
pub const KIND_CEL: f32 = 2.0;
pub const KIND_POSTERIZE: f32 = 3.0;
pub const KIND_PIXELATE: f32 = 4.0;
pub const KIND_GRADE: f32 = 5.0;
pub const KIND_BLUR: f32 = 6.0;
pub const MAX_LAYERS: usize = crate::post_volume::MAX_EFFECTS;

#[derive(Clone, Copy, Debug, Default, ShaderType)]
pub struct PostMaskUniform {
    pub slot: Vec4,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PostMaskKey {
    pub overlap: bool,
}

#[derive(Asset, TypePath, AsBindGroup, Clone, Debug)]
#[bind_group_data(PostMaskKey)]
pub struct PostMaskMaterial {
    #[uniform(0)]
    pub uniform: PostMaskUniform,
    #[storage(1, read_only)]
    pub overlap_data: Handle<bevy::render::storage::ShaderBuffer>,
    pub overlap: bool,
}

impl From<&PostMaskMaterial> for PostMaskKey {
    fn from(material: &PostMaskMaterial) -> Self {
        Self { overlap: material.overlap }
    }
}

impl PostMaskMaterial {
    fn new(slot: u8, key: Option<LayerKey>) -> Self {
        Self {
            uniform: PostMaskUniform { slot: Vec4::new(slot as f32, super::overlap_box::encode_key(key), 0.0, 0.0) },
            overlap_data: super::overlap_box::OVERLAP_DATA,
            overlap: key.is_some(),
        }
    }
}

impl Material for PostMaskMaterial {
    fn fragment_shader() -> ShaderRef {
        ShaderRef::Handle(MASK_SHADER)
    }

    fn specialize(
        _pipeline: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _layout: &MeshVertexBufferLayoutRef,
        key: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        if key.bind_group_data.overlap
            && let Some(fragment) = descriptor.fragment.as_mut()
        {
            fragment.shader_defs.push("SHADE_OVERLAP".into());
            fragment.shader = MASK_OVERLAP_SHADER;
        }
        Ok(())
    }

    fn enable_prepass() -> bool {
        false
    }

    fn enable_shadows() -> bool {
        false
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ShaderStep {
    pub shader: Handle<Shader>,
    pub slot: u8,
    pub intensity: f32,
    pub texture_mask: f32,
    pub params: [[f32; 4]; crate::shading::parameters::MAX_PARAMETERS],
    pub textures: [Option<Handle<Image>>; 4],
}

#[derive(Clone, Debug, PartialEq)]
pub struct BuiltinLayer {
    pub reach: f32,
    pub data: Vec<[f32; 4]>,
}

impl BuiltinLayer {
    fn reads_neighbours(&self) -> bool {
        self.data[..SLOTS].iter().any(|kind| kind[0] == KIND_PIXELATE || kind[0] == KIND_BLUR)
    }

    pub fn outline_slots(&self) -> u32 {
        self.data[..SLOTS].iter().enumerate().filter(|(slot, kind)| *slot > 0 && kind[0] == KIND_OUTLINE).fold(0, |slots, (slot, _)| slots | (1 << slot))
    }

    fn header(&self) -> [f32; 4] {
        let slots = self.outline_slots();
        [self.reach, (slots & 0xFFFF) as f32, (slots >> 16) as f32, 0.0]
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum PassStep {
    Builtin(Vec<BuiltinLayer>),
    Shader(ShaderStep),
}

#[derive(Component, ExtractComponent, Clone, Debug)]
#[extract_app(RenderApp)]
pub struct PostVolumePass {
    pub mask: Handle<Image>,
    pub time: f32,
    pub steps: Vec<PassStep>,
}

#[derive(Debug, PartialEq)]
pub enum Planned<'a> {
    Builtin { reach: f32, data: Vec<[f32; 4]> },
    Shader { slot: u8, effect: &'a Effect },
}

fn linear(color: crate::datatypes::Color3, last: f32) -> [f32; 4] {
    let linear = color.to_bevy().to_linear();
    [linear.red, linear.green, linear.blue, last]
}

pub fn pack(effect: &Effect) -> Option<[[f32; 4]; 4]> {
    let strength = effect.intensity.clamp(0.0, 1.0);
    Some(match &effect.kind {
        EffectKind::Outline { color, thickness, depth_threshold, normal_threshold } => [
            [KIND_OUTLINE, strength, 0.0, 0.0],
            linear(*color, thickness.clamp(0.0, crate::instance::post_volume::MAX_THICKNESS)),
            [*depth_threshold, 1.0 - normal_threshold.to_radians().cos(), 0.0, 0.0],
            [0.0; 4],
        ],
        EffectKind::Cel { bands, smoothness, shadow_tint } => {
            [[KIND_CEL, strength, 0.0, 0.0], [*bands as f32, *smoothness, 0.0, 0.0], linear(*shadow_tint, 0.0), [0.0; 4]]
        }
        EffectKind::Posterize { levels } => [[KIND_POSTERIZE, strength, 0.0, 0.0], [*levels as f32, 0.0, 0.0, 0.0], [0.0; 4], [0.0; 4]],
        EffectKind::Pixelate { size } => [[KIND_PIXELATE, strength, 0.0, 0.0], [*size as f32, 0.0, 0.0, 0.0], [0.0; 4], [0.0; 4]],
        EffectKind::Grade { exposure, brightness, contrast, saturation, temperature, tint, hue, tint_color } => [
            [KIND_GRADE, strength, 0.0, 0.0],
            [*exposure, *brightness, *contrast, *saturation],
            [*temperature, *tint, hue.to_radians(), 0.0],
            linear(*tint_color, 0.0),
        ],
        EffectKind::Blur { radius } => {
            [[KIND_BLUR, strength, 0.0, 0.0], [radius.clamp(0.0, crate::instance::post_volume::MAX_BLUR_RADIUS), 0.0, 0.0, 0.0], [0.0; 4], [0.0; 4]]
        }
        EffectKind::Shader { .. } => return None,
    })
}

pub fn fuse(steps: Vec<PassStep>) -> Vec<PassStep> {
    let mut fused: Vec<PassStep> = Vec::with_capacity(steps.len());
    for step in steps {
        match (fused.last_mut(), step) {
            (Some(PassStep::Builtin(layers)), PassStep::Builtin(next))
                if layers.len() + next.len() <= MAX_LAYERS && next.iter().all(|layer| !layer.reads_neighbours()) =>
            {
                layers.extend(next)
            }
            (_, step) => fused.push(step),
        }
    }
    fused
}

pub fn plan_steps<'a>(stacks: &[(u8, &'a [Effect])]) -> Vec<Planned<'a>> {
    let depth = stacks.iter().map(|(_, effects)| effects.len()).max().unwrap_or(0);
    let mut steps = Vec::new();
    for index in 0..depth {
        let mut data = vec![[0.0f32; 4]; SLOTS * 4];
        let mut reach = 0.0f32;
        let mut builtin = false;
        let mut shaders = Vec::new();
        for (slot, effects) in stacks {
            let Some(effect) = effects.get(index) else {
                continue;
            };
            let slot_index = *slot as usize;
            if slot_index == 0 || slot_index >= SLOTS {
                continue;
            }
            match pack(effect) {
                Some(packed) => {
                    for (row, values) in packed.iter().enumerate() {
                        data[row * SLOTS + slot_index] = *values;
                    }
                    if packed[0][0] == KIND_OUTLINE {
                        reach = reach.max(packed[1][3]);
                    }
                    builtin = true;
                }
                None => shaders.push(Planned::Shader { slot: *slot, effect }),
            }
        }
        if builtin {
            steps.push(Planned::Builtin { reach, data });
        }
        steps.extend(shaders);
    }
    steps
}

#[derive(Component)]
pub struct PostMaskVisual;

#[derive(Component)]
pub struct PostMaskCamera;

struct MaskPass {
    camera: Entity,
    image: Handle<Image>,
    size: UVec2,
}

#[derive(Resource, Default)]
pub struct PostVolumeRenderer {
    resolution: Option<(u64, Arc<Resolution>)>,
    slots: SlotTable,
    silhouettes: HashMap<usize, Entity>,
    masks: HashMap<(u8, Option<LayerKey>), Handle<PostMaskMaterial>>,
    pass: Option<MaskPass>,
    warned: HashSet<String>,
}

impl PostVolumeRenderer {
    pub fn active(&self) -> bool {
        self.pass.is_some()
    }

    pub fn silhouette_count(&self) -> usize {
        self.silhouettes.len()
    }
}

#[derive(SystemParam)]
pub struct PostShaders<'w> {
    graphs: ResMut<'w, ShaderGraphs>,
    shaders: ResMut<'w, Assets<Shader>>,
    textures: ResMut<'w, TextureCache>,
    project: Option<Res<'w, ActiveProject>>,
    output: Res<'w, OutputSink>,
}

fn mask_image(size: UVec2) -> Image {
    Image::new_target_texture(size.x.max(1), size.y.max(1), TextureFormat::Rgba16Float, None)
}

fn shader_step(shading: &mut PostShaders, warned: &mut HashSet<String>, slot: u8, effect: &Effect) -> Option<ShaderStep> {
    let EffectKind::Shader { path, parameters, textures } = &effect.kind else {
        return None;
    };
    let root = shading.project.as_ref()?.vfs.root().to_path_buf();
    let full = super::parts::map_path(&root, path)?;
    let compiled = shading.graphs.get(&full, Some(&root), &mut shading.shaders)?;
    if compiled.post_source.is_empty() {
        if warned.insert(path.clone()) {
            shading.output.warn(format!("ShaderEffect: {path} has no post shader; a code shader needs fn post(input: PostInput) -> vec4<f32> and a graph needs a PostOutput node"));
        }
        return None;
    }
    let shader = super::shad::post_shader(compiled.id)?;
    let images = super::parts::shader_textures(&compiled, Some(textures), &mut shading.textures, &root);
    let params = crate::shading::parameters::values_for(&compiled.parameters, Some(parameters));
    Some(ShaderStep { shader, slot, intensity: effect.intensity, texture_mask: super::parts::texture_mask(&images), params, textures: images })
}

type GameCameraItem<'a> = (Entity, &'a Camera, &'a Transform, &'a Projection, &'a mut Camera3d, Option<&'a mut PostVolumePass>);

#[allow(clippy::type_complexity, clippy::too_many_arguments)]
pub fn render_post_volumes(
    mut commands: Commands,
    game: Res<ActiveGame>,
    environment: Res<super::environment::Environment>,
    time: Res<Time>,
    mut renderer: ResMut<PostVolumeRenderer>,
    part_renderer: Res<PartRenderer>,
    mut shading: PostShaders,
    mut masks: ResMut<Assets<PostMaskMaterial>>,
    mut images: ResMut<Assets<Image>>,
    parts: Query<(&Mesh3d, &Transform, &Visibility, Has<BatchedPart>), (With<PartVisual>, Without<PostMaskVisual>)>,
    mut silhouettes: Query<(&mut Mesh3d, &mut Transform, &mut Visibility, &mut MeshMaterial3d<PostMaskMaterial>), (With<PostMaskVisual>, Without<PartVisual>)>,
    mut game_cameras: Query<GameCameraItem, (With<super::GameCamera>, Without<PostMaskVisual>, Without<PostMaskCamera>, Without<PartVisual>)>,
    mut mask_cameras: Query<(&mut Transform, &mut Projection, &mut Camera, &mut RenderTarget), (With<PostMaskCamera>, Without<super::GameCamera>, Without<PostMaskVisual>, Without<PartVisual>)>,
) {
    let renderer = &mut *renderer;
    let workspace = game.0.as_ref().filter(|_| environment.manager.post_volumes_enabled).and_then(|game| game.find_first_child_of_class("Workspace"));
    let resolution = match &workspace {
        Some(workspace) => {
            let key = revision_key(workspace);
            match &renderer.resolution {
                Some((cached, resolution)) if *cached == key => resolution.clone(),
                _ => {
                    let resolution = Arc::new(resolve(workspace));
                    renderer.resolution = Some((key, resolution.clone()));
                    resolution
                }
            }
        }
        None => {
            renderer.resolution = None;
            Arc::new(Resolution::default())
        }
    };
    let ids: Vec<usize> = resolution.volumes.iter().filter(|volume| !volume.effects.is_empty()).map(|volume| volume.instance.ptr_id()).collect();
    let assigned = renderer.slots.assign(&ids);
    let slot_of: HashMap<usize, u8> = ids.iter().zip(&assigned).filter_map(|(id, slot)| Some((*id, (*slot)?))).collect();
    let volume_slots: Vec<Option<u8>> = resolution.volumes.iter().map(|volume| slot_of.get(&volume.instance.ptr_id()).copied()).collect();
    let stacks: Vec<(u8, &[Effect])> = resolution.volumes.iter().zip(&volume_slots).filter_map(|(volume, slot)| Some(((*slot)?, volume.effects.as_slice()))).collect();
    let has_parts = resolution.parts.iter().any(|(_, owner)| volume_slots[*owner].is_some());
    let mut steps = Vec::new();
    if has_parts {
        for planned in plan_steps(&stacks) {
            match planned {
                Planned::Builtin { reach, data } => steps.push(PassStep::Builtin(vec![BuiltinLayer { reach, data }])),
                Planned::Shader { slot, effect } => {
                    if let Some(step) = shader_step(&mut shading, &mut renderer.warned, slot, effect) {
                        steps.push(PassStep::Shader(step));
                    }
                }
            }
        }
    }
    let steps = fuse(steps);
    let active = has_parts && !steps.is_empty();
    let mut seen = HashSet::new();
    let mut live_masks = HashSet::new();
    if active {
        let overlap = crate::overlap_box::active().then(crate::overlap_box::snapshot);
        for (part, owner) in &resolution.parts {
            let Some(slot) = volume_slots[*owner] else {
                continue;
            };
            let Some(entity) = part_renderer.visual_entity(part.ptr_id()) else {
                continue;
            };
            let Ok((mesh, transform, visibility, batched)) = parts.get(entity) else {
                continue;
            };
            let desired = if *visibility != Visibility::Hidden || batched { Visibility::Inherited } else { Visibility::Hidden };
            let layer = overlap.as_ref().and_then(|snapshot| snapshot.part_key(part.instance()));
            live_masks.insert((slot, layer));
            let material = renderer.masks.entry((slot, layer)).or_insert_with(|| masks.add(PostMaskMaterial::new(slot, layer))).clone();
            seen.insert(part.ptr_id());
            let silhouette = *renderer.silhouettes.entry(part.ptr_id()).or_insert_with(|| {
                commands
                    .spawn((
                        PostMaskVisual,
                        Mesh3d(mesh.0.clone()),
                        MeshMaterial3d(material.clone()),
                        *transform,
                        desired,
                        RenderLayers::layer(MASK_LAYER),
                        NotShadowCaster,
                        NotShadowReceiver,
                    ))
                    .id()
            });
            if let Ok((mut silhouette_mesh, mut silhouette_transform, mut silhouette_visibility, mut silhouette_material)) = silhouettes.get_mut(silhouette) {
                if silhouette_material.0 != material {
                    silhouette_material.0 = material;
                }
                if silhouette_mesh.0 != mesh.0 {
                    silhouette_mesh.0 = mesh.0.clone();
                }
                if *silhouette_transform != *transform {
                    *silhouette_transform = *transform;
                }
                if *silhouette_visibility != desired {
                    *silhouette_visibility = desired;
                }
            }
        }
    }
    renderer.silhouettes.retain(|part, entity| {
        let keep = seen.contains(part);
        if !keep {
            commands.entity(*entity).try_despawn();
        }
        keep
    });
    renderer.masks.retain(|key, material| {
        let keep = live_masks.contains(key);
        if !keep {
            masks.remove(material.id());
        }
        keep
    });
    let Some((camera_entity, camera, camera_transform, projection, mut camera_3d, current)) = game_cameras.iter_mut().next() else {
        return;
    };
    if !active {
        if let Some(pass) = renderer.pass.take() {
            commands.entity(pass.camera).try_despawn();
            images.remove(pass.image.id());
        }
        if current.is_some() {
            commands.entity(camera_entity).remove::<PostVolumePass>();
        }
        return;
    }
    let usages = TextureUsages::from(camera_3d.depth_texture_usages);
    if !usages.contains(TextureUsages::TEXTURE_BINDING) {
        camera_3d.depth_texture_usages = (usages | TextureUsages::TEXTURE_BINDING).into();
    }
    let size = camera.physical_target_size().unwrap_or(UVec2::ONE).max(UVec2::ONE);
    if renderer.pass.is_none() {
        {
            let image = images.add(mask_image(size));
            let mask_camera = commands
                .spawn((
                    PostMaskCamera,
                    Camera3d::default(),
                    Camera { order: -29, clear_color: ClearColorConfig::Custom(Color::NONE), output_mode: super::mask_output(), viewport: camera.viewport.clone(), ..default() },
                    RenderTarget::Image(ImageRenderTarget { handle: image.clone(), scale_factor: 1.0 }),
                    Hdr,
                    Tonemapping::None,
                    DebandDither::Disabled,
                    Msaa::Off,
                    RenderLayers::layer(MASK_LAYER),
                    *camera_transform,
                    projection.clone(),
                ))
                .id();
            renderer.pass = Some(MaskPass { camera: mask_camera, image, size });
        }
    }
    let pass = renderer.pass.as_mut().expect("the mask pass exists");
    if pass.size != size {
        pass.size = size;
        let image = images.add(mask_image(size));
        images.remove(pass.image.id());
        pass.image = image;
    }
    if let Ok((mut transform, mut mask_projection, mut mask_camera, mut target)) = mask_cameras.get_mut(pass.camera) {
        if *transform != *camera_transform {
            *transform = *camera_transform;
        }
        *mask_projection = projection.clone();
        let viewport = |viewport: &Option<bevy::camera::Viewport>| viewport.as_ref().map(|viewport| (viewport.physical_position, viewport.physical_size));
        if viewport(&mask_camera.viewport) != viewport(&camera.viewport) {
            mask_camera.viewport = camera.viewport.clone();
        }
        let wanted = RenderTarget::Image(ImageRenderTarget { handle: pass.image.clone(), scale_factor: 1.0 });
        if !matches!(&*target, RenderTarget::Image(current) if current.handle == pass.image) {
            *target = wanted;
        }
    }
    let desired = PostVolumePass { mask: pass.image.clone(), time: time.elapsed_secs_wrapped(), steps };
    match current {
        Some(mut current) => *current = desired,
        None => {
            commands.entity(camera_entity).insert(desired);
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct PipelineKey {
    shader: AssetId<Shader>,
    format: TextureFormat,
    multisampled: bool,
}

#[derive(Resource)]
struct PostVolumePipelines {
    builtin: [BindGroupLayoutDescriptor; 2],
    custom: [BindGroupLayoutDescriptor; 2],
    sampler: Sampler,
    vertex: VertexState,
    pipelines: HashMap<PipelineKey, CachedRenderPipelineId>,
    tiles: CachedComputePipelineId,
    tile_layout: BindGroupLayoutDescriptor,
}

impl PostVolumePipelines {
    fn layout(&self, multisampled: bool, custom: bool) -> &BindGroupLayoutDescriptor {
        let index = usize::from(multisampled);
        if custom { &self.custom[index] } else { &self.builtin[index] }
    }

    fn pipeline(&mut self, cache: &PipelineCache, shader: &Handle<Shader>, format: TextureFormat, multisampled: bool, custom: bool) -> CachedRenderPipelineId {
        let key = PipelineKey { shader: shader.id(), format, multisampled };
        if let Some(id) = self.pipelines.get(&key) {
            return *id;
        }
        let id = cache.queue_render_pipeline(RenderPipelineDescriptor {
            label: Some(if custom { "shade_post_shader" } else { "shade_post_volume" }.into()),
            layout: vec![self.layout(multisampled, custom).clone()],
            vertex: self.vertex.clone(),
            fragment: Some(FragmentState {
                shader: shader.clone(),
                shader_defs: if multisampled { vec![MULTISAMPLED_DEF.into()] } else { Vec::new() },
                entry_point: Some("fragment".into()),
                targets: vec![Some(ColorTargetState { format, blend: None, write_mask: ColorWrites::ALL })],
                constants: Vec::new(),
            }),
            ..default()
        });
        self.pipelines.insert(key, id);
        id
    }
}

fn layouts(custom: bool) -> [BindGroupLayoutDescriptor; 2] {
    [false, true].map(|multisampled| {
        let depth = || if multisampled { texture_depth_2d_multisampled() } else { texture_depth_2d() };
        let color = || texture_2d(TextureSampleType::Float { filterable: true });
        let filtering = || sampler(SamplerBindingType::Filtering);
        let mask = || texture_2d(TextureSampleType::Float { filterable: false });
        let uniform = || uniform_buffer_sized(false, None);
        if custom {
            BindGroupLayoutDescriptor::new(
                "shade_post_shader_layout",
                &BindGroupLayoutEntries::sequential(
                    ShaderStages::FRAGMENT,
                    (
                        color(),
                        filtering(),
                        mask(),
                        depth(),
                        uniform(),
                        color(),
                        filtering(),
                        color(),
                        filtering(),
                        color(),
                        filtering(),
                        color(),
                        filtering(),
                    ),
                ),
            )
        } else {
            BindGroupLayoutDescriptor::new(
                "shade_post_volume_layout",
                &BindGroupLayoutEntries::sequential(ShaderStages::FRAGMENT, (color(), filtering(), mask(), depth(), uniform(), storage_buffer_read_only_sized(false, None))),
            )
        }
    })
}

fn init_pipelines(mut commands: Commands, device: Res<RenderDevice>, cache: Res<PipelineCache>, fullscreen: Res<FullscreenShader>) {
    let sampler = device.create_sampler(&SamplerDescriptor {
        label: Some("shade_post_volume_sampler"),
        min_filter: FilterMode::Linear,
        mag_filter: FilterMode::Linear,
        address_mode_u: AddressMode::ClampToEdge,
        address_mode_v: AddressMode::ClampToEdge,
        ..Default::default()
    });
    let tile_layout = BindGroupLayoutDescriptor::new(
        "shade_post_volume_tiles_layout",
        &BindGroupLayoutEntries::sequential(ShaderStages::COMPUTE, (texture_2d(TextureSampleType::Float { filterable: false }), storage_buffer_sized(false, None))),
    );
    let tiles = cache.queue_compute_pipeline(ComputePipelineDescriptor {
        label: Some("shade_post_volume_tiles".into()),
        layout: vec![tile_layout.clone()],
        shader: TILE_SHADER,
        entry_point: Some("tiles".into()),
        ..default()
    });
    commands.insert_resource(PostVolumePipelines {
        builtin: layouts(false),
        custom: layouts(true),
        sampler,
        vertex: fullscreen.to_vertex_state(),
        pipelines: HashMap::new(),
        tiles,
        tile_layout,
    });
}

struct PreparedPass {
    pipeline: CachedRenderPipelineId,
    layout: BindGroupLayoutDescriptor,
    buffer: Buffer,
    textures: Option<Vec<(TextureView, Sampler)>>,
}

#[derive(Component)]
struct PreparedVolumes {
    passes: Vec<PreparedPass>,
    mask: TextureView,
    tiles: Buffer,
    tile_groups: Option<UVec2>,
}

fn view_values(view: &ExtractedView, camera: &ExtractedCamera, time: f32) -> Vec<[f32; 4]> {
    let viewport = match &camera.viewport {
        Some(viewport) => Vec4::new(viewport.physical_position.x as f32, viewport.physical_position.y as f32, viewport.physical_size.x as f32, viewport.physical_size.y as f32),
        None => {
            let size = camera.physical_target_size.unwrap_or(UVec2::ONE);
            Vec4::new(0.0, 0.0, size.x as f32, size.y as f32)
        }
    };
    let view_from_clip = view.clip_from_view.inverse();
    let world_from_clip = view.world_from_view.to_matrix() * view_from_clip;
    let mut values = vec![viewport.to_array()];
    values.extend(view_from_clip.to_cols_array_2d());
    values.extend(world_from_clip.to_cols_array_2d());
    values.push(view.world_from_view.translation().extend(time).to_array());
    debug_assert_eq!(values.len(), VIEW_VECS);
    values
}

fn bytes(values: &[[f32; 4]]) -> Vec<u8> {
    values.iter().flatten().flat_map(|value| value.to_le_bytes()).collect()
}

#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn prepare_post_volumes(
    mut commands: Commands,
    pipelines: Option<ResMut<PostVolumePipelines>>,
    cache: Res<PipelineCache>,
    device: Res<RenderDevice>,
    images: Res<RenderAssets<GpuImage>>,
    fallback: Res<FallbackImage>,
    views: Query<(Entity, &PostVolumePass, &ViewTarget, &ExtractedView, &ExtractedCamera, &Msaa)>,
    stale: Query<Entity, (With<PreparedVolumes>, Without<PostVolumePass>)>,
) {
    for entity in &stale {
        commands.entity(entity).remove::<PreparedVolumes>();
    }
    let Some(mut pipelines) = pipelines else {
        return;
    };
    for (entity, volumes, target, view, camera, msaa) in &views {
        let Some(mask) = images.get(&volumes.mask) else {
            commands.entity(entity).remove::<PreparedVolumes>();
            continue;
        };
        let multisampled = msaa.samples() > 1;
        let format = target.main_texture_format();
        let base = view_values(view, camera, volumes.time);
        let extent = mask.texture_descriptor.size;
        let groups = UVec2::new(extent.width.div_ceil(TILE), extent.height.div_ceil(TILE)).max(UVec2::ONE);
        let silhouettes = volumes.steps.iter().any(|step| matches!(step, PassStep::Builtin(layers) if layers.iter().any(|layer| layer.reach > 0.0)));
        let tile_count = if silhouettes { groups.x * groups.y } else { 1 };
        let tiles = device.create_buffer(&BufferDescriptor { label: Some("shade_post_volume_tiles"), size: u64::from(tile_count) * 4, usage: BufferUsages::STORAGE, mapped_at_creation: false });
        let mut passes = Vec::with_capacity(volumes.steps.len());
        for step in &volumes.steps {
            let mut values = base.clone();
            let (pipeline, layout, textures) = match step {
                PassStep::Builtin(layers) => {
                    values.push([layers.len() as f32, 0.0, 0.0, 0.0]);
                    for layer in layers {
                        values.push(layer.header());
                        values.extend(layer.data.iter().copied());
                    }
                    values.resize(VIEW_VECS + 1 + MAX_LAYERS * (1 + SLOTS * 4), [0.0; 4]);
                    (pipelines.pipeline(&cache, &VOLUME_SHADER, format, multisampled, false), pipelines.layout(multisampled, false).clone(), None)
                }
                PassStep::Shader(shader) => {
                    values.push([shader.slot as f32, shader.intensity, shader.texture_mask, 0.0]);
                    values.extend(shader.params.iter().copied());
                    let textures = shader
                        .textures
                        .iter()
                        .map(|texture| match texture.as_ref().and_then(|handle| images.get(handle)) {
                            Some(image) => (image.texture_view.clone(), image.sampler.clone()),
                            None => (fallback.d2.texture_view.clone(), fallback.d2.sampler.clone()),
                        })
                        .collect();
                    (pipelines.pipeline(&cache, &shader.shader, format, multisampled, true), pipelines.layout(multisampled, true).clone(), Some(textures))
                }
            };
            let buffer = device.create_buffer_with_data(&BufferInitDescriptor { label: Some("shade_post_volume_pass"), contents: &bytes(&values), usage: BufferUsages::UNIFORM });
            passes.push(PreparedPass { pipeline, layout, buffer, textures });
        }
        commands.entity(entity).insert(PreparedVolumes { passes, mask: mask.texture_view.clone(), tiles, tile_groups: silhouettes.then_some(groups) });
    }
    if pipelines.pipelines.len() > 64 {
        let used: HashSet<AssetId<Shader>> = views.iter().flat_map(|(_, volumes, ..)| volumes.steps.iter()).filter_map(|step| match step {
            PassStep::Shader(shader) => Some(shader.shader.id()),
            PassStep::Builtin(_) => None,
        }).chain(std::iter::once(VOLUME_SHADER.id())).collect();
        pipelines.pipelines.retain(|key, _| used.contains(&key.shader));
    }
}

fn post_volumes(view: ViewQuery<(&ViewTarget, &ViewDepthStencilTexture, &PreparedVolumes)>, pipelines: Option<Res<PostVolumePipelines>>, cache: Res<PipelineCache>, mut ctx: RenderContext) {
    let (target, depth, prepared) = view.into_inner();
    let Some(pipelines) = pipelines else {
        return;
    };
    if !depth.texture().usage().contains(TextureUsages::TEXTURE_BINDING) {
        return;
    }
    let Some(depth_view) = depth.attachment.depth_stencil_views().depth_only_view() else {
        return;
    };
    let device = ctx.render_device().clone();
    let diagnostics = ctx.diagnostic_recorder();
    let diagnostics = diagnostics.as_deref();
    let span = diagnostics.time_span(ctx.command_encoder(), "post_volumes");
    if let (Some(groups), Some(tiles)) = (prepared.tile_groups, cache.get_compute_pipeline(pipelines.tiles)) {
        let group = device.create_bind_group(
            "shade_post_volume_tiles",
            &cache.get_bind_group_layout(&pipelines.tile_layout),
            &BindGroupEntries::sequential((&prepared.mask, prepared.tiles.as_entire_binding())),
        );
        let mut pass = ctx.command_encoder().begin_compute_pass(&ComputePassDescriptor { label: Some("shade_post_volume_tiles"), timestamp_writes: None });
        pass.set_pipeline(tiles);
        pass.set_bind_group(0, &group, &[]);
        pass.dispatch_workgroups(groups.x, groups.y, 1);
    }
    for pass in &prepared.passes {
        let Some(pipeline) = cache.get_render_pipeline(pass.pipeline) else {
            continue;
        };
        let layout = cache.get_bind_group_layout(&pass.layout);
        let post = target.post_process_write();
        let group = match &pass.textures {
            None => device.create_bind_group(
                "shade_post_volume",
                &layout,
                &BindGroupEntries::sequential((post.source, &pipelines.sampler, &prepared.mask, depth_view, pass.buffer.as_entire_binding(), prepared.tiles.as_entire_binding())),
            ),
            Some(textures) => device.create_bind_group(
                "shade_post_shader",
                &layout,
                &BindGroupEntries::sequential((
                    post.source,
                    &pipelines.sampler,
                    &prepared.mask,
                    depth_view,
                    pass.buffer.as_entire_binding(),
                    &textures[0].0,
                    &textures[0].1,
                    &textures[1].0,
                    &textures[1].1,
                    &textures[2].0,
                    &textures[2].1,
                    &textures[3].0,
                    &textures[3].1,
                )),
            ),
        };
        let mut render_pass = ctx.command_encoder().begin_render_pass(&RenderPassDescriptor {
            label: Some("shade_post_volume"),
            color_attachments: &[Some(RenderPassColorAttachment { view: post.destination, depth_slice: None, resolve_target: None, ops: Operations::default() })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        render_pass.set_pipeline(pipeline);
        render_pass.set_bind_group(0, &group, &[]);
        render_pass.draw(0..3, 0..1);
    }
    span.end(ctx.command_encoder());
}

pub struct PostVolumePlugin;

impl Plugin for PostVolumePlugin {
    fn build(&self, app: &mut App) {
        {
            let mut shaders = app.world_mut().resource_mut::<Assets<Shader>>();
            shaders
                .insert(VOLUME_SHADER.id(), Shader::from_wesl(format!("{COMMON}{}", include_str!("post_volume.wesl")), "shade/post_volume.wesl"))
                .expect("post volume shader handle is free");
            shaders.insert(MASK_SHADER.id(), Shader::from_wesl(String::from(MASK_SOURCE), "shade/post_mask.wesl")).expect("post mask shader handle is free");
            shaders.insert(TILE_SHADER.id(), Shader::from_wesl(String::from(include_str!("post_tiles.wesl")), "shade/post_tiles.wesl")).expect("post tile shader handle is free");
            shaders
                .insert(MASK_OVERLAP_SHADER.id(), Shader::from_wesl(format!("{MASK_SOURCE}{}", super::overlap_box::basic_module(MASK_DATA_BINDING)), "shade/overlap_post_mask.wesl"))
                .expect("post mask overlap shader handle is free");
        }
        app.add_plugins((MaterialPlugin::<PostMaskMaterial>::default(), ExtractComponentPlugin::<PostVolumePass>::default())).init_resource::<PostVolumeRenderer>();
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
            return;
        };
        render_app.add_systems(RenderStartup, init_pipelines).add_systems(Render, prepare_post_volumes.in_set(RenderSystems::PrepareBindGroups)).add_systems(
            Core3d,
            post_volumes
                .in_set(Core3dSystems::PostProcess)
                .after(tonemapping)
                .before(super::post_extras::lut_pass)
                .before(bevy::anti_alias::fxaa::fxaa)
                .before(bevy::anti_alias::smaa::smaa),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::datatypes::Color3;

    fn effect(kind: EffectKind) -> Effect {
        Effect { kind, intensity: 1.0 }
    }

    fn outline(thickness: f32) -> Effect {
        effect(EffectKind::Outline { color: Color3::BLACK, thickness, depth_threshold: 0.05, normal_threshold: 40.0 })
    }

    fn shader(path: &str) -> Effect {
        effect(EffectKind::Shader { path: path.into(), parameters: Default::default(), textures: Default::default() })
    }

    #[test]
    fn steps_follow_each_volume_stack_in_order() {
        let first = [outline(3.0), effect(EffectKind::Cel { bands: 3, smoothness: 0.1, shadow_tint: Color3::WHITE }), effect(EffectKind::Blur { radius: 4.0 })];
        let second = [shader("shaders/a.shadcode"), effect(EffectKind::Posterize { levels: 4 })];
        let third = [outline(6.0)];
        let steps = plan_steps(&[(1, &first), (2, &second), (5, &third)]);
        assert_eq!(steps.len(), 4);
        let kinds = |step: &Planned, slot: usize| match step {
            Planned::Builtin { data, .. } => data[slot][0],
            Planned::Shader { .. } => -1.0,
        };
        let Planned::Builtin { reach, .. } = &steps[0] else { panic!("step 0 starts with the built-in pass") };
        assert_eq!(*reach, 6.0);
        assert_eq!((kinds(&steps[0], 1), kinds(&steps[0], 2), kinds(&steps[0], 5)), (KIND_OUTLINE, 0.0, KIND_OUTLINE));
        assert!(matches!(&steps[1], Planned::Shader { slot: 2, effect } if effect.kind.name() == "ShaderEffect"));
        assert_eq!((kinds(&steps[2], 1), kinds(&steps[2], 2), kinds(&steps[2], 5)), (KIND_CEL, KIND_POSTERIZE, 0.0));
        let Planned::Builtin { reach, data } = &steps[2] else { panic!("step 1 is built in") };
        assert_eq!(*reach, 0.0);
        assert_eq!(data[SLOTS + 1][0], 3.0, "Bands sit in the slot's first parameter row");
        assert_eq!(data[SLOTS + 2][0], 4.0);
        assert_eq!(kinds(&steps[3], 1), KIND_BLUR);
        assert!(plan_steps(&[]).is_empty());
        assert_eq!(plan_steps(&[(3, &[shader("x.shadcode"), shader("y.shadcode")])]).len(), 2);
    }

    #[test]
    fn pointwise_layers_share_a_pass_until_a_neighbour_read_or_shader() {
        let layer = |kind: f32, reach: f32| {
            let mut data = vec![[0.0f32; 4]; SLOTS * 4];
            data[1][0] = kind;
            PassStep::Builtin(vec![BuiltinLayer { reach, data }])
        };
        let shader = PassStep::Shader(ShaderStep {
            shader: Handle::default(),
            slot: 1,
            intensity: 1.0,
            texture_mask: 0.0,
            params: [[0.0; 4]; crate::shading::parameters::MAX_PARAMETERS],
            textures: Default::default(),
        });
        let steps = vec![
            layer(KIND_CEL, 0.0),
            layer(KIND_OUTLINE, 3.0),
            layer(KIND_BLUR, 0.0),
            layer(KIND_POSTERIZE, 0.0),
            shader,
            layer(KIND_GRADE, 0.0),
            layer(KIND_PIXELATE, 0.0),
        ];
        let fused = fuse(steps);
        let kinds: Vec<Vec<f32>> = fused
            .iter()
            .map(|step| match step {
                PassStep::Builtin(layers) => layers.iter().map(|layer| layer.data[1][0]).collect(),
                PassStep::Shader(_) => Vec::new(),
            })
            .collect();
        assert_eq!(kinds, vec![vec![KIND_CEL, KIND_OUTLINE], vec![KIND_BLUR, KIND_POSTERIZE], vec![], vec![KIND_GRADE], vec![KIND_PIXELATE]]);
        let PassStep::Builtin(group) = &fused[0] else { panic!("the first pass is built in") };
        assert_eq!((group[0].reach, group[1].reach), (0.0, 3.0));
        let many = fuse((0..MAX_LAYERS + 2).map(|_| layer(KIND_CEL, 0.0)).collect());
        assert_eq!(many.len(), 2);
    }

    #[test]
    fn packing_converts_colours_and_angles() {
        let packed = pack(&Effect { kind: EffectKind::Outline { color: Color3::WHITE, thickness: 40.0, depth_threshold: 0.2, normal_threshold: 90.0 }, intensity: 0.5 }).unwrap();
        assert_eq!(packed[0][..2], [KIND_OUTLINE, 0.5]);
        assert_eq!(packed[1], [1.0, 1.0, 1.0, crate::instance::post_volume::MAX_THICKNESS]);
        assert!((packed[2][1] - 1.0).abs() < 1e-5);
        let grade = pack(&effect(EffectKind::Grade {
            exposure: 1.0,
            brightness: 0.0,
            contrast: 0.0,
            saturation: 0.0,
            temperature: 0.0,
            tint: 0.0,
            hue: 180.0,
            tint_color: Color3::new(0.5, 0.5, 0.5),
        }))
        .unwrap();
        assert!((grade[2][2] - std::f32::consts::PI).abs() < 1e-5);
        assert!((grade[3][0] - 0.214).abs() < 0.01, "TintColor is converted to linear: {}", grade[3][0]);
        assert!(pack(&shader("s.shadcode")).is_none());
    }
}
