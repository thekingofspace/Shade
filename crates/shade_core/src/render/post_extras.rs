use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use bevy::anti_alias::taa::TemporalAntiAliasing;
use bevy::asset::{AssetPath, RenderAssetUsages, embedded_asset, embedded_path};
use bevy::camera::visibility::RenderLayers;
use bevy::core_pipeline::prepass::{DeferredPrepass, DepthPrepass, MotionVectorPrepass};
use bevy::core_pipeline::schedule::{Core3d, Core3dSystems};
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::core_pipeline::FullscreenShader;
use bevy::material::OpaqueRendererMethod;
use bevy::pbr::{ScreenSpaceAmbientOcclusion, ScreenSpaceReflections};
use bevy::post_process::dof::{DepthOfField, DepthOfFieldMode as BevyDepthOfFieldMode};
use bevy::post_process::motion_blur::MotionBlur;
use bevy::prelude::*;
use bevy::render::extract_component::{ExtractComponent, ExtractComponentPlugin};
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_resource::binding_types::{sampler, texture_2d, uniform_buffer};
use bevy::render::render_resource::{
    BindGroup, BindGroupEntries, BindGroupLayoutDescriptor, BindGroupLayoutEntries, Buffer, BufferInitDescriptor, BufferUsages, CachedRenderPipelineId,
    ColorTargetState, ColorWrites, Extent3d, FilterMode, FragmentState, Operations, PipelineCache, RenderPassColorAttachment, RenderPassDescriptor,
    RenderPipelineDescriptor, Sampler, SamplerBindingType, SamplerDescriptor, ShaderStages, TextureDimension, TextureFormat, TextureSampleType,
};
use bevy::render::renderer::{RenderContext, RenderDevice, RenderQueue, ViewQuery};
use bevy::render::texture::GpuImage;
use bevy::render::view::{PostProcessBindGroupCache, PostProcessBindGroupCacheBuilder, ViewTarget};
use bevy::render::{Render, RenderApp, RenderStartup, RenderSystems};
use bevy::shader::{Shader, ShaderRef};

use super::environment::Environment;
use super::shadow_dither::PartMaterial;
use crate::enums::{DepthOfFieldMode, ReflectionQuality, Tonemapper};
use crate::instance::lighting::PostProcessingState;
use crate::output::OutputSink;
use crate::scene::ActiveProject;

const DOF_MAX_DEPTH: f32 = 2000.0;
const FIRST_PART_LAYER: usize = 64;

pub fn tonemapping(post: Option<&PostProcessingState>) -> Option<Tonemapping> {
    Some(match post?.tonemapper {
        Tonemapper::Automatic => return None,
        Tonemapper::None => Tonemapping::None,
        Tonemapper::Reinhard => Tonemapping::Reinhard,
        Tonemapper::ReinhardLuminance => Tonemapping::ReinhardLuminance,
        Tonemapper::AcesFitted => Tonemapping::AcesFitted,
        Tonemapper::AgX => Tonemapping::AgX,
        Tonemapper::SomewhatBoringDisplayTransform => Tonemapping::SomewhatBoringDisplayTransform,
        Tonemapper::TonyMcMapface => Tonemapping::TonyMcMapface,
        Tonemapper::BlenderFilmic => Tonemapping::BlenderFilmic,
        Tonemapper::KhronosPbrNeutral => Tonemapping::KhronosPbrNeutral,
    })
}

pub fn reflections_enabled(post: Option<&PostProcessingState>) -> bool {
    post.is_some_and(|post| post.screen_space_reflections)
}

pub fn reflection_settings(quality: ReflectionQuality) -> ScreenSpaceReflections {
    let base = ScreenSpaceReflections { min_perceptual_roughness: 0.0..0.0, max_perceptual_roughness: 0.45..0.55, thickness: 0.4, ..ScreenSpaceReflections::default() };
    match quality {
        ReflectionQuality::Low => ScreenSpaceReflections { linear_steps: 6, bisection_steps: 2, ..base },
        ReflectionQuality::Medium => ScreenSpaceReflections { linear_steps: 12, bisection_steps: 4, ..base },
        ReflectionQuality::High => ScreenSpaceReflections { linear_steps: 32, bisection_steps: 6, ..base },
    }
}

