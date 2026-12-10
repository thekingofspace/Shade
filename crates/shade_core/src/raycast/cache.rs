use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Weak};

use bevy::math::Vec3;
use parking_lot::Mutex;

use super::bvh::{Aabb, Bvh, Leaf, MAX_DEPTH};
use super::{EPSILON, FlagMask, Listed, RayFilter, RayHit, UNION, intersect_clipped, mesh_bounds, sphere_reachable, state_flags};
use crate::datatypes::{CFrame, Vector3};
use crate::enums::PartShape;
use crate::instance::classes::WorkspaceState;
use crate::instance::parts::BASE_PART;
use crate::instance::{BasePart, ClassHandle, Instance, WeakInstance};
use crate::mesh::MeshData;

const SYNC_BUILD: usize = 4096;
const MARGIN: f32 = 4e-6;
const SUBTREE_BUDGET: usize = 512;
const MEMOS: usize = 8;
pub(crate) const NONE: u32 = u32::MAX;

#[derive(Clone, Debug)]
pub(crate) struct Entry {
    pub part: Option<BasePart>,
    pub revision: u64,
    pub order: u32,
    pub flags: u8,
    pub hot: bool,
    pub moved: bool,
    pub shape: PartShape,
    pub cframe: CFrame,
    pub size: Vector3,
    pub center: Vector3,
    pub radius: f32,
    pub mesh: Option<Arc<str>>,
    pub clip: Option<crate::overlap_box::LayerKey>,
}

impl Entry {
    fn read(part: BasePart, order: u32) -> Self {
        let union = part.class_name() == "Union";
        let mut entry = part.read(|state| Self {
            part: None,
            revision: part.instance().revision(),
            order,
            flags: state_flags(union, state),
            hot: true,
            moved: false,
            shape: state.shape,
            cframe: state.cframe,
            size: state.size,
            center: Vector3::from_vec3(state.cframe.position),
            radius: state.size.magnitude() * 0.5,
            mesh: (!state.mesh_id.is_empty()).then(|| Arc::from(state.mesh_id.as_str())),
            clip: None,
        });
        entry.part = Some(part);
        entry
    }

    fn refresh(&mut self) {
        let Some(part) = self.part.clone() else {
            return;
        };
        let union = self.flags & UNION != 0;
        let before = (self.bounds(), self.mesh.is_some());
        let known = self.mesh.take();
        part.read(|state| {
            self.revision = part.instance().revision();
            self.flags = state_flags(union, state);
            self.shape = state.shape;
            self.cframe = state.cframe;
            self.size = state.size;
            self.center = Vector3::from_vec3(state.cframe.position);
            self.radius = state.size.magnitude() * 0.5;
            self.mesh = match known {
                _ if state.mesh_id.is_empty() => None,
                Some(known) if *known == *state.mesh_id => Some(known),
                _ => Some(Arc::from(state.mesh_id.as_str())),
            };
        });
        if (self.bounds(), self.mesh.is_some()) != before {
            self.moved = true;
        }
    }

    pub(crate) fn bounds(&self) -> Option<Aabb> {
        let center = self.center.to_vec3();
        let reach = self.radius + MARGIN * (self.radius + center.abs().max_element() + 1.0);
        let bounds = Aabb::around(center, reach);
        bounds.is_finite().then_some(bounds)
    }

    fn leaf(&self, slot: u32) -> Option<Leaf> {
        let bounds = self.bounds()?;
        let fat = if self.moved { 1.0 + self.radius * 0.5 } else { 0.0 };
        let bounds = Aabb { min: bounds.min - Vec3::splat(fat), max: bounds.max + Vec3::splat(fat) };
        bounds.is_finite().then_some(Leaf { slot, bounds, loose: self.mesh.is_some() })
    }
}

struct Memo {
    listed: Vec<(usize, WeakInstance)>,
    structure: u64,
    slots: Option<Arc<Vec<u32>>>,
}

#[derive(Default)]
struct Cache {
    structure: Option<u64>,
    parts: Option<u64>,
    ordered: Vec<(usize, u32)>,
    slots: HashMap<usize, u32>,
    entries: Arc<Vec<Entry>>,
    tree: Arc<Bvh>,
    hot: Arc<Vec<u32>>,
    resting: usize,
    dead: usize,
    building: Option<Arc<Mutex<Option<Bvh>>>>,
    generation: u64,
    memos: Vec<Memo>,
    gpu: Option<Arc<GpuScene>>,
    clip_stamp: Option<(u64, u64)>,
    clipped: usize,
    overlap: Option<Arc<crate::overlap_box::Snapshot>>,
    excluded: Option<(u64, Arc<HashSet<usize>>)>,
}

