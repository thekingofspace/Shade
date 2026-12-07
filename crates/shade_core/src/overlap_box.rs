use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock};

use bevy::math::{Vec2, Vec3};
use parking_lot::{Mutex, RwLock};

use crate::datatypes::{CFrame, Color3};
use crate::enums::LayerShape;
use crate::instance::overlap::{OVERLAP_BOX, box_state, is_layer, is_overlap_box, layer_region, layer_state};
use crate::instance::{Instance, WeakInstance};

pub const MAX_BOXES: usize = 64;
pub const MAX_REGIONS: usize = 64;
pub const BASE: u16 = 0;
pub const HIDDEN: u16 = u16::MAX;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct LayerKey {
    pub slot: u16,
    pub code: u16,
}

impl LayerKey {
    pub fn is_base(self) -> bool {
        self.code == BASE
    }
}

#[derive(Clone, Debug)]
pub struct Region {
    pub layer: WeakInstance,
    pub slot: u16,
    pub code: u16,
    pub cframe: CFrame,
    pub half: Vec3,
    pub shape: LayerShape,
    pub priority: f32,
    pub sibling: usize,
    pub edge_width: f32,
    pub edge_color: Color3,
    pub edge_glow: f32,
    pub edge_feather: bool,
    pub edge_shader: String,
}

fn ellipse(point: Vec2, radii: Vec2) -> f32 {
    let radii = radii.max(Vec2::splat(1.0e-4));
    let k0 = (point / radii).length();
    let k1 = (point / (radii * radii)).length();
    if k1 <= 1.0e-12 { -radii.min_element() } else { k0 * (k0 - 1.0) / k1 }
}

pub fn shape_distance(shape: LayerShape, local: Vec3, half: Vec3) -> f32 {
    let half = half.max(Vec3::splat(1.0e-4));
    match shape {
        LayerShape::Box => {
            let outside = local.abs() - half;
            outside.max(Vec3::ZERO).length() + outside.max_element().min(0.0)
        }
        LayerShape::Sphere => {
            if (half.x - half.y).abs() < 1.0e-4 && (half.y - half.z).abs() < 1.0e-4 {
                return local.length() - half.x;
            }
            let k0 = (local / half).length();
            let k1 = (local / (half * half)).length();
            if k1 <= 1.0e-12 { -half.min_element() } else { k0 * (k0 - 1.0) / k1 }
        }
        LayerShape::Cylinder => {
            let radial = ellipse(Vec2::new(local.x, local.z), Vec2::new(half.x, half.z));
            let vertical = local.y.abs() - half.y;
            let outside = Vec2::new(radial, vertical);
            outside.max(Vec2::ZERO).length() + outside.max_element().min(0.0)
        }
    }
}

pub fn claim(distance: f32, band: f32) -> f32 {
    if band > 0.0 {
        let t = ((distance + band) / (2.0 * band)).clamp(0.0, 1.0);
        1.0 - t * t * (3.0 - 2.0 * t)
    } else if distance < 0.0 {
        1.0
    } else {
        0.0
    }
}

impl Region {
    pub fn band(&self) -> f32 {
        self.edge_width.max(0.0) * 0.5
    }

    pub fn local(&self, point: Vec3) -> Vec3 {
        self.cframe.rotation.transpose() * (point - self.cframe.position)
    }

    pub fn distance(&self, point: Vec3) -> f32 {
        shape_distance(self.shape, self.local(point), self.half)
    }

    pub fn contains(&self, point: Vec3) -> bool {
        self.distance(point) < 0.0
    }
}

#[derive(Clone, Debug)]
pub struct BoxEntry {
    pub instance: WeakInstance,
    pub slot: u16,
    pub clip_collisions: bool,
    pub base: WeakInstance,
    pub order: Vec<usize>,
}

#[derive(Debug, Default)]
pub struct Snapshot {
    epoch: u64,
    structure: u64,
    pub boxes: Vec<BoxEntry>,
    pub regions: Vec<Region>,
    by_slot: HashMap<u16, usize>,
    by_box: HashMap<usize, usize>,
    keys: HashMap<usize, LayerKey>,
    pub style: u64,
}

