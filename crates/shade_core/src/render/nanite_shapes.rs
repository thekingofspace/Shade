use std::collections::HashMap;
use std::f32::consts::{PI, TAU};
use std::sync::LazyLock;

use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology, VertexAttributeValues};
use bevy::prelude::*;

use crate::enums::PartShape;
use crate::nanite::CellLod;

const CAP_MARGIN: f32 = 30.0 * PI / 180.0;
const CAP_ANGLE: f32 = 2.0 * PI / 3.0;
const BALL_RESOLUTION: [(u32, u32); 4] = [(32, 18), (18, 10), (12, 7), (8, 5)];
const CYLINDER_RESOLUTION: [u32; 4] = [32, 16, 10, 6];

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Side {
    Hidden,
    Half,
    Full,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum VariantKey {
    Faces { wedge: bool, mask: u8 },
    Ball { tier: u8, cap: bool },
    Cylinder { tier: u8, caps: u8, side: Side },
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Choice {
    pub key: Option<VariantKey>,
    pub rotation: Option<Quat>,
}

pub struct Face {
    pub normal: Vec3,
    pub triangles: Vec<[Vec3; 3]>,
}

fn mesh_triangles(mesh: &Mesh) -> Vec<[Vec3; 3]> {
    let Some(VertexAttributeValues::Float32x3(positions)) = mesh.attribute(Mesh::ATTRIBUTE_POSITION) else {
        return Vec::new();
    };
    let Some(indices) = mesh.indices() else {
        return positions.chunks_exact(3).map(|corners| [0, 1, 2].map(|corner| Vec3::from_array(corners[corner]))).collect();
    };
    let indices: Vec<usize> = indices.iter().collect();
    indices.chunks_exact(3).map(|triangle| [0, 1, 2].map(|corner| Vec3::from_array(positions[triangle[corner]]))).collect()
}

fn triangle_normal(triangle: &[Vec3; 3]) -> Vec3 {
    (triangle[1] - triangle[0]).cross(triangle[2] - triangle[0]).normalize_or_zero()
}

fn group_faces(mesh: &Mesh) -> Vec<Face> {
    let mut faces: Vec<Face> = Vec::new();
    for triangle in mesh_triangles(mesh) {
        let normal = triangle_normal(&triangle);
        match faces.iter_mut().find(|face| face.normal.dot(normal) > 0.999) {
            Some(face) => face.triangles.push(triangle),
            None => faces.push(Face { normal, triangles: vec![triangle] }),
        }
    }
    faces
}

static BLOCK_FACES: LazyLock<Vec<Face>> = LazyLock::new(|| group_faces(&super::parts::shape_mesh(PartShape::Block)));
static WEDGE_FACES: LazyLock<Vec<Face>> = LazyLock::new(|| group_faces(&super::parts::shape_mesh(PartShape::Wedge)));

pub fn faces(wedge: bool) -> &'static [Face] {
    if wedge { &WEDGE_FACES } else { &BLOCK_FACES }
}

fn all_faces(wedge: bool) -> u8 {
    ((1u16 << faces(wedge).len()) - 1) as u8
}

impl Choice {
    pub const FULL: Choice = Choice { key: None, rotation: None };

    pub fn faces(&self) -> Option<u8> {
        match self.key {
            Some(VariantKey::Faces { mask, .. }) => Some(mask),
            _ => None,
        }
    }
}

pub fn choose(shape: PartShape, transform: &Transform, lod: Option<&CellLod>) -> Choice {
    let Some(lod) = lod else {
        return Choice::FULL;
    };
    if lod.tier == 0 {
        return Choice::FULL;
    }
    match shape {
        PartShape::Block => choose_faces(false, transform, lod),
        PartShape::Wedge => choose_faces(true, transform, lod),
        PartShape::Ball => choose_ball(transform, lod),
        PartShape::Cylinder => choose_cylinder(transform, lod),
    }
}

fn choose_faces(wedge: bool, transform: &Transform, lod: &CellLod) -> Choice {
    let Some(facing) = lod.facing else {
        return Choice::FULL;
    };
    let scale = transform.scale;
    let mut scored: Vec<(usize, f32, bool)> = Vec::new();
    for (index, face) in faces(wedge).iter().enumerate() {
        let area: Vec3 = face.triangles.iter().map(|[a, b, c]| (((*b - *a) * scale).cross((*c - *a) * scale)) * 0.5).sum();
        let world = transform.rotation * area;
        let size = world.length();
        if size <= f32::EPSILON {
            scored.push((index, 0.0, true));
            continue;
        }
        scored.push((index, world.dot(facing.direction), facing.keeps(world / size)));
    }
    let mut kept: Vec<(usize, f32)> = scored.iter().filter(|(_, _, keep)| *keep).map(|(index, projected, _)| (*index, *projected)).collect();
    if kept.is_empty() {
        kept = scored.iter().map(|(index, projected, _)| (*index, *projected)).collect();
    }
    kept.sort_by(|a, b| b.1.total_cmp(&a.1));
    let limit = match lod.tier {
        1 => kept.len(),
        2 => 2,
        _ => 1,
    };
    let mask = kept.iter().take(limit.max(1)).fold(0u8, |mask, (index, _)| mask | (1 << index));
    if mask == all_faces(wedge) {
        return Choice::FULL;
    }
    Choice { key: Some(VariantKey::Faces { wedge, mask }), rotation: None }
}

fn choose_ball(_transform: &Transform, lod: &CellLod) -> Choice {
    let tier = lod.tier.min(3);
    let facing = lod.facing.filter(|facing| tier >= 2 && facing.margin <= CAP_MARGIN);
    Choice { key: Some(VariantKey::Ball { tier, cap: facing.is_some() }), rotation: facing.map(|facing| Quat::from_rotation_arc(Vec3::Y, facing.direction)) }
}

fn choose_cylinder(transform: &Transform, lod: &CellLod) -> Choice {
    let tier = lod.tier.min(3);
    let Some(facing) = lod.facing else {
        return Choice { key: Some(VariantKey::Cylinder { tier, caps: 0b11, side: Side::Full }), rotation: None };
    };
    let local = transform.rotation.inverse() * facing.direction;
    let threshold = -facing.margin.sin();
    let mut caps = (local.x > threshold) as u8 | (((-local.x) > threshold) as u8) << 1;
    let half = tier >= 2 && facing.margin <= CAP_MARGIN;
    let mut side = if half { Side::Half } else { Side::Full };
    if tier >= 3 {
        let diameter = transform.scale.y.min(transform.scale.z).max(f32::EPSILON);
        let length = transform.scale.x.max(f32::EPSILON);
        let cap_area = PI * diameter * diameter * 0.25 * local.x.abs();
        let side_area = length * diameter * (1.0 - local.x * local.x).max(0.0).sqrt();
        if cap_area > side_area {
            caps = if local.x >= 0.0 { 0b01 } else { 0b10 };
            side = Side::Hidden;
        } else {
            caps = 0;
        }
    }
    let rotation = (side == Side::Half).then(|| transform.rotation * Quat::from_rotation_x(local.z.atan2(local.y)));
    Choice { key: Some(VariantKey::Cylinder { tier, caps, side }), rotation }
}

#[derive(Default)]
struct Builder {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    uvs: Vec<[f32; 2]>,
    indices: Vec<u32>,
}

impl Builder {
    fn vertex(&mut self, position: Vec3, normal: Vec3, uv: Vec2) -> u32 {
        self.positions.push(position.to_array());
        self.normals.push(normal.to_array());
        self.uvs.push(uv.to_array());
        (self.positions.len() - 1) as u32
    }

    fn finish(self) -> Mesh {
        Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.positions)
            .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, self.normals)
            .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, self.uvs)
            .with_inserted_indices(Indices::U32(self.indices))
    }
}

