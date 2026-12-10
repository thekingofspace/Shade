use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use bevy::asset::RenderAssetUsages;
use bevy::camera::primitives::Aabb;
use bevy::camera::visibility::NoAutoAabb;
use bevy::light::NotShadowCaster;
use bevy::mesh::{Indices, PrimitiveTopology, VertexAttributeValues};
use bevy::prelude::*;
use parking_lot::Mutex;

use super::shadow_dither::PartMaterial;
use crate::enums::PartShape;

pub(super) const COLD_FRAMES: u64 = 30;
const CELL: f32 = 32.0;

#[derive(Component)]
pub struct BatchVisual;

#[derive(Component)]
pub struct BatchedPart;

#[derive(Clone)]
pub(super) struct Member {
    pub shape: PartShape,
    pub transform: Transform,
    pub color: [f32; 4],
    pub shadow: bool,
    pub geometry: Option<Arc<ShapeData>>,
    pub casts: bool,
    pub hidden: bool,
    pub clip: Option<crate::overlap_box::LayerKey>,
}

impl Member {
    fn casting(&self) -> bool {
        self.shadow && self.casts
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(super) struct BatchKey {
    cell: IVec3,
    shadow: bool,
    pub clip: Option<crate::overlap_box::LayerKey>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Membership {
    Joining,
    Drawn,
    Leaving,
}

pub(super) fn batchable_shape(shape: PartShape) -> bool {
    !matches!(shape, PartShape::Ball)
}

impl BatchKey {
    pub(super) fn of(member: &Member) -> Self {
        Self { cell: (member.transform.translation / CELL).floor().as_ivec3(), shadow: member.shadow, clip: member.clip }
    }
}

pub(super) struct ShapeData {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    uvs: Vec<[f32; 2]>,
    tangents: Option<Vec<[f32; 4]>>,
    indices: Vec<u32>,
}

impl ShapeData {
    pub(super) fn from_mesh(mesh: &Mesh) -> Option<Self> {
        let positions = match mesh.attribute(Mesh::ATTRIBUTE_POSITION)? {
            VertexAttributeValues::Float32x3(values) => values.clone(),
            _ => return None,
        };
        let normals = match mesh.attribute(Mesh::ATTRIBUTE_NORMAL)? {
            VertexAttributeValues::Float32x3(values) => values.clone(),
            _ => return None,
        };
        let uvs = match mesh.attribute(Mesh::ATTRIBUTE_UV_0) {
            Some(VertexAttributeValues::Float32x2(values)) => values.clone(),
            _ => vec![[0.0, 0.0]; positions.len()],
        };
        let tangents = match mesh.attribute(Mesh::ATTRIBUTE_TANGENT) {
            Some(VertexAttributeValues::Float32x4(values)) => Some(values.clone()),
            _ => None,
        };
        let indices = mesh.indices()?.iter().map(|index| index as u32).collect();
        (normals.len() == positions.len() && uvs.len() == positions.len()).then_some(Self { positions, normals, uvs, tangents, indices })
    }
}

pub(super) struct ShapeGeometry {
    block: ShapeData,
    wedge: ShapeData,
    cylinder: ShapeData,
}

impl ShapeGeometry {
    pub(super) fn new(block: &Mesh, wedge: &Mesh, cylinder: &Mesh) -> Option<Self> {
        Some(Self { block: ShapeData::from_mesh(block)?, wedge: ShapeData::from_mesh(wedge)?, cylinder: ShapeData::from_mesh(cylinder)? })
    }

    fn get(&self, shape: PartShape) -> Option<&ShapeData> {
        match shape {
            PartShape::Block => Some(&self.block),
            PartShape::Wedge => Some(&self.wedge),
            PartShape::Cylinder => Some(&self.cylinder),
            PartShape::Ball => None,
        }
    }

    fn tangents(&self) -> bool {
        self.block.tangents.is_some() && self.wedge.tangents.is_some() && self.cylinder.tangents.is_some()
    }
}

struct Piece {
    mesh: Mesh,
    min: Vec3,
    max: Vec3,
}

struct Built {
    casting: Option<Piece>,
    quiet: Option<Piece>,
}

fn build(geometry: &ShapeGeometry, members: &[Member]) -> Option<Built> {
    let visible = members.iter().filter(|member| !member.hidden);
    let casting: Vec<&Member> = visible.clone().filter(|member| member.casting()).collect();
    let quiet: Vec<&Member> = visible.filter(|member| !member.casting()).collect();
    let built = Built { casting: piece(geometry, &casting), quiet: piece(geometry, &quiet) };
    (built.casting.is_some() || built.quiet.is_some()).then_some(built)
}

fn shape_of<'a>(geometry: &'a ShapeGeometry, member: &'a Member) -> Option<&'a ShapeData> {
    member.geometry.as_deref().or_else(|| geometry.get(member.shape))
}

fn piece(geometry: &ShapeGeometry, members: &[&Member]) -> Option<Piece> {
    let shapes: Vec<&ShapeData> = members.iter().filter_map(|member| shape_of(geometry, member)).collect();
    let vertices: usize = shapes.iter().map(|shape| shape.positions.len()).sum();
    let index_count: usize = shapes.iter().map(|shape| shape.indices.len()).sum();
    if vertices == 0 {
        return None;
    }
    let tangents_wanted = geometry.tangents();
    let mut positions = Vec::with_capacity(vertices);
    let mut normals = Vec::with_capacity(vertices);
    let mut uvs = Vec::with_capacity(vertices);
    let mut tangents = Vec::with_capacity(if tangents_wanted { vertices } else { 0 });
    let mut colors = Vec::with_capacity(vertices);
    let mut indices = Vec::with_capacity(index_count);
    let mut min = Vec3::splat(f32::INFINITY);
    let mut max = Vec3::splat(f32::NEG_INFINITY);
    for member in members {
        let Some(shape) = shape_of(geometry, member) else {
            continue;
        };
        let matrix = member.transform.to_matrix();
        let linear = Mat3::from_mat4(matrix);
        let normal_matrix = linear.inverse().transpose();
        let base = positions.len() as u32;
        for index in 0..shape.positions.len() {
            let position = matrix.transform_point3(Vec3::from(shape.positions[index]));
            min = min.min(position);
            max = max.max(position);
            positions.push(position.to_array());
            normals.push((normal_matrix * Vec3::from(shape.normals[index])).normalize_or_zero().to_array());
            uvs.push(shape.uvs[index]);
            colors.push(member.color);
            if tangents_wanted {
                let tangent = shape.tangents.as_ref().and_then(|source| source.get(index)).copied().unwrap_or([1.0, 0.0, 0.0, 1.0]);
                let direction = (linear * Vec3::new(tangent[0], tangent[1], tangent[2])).normalize_or_zero();
                tangents.push([direction.x, direction.y, direction.z, tangent[3]]);
            }
        }
        indices.extend(shape.indices.iter().map(|index| base + index));
    }
    let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD);
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, normals);
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uvs);
    if tangents_wanted {
        mesh.insert_attribute(Mesh::ATTRIBUTE_TANGENT, tangents);
    }
    mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, colors);
    mesh.insert_indices(Indices::U32(indices));
    Some(Piece { mesh, min, max })
}