impl Snapshot {
    pub fn is_empty(&self) -> bool {
        self.boxes.is_empty()
    }

    pub fn box_entry(&self, slot: u16) -> Option<&BoxEntry> {
        self.by_slot.get(&slot).and_then(|index| self.boxes.get(*index))
    }

    pub fn box_of(&self, overlap: &Instance) -> Option<&BoxEntry> {
        self.by_box.get(&overlap.ptr_id()).and_then(|index| self.boxes.get(*index))
    }

    pub fn ordered(&self, slot: u16) -> impl Iterator<Item = &Region> {
        self.box_entry(slot).into_iter().flat_map(|entry| entry.order.iter().map(|index| &self.regions[*index]))
    }

    pub fn owner(&self, slot: u16, point: Vec3) -> u16 {
        self.ordered(slot).find(|region| region.contains(point)).map_or(BASE, |region| region.code)
    }

    pub fn visible(&self, key: LayerKey, point: Vec3) -> bool {
        key.code != HIDDEN && self.owner(key.slot, point) == key.code
    }

    pub fn weight(&self, key: LayerKey, point: Vec3) -> f32 {
        if key.code == HIDDEN {
            return 0.0;
        }
        let mut remaining = 1.0;
        for region in self.ordered(key.slot) {
            let claim = claim(region.distance(point), region.band());
            if region.code == key.code {
                return remaining * claim;
            }
            remaining *= 1.0 - claim;
            if remaining <= 0.0 {
                return 0.0;
            }
        }
        if key.code == BASE { remaining } else { 0.0 }
    }

    pub fn layer_key(&self, layer: &Instance) -> Option<LayerKey> {
        self.keys.get(&layer.ptr_id()).copied()
    }

    pub fn part_key(&self, part: &Instance) -> Option<LayerKey> {
        if self.keys.is_empty() {
            return None;
        }
        let layer = part.ancestors().find(is_layer)?;
        self.layer_key(&layer)
    }

    pub fn clips_collisions(&self, key: LayerKey) -> bool {
        self.box_entry(key.slot).is_some_and(|entry| entry.clip_collisions)
    }

    pub fn region(&self, key: LayerKey) -> Option<&Region> {
        self.box_entry(key.slot)?;
        self.regions.iter().find(|region| region.slot == key.slot && region.code == key.code)
    }

    pub fn layer_at(&self, overlap: &Instance, point: Vec3) -> Option<Instance> {
        let entry = self.box_of(overlap)?;
        let code = self.owner(entry.slot, point);
        if code == BASE {
            return entry.base.upgrade();
        }
        self.ordered(entry.slot).find(|region| region.code == code).and_then(|region| region.layer.upgrade())
    }
}

#[derive(Default)]
struct Slots {
    taken: HashMap<usize, (WeakInstance, u16)>,
    free: Vec<u16>,
    next: u16,
}

impl Slots {
    fn get(&mut self, instance: &Instance, cap: usize) -> Option<u16> {
        if let Some((weak, slot)) = self.taken.get(&instance.ptr_id())
            && weak.upgrade().as_ref() == Some(instance)
        {
            return Some(*slot);
        }
        let slot = match self.free.pop() {
            Some(slot) => slot,
            None if (self.next as usize) < cap => {
                self.next += 1;
                self.next - 1
            }
            None => return None,
        };
        self.taken.insert(instance.ptr_id(), (instance.downgrade(), slot));
        Some(slot)
    }

    fn keep(&mut self, alive: &HashSet<usize>) {
        let free = &mut self.free;
        self.taken.retain(|key, (weak, slot)| {
            let keep = alive.contains(key) && weak.is_alive();
            if !keep {
                free.push(*slot);
            }
            keep
        });
        free.sort_unstable_by(|a, b| b.cmp(a));
    }
}

