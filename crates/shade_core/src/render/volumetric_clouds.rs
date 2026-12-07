use bevy::asset::{embedded_asset, load_embedded_asset};
use bevy::camera::Exposure;
use bevy::core_pipeline::core_3d::{main_opaque_pass_3d, main_transparent_pass_3d, prepare_core_3d_depth_textures};
use bevy::core_pipeline::{Core3d, Core3dSystems, FullscreenShader};
use bevy::light::DirectionalLight;
use bevy::pbr::{DistanceFog, ExtractedAtmosphere, FogFalloff};
use bevy::prelude::*;
use bevy::render::camera::ExtractedCamera;
use bevy::render::diagnostic::RecordDiagnostics;
use bevy::render::extract_component::{ComponentUniforms, DynamicUniformIndex, ExtractComponent, ExtractComponentPlugin, UniformComponentPlugin};
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_resource::binding_types::{
    sampler, texture_2d, texture_3d, texture_depth_2d, texture_depth_2d_multisampled, uniform_buffer,
};
use bevy::render::render_resource::{
    AddressMode, BindGroup, BindGroupEntries, BindGroupLayoutDescriptor, BindGroupLayoutEntries, BlendComponent, BlendFactor,
    BlendOperation, BlendState, CachedRenderPipelineId, ColorTargetState, ColorWrites, Extent3d, FilterMode, FragmentState, LoadOp,
    MultisampleState, Operations, PipelineCache, RenderPassColorAttachment, RenderPassDescriptor, RenderPipelineDescriptor, Sampler,
    SamplerBindingType, SamplerDescriptor, ShaderStages, ShaderType, StoreOp, TextureDescriptor, TextureDimension, TextureFormat,
    TextureSampleType, TextureUsages, TextureView, TextureViewDescriptor, UniformBuffer,
};
use bevy::render::renderer::{RenderContext, RenderDevice, RenderQueue, ViewQuery};
use bevy::render::texture::GpuImage;
use bevy::render::view::{ExtractedView, Msaa, ViewDepthStencilTexture, ViewTarget, ViewUniform, ViewUniformOffset, ViewUniforms};
use bevy::render::{Extract, ExtractSchedule, Render, RenderApp, RenderStartup, RenderSystems};
use bevy::shader::Shader;
use crossbeam_channel::{Receiver, bounded};
use std::collections::HashMap;

use super::cloud_noise::{self, CloudNoiseImages};
use super::environment::Environment;
use super::{ActiveGame, SunLight};
use crate::datatypes::Color3;
use crate::enums::CloudQuality;
use crate::instance::sky::VolumetricCloudsState;
use crate::instance::{ClassHandle, VolumetricClouds};
use crate::tasks::spawn_blocking;

pub const SHAPE_TILE: f32 = 4096.0;
pub const DETAIL_TILE: f32 = 512.0;
pub const WEATHER_TILE: f32 = 32768.0;
const MAX_EXTINCTION: f32 = 0.05;
const NOISE_IDLE_SECONDS: f32 = 10.0;
const SHADOW_DISTANCE: f32 = 4000.0;
const AMBIENT_TOP: f32 = 0.14;
const AMBIENT_BOTTOM: f32 = 0.06;
const SHADOW_STRENGTH: f32 = 0.6;
const FOG_HEIGHT: f32 = 250.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct QualitySettings {
    pub divisor: u32,
    pub steps: u32,
    pub light_steps: u32,
    pub detail: bool,
    pub blend: f32,
}

pub fn quality_settings(quality: CloudQuality) -> QualitySettings {
    match quality {
        CloudQuality::Low => QualitySettings { divisor: 4, steps: 32, light_steps: 3, detail: false, blend: 0.2 },
        CloudQuality::Medium => QualitySettings { divisor: 2, steps: 48, light_steps: 4, detail: true, blend: 0.15 },
        CloudQuality::High => QualitySettings { divisor: 2, steps: 96, light_steps: 6, detail: true, blend: 0.12 },
    }
}

pub fn low_resolution(size: UVec2, divisor: u32) -> UVec2 {
    let divisor = divisor.max(1);
    UVec2::new(size.x.div_ceil(divisor), size.y.div_ceil(divisor)).max(UVec2::ONE)
}

pub fn wind_period(scale: f32) -> f32 {
    WEATHER_TILE * 16.0 * scale.max(0.05)
}

#[derive(Component, Clone, Copy, Debug, Default, ShaderType, ExtractComponent)]
#[extract_app(RenderApp)]
pub struct VolumetricCloudSettings {
    pub shape: Vec4,
    pub noise: Vec4,
    pub wind: Vec4,
    pub light_direction: Vec4,
    pub light_color: Vec4,
    pub ambient_top: Vec4,
    pub ambient_bottom: Vec4,
    pub albedo: Vec4,
    pub fog: Vec4,
    pub fog_params: Vec4,
    pub march: Vec4,
    pub extra: Vec4,
}

