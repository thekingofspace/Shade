use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Instant;

use bevy::prelude::*;
use crossbeam_channel::{Receiver, Sender, unbounded};

use super::{ActiveGame, GameCamera};
use crate::instance::voxel::TerrainGeneratorState;
use crate::instance::{BasePart, Instance, Variant, WeakInstance};
use crate::output::OutputSink;
use crate::scene::ActiveProject;
use crate::scripting::terrain_api::{generator_field, settings_of, signal};
use crate::voxel::field::{BLOCK, SharedField};
use crate::voxel::terrain::generate::{self, GeneratorEvent, GeneratorRuntime, Resolved};
use crate::voxel::terrain::plans::{self, PlanState};

const MAX_JOBS: usize = 3;
const EDIT_DEBOUNCE: f32 = 0.25;

enum Finished {
    Resolved(usize),
    Batch { key: usize, coords: Vec<IVec3> },
    Removed,
}

struct Tracked {
    weak: WeakInstance,
    runtime: Arc<GeneratorRuntime>,
    field: SharedField,
    wanted: Vec<IVec3>,
    wanted_for: Option<(u64, IVec3)>,
    pending: Option<(u64, f32)>,
    resolving: bool,
    inflight: HashSet<IVec3>,
    jobs: usize,
    reported: u64,
    active: Option<Instant>,
    unload_at: Option<IVec3>,
    progress: usize,
}

#[derive(Resource)]
pub struct TerrainStreamer {
    tracked: HashMap<usize, Tracked>,
    jobs: usize,
    clock: f32,
    sender: Sender<Finished>,
    receiver: Receiver<Finished>,
    foam_set: bool,
}

impl Default for TerrainStreamer {
    fn default() -> Self {
        let (sender, receiver) = unbounded();
        Self { tracked: HashMap::new(), jobs: 0, clock: 0.0, sender, receiver, foam_set: false }
    }
}

impl TerrainStreamer {
    pub fn busy(&self) -> bool {
        self.jobs > 0 || self.tracked.values().any(|tracked| tracked.resolving || tracked.active.is_some())
    }
}

fn in_data_model(instance: &Instance) -> bool {
    !instance.is_destroyed() && instance.ancestors().last().is_some_and(|root| root.class_name() == "DataModel")
}

fn fire(instance: &Instance, runtime: &GeneratorRuntime) {
    for event in runtime.take_events() {
        match event {
            GeneratorEvent::Progress { done, total } => {
                if let Some(signal) = signal(instance, "Progress") {
                    signal.fire(vec![Variant::Number(done as f64), Variant::Number(total as f64)]);
                }
            }
            GeneratorEvent::Generated { blocks, seconds } => {
                if let Some(signal) = signal(instance, "Generated") {
                    signal.fire(vec![Variant::Number(blocks as f64), Variant::Number(seconds as f64)]);
                }
            }
        }
    }
}

pub fn request_regenerate(generator: &Instance) {
    let runtime = generate::runtime_of(generator);
    let mut inner = runtime.inner.lock();
    inner.signature = 0;
    inner.cleared = false;
}

pub fn clear_generator(generator: &Instance) {
    let runtime = generate::runtime_of(generator);
    if let Some(field) = generator_field(generator) {
        crate::tasks::spawn_blocking(move || {
            generate::clear(&runtime, &field);
        });
    }
}