fn filter_faces(wedge: bool, mask: u8) -> Mesh {
    let shape = if wedge { PartShape::Wedge } else { PartShape::Block };
    let mesh = super::parts::shape_mesh(shape);
    let positions = match mesh.attribute(Mesh::ATTRIBUTE_POSITION) {
        Some(VertexAttributeValues::Float32x3(values)) => values.clone(),
        _ => Vec::new(),
    };
    let normals = match mesh.attribute(Mesh::ATTRIBUTE_NORMAL) {
        Some(VertexAttributeValues::Float32x3(values)) => values.clone(),
        _ => vec![[0.0, 1.0, 0.0]; positions.len()],
    };
    let uvs = match mesh.attribute(Mesh::ATTRIBUTE_UV_0) {
        Some(VertexAttributeValues::Float32x2(values)) => values.clone(),
        _ => vec![[0.0, 0.0]; positions.len()],
    };
    let indices: Vec<usize> = mesh.indices().map(|indices| indices.iter().collect()).unwrap_or_else(|| (0..positions.len()).collect());
    let table = faces(wedge);
    let mut builder = Builder::default();
    let mut remap: HashMap<usize, u32> = HashMap::new();
    for triangle in indices.chunks_exact(3) {
        let corners = [0, 1, 2].map(|corner| Vec3::from_array(positions[triangle[corner]]));
        let normal = triangle_normal(&corners);
        let Some(face) = table.iter().position(|face| face.normal.dot(normal) > 0.999) else {
            continue;
        };
        if mask & (1 << face) == 0 {
            continue;
        }
        for index in triangle {
            let vertex = *remap.entry(*index).or_insert_with(|| builder.vertex(Vec3::from_array(positions[*index]), Vec3::from_array(normals[*index]), Vec2::from_array(uvs[*index])));
            builder.indices.push(vertex);
        }
    }
    builder.finish()
}