impl VolumetricCloudSettings {
    pub fn divisor(&self) -> u32 {
        self.march.w.max(1.0) as u32
    }
}

pub struct CloudLight {
    pub toward: Vec3,
    pub radiance: Vec3,
    pub sky: Vec3,
    pub ground: Vec3,
    pub shadow: f32,
}

pub struct CloudFog {
    pub color: Vec3,
    pub density: f32,
    pub height: f32,
}

pub fn settings(clouds: &VolumetricCloudsState, wind: Vec2, light: &CloudLight, fog: Option<&CloudFog>) -> VolumetricCloudSettings {
    let quality = quality_settings(clouds.quality);
    let scale = clouds.scale.max(0.05);
    let thickness = clouds.thickness.max(1.0);
    let base = clouds.altitude;
    let color = clouds.color.to_bevy().to_linear();
    let distance = clouds.distance.max(100.0);
    let shadow = if clouds.cast_shadows { light.shadow } else { 0.0 };
    let (fog, fog_params) = match fog {
        Some(fog) => (fog.color.extend(fog.density), Vec4::new(fog.height, 0.0, distance * 0.6, distance)),
        None => (Vec4::ZERO, Vec4::new(FOG_HEIGHT, 0.0, distance * 0.6, distance)),
    };
    VolumetricCloudSettings {
        shape: Vec4::new(base, base + thickness, clouds.cover.clamp(0.0, 1.0), clouds.density.clamp(0.0, 1.0) * MAX_EXTINCTION),
        noise: Vec4::new(1.0 / (SHAPE_TILE * scale), 1.0 / (DETAIL_TILE * scale), 1.0 / (WEATHER_TILE * scale), clouds.detail.clamp(0.0, 1.0)),
        wind: wind.extend(0.0).extend(0.0),
        light_direction: light.toward.normalize_or(Vec3::Y).extend(0.6),
        light_color: light.radiance.extend(shadow),
        ambient_top: light.sky.extend(clouds.absorption.clamp(0.0, 1.0)),
        ambient_bottom: light.ground.extend(0.0),
        albedo: Vec4::new(color.red, color.green, color.blue, 1.0),
        fog,
        fog_params,
        march: Vec4::new(quality.steps as f32, quality.light_steps as f32, quality.detail as u8 as f32, quality.divisor as f32),
        extra: Vec4::new(SHADOW_DISTANCE.min(distance), (thickness * 0.75).min(1500.0), quality.blend, super::environment::NEAR_PLANE / super::environment::HORIZON_DISTANCE * 1.01),
    }
}

#[derive(Resource, Clone, Copy)]
pub struct CloudNoise {
    pub shape: AssetId<Image>,
    pub detail: AssetId<Image>,
    pub weather: AssetId<Image>,
}

#[derive(Default)]
enum NoiseSlot {
    #[default]
    Idle,
    Building(Receiver<CloudNoiseImages>),
    Ready { _held: [Handle<Image>; 3] },
}

#[derive(Resource, Default)]
pub struct VolumetricCloudState {
    noise: NoiseSlot,
    idle: f32,
    wind: Vec2,
}

fn active_clouds(game: &ActiveGame) -> Option<VolumetricCloudsState> {
    let skybox = game.data_model()?.lighting()?.skybox()?;
    skybox.children().iter().filter_map(VolumetricClouds::cast).map(|clouds| clouds.read(Clone::clone)).find(|clouds| clouds.enabled)
}

fn luminance(color: Vec3) -> f32 {
    color.dot(Vec3::new(0.2126, 0.7152, 0.0722))
}

fn tint(color: Color3) -> Vec3 {
    let linear = color.to_bevy().to_linear();
    let rgb = Vec3::new(linear.red, linear.green, linear.blue);
    rgb / luminance(rgb).max(1e-4)
}

fn cloud_light(environment: &Environment, sun: Option<(&DirectionalLight, &Transform)>, exposure: f32) -> CloudLight {
    let (toward, radiance) = match sun {
        Some((light, transform)) => {
            let color = light.color.to_linear();
            (-*transform.forward(), Vec3::new(color.red, color.green, color.blue) * light.illuminance * exposure)
        }
        None => (Vec3::Y, Vec3::ZERO),
    };
    let time = &environment.time;
    let level = luminance(radiance) * environment.manager.ambient_brightness;
    let (sky, ground) = if environment.has_sky {
        let day = environment.day;
        (
            tint(time.night_sky_color.lerp(time.day_sky_color, day)).lerp(Vec3::ONE, 0.35),
            tint(time.night_horizon_color.lerp(time.day_horizon_color, day)).lerp(Vec3::ONE, 0.5),
        )
    } else {
        (Vec3::ONE, Vec3::ONE)
    };
    let daylight = if environment.has_sky { environment.day } else { 1.0 };
    CloudLight { toward, radiance, sky: sky * level * AMBIENT_TOP, ground: ground * level * AMBIENT_BOTTOM, shadow: SHADOW_STRENGTH * (0.4 + 0.6 * daylight) }
}

