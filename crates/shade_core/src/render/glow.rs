use bevy::asset::uuid_handle;
use bevy::core_pipeline::FullscreenShader;
use bevy::core_pipeline::schedule::{Core3d, Core3dSystems};
use bevy::core_pipeline::tonemapping::tonemapping;
use bevy::prelude::*;
use bevy::render::camera::ExtractedCamera;
use bevy::render::diagnostic::RecordDiagnostics;
use bevy::render::extract_component::{ExtractComponent, ExtractComponentPlugin};
use bevy::render::render_resource::binding_types::{sampler, texture_2d, uniform_buffer_sized};
use bevy::render::render_resource::{
    AddressMode, BindGroupEntries, BindGroupLayoutDescriptor, BindGroupLayoutEntries, Buffer, BufferInitDescriptor, BufferUsages, CachedRenderPipelineId, ColorTargetState,
    ColorWrites, Extent3d, FilterMode, FragmentState, Operations, PipelineCache, RenderPassColorAttachment, RenderPassDescriptor, RenderPipelineDescriptor, Sampler,
    SamplerBindingType, SamplerDescriptor, ShaderStages, TextureDescriptor, TextureDimension, TextureFormat, TextureSampleType, TextureUsages, TextureView,
};
use bevy::render::renderer::{RenderContext, RenderDevice, ViewQuery};
use bevy::render::texture::{CachedTexture, TextureCache};
use bevy::render::view::{ExtractedView, ViewTarget};
use bevy::render::{Render, RenderApp, RenderSystems};
use bevy::shader::Shader;

use super::parts::PartRenderer;

const GLOW_SHADER: Handle<Shader> = uuid_handle!("5b8e1c37-2f94-4d6a-9e05-c71a3d8f2b46");
const GLOW_FORMAT: TextureFormat = TextureFormat::Rg11b10Ufloat;
const LEVELS: usize = 3;
const LUMINANCE_CAP: f32 = 12.0;
const STRENGTH: [f32; LEVELS] = [0.65, 0.4, 0.25];

#[derive(Component, ExtractComponent, Clone, Copy)]
#[extract_app(RenderApp)]
pub struct GlowPass;

pub struct GlowPlugin;

impl Plugin for GlowPlugin {
    fn build(&self, app: &mut App) {
        app.world_mut()
            .resource_mut::<Assets<Shader>>()
            .insert(GLOW_SHADER.id(), Shader::from_wesl(include_str!("glow.wesl"), "shade/glow.wesl"))
            .expect("glow shader handle is free");
        app.add_plugins(ExtractComponentPlugin::<GlowPass>::default());
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
            return;
        };
        render_app
            .init_resource::<GlowPipeline>()
            .add_systems(Render, prepare_glow.in_set(RenderSystems::PrepareResources))
            .add_systems(Core3d, glow.before(bevy::post_process::bloom::bloom).before(tonemapping).in_set(Core3dSystems::PostProcess));
    }
}

pub fn apply_glow(
    mut commands: Commands,
    renderer: Res<PartRenderer>,
    environment: Res<super::environment::Environment>,
    cameras: Query<(Entity, Has<GlowPass>), super::hooks::GameViews>,
) {
    let wanted = environment.manager.glow_enabled && renderer.glowing();
    for (camera, has) in &cameras {
        if wanted && !has {
            commands.entity(camera).insert(GlowPass);
        } else if !wanted && has {
            commands.entity(camera).remove::<GlowPass>();
        }
    }
}

struct Pipelines {
    single: BindGroupLayoutDescriptor,
    composite: BindGroupLayoutDescriptor,
    sampler: Sampler,
    extract: CachedRenderPipelineId,
    blur: CachedRenderPipelineId,
    downsample: CachedRenderPipelineId,
    combine: Vec<(TextureFormat, CachedRenderPipelineId)>,
}

impl Pipelines {
    fn combine_for(&mut self, cache: &PipelineCache, fullscreen: &FullscreenShader, format: TextureFormat) -> CachedRenderPipelineId {
        if let Some((_, id)) = self.combine.iter().find(|(existing, _)| *existing == format) {
            return *id;
        }
        let id = cache.queue_render_pipeline(RenderPipelineDescriptor {
            label: Some("shade_glow_composite".into()),
            layout: vec![self.composite.clone()],
            vertex: fullscreen.to_vertex_state(),
            fragment: Some(fragment("composite", format)),
            ..Default::default()
        });
        self.combine.push((format, id));
        id
    }
}

#[derive(Resource, Default)]
pub struct GlowPipeline {
    pipelines: Option<Pipelines>,
}

fn fragment(entry: &str, format: TextureFormat) -> FragmentState {
    FragmentState {
        shader: GLOW_SHADER,
        shader_defs: Vec::new(),
        entry_point: Some(entry.to_string().into()),
        targets: vec![Some(ColorTargetState { format, blend: None, write_mask: ColorWrites::ALL })],
        constants: Vec::new(),
    }
}