#[derive(Default)]
pub struct RayCacheSlot(Arc<Mutex<Cache>>);

impl Clone for RayCacheSlot {
    fn clone(&self) -> Self {
        Self::default()
    }
}

impl std::fmt::Debug for RayCacheSlot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("RayCacheSlot")
    }
}

fn slot_of(workspace: &Instance) -> Option<Arc<Mutex<Cache>>> {
    workspace.with_state(|state: &WorkspaceState| state.rays.0.clone())
}

fn subtree(instances: &[Instance], budget: Option<usize>) -> Option<Vec<Instance>> {
    let mut found = Vec::new();
    let mut stack: Vec<Instance> = instances.to_vec();
    while let Some(next) = stack.pop() {
        if budget.is_some_and(|budget| found.len() + stack.len() >= budget) {
            return None;
        }
        stack.extend(next.children());
        found.push(next);
    }
    Some(found)
}

impl Cache {
    fn excluded(&mut self, workspace: &Instance) -> Arc<HashSet<usize>> {
        let structure = workspace.subtree_revision();
        if let Some((known, excluded)) = &self.excluded
            && *known == structure
        {
            return excluded.clone();
        }
        let excluded = Arc::new(super::viewport_parts(workspace));
        self.excluded = Some((structure, excluded.clone()));
        excluded
    }

    fn refresh(&mut self, workspace: &Instance) {
        let parts = super::write_sequence();
        let structure = workspace.subtree_revision();
        if self.structure != Some(structure) {
            self.restructure(workspace);
            self.structure = Some(structure);
        }
        if self.parts != Some(parts) {
            let mut written = Vec::new();
            let seen = match self.parts {
                Some(since) => super::writes_since(since, &mut written),
                None => None,
            };
            match seen {
                Some(seen) => {
                    self.rescan_written(written);
                    self.parts = Some(seen);
                }
                None => {
                    self.rescan();
                    self.parts = Some(parts);
                }
            }
        }
        self.install();
        self.maintain();
        self.reclip(structure);
    }

    fn reclip(&mut self, structure: u64) {
        let snapshot = super::overlap_snapshot();
        let style = snapshot.as_ref().map_or(0, |snapshot| snapshot.style);
        if self.clip_stamp != Some((structure, style)) {
            self.clip_stamp = Some((structure, style));
            if snapshot.is_some() || self.clipped > 0 {
                let keys: Vec<Option<crate::overlap_box::LayerKey>> = self
                    .entries
                    .iter()
                    .map(|entry| entry.part.as_ref().and_then(|part| snapshot.as_ref().and_then(|snapshot| snapshot.part_key(part.instance()))))
                    .collect();
                self.clipped = keys.iter().filter(|key| key.is_some()).count();
                if keys.iter().zip(self.entries.iter()).any(|(key, entry)| *key != entry.clip) {
                    for (entry, key) in Arc::make_mut(&mut self.entries).iter_mut().zip(keys) {
                        entry.clip = key;
                    }
                    self.generation += 1;
                }
            }
        }
        self.overlap = if self.clipped > 0 { snapshot } else { None };
    }

    fn restructure(&mut self, workspace: &Instance) {
        let descendants = workspace.cached_descendants();
        let excluded = self.excluded(workspace);
        let hittable = |instance: &&Instance| instance.class().inherits(&BASE_PART) && (excluded.is_empty() || !excluded.contains(&instance.ptr_id()));
        let mut known = self.ordered.iter();
        let unchanged = descendants.iter().filter(hittable).all(|instance| known.next().is_some_and(|(id, _)| *id == instance.ptr_id())) && known.next().is_none();
        if unchanged {
            return;
        }
        let previous = std::mem::take(&mut self.ordered);
        let entries = Arc::make_mut(&mut self.entries);
        let hot = Arc::make_mut(&mut self.hot);
        let mut seen = vec![false; entries.len()];
        let mut ordered = Vec::with_capacity(previous.len() + 16);
        let mut cursor = 0;
        for instance in descendants.iter().filter(hittable) {
            let id = instance.ptr_id();
            let order = ordered.len() as u32;
            let slot = match previous.get(cursor) {
                Some(&(expected, slot)) if expected == id => {
                    cursor += 1;
                    slot
                }
                _ => match self.slots.get(&id) {
                    Some(&slot) => {
                        cursor = entries[slot as usize].order as usize + 1;
                        slot
                    }
                    None => {
                        let slot = entries.len() as u32;
                        entries.push(Entry::read(BasePart::wrap_unchecked(instance.clone()), order));
                        seen.push(false);
                        self.slots.insert(id, slot);
                        hot.push(slot);
                        slot
                    }
                },
            };
            seen[slot as usize] = true;
            entries[slot as usize].order = order;
            ordered.push((id, slot));
        }
        let mut removed = false;
        for (id, slot) in previous {
            let entry = &mut entries[slot as usize];
            if seen[slot as usize] || entry.part.is_none() {
                continue;
            }
            entry.part = None;
            entry.mesh = None;
            entry.hot = false;
            self.slots.remove(&id);
            self.dead += 1;
            removed = true;
        }
        if removed {
            hot.retain(|slot| entries[*slot as usize].part.is_some());
        }
        self.ordered = ordered;
        self.generation += 1;
    }