fn sphere(sectors: u32, stacks: u32, cap: Option<f32>) -> Mesh {
    let limit = cap.unwrap_or(PI);
    let rows = match cap {
        Some(angle) => ((stacks as f32) * angle / PI).ceil().max(1.0) as u32,
        None => stacks,
    };
    let mut builder = Builder::default();
    for row in 0..=rows {
        let polar = limit * row as f32 / rows as f32;
        for sector in 0..=sectors {
            let azimuth = TAU * sector as f32 / sectors as f32;
            let normal = Vec3::new(polar.sin() * azimuth.cos(), polar.cos(), polar.sin() * azimuth.sin());
            builder.vertex(normal * 0.5, normal, Vec2::new(sector as f32 / sectors as f32, row as f32 / rows as f32));
        }
    }
    let bottom_pole = cap.is_none();
    for row in 0..rows {
        for sector in 0..sectors {
            let a = row * (sectors + 1) + sector;
            let b = a + sectors + 1;
            if row > 0 {
                builder.indices.extend([a, a + 1, b]);
            }
            if !(bottom_pole && row == rows - 1) {
                builder.indices.extend([a + 1, b + 1, b]);
            }
        }
    }
    builder.finish()
}

fn cylinder(resolution: u32, caps: u8, side: Side) -> Mesh {
    let radius = 0.5;
    let mut builder = Builder::default();
    if side != Side::Hidden {
        let (start, span, segments) = match side {
            Side::Half => (-CAP_ANGLE, 2.0 * CAP_ANGLE, ((resolution as f32) * CAP_ANGLE / PI).ceil().max(1.0) as u32),
            _ => (-PI, TAU, resolution),
        };
        let mut previous: Option<(u32, u32)> = None;
        for step in 0..=segments {
            let angle = start + span * step as f32 / segments as f32;
            let normal = Vec3::new(0.0, angle.cos(), angle.sin());
            let u = step as f32 / segments as f32;
            let low = builder.vertex(Vec3::new(-0.5, 0.0, 0.0) + normal * radius, normal, Vec2::new(u, 1.0));
            let high = builder.vertex(Vec3::new(0.5, 0.0, 0.0) + normal * radius, normal, Vec2::new(u, 0.0));
            if let Some((last_low, last_high)) = previous {
                builder.indices.extend([last_low, low, last_high, last_high, low, high]);
            }
            previous = Some((low, high));
        }
    }
    for (bit, sign) in [(0b01u8, 1.0f32), (0b10, -1.0)] {
        if caps & bit == 0 {
            continue;
        }
        let normal = Vec3::X * sign;
        let center = builder.vertex(normal * 0.5, normal, Vec2::splat(0.5));
        let ring: Vec<u32> = (0..resolution)
            .map(|step| {
                let angle = TAU * step as f32 / resolution as f32;
                let offset = Vec3::new(0.0, angle.cos(), angle.sin()) * radius;
                builder.vertex(normal * 0.5 + offset, normal, Vec2::new(0.5 + 0.5 * angle.cos(), 0.5 + 0.5 * angle.sin()))
            })
            .collect();
        for step in 0..ring.len() {
            let (current, next) = (ring[step], ring[(step + 1) % ring.len()]);
            if sign > 0.0 {
                builder.indices.extend([center, current, next]);
            } else {
                builder.indices.extend([center, next, current]);
            }
        }
    }
    builder.finish()
}