pub fn depth_of_field(post: &PostProcessingState) -> DepthOfField {
    let sensor_height = DepthOfField::default().sensor_height;
    DepthOfField {
        mode: match post.depth_of_field_mode {
            DepthOfFieldMode::Gaussian => BevyDepthOfFieldMode::Gaussian,
            DepthOfFieldMode::Bokeh => BevyDepthOfFieldMode::Bokeh,
        },
        focal_distance: post.focus_distance.max(0.1),
        aperture_f_stops: post.aperture.max(0.5) * sensor_height,
        sensor_height,
        max_circle_of_confusion_diameter: post.max_blur.max(1.0),
        max_depth: DOF_MAX_DEPTH,
        ..DepthOfField::default()
    }
}

pub fn motion_blur(post: &PostProcessingState) -> MotionBlur {
    MotionBlur { shutter_angle: (post.shutter_angle / 360.0).clamp(0.0, 1.0), samples: post.motion_blur_samples.clamp(1, 32) as u32 }
}

fn same_dof(a: &DepthOfField, b: &DepthOfField) -> bool {
    a.mode == b.mode
        && a.focal_distance == b.focal_distance
        && a.aperture_f_stops == b.aperture_f_stops
        && a.max_circle_of_confusion_diameter == b.max_circle_of_confusion_diameter
        && a.max_depth == b.max_depth
}

#[derive(Component, Clone, Copy, Default, PartialEq)]
pub struct AddedPrepasses {
    motion: bool,
    depth: bool,
}

#[derive(Component, ExtractComponent, Clone)]
#[extract_app(RenderApp)]
pub struct ShadeLut {
    pub image: Handle<Image>,
    pub size: f32,
    pub intensity: f32,
}

enum LutSlot {
    Loading(crossbeam_channel::Receiver<Result<Image, String>>),
    Ready(Handle<Image>, f32),
    Failed,
}

#[derive(Resource, Default)]
pub struct LutCache {
    slots: HashMap<PathBuf, LutSlot>,
}

pub fn parse_cube(text: &str) -> Result<(u32, Vec<[f32; 3]>), String> {
    let mut size = None;
    let mut minimum = [0.0f32; 3];
    let mut maximum = [1.0f32; 3];
    let mut values = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut parts = line.split_whitespace();
        let first = parts.next().unwrap_or_default();
        let numbers = |words: Vec<&str>| -> Result<[f32; 3], String> {
            let parsed: Vec<f32> = words.iter().map(|value| value.parse::<f32>().map_err(|error| format!("bad number {value:?}: {error}"))).collect::<Result<_, _>>()?;
            match parsed.as_slice() {
                [red, green, blue] => Ok([*red, *green, *blue]),
                _ => Err(format!("expected 3 numbers in {line:?}")),
            }
        };
        match first {
            "LUT_3D_SIZE" => {
                let value: u32 = parts.next().and_then(|value| value.parse().ok()).ok_or("bad LUT_3D_SIZE")?;
                if !(2..=128).contains(&value) {
                    return Err(format!("LUT_3D_SIZE {value} is out of range (2 to 128)"));
                }
                size = Some(value);
            }
            "DOMAIN_MIN" => minimum = numbers(parts.collect())?,
            "DOMAIN_MAX" => maximum = numbers(parts.collect())?,
            "LUT_1D_SIZE" => return Err("1D LUTs are not supported".into()),
            "TITLE" | "LUT_1D_INPUT_RANGE" | "LUT_3D_INPUT_RANGE" => {}
            _ => {
                let color = numbers(line.split_whitespace().collect())?;
                values.push([0, 1, 2].map(|axis| (color[axis] - minimum[axis]) / (maximum[axis] - minimum[axis]).max(1e-6)));
            }
        }
    }
    let size = size.ok_or("missing LUT_3D_SIZE")?;
    let expected = (size * size * size) as usize;
    if values.len() != expected {
        return Err(format!("expected {expected} entries, found {}", values.len()));
    }
    Ok((size, values))
}