    fn rescan_written(&mut self, mut written: Vec<usize>) {
        written.sort_unstable();
        written.dedup();
        let changed: Vec<u32> = written
            .into_iter()
            .filter_map(|id| self.slots.get(&id).copied())
            .filter(|slot| self.entries[*slot as usize].part.as_ref().is_some_and(|part| part.instance().revision() != self.entries[*slot as usize].revision))
            .collect();
        self.update(changed);
    }

    fn rescan(&mut self) {
        let changed: Vec<u32> = self
            .entries
            .iter()
            .enumerate()
            .filter(|(_, entry)| entry.part.as_ref().is_some_and(|part| part.instance().revision() != entry.revision))
            .map(|(slot, _)| slot as u32)
            .collect();
        self.update(changed);
    }

    fn update(&mut self, changed: Vec<u32>) {
        if changed.is_empty() {
            return;
        }
        let entries = Arc::make_mut(&mut self.entries);
        let hot = Arc::make_mut(&mut self.hot);
        for slot in changed {
            let entry = &mut entries[slot as usize];
            entry.refresh();
            if entry.hot {
                continue;
            }
            if !entry.bounds().is_some_and(|bounds| self.tree.holds(slot, &bounds, entry.mesh.is_some())) {
                entry.hot = true;
                hot.push(slot);
            }
        }
        self.generation += 1;
    }

    fn install(&mut self) {
        let Some(building) = &self.building else {
            return;
        };
        let Some(tree) = building.lock().take() else {
            return;
        };
        self.building = None;
        self.tree = Arc::new(tree);
        self.sort_hot();
    }

    fn sort_hot(&mut self) {
        let tree = &self.tree;
        let flags: Vec<bool> = self
            .entries
            .iter()
            .enumerate()
            .map(|(slot, entry)| entry.part.is_some() && !entry.bounds().is_some_and(|bounds| tree.holds(slot as u32, &bounds, entry.mesh.is_some())))
            .collect();
        let entries = Arc::make_mut(&mut self.entries);
        let mut hot = Vec::new();
        let mut resting = 0;
        for (slot, (entry, flag)) in entries.iter_mut().zip(flags).enumerate() {
            entry.hot = flag;
            if flag {
                hot.push(slot as u32);
                if entry.bounds().is_none() {
                    resting += 1;
                }
            }
        }
        self.hot = Arc::new(hot);
        self.resting = resting;
        self.generation += 1;
    }

    fn maintain(&mut self) {
        if self.building.is_some() {
            return;
        }
        let alive = self.slots.len();
        let pending = self.hot.len().saturating_sub(self.resting);
        if pending <= 16 + alive / 32 && self.dead <= 64 + alive / 4 {
            return;
        }
        if self.dead > 0 {
            self.compact();
        }
        let leaves: Vec<Leaf> = self.entries.iter().enumerate().filter(|(_, entry)| entry.part.is_some()).filter_map(|(slot, entry)| entry.leaf(slot as u32)).collect();
        let slots = self.entries.len();
        if alive <= SYNC_BUILD {
            self.tree = Arc::new(Bvh::build(leaves, slots));
            self.sort_hot();
            return;
        }
        let result = Arc::new(Mutex::new(None));
        let sink = result.clone();
        crate::tasks::spawn_blocking(move || {
            let tree = Bvh::build(leaves, slots);
            *sink.lock() = Some(tree);
        });
        self.building = Some(result);
    }

    fn compact(&mut self) {
        let old = Arc::try_unwrap(std::mem::take(&mut self.entries)).unwrap_or_else(|shared| (*shared).clone());
        let mut remap = vec![NONE; old.len()];
        let mut entries = Vec::with_capacity(self.slots.len());
        for (slot, entry) in old.into_iter().enumerate() {
            if entry.part.is_some() {
                remap[slot] = entries.len() as u32;
                entries.push(entry);
            }
        }
        for slot in self.slots.values_mut() {
            *slot = remap[*slot as usize];
        }
        for (_, slot) in &mut self.ordered {
            *slot = remap[*slot as usize];
        }
        self.hot = Arc::new(self.hot.iter().map(|slot| remap[*slot as usize]).filter(|slot| *slot != NONE).collect());
        self.tree = Arc::new(self.tree.remap(&remap, entries.len()));
        self.entries = Arc::new(entries);
        self.dead = 0;
        self.memos.clear();
        self.generation += 1;
    }

