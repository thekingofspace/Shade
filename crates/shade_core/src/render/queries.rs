use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use bevy::asset::{RenderAssetUsages, uuid_handle};
use bevy::math::{Affine2, Vec2, Vec3, Vec4};
use bevy::prelude::*;
use bevy::render::extract_resource::{ExtractResource, ExtractResourcePlugin};
use bevy::render::gpu_readback::{ReadbackComplete, ReadbackOnce};
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_resource::binding_types::{storage_buffer_read_only_sized, storage_buffer_sized};
use bevy::render::render_resource::{
    BindGroupEntries, BindGroupLayoutDescriptor, BindGroupLayoutEntries, CachedComputePipelineId, ComputePassDescriptor, ComputePipelineDescriptor, PipelineCache, ShaderStages,
};
use bevy::render::renderer::{RenderContext, RenderDevice, RenderGraph, RenderGraphSystems};
use bevy::render::storage::{GpuShaderBuffer, ShaderBuffer};
use bevy::render::{RenderApp, RenderStartup};
use parking_lot::Mutex;

use super::ActiveGame;
use super::parts::PartVisual;
use crate::instance::parts::BasePartState;
use crate::instance::{BasePart, ClassHandle, Instance};
use crate::overlap::{OverlapFilter, Volume};

const SHADER: Handle<Shader> = uuid_handle!("6d1f0c3a-8b52-4e97-a4c3-1f9e7b2d5a60");
const WORKGROUP: u32 = 64;
const BATCH_TIMEOUT: Duration = Duration::from_secs(2);

pub enum QueryKind {
    Parts { root: Instance, volume: Volume, filter: OverlapFilter, skip: Option<Instance> },
    Gui { center: Vec2, size: Vec2, rotation: f32 },
}

pub struct QueryRequest {
    pub kind: QueryKind,
    pub reply: Box<dyn FnOnce(Vec<Instance>) + Send>,
}

static PENDING: Mutex<Vec<QueryRequest>> = Mutex::new(Vec::new());
static GPU_READY: AtomicBool = AtomicBool::new(false);
static DISPATCHED: AtomicU64 = AtomicU64::new(0);

pub fn gpu_available() -> bool {
    GPU_READY.load(Ordering::Acquire)
}

pub fn submit(request: QueryRequest) {
    if gpu_available() {
        PENDING.lock().push(request);
    } else {
        crate::tasks::spawn_blocking(move || run_cpu(request));
    }
}

fn run_cpu(request: QueryRequest) {
    let found = match &request.kind {
        QueryKind::Parts { root, volume, filter, skip } => crate::overlap::overlap(root, volume, filter, skip.as_ref()).into_iter().map(|part| part.instance().clone()).collect(),
        QueryKind::Gui { center, size, rotation } => crate::gui::input::objects_in_area(*center, *size, *rotation),
    };
    (request.reply)(found);
}

fn shape_of_volume(volume: &Volume) -> [Vec4; 4] {
    match volume {
        Volume::Box { cframe, size } => {
            let half = size.abs() / 2.0;
            [
                cframe.position.extend(0.0),
                cframe.rotation.x_axis.extend(half.x),
                cframe.rotation.y_axis.extend(half.y),
                cframe.rotation.z_axis.extend(half.z),
            ]
        }
        Volume::Sphere { center, radius } => [center.extend(1.0), Vec3::ZERO.extend(*radius), Vec4::ZERO, Vec4::ZERO],
    }
}

fn rect_shape(corners: [Vec2; 4]) -> [Vec4; 4] {
    [Vec4::new(0.0, 0.0, 0.0, 2.0), Vec4::new(corners[0].x, corners[0].y, corners[1].x, corners[1].y), Vec4::new(corners[2].x, corners[2].y, corners[3].x, corners[3].y), Vec4::ZERO]
}

