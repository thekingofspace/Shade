use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use bevy::asset::{RenderAssetUsages, uuid_handle};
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
use rayon::prelude::*;

use super::ActiveGame;
use crate::datatypes::Vector3;
use crate::instance::Instance;
use crate::raycast::{BatchScene, CastResult, GpuScene, RayFilter};

const SHADER: Handle<Shader> = uuid_handle!("0e04a916-e72a-496b-9882-a783b931f9ed");
const WORKGROUP: u32 = 64;
const TIMEOUT: Duration = Duration::from_secs(2);
const GPU_MIN_RAYS: usize = 64;
const GPU_MAX_RAYS: usize = 65535 * WORKGROUP as usize;

pub struct RayBatch {
    pub root: Instance,
    pub rays: Vec<(Vector3, Vector3)>,
    pub filter: RayFilter,
    pub reply: Box<dyn FnOnce(Vec<Option<CastResult>>) + Send>,
}

struct Prepared {
    workspace: Instance,
    rays: Vec<(Vector3, Vector3)>,
    scene: BatchScene,
    gpu: Arc<GpuScene>,
    mask: Vec<u32>,
    reply: Box<dyn FnOnce(Vec<Option<CastResult>>) + Send>,
}

static PENDING: Mutex<Vec<Prepared>> = Mutex::new(Vec::new());
static GPU_READY: AtomicBool = AtomicBool::new(false);
static DISPATCHED: AtomicU64 = AtomicU64::new(0);

pub fn gpu_available() -> bool {
    GPU_READY.load(Ordering::Acquire)
}

pub fn submit(batch: RayBatch) {
    crate::tasks::spawn_blocking(move || prepare(batch));
}

fn cpu(rays: &[(Vector3, Vector3)], scene: &BatchScene) -> Vec<Option<CastResult>> {
    rays.par_iter().map(|(origin, direction)| scene.cast(*origin, *direction)).collect()
}

fn prepare(batch: RayBatch) {
    let RayBatch { root, rays, filter, reply } = batch;
    let Some(workspace) = crate::raycast::workspace_of(&root) else {
        reply(vec![None; rays.len()]);
        return;
    };
    let Some(scene) = BatchScene::new(&workspace, filter) else {
        reply(vec![None; rays.len()]);
        return;
    };
    if !gpu_available() || rays.len() < GPU_MIN_RAYS || rays.len() > GPU_MAX_RAYS {
        reply(cpu(&rays, &scene));
        return;
    }
    let gpu = scene.gpu_scene(&workspace);
    let mask = scene.mask();
    PENDING.lock().push(Prepared { workspace, rays, scene, gpu, mask, reply });
}

fn resolve(batches: Vec<Prepared>, words: Option<Vec<u32>>, dispatched: Instant) {
    let Some(words) = words else {
        for batch in batches {
            let results = cpu(&batch.rays, &batch.scene);
            (batch.reply)(results);
        }
        return;
    };
    let waited = dispatched.elapsed();
    let mut offset = 0;
    for batch in batches {
        let refining = Instant::now();
        let start = offset;
        offset += batch.rays.len();
        let outcomes: Vec<(Option<CastResult>, bool)> = batch
            .rays
            .par_iter()
            .enumerate()
            .map(|(index, (origin, direction))| {
                let base = (start + index) * 4;
                let gpu = match words.get(base..base + 4) {
                    Some(found) => [found[0], found[1], found[2], found[3]],
                    None => [u32::MAX, 1, 0, 0],
                };
                batch.scene.refine(*origin, *direction, gpu)
            })
            .collect();
        let refined = outcomes.iter().filter(|(_, fallback)| *fallback).count();
        debug!(
            "BulkRaycastAsync: {} rays on the GPU ({} slots), {} refined on the CPU; readback after {:.2} ms, CPU check {:.2} ms",
            outcomes.len(),
            batch.gpu.slots,
            refined,
            waited.as_secs_f64() * 1000.0,
            refining.elapsed().as_secs_f64() * 1000.0
        );
        (batch.reply)(outcomes.into_iter().map(|(hit, _)| hit).collect());
    }
}