fn cloud_fog(fog: &DistanceFog, environment: &Environment) -> Option<CloudFog> {
    let density = match fog.falloff {
        FogFalloff::Exponential { density } => density,
        FogFalloff::ExponentialSquared { density } => density,
        FogFalloff::Linear { end, .. } => 3.0 / end.max(1.0),
        FogFalloff::Atmospheric { extinction, .. } => extinction.max_element(),
    };
    let color = fog.color.to_linear();
    let lift = environment.atmosphere.as_ref().map(|atmosphere| atmosphere.fog_height.clamp(0.0, 1.0)).unwrap_or(0.0);
    (density > 0.0).then(|| CloudFog { color: Vec3::new(color.red, color.green, color.blue), density, height: FOG_HEIGHT * (1.0 + lift * 6.0) })
}

type CloudCamera<'a> = (Entity, &'a Exposure, Option<&'a DistanceFog>, Has<VolumetricCloudSettings>);

#[allow(clippy::too_many_arguments)]
pub fn apply_volumetric_clouds(
    mut commands: Commands,
    game: Res<ActiveGame>,
    environment: Res<Environment>,
    time: Res<Time>,
    mut state: ResMut<VolumetricCloudState>,
    mut images: ResMut<Assets<Image>>,
    suns: Query<(&DirectionalLight, &Transform), With<SunLight>>,
    cameras: Query<CloudCamera, super::hooks::GameViews>,
) {
    let clouds = if environment.has_sky && environment.manager.volumetric_clouds_enabled { active_clouds(&game) } else { None };
    let clouds = clouds.map(|clouds| VolumetricCloudsState { quality: super::quality::cap_clouds(clouds.quality, &environment.quality), ..clouds });
    let Some(clouds) = clouds else {
        for (camera, _, _, has) in &cameras {
            if has {
                commands.entity(camera).remove::<VolumetricCloudSettings>();
            }
        }
        state.idle += time.delta_secs();
        if state.idle > NOISE_IDLE_SECONDS && !matches!(state.noise, NoiseSlot::Idle) {
            state.noise = NoiseSlot::Idle;
            commands.remove_resource::<CloudNoise>();
        }
        return;
    };
    state.idle = 0.0;
    let state = &mut *state;
    let mut ready = None;
    match &state.noise {
        NoiseSlot::Idle => {
            let (sender, receiver) = bounded(1);
            spawn_blocking(move || {
                let _ = sender.send(cloud_noise::build());
            });
            state.noise = NoiseSlot::Building(receiver);
        }
        NoiseSlot::Building(receiver) => {
            if let Ok(built) = receiver.try_recv() {
                ready = Some(built);
            }
        }
        NoiseSlot::Ready { .. } => {}
    }
    if let Some(built) = ready {
        let handles = [images.add(built.shape), images.add(built.detail), images.add(built.weather)];
        commands.insert_resource(CloudNoise { shape: handles[0].id(), detail: handles[1].id(), weather: handles[2].id() });
        state.noise = NoiseSlot::Ready { _held: handles };
    }
    if !matches!(state.noise, NoiseSlot::Ready { .. }) {
        return;
    }
    let angle = clouds.wind_angle.to_radians();
    let period = wind_period(clouds.scale);
    state.wind += Vec2::new(angle.cos(), angle.sin()) * clouds.speed * time.delta_secs();
    state.wind = Vec2::new(state.wind.x.rem_euclid(period), state.wind.y.rem_euclid(period));
    let sun = suns.iter().next();
    for (camera, exposure, fog, _) in &cameras {
        let light = cloud_light(&environment, sun, exposure.exposure());
        let fog = fog.and_then(|fog| cloud_fog(fog, &environment));
        commands.entity(camera).insert(settings(&clouds, state.wind, &light, fog.as_ref()));
    }
}

fn extract_cloud_noise(mut commands: Commands, noise: Extract<Option<Res<CloudNoise>>>) {
    match noise.as_deref() {
        Some(noise) => commands.insert_resource(*noise),
        None => commands.remove_resource::<CloudNoise>(),
    }
}

