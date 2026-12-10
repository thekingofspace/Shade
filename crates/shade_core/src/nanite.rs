use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use bevy::math::{IVec3, Vec3};
use parking_lot::{Mutex, MutexGuard};

use crate::datatypes::NumberSequence;
use crate::enums::QualityFalloff;
use crate::instance::nanite::{MAX_LEVELS, NANITE_GROUP_NAME, NaniteGroupState, ignored, innermost_group, is_nanite_group, quality_override, read_settings};
use crate::instance::parts::BasePartState;
use crate::instance::{Instance, WeakInstance};

pub const CELL: f32 = 32.0;
pub const TIERS: u8 = 3;
const REDIRECT: f32 = 12.0 * std::f32::consts::PI / 180.0;
const MAX_MARGIN: f32 = 80.0 * std::f32::consts::PI / 180.0;
const STEEPNESS: f32 = 4.0;
const SIZE_SCALE_LIMIT: f32 = 64.0;

#[derive(Clone, Debug, PartialEq)]
pub struct NaniteSettings {
    pub enabled: bool,
    pub manual: Option<f32>,
    pub full_distance: f32,
    pub lowest_distance: f32,
    pub minimum_quality: f32,
    pub falloff: QualityFalloff,
    pub curve: NumberSequence,
    pub levels: u8,
    pub hysteresis: f32,
    pub update_interval: f32,
    pub cull_distance: f32,
    pub face_culling: bool,
    pub shadow_cutoff: f32,
    pub primitives: bool,
    pub meshes: bool,
    pub default_quality: f32,
    pub lowest_mesh_detail: f32,
    pub primitive_scale: f32,
    pub mesh_scale: f32,
    pub size_factor: f32,
    pub size_reference: f32,
    pub use_original_hitbox: bool,
    pub collision_quality: f32,
}