struct Registry {
    tracked: Vec<WeakInstance>,
    boxes: Slots,
    regions: Slots,
    warned: bool,
}

static EPOCH: AtomicU64 = AtomicU64::new(1);
static TRACKED: LazyLock<Mutex<Registry>> = LazyLock::new(|| Mutex::new(Registry { tracked: Vec::new(), boxes: Slots::default(), regions: Slots::default(), warned: false }));
static SNAPSHOT: LazyLock<RwLock<Arc<Snapshot>>> = LazyLock::new(|| RwLock::new(Arc::new(Snapshot::default())));

pub fn track(instance: &Instance) {
    if is_overlap_box(instance) {
        let mut registry = TRACKED.lock();
        if registry.tracked.len() > 64 && registry.tracked.len().is_power_of_two() {
            registry.tracked.retain(WeakInstance::is_alive);
        }
        registry.tracked.push(instance.downgrade());
    }
    written();
}

pub fn written() {
    EPOCH.fetch_add(1, Ordering::AcqRel);
}

pub fn epoch() -> u64 {
    EPOCH.load(Ordering::Acquire)
}

pub fn active() -> bool {
    OVERLAP_BOX.meta.live() > 0
}

pub fn snapshot() -> Arc<Snapshot> {
    if !active() {
        let current = SNAPSHOT.read().clone();
        if current.is_empty() {
            return current;
        }
    }
    let epoch = epoch();
    let structure = crate::instance::structure_revision();
    {
        let current = SNAPSHOT.read();
        if current.epoch == epoch && current.structure == structure {
            return current.clone();
        }
    }
    let mut registry = TRACKED.lock();
    {
        let current = SNAPSHOT.read();
        if current.epoch == epoch && current.structure == structure {
            return current.clone();
        }
    }
    let fresh = Arc::new(build(&mut registry, epoch, structure));
    *SNAPSHOT.write() = fresh.clone();
    fresh
}

pub fn part_key(part: &Instance) -> Option<LayerKey> {
    if !active() {
        return None;
    }
    snapshot().part_key(part)
}

fn in_game(instance: &Instance) -> bool {
    !instance.is_destroyed() && instance.root().is_data_model()
}

fn build(registry: &mut Registry, epoch: u64, structure: u64) -> Snapshot {
    registry.tracked.retain(WeakInstance::is_alive);
    let mut snapshot = Snapshot { epoch, structure, ..Snapshot::default() };
    let mut alive_boxes = HashSet::new();
    let mut alive_regions = HashSet::new();
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    let mut overflow = false;
    let boxes: Vec<Instance> = registry.tracked.iter().filter_map(WeakInstance::upgrade).filter(in_game).collect();
    for overlap in boxes {
        let Some(settings) = box_state(&overlap) else {
            continue;
        };
        if !settings.enabled {
            continue;
        }
        let Some(slot) = registry.boxes.get(&overlap, MAX_BOXES) else {
            overflow = true;
            continue;
        };
        alive_boxes.insert(overlap.ptr_id());
        let mut entry = BoxEntry { instance: overlap.downgrade(), slot, clip_collisions: settings.clip_collisions, base: WeakInstance::new(), order: Vec::new() };
        let mut cuts = Vec::new();
        for (sibling, layer) in overlap.children().into_iter().enumerate() {
            let Some(state) = layer_state(&layer) else {
                continue;
            };
            if state.base && entry.base.upgrade().is_none() {
                entry.base = layer.downgrade();
                snapshot.keys.insert(layer.ptr_id(), LayerKey { slot, code: BASE });
                (layer.ptr_id(), slot, BASE).hash(&mut hasher);
                continue;
            }
            let code = match registry.regions.get(&layer, MAX_REGIONS) {
                Some(index) => {
                    alive_regions.insert(layer.ptr_id());
                    index + 1
                }
                None => {
                    overflow = true;
                    HIDDEN
                }
            };
            snapshot.keys.insert(layer.ptr_id(), LayerKey { slot, code });
            (layer.ptr_id(), slot, code).hash(&mut hasher);
            if code == HIDDEN {
                continue;
            }
            let cframe = layer_region(&layer).unwrap_or(CFrame::IDENTITY);
            cuts.push(snapshot.regions.len());
            snapshot.regions.push(Region {
                layer: layer.downgrade(),
                slot,
                code,
                cframe,
                half: state.size.to_vec3() * 0.5,
                shape: state.shape,
                priority: state.priority,
                sibling,
                edge_width: state.edge_width,
                edge_color: state.edge_color,
                edge_glow: state.edge_glow,
                edge_feather: state.edge_feather,
                edge_shader: state.edge_shader.trim().to_string(),
            });
        }
        cuts.sort_by(|a, b| {
            let (a, b) = (&snapshot.regions[*a], &snapshot.regions[*b]);
            b.priority.total_cmp(&a.priority).then(b.sibling.cmp(&a.sibling))
        });
        entry.order = cuts;
        snapshot.by_slot.insert(slot, snapshot.boxes.len());
        snapshot.by_box.insert(overlap.ptr_id(), snapshot.boxes.len());
        snapshot.boxes.push(entry);
    }
    registry.boxes.keep(&alive_boxes);
    registry.regions.keep(&alive_regions);
    if overflow && !registry.warned {
        registry.warned = true;
        bevy::log::warn!("OverlapBox limit reached: at most {MAX_BOXES} enabled OverlapBoxes and {MAX_REGIONS} cut-out layers are active at once; extra cut-out layers are hidden");
    }
    snapshot.style = hasher.finish();
    snapshot
}