#[allow(clippy::too_many_arguments)]
pub fn stream_terrain(
    game: Res<ActiveGame>,
    project: Option<Res<ActiveProject>>,
    mut streamer: ResMut<TerrainStreamer>,
    cameras: Query<&GlobalTransform, With<GameCamera>>,
    time: Res<Time>,
    simulation: Res<crate::physics::SimulationSettings>,
    output: Res<OutputSink>,
) {
    let streamer = &mut *streamer;
    streamer.clock += time.delta_secs();
    for finished in streamer.receiver.try_iter().collect::<Vec<_>>() {
        match finished {
            Finished::Resolved(key) => {
                if let Some(tracked) = streamer.tracked.get_mut(&key) {
                    tracked.resolving = false;
                }
            }
            Finished::Batch { key, coords } => {
                streamer.jobs = streamer.jobs.saturating_sub(1);
                if let Some(tracked) = streamer.tracked.get_mut(&key) {
                    tracked.jobs = tracked.jobs.saturating_sub(1);
                    for coord in coords {
                        tracked.inflight.remove(&coord);
                    }
                }
            }
            Finished::Removed => streamer.jobs = streamer.jobs.saturating_sub(1),
        }
    }
    let generators: Vec<Instance> = match &game.0 {
        Some(game) => crate::instance::game::live_class_matching(game, "terrain_generators", &["TerrainGenerator"], |instance| instance.class_name() == "TerrainGenerator").iter().cloned().collect(),
        None => Vec::new(),
    };
    let root = project.as_ref().map(|project| project.vfs.root().to_path_buf());
    let camera = cameras.iter().next().map(|transform| transform.translation()).unwrap_or(Vec3::ZERO);
    let editing = !simulation.enabled;
    let mut seen = HashSet::new();
    let mut foam = None;
    for generator in &generators {
        let key = generator.ptr_id();
        seen.insert(key);
        let Some(field) = generator_field(generator) else {
            continue;
        };
        let runtime = generate::runtime_of(generator);
        let tracked = streamer.tracked.entry(key).or_insert_with(|| Tracked {
            weak: WeakInstance::from(Some(generator)),
            runtime: runtime.clone(),
            field: field.clone(),
            wanted: Vec::new(),
            wanted_for: None,
            pending: None,
            resolving: false,
            inflight: HashSet::new(),
            jobs: 0,
            reported: 0,
            active: None,
            unload_at: None,
            progress: usize::MAX,
        });
        if !Arc::ptr_eq(&tracked.field, &field) || !Arc::ptr_eq(&tracked.runtime, &runtime) {
            tracked.field = field.clone();
            tracked.runtime = runtime.clone();
            tracked.wanted_for = None;
            tracked.inflight.clear();
        }
        fire(generator, &runtime);
        let Some(state) = generator.with_state(|state: &TerrainGeneratorState| state.clone()) else {
            continue;
        };
        let Some(root) = root.clone() else {
            continue;
        };
        if !state.enabled || state.graph.trim().is_empty() {
            continue;
        }
        let path = root.join(&state.graph);
        let (plan, revision) = match plans::request(&path) {
            PlanState::Loading => continue,
            PlanState::Failed(error, revision) => {
                if tracked.reported != revision {
                    tracked.reported = revision;
                    output.error(format!("Terrain graph {}: {}", state.graph, error.message));
                }
                continue;
            }
            PlanState::Ready(plan, revision) => {
                if tracked.reported != revision {
                    tracked.reported = revision;
                    for warning in &plan.warnings {
                        output.warn(format!("Terrain graph {}: {warning}", state.graph));
                    }
                }
                (plan, revision)
            }
        };
        let Some(voxel_size) = field.try_read().map(|field| field.voxel_size()) else {
            continue;
        };
        let settings = settings_of(&state, root);
        let signature = settings.signature(&plan, revision, voxel_size);
        let current = runtime.inner.lock().signature;
        if current != signature {
            if editing && current != 0 {
                match tracked.pending {
                    Some((pending, since)) if pending == signature => {
                        if streamer.clock - since < EDIT_DEBOUNCE {
                            continue;
                        }
                    }
                    _ => {
                        tracked.pending = Some((signature, streamer.clock));
                        continue;
                    }
                }
            }
            tracked.pending = None;
            runtime.adopt(signature);
            runtime.inner.lock().cleared = false;
            tracked.wanted_for = None;
            tracked.inflight.clear();
            tracked.active = Some(Instant::now());
        }
        let (cleared, resolved) = {
            let inner = runtime.inner.lock();
            (inner.cleared, inner.resolved.clone().filter(|resolved| resolved.signature == signature))
        };
        if cleared {
            continue;
        }
        let Some(resolved) = resolved else {
            if !tracked.resolving {
                tracked.resolving = true;
                let (generator, runtime, field, sender) = (generator.clone(), runtime.clone(), field.clone(), streamer.sender.clone());
                crate::tasks::spawn_blocking(move || {
                    let materials = generate::find_materials(&generator, &generate::material_names(&plan, &settings.parameters));
                    let resolved = generate::resolve(&runtime, &field, plan, &settings, &materials, signature);
                    let mut inner = runtime.inner.lock();
                    if inner.signature == signature {
                        inner.resolved = Some(resolved);
                    }
                    drop(inner);
                    let _ = sender.send(Finished::Resolved(key));
                });
            }
            continue;
        };
        if foam.is_none() {
            foam = resolved.foam;
        }
        let focus = state.focus.upgrade().and_then(|part| part.cast::<BasePart>()).map(|part| part.read(|part| part.cframe.position().to_vec3())).unwrap_or(camera);
        let span = BLOCK as f32 * voxel_size;
        let focus_block = (focus / span).floor().as_ivec3();
        let streaming = settings.streaming;
        let anchor = if streaming { focus_block } else { IVec3::ZERO };
        if tracked.wanted_for != Some((signature, anchor)) {
            tracked.wanted = if streaming {
                generate::window_blocks(&settings.space, settings.size, focus, state.streaming_radius, voxel_size)
            } else {
                let mut coords = generate::region_blocks(&settings.space, settings.size, voxel_size);
                generate::sort_nearest(&mut coords, camera, voxel_size);
                coords
            };
            tracked.wanted_for = Some((signature, anchor));
            let wanted: HashSet<IVec3> = tracked.wanted.iter().copied().collect();
            let stale: Vec<IVec3> = {
                let inner = runtime.inner.lock();
                if streaming {
                    inner.owned.iter().copied().filter(|coord| generate::horizontal_distance(*coord, focus, voxel_size) > state.unload_radius.max(state.streaming_radius)).collect()
                } else {
                    inner.owned.iter().copied().filter(|coord| !wanted.contains(coord)).collect()
                }
            };
            if !stale.is_empty() && tracked.unload_at != Some(anchor) {
                tracked.unload_at = Some(anchor);
                streamer.jobs += 1;
                let (runtime, field, sender) = (runtime.clone(), field.clone(), streamer.sender.clone());
                crate::tasks::spawn_blocking(move || {
                    generate::remove(&runtime, &field, stale);
                    let _ = sender.send(Finished::Removed);
                });
            }
        }
        let total = tracked.wanted.len();
        let (finished, batch) = {
            let inner = runtime.inner.lock();
            let finished = tracked.wanted.iter().filter(|coord| inner.done.contains(coord)).count();
            let batch: Vec<IVec3> = if streamer.jobs < MAX_JOBS && finished < total {
                tracked.wanted.iter().copied().filter(|coord| !inner.done.contains(coord) && !tracked.inflight.contains(coord)).take(generate::BATCH).collect()
            } else {
                Vec::new()
            };
            (finished, batch)
        };
        {
            if !batch.is_empty() {
                tracked.active.get_or_insert_with(Instant::now);
                tracked.inflight.extend(batch.iter().copied());
                tracked.jobs += 1;
                streamer.jobs += 1;
                let epoch = runtime.epoch();
                let (runtime, field, sender, resolved): (Arc<GeneratorRuntime>, SharedField, Sender<Finished>, Arc<Resolved>) = (runtime.clone(), field.clone(), streamer.sender.clone(), resolved.clone());
                crate::tasks::spawn_blocking(move || {
                    let results = generate::generate_blocks(&resolved, &batch, voxel_size);
                    generate::apply(&runtime, &field, results, epoch, voxel_size, true);
                    let _ = sender.send(Finished::Batch { key, coords: batch });
                });
            }
        }
        if let Some(started) = tracked.active {
            if finished < total {
                if tracked.progress != finished {
                    tracked.progress = finished;
                    runtime.push_event(GeneratorEvent::Progress { done: finished, total });
                }
            } else if tracked.jobs == 0 {
                tracked.progress = usize::MAX;
                tracked.active = None;
                runtime.push_event(GeneratorEvent::Progress { done: total, total });
                runtime.push_event(GeneratorEvent::Generated { blocks: total, seconds: started.elapsed().as_secs_f32() });
            }
        }
    }
    match foam {
        Some((decay, spread)) => {
            crate::voxel::foam::set_tuning(decay, spread);
            streamer.foam_set = true;
        }
        None if streamer.foam_set => {
            crate::voxel::foam::set_tuning(crate::voxel::foam::DECAY_SECONDS, crate::voxel::foam::SPREAD_RATE);
            streamer.foam_set = false;
        }
        None => {}
    }
    let gone: Vec<usize> = streamer
        .tracked
        .iter()
        .filter(|(key, tracked)| !seen.contains(key) && tracked.weak.upgrade().is_none_or(|instance| !in_data_model(&instance)))
        .map(|(key, _)| *key)
        .collect();
    for key in gone {
        if let Some(tracked) = streamer.tracked.remove(&key) {
            let (runtime, field) = (tracked.runtime, tracked.field);
            crate::tasks::spawn_blocking(move || generate::release(&runtime, &field));
        }
    }
}