type BuildSlot = Arc<Mutex<Option<Option<Built>>>>;

pub(super) type Transition = (BatchKey, usize, Option<Membership>);

struct Build {
    included: Vec<usize>,
    result: BuildSlot,
}

#[derive(Default)]
struct Batch {
    entities: [Option<Entity>; 2],
    members: HashMap<usize, Member>,
    drawn: HashSet<usize>,
    leaving: HashSet<usize>,
    dirty: bool,
    build: Option<Build>,
}

#[derive(Default)]
pub(super) struct Batches {
    geometry: Option<Arc<ShapeGeometry>>,
    batches: HashMap<BatchKey, Batch>,
    active: HashSet<BatchKey>,
    pruned: bool,
}

impl Batches {
    pub(super) fn has_geometry(&self) -> bool {
        self.geometry.is_some()
    }

    pub(super) fn set_geometry(&mut self, geometry: ShapeGeometry) {
        self.geometry = Some(Arc::new(geometry));
    }

    pub(super) fn is_empty(&self) -> bool {
        self.batches.is_empty()
    }

    pub(super) fn busy(&mut self) -> bool {
        !self.active.is_empty() || std::mem::take(&mut self.pruned)
    }

    pub(super) fn join(&mut self, key: BatchKey, part: usize, member: Member) -> Membership {
        let batch = self.batches.entry(key).or_default();
        batch.members.insert(part, member);
        batch.dirty = true;
        self.active.insert(key);
        Membership::Joining
    }