    fn listed(&mut self, filter: &RayFilter) -> Listed {
        if filter.instances.is_empty() {
            return Listed::Nothing;
        }
        let structure = self.structure.unwrap_or_default();
        self.memos.retain(|memo| memo.structure == structure);
        let remembered = self.memos.iter().find(|memo| {
            memo.listed.len() == filter.instances.len() && memo.listed.iter().zip(&filter.instances).all(|((id, _), instance)| *id == instance.ptr_id())
        });
        let slots = match remembered {
            Some(memo) => memo.slots.clone(),
            None => {
                let slots = subtree(&filter.instances, Some(SUBTREE_BUDGET)).map(|members| {
                    let mut slots: Vec<u32> = members.iter().filter_map(|member| self.slots.get(&member.ptr_id()).copied()).collect();
                    slots.sort_unstable();
                    slots.dedup();
                    Arc::new(slots)
                });
                if self.memos.len() >= MEMOS {
                    self.memos.remove(0);
                }
                let listed = filter.instances.iter().map(|instance| (instance.ptr_id(), instance.downgrade())).collect();
                self.memos.push(Memo { listed, structure, slots: slots.clone() });
                slots
            }
        };
        match slots {
            Some(slots) => Listed::Slots(slots),
            None => Listed::ancestors(&filter.instances),
        }
    }

    fn scene(&self) -> RayScene {
        RayScene { entries: self.entries.clone(), tree: self.tree.clone(), hot: self.hot.clone(), generation: self.generation, overlap: self.overlap.clone() }
    }
}

pub(crate) fn prepare(workspace: &Instance, filter: &RayFilter) -> Option<(RayScene, Listed)> {
    let slot = slot_of(workspace)?;
    let mut cache = slot.lock();
    cache.refresh(workspace);
    let listed = cache.listed(filter);
    Some((cache.scene(), listed))
}

pub(crate) fn excluded(workspace: &Instance) -> Arc<HashSet<usize>> {
    match slot_of(workspace) {
        Some(slot) => slot.lock().excluded(workspace),
        None => Arc::new(super::viewport_parts(workspace)),
    }
}

pub(crate) fn release_removed(workspace: &Instance) {
    let Some(slot) = slot_of(workspace) else {
        return;
    };
    let Some(mut cache) = slot.try_lock() else {
        return;
    };
    if cache.structure.is_some_and(|structure| structure != workspace.subtree_revision()) {
        cache.refresh(workspace);
    }
}

pub(crate) fn scene(workspace: &Instance) -> Option<RayScene> {
    let slot = slot_of(workspace)?;
    let mut cache = slot.lock();
    cache.refresh(workspace);
    Some(cache.scene())
}

pub(crate) fn gpu_scene(workspace: &Instance, scene: &RayScene) -> Arc<GpuScene> {
    let slot = slot_of(workspace);
    let known = slot.as_ref().and_then(|slot| slot.lock().gpu.clone());
    if let Some(known) = known
        && known.generation == scene.generation
        && known.current()
    {
        return known;
    }
    let built = Arc::new(GpuScene::build(scene));
    if let Some(slot) = slot {
        slot.lock().gpu = Some(built.clone());
    }
    built
}

#[derive(Clone)]
struct Ray {
    origin: Vector3,
    unit: Vector3,
    length: f32,
    o: Vec3,
    d: Vec3,
    inv: Vec3,
    pad: f32,
    finite: bool,
}

fn inverse(value: f32) -> f32 {
    if value.abs() < 1e-20 { 0.0 } else { 1.0 / value }
}

impl Ray {
    fn new(origin: Vector3, direction: Vector3) -> Option<Self> {
        let length = direction.magnitude();
        if length < EPSILON {
            return None;
        }
        let unit = direction * (1.0 / length);
        let o = origin.to_vec3();
        let d = unit.to_vec3();
        let finite = o.is_finite() && d.is_finite() && length.is_finite();
        Some(Self {
            origin,
            unit,
            length,
            o,
            d,
            inv: Vec3::new(inverse(d.x), inverse(d.y), inverse(d.z)),
            pad: MARGIN * (length + o.abs().max_element() + 1.0),
            finite,
        })
    }