pub fn strip_from_cube(size: u32, values: &[[f32; 3]]) -> Vec<u8> {
    let width = size * size;
    let mut data = vec![0u8; (width * size * 4) as usize];
    for blue in 0..size {
        for green in 0..size {
            for red in 0..size {
                let value = values[(red + green * size + blue * size * size) as usize];
                let x = blue * size + red;
                let offset = ((green * width + x) * 4) as usize;
                for channel in 0..3 {
                    data[offset + channel] = (value[channel].clamp(0.0, 1.0) * 255.0).round() as u8;
                }
                data[offset + 3] = 255;
            }
        }
    }
    data
}

fn lut_image(data: Vec<u8>, size: u32) -> Image {
    let mut image = Image::new(
        Extent3d { width: size * size, height: size, depth_or_array_layers: 1 },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8Unorm,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = bevy::image::ImageSampler::linear();
    image
}

pub fn strip_size(width: u32, height: u32) -> Option<u32> {
    (height >= 2 && height <= 128 && width == height * height).then_some(height)
}

pub fn load_lut(path: &Path) -> Result<Image, String> {
    let bytes = crate::pack::read(path).map_err(|error| format!("{}: {error}", path.display()))?;
    let extension = path.extension().map(|extension| extension.to_string_lossy().to_lowercase()).unwrap_or_default();
    if extension == "cube" {
        let text = String::from_utf8_lossy(&bytes);
        let (size, values) = parse_cube(&text).map_err(|error| format!("{}: {error}", path.display()))?;
        return Ok(lut_image(strip_from_cube(size, &values), size));
    }
    let image = image::load_from_memory(&bytes).map_err(|error| format!("{}: {error}", path.display()))?;
    let size = strip_size(image.width(), image.height())
        .ok_or_else(|| format!("{}: a LUT image must be a horizontal strip N*N wide and N tall (for example 256x16), not {}x{}", path.display(), image.width(), image.height()))?;
    Ok(lut_image(image.into_rgba8().into_raw(), size))
}

impl LutCache {
    fn get(&mut self, path: PathBuf, images: &mut Assets<Image>, output: &OutputSink) -> Option<(Handle<Image>, f32)> {
        if let Some(LutSlot::Loading(receiver)) = self.slots.get(&path)
            && let Ok(result) = receiver.try_recv()
        {
            let slot = match result {
                Ok(image) => {
                    let size = image.height() as f32;
                    LutSlot::Ready(images.add(image), size)
                }
                Err(message) => {
                    output.warn(format!("Color grading LUT failed to load: {message}"));
                    LutSlot::Failed
                }
            };
            self.slots.insert(path.clone(), slot);
        }
        match self.slots.get(&path) {
            Some(LutSlot::Ready(handle, size)) => Some((handle.clone(), *size)),
            Some(_) => None,
            None => {
                let (sender, receiver) = crossbeam_channel::bounded(1);
                let source = path.clone();
                crate::tasks::spawn_blocking(move || {
                    let _ = sender.send(load_lut(&source));
                });
                self.slots.insert(path, LutSlot::Loading(receiver));
                None
            }
        }
    }

    fn retain(&mut self, used: Option<&PathBuf>, images: &mut Assets<Image>) {
        self.slots.retain(|path, slot| {
            let keep = Some(path) == used;
            if !keep && let LutSlot::Ready(handle, _) = slot {
                images.remove(handle.id());
            }
            keep
        });
    }
}

type ExtrasCamera<'a> = (
    Entity,
    Option<&'a mut DepthOfField>,
    Option<&'a mut MotionBlur>,
    Option<&'a ShadeLut>,
    Option<&'a ScreenSpaceReflections>,
    Option<&'a AddedPrepasses>,
    Has<TemporalAntiAliasing>,
    Has<ScreenSpaceAmbientOcclusion>,
    Has<DepthPrepass>,
    Has<MotionVectorPrepass>,
);