fn build_pipelines(device: &RenderDevice, cache: &PipelineCache, fullscreen: &FullscreenShader) -> Pipelines {
    let single = BindGroupLayoutDescriptor::new(
        "shade_glow_layout",
        &BindGroupLayoutEntries::sequential(
            ShaderStages::FRAGMENT,
            (texture_2d(TextureSampleType::Float { filterable: true }), sampler(SamplerBindingType::Filtering), uniform_buffer_sized(false, None)),
        ),
    );
    let composite = BindGroupLayoutDescriptor::new(
        "shade_glow_composite_layout",
        &BindGroupLayoutEntries::sequential(
            ShaderStages::FRAGMENT,
            (
                texture_2d(TextureSampleType::Float { filterable: true }),
                sampler(SamplerBindingType::Filtering),
                uniform_buffer_sized(false, None),
                texture_2d(TextureSampleType::Float { filterable: true }),
                texture_2d(TextureSampleType::Float { filterable: true }),
                texture_2d(TextureSampleType::Float { filterable: true }),
            ),
        ),
    );
    let sampler = device.create_sampler(&SamplerDescriptor {
        label: Some("shade_glow_sampler"),
        min_filter: FilterMode::Linear,
        mag_filter: FilterMode::Linear,
        address_mode_u: AddressMode::ClampToEdge,
        address_mode_v: AddressMode::ClampToEdge,
        ..Default::default()
    });
    let pipeline = |label: &'static str, layout: &BindGroupLayoutDescriptor, entry: &str, format: TextureFormat| {
        cache.queue_render_pipeline(RenderPipelineDescriptor {
            label: Some(label.into()),
            layout: vec![layout.clone()],
            vertex: fullscreen.to_vertex_state(),
            fragment: Some(fragment(entry, format)),
            ..Default::default()
        })
    };
    let extract = pipeline("shade_glow_extract", &single, "extract", GLOW_FORMAT);
    let blur = pipeline("shade_glow_blur", &single, "blur", GLOW_FORMAT);
    let downsample = pipeline("shade_glow_downsample", &single, "downsample", GLOW_FORMAT);
    Pipelines { single, composite, sampler, extract, blur, downsample, combine: Vec::new() }
}

#[derive(Component)]
pub struct GlowTargets {
    levels: [(CachedTexture, CachedTexture); LEVELS],
    sizes: [UVec2; LEVELS],
    viewport: Vec4,
    combine: CachedRenderPipelineId,
}

fn target(cache: &mut TextureCache, device: &RenderDevice, size: UVec2, label: &'static str) -> CachedTexture {
    cache.get(
        device,
        TextureDescriptor {
            label: Some(label),
            size: Extent3d { width: size.x.max(1), height: size.y.max(1), depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: GLOW_FORMAT,
            usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        },
    )
}

pub fn level_sizes(viewport: UVec2) -> [UVec2; LEVELS] {
    let first = (viewport + UVec2::splat(3)) / 4;
    let second = (first + UVec2::ONE) / 2;
    let third = (second + UVec2::ONE) / 2;
    [first.max(UVec2::ONE), second.max(UVec2::ONE), third.max(UVec2::ONE)]
}

fn prepare_glow(
    mut commands: Commands,
    mut pipeline: ResMut<GlowPipeline>,
    pipeline_cache: Res<PipelineCache>,
    fullscreen: Res<FullscreenShader>,
    device: Res<RenderDevice>,
    mut cache: ResMut<TextureCache>,
    views: Query<(Entity, &ExtractedCamera, &ExtractedView), With<GlowPass>>,
    stale: Query<Entity, (With<GlowTargets>, Without<GlowPass>)>,
) {
    for entity in &stale {
        commands.entity(entity).remove::<GlowTargets>();
    }
    if views.is_empty() {
        return;
    }
    let pipelines = pipeline.pipelines.get_or_insert_with(|| build_pipelines(&device, &pipeline_cache, &fullscreen));
    for (entity, camera, view) in &views {
        let Some(size) = camera.physical_viewport_size.filter(|size| size.x > 0 && size.y > 0) else {
            continue;
        };
        if !camera.hdr {
            continue;
        }
        let origin = camera.viewport.as_ref().map(|viewport| viewport.physical_position).unwrap_or(UVec2::ZERO);
        let sizes = level_sizes(size);
        let levels = sizes.map(|level| (target(&mut cache, &device, level, "shade_glow_a"), target(&mut cache, &device, level, "shade_glow_b")));
        let combine = pipelines.combine_for(&pipeline_cache, &fullscreen, view.target_format);
        commands.entity(entity).insert(GlowTargets { levels, sizes, viewport: Vec4::new(origin.x as f32, origin.y as f32, size.x as f32, size.y as f32), combine });
    }
}

fn uniform(device: &RenderDevice, viewport: Vec4, step: Vec2, strength: Vec4) -> Buffer {
    let values = [viewport.to_array(), [step.x, step.y, 0.0, 0.0], strength.to_array()];
    let bytes: Vec<u8> = values.iter().flatten().flat_map(|value| value.to_le_bytes()).collect();
    device.create_buffer_with_data(&BufferInitDescriptor { label: Some("shade_glow_settings"), contents: &bytes, usage: BufferUsages::UNIFORM })
}

fn draw(ctx: &mut RenderContext, pipeline: &bevy::render::render_resource::RenderPipeline, bind_group: &bevy::render::render_resource::BindGroup, view: &TextureView, label: &'static str) {
    let mut pass = ctx.command_encoder().begin_render_pass(&RenderPassDescriptor {
        label: Some(label),
        color_attachments: &[Some(RenderPassColorAttachment { view, depth_slice: None, resolve_target: None, ops: Operations::default() })],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    });
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, bind_group, &[]);
    pass.draw(0..3, 0..1);
}