fn corners(transform: &Affine2, size: Vec2) -> [Vec2; 4] {
    [Vec2::ZERO, Vec2::new(size.x, 0.0), size, Vec2::new(0.0, size.y)].map(|corner| transform.transform_point2(corner))
}

fn gui_area(center: Vec2, size: Vec2, rotation: f32) -> [Vec2; 4] {
    let area = Affine2::from_translation(center) * Affine2::from_angle(rotation.to_radians()) * Affine2::from_translation(-size.abs() / 2.0);
    corners(&area, size.abs())
}

#[derive(Clone)]
struct QueryJob {
    candidates: AssetId<ShaderBuffer>,
    queries: AssetId<ShaderBuffer>,
    results: AssetId<ShaderBuffer>,
    count: u32,
    query_count: u32,
}

#[derive(Resource, Clone, Default, ExtractResource)]
#[extract_app(RenderApp)]
pub struct QueryDispatch {
    generation: u64,
    jobs: Vec<QueryJob>,
}

type Resolver = Box<dyn FnOnce(Option<&[u32]>) + Send>;

struct Batch {
    started: Instant,
    resolvers: Arc<Mutex<Vec<Option<Resolver>>>>,
}

#[derive(Resource, Default)]
pub struct QueryState {
    candidates: [Option<Handle<ShaderBuffer>>; 2],
    queries: [Option<Handle<ShaderBuffer>>; 2],
    results: [Option<Handle<ShaderBuffer>>; 2],
    batch: Option<Batch>,
}

fn write_buffer(buffers: &mut Assets<ShaderBuffer>, slot: &mut Option<Handle<ShaderBuffer>>, data: Vec<[f32; 4]>) -> Handle<ShaderBuffer> {
    let buffer = ShaderBuffer::new(data, RenderAssetUsages::RENDER_WORLD);
    match slot {
        Some(handle) if buffers.get(handle.id()).is_some() => {
            if let Some(mut existing) = buffers.get_mut(handle.id()) {
                *existing = buffer;
            }
            handle.clone()
        }
        _ => {
            let handle = buffers.add(buffer);
            *slot = Some(handle.clone());
            handle
        }
    }
}

fn write_results(buffers: &mut Assets<ShaderBuffer>, slot: &mut Option<Handle<ShaderBuffer>>, words: usize) -> Handle<ShaderBuffer> {
    let buffer = ShaderBuffer::new(vec![0u32; words.max(1)], RenderAssetUsages::RENDER_WORLD);
    match slot {
        Some(handle) if buffers.get(handle.id()).is_some() => {
            if let Some(mut existing) = buffers.get_mut(handle.id()) {
                *existing = buffer;
            }
            handle.clone()
        }
        _ => {
            let handle = buffers.add(buffer);
            *slot = Some(handle.clone());
            handle
        }
    }
}

fn hits(bits: &[u32], query: usize, words: usize, count: usize) -> impl Iterator<Item = usize> + '_ {
    (0..count).filter(move |index| bits.get(query * words + index / 32).is_some_and(|word| word & (1 << (index % 32)) != 0))
}

fn flatten(shapes: &[[Vec4; 4]]) -> Vec<[f32; 4]> {
    shapes.iter().flat_map(|shape| shape.iter().map(|row| row.to_array())).collect()
}

fn same_game(root: &Instance, game: Option<&Instance>) -> bool {
    let Some(game) = game else {
        return false;
    };
    root == game || root.is_descendant_of(game)
}