#[allow(clippy::too_many_arguments)]
pub fn apply_post_extras(
    mut commands: Commands,
    environment: Res<Environment>,
    project: Option<Res<ActiveProject>>,
    output: Res<OutputSink>,
    mut luts: ResMut<LutCache>,
    mut images: ResMut<Assets<Image>>,
    mut cameras: Query<ExtrasCamera, super::hooks::GameViews>,
) {
    let post = environment.post.as_ref();
    let lut_path = post
        .filter(|post| post.lut_intensity > 0.0 && !post.color_grading_lut.trim().is_empty())
        .and_then(|post| project.as_ref().map(|project| project.vfs.root().join(post.color_grading_lut.trim())));
    luts.retain(lut_path.as_ref(), &mut images);
    let lut = lut_path.and_then(|path| luts.get(path, &mut images, &output)).map(|(image, size)| ShadeLut { image, size, intensity: post.map(|post| post.lut_intensity).unwrap_or(1.0) });
    let reflections = reflections_enabled(post);
    for (entity, dof, blur, current_lut, ssr, added, taa, ssao, has_depth, has_motion) in &mut cameras {
        let mut camera = commands.entity(entity);
        let mut added = added.copied().unwrap_or_default();
        let before = added;
        match (post.filter(|post| post.depth_of_field), dof) {
            (Some(post), Some(mut current)) => {
                let desired = depth_of_field(post);
                if !same_dof(&current, &desired) {
                    *current = desired;
                }
            }
            (Some(post), None) => {
                camera.insert(depth_of_field(post));
            }
            (None, Some(_)) => {
                camera.remove::<DepthOfField>();
            }
            (None, None) => {}
        }
        match (post.filter(|post| post.motion_blur), blur) {
            (Some(post), Some(mut current)) => {
                let desired = motion_blur(post);
                if current.shutter_angle != desired.shutter_angle || current.samples != desired.samples {
                    *current = desired;
                }
            }
            (Some(post), None) => {
                added.motion |= !has_motion;
                camera.insert(motion_blur(post));
            }
            (None, Some(_)) => {
                camera.remove::<MotionBlur>();
                if added.motion && !taa {
                    camera.remove::<MotionVectorPrepass>();
                }
                added.motion = false;
            }
            (None, None) => {}
        }
        match (reflections, ssr) {
            (true, None) => {
                added.depth |= !has_depth;
                camera.insert(reflection_settings(post.map(|post| post.reflection_quality).unwrap_or_default()));
            }
            (true, Some(current)) => {
                let desired = reflection_settings(post.map(|post| post.reflection_quality).unwrap_or_default());
                if current.linear_steps != desired.linear_steps || current.bisection_steps != desired.bisection_steps {
                    camera.insert(desired);
                }
            }
            (false, Some(_)) => {
                camera.remove::<(ScreenSpaceReflections, DeferredPrepass)>();
                if added.depth && !taa && !ssao {
                    camera.remove::<DepthPrepass>();
                }
                added.depth = false;
            }
            (false, None) => {}
        }
        match (&lut, current_lut) {
            (Some(lut), Some(current)) => {
                if current.image != lut.image || current.size != lut.size || current.intensity != lut.intensity {
                    camera.insert(lut.clone());
                }
            }
            (Some(lut), None) => {
                camera.insert(lut.clone());
            }
            (None, Some(_)) => {
                camera.remove::<ShadeLut>();
            }
            (None, None) => {}
        }
        if added != before {
            camera.insert(added);
        }
    }
}

#[derive(Default)]
pub struct DeferredState {
    active: bool,
    cameras: HashSet<Entity>,
}

fn deferred_safe(material: &PartMaterial) -> bool {
    let base = &material.base;
    matches!(base.alpha_mode, AlphaMode::Opaque | AlphaMode::Mask(_)) && base.diffuse_transmission <= 0.0 && base.specular_transmission <= 0.0
}

fn desired_method(material: &PartMaterial, deferred: bool) -> OpaqueRendererMethod {
    if deferred && deferred_safe(material) { OpaqueRendererMethod::Deferred } else { OpaqueRendererMethod::Auto }
}