#[derive(Clone, Copy, Debug, Default, ShaderType)]
struct CloudFrame {
    previous_clip_from_world: Mat4,
    size: Vec4,
    params: Vec4,
}

struct Target {
    color: TextureView,
    info: TextureView,
}

#[derive(Component)]
pub struct CloudTargets {
    full: UVec2,
    low: UVec2,
    march: Target,
    history: [Target; 2],
    current: usize,
    frame: u32,
    previous: Option<Mat4>,
    uniform: UniformBuffer<CloudFrame>,
}

#[derive(Component)]
pub struct CloudBindGroups {
    march: BindGroup,
    temporal: BindGroup,
    composite: BindGroup,
}

#[derive(Component)]
pub struct CloudPipelineIds {
    march: CachedRenderPipelineId,
    temporal: CachedRenderPipelineId,
    composite: CachedRenderPipelineId,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Pass {
    March,
    Temporal,
    Composite,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct PipelineKey {
    pass: Pass,
    depth_samples: u32,
    samples: u32,
    format: TextureFormat,
}

#[derive(Resource)]
pub struct CloudPipeline {
    march: [BindGroupLayoutDescriptor; 2],
    temporal: BindGroupLayoutDescriptor,
    composite: [BindGroupLayoutDescriptor; 2],
    repeat: Sampler,
    clamp: Sampler,
    shader: Handle<Shader>,
    fullscreen: FullscreenShader,
    pipelines: HashMap<PipelineKey, CachedRenderPipelineId>,
}

const COLOR_FORMAT: TextureFormat = TextureFormat::Rgba16Float;
const INFO_FORMAT: TextureFormat = TextureFormat::Rg32Float;

fn depth_entry(multisampled: bool) -> bevy::render::render_resource::BindGroupLayoutEntryBuilder {
    if multisampled { texture_depth_2d_multisampled() } else { texture_depth_2d() }
}

fn init_cloud_pipeline(mut commands: Commands, device: Res<RenderDevice>, asset_server: Res<AssetServer>, fullscreen: Res<FullscreenShader>) {
    let float = TextureSampleType::Float { filterable: true };
    let unfiltered = TextureSampleType::Float { filterable: false };
    let march = |multisampled: bool| {
        BindGroupLayoutDescriptor::new(
            "volumetric_clouds_march_layout",
            &BindGroupLayoutEntries::with_indices(
                ShaderStages::FRAGMENT,
                (
                    (0, uniform_buffer::<ViewUniform>(true)),
                    (1, uniform_buffer::<VolumetricCloudSettings>(true)),
                    (2, uniform_buffer::<CloudFrame>(false)),
                    (3, depth_entry(multisampled)),
                    (4, texture_3d(float)),
                    (5, texture_3d(float)),
                    (6, texture_2d(float)),
                    (7, sampler(SamplerBindingType::Filtering)),
                ),
            ),
        )
    };
    let composite = |multisampled: bool| {
        BindGroupLayoutDescriptor::new(
            "volumetric_clouds_composite_layout",
            &BindGroupLayoutEntries::with_indices(
                ShaderStages::FRAGMENT,
                (
                    (0, uniform_buffer::<ViewUniform>(true)),
                    (1, uniform_buffer::<VolumetricCloudSettings>(true)),
                    (2, uniform_buffer::<CloudFrame>(false)),
                    (3, depth_entry(multisampled)),
                    (4, texture_3d(float)),
                    (5, texture_3d(float)),
                    (6, texture_2d(float)),
                    (7, sampler(SamplerBindingType::Filtering)),
                    (13, texture_2d(float)),
                    (14, texture_2d(unfiltered)),
                ),
            ),
        )
    };
    let temporal = BindGroupLayoutDescriptor::new(
        "volumetric_clouds_temporal_layout",
        &BindGroupLayoutEntries::with_indices(
            ShaderStages::FRAGMENT,
            (
                (0, uniform_buffer::<ViewUniform>(true)),
                (1, uniform_buffer::<VolumetricCloudSettings>(true)),
                (2, uniform_buffer::<CloudFrame>(false)),
                (8, sampler(SamplerBindingType::Filtering)),
                (9, texture_2d(float)),
                (10, texture_2d(unfiltered)),
                (11, texture_2d(float)),
            ),
        ),
    );
    let repeat = device.create_sampler(&SamplerDescriptor {
        label: Some("volumetric_clouds_repeat"),
        address_mode_u: AddressMode::Repeat,
        address_mode_v: AddressMode::Repeat,
        address_mode_w: AddressMode::Repeat,
        mag_filter: FilterMode::Linear,
        min_filter: FilterMode::Linear,
        ..default()
    });
    let clamp = device.create_sampler(&SamplerDescriptor {
        label: Some("volumetric_clouds_clamp"),
        mag_filter: FilterMode::Linear,
        min_filter: FilterMode::Linear,
        ..default()
    });
    commands.insert_resource(CloudPipeline {
        march: [march(false), march(true)],
        temporal,
        composite: [composite(false), composite(true)],
        repeat,
        clamp,
        shader: load_embedded_asset!(asset_server.as_ref(), "volumetric_clouds.wesl"),
        fullscreen: fullscreen.clone(),
        pipelines: HashMap::new(),
    });
}

impl CloudPipeline {
    fn pipeline(&mut self, cache: &PipelineCache, key: PipelineKey) -> CachedRenderPipelineId {
        if let Some(id) = self.pipelines.get(&key) {
            return *id;
        }
        let multisampled = key.depth_samples > 1;
        let mut shader_defs = Vec::new();
        if multisampled {
            shader_defs.push("MULTISAMPLED".into());
        }
        let low_targets = vec![
            Some(ColorTargetState { format: COLOR_FORMAT, blend: None, write_mask: ColorWrites::ALL }),
            Some(ColorTargetState { format: INFO_FORMAT, blend: None, write_mask: ColorWrites::ALL }),
        ];
        let (label, layout, entry, targets, samples) = match key.pass {
            Pass::March => ("volumetric_clouds_march", self.march[multisampled as usize].clone(), "march", low_targets, 1),
            Pass::Temporal => ("volumetric_clouds_temporal", self.temporal.clone(), "temporal", low_targets, 1),
            Pass::Composite => (
                "volumetric_clouds_composite",
                self.composite[multisampled as usize].clone(),
                "composite",
                vec![Some(ColorTargetState {
                    format: key.format,
                    blend: Some(BlendState {
                        color: BlendComponent { src_factor: BlendFactor::One, dst_factor: BlendFactor::SrcAlpha, operation: BlendOperation::Add },
                        alpha: BlendComponent { src_factor: BlendFactor::Zero, dst_factor: BlendFactor::One, operation: BlendOperation::Add },
                    }),
                    write_mask: ColorWrites::ALL,
                })],
                key.samples,
            ),
        };
        let id = cache.queue_render_pipeline(RenderPipelineDescriptor {
            label: Some(label.into()),
            layout: vec![layout],
            vertex: self.fullscreen.to_vertex_state(),
            fragment: Some(FragmentState {
                shader: self.shader.clone(),
                shader_defs,
                entry_point: Some(entry.into()),
                targets,
                ..default()
            }),
            multisample: MultisampleState { count: samples, ..default() },
            ..default()
        });
        self.pipelines.insert(key, id);
        id
    }
}

fn configure_cloud_depth(mut cameras: Query<&mut Camera3d, With<VolumetricCloudSettings>>) {
    for mut camera in &mut cameras {
        let usage = TextureUsages::TEXTURE_BINDING.bits();
        if camera.depth_texture_usages.0 & usage == 0 {
            camera.depth_texture_usages.0 |= usage;
        }
    }
}

fn target(device: &RenderDevice, size: UVec2, format: TextureFormat, label: &'static str) -> TextureView {
    device
        .create_texture(&TextureDescriptor {
            label: Some(label),
            size: Extent3d { width: size.x, height: size.y, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format,
            usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        })
        .create_view(&TextureViewDescriptor::default())
}

fn pair(device: &RenderDevice, size: UVec2) -> Target {
    Target { color: target(device, size, COLOR_FORMAT, "volumetric_clouds_color"), info: target(device, size, INFO_FORMAT, "volumetric_clouds_info") }
}

fn clip_from_world(view: &ExtractedView) -> Mat4 {
    view.clip_from_world.unwrap_or_else(|| view.clip_from_view * view.world_from_view.to_matrix().inverse())
}

type TargetView<'a> = (Entity, &'a ExtractedView, &'a VolumetricCloudSettings, Option<&'a mut CloudTargets>);

fn prepare_cloud_targets(
    mut commands: Commands,
    device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
    mut views: Query<TargetView>,
    stale: Query<Entity, (With<CloudTargets>, Without<VolumetricCloudSettings>)>,
) {
    for entity in &stale {
        commands.entity(entity).remove::<(CloudTargets, CloudBindGroups, CloudPipelineIds)>();
    }
    for (entity, view, settings, targets) in &mut views {
        let full = view.viewport.zw().max(UVec2::ONE);
        let low = low_resolution(full, settings.divisor());
        let current = clip_from_world(view);
        let fresh = targets.as_ref().is_none_or(|targets| targets.full != full || targets.low != low);
        if fresh {
            let mut created = CloudTargets {
                full,
                low,
                march: pair(&device, low),
                history: [pair(&device, low), pair(&device, low)],
                current: 0,
                frame: 0,
                previous: None,
                uniform: UniformBuffer::default(),
            };
            write_frame(&mut created, current, settings, &device, &queue);
            commands.entity(entity).insert(created);
            continue;
        }
        if let Some(mut targets) = targets {
            targets.current ^= 1;
            targets.frame = targets.frame.wrapping_add(1);
            write_frame(&mut targets, current, settings, &device, &queue);
        }
    }
}

fn write_frame(targets: &mut CloudTargets, current: Mat4, settings: &VolumetricCloudSettings, device: &RenderDevice, queue: &RenderQueue) {
    let previous = targets.previous.unwrap_or(current);
    let valid = targets.previous.is_some() as u8 as f32;
    targets.uniform.set(CloudFrame {
        previous_clip_from_world: previous,
        size: Vec4::new(targets.low.x as f32, targets.low.y as f32, targets.full.x as f32, targets.full.y as f32),
        params: Vec4::new((targets.frame % 1024) as f32, valid, settings.divisor() as f32, 0.0),
    });
    targets.uniform.write_buffer(device, queue);
    targets.previous = Some(current);
}

type PipelineView<'a> = (Entity, &'a Msaa, &'a ViewTarget, Has<ExtractedAtmosphere>);

fn prepare_cloud_pipelines(
    mut commands: Commands,
    cache: Res<PipelineCache>,
    mut pipeline: ResMut<CloudPipeline>,
    views: Query<PipelineView, With<VolumetricCloudSettings>>,
) {
    for (entity, msaa, view_target, late) in &views {
        let depth_samples = msaa.samples();
        let format = view_target.main_texture_format();
        let key = |pass, samples| PipelineKey { pass, depth_samples, samples, format };
        let ids = CloudPipelineIds {
            march: pipeline.pipeline(&cache, key(Pass::March, 1)),
            temporal: pipeline.pipeline(&cache, PipelineKey { depth_samples: 1, ..key(Pass::Temporal, 1) }),
            composite: pipeline.pipeline(&cache, key(Pass::Composite, if late { 1 } else { depth_samples })),
        };
        commands.entity(entity).insert(ids);
    }
}

type BindView<'a> = (Entity, &'a CloudTargets, &'a ViewDepthStencilTexture, &'a Msaa);

#[allow(clippy::too_many_arguments)]
fn prepare_cloud_bind_groups(
    mut commands: Commands,
    device: Res<RenderDevice>,
    cache: Res<PipelineCache>,
    pipeline: Res<CloudPipeline>,
    noise: Option<Res<CloudNoise>>,
    images: Res<RenderAssets<GpuImage>>,
    view_uniforms: Res<ViewUniforms>,
    settings: Res<ComponentUniforms<VolumetricCloudSettings>>,
    views: Query<BindView, With<VolumetricCloudSettings>>,
) {
    let (Some(noise), Some(view_binding), Some(settings_binding)) = (noise, view_uniforms.uniforms.binding(), settings.uniforms().binding()) else {
        return;
    };
    let (Some(shape), Some(detail), Some(weather)) = (images.get(noise.shape), images.get(noise.detail), images.get(noise.weather)) else {
        return;
    };
    for (entity, targets, depth, msaa) in &views {
        let (Some(depth_view), Some(frame)) = (depth.attachment.depth_stencil_views().depth_only_view(), targets.uniform.binding()) else {
            continue;
        };
        let multisampled = msaa.samples() > 1;
        let written = &targets.history[targets.current];
        let previous = &targets.history[targets.current ^ 1];
        let march = device.create_bind_group(
            "volumetric_clouds_march",
            &cache.get_bind_group_layout(&pipeline.march[multisampled as usize]),
            &BindGroupEntries::with_indices((
                (0, view_binding.clone()),
                (1, settings_binding.clone()),
                (2, frame.clone()),
                (3, depth_view),
                (4, &shape.texture_view),
                (5, &detail.texture_view),
                (6, &weather.texture_view),
                (7, &pipeline.repeat),
            )),
        );
        let temporal = device.create_bind_group(
            "volumetric_clouds_temporal",
            &cache.get_bind_group_layout(&pipeline.temporal),
            &BindGroupEntries::with_indices((
                (0, view_binding.clone()),
                (1, settings_binding.clone()),
                (2, frame.clone()),
                (8, &pipeline.clamp),
                (9, &targets.march.color),
                (10, &targets.march.info),
                (11, &previous.color),
            )),
        );
        let composite = device.create_bind_group(
            "volumetric_clouds_composite",
            &cache.get_bind_group_layout(&pipeline.composite[multisampled as usize]),
            &BindGroupEntries::with_indices((
                (0, view_binding.clone()),
                (1, settings_binding.clone()),
                (2, frame.clone()),
                (3, depth_view),
                (4, &shape.texture_view),
                (5, &detail.texture_view),
                (6, &weather.texture_view),
                (7, &pipeline.repeat),
                (13, &written.color),
                (14, &written.info),
            )),
        );
        commands.entity(entity).insert(CloudBindGroups { march, temporal, composite });
    }
}

fn low_pass<'a>(target: &'a Target) -> [Option<RenderPassColorAttachment<'a>>; 2] {
    let attachment = |view: &'a TextureView| {
        Some(RenderPassColorAttachment {
            view,
            depth_slice: None,
            resolve_target: None,
            ops: Operations { load: LoadOp::Clear(Default::default()), store: StoreOp::Store },
        })
    };
    [attachment(&target.color), attachment(&target.info)]
}