    pub(super) fn leave(&mut self, key: BatchKey, part: usize, membership: Membership) -> Option<Membership> {
        let batch = self.batches.get_mut(&key)?;
        batch.members.remove(&part);
        match membership {
            Membership::Joining => None,
            Membership::Drawn | Membership::Leaving => {
                batch.leaving.insert(part);
                batch.dirty = true;
                self.active.insert(key);
                Some(Membership::Leaving)
            }
        }
    }

    pub(super) fn restyle(&mut self, key: BatchKey, part: usize, member: Member) -> bool {
        let Some(batch) = self.batches.get_mut(&key) else {
            return false;
        };
        let Some(slot) = batch.members.get_mut(&part) else {
            return false;
        };
        *slot = member;
        batch.dirty = true;
        self.active.insert(key);
        true
    }

    pub(super) fn forget(&mut self, key: BatchKey, part: usize) {
        if let Some(batch) = self.batches.get_mut(&key) {
            batch.members.remove(&part);
            batch.leaving.remove(&part);
            if batch.drawn.contains(&part) {
                batch.dirty = true;
            }
            self.active.insert(key);
        }
    }

    pub(super) fn clips(&self) -> HashSet<Option<crate::overlap_box::LayerKey>> {
        self.batches.keys().map(|key| key.clip).collect()
    }

    pub(super) fn update(&mut self, commands: &mut Commands, meshes: &mut Assets<Mesh>, materials: &impl Fn(Option<crate::overlap_box::LayerKey>) -> Handle<PartMaterial>) -> Vec<Transition> {
        let mut transitions = Vec::new();
        let Some(geometry) = self.geometry.clone() else {
            return transitions;
        };
        let mut finished = Vec::new();
        let mut settled = Vec::new();
        for key in self.active.iter().copied().collect::<Vec<_>>() {
            let Some(batch) = self.batches.get_mut(&key) else {
                settled.push(key);
                continue;
            };
            let key = &key;
            let ready = batch.build.as_ref().and_then(|build| build.result.lock().take());
            let material = materials(key.clip);
            if let Some(result) = ready
                && let Some(build) = batch.build.take()
            {
                if build.included.iter().all(|part| batch.members.contains_key(part)) {
                    swap(commands, meshes, &material, *key, batch, build.included, result, &mut transitions);
                } else {
                    batch.dirty = true;
                }
            }
            if batch.dirty && batch.build.is_none() {
                batch.dirty = false;
                let mut members: Vec<(usize, Member)> = batch.members.iter().map(|(part, member)| (*part, member.clone())).collect();
                members.sort_unstable_by_key(|(part, _)| *part);
                let included: Vec<usize> = members.iter().map(|(part, _)| *part).collect();
                if members.is_empty() {
                    swap(commands, meshes, &material, *key, batch, included, None, &mut transitions);
                } else {
                    let result: BuildSlot = Arc::new(Mutex::new(None));
                    let slot = result.clone();
                    let geometry = geometry.clone();
                    crate::tasks::spawn_blocking(move || {
                        let members: Vec<Member> = members.into_iter().map(|(_, member)| member).collect();
                        *slot.lock() = Some(build(&geometry, &members));
                    });
                    batch.build = Some(Build { included, result });
                }
            }
            if batch.entities.iter().all(Option::is_none) && batch.members.is_empty() && batch.leaving.is_empty() && batch.drawn.is_empty() && batch.build.is_none() && !batch.dirty {
                finished.push(*key);
            } else if batch.build.is_none() && !batch.dirty {
                settled.push(*key);
            }
        }
        self.pruned |= !finished.is_empty();
        for key in finished {
            self.batches.remove(&key);
            self.active.remove(&key);
        }
        for key in settled {
            self.active.remove(&key);
        }
        transitions
    }
}

