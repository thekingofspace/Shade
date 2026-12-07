use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use bevy::math::{IVec3, Vec2, Vec3, Vec4};
use parking_lot::RwLock;
use rayon::prelude::*;

use crate::instance::WeakInstance;

pub const BLOCK: i32 = 16;
pub const BLOCK_VOLUME: usize = (BLOCK * BLOCK * BLOCK) as usize;
pub const LIMIT: f32 = 4.0;
pub const MAX_PALETTE: usize = 255;
pub const MAX_VOXELS_PER_EDIT: u64 = 64_000_000;

static WAVE_CLOCK: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

pub fn set_wave_clock(seconds: f32) {
    WAVE_CLOCK.store(seconds.to_bits(), std::sync::atomic::Ordering::Relaxed);
}

pub fn wave_clock() -> f32 {
    f32::from_bits(WAVE_CLOCK.load(std::sync::atomic::Ordering::Relaxed))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WaveComponent {
    pub length: f32,
    pub amplitude: f32,
    pub turn: Vec2,
    pub phase: f32,
    pub speed: f32,
}

pub const WAVE_COMPONENTS: [WaveComponent; 8] = [
    WaveComponent { length: 1.0, amplitude: 0.62, turn: Vec2::new(1.0, 0.0), phase: 0.0, speed: 1.0 },
    WaveComponent { length: 0.74, amplitude: 0.38, turn: Vec2::new(0.8208, 0.5712), phase: 2.4, speed: 0.8602 },
    WaveComponent { length: 0.5476, amplitude: 0.28, turn: Vec2::new(0.6243, -0.7812), phase: 4.7999, speed: 0.74 },
    WaveComponent { length: 0.4052, amplitude: 0.2, turn: Vec2::new(0.7556, 0.6551), phase: 0.9167, speed: 0.6366 },
    WaveComponent { length: 0.2999, amplitude: 0.15, turn: Vec2::new(0.9877, -0.1563), phase: 3.3167, speed: 0.5476 },
    WaveComponent { length: 0.2219, amplitude: 0.1, turn: Vec2::new(0.8856, -0.4644), phase: 5.7166, speed: 0.4711 },
    WaveComponent { length: 0.1642, amplitude: 0.075, turn: Vec2::new(0.6455, 0.7637), phase: 1.8334, speed: 0.4052 },
    WaveComponent { length: 0.1215, amplitude: 0.05, turn: Vec2::new(0.6976, -0.7165), phase: 4.2333, speed: 0.3486 },
];

pub const MAX_STEEPNESS: f32 = 0.9;
pub const MAX_WAVE_TRAINS: usize = 16;
pub const MAX_WAVE_DETAIL: u32 = WAVE_COMPONENTS.len() as u32;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WaveLayer {
    pub amplitude: f32,
    pub wavelength: f32,
    pub speed: f32,
    pub direction: Vec2,
    pub choppiness: f32,
    pub detail: u32,
    pub phase: f32,
}

impl Default for WaveLayer {
    fn default() -> Self {
        Self { amplitude: 0.5, wavelength: 12.0, speed: 4.0, direction: Vec2::X, choppiness: 0.6, detail: MAX_WAVE_DETAIL, phase: 0.0 }
    }
}

fn heading(direction: Vec2) -> Vec2 {
    if direction.is_finite() && direction.length() > 0.0001 { direction.normalize() } else { Vec2::X }
}

impl WaveLayer {
    pub fn trains(&self) -> impl Iterator<Item = WaveTrain> + '_ {
        let detail = self.detail.clamp(1, MAX_WAVE_DETAIL) as usize;
        let used = &WAVE_COMPONENTS[..detail];
        let norm = used.iter().map(|component| component.amplitude * component.amplitude).sum::<f32>().sqrt().max(0.0001);
        let base = heading(self.direction);
        used.iter().map(move |component| WaveTrain {
            amplitude: self.amplitude * component.amplitude / norm,
            wavelength: self.wavelength * component.length,
            speed: self.speed * component.speed,
            direction: Vec2::new(base.x * component.turn.x - base.y * component.turn.y, base.x * component.turn.y + base.y * component.turn.x),
            choppiness: self.choppiness,
            phase: self.phase + component.phase,
        })
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WaveTrain {
    pub amplitude: f32,
    pub wavelength: f32,
    pub speed: f32,
    pub direction: Vec2,
    pub choppiness: f32,
    pub phase: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WaveSpec {
    trains: [WaveTrain; MAX_WAVE_TRAINS],
    count: usize,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BakedTrain {
    pub direction: Vec2,
    pub k: f32,
    pub omega: f32,
    pub amplitude: f32,
    pub horizontal: f32,
    pub phase: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BakedWaves {
    pub trains: [BakedTrain; MAX_WAVE_TRAINS],
    pub count: usize,
    pub amplitude: f32,
}

fn smoothstep(low: f32, high: f32, x: f32) -> f32 {
    let t = ((x - low) / (high - low)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

impl WaveSpec {
    pub fn from_layers(layers: &[WaveLayer]) -> Option<Self> {
        let mut spec = Self { trains: [WaveTrain::default(); MAX_WAVE_TRAINS], count: 0 };
        for train in layers.iter().flat_map(WaveLayer::trains) {
            if spec.count == MAX_WAVE_TRAINS {
                break;
            }
            if train.amplitude > 0.0 && train.amplitude.is_finite() && train.wavelength.is_finite() && train.speed.is_finite() {
                spec.trains[spec.count] = train;
                spec.count += 1;
            }
        }
        (spec.count > 0).then_some(spec)
    }

    pub fn single(layer: WaveLayer) -> Option<Self> {
        Self::from_layers(&[layer])
    }

    pub fn trains(&self) -> &[WaveTrain] {
        &self.trains[..self.count]
    }

    pub fn cutoff(voxel_size: f32) -> f32 {
        voxel_size * 3.0
    }

    pub fn bake(&self, voxel_size: f32) -> BakedWaves {
        let cutoff = Self::cutoff(voxel_size);
        let mut baked = BakedWaves { trains: [BakedTrain::default(); MAX_WAVE_TRAINS], count: self.count, amplitude: 0.0 };
        let mut steepness = 0.0;
        let mut energy = 0.0;
        for (slot, train) in baked.trains.iter_mut().zip(self.trains()) {
            let wavelength = train.wavelength.max(0.1);
            let amplitude = train.amplitude * smoothstep(cutoff, cutoff * 2.0, wavelength);
            let k = std::f32::consts::TAU / wavelength;
            *slot = BakedTrain { direction: heading(train.direction), k, omega: train.speed * k, amplitude, horizontal: amplitude * train.choppiness.clamp(0.0, 1.0), phase: train.phase };
            steepness += k * slot.horizontal;
            energy += train.amplitude * train.amplitude;
        }
        if steepness > MAX_STEEPNESS {
            let scale = MAX_STEEPNESS / steepness;
            for slot in &mut baked.trains[..baked.count] {
                slot.horizontal *= scale;
            }
        }
        baked.amplitude = energy.sqrt();
        baked
    }

    pub fn height(&self, position: Vec3, time: f32, voxel_size: f32) -> f32 {
        self.bake(voxel_size).height(position, time)
    }

    pub fn offset(&self, flat: Vec2, time: f32, voxel_size: f32) -> Vec3 {
        self.bake(voxel_size).sample(flat, time).0
    }
}

impl BakedWaves {
    pub fn steepness(&self) -> f32 {
        self.trains[..self.count].iter().map(|train| train.k * train.horizontal).sum()
    }

    pub fn sample(&self, flat: Vec2, time: f32) -> (Vec3, Vec3) {
        let mut offset = Vec3::ZERO;
        let mut fold = Vec3::ZERO;
        for train in &self.trains[..self.count] {
            let theta = train.k * train.direction.dot(flat) - time * train.omega + train.phase;
            let (sin, cos) = theta.sin_cos();
            let direction = train.direction;
            offset += Vec3::new(direction.x * train.horizontal * cos, train.amplitude * sin, direction.y * train.horizontal * cos);
            fold += Vec3::new(direction.x * direction.x, direction.y * direction.y, direction.x * direction.y) * (train.k * train.horizontal * sin);
        }
        (offset, fold)
    }

    pub fn height(&self, position: Vec3, time: f32) -> f32 {
        let target = Vec2::new(position.x, position.z);
        let mut origin = target;
        for _ in 0..4 {
            let (offset, fold) = self.sample(origin, time);
            let error = origin + Vec2::new(offset.x, offset.z) - target;
            let determinant = ((1.0 - fold.x) * (1.0 - fold.y) - fold.z * fold.z).max(0.05);
            origin -= Vec2::new((1.0 - fold.y) * error.x + fold.z * error.y, fold.z * error.x + (1.0 - fold.x) * error.y) / determinant;
        }
        self.sample(origin, time).0.y
    }

    pub fn uniforms(&self) -> [Vec4; MAX_WAVE_TRAINS * 2] {
        let mut out = [Vec4::ZERO; MAX_WAVE_TRAINS * 2];
        for (index, train) in self.trains[..self.count].iter().enumerate() {
            out[index * 2] = Vec4::new(train.direction.x, train.direction.y, train.k, train.omega);
            out[index * 2 + 1] = Vec4::new(train.amplitude, train.horizontal, train.phase, 0.0);
        }
        out
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum WaveSource {
    Modifier(WeakInstance),
    Layer(WaveLayer),
}

#[derive(Clone, Debug, PartialEq)]
pub struct SurfaceLook {
    pub color: [f32; 3],
    pub roughness: f32,
    pub metalness: f32,
    pub repeat: f32,
    pub color_map: String,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WaterLook {
    pub shallow: [f32; 3],
    pub deep: [f32; 3],
    pub clarity: f32,
    pub whitecaps: f32,
    pub shore_foam: f32,
    pub ripples: f32,
    pub scatter: f32,
    pub reflectance: f32,
    pub foam_color: [f32; 3],
}

impl Default for WaterLook {
    fn default() -> Self {
        Self { shallow: [0.22, 0.62, 0.62], deep: [0.03, 0.12, 0.2], clarity: 10.0, whitecaps: 1.0, shore_foam: 1.0, ripples: 1.0, scatter: 1.0, reflectance: 0.36, foam_color: [0.9, 0.94, 0.96] }
    }
}

#[derive(Clone)]
pub struct GrassHandle(pub Arc<crate::voxel::terrain::grass::GrassSet>);

impl PartialEq for GrassHandle {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl std::fmt::Debug for GrassHandle {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "GrassHandle({} layers)", self.0.layers.len())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct PaletteEntry {
    pub material: WeakInstance,
    pub wave: Option<WaveSpec>,
    pub can_collide: bool,
    pub blades: WeakInstance,
    pub water: bool,
    pub wave_sources: Vec<WaveSource>,
    pub surface: Option<SurfaceLook>,
    pub water_look: Option<WaterLook>,
    pub grass: Option<GrassHandle>,
    pub owner: u64,
}

impl Default for PaletteEntry {
    fn default() -> Self {
        Self {
            material: WeakInstance::new(),
            wave: None,
            can_collide: true,
            blades: WeakInstance::new(),
            water: false,
            wave_sources: Vec::new(),
            surface: None,
            water_look: None,
            grass: None,
            owner: 0,
        }
    }
}

#[derive(Clone)]
pub struct Block {
    pub density: Vec<f32>,
    pub material: Vec<u8>,
}

impl Block {
    pub fn empty() -> Self {
        Self { density: vec![LIMIT; BLOCK_VOLUME], material: vec![0; BLOCK_VOLUME] }
    }

    pub fn uniform(density: f32, material: u8) -> Self {
        Self { density: vec![density], material: vec![material] }
    }

    pub fn is_uniform(&self) -> bool {
        self.density.len() == 1
    }

    #[inline]
    pub fn get(&self, index: usize) -> (f32, u8) {
        if self.density.len() == 1 { (self.density[0], self.material[0]) } else { (self.density[index], self.material[index]) }
    }

    pub fn expanded(&self) -> Self {
        if self.is_uniform() { Self { density: vec![self.density[0]; BLOCK_VOLUME], material: vec![self.material[0]; BLOCK_VOLUME] } } else { self.clone() }
    }

    pub fn compact(self) -> Self {
        let (Some(first), Some(material)) = (self.density.first().copied(), self.material.first().copied()) else {
            return self;
        };
        if self.is_uniform() || !(self.density.iter().all(|value| value.to_bits() == first.to_bits()) && self.material.iter().all(|value| *value == material)) {
            return self;
        }
        Self::uniform(first, material)
    }

    pub fn same_as(&self, other: &Block) -> bool {
        match (self.is_uniform(), other.is_uniform()) {
            (true, true) | (false, false) => self.density == other.density && self.material == other.material,
            _ => false,
        }
    }

    pub fn index(local: IVec3) -> usize {
        (local.x + local.y * BLOCK + local.z * BLOCK * BLOCK) as usize
    }

    pub fn memory(&self) -> usize {
        self.density.len() * 5 + std::mem::size_of::<Self>()
    }

    fn is_air(&self) -> bool {
        self.density.iter().all(|density| *density >= LIMIT)
    }
}

pub struct VoxelField {
    voxel_size: f32,
    pub(crate) blocks: HashMap<IVec3, Block>,
    palette: Vec<PaletteEntry>,
    dirty: HashSet<IVec3>,
    palette_revision: u64,
    free_palette: Vec<u8>,
}

pub type SharedField = Arc<RwLock<VoxelField>>;

pub fn new_shared(voxel_size: f32) -> SharedField {
    Arc::new(RwLock::new(VoxelField::new(voxel_size)))
}

fn smooth_min(a: f32, b: f32, k: f32) -> f32 {
    if k <= 0.0 {
        return a.min(b);
    }
    let h = (0.5 + 0.5 * (b - a) / k).clamp(0.0, 1.0);
    b + (a - b) * h - k * h * (1.0 - h)
}

pub fn block_of(voxel: IVec3) -> (IVec3, IVec3) {
    let block = IVec3::new(voxel.x.div_euclid(BLOCK), voxel.y.div_euclid(BLOCK), voxel.z.div_euclid(BLOCK));
    (block, voxel - block * BLOCK)
}

impl VoxelField {
    pub fn new(voxel_size: f32) -> Self {
        Self { voxel_size: voxel_size.max(0.05), blocks: HashMap::new(), palette: vec![PaletteEntry::default()], dirty: HashSet::new(), palette_revision: 0, free_palette: Vec::new() }
    }

    pub fn voxel_size(&self) -> f32 {
        self.voxel_size
    }

    pub fn set_voxel_size(&mut self, voxel_size: f32) {
        let voxel_size = voxel_size.max(0.05);
        if (voxel_size - self.voxel_size).abs() > f32::EPSILON {
            self.clear();
            self.voxel_size = voxel_size;
        }
    }

    pub fn palette(&self) -> &[PaletteEntry] {
        &self.palette
    }

    pub fn palette_revision(&self) -> u64 {
        self.palette_revision
    }

    pub fn palette_index(&mut self, entry: PaletteEntry) -> u8 {
        if let Some(index) = self.palette.iter().position(|existing| *existing == entry) {
            return index as u8;
        }
        if self.palette.len() >= MAX_PALETTE {
            return 0;
        }
        self.palette.push(entry);
        self.palette_revision += 1;
        (self.palette.len() - 1) as u8
    }

    pub fn reserve_palette(&mut self, entry: PaletteEntry) -> Option<u8> {
        if let Some(index) = self.free_palette.pop() {
            self.palette[index as usize] = entry;
            self.palette_revision += 1;
            return Some(index);
        }
        if self.palette.len() >= MAX_PALETTE {
            return None;
        }
        self.palette.push(entry);
        self.palette_revision += 1;
        Some((self.palette.len() - 1) as u8)
    }

    pub fn set_palette(&mut self, index: u8, entry: PaletteEntry) -> bool {
        match self.palette.get_mut(index as usize) {
            Some(existing) if index > 0 && *existing != entry => {
                *existing = entry;
                self.palette_revision += 1;
                true
            }
            _ => false,
        }
    }

    pub fn release_palette(&mut self, index: u8) {
        if index == 0 || index as usize >= self.palette.len() || self.free_palette.contains(&index) {
            return;
        }
        self.palette[index as usize] = PaletteEntry { can_collide: false, owner: u64::MAX, ..PaletteEntry::default() };
        self.free_palette.push(index);
        self.palette_revision += 1;
    }

    pub fn block(&self, coord: IVec3) -> Option<&Block> {
        self.blocks.get(&coord)
    }

    pub fn memory(&self) -> usize {
        self.blocks.values().map(Block::memory).sum()
    }

    pub fn apply_blocks(&mut self, blocks: Vec<(IVec3, Option<Block>)>, force: bool) -> usize {
        let mut changed = 0;
        for (coord, block) in blocks {
            let differs = match (&block, self.blocks.get(&coord)) {
                (Some(new), Some(old)) => !new.same_as(old),
                (None, None) => false,
                _ => true,
            };
            if !differs && !force {
                continue;
            }
            changed += 1;
            match block {
                Some(block) => {
                    self.blocks.insert(coord, block);
                }
                None => {
                    self.blocks.remove(&coord);
                }
            }
            self.mark(coord);
        }
        changed
    }

    pub fn mark_blocks(&mut self, coords: impl IntoIterator<Item = IVec3>) {
        for coord in coords {
            if self.blocks.contains_key(&coord) {
                self.mark(coord);
            }
        }
    }

    pub fn set_wave(&mut self, index: usize, wave: Option<WaveSpec>) {
        if let Some(entry) = self.palette.get_mut(index)
            && entry.wave != wave
        {
            entry.wave = wave;
            self.palette_revision += 1;
        }
    }

    pub fn replace_material(&mut self, from: &WeakInstance, to: &WeakInstance) -> usize {
        let mut count = 0;
        for entry in self.palette.iter_mut().skip(1) {
            if entry.material == *from {
                entry.material = to.clone();
                count += 1;
            }
        }
        if count > 0 {
            self.palette_revision += 1;
        }
        count
    }

    pub fn block_count(&self) -> usize {
        self.blocks.len()
    }

    pub fn take_dirty(&mut self) -> HashSet<IVec3> {
        std::mem::take(&mut self.dirty)
    }

    pub fn sample(&self, voxel: IVec3) -> (f32, u8) {
        let (block, local) = block_of(voxel);
        match self.blocks.get(&block) {
            Some(data) => data.get(Block::index(local)),
            None => (LIMIT, 0),
        }
    }

    pub fn density_at(&self, world: Vec3) -> f32 {
        let scaled = world / self.voxel_size;
        let base = scaled.floor();
        let t = scaled - base;
        let origin = base.as_ivec3();
        let mut total = 0.0;
        for corner in 0..8 {
            let offset = IVec3::new(corner & 1, (corner >> 1) & 1, (corner >> 2) & 1);
            let weight = (if offset.x == 1 { t.x } else { 1.0 - t.x }) * (if offset.y == 1 { t.y } else { 1.0 - t.y }) * (if offset.z == 1 { t.z } else { 1.0 - t.z });
            total += self.sample(origin + offset).0 * weight;
        }
        total * self.voxel_size
    }

    pub fn material_at(&self, world: Vec3) -> Option<u8> {
        let center = (world / self.voxel_size).round().as_ivec3();
        let mut best: Option<(f32, u8)> = None;
        for z in -1..=1 {
            for y in -1..=1 {
                for x in -1..=1 {
                    let (density, material) = self.sample(center + IVec3::new(x, y, z));
                    if density < 0.0 && best.is_none_or(|(current, _)| density < current) {
                        best = Some((density, material));
                    }
                }
            }
        }
        best.map(|(_, material)| material)
    }

    pub fn clear(&mut self) {
        let coords: Vec<IVec3> = self.blocks.keys().copied().collect();
        for coord in coords {
            self.mark(coord);
        }
        self.blocks.clear();
    }

    pub fn mark_all(&mut self) {
        let coords: Vec<IVec3> = self.blocks.keys().copied().collect();
        for coord in coords {
            self.mark(coord);
        }
    }

    fn mark(&mut self, coord: IVec3) {
        for z in -1..=1 {
            for y in -1..=1 {
                for x in -1..=1 {
                    self.dirty.insert(coord + IVec3::new(x, y, z));
                }
            }
        }
    }

    pub fn edit<F>(&mut self, min: Vec3, max: Vec3, operation: F) -> Result<usize, String>
    where
        F: Fn(&VoxelField, Vec3, IVec3, f32, u8) -> Option<(f32, u8)> + Sync,
    {
        let low = (min / self.voxel_size).floor().as_ivec3() - IVec3::ONE;
        let high = (max / self.voxel_size).ceil().as_ivec3() + IVec3::ONE;
        let extent = (high - low + IVec3::ONE).max(IVec3::ZERO).as_u64vec3();
        if extent.x * extent.y * extent.z > MAX_VOXELS_PER_EDIT {
            return Err(format!("that area is too large ({} voxels; the limit is {MAX_VOXELS_PER_EDIT})", extent.x * extent.y * extent.z));
        }
        let (block_low, _) = block_of(low);
        let (block_high, _) = block_of(high);
        let mut coords = Vec::new();
        for z in block_low.z..=block_high.z {
            for y in block_low.y..=block_high.y {
                for x in block_low.x..=block_high.x {
                    coords.push(IVec3::new(x, y, z));
                }
            }
        }
        let voxel_size = self.voxel_size;
        let field = &*self;
        let results: Vec<(IVec3, Option<Block>)> = coords
            .par_iter()
            .filter_map(|coord| {
                let mut block = field.blocks.get(coord).map(Block::expanded).unwrap_or_else(Block::empty);
                let start = (low - *coord * BLOCK).max(IVec3::ZERO);
                let end = (high - *coord * BLOCK).min(IVec3::splat(BLOCK - 1));
                if start.cmpgt(end).any() {
                    return None;
                }
                let mut changed = false;
                for z in start.z..=end.z {
                    for y in start.y..=end.y {
                        for x in start.x..=end.x {
                            let local = IVec3::new(x, y, z);
                            let voxel = *coord * BLOCK + local;
                            let index = Block::index(local);
                            let world = voxel.as_vec3() * voxel_size;
                            if let Some((density, material)) = operation(field, world, voxel, block.density[index], block.material[index]) {
                                let density = density.clamp(-LIMIT, LIMIT);
                                if density != block.density[index] || material != block.material[index] {
                                    block.density[index] = density;
                                    block.material[index] = material;
                                    changed = true;
                                }
                            }
                        }
                    }
                }
                changed.then(|| (*coord, (!block.is_air()).then(|| block.compact())))
            })
            .collect();
        let count = results.len();
        for (coord, block) in results {
            match block {
                Some(block) => {
                    self.blocks.insert(coord, block);
                }
                None => {
                    self.blocks.remove(&coord);
                }
            }
            self.mark(coord);
        }
        Ok(count)
    }

    pub fn union<S>(&mut self, min: Vec3, max: Vec3, smoothing: f32, sample: S) -> Result<usize, String>
    where
        S: Fn(Vec3) -> Option<(f32, u8)> + Sync,
    {
        let voxel_size = self.voxel_size;
        let k = smoothing / voxel_size;
        self.edit(min, max, |_, world, _, old, old_material| {
            let (distance, material) = sample(world)?;
            let new = distance / voxel_size;
            let combined = smooth_min(old, new, k);
            let material = if new < old { material } else { old_material };
            Some((combined, material))
        })
    }

    pub fn subtract<S>(&mut self, min: Vec3, max: Vec3, sample: S) -> Result<usize, String>
    where
        S: Fn(Vec3) -> Option<f32> + Sync,
    {
        let voxel_size = self.voxel_size;
        self.edit(min, max, |_, world, _, old, material| {
            let distance = sample(world)?;
            Some((old.max(-distance / voxel_size), material))
        })
    }

    pub fn warp(&mut self, center: Vec3, radius: f32, amount: f32, material: Option<u8>) -> Result<usize, String> {
        let radius = radius.max(self.voxel_size * 0.5);
        let voxel_size = self.voxel_size;
        let reach = Vec3::splat(radius);
        self.edit(center - reach, center + reach, |_, world, _, old, old_material| {
            let distance = world.distance(center);
            if distance >= radius {
                return None;
            }
            let t = 1.0 - distance / radius;
            let falloff = t * t * (3.0 - 2.0 * t);
            let new = old - amount / voxel_size * falloff;
            let material = match material {
                Some(material) if amount > 0.0 && (old >= 0.0 || falloff > 0.35) => material,
                _ => old_material,
            };
            Some((new, material))
        })
    }

    pub fn smooth(&mut self, center: Vec3, radius: f32, strength: f32) -> Result<usize, String> {
        let radius = radius.max(self.voxel_size);
        let strength = strength.clamp(0.0, 1.0);
        let reach = Vec3::splat(radius);
        self.edit(center - reach, center + reach, |field, world, voxel, old, material| {
            let distance = world.distance(center);
            if distance >= radius {
                return None;
            }
            let mut total = 0.0;
            for offset in [IVec3::X, IVec3::NEG_X, IVec3::Y, IVec3::NEG_Y, IVec3::Z, IVec3::NEG_Z] {
                total += field.sample(voxel + offset).0;
            }
            let average = total / 6.0;
            let falloff = 1.0 - distance / radius;
            Some((old + (average - old) * strength * falloff, material))
        })
    }

    fn water_at(&self, point: Vec3) -> Option<Option<WaveSpec>> {
        let voxel = (point / self.voxel_size).round().as_ivec3();
        let (density, material) = self.sample(voxel);
        if density >= 0.0 {
            return None;
        }
        let entry = self.palette.get(material as usize)?;
        entry.water.then_some(entry.wave)
    }

    pub fn has_water(&self) -> bool {
        self.palette.iter().any(|entry| entry.water)
    }

    pub fn water_surface(&self, point: Vec3, time: f32) -> Option<f32> {
        let (base, wave) = self.water_base(point)?;
        Some(base + wave.map(|wave| wave.height(Vec3::new(point.x, base, point.z), time, self.voxel_size)).unwrap_or(0.0))
    }

    pub fn water_base(&self, point: Vec3) -> Option<(f32, Option<WaveSpec>)> {
        if !self.has_water() {
            return None;
        }
        let step = self.voxel_size;
        let reach = 6.0_f32.max(step * 4.0);
        let mut found: Option<(f32, Option<WaveSpec>)> = None;
        if let Some(wave) = self.water_at(point) {
            let mut y = point.y;
            for _ in 0..512 {
                let next = y + step;
                if self.water_at(Vec3::new(point.x, next, point.z)).is_none() {
                    break;
                }
                y = next;
            }
            found = Some((y, wave));
        } else {
            let mut y = point.y + reach;
            let bottom = point.y - reach;
            while y > bottom {
                let sample = Vec3::new(point.x, y, point.z);
                if self.density_at(sample) < 0.0 {
                    if let Some(wave) = self.water_at(sample) {
                        found = Some((y, wave));
                    }
                    break;
                }
                y -= step * 0.5;
            }
        }
        let (mut y, wave) = found?;
        let mut low = y;
        let mut high = y + step;
        if self.density_at(Vec3::new(point.x, high, point.z)) < 0.0 {
            high += step;
        }
        for _ in 0..10 {
            let middle = (low + high) * 0.5;
            if self.density_at(Vec3::new(point.x, middle, point.z)) < 0.0 {
                low = middle;
            } else {
                high = middle;
            }
        }
        y = (low + high) * 0.5;
        Some((y, wave))
    }

    pub fn raycast(&self, origin: Vec3, direction: Vec3, max_distance: f32) -> Option<(f32, Vec3)> {
        let direction = direction.try_normalize()?;
        let step_limit = self.voxel_size * LIMIT * 0.9;
        let mut travelled = 0.0;
        let mut previous = self.density_at(origin);
        if previous < 0.0 {
            return None;
        }
        while travelled < max_distance {
            let step = previous.clamp(self.voxel_size * 0.25, step_limit);
            let next = (travelled + step).min(max_distance);
            let density = self.density_at(origin + direction * next);
            if density < 0.0 {
                let mut low = travelled;
                let mut high = next;
                for _ in 0..12 {
                    let middle = (low + high) * 0.5;
                    if self.density_at(origin + direction * middle) < 0.0 {
                        high = middle;
                    } else {
                        low = middle;
                    }
                }
                let hit = origin + direction * high;
                let e = self.voxel_size * 0.5;
                let normal = Vec3::new(
                    self.density_at(hit + Vec3::X * e) - self.density_at(hit - Vec3::X * e),
                    self.density_at(hit + Vec3::Y * e) - self.density_at(hit - Vec3::Y * e),
                    self.density_at(hit + Vec3::Z * e) - self.density_at(hit - Vec3::Z * e),
                )
                .try_normalize()
                .unwrap_or(-direction);
                return Some((high, normal));
            }
            previous = density;
            travelled = next;
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unions_subtractions_and_warps_change_the_field() {
        let mut field = VoxelField::new(1.0);
        let center = Vec3::new(8.0, 8.0, 8.0);
        field.union(Vec3::splat(2.0), Vec3::splat(14.0), 0.0, |point| Some((point.distance(center) - 5.0, 3))).unwrap();
        assert!(field.density_at(center) < 0.0);
        assert!(field.density_at(Vec3::new(20.0, 8.0, 8.0)) > 0.0);
        assert_eq!(field.material_at(center), Some(3));
        assert!(!field.take_dirty().is_empty());
        field.subtract(Vec3::splat(6.0), Vec3::splat(10.0), |point| Some(point.distance(center) - 2.0)).unwrap();
        assert!(field.density_at(center) > 0.0);
        field.warp(center, 3.0, 4.0, Some(5)).unwrap();
        assert!(field.density_at(center) < 0.0);
        let (distance, normal) = field.raycast(Vec3::new(8.0, 30.0, 8.0), Vec3::NEG_Y, 50.0).unwrap();
        assert!((distance - 17.0).abs() < 1.0, "{distance}");
        assert!(normal.y > 0.7);
        field.clear();
        assert_eq!(field.block_count(), 0);
        assert!(field.density_at(center) > 0.0);
        assert!(field.edit(Vec3::splat(-10000.0), Vec3::splat(10000.0), |_, _, _, _, _| None).is_err());
    }

    #[test]
    fn gerstner_waves_stay_unfolded_and_heights_follow_the_displaced_surface() {
        let layer = WaveLayer { amplitude: 2.6, wavelength: 70.0, speed: 16.0, direction: Vec2::new(1.0, 0.35), choppiness: 1.0, detail: MAX_WAVE_DETAIL, phase: 0.0 };
        let wave = WaveSpec::single(layer).unwrap().bake(1.0);
        assert_eq!(wave.count, MAX_WAVE_DETAIL as usize);
        assert!(wave.steepness() <= MAX_STEEPNESS + 1e-4);
        let mut highest: f32 = 0.0;
        for step in 0..400 {
            let origin = Vec2::new(step as f32 * 1.7 - 300.0, step as f32 * 0.9 - 120.0);
            let time = step as f32 * 0.37;
            let offset = wave.sample(origin, time).0;
            let height = wave.height(Vec3::new(origin.x + offset.x, 0.0, origin.y + offset.z), time);
            assert!((height - offset.y).abs() < 0.02, "{height} vs {}", offset.y);
            highest = highest.max(offset.y);
        }
        assert!(highest > 1.5 && highest < 2.6 * 2.5, "{highest}");
        let simple = WaveSpec::single(WaveLayer { amplitude: 1.0, wavelength: 20.0, speed: 5.0, direction: Vec2::ZERO, choppiness: 0.0, detail: 1, phase: 0.0 }).unwrap();
        assert_eq!(simple.trains().len(), 1);
        let crest = simple.height(Vec3::new(5.0, 0.0, 0.0), 0.0, 1.0);
        assert!((crest - 1.0).abs() < 1e-4, "{crest}");
        let mixed = WaveSpec::from_layers(&[layer; 3]).unwrap();
        assert_eq!(mixed.trains().len(), MAX_WAVE_TRAINS);
        assert!(WaveSpec::from_layers(&[WaveLayer { amplitude: 0.0, ..layer }]).is_none());
    }
}