    fn slab(&self, min: Vec3, max: Vec3) -> Option<f32> {
        let mut near = 0.0f32;
        let mut far = self.length + self.pad;
        for axis in 0..3 {
            let low = min[axis] - self.pad;
            let high = max[axis] + self.pad;
            let origin = self.o[axis];
            let inv = self.inv[axis];
            if inv == 0.0 {
                if origin < low || origin > high {
                    return None;
                }
                continue;
            }
            let a = (low - origin) * inv;
            let b = (high - origin) * inv;
            near = near.max(a.min(b));
            far = far.min(a.max(b));
        }
        (near <= far).then_some(near)
    }

    fn limit(&self, bound: f32) -> f32 {
        if bound.is_finite() { bound + 1e-3 * (bound.abs() + 1.0) + self.pad } else { f32::INFINITY }
    }
}

fn sphere_entry(entry: &Entry, ray: &Ray) -> f32 {
    let offset = entry.center.to_vec3() - ray.o;
    let along = offset.dot(ray.d);
    let perp = offset - ray.d * along;
    let rest = (entry.radius * entry.radius - perp.length_squared()).max(0.0);
    along - rest.sqrt() - MARGIN * 4.0 * (offset.length() + entry.radius + 1.0)
}

fn scaled(data: &MeshData, size: Vector3) -> Vec3 {
    size.to_vec3() / data.size.max(Vec3::splat(1e-4))
}

fn mesh_reach(data: &Arc<MeshData>, entry: &Entry, ray: &Ray) -> Option<f32> {
    if data.indices.len() < 3 {
        return None;
    }
    let (min, max) = mesh_bounds(data);
    let scale = scaled(data, entry.size);
    let inverse = entry.cframe.inverse();
    let lo = inverse.point_to_world_space(ray.origin).to_vec3() / scale;
    let ld = inverse.vector_to_world_space(ray.unit).to_vec3() / scale;
    if !(min.is_finite() && max.is_finite() && lo.is_finite() && ld.is_finite()) {
        return Some(f32::NEG_INFINITY);
    }
    let pad = 1e-4 * ((max - min).max_element() + min.abs().max(max.abs()).max_element() + lo.abs().max_element() + 1.0);
    let mut near = f32::NEG_INFINITY;
    let mut far = f32::INFINITY;
    for axis in 0..3 {
        let low = min[axis] - pad;
        let high = max[axis] + pad;
        if ld[axis].abs() < 1e-20 {
            if lo[axis] < low || lo[axis] > high {
                return None;
            }
            continue;
        }
        let a = (low - lo[axis]) / ld[axis];
        let b = (high - lo[axis]) / ld[axis];
        near = near.max(a.min(b));
        far = far.min(a.max(b));
    }
    let slack = 1e-4 * (ray.length + 1.0);
    if near > far + slack || far < -slack || near > ray.length + slack {
        return None;
    }
    Some(near - slack)
}

trait Visit {
    fn bound(&self) -> f32;
    fn visit(&mut self, slot: u32);
}

struct Probe<'a> {
    scene: &'a RayScene,
    ray: &'a Ray,
    mask: FlagMask,
    listed: &'a Listed,
    include: bool,
}

struct Nearest<'a> {
    probe: Probe<'a>,
    best: Option<(f32, u32, Vector3, u32)>,
}

impl Visit for Nearest<'_> {
    fn bound(&self) -> f32 {
        self.best.map_or(f32::INFINITY, |best| best.0)
    }

    fn visit(&mut self, slot: u32) {
        let Some((distance, normal)) = self.probe.scene.check(slot, &self.probe, self.bound()) else {
            return;
        };
        let order = self.probe.scene.entries[slot as usize].order;
        if self.best.is_none_or(|(best, best_order, _, _)| distance < best || (distance == best && order < best_order)) {
            self.best = Some((distance, order, normal, slot));
        }
    }
}

struct Every<'a> {
    probe: Probe<'a>,
    hits: Vec<(f32, u32, Vector3, u32)>,
}

impl Visit for Every<'_> {
    fn bound(&self) -> f32 {
        f32::INFINITY
    }

    fn visit(&mut self, slot: u32) {
        if let Some((distance, normal)) = self.probe.scene.check(slot, &self.probe, f32::INFINITY) {
            self.hits.push((distance, self.probe.scene.entries[slot as usize].order, normal, slot));
        }
    }
}

#[derive(Clone)]
pub struct RayScene {
    entries: Arc<Vec<Entry>>,
    tree: Arc<Bvh>,
    hot: Arc<Vec<u32>>,
    generation: u64,
    overlap: Option<Arc<crate::overlap_box::Snapshot>>,
}