impl Default for NaniteSettings {
    fn default() -> Self {
        Self::from_state(&NaniteGroupState::default())
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Facing {
    pub direction: Vec3,
    pub margin: f32,
}

impl Facing {
    pub fn keeps(&self, normal: Vec3) -> bool {
        normal.dot(self.direction) > -self.margin.sin()
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CellLod {
    pub level: u8,
    pub tier: u8,
    pub facing: Option<Facing>,
    pub culled: bool,
    pub casts: bool,
    pub mesh_ratio: f32,
}

impl CellLod {
    pub fn mesh_detail(&self) -> Option<u16> {
        detail_of(self.mesh_ratio).filter(|_| self.level > 0)
    }
}

fn detail_of(ratio: f32) -> Option<u16> {
    (ratio < 0.9995).then(|| (ratio * 1000.0).round().clamp(1.0, 999.0) as u16)
}

pub fn size_bucket(diameter: f32) -> i8 {
    if !(diameter > 0.0) {
        return -6;
    }
    diameter.log2().round().clamp(-6.0, 14.0) as i8
}

impl NaniteSettings {
    pub fn from_state(state: &NaniteGroupState) -> Self {
        let finite = |value: f32, fallback: f32| if value.is_finite() { value } else { fallback };
        let manual = finite(state.manual_quality, -1.0);
        Self {
            enabled: state.enabled,
            manual: (manual >= 0.0).then(|| manual.min(1.0)),
            full_distance: finite(state.full_quality_distance, 64.0).max(0.0),
            lowest_distance: finite(state.lowest_quality_distance, 1024.0).max(0.0),
            minimum_quality: finite(state.minimum_quality, 0.0).clamp(0.0, 1.0),
            falloff: state.falloff,
            curve: state.quality_curve.clone(),
            levels: state.levels.clamp(2, MAX_LEVELS) as u8,
            hysteresis: finite(state.hysteresis, 0.0).max(0.0),
            update_interval: finite(state.update_interval, 0.25).max(0.0),
            cull_distance: finite(state.cull_distance, 0.0).max(0.0),
            face_culling: state.face_culling,
            shadow_cutoff: finite(state.shadow_cutoff, 0.0).clamp(0.0, 1.0),
            primitives: state.affect_primitives,
            meshes: state.affect_meshes,
            default_quality: finite(state.default_quality, 1.0).clamp(0.0, 1.0),
            lowest_mesh_detail: finite(state.lowest_mesh_detail, 0.1).clamp(0.01, 1.0),
            primitive_scale: finite(state.primitive_distance_scale, 1.0).clamp(0.01, 100.0),
            mesh_scale: finite(state.mesh_distance_scale, 1.0).clamp(0.01, 100.0),
            size_factor: finite(state.size_factor, 0.0).clamp(0.0, 4.0),
            size_reference: finite(state.size_reference, 4.0).max(0.01),
            use_original_hitbox: state.use_original_hitbox,
            collision_quality: finite(state.collision_quality, 0.5).clamp(0.0, 1.0),
        }
    }

    pub fn affects(&self, mesh: bool) -> bool {
        if mesh { self.meshes } else { self.primitives }
    }

    pub fn quality_at(&self, distance: f32) -> f32 {
        let distance = if distance.is_finite() { distance.max(0.0) } else { f32::MAX };
        let t = if self.lowest_distance <= self.full_distance {
            if distance <= self.full_distance { 0.0 } else { 1.0 }
        } else {
            ((distance - self.full_distance) / (self.lowest_distance - self.full_distance)).clamp(0.0, 1.0)
        };
        let falloff = match self.falloff {
            QualityFalloff::Linear => 1.0 - t,
            QualityFalloff::Smooth => 1.0 - t * t * (3.0 - 2.0 * t),
            QualityFalloff::Exponential => ((-STEEPNESS * t).exp() - (-STEEPNESS).exp()) / (1.0 - (-STEEPNESS).exp()),
            QualityFalloff::Custom => self.curve.evaluate(t),
        };
        let falloff = if falloff.is_finite() { falloff.clamp(0.0, 1.0) } else { 0.0 };
        self.minimum_quality + (1.0 - self.minimum_quality) * falloff
    }

    pub fn level_for_quality(&self, quality: f32) -> u8 {
        let levels = self.levels as f32;
        ((1.0 - quality.clamp(0.0, 1.0)) * levels + 1e-4).floor().clamp(0.0, levels - 1.0) as u8
    }

    pub fn level_at(&self, distance: f32) -> u8 {
        self.level_for_quality(self.quality_at(distance))
    }

    pub fn next_level(&self, current: Option<u8>, distance: f32) -> u8 {
        match current {
            None => self.level_at(distance),
            Some(current) => {
                let (near, far) = (self.level_at(distance - self.hysteresis), self.level_at(distance + self.hysteresis));
                current.clamp(near.min(far), near.max(far))
            }
        }
    }

    pub fn next_culled(&self, current: Option<bool>, distance: f32) -> bool {
        if self.cull_distance <= 0.0 {
            return false;
        }
        match current {
            None => distance > self.cull_distance,
            Some(true) => distance > self.cull_distance - self.hysteresis,
            Some(false) => distance > self.cull_distance + self.hysteresis,
        }
    }

    pub fn detail(&self, level: u8) -> f32 {
        level.min(self.levels - 1) as f32 / (self.levels - 1) as f32
    }

    pub fn level_quality(&self, level: u8) -> f32 {
        1.0 - self.detail(level)
    }

    pub fn tier(&self, level: u8) -> u8 {
        (self.detail(level) * TIERS as f32).round() as u8
    }

    pub fn mesh_ratio(&self, level: u8) -> f32 {
        self.lowest_mesh_detail.powf(self.detail(level))
    }

    pub fn casts(&self, level: u8) -> bool {
        self.level_quality(level) + 1e-4 >= self.shadow_cutoff
    }

    pub fn lane_scale(&self, mesh: bool, bucket: i8) -> f32 {
        let kind = if mesh { self.mesh_scale } else { self.primitive_scale };
        let size = if self.size_factor <= 0.0 {
            1.0
        } else {
            (2f32.powi(bucket as i32) / self.size_reference).powf(self.size_factor).clamp(1.0 / SIZE_SCALE_LIMIT, SIZE_SCALE_LIMIT)
        };
        (kind * size).max(1e-3)
    }

    pub fn lod(&self, level: u8, facing: Option<Facing>, culled: bool) -> CellLod {
        let level = level.min(self.levels - 1);
        CellLod { level, tier: self.tier(level), facing, culled, casts: self.casts(level), mesh_ratio: self.mesh_ratio(level) }
    }

    pub fn start_quality(&self) -> f32 {
        self.manual.unwrap_or(self.default_quality)
    }

    pub fn default_lod(&self) -> CellLod {
        self.lod(self.level_for_quality(self.start_quality()), None, false)
    }

    pub fn collision_detail(&self) -> Option<u16> {
        if !self.enabled || self.use_original_hitbox || !self.meshes {
            return None;
        }
        detail_of(self.mesh_ratio(self.level_for_quality(self.collision_quality)))
    }
}

pub fn cell_of(position: Vec3) -> IVec3 {
    (position / CELL).floor().as_ivec3()
}

pub fn cell_distance(tracker: Vec3, key: IVec3, reach: f32) -> f32 {
    let min = key.as_vec3() * CELL;
    tracker.distance(tracker.clamp(min - Vec3::splat(reach), min + Vec3::splat(CELL + reach)))
}

pub fn facing_for(tracker: Vec3, key: IVec3, reach: f32, previous: Option<Facing>) -> Option<Facing> {
    let center = (key.as_vec3() + Vec3::splat(0.5)) * CELL;
    let offset = tracker - center;
    let length = offset.length();
    let radius = CELL * 0.5 * 3f32.sqrt() + reach;
    if !(length > radius) {
        return None;
    }
    let angular = (radius / length).asin();
    let direction = offset / length;
    if let Some(previous) = previous
        && previous.direction.angle_between(direction) + angular <= previous.margin
    {
        return Some(previous);
    }
    let margin = angular + REDIRECT;
    (margin < MAX_MARGIN).then_some(Facing { direction, margin })
}

pub fn evaluate_lane(settings: &NaniteSettings, distance: f32, facing: Option<Facing>, mesh: bool, bucket: i8, previous: Option<&CellLod>) -> (CellLod, f32) {
    let effective = distance / settings.lane_scale(mesh, bucket);
    let (level, quality) = match settings.manual {
        Some(quality) => (settings.level_for_quality(quality), quality),
        None => (settings.next_level(previous.map(|lod| lod.level), effective), settings.quality_at(effective)),
    };
    let culled = settings.next_culled(previous.map(|lod| lod.culled), effective);
    (settings.lod(level, facing.filter(|_| settings.tier(level) > 0), culled), quality)
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Member {
    group: usize,
    cell: IVec3,
    mesh: bool,
    bucket: i8,
    fresh: bool,
    quality: Option<f32>,
    ignore: bool,
}

fn member_lod(settings: &NaniteSettings, default: &CellLod, storage: bool, member: &Member, lane: Option<CellLod>, facing: Option<Facing>) -> Option<CellLod> {
    if !settings.enabled || member.ignore || !settings.affects(member.mesh) {
        return None;
    }
    let evaluated = !member.fresh && !storage;
    if let Some(quality) = member.quality {
        let level = settings.level_for_quality(quality);
        let (facing, culled) = if evaluated { (facing, lane.is_some_and(|lod| lod.culled)) } else { (None, false) };
        return Some(settings.lod(level, facing.filter(|_| settings.tier(level) > 0), culled));
    }
    if !evaluated {
        return Some(*default);
    }
    Some(lane.unwrap_or(*default))
}

struct Lane {
    mesh: bool,
    bucket: i8,
    members: Vec<usize>,
    fresh: usize,
    special: usize,
    lod: Option<CellLod>,
    quality: f32,
}

impl Lane {
    fn new(mesh: bool, bucket: i8) -> Self {
        Self { mesh, bucket, members: Vec::new(), fresh: 0, special: 0, lod: None, quality: 1.0 }
    }

    fn add(&mut self, part: usize, member: &Member) {
        self.members.push(part);
        self.fresh += member.fresh as usize;
        self.special += member.quality.is_some() as usize;
    }

    fn remove(&mut self, part: usize, member: &Member) {
        if let Some(position) = self.members.iter().position(|key| *key == part) {
            self.members.swap_remove(position);
            self.fresh = self.fresh.saturating_sub(member.fresh as usize);
            self.special = self.special.saturating_sub(member.quality.is_some() as usize);
        }
    }
}

struct Cell {
    key: IVec3,
    reach: f32,
    facing: Option<Facing>,
    lanes: Vec<Lane>,
}

impl Cell {
    fn new(key: IVec3) -> Self {
        Self { key, reach: 0.0, facing: None, lanes: Vec::new() }
    }

    fn lane(&mut self, mesh: bool, bucket: i8) -> (&mut Lane, bool) {
        match self.lanes.iter().position(|lane| lane.mesh == mesh && lane.bucket == bucket) {
            Some(index) => (&mut self.lanes[index], false),
            None => {
                self.lanes.push(Lane::new(mesh, bucket));
                (self.lanes.last_mut().expect("pushed"), true)
            }
        }
    }

    fn find(&self, mesh: bool, bucket: i8) -> Option<&Lane> {
        self.lanes.iter().find(|lane| lane.mesh == mesh && lane.bucket == bucket)
    }
}

struct Group {
    settings: NaniteSettings,
    tracker_ref: WeakInstance,
    storage: bool,
    subtree: Option<u64>,
    default: CellLod,
    cells: Vec<Cell>,
    index: HashMap<IVec3, usize>,
    cursor: usize,
    carry: f64,
    tracker: Option<Vec3>,
    refresh: bool,
}

impl Group {
    fn new(storage: bool) -> Self {
        let settings = NaniteSettings::default();
        Self {
            default: settings.default_lod(),
            settings,
            tracker_ref: WeakInstance::new(),
            storage,
            subtree: None,
            cells: Vec::new(),
            index: HashMap::new(),
            cursor: 0,
            carry: 0.0,
            tracker: None,
            refresh: true,
        }
    }

    fn evaluable(&self) -> bool {
        self.settings.enabled && !self.storage && self.tracker.is_some()
    }

    fn remove_cell(&mut self, index: usize) {
        let removed = self.cells.swap_remove(index);
        self.index.remove(&removed.key);
        if let Some(moved) = self.cells.get(index) {
            self.index.insert(moved.key, index);
        }
        if self.cursor >= self.cells.len() {
            self.cursor = 0;
        }
    }

    fn members(&self) -> impl Iterator<Item = usize> + '_ {
        self.cells.iter().flat_map(|cell| cell.lanes.iter()).flat_map(|lane| lane.members.iter().copied())
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MemberQuality {
    pub level: u8,
    pub quality: f32,
    pub evaluated: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MemberUpdate {
    pub position: Vec3,
    pub size: Vec3,
    pub quality: Option<f32>,
    pub ignore: bool,
}

#[derive(Default)]
pub struct Table {
    game: Option<usize>,
    groups: HashMap<usize, Group>,
    parts: HashMap<usize, Member>,
    changed: Vec<usize>,
}

impl Table {
    pub fn clear(&mut self) {
        self.changed.extend(self.parts.keys().copied());
        self.groups.clear();
        self.parts.clear();
        crate::memory::shrink_map(&mut self.parts);
        crate::memory::shrink_map(&mut self.groups);
    }

    pub fn is_empty(&self) -> bool {
        self.groups.is_empty()
    }

    pub fn take_changed(&mut self) -> Vec<usize> {
        std::mem::take(&mut self.changed)
    }

    pub fn member_count(&self) -> usize {
        self.parts.len()
    }

    pub fn contains(&self, part: usize) -> bool {
        self.parts.contains_key(&part)
    }

    pub fn step(&mut self, game: Option<&Instance>, camera: Option<Vec3>, dt: f64) {
        let key = game.map(Instance::ptr_id);
        if key != self.game {
            self.clear();
            self.game = key;
        }
        let Some(game) = game else {
            return;
        };
        let mut found: Vec<(Instance, bool)> = Vec::new();
        for (service, storage) in [("Workspace", false), ("RenderedStorage", true)] {
            if let Some(container) = game.find_first_child_of_class(service) {
                found.extend(container.cached_class_matching(NANITE_GROUP_NAME, &[NANITE_GROUP_NAME], is_nanite_group).iter().map(|group| (group.clone(), storage)));
            }
        }
        self.sync_groups(&found, camera, dt);
    }

    pub fn sync_groups(&mut self, found: &[(Instance, bool)], camera: Option<Vec3>, dt: f64) {
        let live: HashSet<usize> = found.iter().map(|(group, _)| group.ptr_id()).collect();
        let dropped: Vec<usize> = self.groups.keys().copied().filter(|key| !live.contains(key)).collect();
        for key in dropped {
            self.drop_group(key);
        }
        for (instance, storage) in found {
            self.update_group(instance, *storage, camera, dt);
        }
    }

    fn drop_group(&mut self, key: usize) {
        let Some(group) = self.groups.remove(&key) else {
            return;
        };
        for part in group.members() {
            if self.parts.get(&part).is_some_and(|member| member.group == key) {
                self.parts.remove(&part);
                self.changed.push(part);
            }
        }
    }

    fn update_group(&mut self, instance: &Instance, storage: bool, camera: Option<Vec3>, dt: f64) {
        let key = instance.ptr_id();
        let Some(state) = crate::instance::nanite::group_state(instance) else {
            return;
        };
        let settings = NaniteSettings::from_state(&state);
        let group = self.groups.entry(key).or_insert_with(|| Group::new(storage));
        let mut restyle = false;
        if group.settings != settings || group.tracker_ref != state.tracker {
            restyle = group.settings != settings;
            group.default = settings.default_lod();
            group.settings = settings;
            group.tracker_ref = state.tracker.clone();
            group.refresh = true;
        }
        group.tracker = state
            .tracker
            .upgrade()
            .filter(|tracker| !tracker.is_destroyed())
            .and_then(|tracker| tracker.with_state(|part: &BasePartState| part.cframe.position))
            .or(camera);
        let subtree = instance.subtree_revision();
        if group.storage != storage || group.subtree != Some(subtree) {
            let reset = group.storage != storage;
            group.storage = storage;
            group.subtree = Some(subtree);
            self.rebuild(key, instance, reset);
        }
        if restyle && let Some(group) = self.groups.get(&key) {
            self.changed.extend(group.members());
        }
        self.evaluate_group(key, dt);
    }

    fn rebuild(&mut self, key: usize, instance: &Instance, reset: bool) {
        let descendants = instance.cached_descendants();
        let nested = !instance.cached_matching(NANITE_GROUP_NAME, is_nanite_group).is_empty();
        let mut found: Vec<(usize, IVec3, f32, Member)> = Vec::new();
        let framed = !instance.cached_class_matching("viewport-frames", &["ViewportFrame"], |instance| instance.class_name() == "ViewportFrame").is_empty();
        for descendant in descendants.iter() {
            if descendant.class_name() == "Union" || !descendant.is_a("BasePart") {
                continue;
            }
            if framed && descendant.ancestors().take_while(|ancestor| ancestor != instance).any(|ancestor| ancestor.class_name() == "ViewportFrame") {
                continue;
            }
            if nested && innermost_group(descendant).as_ref() != Some(instance) {
                continue;
            }
            let Some((position, size)) = descendant.with_state(|part: &BasePartState| (part.cframe.position, part.size.to_vec3())) else {
                continue;
            };
            let part = descendant.ptr_id();
            let fresh = reset || !matches!(self.parts.get(&part), Some(member) if member.group == key && !member.fresh);
            let member = Member {
                group: key,
                cell: cell_of(position),
                mesh: descendant.is_a("MeshPart"),
                bucket: size_bucket(size.length()),
                fresh,
                quality: quality_override(descendant),
                ignore: ignored(descendant),
            };
            found.push((part, member.cell, size.length() * 0.5, member));
        }
        let Some(group) = self.groups.get_mut(&key) else {
            return;
        };
        let mut old: HashMap<IVec3, Cell> = group.cells.drain(..).map(|cell| (cell.key, cell)).collect();
        group.index.clear();
        let current: HashSet<usize> = found.iter().map(|(part, ..)| *part).collect();
        for cell in old.values() {
            for part in cell.lanes.iter().flat_map(|lane| lane.members.iter()) {
                if !current.contains(part) && self.parts.get(part).is_some_and(|member| member.group == key) {
                    self.parts.remove(part);
                    self.changed.push(*part);
                }
            }
        }
        let mut cells: Vec<Cell> = Vec::new();
        for (part, cell_key, reach, member) in found {
            if let Some(previous) = self.parts.insert(part, member)
                && previous != member
            {
                self.changed.push(part);
            }
            let index = match group.index.get(&cell_key) {
                Some(index) => *index,
                None => {
                    let mut cell = old.remove(&cell_key).unwrap_or_else(|| Cell::new(cell_key));
                    cell.reach = 0.0;
                    if reset {
                        cell.facing = None;
                    }
                    for lane in &mut cell.lanes {
                        lane.members.clear();
                        lane.fresh = 0;
                        lane.special = 0;
                        if reset {
                            lane.lod = None;
                        }
                    }
                    group.index.insert(cell_key, cells.len());
                    cells.push(cell);
                    cells.len() - 1
                }
            };
            let cell = &mut cells[index];
            cell.reach = cell.reach.max(reach);
            cell.lane(member.mesh, member.bucket).0.add(part, &member);
        }
        for cell in &mut cells {
            cell.lanes.retain(|lane| !lane.members.is_empty());
        }
        group.cells = cells;
        group.cursor = 0;
        crate::memory::shrink_map(&mut self.parts);
        if group.evaluable() {
            let pending: Vec<usize> = (0..group.cells.len())
                .filter(|index| group.cells[*index].lanes.iter().any(|lane| lane.lod.is_none() && lane.fresh < lane.members.len()))
                .collect();
            for index in pending {
                self.evaluate_cell(key, index);
            }
        }
    }

    fn evaluate_group(&mut self, key: usize, dt: f64) {
        let Some(group) = self.groups.get_mut(&key) else {
            return;
        };
        let count = group.cells.len();
        if !group.evaluable() || count == 0 {
            return;
        }
        let budget = if group.refresh || group.settings.update_interval <= 0.0 {
            count
        } else {
            group.carry += count as f64 * dt.max(0.0) / group.settings.update_interval as f64;
            let whole = group.carry.floor();
            group.carry = (group.carry - whole).min(count as f64);
            (whole as usize).min(count)
        };
        group.refresh = false;
        for _ in 0..budget {
            let Some(group) = self.groups.get_mut(&key) else {
                return;
            };
            let count = group.cells.len().max(1);
            let index = group.cursor % count;
            group.cursor = (index + 1) % count;
            self.evaluate_cell(key, index);
        }
    }

    fn evaluate_cell(&mut self, key: usize, index: usize) {
        let Table { groups, parts, changed, .. } = self;
        let Some(group) = groups.get_mut(&key) else {
            return;
        };
        let Some(tracker) = group.tracker else {
            return;
        };
        let Group { settings, default, cells, storage, .. } = group;
        let Some(cell) = cells.get_mut(index) else {
            return;
        };
        let distance = cell_distance(tracker, cell.key, cell.reach);
        let facing = if settings.face_culling { facing_for(tracker, cell.key, cell.reach, cell.facing) } else { None };
        let previous_facing = cell.facing;
        let facing_changed = facing != previous_facing;
        cell.facing = facing;
        for lane in &mut cell.lanes {
            let (lod, quality) = evaluate_lane(settings, distance, facing, lane.mesh, lane.bucket, lane.lod.as_ref());
            lane.quality = quality;
            if lane.lod == Some(lod) && lane.fresh == 0 && !(facing_changed && lane.special > 0) {
                continue;
            }
            let before = lane.lod;
            lane.lod = Some(lod);
            lane.fresh = 0;
            for part in &lane.members {
                let Some(member) = parts.get_mut(part) else {
                    continue;
                };
                let previous = member_lod(settings, default, *storage, member, before, previous_facing);
                member.fresh = false;
                if previous != member_lod(settings, default, *storage, member, Some(lod), facing) {
                    changed.push(*part);
                }
            }
        }
    }

    pub fn lod(&self, part: usize) -> Option<CellLod> {
        let member = self.parts.get(&part)?;
        let group = self.groups.get(&member.group)?;
        let cell = group.index.get(&member.cell).and_then(|index| group.cells.get(*index));
        let lane = cell.and_then(|cell| cell.find(member.mesh, member.bucket)).and_then(|lane| lane.lod);
        member_lod(&group.settings, &group.default, group.storage, member, lane, cell.and_then(|cell| cell.facing))
    }

    pub fn update_member(&mut self, part: usize, update: MemberUpdate) -> Option<CellLod> {
        let member = *self.parts.get(&part)?;
        let next = Member {
            cell: cell_of(update.position),
            bucket: size_bucket(update.size.length()),
            quality: update.quality,
            ignore: update.ignore,
            ..member
        };
        let reach = update.size.length() * 0.5;
        let group = self.groups.get_mut(&member.group)?;
        let moved = next.cell != member.cell || next.bucket != member.bucket || next.quality.is_some() != member.quality.is_some();
        let mut evaluate = None;
        if moved {
            if let Some(index) = group.index.get(&member.cell).copied() {
                let cell = &mut group.cells[index];
                if let Some(lane) = cell.lanes.iter_mut().find(|lane| lane.mesh == member.mesh && lane.bucket == member.bucket) {
                    lane.remove(part, &member);
                }
                cell.lanes.retain(|lane| !lane.members.is_empty());
                if cell.lanes.is_empty() {
                    group.remove_cell(index);
                }
            }
            let (index, created_cell) = match group.index.get(&next.cell) {
                Some(index) => (*index, false),
                None => {
                    group.index.insert(next.cell, group.cells.len());
                    group.cells.push(Cell::new(next.cell));
                    (group.cells.len() - 1, true)
                }
            };
            let evaluable = group.evaluable();
            let cell = &mut group.cells[index];
            cell.reach = cell.reach.max(reach);
            let (lane, created_lane) = cell.lane(next.mesh, next.bucket);
            lane.add(part, &next);
            if (created_cell || created_lane) && !next.fresh && evaluable {
                evaluate = Some(index);
            }
        } else if let Some(index) = group.index.get(&next.cell)
            && let Some(cell) = group.cells.get_mut(*index)
        {
            cell.reach = cell.reach.max(reach);
        }
        self.parts.insert(part, next);
        if let Some(index) = evaluate {
            self.evaluate_cell(member.group, index);
        }
        self.lod(part)
    }

    pub fn quality(&self, part: usize) -> Option<(usize, MemberQuality)> {
        let member = self.parts.get(&part)?;
        let group = self.groups.get(&member.group)?;
        let settings = &group.settings;
        let full = MemberQuality { level: 0, quality: 1.0, evaluated: false };
        if !settings.enabled || member.ignore || !settings.affects(member.mesh) {
            return Some((member.group, full));
        }
        if let Some(quality) = member.quality {
            return Some((member.group, MemberQuality { level: settings.level_for_quality(quality), quality, evaluated: true }));
        }
        let unevaluated = MemberQuality { level: group.default.level, quality: settings.start_quality(), evaluated: false };
        if member.fresh || group.storage {
            return Some((member.group, unevaluated));
        }
        let lane = group.index.get(&member.cell).and_then(|index| group.cells.get(*index)).and_then(|cell| cell.find(member.mesh, member.bucket));
        Some((
            member.group,
            match lane.and_then(|lane| lane.lod.map(|lod| (lod, lane.quality))) {
                Some((lod, quality)) => MemberQuality { level: lod.level, quality, evaluated: true },
                None => unevaluated,
            },
        ))
    }

    pub fn request_refresh(&mut self, group: usize) {
        if let Some(group) = self.groups.get_mut(&group) {
            group.refresh = true;
        }
    }
}

static TABLE: LazyLock<Mutex<Table>> = LazyLock::new(|| Mutex::new(Table::default()));

pub fn table() -> MutexGuard<'static, Table> {
    TABLE.lock()
}

pub fn tracker_position(group: &Instance) -> Option<Vec3> {
    let tracker = read_settings(group, |state| state.tracker.upgrade()).flatten().filter(|tracker| !tracker.is_destroyed());
    match tracker {
        Some(tracker) => tracker.with_state(|part: &BasePartState| part.cframe.position),
        None => {
            let game = group.ancestors().find(Instance::is_data_model)?;
            crate::instance::game::current_camera(&game).map(|camera| camera.cframe().position)
        }
    }
}

pub fn is_member(group: &Instance, part: &Instance) -> bool {
    part.is_a("BasePart") && part.class_name() != "Union" && !ignored(part) && innermost_group(part).as_ref() == Some(group)
}

pub fn members(group: &Instance) -> Vec<Instance> {
    group.cached_descendants().iter().filter(|descendant| is_member(group, descendant)).cloned().collect()
}

pub fn collision_detail(part: &Instance) -> Option<u16> {
    if !part.is_a("MeshPart") || ignored(part) {
        return None;
    }
    let group = innermost_group(part)?;
    read_settings(&group, |state| {
        if !state.enabled || state.use_original_hitbox || !state.affect_meshes {
            return None;
        }
        NaniteSettings::from_state(state).collision_detail()
    })
    .flatten()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::instance::{ClassHandle, Part, Variant};

    fn settings() -> NaniteSettings {
        NaniteSettings { falloff: QualityFalloff::Linear, full_distance: 100.0, lowest_distance: 500.0, levels: 5, hysteresis: 10.0, ..NaniteSettings::default() }
    }

    #[test]
    fn quality_curves_fall_from_full_to_minimum() {
        let mut settings = settings();
        assert_eq!(settings.quality_at(0.0), 1.0);
        assert_eq!(settings.quality_at(100.0), 1.0);
        assert!((settings.quality_at(300.0) - 0.5).abs() < 1e-5);
        assert_eq!(settings.quality_at(500.0), 0.0);
        assert_eq!(settings.quality_at(f32::INFINITY), 0.0);
        settings.falloff = QualityFalloff::Smooth;
        assert!((settings.quality_at(300.0) - 0.5).abs() < 1e-5);
        assert!(settings.quality_at(150.0) > 0.85);
        settings.falloff = QualityFalloff::Exponential;
        assert!(settings.quality_at(300.0) < 0.2);
        assert!(settings.quality_at(500.0).abs() < 1e-5);
        settings.falloff = QualityFalloff::Custom;
        settings.curve = NumberSequence::from_keypoints(vec![
            crate::datatypes::NumberSequenceKeypoint { time: 0.0, value: 1.0, envelope: 0.0 },
            crate::datatypes::NumberSequenceKeypoint { time: 0.5, value: 0.9, envelope: 0.0 },
            crate::datatypes::NumberSequenceKeypoint { time: 1.0, value: 0.0, envelope: 0.0 },
        ])
        .unwrap();
        assert!((settings.quality_at(300.0) - 0.9).abs() < 1e-5);
        assert!((settings.quality_at(400.0) - 0.45).abs() < 1e-5);
        settings.minimum_quality = 0.4;
        assert!((settings.quality_at(10_000.0) - 0.4).abs() < 1e-5);
        for falloff in [QualityFalloff::Linear, QualityFalloff::Smooth, QualityFalloff::Exponential, QualityFalloff::Custom] {
            settings.falloff = falloff;
            let mut last = 1.0;
            for step in 0..200 {
                let quality = settings.quality_at(step as f32 * 3.0);
                assert!(quality <= last + 1e-6);
                last = quality;
            }
        }
    }

    #[test]
    fn levels_split_quality_and_map_to_tiers() {
        let settings = settings();
        assert_eq!(settings.level_for_quality(1.0), 0);
        assert_eq!(settings.level_for_quality(0.81), 0);
        assert_eq!(settings.level_for_quality(0.79), 1);
        assert_eq!(settings.level_for_quality(0.0), 4);
        assert_eq!(settings.level_at(50.0), 0);
        assert_eq!(settings.level_at(10_000.0), 4);
        assert_eq!((0..5).map(|level| settings.tier(level)).collect::<Vec<_>>(), vec![0, 1, 2, 2, 3]);
        assert_eq!(settings.level_quality(0), 1.0);
        assert_eq!(settings.level_quality(4), 0.0);
        assert!((settings.mesh_ratio(4) - 0.1).abs() < 1e-6);
        assert!(settings.casts(0) && !settings.casts(4));
        let two = NaniteSettings { levels: 2, ..settings.clone() };
        assert_eq!((two.tier(0), two.tier(1)), (0, 3));
        let manual = NaniteSettings { manual: Some(0.3), ..settings };
        assert_eq!(manual.default_lod().level, manual.level_for_quality(0.3));
        let (lod, quality) = evaluate_lane(&manual, 0.0, None, false, 0, None);
        assert_eq!((lod.level, quality), (manual.level_for_quality(0.3), 0.3));
    }

    #[test]
    fn hysteresis_holds_levels_near_boundaries() {
        let settings = settings();
        let boundary = (100..500).map(|distance| distance as f32).find(|distance| settings.level_at(*distance) == 1).unwrap();
        assert_eq!(settings.next_level(None, boundary - 1.0), 0);
        assert_eq!(settings.next_level(Some(0), boundary + 5.0), 0);
        assert_eq!(settings.next_level(Some(0), boundary + 11.0), 1);
        assert_eq!(settings.next_level(Some(1), boundary - 5.0), 1);
        assert_eq!(settings.next_level(Some(1), boundary - 11.0), 0);
        assert_eq!(settings.next_level(Some(0), 10_000.0), 4);
        let culling = NaniteSettings { cull_distance: 300.0, ..settings.clone() };
        assert!(!culling.next_culled(None, 299.0));
        assert!(!culling.next_culled(Some(false), 305.0));
        assert!(culling.next_culled(Some(false), 311.0));
        assert!(culling.next_culled(Some(true), 295.0));
        assert!(!culling.next_culled(Some(true), 289.0));
        assert!(!settings.next_culled(None, 1.0e9));
        let bumpy = NaniteSettings {
            falloff: QualityFalloff::Custom,
            curve: NumberSequence::from_keypoints(vec![
                crate::datatypes::NumberSequenceKeypoint { time: 0.0, value: 0.0, envelope: 0.0 },
                crate::datatypes::NumberSequenceKeypoint { time: 0.5, value: 1.0, envelope: 0.0 },
                crate::datatypes::NumberSequenceKeypoint { time: 1.0, value: 0.0, envelope: 0.0 },
            ])
            .unwrap(),
            ..settings
        };
        assert!(bumpy.next_level(Some(2), 300.0) <= 4);
    }

    #[test]
    fn distance_scales_let_meshes_and_big_parts_keep_quality() {
        let settings = NaniteSettings { mesh_scale: 2.0, size_factor: 1.0, size_reference: 4.0, ..settings() };
        assert_eq!(settings.lane_scale(false, size_bucket(4.0)), 1.0);
        assert_eq!(settings.lane_scale(true, size_bucket(4.0)), 2.0);
        assert_eq!(settings.lane_scale(false, size_bucket(32.0)), 8.0);
        assert!(settings.lane_scale(false, size_bucket(1.0)) < 1.0);
        let (small, _) = evaluate_lane(&settings, 400.0, None, false, size_bucket(4.0), None);
        let (mesh, _) = evaluate_lane(&settings, 400.0, None, true, size_bucket(4.0), None);
        let (big, _) = evaluate_lane(&settings, 400.0, None, false, size_bucket(32.0), None);
        assert!(small.level > mesh.level);
        assert_eq!(big.level, 0);
        let plain = NaniteSettings { size_factor: 0.0, ..settings };
        assert_eq!(plain.lane_scale(false, size_bucket(1000.0)), 1.0);
    }

    #[test]
    fn facing_keeps_its_direction_until_it_drifts() {
        let key = IVec3::new(20, 0, 0);
        let facing = facing_for(Vec3::new(0.0, 16.0, 16.0), key, 1.0, None).expect("far cells face the tracker");
        assert!(facing.direction.x < -0.99);
        assert_eq!(facing_for(Vec3::new(0.0, 40.0, 16.0), key, 1.0, Some(facing)), Some(facing));
        assert_ne!(facing_for(Vec3::new(656.0, 16.0, -400.0), key, 1.0, Some(facing)), Some(facing));
        assert_eq!(facing_for(Vec3::new(650.0, 16.0, 16.0), key, 1.0, None), None);
        let settings = NaniteSettings { levels: 2, ..settings() };
        assert_eq!(evaluate_lane(&settings, 10.0, Some(facing), false, 0, None).0.facing, None);
        assert_eq!(evaluate_lane(&settings, 1000.0, Some(facing), false, 0, None).0.facing, Some(facing));
    }

    fn part_at(parent: &Instance, x: f32) -> Part {
        let part = Part::new();
        part.update(|state| state.cframe = crate::datatypes::CFrame::from_position(x, 0.0, 0.0));
        part.instance().set_parent(Some(parent)).unwrap();
        part
    }

    #[test]
    fn table_starts_members_at_the_default_and_refines_them() {
        let group = Instance::new("NaniteGroup").unwrap();
        group.set_property("DefaultQuality", Variant::Number(0.0)).unwrap();
        group.set_property("UpdateInterval", Variant::Number(1.0)).unwrap();
        let near = part_at(&group, 0.0);
        let far = part_at(&group, 5000.0);
        let forced = part_at(&group, 10.0);
        forced.set_attribute(crate::instance::nanite::QUALITY_ATTRIBUTE, Variant::Number(0.0)).unwrap();
        let skipped = part_at(&group, 5000.0);
        skipped.set_attribute(crate::instance::nanite::IGNORE_ATTRIBUTE, Variant::Bool(true)).unwrap();
        let nested = Instance::new("NaniteGroup").unwrap();
        nested.set_parent(Some(&group)).unwrap();
        let inner = part_at(&nested, 5000.0);
        let mut table = Table::default();
        let found = vec![(group.clone(), false), (nested.clone(), false)];
        table.sync_groups(&found, None, 0.0);
        assert_eq!(table.lod(near.ptr_id()).unwrap().level, 3);
        assert_eq!(table.lod(skipped.ptr_id()), None);
        assert_eq!(table.quality(inner.ptr_id()).unwrap().0, nested.ptr_id());
        assert_eq!(table.quality(far.ptr_id()).unwrap().0, group.ptr_id());
        table.take_changed();
        table.sync_groups(&found, Some(Vec3::ZERO), 0.0);
        let changed = table.take_changed();
        assert!(changed.contains(&near.ptr_id()));
        assert!(!changed.contains(&skipped.ptr_id()));
        assert_eq!(table.lod(near.ptr_id()).unwrap().level, 0);
        assert_eq!(table.lod(forced.ptr_id()).unwrap().level, 3);
        assert_eq!(table.lod(far.ptr_id()).unwrap().level, 3);
        assert!(table.lod(far.ptr_id()).unwrap().facing.is_some());
        assert_eq!(table.quality(near.ptr_id()).unwrap().1.quality, 1.0);
        table.sync_groups(&found, Some(Vec3::ZERO), 0.1);
        assert!(table.take_changed().is_empty());
        let update = |position: Vec3| MemberUpdate { position, size: Vec3::new(4.0, 1.0, 2.0), quality: None, ignore: false };
        assert_eq!(table.update_member(near.ptr_id(), update(Vec3::new(5000.0, 0.0, 0.0))).unwrap().level, 3);
        assert_eq!(table.update_member(near.ptr_id(), MemberUpdate { quality: Some(1.0), ..update(Vec3::new(5000.0, 0.0, 0.0)) }).unwrap().level, 0);
        assert_eq!(table.update_member(near.ptr_id(), MemberUpdate { ignore: true, ..update(Vec3::new(5000.0, 0.0, 0.0)) }), None);
        assert_eq!(table.update_member(near.ptr_id(), update(Vec3::new(-6000.0, 0.0, 0.0))).unwrap().level, 3);
        group.set_property("ManualQuality", Variant::Number(1.0)).unwrap();
        table.sync_groups(&found, Some(Vec3::ZERO), 0.0);
        assert!(table.take_changed().contains(&far.ptr_id()));
        assert_eq!(table.lod(far.ptr_id()).unwrap().level, 0);
        group.set_property("Enabled", Variant::Bool(false)).unwrap();
        table.sync_groups(&found, Some(Vec3::ZERO), 0.0);
        assert!(table.take_changed().contains(&far.ptr_id()));
        assert_eq!(table.lod(far.ptr_id()), None);
        assert!(table.lod(inner.ptr_id()).is_some());
        table.sync_groups(&[(group.clone(), false)], Some(Vec3::ZERO), 0.0);
        assert_eq!(table.quality(inner.ptr_id()), None);
    }

    #[test]
    fn collision_detail_is_opt_in_and_fixed() {
        let group = Instance::new("NaniteGroup").unwrap();
        let mesh = Instance::new("MeshPart").unwrap();
        mesh.set_parent(Some(&group)).unwrap();
        let block = part_at(&group, 0.0);
        assert_eq!(collision_detail(&mesh), None);
        group.set_property("UseOriginalHitbox", Variant::Bool(false)).unwrap();
        group.set_property("CollisionQuality", Variant::Number(0.0)).unwrap();
        assert_eq!(collision_detail(&mesh), Some(100));
        assert_eq!(collision_detail(block.instance()), None);
        group.set_property("CollisionQuality", Variant::Number(1.0)).unwrap();
        assert_eq!(collision_detail(&mesh), None);
        group.set_property("CollisionQuality", Variant::Number(0.5)).unwrap();
        let detail = collision_detail(&mesh).unwrap();
        assert!(detail > 100 && detail < 1000);
        mesh.set_attribute(crate::instance::nanite::IGNORE_ATTRIBUTE, Variant::Bool(true)).unwrap();
        assert_eq!(collision_detail(&mesh), None);
    }
}
