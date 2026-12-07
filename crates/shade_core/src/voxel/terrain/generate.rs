use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use bevy::math::{IVec3, Vec2, Vec3};
use parking_lot::Mutex;
use rayon::prelude::*;

use super::eval::{Clip, HeightImage, PaletteMap, ParamValue, PlanInstance, Scratch, Space, evaluate_block};
use super::grass::GrassSet;
use super::plan::{FAR, TerrainPlan};
use crate::instance::{Instance, WeakInstance};
use crate::voxel::field::{BLOCK, Block, GrassHandle, PaletteEntry, SharedField, SurfaceLook, WaterLook, WaveLayer, WaveSource, WaveSpec};

static GENERATOR_IDS: AtomicU64 = AtomicU64::new(1);
pub const BATCH: usize = 192;

#[derive(Clone, Debug)]
pub struct Settings {
    pub path: PathBuf,
    pub root: Option<PathBuf>,
    pub seed: i32,
    pub space: Space,
    pub size: Vec3,
    pub streaming: bool,
    pub parameters: Vec<(String, ParamValue)>,
}

impl Settings {
    pub fn clip(&self) -> Clip {
        let half = (self.size.abs() * 0.5).max(Vec3::splat(0.5));
        Clip { space: self.space, half: if self.streaming { Vec3::new(f32::INFINITY, half.y, f32::INFINITY) } else { half } }
    }

    pub fn signature(&self, plan: &TerrainPlan, revision: u64, voxel_size: f32) -> u64 {
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        plan.id.hash(&mut hasher);
        revision.hash(&mut hasher);
        self.seed.hash(&mut hasher);
        self.streaming.hash(&mut hasher);
        for value in [self.space.origin.x, self.space.origin.y, self.space.origin.z, self.space.cos, self.space.sin, self.size.x, self.size.y, self.size.z, voxel_size] {
            value.to_bits().hash(&mut hasher);
        }
        for (name, value) in &self.parameters {
            name.hash(&mut hasher);
            match value {
                ParamValue::Unset => 0u8.hash(&mut hasher),
                ParamValue::Values(values) => values.map(f32::to_bits).hash(&mut hasher),
                ParamValue::Material(material) => material.hash(&mut hasher),
            }
        }
        hasher.finish().max(1)
    }
}

#[derive(Clone)]
pub struct Resolved {
    pub instance: Arc<PlanInstance>,
    pub palette: PaletteMap,
    pub grass: Option<Arc<GrassSet>>,
    pub clip: Clip,
    pub signature: u64,
    pub foam: Option<(f32, f32)>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum GeneratorEvent {
    Progress { done: usize, total: usize },
    Generated { blocks: usize, seconds: f32 },
}

#[derive(Default)]
pub struct RuntimeInner {
    pub owned: HashSet<IVec3>,
    pub done: HashSet<IVec3>,
    pub slots: Vec<u8>,
    pub signature: u64,
    pub resolved: Option<Arc<Resolved>>,
    pub cleared: bool,
    pub field: Option<SharedField>,
}

pub struct GeneratorRuntime {
    pub id: u64,
    epoch: AtomicU64,
    pub inner: Mutex<RuntimeInner>,
    events: Mutex<Vec<GeneratorEvent>>,
}

impl Default for GeneratorRuntime {
    fn default() -> Self {
        Self { id: GENERATOR_IDS.fetch_add(1, Ordering::Relaxed), epoch: AtomicU64::new(1), inner: Mutex::new(RuntimeInner::default()), events: Mutex::new(Vec::new()) }
    }
}

impl GeneratorRuntime {
    pub fn epoch(&self) -> u64 {
        self.epoch.load(Ordering::Acquire)
    }

    pub fn bump(&self) -> u64 {
        self.epoch.fetch_add(1, Ordering::AcqRel) + 1
    }

    pub fn push_event(&self, event: GeneratorEvent) {
        let mut events = self.events.lock();
        if let (GeneratorEvent::Progress { .. }, Some(GeneratorEvent::Progress { .. })) = (&event, events.last()) {
            events.pop();
        }
        events.push(event);
    }

    pub fn take_events(&self) -> Vec<GeneratorEvent> {
        std::mem::take(&mut *self.events.lock())
    }