fn place(commands: &mut Commands, meshes: &mut Assets<Mesh>, material: &Handle<PartMaterial>, slot: &mut Option<Entity>, piece: Option<Piece>, casting: bool) {
    let Some(piece) = piece else {
        if let Some(entity) = slot.take() {
            commands.entity(entity).despawn();
        }
        return;
    };
    let handle = meshes.add(piece.mesh);
    let aabb = Aabb::from_min_max(piece.min, piece.max);
    match slot {
        Some(entity) => {
            commands.entity(*entity).insert((Mesh3d(handle), aabb));
        }
        None => {
            let mut entity = commands.spawn((BatchVisual, Mesh3d(handle), MeshMaterial3d(material.clone()), Transform::IDENTITY, Visibility::Inherited, aabb, NoAutoAabb));
            if !casting {
                entity.insert(NotShadowCaster);
            }
            *slot = Some(entity.id());
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn swap(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    material: &Handle<PartMaterial>,
    key: BatchKey,
    batch: &mut Batch,
    included: Vec<usize>,
    result: Option<Built>,
    transitions: &mut Vec<Transition>,
) {
    match result {
        Some(built) => {
            let [casting, quiet] = &mut batch.entities;
            place(commands, meshes, material, casting, built.casting, true);
            place(commands, meshes, material, quiet, built.quiet, false);
        }
        None => {
            for entity in batch.entities.iter_mut().filter_map(Option::take) {
                commands.entity(entity).despawn();
            }
        }
    }
    let included: HashSet<usize> = included.into_iter().collect();
    for part in &included {
        if !batch.drawn.contains(part) {
            transitions.push((key, *part, Some(Membership::Drawn)));
        }
    }
    let leaving: Vec<usize> = batch.leaving.iter().copied().filter(|part| !included.contains(part)).collect();
    for part in leaving {
        batch.leaving.remove(&part);
        transitions.push((key, part, None));
    }
    batch.drawn = included;
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::world::CommandQueue;

    struct Harness {
        world: World,
        meshes: Assets<Mesh>,
        material: Handle<PartMaterial>,
        clipped: Handle<PartMaterial>,
        batches: Batches,
    }

    impl Harness {
        fn new() -> Self {
            let block = Cuboid::new(1.0, 1.0, 1.0).mesh().build();
            let wedge = Cuboid::new(1.0, 1.0, 1.0).mesh().build();
            let cylinder = Cylinder::new(0.5, 1.0).mesh().resolution(8).build();
            let mut batches = Batches::default();
            batches.set_geometry(ShapeGeometry::new(&block, &wedge, &cylinder).expect("shapes"));
            let clipped = bevy::asset::uuid_handle!("0c5e2a71-9f3b-4d86-a1e4-7b2d9c6f0a35");
            Self { world: World::new(), meshes: Assets::default(), material: Handle::default(), clipped, batches }
        }

        fn step(&mut self) -> Vec<Transition> {
            let mut queue = CommandQueue::default();
            let transitions = {
                let mut commands = Commands::new(&mut queue, &self.world);
                let material = self.material.clone();
                let clipped = self.clipped.clone();
                self.batches.update(&mut commands, &mut self.meshes, &|clip| if clip.is_some() { clipped.clone() } else { material.clone() })
            };
            queue.apply(&mut self.world);
            transitions
        }

        fn settle(&mut self) -> Vec<Transition> {
            let mut all = Vec::new();
            for _ in 0..400 {
                all.extend(self.step());
                let busy = self.batches.batches.values().any(|batch| batch.build.is_some() || batch.dirty);
                if !busy {
                    return all;
                }
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            panic!("batches never settled");
        }

        fn slot_vertices(&self, key: BatchKey, slot: usize) -> usize {
            let Some(entity) = self.batches.batches.get(&key).and_then(|batch| batch.entities[slot]) else {
                return 0;
            };
            let handle = &self.world.get::<Mesh3d>(entity).expect("mesh").0;
            self.meshes.get(handle).map(Mesh::count_vertices).unwrap_or(0)
        }

        fn vertices(&self, key: BatchKey) -> usize {
            self.slot_vertices(key, 0) + self.slot_vertices(key, 1)
        }
    }

    fn member(x: f32) -> Member {
        Member { shape: PartShape::Block, transform: Transform::from_xyz(x, 1.0, 1.0), color: [1.0, 0.0, 0.0, 1.0], shadow: true, geometry: None, casts: true, hidden: false, clip: None }
    }

    #[test]
    fn members_join_leave_and_are_forgotten_without_ghosts() {
        let mut harness = Harness::new();
        let key = BatchKey::of(&member(1.0));
        for part in 1..=3 {
            assert_eq!(harness.batches.join(key, part, member(part as f32)), Membership::Joining);
        }
        let joined = harness.settle();
        assert_eq!(joined.iter().filter(|(_, _, state)| *state == Some(Membership::Drawn)).count(), 3);
        assert_eq!(harness.vertices(key), 3 * 24);

        assert_eq!(harness.batches.leave(key, 2, Membership::Drawn), Some(Membership::Leaving));
        let left = harness.settle();
        assert_eq!(left, vec![(key, 2, None)]);
        assert_eq!(harness.vertices(key), 2 * 24);

        harness.batches.forget(key, 3);
        assert!(harness.settle().is_empty());
        assert_eq!(harness.vertices(key), 24);

        harness.batches.forget(key, 1);
        harness.settle();
        assert!(harness.batches.is_empty());
        assert_eq!(harness.world.query::<&BatchVisual>().iter(&harness.world).count(), 0);
    }

    #[test]
    fn clipped_members_batch_apart_with_their_own_material() {
        let mut harness = Harness::new();
        let clip = Some(crate::overlap_box::LayerKey { slot: 0, code: 1 });
        let plain = BatchKey::of(&member(1.0));
        let layered_member = Member { clip, ..member(2.0) };
        let layered = BatchKey::of(&layered_member);
        assert_ne!(plain, layered);
        harness.batches.join(plain, 1, member(1.0));
        harness.batches.join(layered, 2, layered_member);
        harness.settle();
        assert_eq!(harness.batches.clips(), HashSet::from([None, clip]));
        let material = |key: BatchKey| {
            let entity = harness.batches.batches[&key].entities[0].expect("drawn");
            harness.world.get::<MeshMaterial3d<PartMaterial>>(entity).expect("material").0.clone()
        };
        assert_eq!(material(layered), harness.clipped);
        assert_eq!(material(plain), harness.material);
        assert_eq!(harness.vertices(layered), 24);
    }

    #[test]
    fn a_member_leaving_during_a_build_is_never_drawn() {
        let mut harness = Harness::new();
        let key = BatchKey::of(&member(1.0));
        harness.batches.join(key, 1, member(1.0));
        harness.batches.join(key, 2, member(2.0));
        harness.step();
        assert_eq!(harness.batches.leave(key, 2, Membership::Joining), None);
        let transitions = harness.settle();
        assert_eq!(transitions, vec![(key, 1, Some(Membership::Drawn))]);
        assert_eq!(harness.vertices(key), 24);
    }

    fn one_face() -> Arc<ShapeData> {
        let mesh = super::super::nanite_shapes::variant_mesh(super::super::nanite_shapes::VariantKey::Faces { wedge: false, mask: 0b1 });
        Arc::new(ShapeData::from_mesh(&super::super::parts::with_tangents(mesh)).expect("face"))
    }

    #[test]
    fn level_changes_rebuild_in_place_without_moving_members() {
        let mut harness = Harness::new();
        let key = BatchKey::of(&member(1.0));
        for part in 1..=3 {
            harness.batches.join(key, part, member(part as f32));
        }
        harness.settle();
        assert_eq!(harness.vertices(key), 3 * 24);
        let entity = harness.batches.batches[&key].entities[0];

        let lowered = Member { geometry: Some(one_face()), ..member(2.0) };
        assert_eq!(BatchKey::of(&lowered), key);
        assert!(harness.batches.restyle(key, 2, lowered));
        assert!(harness.settle().is_empty());
        assert_eq!(harness.vertices(key), 2 * 24 + 4);
        assert_eq!(harness.batches.batches[&key].entities[0], entity);

        assert!(harness.batches.restyle(key, 3, Member { casts: false, ..member(3.0) }));
        assert!(harness.settle().is_empty());
        assert_eq!(harness.slot_vertices(key, 0), 24 + 4);
        assert_eq!(harness.slot_vertices(key, 1), 24);
        assert!(harness.world.get::<NotShadowCaster>(harness.batches.batches[&key].entities[1].unwrap()).is_some());

        assert!(harness.batches.restyle(key, 1, Member { hidden: true, ..member(1.0) }));
        assert!(harness.settle().is_empty());
        assert_eq!(harness.vertices(key), 4 + 24);

        assert!(!harness.batches.restyle(key, 9, member(9.0)));
        let ball = Member { shape: PartShape::Ball, geometry: Some(one_face()), ..member(4.0) };
        harness.batches.join(key, 4, ball);
        assert_eq!(harness.settle(), vec![(key, 4, Some(Membership::Drawn))]);
        assert_eq!(harness.vertices(key), 4 + 24 + 4);
    }
}