fn draws_parts(layers: Option<&RenderLayers>) -> bool {
    match layers {
        None => true,
        Some(layers) => layers.intersects(&RenderLayers::layer(0)) || layers.iter().any(|layer| layer >= FIRST_PART_LAYER),
    }
}

#[allow(clippy::type_complexity)]
pub fn apply_deferred_parts(
    mut commands: Commands,
    environment: Res<Environment>,
    mut state: Local<DeferredState>,
    mut materials: ResMut<Assets<PartMaterial>>,
    mut events: MessageReader<AssetEvent<PartMaterial>>,
    others: Query<(Entity, Option<&RenderLayers>, Has<DeferredPrepass>), (With<Camera3d>, Without<super::GameCamera>, Without<super::hooks::GameView>)>,
) {
    let active = reflections_enabled(environment.post.as_ref());
    let toggled = active != state.active;
    state.active = active;
    if toggled {
        events.clear();
        let ids: Vec<AssetId<PartMaterial>> = materials.ids().collect();
        for id in ids {
            let wanted = materials.get(id).map(|material| desired_method(material, active));
            if let Some(wanted) = wanted
                && materials.get(id).is_some_and(|material| material.base.opaque_render_method != wanted)
                && let Some(mut material) = materials.get_mut(id)
            {
                material.base.opaque_render_method = wanted;
            }
        }
    } else if active {
        let added: Vec<AssetId<PartMaterial>> = events
            .read()
            .filter_map(|event| match event {
                AssetEvent::Added { id } | AssetEvent::Modified { id } => Some(*id),
                _ => None,
            })
            .collect();
        for id in added {
            let wanted = materials.get(id).map(|material| desired_method(material, true));
            if let Some(wanted) = wanted
                && materials.get(id).is_some_and(|material| material.base.opaque_render_method != wanted)
                && let Some(mut material) = materials.get_mut(id)
            {
                material.base.opaque_render_method = wanted;
            }
        }
    } else {
        events.clear();
    }
    if active {
        for (entity, layers, deferred) in &others {
            if draws_parts(layers) && !deferred && state.cameras.insert(entity) {
                commands.entity(entity).insert((DepthPrepass, DeferredPrepass, Msaa::Off));
            }
        }
    } else if !state.cameras.is_empty() {
        for entity in state.cameras.drain() {
            commands.entity(entity).try_remove::<(DeferredPrepass, DepthPrepass)>();
        }
    }
    state.cameras.retain(|entity| others.contains(*entity));
}

#[derive(Resource)]
struct LutPipeline {
    layout: BindGroupLayoutDescriptor,
    screen_sampler: Sampler,
    lut_sampler: Sampler,
    shader: Handle<Shader>,
    vertex: bevy::render::render_resource::VertexState,
    pipelines: HashMap<TextureFormat, CachedRenderPipelineId>,
}

#[derive(Component)]
pub(super) struct LutView {
    pipeline: CachedRenderPipelineId,
    buffer: Buffer,
    image: AssetId<Image>,
    cache: Option<PostProcessBindGroupCache>,
}

fn lut_shader() -> ShaderRef {
    ShaderRef::Path(AssetPath::from_path_buf(embedded_path!("lut.wesl")).with_source("embedded"))
}

fn init_lut_pipeline(mut commands: Commands, device: Res<RenderDevice>, assets: Res<AssetServer>, fullscreen: Res<FullscreenShader>) {
    let layout = BindGroupLayoutDescriptor::new(
        "shade_lut_bind_group_layout",
        &BindGroupLayoutEntries::sequential(
            ShaderStages::FRAGMENT,
            (
                texture_2d(TextureSampleType::Float { filterable: true }),
                sampler(SamplerBindingType::Filtering),
                texture_2d(TextureSampleType::Float { filterable: true }),
                sampler(SamplerBindingType::Filtering),
                uniform_buffer::<Vec4>(false),
            ),
        ),
    );
    let screen_sampler = device.create_sampler(&SamplerDescriptor::default());
    let lut_sampler = device.create_sampler(&SamplerDescriptor { mag_filter: FilterMode::Linear, min_filter: FilterMode::Linear, ..SamplerDescriptor::default() });
    let shader = match lut_shader() {
        ShaderRef::Path(path) => assets.load(path),
        ShaderRef::Handle(handle) => handle,
        ShaderRef::Default => unreachable!("the LUT shader is a path"),
    };
    commands.insert_resource(LutPipeline { layout, screen_sampler, lut_sampler, shader, vertex: fullscreen.to_vertex_state(), pipelines: HashMap::new() });
}