pub fn dispatch_queries(
    mut commands: Commands,
    game: Res<ActiveGame>,
    visuals: Query<&PartVisual>,
    mut buffers: ResMut<Assets<ShaderBuffer>>,
    mut state: ResMut<QueryState>,
    mut dispatch: ResMut<QueryDispatch>,
) {
    if let Some(batch) = &state.batch {
        let finished = batch.resolvers.lock().iter().all(Option::is_none);
        if finished {
            state.batch = None;
        } else if batch.started.elapsed() > BATCH_TIMEOUT {
            for resolver in batch.resolvers.lock().iter_mut() {
                if let Some(resolver) = resolver.take() {
                    resolver(None);
                }
            }
            state.batch = None;
        } else {
            return;
        }
    }
    let requests = std::mem::take(&mut *PENDING.lock());
    if requests.is_empty() {
        return;
    }
    let active = game.0.clone();
    let mut part_requests = Vec::new();
    let mut gui_requests = Vec::new();
    for request in requests {
        match &request.kind {
            QueryKind::Parts { root, .. } if same_game(root, active.as_ref()) => part_requests.push(request),
            QueryKind::Parts { .. } => {
                crate::tasks::spawn_blocking(move || run_cpu(request));
            }
            QueryKind::Gui { .. } => gui_requests.push(request),
        }
    }
    let generation = dispatch.generation + 1;
    let mut jobs = Vec::new();
    let mut resolvers: Vec<Option<Resolver>> = Vec::new();
    let mut readbacks = Vec::new();
    if !part_requests.is_empty() {
        let workspace = active.as_ref().and_then(|game| game.find_first_child_of_class("Workspace"));
        let excluded = workspace.as_ref().map(crate::raycast::excluded_parts).unwrap_or_default();
        let candidates: Vec<(BasePart, BasePartState)> = visuals
            .iter()
            .filter(|visual| workspace.as_ref().is_some_and(|workspace| visual.0.instance().is_descendant_of(workspace)) && visual.0.class_name() != "Union")
            .filter(|visual| excluded.is_empty() || !excluded.contains(&visual.0.instance().ptr_id()))
            .map(|visual| (visual.0.clone(), visual.0.read(Clone::clone)))
            .filter(|(_, state)| state.can_query)
            .collect();
        if candidates.is_empty() {
            for request in part_requests {
                (request.reply)(Vec::new());
            }
        } else {
            let shapes: Vec<[Vec4; 4]> = candidates.iter().map(|(_, state)| shape_of_volume(&crate::overlap::state_volume(state))).collect();
            let mut queries = vec![[Vec4::ZERO; 4]];
            for request in &part_requests {
                if let QueryKind::Parts { volume, .. } = &request.kind {
                    queries.push(shape_of_volume(volume));
                }
            }
            let count = candidates.len();
            let words = count.div_ceil(32);
            queries[0][0] = Vec4::new(count as f32, part_requests.len() as f32, words as f32, 0.0);
            let groups = active.as_ref().map(crate::instance::collision::groups_of).unwrap_or_default();
            let candidate_buffer = write_buffer(&mut buffers, &mut state.candidates[0], flatten(&shapes));
            let query_buffer = write_buffer(&mut buffers, &mut state.queries[0], flatten(&queries));
            let result_buffer = write_results(&mut buffers, &mut state.results[0], words * part_requests.len());
            jobs.push(QueryJob { candidates: candidate_buffer.id(), queries: query_buffer.id(), results: result_buffer.id(), count: count as u32, query_count: part_requests.len() as u32 });
            readbacks.push((result_buffer, resolvers.len()));
            resolvers.push(Some(Box::new(move |bits: Option<&[u32]>| {
                let Some(bits) = bits else {
                    for request in part_requests {
                        crate::tasks::spawn_blocking(move || run_cpu(request));
                    }
                    return;
                };
                for (index, request) in part_requests.into_iter().enumerate() {
                    let QueryKind::Parts { filter, skip, .. } = &request.kind else {
                        continue;
                    };
                    let masks = filter.collision_group.as_ref().map(|group| groups.masks(group));
                    let mut found = Vec::new();
                    for hit in hits(bits, index, words, count) {
                        let (part, state) = &candidates[hit];
                        if skip.as_ref().is_some_and(|skip| skip == part.instance()) || !crate::overlap::accepts(filter, part, state, masks, &groups) {
                            continue;
                        }
                        found.push(part.instance().clone());
                        if filter.max_parts > 0 && found.len() >= filter.max_parts {
                            break;
                        }
                    }
                    (request.reply)(found);
                }
            })));
        }
    }
    if !gui_requests.is_empty() {
        let entries = crate::gui::input::hit_entries();
        if entries.is_empty() {
            for request in gui_requests {
                (request.reply)(Vec::new());
            }
        } else {
            let shapes: Vec<[Vec4; 4]> = entries.iter().map(|entry| rect_shape(corners(&entry.inverse.inverse(), entry.size))).collect();
            let mut queries = vec![[Vec4::ZERO; 4]];
            let mut areas = Vec::new();
            for request in &gui_requests {
                if let QueryKind::Gui { center, size, rotation } = &request.kind {
                    let area = gui_area(*center, *size, *rotation);
                    areas.push(area);
                    queries.push(rect_shape(area));
                }
            }
            let count = entries.len();
            let words = count.div_ceil(32);
            queries[0][0] = Vec4::new(count as f32, gui_requests.len() as f32, words as f32, 0.0);
            let candidate_buffer = write_buffer(&mut buffers, &mut state.candidates[1], flatten(&shapes));
            let query_buffer = write_buffer(&mut buffers, &mut state.queries[1], flatten(&queries));
            let result_buffer = write_results(&mut buffers, &mut state.results[1], words * gui_requests.len());
            jobs.push(QueryJob { candidates: candidate_buffer.id(), queries: query_buffer.id(), results: result_buffer.id(), count: count as u32, query_count: gui_requests.len() as u32 });
            readbacks.push((result_buffer, resolvers.len()));
            resolvers.push(Some(Box::new(move |bits: Option<&[u32]>| {
                let Some(bits) = bits else {
                    for request in gui_requests {
                        crate::tasks::spawn_blocking(move || run_cpu(request));
                    }
                    return;
                };
                for (index, request) in gui_requests.into_iter().enumerate() {
                    let area = areas[index];
                    let mut found: Vec<Instance> = hits(bits, index, words, count)
                        .filter(|hit| entries[*hit].clips.iter().all(|(inverse, size)| crate::overlap::rectangles_overlap(corners(&inverse.inverse(), *size), area)))
                        .map(|hit| entries[hit].instance.clone())
                        .collect();
                    found.reverse();
                    (request.reply)(found);
                }
            })));
        }
    }
    if jobs.is_empty() {
        return;
    }
    dispatch.generation = generation;
    dispatch.jobs = jobs;
    let resolvers = Arc::new(Mutex::new(resolvers));
    for (buffer, slot) in readbacks {
        let resolvers = resolvers.clone();
        commands.spawn(ReadbackOnce::buffer(buffer)).observe(move |event: On<ReadbackComplete>| {
            let resolver = resolvers.lock().get_mut(slot).and_then(Option::take);
            let Some(resolver) = resolver else {
                return;
            };
            if DISPATCHED.load(Ordering::Acquire) < generation {
                resolver(None);
                return;
            }
            let bits: Vec<u32> = event.data.chunks_exact(4).map(|chunk| u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]])).collect();
            resolver(Some(&bits));
        });
    }
    state.batch = Some(Batch { started: Instant::now(), resolvers });
}