impl RayScene {
    fn check(&self, slot: u32, probe: &Probe, bound: f32) -> Option<(f32, Vector3)> {
        let entry = self.entries.get(slot as usize)?;
        let part = entry.part.as_ref()?;
        let ray = probe.ray;
        if !probe.mask.passes(entry.flags) || !sphere_reachable(entry.center, entry.radius, ray.origin, ray.unit, ray.length) {
            return None;
        }
        let mesh = entry.mesh.as_deref().and_then(crate::mesh::registered_mesh);
        let limit = ray.limit(bound);
        match &mesh {
            Some(data) => {
                if mesh_reach(data, entry, ray)? > limit {
                    return None;
                }
            }
            None => {
                if limit.is_finite() && sphere_entry(entry, ray) > limit {
                    return None;
                }
            }
        }
        if probe.listed.contains(slot, part.instance()) != probe.include {
            return None;
        }
        let clip = entry.clip.and_then(|key| self.overlap.as_deref().map(|snapshot| (snapshot, key)));
        let (distance, normal) = intersect_clipped(mesh.as_deref(), entry.shape, entry.cframe, entry.size, ray.origin, ray.unit, clip)?;
        (distance <= ray.length).then_some((distance, normal))
    }

    fn run(&self, ray: &Ray, listed: &Listed, include: bool, visitor: &mut impl Visit) {
        if include {
            match listed {
                Listed::Nothing => return,
                Listed::Slots(slots) if slots.len() <= SUBTREE_BUDGET => {
                    for &slot in slots.iter() {
                        visitor.visit(slot);
                    }
                    return;
                }
                _ => {}
            }
        }
        if !ray.finite {
            for slot in 0..self.entries.len() as u32 {
                visitor.visit(slot);
            }
            return;
        }
        for &slot in self.hot.iter() {
            visitor.visit(slot);
        }
        self.walk(ray, visitor);
    }

    fn walk(&self, ray: &Ray, visitor: &mut impl Visit) {
        let nodes = &self.tree.nodes;
        let Some(root) = nodes.first() else {
            return;
        };
        let Some(enter) = ray.slab(root.min, root.max) else {
            return;
        };
        let mut stack = [(0u32, 0.0f32); MAX_DEPTH + 8];
        stack[0] = (0, enter);
        let mut top = 1;
        while top > 0 {
            top -= 1;
            let (index, enter) = stack[top];
            let node = &nodes[index as usize];
            if !node.loose() && enter > ray.limit(visitor.bound()) {
                continue;
            }
            if node.is_leaf() {
                let start = node.first as usize;
                for &slot in &self.tree.items[start..start + node.len() as usize] {
                    if self.entries.get(slot as usize).is_some_and(|entry| !entry.hot) {
                        visitor.visit(slot);
                    }
                }
                continue;
            }
            let left = node.first as usize;
            let children = [(left, ray.slab(nodes[left].min, nodes[left].max)), (left + 1, ray.slab(nodes[left + 1].min, nodes[left + 1].max))];
            let ordered = match (children[0].1, children[1].1) {
                (Some(a), Some(b)) if a < b => [children[1], children[0]],
                _ => children,
            };
            for (child, enter) in ordered {
                if let Some(enter) = enter {
                    stack[top] = (child as u32, enter);
                    top += 1;
                }
            }
        }
    }

    pub(crate) fn nearest(&self, origin: Vector3, direction: Vector3, filter: &RayFilter, listed: &Listed) -> Option<RayHit> {
        let ray = Ray::new(origin, direction)?;
        let include = filter.includes();
        let mut visitor = Nearest { probe: Probe { scene: self, ray: &ray, mask: filter.flag_mask(), listed, include }, best: None };
        self.run(&ray, listed, include, &mut visitor);
        let (distance, _, normal, slot) = visitor.best?;
        let part = self.entries[slot as usize].part.clone()?;
        Some(RayHit { part, position: origin + ray.unit * distance, normal, distance })
    }

    pub(crate) fn all(&self, origin: Vector3, direction: Vector3, filter: &RayFilter, listed: &Listed) -> Vec<RayHit> {
        let Some(ray) = Ray::new(origin, direction) else {
            return Vec::new();
        };
        let include = filter.includes();
        let mut visitor = Every { probe: Probe { scene: self, ray: &ray, mask: filter.flag_mask(), listed, include }, hits: Vec::new() };
        self.run(&ray, listed, include, &mut visitor);
        let mut hits = visitor.hits;
        hits.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        hits.into_iter()
            .filter_map(|(distance, _, normal, slot)| {
                let part = self.entries[slot as usize].part.clone()?;
                Some(RayHit { part, position: origin + ray.unit * distance, normal, distance })
            })
            .collect()
    }