fn direct_layer_at(overlap: &Instance, point: Vec3) -> Option<Instance> {
    let mut base = None;
    let mut cuts: Vec<(f32, usize, Instance, Region)> = Vec::new();
    let enabled = box_state(overlap)?.enabled;
    for (sibling, layer) in overlap.children().into_iter().enumerate() {
        let Some(state) = layer_state(&layer) else {
            continue;
        };
        if state.base {
            base.get_or_insert(layer);
            continue;
        }
        if !enabled {
            continue;
        }
        let region = Region {
            layer: layer.downgrade(),
            slot: 0,
            code: 1,
            cframe: layer_region(&layer).unwrap_or(CFrame::IDENTITY),
            half: state.size.to_vec3() * 0.5,
            shape: state.shape,
            priority: state.priority,
            sibling,
            edge_width: state.edge_width,
            edge_color: state.edge_color,
            edge_glow: state.edge_glow,
            edge_feather: state.edge_feather,
            edge_shader: String::new(),
        };
        cuts.push((state.priority, sibling, layer, region));
    }
    cuts.sort_by(|a, b| b.0.total_cmp(&a.0).then(b.1.cmp(&a.1)));
    cuts.into_iter().find(|(_, _, _, region)| region.contains(point)).map(|(_, _, layer, _)| layer).or(base)
}

pub fn layer_at(overlap: &Instance, point: Vec3) -> Option<Instance> {
    let snapshot = snapshot();
    if snapshot.box_of(overlap).is_some() {
        return snapshot.layer_at(overlap, point);
    }
    direct_layer_at(overlap, point)
}

pub fn layer_contains(layer: &Instance, point: Vec3) -> bool {
    let (Some(state), Some(cframe)) = (layer_state(layer), layer_region(layer)) else {
        return false;
    };
    let local = cframe.rotation.transpose() * (point - cframe.position);
    shape_distance(state.shape, local, state.size.to_vec3() * 0.5) < 0.0
}

pub fn point_visible(part: &Instance, point: Vec3) -> bool {
    if !active() {
        return true;
    }
    let snapshot = snapshot();
    match snapshot.part_key(part) {
        Some(key) => snapshot.visible(key, point),
        None => true,
    }
}

#[cfg(test)]
pub(crate) static STYLE_GUARD: RwLock<()> = RwLock::new(());

#[cfg(test)]
mod tests;
