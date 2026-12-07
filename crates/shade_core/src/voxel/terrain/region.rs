use std::collections::{BinaryHeap, HashMap};
use std::sync::{Arc, OnceLock};

use bevy::math::IVec2;
use parking_lot::Mutex;

use super::eval::{PlanInstance, evaluate_local_points};
use super::plan::RegionKind;

pub const TILE_CELLS: i32 = 64;
pub const BASIN_MARGIN: i32 = 64;
const MAX_TILES: usize = 192;

pub struct Tile {
    pub origin: [f32; 2],
    pub cell: f32,
    pub size: i32,
    pub channels: Vec<Vec<f32>>,
}

impl Tile {
    fn sample(&self, channel: usize, x: f32, z: f32) -> f32 {
        let values = &self.channels[channel.min(self.channels.len() - 1)];
        let gx = ((x - self.origin[0]) / self.cell).clamp(0.0, (self.size - 1) as f32 - 1e-3);
        let gz = ((z - self.origin[1]) / self.cell).clamp(0.0, (self.size - 1) as f32 - 1e-3);
        let (ix, iz) = (gx.floor() as i32, gz.floor() as i32);
        let (tx, tz) = (gx - ix as f32, gz - iz as f32);
        let at = |x: i32, z: i32| values[(z.min(self.size - 1) * self.size + x.min(self.size - 1)) as usize];
        let a = at(ix, iz) * (1.0 - tx) + at(ix + 1, iz) * tx;
        let b = at(ix, iz + 1) * (1.0 - tx) + at(ix + 1, iz + 1) * tx;
        a * (1.0 - tz) + b * tz
    }
}

type Slot = Arc<OnceLock<Arc<Tile>>>;

#[derive(Default)]
pub struct RegionCache {
    tiles: Mutex<(u64, HashMap<IVec2, (u64, Slot)>)>,
}

impl RegionCache {
    fn slot(&self, tile: IVec2) -> Slot {
        let mut guard = self.tiles.lock();
        let (clock, tiles) = &mut *guard;
        *clock += 1;
        let now = *clock;
        if let Some((stamp, slot)) = tiles.get_mut(&tile) {
            *stamp = now;
            return slot.clone();
        }
        if tiles.len() >= MAX_TILES {
            let mut stamps: Vec<u64> = tiles.values().map(|(stamp, _)| *stamp).collect();
            stamps.sort_unstable();
            let cutoff = stamps[stamps.len() / 2];
            tiles.retain(|_, (stamp, _)| *stamp > cutoff);
        }
        let slot: Slot = Arc::new(OnceLock::new());
        tiles.insert(tile, (now, slot.clone()));
        slot
    }

