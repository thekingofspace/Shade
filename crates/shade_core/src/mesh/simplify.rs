use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap};

use bevy::math::DVec3;

use super::{MeshData, SkinData};

pub const MIN_TRIANGLES: usize = 4;
const BOUNDARY_WEIGHT: f64 = 16.0;
const FLIP_LIMIT: f64 = 0.2;

#[derive(Clone, Copy, Default)]
struct Quadric([f64; 10]);

impl Quadric {
    fn plane(normal: DVec3, offset: f64, weight: f64) -> Self {
        let (x, y, z, d) = (normal.x, normal.y, normal.z, offset);
        Self([x * x, x * y, x * z, x * d, y * y, y * z, y * d, z * z, z * d, d * d].map(|value| value * weight))
    }

    fn add(&mut self, other: &Quadric) {
        for (value, extra) in self.0.iter_mut().zip(other.0.iter()) {
            *value += extra;
        }
    }

    fn sum(&self, other: &Quadric) -> Quadric {
        let mut total = *self;
        total.add(other);
        total
    }

    fn error(&self, point: DVec3) -> f64 {
        let [a, b, c, d, e, f, g, h, i, j] = self.0;
        let (x, y, z) = (point.x, point.y, point.z);
        (a * x * x + 2.0 * b * x * y + 2.0 * c * x * z + 2.0 * d * x + e * y * y + 2.0 * f * y * z + 2.0 * g * y + h * z * z + 2.0 * i * z + j).max(0.0)
    }
}

struct Candidate {
    cost: f64,
    remove: u32,
    keep: u32,
    removed_version: u32,
    kept_version: u32,
}

impl PartialEq for Candidate {
    fn eq(&self, other: &Self) -> bool {
        self.cost.total_cmp(&other.cost) == Ordering::Equal
    }
}

impl Eq for Candidate {}

impl PartialOrd for Candidate {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Candidate {
    fn cmp(&self, other: &Self) -> Ordering {
        other.cost.total_cmp(&self.cost)
    }
}

pub fn copy(data: &MeshData) -> MeshData {
    MeshData {
        positions: data.positions.clone(),
        normals: data.normals.clone(),
        uvs: data.uvs.clone(),
        indices: data.indices.clone(),
        size: data.size,
        color: data.color,
        texture: data.texture.clone(),
        skin: data.skin.as_ref().map(|skin| SkinData { joints: skin.joints.clone(), weights: skin.weights.clone(), bones: skin.bones.clone(), inverse_bind: skin.inverse_bind.clone(), bind: skin.bind }),
        colors: data.colors.clone(),
    }
}

struct Collapser {
    points: Vec<DVec3>,
    quadrics: Vec<Quadric>,
    locked: Vec<bool>,
    removed: Vec<bool>,
    versions: Vec<u32>,
    triangles: Vec<[u32; 3]>,
    alive: Vec<bool>,
    around: Vec<Vec<u32>>,
    heap: BinaryHeap<Candidate>,
    live: usize,
}

impl Collapser {
    fn normal(&self, triangle: [u32; 3], moved: Option<(u32, u32)>) -> DVec3 {
        let point = |vertex: u32| {
            let vertex = match moved {
                Some((from, to)) if vertex == from => to,
                _ => vertex,
            };
            self.points[vertex as usize]
        };
        let [a, b, c] = triangle.map(point);
        (b - a).cross(c - a)
    }

    fn push(&mut self, first: u32, second: u32) {
        let quadric = self.quadrics[first as usize].sum(&self.quadrics[second as usize]);
        let forward = (!self.locked[first as usize]).then(|| quadric.error(self.points[second as usize]));
        let backward = (!self.locked[second as usize]).then(|| quadric.error(self.points[first as usize]));
        let (remove, keep, cost) = match (forward, backward) {
            (Some(forward), Some(backward)) if backward < forward => (second, first, backward),
            (Some(forward), _) => (first, second, forward),
            (None, Some(backward)) => (second, first, backward),
            (None, None) => return,
        };
        self.heap.push(Candidate { cost, remove, keep, removed_version: self.versions[remove as usize], kept_version: self.versions[keep as usize] });
    }