type MarchView<'a> = (
    &'a CloudTargets,
    &'a CloudBindGroups,
    &'a CloudPipelineIds,
    &'a ViewUniformOffset,
    &'a DynamicUniformIndex<VolumetricCloudSettings>,
);

fn march_volumetric_clouds(view: ViewQuery<MarchView>, cache: Res<PipelineCache>, mut ctx: RenderContext) {
    let (targets, bind_groups, ids, view_offset, settings_index) = view.into_inner();
    let (Some(march), Some(temporal)) = (cache.get_render_pipeline(ids.march), cache.get_render_pipeline(ids.temporal)) else {
        return;
    };
    let offsets = [view_offset.offset, settings_index.index()];
    let diagnostics = ctx.diagnostic_recorder();
    let diagnostics = diagnostics.as_deref();
    let encoder = ctx.command_encoder();
    {
        let attachments = low_pass(&targets.march);
        let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
            label: Some("volumetric_clouds_march"),
            color_attachments: &attachments,
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        let span = diagnostics.pass_span(&mut pass, "volumetric_clouds_march");
        pass.set_pipeline(march);
        pass.set_bind_group(0, &bind_groups.march, &offsets);
        pass.draw(0..3, 0..1);
        span.end(&mut pass);
    }
    let attachments = low_pass(&targets.history[targets.current]);
    let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
        label: Some("volumetric_clouds_temporal"),
        color_attachments: &attachments,
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    });
    let span = diagnostics.pass_span(&mut pass, "volumetric_clouds_temporal");
    pass.set_pipeline(temporal);
    pass.set_bind_group(0, &bind_groups.temporal, &offsets);
    pass.draw(0..3, 0..1);
    span.end(&mut pass);
}