    pub(crate) fn resolve(&self, filter: &RayFilter) -> Listed {
        if filter.instances.is_empty() {
            return Listed::Nothing;
        }
        let members = subtree(&filter.instances, None).unwrap_or_default();
        let ids: HashSet<usize> = members.iter().map(Instance::ptr_id).collect();
        let slots = self
            .entries
            .iter()
            .enumerate()
            .filter(|(_, entry)| entry.part.as_ref().is_some_and(|part| ids.contains(&part.instance().ptr_id())))
            .map(|(slot, _)| slot as u32)
            .collect();
        drop(members);
        Listed::Slots(Arc::new(slots))
    }

    pub(crate) fn mask(&self, filter: &RayFilter, listed: &Listed) -> Vec<u32> {
        let mask = filter.flag_mask();
        let include = filter.includes();
        let mut words = vec![0u32; self.entries.len().div_ceil(32).max(1)];
        for (slot, entry) in self.entries.iter().enumerate() {
            let Some(part) = &entry.part else {
                continue;
            };
            if mask.passes(entry.flags) && listed.contains(slot as u32, part.instance()) == include {
                words[slot / 32] |= 1 << (slot % 32);
            }
        }
        words
    }

    pub(crate) fn refine(&self, origin: Vector3, direction: Vector3, filter: &RayFilter, listed: &Listed, gpu: [u32; 4]) -> (Option<RayHit>, bool) {
        let Some(ray) = Ray::new(origin, direction) else {
            return (None, false);
        };
        let [slot, flags, guess, error] = gpu;
        if !ray.finite || flags != 0 {
            return (self.nearest(origin, direction, filter, listed), true);
        }
        if slot == NONE {
            return (None, false);
        }
        let probe = Probe { scene: self, ray: &ray, mask: filter.flag_mask(), listed, include: filter.includes() };
        let guess = f32::from_bits(guess);
        let error = f32::from_bits(error);
        match self.check(slot, &probe, f32::INFINITY) {
            Some((distance, normal)) if (distance - guess).abs() <= error => {
                let part = self.entries[slot as usize].part.clone();
                (part.map(|part| RayHit { part, position: origin + ray.unit * distance, normal, distance }), false)
            }
            _ => (self.nearest(origin, direction, filter, listed), true),
        }
    }

    pub(crate) fn near(&self, center: Vec3, reach: f32) -> Vec<BasePart> {
        let mut slots: Vec<u32> = Vec::new();
        if !(center.is_finite() && reach.is_finite()) {
            slots.extend(0..self.entries.len() as u32);
        } else {
            let query = Aabb::around(center, reach.max(0.0) + MARGIN * (reach.abs() + center.abs().max_element() + 1.0));
            let touches = |bounds: &Aabb| bounds.min.cmple(query.max).all() && query.min.cmple(bounds.max).all();
            for &slot in self.hot.iter() {
                if self.entries[slot as usize].bounds().is_none_or(|bounds| touches(&bounds)) {
                    slots.push(slot);
                }
            }
            let nodes = &self.tree.nodes;
            let mut stack: Vec<u32> = if nodes.is_empty() { Vec::new() } else { vec![0] };
            while let Some(index) = stack.pop() {
                let node = &nodes[index as usize];
                if !touches(&Aabb { min: node.min, max: node.max }) {
                    continue;
                }
                if node.is_leaf() {
                    let start = node.first as usize;
                    for &slot in &self.tree.items[start..start + node.len() as usize] {
                        if let Some(entry) = self.entries.get(slot as usize)
                            && !entry.hot
                            && entry.bounds().is_none_or(|bounds| touches(&bounds))
                        {
                            slots.push(slot);
                        }
                    }
                    continue;
                }
                stack.push(node.first);
                stack.push(node.first + 1);
            }
        }
        let mut found: Vec<(u32, BasePart)> = slots
            .into_iter()
            .filter_map(|slot| {
                let entry = self.entries.get(slot as usize)?;
                Some((entry.order, entry.part.clone()?))
            })
            .collect();
        found.sort_unstable_by_key(|(order, _)| *order);
        found.into_iter().map(|(_, part)| part).collect()
    }

    #[cfg(test)]
    pub(crate) fn tree_size(&self) -> usize {
        self.tree.items.len()
    }

    #[cfg(test)]
    pub(crate) fn tree_identity(&self) -> (usize, usize) {
        (Arc::as_ptr(&self.tree) as usize, self.hot.len())
    }
}