#[derive(Resource)]
struct QueryPipeline {
    layout: BindGroupLayoutDescriptor,
    pipeline: CachedComputePipelineId,
}

fn init_query_pipeline(mut commands: Commands, cache: Res<PipelineCache>) {
    let layout = BindGroupLayoutDescriptor::new(
        "shade_area_query_layout",
        &BindGroupLayoutEntries::with_indices(
            ShaderStages::COMPUTE,
            ((0, storage_buffer_read_only_sized(false, None)), (1, storage_buffer_read_only_sized(false, None)), (2, storage_buffer_sized(false, None))),
        ),
    );
    let pipeline = cache.queue_compute_pipeline(ComputePipelineDescriptor {
        label: Some("shade_area_query_pipeline".into()),
        layout: vec![layout.clone()],
        shader: SHADER,
        ..default()
    });
    commands.insert_resource(QueryPipeline { layout, pipeline });
}

fn run_queries(
    dispatch: Res<QueryDispatch>,
    mut done: Local<u64>,
    pipeline: Option<Res<QueryPipeline>>,
    cache: Res<PipelineCache>,
    buffers: Res<RenderAssets<GpuShaderBuffer>>,
    device: Res<RenderDevice>,
    mut ctx: RenderContext,
) {
    let Some(pipeline) = pipeline else {
        return;
    };
    let Some(compute) = cache.get_compute_pipeline(pipeline.pipeline) else {
        return;
    };
    GPU_READY.store(true, Ordering::Release);
    if dispatch.generation == *done {
        return;
    }
    *done = dispatch.generation;
    let mut bind_groups = Vec::new();
    for job in &dispatch.jobs {
        let (Some(candidates), Some(queries), Some(results)) = (buffers.get(job.candidates), buffers.get(job.queries), buffers.get(job.results)) else {
            return;
        };
        let group = device.create_bind_group(
            "shade_area_query_bind_group",
            &cache.get_bind_group_layout(&pipeline.layout),
            &BindGroupEntries::with_indices(((0, candidates.buffer.as_entire_binding()), (1, queries.buffer.as_entire_binding()), (2, results.buffer.as_entire_binding()))),
        );
        bind_groups.push((group, job.count.div_ceil(WORKGROUP), job.query_count));
    }
    let encoder = ctx.command_encoder();
    let mut pass = encoder.begin_compute_pass(&ComputePassDescriptor { label: Some("shade_area_queries"), timestamp_writes: None });
    pass.set_pipeline(compute);
    for (group, columns, rows) in &bind_groups {
        pass.set_bind_group(0, group, &[]);
        pass.dispatch_workgroups(*columns, *rows, 1);
    }
    drop(pass);
    DISPATCHED.store(dispatch.generation, Ordering::Release);
}

