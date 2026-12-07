use bevy::math::{IVec3, Vec3};

use super::field::{BLOCK, VoxelField};

const SAMPLES: usize = (BLOCK + 2) as usize;
const CELLS: usize = (BLOCK + 1) as usize;
const DEPTH_SCAN: i32 = 48;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BladeSeed {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub palette: u8,
    pub random: [f32; 3],
    pub kind: u8,
    pub scale: f32,
    pub tint: [f32; 3],
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShorePoint {
    pub position: [f32; 3],
    pub palette: u8,
}

#[derive(Clone, Debug, Default)]
pub struct MeshData {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub weights: Vec<[f32; 4]>,
    pub indices: Vec<u32>,
    pub slots: [u8; 4],
    pub collider: Vec<[u32; 3]>,
    pub seeds: Vec<BladeSeed>,
    pub shore: Vec<ShorePoint>,
    pub depths: Vec<[f32; 2]>,
}

fn random(index: u32, salt: u32) -> f32 {
    let mut value = index.wrapping_mul(0x9e37_79b9) ^ salt.wrapping_mul(0x85eb_ca6b);
    value ^= value >> 16;
    value = value.wrapping_mul(0x7feb_352d);
    value ^= value >> 15;
    value = value.wrapping_mul(0x846c_a68b);
    value ^= value >> 16;
    (value & 0x00ff_ffff) as f32 / 16_777_216.0
}

impl MeshData {
    pub fn is_empty(&self) -> bool {
        self.indices.is_empty()
    }
}

fn sample_index(x: usize, y: usize, z: usize) -> usize {
    x + y * SAMPLES + z * SAMPLES * SAMPLES
}

fn cell_index(x: usize, y: usize, z: usize) -> usize {
    x + y * CELLS + z * CELLS * CELLS
}

struct Vertex {
    position: Vec3,
    normal: Vec3,
    materials: Vec<(u8, f32)>,
}

pub fn mesh_block(field: &VoxelField, coord: IVec3) -> MeshData {
    let mut density = vec![0.0f32; SAMPLES * SAMPLES * SAMPLES];
    let mut material = vec![0u8; SAMPLES * SAMPLES * SAMPLES];
    let origin = coord * BLOCK - IVec3::ONE;
    let mut inside = false;
    let mut outside = false;
    for z in 0..SAMPLES {
        for y in 0..SAMPLES {
            for x in 0..SAMPLES {
                let (value, id) = field.sample(origin + IVec3::new(x as i32, y as i32, z as i32));
                let index = sample_index(x, y, z);
                density[index] = value;
                material[index] = id;
                if value < 0.0 {
                    inside = true;
                } else {
                    outside = true;
                }
            }
        }
    }
    if !(inside && outside) {
        return MeshData::default();
    }
    let voxel_size = field.voxel_size();
    let palette = field.palette();
    let mut cells = vec![u32::MAX; CELLS * CELLS * CELLS];
    let mut vertices: Vec<Vertex> = Vec::new();
    const EDGES: [(usize, usize); 12] = [(0, 1), (2, 3), (4, 5), (6, 7), (0, 2), (1, 3), (4, 6), (5, 7), (0, 4), (1, 5), (2, 6), (3, 7)];
    for z in 0..CELLS {
        for y in 0..CELLS {
            for x in 0..CELLS {
                let mut corners = [0.0f32; 8];
                let mut ids = [0u8; 8];
                let mut mask = 0u8;
                for corner in 0..8 {
                    let index = sample_index(x + (corner & 1), y + ((corner >> 1) & 1), z + ((corner >> 2) & 1));
                    corners[corner] = density[index];
                    ids[corner] = material[index];
                    if corners[corner] < 0.0 {
                        mask |= 1 << corner;
                    }
                }
                if mask == 0 || mask == 0xff {
                    continue;
                }
                let mut sum = Vec3::ZERO;
                let mut count = 0.0;
                for (a, b) in EDGES {
                    let (da, db) = (corners[a], corners[b]);
                    if (da < 0.0) == (db < 0.0) {
                        continue;
                    }
                    let t = (da / (da - db)).clamp(0.0, 1.0);
                    let pa = Vec3::new((a & 1) as f32, ((a >> 1) & 1) as f32, ((a >> 2) & 1) as f32);
                    let pb = Vec3::new((b & 1) as f32, ((b >> 1) & 1) as f32, ((b >> 2) & 1) as f32);
                    sum += pa + (pb - pa) * t;
                    count += 1.0;
                }
                let local = sum / count;
                let gradient = Vec3::new(
                    (corners[1] - corners[0]) + (corners[3] - corners[2]) + (corners[5] - corners[4]) + (corners[7] - corners[6]),
                    (corners[2] - corners[0]) + (corners[3] - corners[1]) + (corners[6] - corners[4]) + (corners[7] - corners[5]),
                    (corners[4] - corners[0]) + (corners[5] - corners[1]) + (corners[6] - corners[2]) + (corners[7] - corners[3]),
                );
                let mut materials: Vec<(u8, f32)> = Vec::with_capacity(4);
                for corner in 0..8 {
                    if corners[corner] < 0.0 {
                        let weight = (-corners[corner]).min(1.0) + 0.05;
                        match materials.iter_mut().find(|(id, _)| *id == ids[corner]) {
                            Some((_, total)) => *total += weight,
                            None => materials.push((ids[corner], weight)),
                        }
                    }
                }
                cells[cell_index(x, y, z)] = vertices.len() as u32;
                vertices.push(Vertex {
                    position: (Vec3::new(x as f32, y as f32, z as f32) + local - Vec3::ONE) * voxel_size,
                    normal: gradient.try_normalize().unwrap_or(Vec3::Y),
                    materials,
                });
            }
        }
    }
    let mut indices: Vec<u32> = Vec::new();
    for z in 1..=BLOCK as usize {
        for y in 1..=BLOCK as usize {
            for x in 1..=BLOCK as usize {
                let base = density[sample_index(x, y, z)];
                for axis in 0..3 {
                    let (nx, ny, nz) = match axis {
                        0 => (x + 1, y, z),
                        1 => (x, y + 1, z),
                        _ => (x, y, z + 1),
                    };
                    let next = density[sample_index(nx, ny, nz)];
                    if (base < 0.0) == (next < 0.0) {
                        continue;
                    }
                    let cell = |ob: usize, oc: usize| -> u32 {
                        let (cx, cy, cz) = match axis {
                            0 => (x, y - ob, z - oc),
                            1 => (x - oc, y, z - ob),
                            _ => (x - ob, y - oc, z),
                        };
                        cells[cell_index(cx, cy, cz)]
                    };
                    let quad = [cell(0, 0), cell(1, 0), cell(1, 1), cell(0, 1)];
                    if quad.contains(&u32::MAX) {
                        continue;
                    }
                    let [a, b, c, d] = if base < 0.0 { quad } else { [quad[0], quad[3], quad[2], quad[1]] };
                    let diagonal_ac = vertices[a as usize].position.distance_squared(vertices[c as usize].position);
                    let diagonal_bd = vertices[b as usize].position.distance_squared(vertices[d as usize].position);
                    if diagonal_ac <= diagonal_bd {
                        indices.extend_from_slice(&[a, b, c, a, c, d]);
                    } else {
                        indices.extend_from_slice(&[a, b, d, b, c, d]);
                    }
                }
            }
        }
    }
    if indices.is_empty() {
        return MeshData::default();
    }
    let mut totals: Vec<(u8, f32)> = Vec::new();
    for vertex in &vertices {
        for (id, weight) in &vertex.materials {
            match totals.iter_mut().find(|(existing, _)| existing == id) {
                Some((_, total)) => *total += weight,
                None => totals.push((*id, *weight)),
            }
        }
    }
    totals.sort_by(|a, b| b.1.total_cmp(&a.1));
    let mut slots = [0u8; 4];
    for (slot, (id, _)) in totals.iter().take(4).enumerate() {
        slots[slot] = *id;
    }
    let slot_count = totals.len().min(4);
    let mut data = MeshData { slots, ..MeshData::default() };
    let mut dominant: Vec<u8> = Vec::with_capacity(vertices.len());
    for vertex in &vertices {
        let mut weights = [0.0f32; 4];
        let mut best = (0u8, f32::MIN);
        for (id, weight) in &vertex.materials {
            if *weight > best.1 {
                best = (*id, *weight);
            }
            if let Some(slot) = slots[..slot_count].iter().position(|existing| existing == id) {
                weights[slot] += weight;
            }
        }
        let total: f32 = weights.iter().sum();
        if total <= 0.0 {
            weights = [1.0, 0.0, 0.0, 0.0];
        } else {
            for weight in &mut weights {
                *weight /= total;
            }
        }
        dominant.push(best.0);
        data.positions.push(vertex.position.to_array());
        data.normals.push(vertex.normal.to_array());
        data.weights.push(weights);
    }
    let is_water = |id: u8| palette.get(id as usize).is_some_and(|entry| entry.water);
    let mut shore_cells: std::collections::HashSet<(i32, i32)> = std::collections::HashSet::new();
    for vertex in &vertices {
        if vertex.normal.y < -0.3 {
            continue;
        }
        let total: f32 = vertex.materials.iter().map(|(_, weight)| weight).sum();
        let Some((water_id, _)) = vertex.materials.iter().filter(|(id, _)| is_water(*id)).max_by(|a, b| a.1.total_cmp(&b.1)) else {
            continue;
        };
        let water: f32 = vertex.materials.iter().filter(|(id, _)| is_water(*id)).map(|(_, weight)| weight).sum();
        let share = water / total.max(0.0001);
        if !(0.1..=0.9).contains(&share) {
            continue;
        }
        let key = ((vertex.position.x / 1.5).floor() as i32, (vertex.position.z / 1.5).floor() as i32);
        if shore_cells.insert(key) {
            data.shore.push(ShorePoint { position: vertex.position.to_array(), palette: *water_id });
        }
    }
    if palette.iter().any(|entry| entry.water && entry.water_look.is_some()) {
        let looks_deep = |id: u8| palette.get(id as usize).is_some_and(|entry| entry.water && entry.water_look.is_some());
        let mut columns: std::collections::HashMap<(i32, i32, i32), f32> = std::collections::HashMap::new();
        let base = coord * BLOCK;
        let mut any = false;
        let depths: Vec<[f32; 2]> = vertices
            .iter()
            .map(|vertex| {
                if !vertex.materials.iter().any(|(id, _)| looks_deep(*id)) {
                    return [0.0, 0.0];
                }
                any = true;
                let voxel = base + (vertex.position / voxel_size).floor().as_ivec3();
                let depth = *columns.entry((voxel.x, voxel.y, voxel.z)).or_insert_with(|| {
                    for step in 1..=DEPTH_SCAN {
                        let (density, material) = field.sample(voxel - IVec3::Y * step);
                        if density < 0.0 && !palette.get(material as usize).is_some_and(|entry| entry.water) {
                            return step as f32 * voxel_size;
                        }
                    }
                    DEPTH_SCAN as f32 * voxel_size
                });
                [depth, 1.0]
            })
            .collect();
        if any {
            data.depths = depths;
        }
    }
    let collides = |id: u8| palette.get(id as usize).is_none_or(|entry| entry.can_collide);
    for triangle in indices.chunks_exact(3) {
        if triangle.iter().all(|index| collides(dominant[*index as usize])) {
            data.collider.push([triangle[0], triangle[1], triangle[2]]);
        }
    }
    let block_seed = (coord.x as u32).wrapping_mul(73_856_093) ^ (coord.y as u32).wrapping_mul(19_349_663) ^ (coord.z as u32).wrapping_mul(83_492_791);
    let mut densities: Vec<Vec<(u8, f32, u32)>> = vec![Vec::new(); palette.len()];
    for (id, entry) in palette.iter().enumerate() {
        if let Some(found) = entry.blades.upgrade().and_then(|blades| blades.with_state(|state: &crate::instance::voxel::BladeModifierState| (state.enabled && state.density > 0.0).then_some((state.density, state.seed as u32))).flatten()) {
            densities[id].push((0, found.0, found.1));
        }
        if let Some(grass) = &entry.grass {
            densities[id].extend(grass.0.densities());
        }
    }
    if densities.iter().any(|list| !list.is_empty()) {
        for (triangle_index, triangle) in indices.chunks_exact(3).enumerate() {
            let id = dominant[triangle[0] as usize];
            if dominant[triangle[1] as usize] != id || dominant[triangle[2] as usize] != id {
                continue;
            }
            let Some(layers) = densities.get(id as usize).filter(|layers| !layers.is_empty()) else {
                continue;
            };
            let [a, b, c] = [0, 1, 2].map(|corner| Vec3::from_array(data.positions[triangle[corner] as usize]));
            let cross = (b - a).cross(c - a);
            let area = cross.length() * 0.5;
            let Some(normal) = cross.try_normalize() else {
                continue;
            };
            if normal.y <= 0.0 {
                continue;
            }
            for (kind, density, seed) in layers {
                let key = block_seed ^ (triangle_index as u32).wrapping_mul(2_654_435_761) ^ seed.wrapping_mul(40_503) ^ (*kind as u32).wrapping_mul(0x632b_e5ab);
                let expected = area * density;
                let count = expected.floor() as u32 + u32::from(random(key, 7) < expected.fract());
                for blade in 0..count {
                    let salt = blade.wrapping_mul(31).wrapping_add(11);
                    let (mut u, mut v) = (random(key, salt), random(key, salt + 1));
                    if u + v > 1.0 {
                        u = 1.0 - u;
                        v = 1.0 - v;
                    }
                    let point = a + (b - a) * u + (c - a) * v;
                    data.seeds.push(BladeSeed {
                        position: point.to_array(),
                        normal: normal.to_array(),
                        palette: id,
                        random: [random(key, salt + 2), random(key, salt + 3), random(key, salt + 4)],
                        kind: *kind,
                        scale: 1.0,
                        tint: [1.0; 3],
                    });
                }
            }
        }
    }
    data.indices = indices;
    data
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spheres_mesh_into_closed_outward_surfaces() {
        let mut field = VoxelField::new(1.0);
        let center = Vec3::new(8.0, 8.0, 8.0);
        field.union(Vec3::splat(0.0), Vec3::splat(16.0), 0.0, |point| Some((point.distance(center) - 5.0, 0))).unwrap();
        let data = mesh_block(&field, IVec3::ZERO);
        assert!(data.indices.len() > 300, "{}", data.indices.len());
        assert_eq!(data.indices.len() % 3, 0);
        assert_eq!(data.collider.len() * 3, data.indices.len());
        let mut outward = 0;
        for triangle in data.indices.chunks_exact(3) {
            let [a, b, c] = [0, 1, 2].map(|corner| Vec3::from_array(data.positions[triangle[corner] as usize]));
            let normal = (b - a).cross(c - a);
            if normal.dot((a + b + c) / 3.0 - center) > 0.0 {
                outward += 1;
            }
        }
        assert_eq!(outward, data.indices.len() / 3);
        for position in &data.positions {
            assert!((Vec3::from_array(*position).distance(center) - 5.0).abs() < 0.6);
        }
        assert!(mesh_block(&field, IVec3::new(5, 5, 5)).is_empty());
    }
}

#[cfg(test)]
mod ocean_tests {
    use super::*;
    use crate::voxel::shape::{ChunkSpec, DrawPlan, Shape};

    #[test]
    fn large_oceans_mesh_every_surface_block() {
        let mut field = VoxelField::new(1.0);
        let ocean = ChunkSpec { center: Vec3::new(0.0, -6.0, 0.0), size: Vec3::new(420.0, 12.0, 420.0), shape: Shape::Block, smoothness: 0.25, jaggedness: 0.0, seed: 1, palette: 0, layers: Vec::new() };
        let seabed = ChunkSpec { center: Vec3::new(0.0, -16.0, 0.0), size: Vec3::new(420.0, 8.0, 420.0), ..ocean.clone() };
        let plan = DrawPlan { chunks: vec![seabed, ocean], links: Vec::new() };
        let (low, high) = plan.bounds().unwrap();
        field.union(low, high, plan.merge_smoothing(), |point| plan.sample(point)).unwrap();
        let mut empty = Vec::new();
        for z in -13..13 {
            for x in -13..13 {
                let coord = IVec3::new(x, -1, z);
                if mesh_block(&field, coord).is_empty() {
                    empty.push(coord);
                }
            }
        }
        let missing: Vec<IVec3> = (-13..13).flat_map(|z| (-13..13).map(move |x| IVec3::new(x, 0, z))).filter(|coord| field.blocks.get(coord).is_none() && field.sample(*coord * BLOCK).0 < 0.0).collect();
        assert!(empty.is_empty(), "{} surface blocks have no mesh, e.g. {:?}; density at (8,-1,8) {}", empty.len(), &empty[..empty.len().min(5)], field.density_at(Vec3::new(8.0, -1.0, 8.0)));
        let mut flipped = Vec::new();
        for z in -13..13 {
            for x in -13..13 {
                let coord = IVec3::new(x, -1, z);
                let data = mesh_block(&field, coord);
                let (mut up, mut down) = (0, 0);
                for triangle in data.indices.chunks_exact(3) {
                    let [a, b, c] = [triangle[0], triangle[1], triangle[2]].map(|index| Vec3::from_array(data.positions[index as usize]));
                    if a.y.min(b.y).min(c.y) + ((coord.y * BLOCK) as f32) < -2.0 {
                        continue;
                    }
                    if (b - a).cross(c - a).y > 0.0 { up += 1 } else { down += 1 }
                }
                if down > 0 || up == 0 {
                    flipped.push((coord, up, down));
                }
            }
        }
        assert!(flipped.is_empty(), "{} blocks have downward water surfaces, e.g. {:?}", flipped.len(), &flipped[..flipped.len().min(5)]);
        assert!(missing.is_empty());
    }

    #[test]
    fn islands_in_water_report_shore_points() {
        let mut field = VoxelField::new(1.0);
        let water = field.palette_index(crate::voxel::field::PaletteEntry { water: true, can_collide: false, ..Default::default() });
        let rock = field.palette_index(crate::voxel::field::PaletteEntry { blades: crate::instance::WeakInstance::new(), ..Default::default() });
        let ocean = ChunkSpec { center: Vec3::new(0.0, -6.0, 0.0), size: Vec3::new(96.0, 12.0, 96.0), shape: Shape::Block, smoothness: 0.25, jaggedness: 0.0, seed: 1, palette: water, layers: Vec::new() };
        let island = ChunkSpec { center: Vec3::new(0.0, 0.0, 0.0), size: Vec3::new(24.0, 16.0, 24.0), shape: Shape::Ball, palette: rock, ..ocean.clone() };
        let plan = DrawPlan { chunks: vec![ocean, island], links: Vec::new() };
        let (low, high) = plan.bounds().unwrap();
        field.union(low, high, plan.merge_smoothing(), |point| plan.sample(point)).unwrap();
        let mut shore = Vec::new();
        for z in -3..3 {
            for y in -1..=0 {
                for x in -3..3 {
                    let coord = IVec3::new(x, y, z);
                    let origin = (coord * BLOCK).as_vec3();
                    shore.extend(mesh_block(&field, coord).shore.iter().map(|point| (origin + Vec3::from_array(point.position), point.palette)));
                }
            }
        }
        assert!(shore.len() > 20, "{}", shore.len());
        for (position, palette) in &shore {
            assert_eq!(*palette, water);
            let radius = bevy::math::Vec2::new(position.x, position.z).length();
            assert!(position.y.abs() < 2.5 && (8.0..15.0).contains(&radius), "{position}");
        }
    }
}