#[allow(clippy::too_many_arguments)]
fn prepare_lut_views(
    mut commands: Commands,
    pipeline: Option<ResMut<LutPipeline>>,
    cache: Res<PipelineCache>,
    device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
    images: Res<RenderAssets<GpuImage>>,
    mut views: Query<(Entity, &ViewTarget, Option<&ShadeLut>, Option<&mut LutView>)>,
) {
    let Some(mut pipeline) = pipeline else {
        return;
    };
    let pipeline = &mut *pipeline;
    for (entity, target, lut, view) in &mut views {
        let Some(lut) = lut else {
            if view.is_some() {
                commands.entity(entity).remove::<LutView>();
            }
            continue;
        };
        let Some(image) = images.get(&lut.image) else {
            continue;
        };
        let format = target.main_texture_format();
        let id = *pipeline.pipelines.entry(format).or_insert_with(|| {
            cache.queue_render_pipeline(RenderPipelineDescriptor {
                label: Some("shade_lut_pipeline".into()),
                layout: vec![pipeline.layout.clone()],
                vertex: pipeline.vertex.clone(),
                fragment: Some(FragmentState {
                    shader: pipeline.shader.clone(),
                    targets: vec![Some(ColorTargetState { format, blend: None, write_mask: ColorWrites::ALL })],
                    ..default()
                }),
                ..default()
            })
        });
        let settings = Vec4::new(lut.size, lut.intensity, 0.0, 0.0);
        let layout = cache.get_bind_group_layout(&pipeline.layout);
        let build = |buffer: &Buffer| {
            let (screen_sampler, lut_sampler, texture, layout) = (&pipeline.screen_sampler, &pipeline.lut_sampler, &image.texture_view, &layout);
            let device = &device;
            PostProcessBindGroupCacheBuilder::new(move |source: &bevy::render::render_resource::TextureView| {
                let group: BindGroup = device.create_bind_group(
                    "shade_lut_bind_group",
                    layout,
                    &BindGroupEntries::sequential((source, screen_sampler, texture, lut_sampler, buffer.as_entire_binding())),
                );
                (source.id(), group)
            })
            .generate_bind_groups(target)
        };
        match view {
            Some(mut view) => {
                queue.write_buffer(&view.buffer, 0, bytemuck_vec4(settings).as_slice());
                let stale = view.image != lut.image.id() || view.cache.as_ref().is_none_or(|cache| cache.should_update(target));
                if stale {
                    let groups = build(&view.buffer);
                    view.cache = Some(groups);
                    view.image = lut.image.id();
                }
                view.pipeline = id;
            }
            None => {
                let buffer = device.create_buffer_with_data(&BufferInitDescriptor {
                    label: Some("shade_lut_settings"),
                    contents: bytemuck_vec4(settings).as_slice(),
                    usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
                });
                let groups = build(&buffer);
                commands.entity(entity).insert(LutView { pipeline: id, buffer, image: lut.image.id(), cache: Some(groups) });
            }
        }
    }
}

fn bytemuck_vec4(value: Vec4) -> Vec<u8> {
    value.to_array().iter().flat_map(|component| component.to_le_bytes()).collect()
}