const QUERY_SHADER: &str = r#"
struct Shape {
    a: vec4<f32>,
    b: vec4<f32>,
    c: vec4<f32>,
    d: vec4<f32>,
};

@group(0) @binding(0) var<storage, read> candidates: array<Shape>;
@group(0) @binding(1) var<storage, read> queries: array<Shape>;
@group(0) @binding(2) var<storage, read_write> results: array<atomic<u32>>;

fn extent(shape: Shape, axis: vec3<f32>) -> f32 {
    return shape.b.w * abs(dot(shape.b.xyz, axis)) + shape.c.w * abs(dot(shape.c.xyz, axis)) + shape.d.w * abs(dot(shape.d.xyz, axis));
}

fn separated(first: Shape, second: Shape, axis: vec3<f32>) -> bool {
    let length_squared = dot(axis, axis);
    if (length_squared < 1e-10) {
        return false;
    }
    let normal = axis / sqrt(length_squared);
    return abs(dot(second.a.xyz - first.a.xyz, normal)) > extent(first, normal) + extent(second, normal) + 1e-5;
}

fn boxes(first: Shape, second: Shape) -> bool {
    let a = array<vec3<f32>, 3>(first.b.xyz, first.c.xyz, first.d.xyz);
    let b = array<vec3<f32>, 3>(second.b.xyz, second.c.xyz, second.d.xyz);
    for (var i = 0; i < 3; i++) {
        if (separated(first, second, a[i]) || separated(first, second, b[i])) {
            return false;
        }
    }
    for (var i = 0; i < 3; i++) {
        for (var j = 0; j < 3; j++) {
            if (separated(first, second, cross(a[i], b[j]))) {
                return false;
            }
        }
    }
    return true;
}