#[derive(Clone)]
struct RayJob {
    buffers: [AssetId<ShaderBuffer>; 6],
    count: u32,
}

#[derive(Resource, Clone, Default, ExtractResource)]
#[extract_app(RenderApp)]
pub struct RayDispatch {
    generation: u64,
    job: Option<RayJob>,
}

type Resolver = Box<dyn FnOnce(Option<Vec<u32>>) + Send>;

struct Flight {
    started: Instant,
    resolver: Arc<Mutex<Option<Resolver>>>,
}

#[derive(Resource, Default)]
pub struct RayBatchState {
    buffers: [Option<Handle<ShaderBuffer>>; 6],
    uploaded: Option<Weak<GpuScene>>,
    flight: Option<Flight>,
}

fn store(buffers: &mut Assets<ShaderBuffer>, slot: &mut Option<Handle<ShaderBuffer>>, buffer: ShaderBuffer) -> Handle<ShaderBuffer> {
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

fn same_game(root: &Instance, game: Option<&Instance>) -> bool {
    game.is_some_and(|game| root == game || root.is_descendant_of(game))
}

pub fn dispatch_ray_batches(mut commands: Commands, game: Res<ActiveGame>, mut buffers: ResMut<Assets<ShaderBuffer>>, mut state: ResMut<RayBatchState>, mut dispatch: ResMut<RayDispatch>) {
    if let Some(workspace) = game.0.as_ref().and_then(|game| game.find_first_child_of_class("Workspace")) {
        crate::raycast::cache::release_removed(&workspace);
    }
    if let Some(flight) = &state.flight {
        let waiting = flight.resolver.lock().is_some();
        if !waiting {
            state.flight = None;
        } else if flight.started.elapsed() > TIMEOUT {
            if let Some(resolver) = flight.resolver.lock().take() {
                resolver(None);
            }
            state.flight = None;
        } else {
            return;
        }
    }
    let pending = std::mem::take(&mut *PENDING.lock());
    if pending.is_empty() {
        return;
    }
    let active = game.0.clone();
    let mut batches = Vec::new();
    let mut later = Vec::new();
    for batch in pending {
        if !same_game(&batch.workspace, active.as_ref()) {
            crate::tasks::spawn_blocking(move || {
                let results = cpu(&batch.rays, &batch.scene);
                (batch.reply)(results);
            });
            continue;
        }
        if batches.first().is_none_or(|first: &Prepared| Arc::ptr_eq(&first.gpu, &batch.gpu)) {
            batches.push(batch);
        } else {
            later.push(batch);
        }
    }
    if !later.is_empty() {
        PENDING.lock().splice(0..0, later);
    }
    let Some(first) = batches.first() else {
        return;
    };
    let gpu = first.gpu.clone();
    let state = &mut *state;
    let [shapes, nodes, indices, masks, rays, results] = &mut state.buffers;
    let fresh = state.uploaded.as_ref().and_then(Weak::upgrade).is_some_and(|uploaded| Arc::ptr_eq(&uploaded, &gpu));
    if !fresh || shapes.is_none() || nodes.is_none() || indices.is_none() {
        store(&mut buffers, shapes, ShaderBuffer::new(gpu.shapes.clone(), RenderAssetUsages::RENDER_WORLD));
        store(&mut buffers, nodes, ShaderBuffer::new(gpu.nodes.clone(), RenderAssetUsages::RENDER_WORLD));
        store(&mut buffers, indices, ShaderBuffer::new(gpu.indices.clone(), RenderAssetUsages::RENDER_WORLD));
        state.uploaded = Some(Arc::downgrade(&gpu));
    }
    let mut mask_words = Vec::new();
    let mut ray_rows = vec![[0u32; 4], [0u32; 4]];
    for batch in &batches {
        let base = mask_words.len() as u32;
        mask_words.extend_from_slice(&batch.mask);
        for (origin, direction) in &batch.rays {
            let length = direction.magnitude();
            let unit = *direction * (1.0 / length);
            let usable = length >= 1e-6 && length.is_finite() && origin.to_vec3().is_finite() && unit.to_vec3().is_finite();
            let (unit, length) = if usable { (unit, length) } else { (Vector3::ZERO, -1.0) };
            ray_rows.push([origin.x.to_bits(), origin.y.to_bits(), origin.z.to_bits(), base]);
            ray_rows.push([unit.x.to_bits(), unit.y.to_bits(), unit.z.to_bits(), length.to_bits()]);
        }
    }
    let count = (ray_rows.len() / 2 - 1) as u32;
    ray_rows[0] = [count, gpu.hot_offset, gpu.hot_count, gpu.node_count];
    let shapes = shapes.as_ref().map(Handle::id).unwrap_or_default();
    let nodes = nodes.as_ref().map(Handle::id).unwrap_or_default();
    let indices = indices.as_ref().map(Handle::id).unwrap_or_default();
    let masks = store(&mut buffers, masks, ShaderBuffer::new(mask_words, RenderAssetUsages::RENDER_WORLD)).id();
    let rays = store(&mut buffers, rays, ShaderBuffer::new(ray_rows, RenderAssetUsages::RENDER_WORLD)).id();
    let result_buffer = store(&mut buffers, results, ShaderBuffer::new(vec![0u32; count as usize * 4], RenderAssetUsages::RENDER_WORLD));
    let generation = dispatch.generation + 1;
    dispatch.generation = generation;
    dispatch.job = Some(RayJob { buffers: [shapes, nodes, indices, masks, rays, result_buffer.id()], count });
    let dispatched = Instant::now();
    let resolver: Resolver = Box::new(move |words| {
        crate::tasks::spawn_blocking(move || resolve(batches, words, dispatched));
    });
    let resolver = Arc::new(Mutex::new(Some(resolver)));
    let observed = resolver.clone();
    commands.spawn(ReadbackOnce::buffer(result_buffer)).observe(move |event: On<ReadbackComplete>| {
        let Some(resolver) = observed.lock().take() else {
            return;
        };
        if DISPATCHED.load(Ordering::Acquire) < generation {
            resolver(None);
            return;
        }
        let words: Vec<u32> = event.data.as_chunks::<4>().0.iter().map(|chunk| u32::from_le_bytes(*chunk)).collect();
        resolver(Some(words));
    });
    state.flight = Some(Flight { started: Instant::now(), resolver });
}

#[derive(Resource)]
struct RayPipeline {
    layout: BindGroupLayoutDescriptor,
    pipeline: CachedComputePipelineId,
}

fn init_ray_pipeline(mut commands: Commands, cache: Res<PipelineCache>) {
    let layout = BindGroupLayoutDescriptor::new(
        "shade_ray_batch_layout",
        &BindGroupLayoutEntries::with_indices(
            ShaderStages::COMPUTE,
            (
                (0, storage_buffer_read_only_sized(false, None)),
                (1, storage_buffer_read_only_sized(false, None)),
                (2, storage_buffer_read_only_sized(false, None)),
                (3, storage_buffer_read_only_sized(false, None)),
                (4, storage_buffer_read_only_sized(false, None)),
                (5, storage_buffer_sized(false, None)),
            ),
        ),
    );
    let pipeline = cache.queue_compute_pipeline(ComputePipelineDescriptor {
        label: Some("shade_ray_batch_pipeline".into()),
        layout: vec![layout.clone()],
        shader: SHADER,
        ..default()
    });
    commands.insert_resource(RayPipeline { layout, pipeline });
}

fn run_ray_batches(
    dispatch: Res<RayDispatch>,
    mut done: Local<u64>,
    pipeline: Option<Res<RayPipeline>>,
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
    let Some(job) = &dispatch.job else {
        *done = dispatch.generation;
        return;
    };
    let [Some(shapes), Some(nodes), Some(indices), Some(masks), Some(rays), Some(results)] = job.buffers.map(|id| buffers.get(id)) else {
        return;
    };
    *done = dispatch.generation;
    let group = device.create_bind_group(
        "shade_ray_batch_bind_group",
        &cache.get_bind_group_layout(&pipeline.layout),
        &BindGroupEntries::with_indices((
            (0, shapes.buffer.as_entire_binding()),
            (1, nodes.buffer.as_entire_binding()),
            (2, indices.buffer.as_entire_binding()),
            (3, masks.buffer.as_entire_binding()),
            (4, rays.buffer.as_entire_binding()),
            (5, results.buffer.as_entire_binding()),
        )),
    );
    let encoder = ctx.command_encoder();
    let mut pass = encoder.begin_compute_pass(&ComputePassDescriptor { label: Some("shade_ray_batches"), timestamp_writes: None });
    pass.set_pipeline(compute);
    pass.set_bind_group(0, &group, &[]);
    pass.dispatch_workgroups(job.count.div_ceil(WORKGROUP), 1, 1);
    drop(pass);
    DISPATCHED.store(dispatch.generation, Ordering::Release);
}

const RAY_SHADER: &str = r#"
struct Shape {
    a: vec4<f32>,
    b: vec4<f32>,
    c: vec4<f32>,
    d: vec4<f32>,
    e: vec4<f32>,
    f: vec4<f32>,
};

struct Span {
    enter: f32,
    enter_error: f32,
    exit: f32,
    exit_error: f32,
    state: u32,
};

@group(0) @binding(0) var<storage, read> shapes: array<Shape>;
@group(0) @binding(1) var<storage, read> nodes: array<vec4<u32>>;
@group(0) @binding(2) var<storage, read> indices: array<u32>;
@group(0) @binding(3) var<storage, read> masks: array<u32>;
@group(0) @binding(4) var<storage, read> rays: array<vec4<u32>>;
@group(0) @binding(5) var<storage, read_write> results: array<vec4<u32>>;

const NONE: u32 = 0xffffffffu;
const LOOSE: u32 = 0x80000000u;
const EPS: f32 = 1e-6;
const BAND: f32 = 2.5e-6;
const BIG: f32 = 1e30;
const U: f32 = 1.2e-7;
const STACK: u32 = 64u;

var<private> origin: vec3<f32>;
var<private> direction: vec3<f32>;
var<private> span: f32;
var<private> pad: f32;
var<private> reach: f32;
var<private> mask_base: u32;
var<private> best: u32;
var<private> best_t: f32;
var<private> best_error: f32;
var<private> rival: f32;

fn widest(v: vec3<f32>) -> f32 {
    let a = abs(v);
    return max(a.x, max(a.y, a.z));
}

fn offer(slot: u32, t: f32, error: f32) {
    if (t - error > span) {
        return;
    }
    if (t < best_t) {
        if (best != NONE) {
            rival = min(rival, best_t - best_error);
        }
        best = slot;
        best_t = t;
        best_error = error;
    } else {
        rival = min(rival, t - error);
    }
}

fn doubt(lower: f32) {
    rival = min(rival, lower);
}

fn limit() -> f32 {
    if (best == NONE) {
        return BIG;
    }
    let bound = best_t + best_error;
    return bound + 1e-3 * (abs(bound) + 1.0) + pad;
}

fn allowed(slot: u32) -> bool {
    return ((masks[mask_base + (slot >> 5u)] >> (slot & 31u)) & 1u) != 0u;
}

fn slab(low: vec3<f32>, high: vec3<f32>) -> f32 {
    var near = 0.0;
    var far = span + pad;
    for (var axis = 0; axis < 3; axis++) {
        let d = direction[axis];
        let lo = low[axis] - pad;
        let hi = high[axis] + pad;
        let o = origin[axis];
        if (abs(d) < 1e-20) {
            if (o < lo || o > hi) {
                return -1.0;
            }
            continue;
        }
        let a = (lo - o) / d;
        let b = (hi - o) / d;
        near = max(near, min(a, b));
        far = min(far, max(a, b));
    }
    if (near > far) {
        return -1.0;
    }
    return near;
}

fn reachable(center: vec3<f32>, radius: f32) -> bool {
    let offset = center - origin;
    let along = clamp(dot(offset, direction), 0.0, span);
    let gap = center - (origin + direction * along);
    return length(gap) <= radius + 16.0 * U * (reach + span + radius);
}

fn sphere_lower(center: vec3<f32>, radius: f32) -> f32 {
    let offset = center - origin;
    let along = dot(offset, direction);
    let perp = offset - direction * along;
    let rest = max(radius * radius - dot(perp, perp), 0.0);
    return along - sqrt(rest) - 64.0 * U * (reach + length(offset) + radius);
}

fn enter_at(s: ptr<function, Span>, t: f32, error: f32) {
    if (t > (*s).enter) {
        var widened = error;
        if (t - error < (*s).enter + (*s).enter_error) {
            widened = max(error, (*s).enter_error);
        }
        (*s).enter = t;
        (*s).enter_error = widened;
    } else if (t + error > (*s).enter - (*s).enter_error) {
        (*s).enter_error = max((*s).enter_error, error);
    }
}

fn exit_at(s: ptr<function, Span>, t: f32, error: f32) {
    if (t < (*s).exit) {
        var widened = error;
        if (t + error > (*s).exit - (*s).exit_error) {
            widened = max(error, (*s).exit_error);
        }
        (*s).exit = t;
        (*s).exit_error = widened;
    } else if (t - error < (*s).exit + (*s).exit_error) {
        (*s).exit_error = max((*s).exit_error, error);
    }
}

fn plane(s: ptr<function, Span>, normal: vec3<f32>, offset: f32, lo: vec3<f32>, ld: vec3<f32>, shift: f32) {
    if ((*s).state == 1u) {
        return;
    }
    let den = dot(normal, ld);
    let num = offset - dot(normal, lo);
    let num_error = shift + 4.0 * U * (abs(offset) + length(lo));
    let size = abs(den);
    if (den == 0.0) {
        if (num < -num_error) {
            (*s).state = 1u;
        } else if (num < num_error) {
            (*s).state = 2u;
        }
        return;
    }
    if (size < BAND) {
        (*s).state = 2u;
        return;
    }
    let t = num / den;
    let error = (num_error + abs(t) * 8.0 * U) / size + 4.0 * U * abs(t);
    if (den < 0.0) {
        enter_at(s, t, error);
    } else {
        exit_at(s, t, error);
    }
}

fn finish(slot: u32, s: Span, center: vec3<f32>, radius: f32) {
    if (s.state == 1u) {
        return;
    }
    if (s.state == 2u) {
        doubt(sphere_lower(center, radius));
        return;
    }
    if (s.enter - s.enter_error > s.exit + s.exit_error || s.enter + s.enter_error < 0.0) {
        return;
    }
    offer(slot, s.enter, s.enter_error);
}

fn shift_of(lo: vec3<f32>) -> f32 {
    return 12.0 * U * (reach + length(lo));
}

fn block(slot: u32, lo: vec3<f32>, ld: vec3<f32>, half: vec3<f32>, center: vec3<f32>, radius: f32) {
    let shift = shift_of(lo);
    var s = Span(-BIG, 0.0, BIG, 0.0, 0u);
    plane(&s, vec3<f32>(1.0, 0.0, 0.0), half.x, lo, ld, shift);
    plane(&s, vec3<f32>(-1.0, 0.0, 0.0), half.x, lo, ld, shift);
    plane(&s, vec3<f32>(0.0, 1.0, 0.0), half.y, lo, ld, shift);
    plane(&s, vec3<f32>(0.0, -1.0, 0.0), half.y, lo, ld, shift);
    plane(&s, vec3<f32>(0.0, 0.0, 1.0), half.z, lo, ld, shift);
    plane(&s, vec3<f32>(0.0, 0.0, -1.0), half.z, lo, ld, shift);
    finish(slot, s, center, radius);
}

fn wedge(slot: u32, lo: vec3<f32>, ld: vec3<f32>, half: vec3<f32>, center: vec3<f32>, radius: f32) {
    let shift = shift_of(lo);
    let slope = max(sqrt(half.z * half.z + half.y * half.y), EPS);
    var s = Span(-BIG, 0.0, BIG, 0.0, 0u);
    plane(&s, vec3<f32>(1.0, 0.0, 0.0), half.x, lo, ld, shift);
    plane(&s, vec3<f32>(-1.0, 0.0, 0.0), half.x, lo, ld, shift);
    plane(&s, vec3<f32>(0.0, -1.0, 0.0), half.y, lo, ld, shift);
    plane(&s, vec3<f32>(0.0, 0.0, 1.0), half.z, lo, ld, shift);
    plane(&s, vec3<f32>(0.0, half.z / slope, -half.y / slope), 0.0, lo, ld, shift + 8.0 * U * length(lo));
    finish(slot, s, center, radius);
}

fn quadratic_error(a: f32, b: f32, c: f32, size: f32, shift: f32, r: f32) -> f32 {
    let db = 2.0 * shift + 4e-6 * size + 4.0 * U * abs(b);
    let dc = 2.0 * size * shift + 4.0 * U * (size * size + r * r);
    let da = 4e-6;
    return 2.0 * (2.0 * abs(b) * db + 4.0 * abs(c) * da + 4.0 * abs(a) * dc + 8.0 * U * (b * b + 4.0 * abs(a * c)));
}

fn ball(slot: u32, lo: vec3<f32>, ld: vec3<f32>, half: vec3<f32>, center: vec3<f32>, radius: f32) {
    let r = min(half.x, min(half.y, half.z));
    let a = dot(ld, ld);
    if (a < EPS * 2.0) {
        doubt(sphere_lower(center, radius));
        return;
    }
    let shift = shift_of(lo);
    let size = length(lo);
    let b = 2.0 * dot(lo, ld);
    let c = dot(lo, lo) - r * r;
    let disc = b * b - 4.0 * a * c;
    let disc_error = quadratic_error(a, b, c, size, shift, r);
    if (disc < -disc_error) {
        return;
    }
    let root = sqrt(max(disc, 0.0));
    let root_error = min(disc_error / max(2.0 * root, 1e-30), sqrt(disc_error));
    let t = (-b - root) / (2.0 * a);
    let db = 2.0 * shift + 4e-6 * size + 4.0 * U * abs(b);
    let error = 2.0 * ((db + root_error) / (2.0 * a) + 4.0 * U * abs(t));
    if (t + error < 0.0) {
        return;
    }
    offer(slot, t, error);
}

fn cylinder(slot: u32, lo: vec3<f32>, ld: vec3<f32>, half: vec3<f32>, center: vec3<f32>, radius: f32) {
    let r = min(half.y, half.z);
    let extent = half.x;
    let shift = shift_of(lo);
    var s = Span(-BIG, 0.0, BIG, 0.0, 0u);
    let along = abs(ld.x);
    let x_error = shift + 4.0 * U * (abs(lo.x) + extent);
    if (ld.x == 0.0) {
        let gap = abs(lo.x) - extent;
        if (gap > x_error) {
            return;
        }
        if (gap > -x_error) {
            s.state = 2u;
        }
    } else if (along < BAND) {
        s.state = 2u;
    } else {
        let ta = (-extent - lo.x) / ld.x;
        let tb = (extent - lo.x) / ld.x;
        let wide = max(abs(ta), abs(tb));
        let error = (x_error + wide * 8.0 * U) / along + 4.0 * U * wide;
        s.enter = min(ta, tb);
        s.enter_error = error;
        s.exit = max(ta, tb);
        s.exit_error = error;
    }
    let flat = vec2<f32>(lo.y, lo.z);
    let size = length(flat);
    let a = ld.y * ld.y + ld.z * ld.z;
    let b = 2.0 * (lo.y * ld.y + lo.z * ld.z);
    let c = lo.y * lo.y + lo.z * lo.z - r * r;
    if (a < EPS * 0.5) {
        let c_error = 2.0 * (2.0 * size * shift + 4.0 * U * (size * size + r * r));
        if (c > c_error) {
            return;
        }
        if (c > -c_error) {
            s.state = 2u;
        }
    } else if (a < EPS * 2.0) {
        s.state = 2u;
    } else {
        let disc = b * b - 4.0 * a * c;
        let disc_error = quadratic_error(a, b, c, size, shift, r);
        if (disc < -disc_error) {
            return;
        }
        let root = sqrt(max(disc, 0.0));
        let root_error = min(disc_error / max(2.0 * root, 1e-30), sqrt(disc_error));
        let near = (-b - root) / (2.0 * a);
        let far = (-b + root) / (2.0 * a);
        let db = 2.0 * shift + 4e-6 * size + 4.0 * U * abs(b);
        let error = 2.0 * ((db + root_error) / (2.0 * a) + 4.0 * U * max(abs(near), abs(far)));
        enter_at(&s, near, error);
        exit_at(&s, far, error);
    }
    finish(slot, s, center, radius);
}

fn mesh(lo: vec3<f32>, ld: vec3<f32>, low: vec3<f32>, high: vec3<f32>) {
    let margin = 1e-4 * (widest(high - low) + max(widest(low), widest(high)) + widest(lo) + 1.0) + shift_of(lo);
    var near = -BIG;
    var far = BIG;
    for (var axis = 0; axis < 3; axis++) {
        let d = ld[axis];
        let a0 = low[axis] - margin;
        let b0 = high[axis] + margin;
        if (abs(d) < 1e-20) {
            if (lo[axis] < a0 || lo[axis] > b0) {
                return;
            }
            continue;
        }
        let a = (a0 - lo[axis]) / d;
        let b = (b0 - lo[axis]) / d;
        near = max(near, min(a, b));
        far = min(far, max(a, b));
    }
    let slack = 1e-3 * (span + 1.0);
    if (near > far + slack || far < -slack || near > span + slack) {
        return;
    }
    doubt(near - slack);
}

fn test(slot: u32) {
    if (slot == NONE || !allowed(slot)) {
        return;
    }
    let shape = shapes[slot];
    let kind = u32(shape.a.w + 0.5);
    if (kind == 5u) {
        return;
    }
    if (kind == 6u) {
        doubt(-BIG);
        return;
    }
    let center = shape.a.xyz;
    let radius = shape.e.x;
    reach = widest(origin) + widest(center) + 1.0;
    if (!reachable(center, radius)) {
        return;
    }
    if (kind == 7u) {
        doubt(sphere_lower(center, radius));
        return;
    }
    let offset = origin - center;
    let lo = vec3<f32>(dot(offset, shape.b.xyz), dot(offset, shape.c.xyz), dot(offset, shape.d.xyz));
    let ld = vec3<f32>(dot(direction, shape.b.xyz), dot(direction, shape.c.xyz), dot(direction, shape.d.xyz));
    let half = vec3<f32>(shape.b.w, shape.c.w, shape.d.w);
    switch kind {
        case 0u: { block(slot, lo, ld, half, center, radius); }
        case 1u: { wedge(slot, lo, ld, half, center, radius); }
        case 2u: { ball(slot, lo, ld, half, center, radius); }
        case 3u: { cylinder(slot, lo, ld, half, center, radius); }
        default: { mesh(lo, ld, shape.e.yzw, shape.f.xyz); }
    }
}

fn bounds(index: u32) -> array<vec3<f32>, 2> {
    let low = nodes[index * 2u];
    let high = nodes[index * 2u + 1u];
    return array<vec3<f32>, 2>(bitcast<vec3<f32>>(low.xyz), bitcast<vec3<f32>>(high.xyz));
}

fn enter_node(index: u32) -> f32 {
    let box = bounds(index);
    return slab(box[0], box[1]);
}

@compute @workgroup_size(64)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    let header = rays[0];
    let count = header.x;
    let index = id.x;
    if (index >= count) {
        return;
    }
    let hot_offset = header.y;
    let hot_count = header.z;
    let node_count = header.w;
    let first_row = rays[index * 2u + 2u];
    let second_row = rays[index * 2u + 3u];
    origin = bitcast<vec3<f32>>(first_row.xyz);
    mask_base = first_row.w;
    direction = bitcast<vec3<f32>>(second_row.xyz);
    span = bitcast<f32>(second_row.w);
    best = NONE;
    best_t = BIG;
    best_error = 0.0;
    rival = BIG;
    if (span < 0.0) {
        results[index] = vec4<u32>(NONE, 2u, 0u, 0u);
        return;
    }
    pad = 1e-5 * (span + widest(origin) + 1.0);
    for (var k = 0u; k < hot_count; k++) {
        test(indices[hot_offset + k]);
    }
    var overflow = false;
    if (node_count > 0u) {
        var stack_node: array<u32, 64>;
        var stack_enter: array<f32, 64>;
        var top = 0u;
        let root_enter = enter_node(0u);
        if (root_enter >= 0.0) {
            stack_node[0] = 0u;
            stack_enter[0] = root_enter;
            top = 1u;
        }
        loop {
            if (top == 0u) {
                break;
            }
            top -= 1u;
            let current = stack_node[top];
            let enter = stack_enter[top];
            let meta_low = nodes[current * 2u];
            let meta_high = nodes[current * 2u + 1u];
            let first = meta_low.w;
            let bits = meta_high.w;
            let size = bits & ~LOOSE;
            if ((bits & LOOSE) == 0u && enter > limit()) {
                continue;
            }
            if (size != 0u) {
                for (var i = 0u; i < size; i++) {
                    test(indices[first + i]);
                }
                continue;
            }
            if (top + 2u > STACK) {
                overflow = true;
                break;
            }
            let left_enter = enter_node(first);
            let right_enter = enter_node(first + 1u);
            if (left_enter >= 0.0 && right_enter >= 0.0 && left_enter < right_enter) {
                stack_node[top] = first + 1u;
                stack_enter[top] = right_enter;
                stack_node[top + 1u] = first;
                stack_enter[top + 1u] = left_enter;
                top += 2u;
            } else {
                if (left_enter >= 0.0) {
                    stack_node[top] = first;
                    stack_enter[top] = left_enter;
                    top += 1u;
                }
                if (right_enter >= 0.0) {
                    stack_node[top] = first + 1u;
                    stack_enter[top] = right_enter;
                    top += 1u;
                }
            }
        }
    }
    var flags = 0u;
    if (overflow || (rival < BIG && rival <= best_t + best_error)) {
        flags = 1u;
    }
    results[index] = vec4<u32>(best, flags, bitcast<u32>(best_t), bitcast<u32>(best_error));
}
"#;

pub struct RayQueryPlugin;

impl Plugin for RayQueryPlugin {
    fn build(&self, app: &mut App) {
        if let Some(mut shaders) = app.world_mut().get_resource_mut::<Assets<Shader>>() {
            shaders.insert(SHADER.id(), Shader::from_wgsl(RAY_SHADER, "shade/ray_batches.wgsl")).expect("ray batch shader handle is free");
        }
        app.init_resource::<RayBatchState>().init_resource::<RayDispatch>().add_plugins(ExtractResourcePlugin::<RayDispatch>::default());
        if let Some(render_app) = app.get_sub_app_mut(RenderApp) {
            render_app.add_systems(RenderStartup, init_ray_pipeline).add_systems(RenderGraph, run_ray_batches.in_set(RenderGraphSystems::Begin));
        }
    }
}