pub fn glow(view: ViewQuery<(&ViewTarget, &GlowTargets), With<GlowPass>>, pipeline: Res<GlowPipeline>, pipeline_cache: Res<PipelineCache>, mut ctx: RenderContext) {
    let (view_target, targets) = view.into_inner();
    let Some(pipelines) = pipeline.pipelines.as_ref() else {
        return;
    };
    let (Some(extract), Some(blur), Some(downsample), Some(combine)) = (
        pipeline_cache.get_render_pipeline(pipelines.extract),
        pipeline_cache.get_render_pipeline(pipelines.blur),
        pipeline_cache.get_render_pipeline(pipelines.downsample),
        pipeline_cache.get_render_pipeline(targets.combine),
    ) else {
        return;
    };
    let device = ctx.render_device().clone();
    let diagnostics = ctx.diagnostic_recorder();
    let diagnostics = diagnostics.as_deref();
    let span = diagnostics.time_span(ctx.command_encoder(), "shade_glow");
    let single = pipeline_cache.get_bind_group_layout(&pipelines.single);
    let composite_layout = pipeline_cache.get_bind_group_layout(&pipelines.composite);
    let sampler = &pipelines.sampler;
    let strength = Vec4::new(STRENGTH[0], STRENGTH[1], LUMINANCE_CAP, STRENGTH[2]);
    let settings = uniform(&device, targets.viewport, Vec2::ZERO, strength);
    let source = view_target.main_texture_view();
    let bind_group = device.create_bind_group("shade_glow_extract", &single, &BindGroupEntries::sequential((source, sampler, settings.as_entire_binding())));
    draw(&mut ctx, extract, &bind_group, &targets.levels[0].0.default_view, "shade_glow_extract");
    for level in 0..LEVELS {
        let texel = Vec2::ONE / targets.sizes[level].as_vec2();
        if level > 0 {
            let previous = &targets.levels[level - 1].0.default_view;
            let parent = Vec2::ONE / targets.sizes[level - 1].as_vec2();
            let buffer = uniform(&device, targets.viewport, parent, strength);
            let bind_group = device.create_bind_group("shade_glow_downsample", &single, &BindGroupEntries::sequential((previous, sampler, buffer.as_entire_binding())));
            draw(&mut ctx, downsample, &bind_group, &targets.levels[level].0.default_view, "shade_glow_downsample");
        }
        let (a, b) = &targets.levels[level];
        let horizontal = uniform(&device, targets.viewport, Vec2::new(texel.x, 0.0), strength);
        let bind_group = device.create_bind_group("shade_glow_blur", &single, &BindGroupEntries::sequential((&a.default_view, sampler, horizontal.as_entire_binding())));
        draw(&mut ctx, blur, &bind_group, &b.default_view, "shade_glow_blur");
        let vertical = uniform(&device, targets.viewport, Vec2::new(0.0, texel.y), strength);
        let bind_group = device.create_bind_group("shade_glow_blur", &single, &BindGroupEntries::sequential((&b.default_view, sampler, vertical.as_entire_binding())));
        draw(&mut ctx, blur, &bind_group, &a.default_view, "shade_glow_blur");
    }
    let post = view_target.post_process_write();
    let bind_group = device.create_bind_group(
        "shade_glow_composite",
        &composite_layout,
        &BindGroupEntries::sequential((
            post.source,
            sampler,
            settings.as_entire_binding(),
            &targets.levels[0].0.default_view,
            &targets.levels[1].0.default_view,
            &targets.levels[2].0.default_view,
        )),
    );
    draw(&mut ctx, combine, &bind_group, post.destination, "shade_glow_composite");
    span.end(ctx.command_encoder());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glow_levels_halve_from_a_quarter() {
        let sizes = level_sizes(UVec2::new(1920, 1080));
        assert_eq!(sizes, [UVec2::new(480, 270), UVec2::new(240, 135), UVec2::new(120, 68)]);
        assert_eq!(level_sizes(UVec2::new(1, 1)), [UVec2::ONE; 3]);
    }
}