type CompositeView<'a> = (
    &'a ViewTarget,
    &'a ExtractedCamera,
    &'a CloudBindGroups,
    &'a CloudPipelineIds,
    &'a ViewUniformOffset,
    &'a DynamicUniformIndex<VolumetricCloudSettings>,
);

fn composite(
    attachment: RenderPassColorAttachment,
    camera: &ExtractedCamera,
    bind_groups: &CloudBindGroups,
    pipeline: &bevy::render::render_resource::RenderPipeline,
    offsets: [u32; 2],
    ctx: &mut RenderContext,
) {
    let diagnostics = ctx.diagnostic_recorder();
    let diagnostics = diagnostics.as_deref();
    let mut pass = ctx.command_encoder().begin_render_pass(&RenderPassDescriptor {
        label: Some("volumetric_clouds_composite"),
        color_attachments: &[Some(attachment)],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    });
    if let Some(viewport) = camera.viewport.as_ref() {
        pass.set_viewport(
            viewport.physical_position.x as f32,
            viewport.physical_position.y as f32,
            viewport.physical_size.x as f32,
            viewport.physical_size.y as f32,
            viewport.depth.start,
            viewport.depth.end,
        );
    }
    let span = diagnostics.pass_span(&mut pass, "volumetric_clouds_composite");
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, &bind_groups.composite, &offsets);
    pass.draw(0..3, 0..1);
    span.end(&mut pass);
}