pub const SHAPE_ROWS: usize = 6;
const KIND_MESH: f32 = 4.0;
const KIND_DEAD: f32 = 5.0;
const KIND_DOUBT: f32 = 6.0;
const KIND_CLIPPED: f32 = 7.0;

pub struct GpuScene {
    generation: u64,
    pub shapes: Vec<[f32; 4]>,
    pub nodes: Vec<[u32; 4]>,
    pub indices: Vec<u32>,
    pub hot_offset: u32,
    pub hot_count: u32,
    pub node_count: u32,
    pub slots: u32,
    meshes: Vec<(Arc<str>, Option<Weak<MeshData>>)>,
}

impl GpuScene {
    fn current(&self) -> bool {
        self.meshes.iter().all(|(id, known)| match (crate::mesh::registered_mesh(id), known) {
            (None, None) => true,
            (Some(now), Some(known)) => known.upgrade().is_some_and(|known| Arc::ptr_eq(&now, &known)),
            _ => false,
        })
    }

    fn build(scene: &RayScene) -> Self {
        let mut shapes = Vec::with_capacity(scene.entries.len() * SHAPE_ROWS);
        let mut meshes = Vec::new();
        for entry in scene.entries.iter() {
            let position = entry.cframe.position;
            let rotation = entry.cframe.rotation;
            let half = entry.size.to_vec3() * 0.5;
            let mut bounds = (Vec3::ZERO, Vec3::ZERO);
            let finite = position.is_finite() && rotation.is_finite() && half.is_finite() && entry.radius.is_finite();
            let kind = if entry.part.is_none() || position.is_nan() || entry.radius.is_nan() {
                KIND_DEAD
            } else if !finite {
                KIND_DOUBT
            } else if let Some(id) = &entry.mesh {
                let data = crate::mesh::registered_mesh(id);
                meshes.push((id.clone(), data.as_ref().map(Arc::downgrade)));
                match data {
                    Some(data) if data.indices.len() < 3 => KIND_DEAD,
                    Some(data) => {
                        let (min, max) = mesh_bounds(&data);
                        let scale = scaled(&data, entry.size);
                        bounds = (min * scale, max * scale);
                        if bounds.0.is_finite() && bounds.1.is_finite() { KIND_MESH } else { KIND_DOUBT }
                    }
                    None => shape_kind(entry.shape),
                }
            } else {
                shape_kind(entry.shape)
            };
            let kind = if entry.clip.is_some() && scene.overlap.is_some() && kind != KIND_DEAD && kind != KIND_DOUBT { KIND_CLIPPED } else { kind };
            shapes.push([position.x, position.y, position.z, kind]);
            shapes.push([rotation.x_axis.x, rotation.x_axis.y, rotation.x_axis.z, half.x]);
            shapes.push([rotation.y_axis.x, rotation.y_axis.y, rotation.y_axis.z, half.y]);
            shapes.push([rotation.z_axis.x, rotation.z_axis.y, rotation.z_axis.z, half.z]);
            shapes.push([entry.radius, bounds.0.x, bounds.0.y, bounds.0.z]);
            shapes.push([bounds.1.x, bounds.1.y, bounds.1.z, 0.0]);
        }
        if shapes.is_empty() {
            shapes.resize(SHAPE_ROWS, [0.0, 0.0, 0.0, KIND_DEAD]);
        }
        let mut nodes = Vec::with_capacity(scene.tree.nodes.len() * 2);
        for node in &scene.tree.nodes {
            nodes.push([node.min.x.to_bits(), node.min.y.to_bits(), node.min.z.to_bits(), node.first]);
            nodes.push([node.max.x.to_bits(), node.max.y.to_bits(), node.max.z.to_bits(), node.count]);
        }
        let node_count = scene.tree.nodes.len() as u32;
        if nodes.is_empty() {
            nodes.resize(2, [0; 4]);
        }
        let mut indices: Vec<u32> = scene
            .tree
            .items
            .iter()
            .map(|slot| match scene.entries.get(*slot as usize) {
                Some(entry) if entry.part.is_some() && !entry.hot => *slot,
                _ => NONE,
            })
            .collect();
        let hot_offset = indices.len() as u32;
        indices.extend(scene.hot.iter().copied());
        let hot_count = scene.hot.len() as u32;
        if indices.is_empty() {
            indices.push(NONE);
        }
        Self { generation: scene.generation, shapes, nodes, indices, hot_offset, hot_count, node_count, slots: scene.entries.len() as u32, meshes }
    }
}

fn shape_kind(shape: PartShape) -> f32 {
    match shape {
        PartShape::Block => 0.0,
        PartShape::Wedge => 1.0,
        PartShape::Ball => 2.0,
        PartShape::Cylinder => 3.0,
    }
}