    fn neighbours(&self, vertex: u32) -> Vec<u32> {
        let mut found: Vec<u32> = self.around[vertex as usize]
            .iter()
            .filter(|triangle| self.alive[**triangle as usize])
            .flat_map(|triangle| self.triangles[*triangle as usize])
            .filter(|other| *other != vertex)
            .collect();
        found.sort_unstable();
        found.dedup();
        found
    }

    fn collapse(&mut self, remove: u32, keep: u32) -> bool {
        let incident: Vec<u32> = self.around[remove as usize].iter().copied().filter(|triangle| self.alive[*triangle as usize]).collect();
        if !incident.iter().any(|triangle| self.triangles[*triangle as usize].contains(&keep)) {
            return false;
        }
        for triangle in &incident {
            let corners = self.triangles[*triangle as usize];
            if corners.contains(&keep) {
                continue;
            }
            let before = self.normal(corners, None);
            let after = self.normal(corners, Some((remove, keep)));
            let (before_length, after_length) = (before.length(), after.length());
            if after_length <= f64::EPSILON * before_length.max(f64::MIN_POSITIVE) || before.dot(after) < FLIP_LIMIT * before_length * after_length {
                return false;
            }
        }
        for triangle in incident {
            let corners = &mut self.triangles[triangle as usize];
            if corners.contains(&keep) {
                self.alive[triangle as usize] = false;
                self.live -= 1;
                continue;
            }
            for corner in corners.iter_mut() {
                if *corner == remove {
                    *corner = keep;
                }
            }
            self.around[keep as usize].push(triangle);
        }
        let removed = self.quadrics[remove as usize];
        self.quadrics[keep as usize].add(&removed);
        self.removed[remove as usize] = true;
        self.around[remove as usize].clear();
        let alive = &self.alive;
        self.around[keep as usize].retain(|triangle| alive[*triangle as usize]);
        self.around[keep as usize].sort_unstable();
        self.around[keep as usize].dedup();
        let neighbours = self.neighbours(keep);
        self.versions[keep as usize] = self.versions[keep as usize].wrapping_add(1);
        for neighbour in &neighbours {
            self.versions[*neighbour as usize] = self.versions[*neighbour as usize].wrapping_add(1);
        }
        for neighbour in neighbours {
            self.push(keep, neighbour);
        }
        true
    }
}

pub fn simplify(data: &MeshData, ratio: f32) -> MeshData {
    let triangle_count = data.indices.len() / 3;
    let target = ((triangle_count as f64 * ratio.clamp(0.0, 1.0) as f64).ceil() as usize).max(MIN_TRIANGLES);
    if target >= triangle_count || data.positions.is_empty() {
        return copy(data);
    }
    let points: Vec<DVec3> = data.positions.iter().map(|position| DVec3::new(position[0] as f64, position[1] as f64, position[2] as f64)).collect();
    let (min, max) = points.iter().fold((DVec3::splat(f64::INFINITY), DVec3::splat(f64::NEG_INFINITY)), |(min, max), point| (min.min(*point), max.max(*point)));
    let epsilon = (max - min).length().max(1e-9) * 1e-6;
    let mut welded: Vec<DVec3> = Vec::new();
    let mut weld_of: Vec<u32> = Vec::with_capacity(points.len());
    let mut lookup: HashMap<[i64; 3], u32> = HashMap::new();
    for point in &points {
        let key = [(point.x / epsilon).round() as i64, (point.y / epsilon).round() as i64, (point.z / epsilon).round() as i64];
        let id = *lookup.entry(key).or_insert_with(|| {
            welded.push(*point);
            (welded.len() - 1) as u32
        });
        weld_of.push(id);
    }
    let mut triangles: Vec<[u32; 3]> = Vec::with_capacity(triangle_count);
    let mut corners: Vec<[u32; 3]> = Vec::with_capacity(triangle_count);
    for triangle in data.indices.chunks_exact(3) {
        if triangle.iter().any(|index| *index as usize >= points.len()) {
            continue;
        }
        let ids = [weld_of[triangle[0] as usize], weld_of[triangle[1] as usize], weld_of[triangle[2] as usize]];
        if ids[0] == ids[1] || ids[1] == ids[2] || ids[0] == ids[2] {
            continue;
        }
        triangles.push(ids);
        corners.push([triangle[0], triangle[1], triangle[2]]);
    }
    let count = welded.len();
    let mut quadrics = vec![Quadric::default(); count];
    let mut edges: HashMap<(u32, u32), u32> = HashMap::new();
    for ids in &triangles {
        let [a, b, c] = ids.map(|id| welded[id as usize]);
        let cross = (b - a).cross(c - a);
        let area = cross.length();
        if area > 0.0 {
            let normal = cross / area;
            let plane = Quadric::plane(normal, -normal.dot(a), area * 0.5);
            for id in ids {
                quadrics[*id as usize].add(&plane);
            }
        }
        for (first, second) in [(ids[0], ids[1]), (ids[1], ids[2]), (ids[2], ids[0])] {
            *edges.entry((first.min(second), first.max(second))).or_insert(0) += 1;
        }
    }
    for ids in &triangles {
        let [a, b, c] = ids.map(|id| welded[id as usize]);
        let face = (b - a).cross(c - a).normalize_or_zero();
        for (first, second) in [(ids[0], ids[1]), (ids[1], ids[2]), (ids[2], ids[0])] {
            if edges.get(&(first.min(second), first.max(second))) != Some(&1) {
                continue;
            }
            let (start, end) = (welded[first as usize], welded[second as usize]);
            let edge = end - start;
            let normal = edge.cross(face).normalize_or_zero();
            if normal == DVec3::ZERO {
                continue;
            }
            let plane = Quadric::plane(normal, -normal.dot(start), edge.length_squared() * BOUNDARY_WEIGHT);
            quadrics[first as usize].add(&plane);
            quadrics[second as usize].add(&plane);
        }
    }
    let locked: Vec<bool> = welded
        .iter()
        .map(|point| (0..3).any(|axis| (point[axis] - min[axis]).abs() <= epsilon * 2.0 || (point[axis] - max[axis]).abs() <= epsilon * 2.0))
        .collect();
    let mut around: Vec<Vec<u32>> = vec![Vec::new(); count];
    for (index, ids) in triangles.iter().enumerate() {
        for id in ids {
            around[*id as usize].push(index as u32);
        }
    }
    let live = triangles.len();
    let mut collapser = Collapser {
        points: welded,
        quadrics,
        locked,
        removed: vec![false; count],
        versions: vec![0; count],
        alive: vec![true; triangles.len()],
        triangles,
        around,
        heap: BinaryHeap::new(),
        live,
    };
    for (first, second) in edges.keys().copied().collect::<Vec<_>>() {
        collapser.push(first, second);
    }
    while collapser.live > target {
        let Some(candidate) = collapser.heap.pop() else {
            break;
        };
        let (remove, keep) = (candidate.remove as usize, candidate.keep as usize);
        if collapser.removed[remove]
            || collapser.removed[keep]
            || collapser.versions[remove] != candidate.removed_version
            || collapser.versions[keep] != candidate.kept_version
        {
            continue;
        }
        collapser.collapse(candidate.remove, candidate.keep);
    }
    let mut remap: HashMap<(u32, u32), u32> = HashMap::new();
    let mut positions = Vec::new();
    let mut normals = Vec::new();
    let mut uvs = Vec::new();
    let mut colors = data.colors.as_ref().map(|_| Vec::new());
    let mut joints = data.skin.as_ref().map(|_| Vec::new());
    let mut weights = data.skin.as_ref().map(|_| Vec::new());
    let mut indices = Vec::with_capacity(collapser.live * 3);
    for (index, ids) in collapser.triangles.iter().enumerate() {
        if !collapser.alive[index] {
            continue;
        }
        for corner in 0..3 {
            let key = (ids[corner], corners[index][corner]);
            let vertex = *remap.entry(key).or_insert_with(|| {
                let (id, original) = (key.0 as usize, key.1 as usize);
                let point = collapser.points[id];
                positions.push([point.x as f32, point.y as f32, point.z as f32]);
                normals.push(data.normals.get(original).copied().unwrap_or([0.0, 1.0, 0.0]));
                uvs.push(data.uvs.get(original).copied().unwrap_or([0.0, 0.0]));
                if let (Some(colors), Some(source)) = (colors.as_mut(), data.colors.as_ref()) {
                    colors.push(source.get(original).copied().unwrap_or([1.0; 4]));
                }
                if let (Some(joints), Some(weights), Some(skin)) = (joints.as_mut(), weights.as_mut(), data.skin.as_ref()) {
                    joints.push(skin.joints.get(original).copied().unwrap_or([0; 4]));
                    weights.push(skin.weights.get(original).copied().unwrap_or([1.0, 0.0, 0.0, 0.0]));
                }
                (positions.len() - 1) as u32
            });
            indices.push(vertex);
        }
    }
    MeshData {
        positions,
        normals,
        uvs,
        indices,
        size: data.size,
        color: data.color,
        texture: data.texture.clone(),
        skin: data.skin.as_ref().zip(joints.zip(weights)).map(|(skin, (joints, weights))| SkinData { joints, weights, bones: skin.bones.clone(), inverse_bind: skin.inverse_bind.clone(), bind: skin.bind }),
        colors,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::math::Vec3;

    fn sphere(sectors: u32, stacks: u32, flat: bool) -> MeshData {
        let mut positions = Vec::new();
        for stack in 0..=stacks {
            let polar = std::f32::consts::PI * stack as f32 / stacks as f32;
            for sector in 0..=sectors {
                let azimuth = std::f32::consts::TAU * sector as f32 / sectors as f32;
                positions.push([polar.sin() * azimuth.cos(), polar.cos(), polar.sin() * azimuth.sin()]);
            }
        }
        let mut indices = Vec::new();
        for stack in 0..stacks {
            for sector in 0..sectors {
                let a = stack * (sectors + 1) + sector;
                let b = a + sectors + 1;
                indices.extend([a, a + 1, b, a + 1, b + 1, b]);
            }
        }
        let (positions, indices) = if flat {
            let unrolled: Vec<[f32; 3]> = indices.iter().map(|index| positions[*index as usize]).collect();
            let count = unrolled.len() as u32;
            (unrolled, (0..count).collect())
        } else {
            (positions, indices)
        };
        MeshData {
            normals: positions.iter().map(|position| Vec3::from_array(*position).normalize_or_zero().to_array()).collect(),
            uvs: vec![[0.0, 0.0]; positions.len()],
            positions,
            indices,
            size: Vec3::splat(2.0),
            color: [1.0; 3],
            texture: None,
            skin: None,
            colors: None,
        }
    }

    fn bounds(data: &MeshData) -> (Vec3, Vec3) {
        data.indices.iter().map(|index| Vec3::from_array(data.positions[*index as usize])).fold((Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY)), |(min, max), point| (min.min(point), max.max(point)))
    }

    fn volume(data: &MeshData) -> f32 {
        data.triangles().map(|[a, b, c]| a.dot(b.cross(c)) / 6.0).sum()
    }

    #[test]
    fn simplification_reduces_triangles_and_keeps_bounds() {
        for flat in [false, true] {
            let source = sphere(48, 32, flat);
            let original = source.indices.len() / 3;
            let (min, max) = bounds(&source);
            for ratio in [0.5, 0.25, 0.1] {
                let simplified = simplify(&source, ratio);
                let triangles = simplified.indices.len() / 3;
                assert!(triangles <= (original as f32 * ratio).ceil() as usize + 2, "flat {flat} ratio {ratio}: {triangles} of {original}");
                assert!(triangles >= MIN_TRIANGLES);
                assert!(simplified.indices.iter().all(|index| (*index as usize) < simplified.positions.len()));
                assert_eq!(simplified.positions.len(), simplified.normals.len());
                assert_eq!(simplified.positions.len(), simplified.uvs.len());
                let (low, high) = bounds(&simplified);
                assert!((low - min).abs().max_element() < 1e-4, "{low} vs {min}");
                assert!((high - max).abs().max_element() < 1e-4, "{high} vs {max}");
                let ratio_kept = volume(&simplified) / volume(&source);
                assert!((0.7..1.05).contains(&ratio_kept), "volume kept {ratio_kept}");
            }
        }
    }

    #[test]
    fn tiny_meshes_and_full_ratios_are_copied() {
        let source = sphere(8, 4, false);
        assert_eq!(simplify(&source, 1.0).indices, source.indices);
        let quad = MeshData {
            positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 0.0, 1.0], [0.0, 0.0, 1.0]],
            normals: vec![[0.0, 1.0, 0.0]; 4],
            uvs: vec![[0.0, 0.0]; 4],
            indices: vec![0, 2, 1, 0, 3, 2],
            size: Vec3::ONE,
            color: [1.0; 3],
            texture: None,
            skin: None,
            colors: None,
        };
        assert_eq!(simplify(&quad, 0.01).indices.len(), 6);
    }
}