fn ready<'a>(cache: &'a PipelineCache, ids: &CloudPipelineIds) -> Option<&'a bevy::render::render_resource::RenderPipeline> {
    cache.get_render_pipeline(ids.march)?;
    cache.get_render_pipeline(ids.temporal)?;
    cache.get_render_pipeline(ids.composite)
}

fn composite_volumetric_clouds(view: ViewQuery<CompositeView, Without<ExtractedAtmosphere>>, cache: Res<PipelineCache>, mut ctx: RenderContext) {
    let (view_target, camera, bind_groups, ids, view_offset, settings_index) = view.into_inner();
    let Some(pipeline) = ready(&cache, ids) else {
        return;
    };
    composite(view_target.get_color_attachment(), camera, bind_groups, pipeline, [view_offset.offset, settings_index.index()], &mut ctx);
}

fn composite_volumetric_clouds_after_sky(view: ViewQuery<CompositeView, With<ExtractedAtmosphere>>, cache: Res<PipelineCache>, mut ctx: RenderContext) {
    let (view_target, camera, bind_groups, ids, view_offset, settings_index) = view.into_inner();
    let Some(pipeline) = ready(&cache, ids) else {
        return;
    };
    let attachment = RenderPassColorAttachment {
        view: view_target.main_texture_view(),
        depth_slice: None,
        resolve_target: None,
        ops: Operations { load: LoadOp::Load, store: StoreOp::Store },
    };
    composite(attachment, camera, bind_groups, pipeline, [view_offset.offset, settings_index.index()], &mut ctx);
}