    pub fn owned_count(&self) -> usize {
        self.inner.lock().owned.len()
    }

    pub fn adopt(&self, signature: u64) -> u64 {
        let mut inner = self.inner.lock();
        if inner.signature == signature {
            return self.epoch();
        }
        inner.signature = signature;
        inner.done.clear();
        inner.resolved = None;
        drop(inner);
        self.bump()
    }
}

#[derive(Default)]
pub struct RuntimeSlot(pub Arc<GeneratorRuntime>);

pub fn runtime_of(generator: &Instance) -> Arc<GeneratorRuntime> {
    generator.with_extra(|slot: &mut RuntimeSlot| slot.0.clone())
}

pub fn material_names(plan: &TerrainPlan, parameters: &[(String, ParamValue)]) -> Vec<String> {
    let mut names: Vec<String> = plan.materials.iter().map(|material| material.name.clone()).chain(plan.water_bodies.iter().map(|body| body.material.clone())).chain(plan.grass.iter().map(|layer| layer.material.clone())).collect();
    names.extend(parameters.iter().filter_map(|(_, value)| if let ParamValue::Material(name) = value { Some(name.clone()) } else { None }));
    names.retain(|name| !name.is_empty());
    names.sort();
    names.dedup();
    names
}

fn named_material(root: &Instance, name: &str) -> Option<Instance> {
    root.cached_descendants().iter().find(|candidate| candidate.class_name() == "Material" && candidate.name() == name).cloned()
}

pub fn find_materials(generator: &Instance, names: &[String]) -> HashMap<String, WeakInstance> {
    let mut found = HashMap::new();
    if names.is_empty() {
        return found;
    }
    let game = generator.ancestors().last();
    let service = game.as_ref().and_then(|game| game.find_first_child_of_class("VoxelService"));
    for name in names {
        let material = named_material(generator, name).or_else(|| service.as_ref().and_then(|service| named_material(service, name))).or_else(|| game.as_ref().and_then(|game| named_material(game, name)));
        if let Some(material) = material {
            found.insert(name.clone(), WeakInstance::from(Some(&material)));
        }
    }
    found
}

pub fn load_image(root: Option<&Path>, path: &str, channel: u8) -> Option<Arc<HeightImage>> {
    let root = root?;
    let full = root.join(path);
    let bytes = crate::pack::read(&full).ok()?;
    HeightImage::decode(&bytes, channel).ok().map(Arc::new)
}

fn srgb(values: [f32; 3]) -> [f32; 3] {
    values.map(|value| value.clamp(0.0, 1.0))
}

pub fn palette_entries(instance: &PlanInstance, materials: &HashMap<String, WeakInstance>, grass: Option<&Arc<GrassSet>>, owner: u64) -> Vec<PaletteEntry> {
    let plan = &instance.plan;
    let grass = grass.map(|set| GrassHandle(set.clone()));
    let mut entries = Vec::with_capacity(instance.material_count() + plan.water_bodies.len());
    for material in &plan.materials {
        entries.push(PaletteEntry {
            material: materials.get(&material.name).cloned().unwrap_or_default(),
            can_collide: material.can_collide,
            surface: Some(SurfaceLook {
                color: srgb(instance.vector(material.color)),
                roughness: instance.scalar(material.roughness).clamp(0.0, 1.0),
                metalness: instance.scalar(material.metalness).clamp(0.0, 1.0),
                repeat: instance.scalar(material.repeat).max(0.01),
                color_map: material.color_map.clone(),
            }),
            grass: grass.clone(),
            owner,
            ..PaletteEntry::default()
        });
    }
    for name in &instance.extra_materials {
        entries.push(PaletteEntry { material: materials.get(name).cloned().unwrap_or_default(), grass: grass.clone(), owner, ..PaletteEntry::default() });
    }
    for body in &plan.water_bodies {
        let layers: Vec<WaveLayer> = body
            .waves
            .iter()
            .map(|wave| {
                let direction = instance.vector(wave.direction);
                WaveLayer {
                    amplitude: instance.scalar(wave.amplitude).clamp(0.0, 100.0),
                    wavelength: instance.scalar(wave.wavelength).clamp(0.1, 10000.0),
                    speed: instance.scalar(wave.speed).clamp(-1000.0, 1000.0),
                    direction: Vec2::new(direction[0], direction[2]),
                    choppiness: instance.scalar(wave.choppiness).clamp(0.0, 1.0),
                    detail: instance.scalar(wave.detail).round().clamp(1.0, crate::voxel::field::MAX_WAVE_DETAIL as f32) as u32,
                    phase: instance.scalar(wave.phase),
                }
            })
            .collect();
        let look = body.look.as_ref().map(|look| WaterLook {
            shallow: srgb(instance.vector(look.shallow)),
            deep: srgb(instance.vector(look.deep)),
            clarity: instance.scalar(look.clarity).max(0.0),
            whitecaps: instance.scalar(look.whitecaps).max(0.0),
            shore_foam: instance.scalar(look.shore_foam).max(0.0),
            ripples: instance.scalar(look.ripples).max(0.0),
            scatter: instance.scalar(look.scatter).max(0.0),
            reflectance: instance.scalar(look.reflectance).clamp(0.0, 1.0),
            foam_color: srgb(instance.vector(look.foam_color)),
        });
        entries.push(PaletteEntry {
            material: materials.get(&body.material).cloned().unwrap_or_default(),
            wave: WaveSpec::from_layers(&layers),
            can_collide: false,
            water: true,
            wave_sources: layers.iter().map(|layer| WaveSource::Layer(*layer)).collect(),
            surface: Some(SurfaceLook { color: srgb(instance.vector(body.color)), roughness: instance.scalar(body.roughness).clamp(0.0, 1.0), metalness: 0.0, repeat: 1.0, color_map: String::new() }),
            water_look: look,
            owner,
            ..PaletteEntry::default()
        });
    }
    entries
}

pub fn resolve(runtime: &GeneratorRuntime, field: &SharedField, plan: Arc<TerrainPlan>, settings: &Settings, materials: &HashMap<String, WeakInstance>, signature: u64) -> Arc<Resolved> {
    let root = settings.root.clone();
    let channels: Vec<u8> = plan.images.iter().map(|image| image.channel).collect();
    let paths: Vec<String> = plan.images.iter().map(|image| image.path.clone()).collect();
    let instance = Arc::new(PlanInstance::new(plan.clone(), settings.seed, &settings.parameters, settings.space, |path| {
        let channel = paths.iter().position(|candidate| candidate == path).map(|index| channels[index]).unwrap_or(0);
        load_image(root.as_deref(), path, channel)
    }));
    let grass = GrassSet::build(instance.clone(), materials);
    let entries = palette_entries(&instance, materials, grass.as_ref(), runtime.id);
    let material_count = instance.material_count();
    let mut ids = Vec::with_capacity(entries.len());
    {
        let mut field = field.write();
        let mut inner = runtime.inner.lock();
        for (index, entry) in entries.into_iter().enumerate() {
            match inner.slots.get(index).copied() {
                Some(slot) => {
                    field.set_palette(slot, entry);
                    ids.push(slot);
                }
                None => {
                    let slot = field.reserve_palette(entry).unwrap_or(0);
                    if slot != 0 {
                        inner.slots.push(slot);
                    }
                    ids.push(slot);
                }
            }
        }
        while inner.slots.len() > ids.len() {
            if let Some(slot) = inner.slots.pop() {
                field.release_palette(slot);
            }
        }
    }
    let palette = PaletteMap { materials: ids[..material_count].to_vec(), water: ids[material_count..].to_vec() };
    let foam = plan.foam.as_ref().map(|foam| (instance.scalar(foam.decay), instance.scalar(foam.spread)));
    Arc::new(Resolved { instance, palette, grass, clip: settings.clip(), signature, foam })
}

pub fn evaluate(resolved: &Resolved, coord: IVec3, voxel_size: f32, scratch: &mut Scratch) -> Option<Block> {
    evaluate_block(&resolved.instance, coord, voxel_size, &resolved.palette, &resolved.clip, scratch)
}

pub fn generate_blocks(resolved: &Resolved, coords: &[IVec3], voxel_size: f32) -> Vec<(IVec3, Option<Block>)> {
    coords.par_iter().map_init(Scratch::new, |scratch, coord| (*coord, evaluate(resolved, *coord, voxel_size, scratch))).collect()
}

pub fn generate_serial(resolved: &Resolved, coords: &[IVec3], voxel_size: f32) -> Vec<(IVec3, Option<Block>)> {
    let mut scratch = Scratch::new();
    coords.iter().map(|coord| (*coord, evaluate(resolved, *coord, voxel_size, &mut scratch))).collect()
}

pub fn apply(runtime: &GeneratorRuntime, field: &SharedField, results: Vec<(IVec3, Option<Block>)>, epoch: u64, voxel_size: f32, force: bool) -> bool {
    let mut guard = field.write();
    if runtime.epoch() != epoch || guard.voxel_size() != voxel_size {
        return false;
    }
    {
        let mut inner = runtime.inner.lock();
        for (coord, block) in &results {
            if block.is_some() {
                inner.owned.insert(*coord);
            } else {
                inner.owned.remove(coord);
            }
            inner.done.insert(*coord);
        }
    }
    guard.apply_blocks(results, force);
    true
}

pub fn remove(runtime: &GeneratorRuntime, field: &SharedField, coords: Vec<IVec3>) {
    let mut guard = field.write();
    {
        let mut inner = runtime.inner.lock();
        for coord in &coords {
            inner.owned.remove(coord);
            inner.done.remove(coord);
        }
    }
    guard.apply_blocks(coords.into_iter().map(|coord| (coord, None)).collect(), false);
}

pub fn clear(runtime: &GeneratorRuntime, field: &SharedField) -> usize {
    runtime.bump();
    let owned: Vec<IVec3> = {
        let mut inner = runtime.inner.lock();
        inner.done.clear();
        inner.cleared = true;
        inner.owned.drain().collect()
    };
    let count = owned.len();
    let mut guard = field.write();
    guard.apply_blocks(owned.into_iter().map(|coord| (coord, None)).collect(), false);
    count
}

pub fn release(runtime: &GeneratorRuntime, field: &SharedField) {
    clear(runtime, field);
    let slots = {
        let mut inner = runtime.inner.lock();
        inner.cleared = false;
        inner.signature = 0;
        inner.resolved = None;
        std::mem::take(&mut inner.slots)
    };
    let mut guard = field.write();
    for slot in slots {
        guard.release_palette(slot);
    }
}

fn block_span(voxel_size: f32) -> f32 {
    BLOCK as f32 * voxel_size
}

pub fn region_blocks(space: &Space, size: Vec3, voxel_size: f32) -> Vec<IVec3> {
    let half = size.abs() * 0.5;
    let mut low = Vec3::splat(f32::MAX);
    let mut high = Vec3::splat(f32::MIN);
    for corner in 0..8 {
        let local = Vec3::new(if corner & 1 == 0 { -half.x } else { half.x }, if corner & 2 == 0 { -half.y } else { half.y }, if corner & 4 == 0 { -half.z } else { half.z });
        let world = space.world(local);
        low = low.min(world);
        high = high.max(world);
    }
    blocks_between(low - Vec3::splat(voxel_size * 2.0), high + Vec3::splat(voxel_size * 2.0), voxel_size)
}

pub fn blocks_between(low: Vec3, high: Vec3, voxel_size: f32) -> Vec<IVec3> {
    let span = block_span(voxel_size);
    let (low, high) = ((low / span).floor().as_ivec3(), (high / span).floor().as_ivec3());
    let mut coords = Vec::new();
    if (high - low).max_element() > 4096 {
        return coords;
    }
    for z in low.z..=high.z {
        for y in low.y..=high.y {
            for x in low.x..=high.x {
                coords.push(IVec3::new(x, y, z));
            }
        }
    }
    coords
}

pub fn window_blocks(space: &Space, size: Vec3, focus: Vec3, radius: f32, voxel_size: f32) -> Vec<IVec3> {
    let span = block_span(voxel_size);
    let half = size.y.abs() * 0.5;
    let bottom = ((space.origin.y - half - voxel_size * 2.0) / span).floor() as i32;
    let top = ((space.origin.y + half + voxel_size * 2.0) / span).floor() as i32;
    let reach = (radius / span).ceil() as i32 + 1;
    let center = (Vec2::new(focus.x, focus.z) / span).floor().as_ivec2();
    let mut columns = Vec::new();
    for z in center.y - reach..=center.y + reach {
        for x in center.x - reach..=center.x + reach {
            let middle = (Vec2::new(x as f32, z as f32) + Vec2::splat(0.5)) * span;
            let distance = middle.distance(Vec2::new(focus.x, focus.z));
            if distance <= radius + span * 0.71 {
                columns.push((distance, x, z));
            }
        }
    }
    columns.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut coords = Vec::with_capacity(columns.len() * (top - bottom + 1).max(0) as usize);
    for (_, x, z) in columns {
        for y in bottom..=top {
            coords.push(IVec3::new(x, y, z));
        }
    }
    coords
}

pub fn horizontal_distance(coord: IVec3, focus: Vec3, voxel_size: f32) -> f32 {
    let span = block_span(voxel_size);
    let middle = (Vec2::new(coord.x as f32, coord.z as f32) + Vec2::splat(0.5)) * span;
    middle.distance(Vec2::new(focus.x, focus.z))
}

pub fn sort_nearest(coords: &mut [IVec3], focus: Vec3, voxel_size: f32) {
    let span = block_span(voxel_size);
    coords.sort_by(|a, b| {
        let distance = |coord: &IVec3| ((coord.as_vec3() + Vec3::splat(0.5)) * span).distance_squared(focus);
        distance(a).total_cmp(&distance(b))
    });
}

pub fn far() -> f32 {
    FAR
}

pub struct Request {
    pub region: Option<(Space, Vec3)>,
    pub focus: Option<Vec3>,
    pub radius: f32,
}

pub fn prepare(generator: &Instance, runtime: &Arc<GeneratorRuntime>, field: &SharedField, settings: &Settings) -> Result<(Arc<Resolved>, u64, f32), String> {
    let (plan, revision) = super::plans::load_blocking(&settings.path).map_err(|error| error.message)?;
    let voxel_size = field.read().voxel_size();
    let signature = settings.signature(&plan, revision, voxel_size);
    let epoch = runtime.adopt(signature);
    let existing = runtime.inner.lock().resolved.clone().filter(|resolved| resolved.signature == signature);
    let resolved = match existing {
        Some(resolved) => resolved,
        None => {
            let materials = find_materials(generator, &material_names(&plan, &settings.parameters));
            let resolved = resolve(runtime, field, plan, settings, &materials, signature);
            let mut inner = runtime.inner.lock();
            if inner.signature == signature {
                inner.resolved = Some(resolved.clone());
            }
            resolved
        }
    };
    Ok((resolved, epoch, voxel_size))
}

pub fn generate_now(generator: &Instance, runtime: &Arc<GeneratorRuntime>, field: &SharedField, settings: &Settings, request: Request) -> Result<usize, String> {
    let started = std::time::Instant::now();
    let (resolved, epoch, voxel_size) = prepare(generator, runtime, field, settings)?;
    runtime.inner.lock().cleared = false;
    let (resolved, mut coords) = match request.region {
        Some((space, size)) => {
            let mut clipped = (*resolved).clone();
            clipped.clip = Clip { space, half: (size.abs() * 0.5).max(Vec3::splat(0.5)) };
            (Arc::new(clipped), region_blocks(&space, size, voxel_size))
        }
        None if settings.streaming => (resolved, window_blocks(&settings.space, settings.size, request.focus.unwrap_or(settings.space.origin), request.radius, voxel_size)),
        None => (resolved, region_blocks(&settings.space, settings.size, voxel_size)),
    };
    sort_nearest(&mut coords, request.focus.unwrap_or(settings.space.origin), voxel_size);
    let total = coords.len();
    let mut finished = 0;
    for batch in coords.chunks(BATCH) {
        let results = generate_blocks(&resolved, batch, voxel_size);
        if !apply(runtime, field, results, epoch, voxel_size, true) {
            return Err(String::from("generation was replaced by a newer one before it finished"));
        }
        finished += batch.len();
        runtime.push_event(GeneratorEvent::Progress { done: finished, total });
    }
    runtime.push_event(GeneratorEvent::Generated { blocks: total, seconds: started.elapsed().as_secs_f32() });
    Ok(total)
}