    pub fn len(&self) -> usize {
        self.tiles.lock().1.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

fn margin(kind: RegionKind, params: &[f32], cell: f32) -> i32 {
    match kind {
        RegionKind::Thermal | RegionKind::Hydraulic => params[0].round().clamp(1.0, 96.0) as i32 + 1,
        RegionKind::Blur => (params[0] / cell).ceil().clamp(0.0, 128.0) as i32 * 2 + 1,
        RegionKind::Basin => BASIN_MARGIN,
    }
}

fn cell_size(kind: RegionKind, params: &[f32]) -> f32 {
    let index = match kind {
        RegionKind::Thermal => 3,
        RegionKind::Hydraulic => 6,
        RegionKind::Blur => 1,
        RegionKind::Basin => 0,
    };
    params.get(index).copied().unwrap_or(2.0).clamp(0.25, 64.0)
}

impl PlanInstance {
    fn region_params(&self, index: usize) -> Vec<f32> {
        self.plan.regions[index].params.iter().map(|param| self.scalar(*param)).collect()
    }

    pub fn region_tile(&self, index: usize, tile: IVec2) -> Arc<Tile> {
        let slot = self.regions[index].slot(tile);
        slot.get_or_init(|| Arc::new(self.compute_tile(index, tile))).clone()
    }

    fn compute_tile(&self, index: usize, tile: IVec2) -> Tile {
        let definition = &self.plan.regions[index];
        let params = self.region_params(index);
        let cell = cell_size(definition.kind, &params);
        let margin = margin(definition.kind, &params, cell);
        let size = TILE_CELLS + margin * 2 + 2;
        let origin = [(tile.x * TILE_CELLS - margin) as f32 * cell, (tile.y * TILE_CELLS - margin) as f32 * cell];
        let count = (size * size) as usize;
        let mut xs = Vec::with_capacity(count);
        let mut zs = Vec::with_capacity(count);
        for z in 0..size {
            for x in 0..size {
                xs.push(origin[0] + x as f32 * cell);
                zs.push(origin[1] + z as f32 * cell);
            }
        }
        let results = evaluate_local_points(self, &definition.program, xs, vec![0.0; count], zs);
        let heights: Vec<f32> = (0..count)
            .map(|point| {
                let value = results.get(self, definition.input, point);
                if value.is_finite() { value } else { 0.0 }
            })
            .collect();
        let channels = match definition.kind {
            RegionKind::Thermal => vec![thermal(heights, size as usize, &params, cell)],
            RegionKind::Hydraulic => hydraulic(heights, size as usize, &params, cell),
            RegionKind::Blur => vec![blur(heights, size as usize, (params[0] / cell).round() as usize)],
            RegionKind::Basin => vec![basin_fill(&heights, size as usize)],
        };
        Tile { origin, cell, size, channels }
    }

    pub fn region_samples(&self, index: usize, channel: usize, xs: &[f32], zs: &[f32], out: &mut [f32]) {
        let params = self.region_params(index);
        let kind = self.plan.regions[index].kind;
        let cell = cell_size(kind, &params);
        let span = TILE_CELLS as f32 * cell;
        let mut current: Option<(IVec2, Arc<Tile>)> = None;
        for (slot, value) in out.iter_mut().enumerate() {
            let (x, z) = (xs[slot], zs[slot]);
            if !x.is_finite() || !z.is_finite() {
                *value = 0.0;
                continue;
            }
            let coord = IVec2::new((x / span).floor() as i32, (z / span).floor() as i32);
            let tile = match &current {
                Some((key, tile)) if *key == coord => tile.clone(),
                _ => {
                    let tile = self.region_tile(index, coord);
                    current = Some((coord, tile.clone()));
                    tile
                }
            };
            *value = tile.sample(channel, x, z);
        }
    }
}

const NEIGHBORS: [(i32, i32); 4] = [(1, 0), (-1, 0), (0, 1), (0, -1)];

pub fn thermal(mut heights: Vec<f32>, size: usize, params: &[f32], cell: f32) -> Vec<f32> {
    let iterations = params[0].round().clamp(1.0, 96.0) as usize;
    let talus = params[1].clamp(0.0, 89.0).to_radians().tan() * cell;
    let strength = params[2].clamp(0.0, 1.0);
    let mut delta = vec![0.0f32; heights.len()];
    let side = size as i32;
    for _ in 0..iterations {
        delta.fill(0.0);
        for z in 1..side - 1 {
            for x in 1..side - 1 {
                let index = (z * side + x) as usize;
                let here = heights[index];
                let mut total = 0.0;
                let mut largest: f32 = 0.0;
                let mut excess = [0.0f32; 4];
                for (slot, (dx, dz)) in NEIGHBORS.iter().enumerate() {
                    let other = heights[((z + dz) * side + x + dx) as usize];
                    let e = here - other - talus;
                    if e > 0.0 {
                        excess[slot] = e;
                        total += e;
                        largest = largest.max(e);
                    }
                }
                if total <= 0.0 {
                    continue;
                }
                let moved = strength * largest * 0.5;
                for (slot, (dx, dz)) in NEIGHBORS.iter().enumerate() {
                    if excess[slot] > 0.0 {
                        let share = moved * excess[slot] / total;
                        delta[((z + dz) * side + x + dx) as usize] += share;
                        delta[index] -= share;
                    }
                }
            }
        }
        for (height, change) in heights.iter_mut().zip(&delta) {
            *height += change;
        }
    }
    heights
}

pub fn hydraulic(mut heights: Vec<f32>, size: usize, params: &[f32], cell: f32) -> Vec<Vec<f32>> {
    let iterations = params[0].round().clamp(1.0, 96.0) as usize;
    let rain = params[1].max(0.0);
    let erosion = params[2].clamp(0.0, 1.0);
    let deposition = params[3].clamp(0.0, 1.0);
    let evaporation = params[4].clamp(0.0, 1.0);
    let strength = params[5].max(0.0);
    let count = heights.len();
    let side = size as i32;
    let mut water = vec![0.0f32; count];
    let mut sediment = vec![0.0f32; count];
    let mut flow = vec![0.0f32; count];
    let mut deposit = vec![0.0f32; count];
    let mut water_delta = vec![0.0f32; count];
    let mut sediment_delta = vec![0.0f32; count];
    let mut moved = vec![0.0f32; count];
    let mut drop = vec![0.0f32; count];
    for _ in 0..iterations {
        for value in &mut water {
            *value += rain;
        }
        water_delta.fill(0.0);
        sediment_delta.fill(0.0);
        moved.fill(0.0);
        drop.fill(0.0);
        for z in 1..side - 1 {
            for x in 1..side - 1 {
                let index = (z * side + x) as usize;
                let level = heights[index] + water[index];
                let mut diffs = [0.0f32; 4];
                let mut total = 0.0;
                let mut steepest: f32 = 0.0;
                for (slot, (dx, dz)) in NEIGHBORS.iter().enumerate() {
                    let other = ((z + dz) * side + x + dx) as usize;
                    let diff = level - (heights[other] + water[other]);
                    if diff > 0.0 {
                        diffs[slot] = diff;
                        total += diff;
                    }
                    steepest = steepest.max(heights[index] - heights[other]);
                }
                drop[index] = steepest.max(0.0);
                if total <= 0.0 || water[index] <= 0.0 {
                    continue;
                }
                let amount = water[index].min(total * 0.5);
                let carried = sediment[index] * amount / water[index];
                moved[index] = amount;
                for (slot, (dx, dz)) in NEIGHBORS.iter().enumerate() {
                    if diffs[slot] > 0.0 {
                        let share = diffs[slot] / total;
                        let other = ((z + dz) * side + x + dx) as usize;
                        water_delta[other] += amount * share;
                        sediment_delta[other] += carried * share;
                    }
                }
                water_delta[index] -= amount;
                sediment_delta[index] -= carried;
            }
        }
        for index in 0..count {
            water[index] = (water[index] + water_delta[index]).max(0.0);
            sediment[index] = (sediment[index] + sediment_delta[index]).max(0.0);
            flow[index] += moved[index];
            let slope = (drop[index] / cell).max(0.02);
            let capacity = strength * moved[index] * slope;
            if sediment[index] > capacity {
                let settled = deposition * (sediment[index] - capacity);
                sediment[index] -= settled;
                heights[index] += settled;
                deposit[index] += settled;
            } else {
                let taken = (erosion * (capacity - sediment[index])).min(drop[index] * 0.25);
                sediment[index] += taken;
                heights[index] -= taken;
            }
            water[index] *= 1.0 - evaporation;
        }
    }
    let flow_scale = 1.0 / (rain.max(1e-4) * iterations as f32 * 4.0);
    let flow = flow.iter().map(|value| 1.0 - (-value * flow_scale).exp()).collect();
    let deposit = deposit.iter().map(|value| (value * 4.0).min(1.0)).collect();
    vec![heights, flow, deposit]
}

pub fn blur(heights: Vec<f32>, size: usize, radius: usize) -> Vec<f32> {
    if radius == 0 {
        return heights;
    }
    let mut values = heights;
    let mut scratch = vec![0.0f32; values.len()];
    let width = (radius * 2 + 1) as f32;
    for _ in 0..2 {
        for z in 0..size {
            let row = &values[z * size..(z + 1) * size];
            for x in 0..size {
                let low = x.saturating_sub(radius);
                let high = (x + radius).min(size - 1);
                let sum: f32 = row[low..=high].iter().sum();
                let pad = (radius as isize - x as isize).max(0) as f32 * row[0] + (x + radius).saturating_sub(size - 1) as f32 * row[size - 1];
                scratch[z * size + x] = (sum + pad) / width;
            }
        }
        for x in 0..size {
            for z in 0..size {
                let low = z.saturating_sub(radius);
                let high = (z + radius).min(size - 1);
                let mut sum = 0.0;
                for k in low..=high {
                    sum += scratch[k * size + x];
                }
                let pad = (radius as isize - z as isize).max(0) as f32 * scratch[x] + (z + radius).saturating_sub(size - 1) as f32 * scratch[(size - 1) * size + x];
                values[z * size + x] = (sum + pad) / width;
            }
        }
    }
    values
}

#[derive(PartialEq)]
struct Lowest(f32, usize);

impl Eq for Lowest {}

impl PartialOrd for Lowest {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Lowest {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        other.0.total_cmp(&self.0).then_with(|| other.1.cmp(&self.1))
    }
}

pub fn basin_fill(heights: &[f32], size: usize) -> Vec<f32> {
    let mut filled = heights.to_vec();
    let mut visited = vec![false; heights.len()];
    let mut queue = BinaryHeap::new();
    for z in 0..size {
        for x in 0..size {
            if x == 0 || z == 0 || x == size - 1 || z == size - 1 {
                let index = z * size + x;
                visited[index] = true;
                queue.push(Lowest(heights[index], index));
            }
        }
    }
    while let Some(Lowest(level, index)) = queue.pop() {
        let (x, z) = ((index % size) as i32, (index / size) as i32);
        for (dx, dz) in NEIGHBORS {
            let (nx, nz) = (x + dx, z + dz);
            if nx < 0 || nz < 0 || nx >= size as i32 || nz >= size as i32 {
                continue;
            }
            let next = nz as usize * size + nx as usize;
            if visited[next] {
                continue;
            }
            visited[next] = true;
            filled[next] = heights[next].max(level);
            queue.push(Lowest(filled[next], next));
        }
    }
    filled
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn region_operators_behave() {
        let size = 32;
        let bowl: Vec<f32> = (0..size * size)
            .map(|index| {
                let (x, z) = ((index % size) as f32 - 15.5, (index / size) as f32 - 15.5);
                let r = (x * x + z * z).sqrt();
                if r < 8.0 {
                    r * 0.5
                } else if r < 10.0 {
                    4.0
                } else {
                    4.0 - (r - 10.0) * 0.5
                }
            })
            .collect();
        let filled = basin_fill(&bowl, size);
        let center = 16 * size + 16;
        assert!(filled[center] > bowl[center] + 2.0, "the bowl fills: {} vs {}", filled[center], bowl[center]);
        assert!((filled[center] - 4.0).abs() < 0.3, "to the rim: {}", filled[center]);
        let cliff: Vec<f32> = (0..size * size).map(|index| if index % size < 16 { 20.0 } else { 0.0 }).collect();
        let eroded = thermal(cliff.clone(), size, &[20.0, 35.0, 0.5, 2.0], 2.0);
        let step_before = cliff[16 * size + 15] - cliff[16 * size + 16];
        let step_after = eroded[16 * size + 15] - eroded[16 * size + 16];
        assert!(step_after < step_before * 0.5, "thermal erosion softens the cliff: {step_after}");
        let total_before: f32 = cliff.iter().sum();
        let total_after: f32 = eroded.iter().sum();
        assert!((total_before - total_after).abs() < 1.0, "material is conserved");
        let blurred = blur(cliff.clone(), size, 2);
        assert!(blurred[16 * size + 15] < 20.0 && blurred[16 * size + 16] > 0.0);
        let slope: Vec<f32> = (0..size * size).map(|index| (index % size) as f32 * 0.8 + ((index / size) as f32 - 16.0).abs() * 0.4).collect();
        let channels = hydraulic(slope.clone(), size, &[40.0, 0.02, 0.3, 0.3, 0.04, 1.0, 2.0], 2.0);
        assert_eq!(channels.len(), 3);
        assert!(channels.iter().flatten().all(|value| value.is_finite()));
        let valley = channels[1][16 * size + 8];
        let ridge = channels[1][2 * size + 8];
        assert!(valley > ridge, "water gathers in the valley: {valley} vs {ridge}");
    }
}