pub fn variant_mesh(key: VariantKey) -> Mesh {
    match key {
        VariantKey::Faces { wedge, mask } => filter_faces(wedge, mask),
        VariantKey::Ball { tier, cap } => {
            let (sectors, stacks) = BALL_RESOLUTION[tier.min(3) as usize];
            sphere(sectors, stacks, cap.then_some(CAP_ANGLE))
        }
        VariantKey::Cylinder { tier, caps, side } => cylinder(CYLINDER_RESOLUTION[tier.min(3) as usize], caps, side),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::nanite::{Facing, NaniteSettings};

    fn lod(tier: u8, direction: Option<Vec3>, margin: f32) -> CellLod {
        let settings = NaniteSettings { levels: 4, ..NaniteSettings::default() };
        let mut lod = settings.lod(tier, direction.map(|direction| Facing { direction: direction.normalize(), margin }), false);
        lod.tier = tier;
        lod
    }

    fn face_normals(mask: u8, wedge: bool) -> Vec<Vec3> {
        faces(wedge).iter().enumerate().filter(|(index, _)| mask & (1 << index) != 0).map(|(_, face)| face.normal).collect()
    }

    #[test]
    fn faces_turned_away_from_the_tracker_drop_by_tier() {
        assert_eq!(faces(false).len(), 6);
        assert_eq!(faces(true).len(), 5);
        let transform = Transform::from_scale(Vec3::new(4.0, 1.0, 2.0));
        let toward = Some(Vec3::new(1.0, 0.6, 0.3));
        assert_eq!(choose(PartShape::Block, &transform, None), Choice::FULL);
        assert_eq!(choose(PartShape::Block, &transform, Some(&lod(0, toward, 0.1))), Choice::FULL);
        assert_eq!(choose(PartShape::Block, &transform, Some(&lod(2, None, 0.1))), Choice::FULL);
        let front = choose(PartShape::Block, &transform, Some(&lod(1, toward, 0.1))).faces().unwrap();
        let normals = face_normals(front, false);
        assert_eq!(normals.len(), 3);
        assert!(normals.iter().all(|normal| normal.dot(toward.unwrap()) > 0.0));
        let two = face_normals(choose(PartShape::Block, &transform, Some(&lod(2, toward, 0.1))).faces().unwrap(), false);
        assert_eq!(two.len(), 2);
        assert!(two.contains(&Vec3::Y) && two.contains(&Vec3::X));
        let one = face_normals(choose(PartShape::Block, &transform, Some(&lod(3, toward, 0.1))).faces().unwrap(), false);
        assert_eq!(one, vec![Vec3::Y]);
        let turned = Transform::from_rotation(Quat::from_rotation_y(PI)).with_scale(Vec3::ONE);
        let flipped = face_normals(choose(PartShape::Block, &turned, Some(&lod(1, toward, 0.1))).faces().unwrap(), false);
        assert!(flipped.contains(&Vec3::NEG_X) && flipped.contains(&Vec3::NEG_Z) && flipped.contains(&Vec3::Y));
        let wide = choose(PartShape::Block, &transform, Some(&lod(1, toward, 1.5)));
        assert_eq!(wide, Choice::FULL);
        let wedge = face_normals(choose(PartShape::Wedge, &Transform::default(), Some(&lod(3, Some(Vec3::new(0.0, 1.0, -1.0)), 0.05))).faces().unwrap(), true);
        assert_eq!(wedge.len(), 1);
        assert!(wedge[0].y > 0.5 && wedge[0].z < -0.5);
    }

    #[test]
    fn balls_and_cylinders_step_down_and_face_the_tracker() {
        let transform = Transform::default();
        assert_eq!(choose(PartShape::Ball, &transform, Some(&lod(1, Some(Vec3::X), 0.1))).key, Some(VariantKey::Ball { tier: 1, cap: false }));
        let capped = choose(PartShape::Ball, &transform, Some(&lod(3, Some(Vec3::X), 0.1)));
        assert_eq!(capped.key, Some(VariantKey::Ball { tier: 3, cap: true }));
        assert!((capped.rotation.unwrap() * Vec3::Y - Vec3::X).length() < 1e-5);
        assert_eq!(choose(PartShape::Ball, &transform, Some(&lod(3, Some(Vec3::X), 0.9))).key, Some(VariantKey::Ball { tier: 3, cap: false }));
        let side = choose(PartShape::Cylinder, &Transform::from_scale(Vec3::new(10.0, 2.0, 2.0)), Some(&lod(2, Some(Vec3::new(0.2, 0.0, 1.0)), 0.1)));
        assert_eq!(side.key, Some(VariantKey::Cylinder { tier: 2, caps: 0b01, side: Side::Half }));
        assert!((side.rotation.unwrap() * Vec3::Y - Vec3::Z).length() < 1e-5);
        let end_on = choose(PartShape::Cylinder, &Transform::from_scale(Vec3::new(1.0, 4.0, 4.0)), Some(&lod(3, Some(Vec3::NEG_X), 0.1)));
        assert_eq!(end_on.key, Some(VariantKey::Cylinder { tier: 3, caps: 0b10, side: Side::Hidden }));
        let lowres = choose(PartShape::Cylinder, &transform, Some(&lod(1, None, 0.1)));
        assert_eq!(lowres.key, Some(VariantKey::Cylinder { tier: 1, caps: 0b11, side: Side::Full }));
    }

    fn check_winding(mesh: &Mesh) -> usize {
        let Some(VertexAttributeValues::Float32x3(normals)) = mesh.attribute(Mesh::ATTRIBUTE_NORMAL) else {
            panic!("normals");
        };
        let indices: Vec<usize> = mesh.indices().unwrap().iter().collect();
        let triangles = mesh_triangles(mesh);
        for (triangle, corners) in triangles.iter().zip(indices.chunks_exact(3)) {
            let face = triangle_normal(triangle);
            let average: Vec3 = corners.iter().map(|index| Vec3::from_array(normals[*index])).sum();
            assert!(face == Vec3::ZERO || face.dot(average) > 0.0, "inverted triangle {triangle:?}");
        }
        triangles.len()
    }

    #[test]
    fn variant_meshes_face_outward_and_shrink() {
        let full_block = check_winding(&variant_mesh(VariantKey::Faces { wedge: false, mask: 0b111111 }));
        assert_eq!(full_block, 12);
        assert_eq!(check_winding(&variant_mesh(VariantKey::Faces { wedge: false, mask: 0b000101 })), 4);
        assert_eq!(check_winding(&variant_mesh(VariantKey::Faces { wedge: true, mask: 0b00001 })), faces(true)[0].triangles.len());
        let mut last = usize::MAX;
        for tier in 0..4 {
            let count = check_winding(&variant_mesh(VariantKey::Ball { tier, cap: false }));
            assert!(count < last);
            last = count;
            assert!(check_winding(&variant_mesh(VariantKey::Ball { tier, cap: true })) < count);
        }
        let mut last = usize::MAX;
        for tier in 0..4 {
            let count = check_winding(&variant_mesh(VariantKey::Cylinder { tier, caps: 0b11, side: Side::Full }));
            assert!(count < last);
            last = count;
            assert!(check_winding(&variant_mesh(VariantKey::Cylinder { tier, caps: 0b01, side: Side::Half })) < count);
        }
        assert_eq!(check_winding(&variant_mesh(VariantKey::Cylinder { tier: 3, caps: 0b10, side: Side::Hidden })), 6);
    }
}