pub(super) fn lut_pass(view: ViewQuery<(&ViewTarget, &LutView)>, cache: Res<PipelineCache>, mut ctx: RenderContext) {
    let (target, lut) = view.into_inner();
    let Some(pipeline) = cache.get_render_pipeline(lut.pipeline) else {
        return;
    };
    let Some(groups) = lut.cache.as_ref() else {
        return;
    };
    let post = target.post_process_write();
    let group = groups.get_current_bind_group(post.source);
    let descriptor = RenderPassDescriptor {
        label: Some("shade_lut_pass"),
        color_attachments: &[Some(RenderPassColorAttachment { view: post.destination, depth_slice: None, resolve_target: None, ops: Operations::default() })],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    };
    let mut pass = ctx.command_encoder().begin_render_pass(&descriptor);
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, group, &[]);
    pass.draw(0..3, 0..1);
}

pub struct PostExtrasPlugin;

impl Plugin for PostExtrasPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "lut.wesl");
        app.init_resource::<LutCache>().add_plugins(ExtractComponentPlugin::<ShadeLut>::default());
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
            return;
        };
        render_app
            .add_systems(RenderStartup, init_lut_pipeline)
            .add_systems(Render, prepare_lut_views.in_set(RenderSystems::PrepareBindGroups))
            .add_systems(
                Core3d,
                lut_pass
                    .in_set(Core3dSystems::PostProcess)
                    .after(bevy::core_pipeline::tonemapping::tonemapping)
                    .before(bevy::anti_alias::fxaa::fxaa),
            );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cube_files_become_strips() {
        let mut text = String::from("TITLE \"identity\"\n# comment\nLUT_3D_SIZE 2\nDOMAIN_MIN 0 0 0\nDOMAIN_MAX 1 1 1\n");
        for blue in 0..2 {
            for green in 0..2 {
                for red in 0..2 {
                    text.push_str(&format!("{red} {green} {blue}\n"));
                }
            }
        }
        let (size, values) = parse_cube(&text).unwrap();
        assert_eq!(size, 2);
        assert_eq!(values[1], [1.0, 0.0, 0.0]);
        let strip = strip_from_cube(size, &values);
        assert_eq!(strip.len(), 4 * 2 * 4);
        let texel = |x: usize, y: usize| &strip[(y * 4 + x) * 4..(y * 4 + x) * 4 + 4];
        assert_eq!(texel(0, 0), &[0, 0, 0, 255]);
        assert_eq!(texel(1, 0), &[255, 0, 0, 255]);
        assert_eq!(texel(0, 1), &[0, 255, 0, 255]);
        assert_eq!(texel(2, 0), &[0, 0, 255, 255]);
        assert_eq!(texel(3, 1), &[255, 255, 255, 255]);
        assert!(parse_cube("LUT_3D_SIZE 2\n0 0 0\n").is_err());
        assert!(parse_cube("LUT_1D_SIZE 16\n").is_err());
        assert_eq!(strip_size(256, 16), Some(16));
        assert_eq!(strip_size(1024, 32), Some(32));
        assert_eq!(strip_size(512, 512), None);
    }

    #[test]
    fn post_settings_map_to_bevy() {
        let mut post = PostProcessingState::default();
        assert_eq!(tonemapping(Some(&post)), None);
        assert_eq!(tonemapping(None), None);
        post.tonemapper = Tonemapper::AgX;
        assert_eq!(tonemapping(Some(&post)), Some(Tonemapping::AgX));
        post.shutter_angle = 90.0;
        post.motion_blur_samples = 100;
        let blur = motion_blur(&post);
        assert_eq!((blur.shutter_angle, blur.samples), (0.25, 32));
        post.depth_of_field_mode = DepthOfFieldMode::Bokeh;
        post.focus_distance = 12.0;
        let dof = depth_of_field(&post);
        assert_eq!(dof.mode, BevyDepthOfFieldMode::Bokeh);
        assert_eq!(dof.focal_distance, 12.0);
        assert!((dof.aperture_f_stops / dof.sensor_height - post.aperture).abs() < 1e-4);
        assert!(!reflections_enabled(Some(&post)));
        assert!(reflection_settings(ReflectionQuality::High).linear_steps > reflection_settings(ReflectionQuality::Low).linear_steps);
        assert!(draws_parts(None));
        assert!(draws_parts(Some(&RenderLayers::from_layers(&[70]))));
        assert!(!draws_parts(Some(&RenderLayers::layer(28))));
    }
}