pub struct VolumetricCloudsPlugin;

impl Plugin for VolumetricCloudsPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "volumetric_clouds.wesl");
        app.init_resource::<VolumetricCloudState>()
            .add_plugins((ExtractComponentPlugin::<VolumetricCloudSettings>::default(), UniformComponentPlugin::<VolumetricCloudSettings>::default()))
            .add_systems(Update, apply_volumetric_clouds.after(super::environment::apply_camera_effects).after(super::environment::apply_sun));
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
            return;
        };
        render_app
            .add_systems(ExtractSchedule, extract_cloud_noise)
            .add_systems(RenderStartup, init_cloud_pipeline)
            .add_systems(
                Render,
                (
                    configure_cloud_depth.in_set(RenderSystems::Prepare).before(prepare_core_3d_depth_textures),
                    (prepare_cloud_targets, prepare_cloud_pipelines).in_set(RenderSystems::PrepareResources),
                    prepare_cloud_bind_groups.in_set(RenderSystems::PrepareBindGroups),
                ),
            )
            .add_systems(
                Core3d,
                (
                    march_volumetric_clouds.after(main_opaque_pass_3d).before(main_transparent_pass_3d),
                    composite_volumetric_clouds.after(march_volumetric_clouds).before(main_transparent_pass_3d),
                    composite_volumetric_clouds_after_sky
                        .after(march_volumetric_clouds)
                        .after(main_transparent_pass_3d)
                        .before(Core3dSystems::EarlyPostProcess),
                ),
            );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quality_levels_trade_resolution_and_steps() {
        let [low, medium, high] = [CloudQuality::Low, CloudQuality::Medium, CloudQuality::High].map(quality_settings);
        assert!(low.divisor >= medium.divisor && medium.divisor >= high.divisor);
        assert!(low.steps < medium.steps && medium.steps < high.steps);
        assert!(low.light_steps < medium.light_steps && medium.light_steps < high.light_steps);
        assert!(!low.detail && medium.detail && high.detail);
        assert_eq!(CloudQuality::default(), CloudQuality::Medium);
    }

    #[test]
    fn low_resolution_rounds_up_and_never_collapses() {
        assert_eq!(low_resolution(UVec2::new(1920, 1080), 2), UVec2::new(960, 540));
        assert_eq!(low_resolution(UVec2::new(1919, 1081), 4), UVec2::new(480, 271));
        assert_eq!(low_resolution(UVec2::new(1, 1), 4), UVec2::ONE);
        assert_eq!(low_resolution(UVec2::new(7, 7), 0), UVec2::new(7, 7));
    }

    #[test]
    fn settings_pack_the_slab_and_quality() {
        let clouds = VolumetricCloudsState { altitude: 800.0, thickness: 400.0, quality: CloudQuality::High, cast_shadows: false, ..Default::default() };
        let light = CloudLight { toward: Vec3::new(0.0, 2.0, 0.0), radiance: Vec3::ONE, sky: Vec3::ONE, ground: Vec3::ONE, shadow: 0.7 };
        let packed = settings(&clouds, Vec2::new(5.0, 6.0), &light, None);
        assert_eq!((packed.shape.x, packed.shape.y), (800.0, 1200.0));
        assert_eq!(packed.march, Vec4::new(96.0, 6.0, 1.0, 2.0));
        assert_eq!(packed.light_color.w, 0.0);
        assert_eq!(packed.light_direction.truncate(), Vec3::Y);
        assert_eq!(packed.fog.w, 0.0);
        assert_eq!(packed.divisor(), 2);
        assert_eq!((packed.wind.x, packed.wind.y), (5.0, 6.0));
        assert!((wind_period(1.0) / SHAPE_TILE).fract() == 0.0 && (wind_period(1.0) / DETAIL_TILE).fract() == 0.0);
    }
}