fn sphere_box(center: vec3<f32>, radius: f32, shape: Shape) -> bool {
    let offset = center - shape.a.xyz;
    let local = vec3<f32>(dot(offset, shape.b.xyz), dot(offset, shape.c.xyz), dot(offset, shape.d.xyz));
    let half = vec3<f32>(shape.b.w, shape.c.w, shape.d.w);
    let difference = local - clamp(local, -half, half);
    return dot(difference, difference) <= radius * radius + 1e-5;
}

fn corner(shape: Shape, index: i32) -> vec2<f32> {
    switch index {
        case 0: { return shape.b.xy; }
        case 1: { return shape.b.zw; }
        case 2: { return shape.c.xy; }
        default: { return shape.c.zw; }
    }
}

fn rect_gap(first: Shape, second: Shape, axis: vec2<f32>) -> bool {
    var low_a = 1e30;
    var high_a = -1e30;
    var low_b = 1e30;
    var high_b = -1e30;
    for (var i = 0; i < 4; i++) {
        let pa = dot(corner(first, i), axis);
        let pb = dot(corner(second, i), axis);
        low_a = min(low_a, pa);
        high_a = max(high_a, pa);
        low_b = min(low_b, pb);
        high_b = max(high_b, pb);
    }
    return high_a < low_b - 1e-4 || high_b < low_a - 1e-4;
}

fn rects(first: Shape, second: Shape) -> bool {
    for (var i = 0; i < 2; i++) {
        let edge_a = corner(first, i + 1) - corner(first, i);
        let edge_b = corner(second, i + 1) - corner(second, i);
        if (rect_gap(first, second, vec2<f32>(-edge_a.y, edge_a.x)) || rect_gap(first, second, vec2<f32>(-edge_b.y, edge_b.x))) {
            return false;
        }
    }
    return true;
}

fn overlaps(query: Shape, candidate: Shape) -> bool {
    let query_kind = u32(query.a.w + 0.5);
    let candidate_kind = u32(candidate.a.w + 0.5);
    if (query_kind == 2u || candidate_kind == 2u) {
        return query_kind == candidate_kind && rects(query, candidate);
    }
    if (query_kind == 0u && candidate_kind == 0u) {
        return boxes(query, candidate);
    }
    if (query_kind == 1u && candidate_kind == 1u) {
        let offset = query.a.xyz - candidate.a.xyz;
        let reach = query.b.w + candidate.b.w;
        return dot(offset, offset) <= reach * reach + 1e-5;
    }
    if (query_kind == 1u) {
        return sphere_box(query.a.xyz, query.b.w, candidate);
    }
    return sphere_box(candidate.a.xyz, candidate.b.w, query);
}

@compute @workgroup_size(64)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    let header = queries[0].a;
    let count = u32(header.x + 0.5);
    let query_count = u32(header.y + 0.5);
    let words = u32(header.z + 0.5);
    if (id.x >= count || id.y >= query_count) {
        return;
    }
    if (overlaps(queries[id.y + 1u], candidates[id.x])) {
        atomicOr(&results[id.y * words + id.x / 32u], 1u << (id.x % 32u));
    }
}
"#;

pub struct AreaQueryPlugin;

impl Plugin for AreaQueryPlugin {
    fn build(&self, app: &mut App) {
        if let Some(mut shaders) = app.world_mut().get_resource_mut::<Assets<Shader>>() {
            shaders.insert(SHADER.id(), Shader::from_wgsl(QUERY_SHADER, "shade/area_queries.wgsl")).expect("area query shader handle is free");
        }
        app.init_resource::<QueryState>().init_resource::<QueryDispatch>().add_plugins(ExtractResourcePlugin::<QueryDispatch>::default());
        if let Some(render_app) = app.get_sub_app_mut(RenderApp) {
            render_app.add_systems(RenderStartup, init_query_pipeline).add_systems(RenderGraph, run_queries.in_set(RenderGraphSystems::Begin));
        }
    }
}
