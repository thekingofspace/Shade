mod bvh;
pub(crate) mod cache;

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Weak};

use bevy::math::Vec3;
use parking_lot::Mutex;

use crate::datatypes::{CFrame, Vector3};
use crate::enums::PartShape;
use crate::instance::parts::BasePartState;
use crate::instance::{BasePart, ClassHandle, Instance};
use crate::mesh::MeshData;

pub use cache::{GpuScene, RayCacheSlot, RayScene};

const EPSILON: f32 = 1e-6;

#[derive(Clone, Debug)]
pub struct RayHit {
    pub part: BasePart,
    pub position: Vector3,
    pub normal: Vector3,
    pub distance: f32,
}

#[derive(Clone, Debug)]
pub struct CastResult {
    pub instance: Instance,
    pub position: Vector3,
    pub normal: Vector3,
    pub distance: f32,
    pub material: Option<Instance>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FilterMode {
    #[default]
    Exclude,
    Include,
}

#[derive(Clone, Debug, Default)]
pub struct RayFilter {
    pub instances: Vec<Instance>,
    pub mode: FilterMode,
    pub respect_can_collide: bool,
    pub include_hidden: bool,
    pub ignore_can_query: bool,
}

pub(crate) const UNION: u8 = 1;
pub(crate) const CAN_COLLIDE: u8 = 2;
pub(crate) const CAN_QUERY: u8 = 4;
pub(crate) const HIDDEN: u8 = 8;

#[derive(Clone, Copy)]
pub(crate) struct FlagMask {
    reject: u8,
    require: u8,
}

impl FlagMask {
    pub(crate) fn passes(self, flags: u8) -> bool {
        flags & self.reject == 0 && flags & self.require == self.require
    }
}

pub(crate) fn state_flags(union: bool, state: &BasePartState) -> u8 {
    let mut flags = 0;
    if union {
        flags |= UNION;
    }
    if state.can_collide {
        flags |= CAN_COLLIDE;
    }
    if state.can_query {
        flags |= CAN_QUERY;
    }
    if state.transparency >= 1.0 {
        flags |= HIDDEN;
    }
    flags
}

impl RayFilter {
    pub(crate) fn flag_mask(&self) -> FlagMask {
        let mut reject = UNION;
        if !self.include_hidden {
            reject |= HIDDEN;
        }
        let mut require = 0;
        if self.respect_can_collide {
            require |= CAN_COLLIDE;
        }
        if !self.ignore_can_query {
            require |= CAN_QUERY;
        }
        FlagMask { reject, require }
    }

    pub(crate) fn includes(&self) -> bool {
        self.mode == FilterMode::Include
    }
}

const WRITE_CAPACITY: usize = 16384;

struct PartWrites {
    sequence: u64,
    ids: Vec<usize>,
}

static PART_WRITES: Mutex<PartWrites> = Mutex::new(PartWrites { sequence: 0, ids: Vec::new() });
static WRITE_SEQUENCE: AtomicU64 = AtomicU64::new(0);

pub fn part_written(id: usize) {
    let mut writes = PART_WRITES.lock();
    let index = (writes.sequence % WRITE_CAPACITY as u64) as usize;
    if writes.ids.len() < WRITE_CAPACITY {
        writes.ids.push(id);
    } else {
        writes.ids[index] = id;
    }
    writes.sequence += 1;
    WRITE_SEQUENCE.store(writes.sequence, Ordering::Release);
}

pub(crate) fn write_sequence() -> u64 {
    WRITE_SEQUENCE.load(Ordering::Acquire)
}

pub(crate) fn writes_since(since: u64, ids: &mut Vec<usize>) -> Option<u64> {
    let writes = PART_WRITES.lock();
    if since > writes.sequence || writes.sequence - since > WRITE_CAPACITY as u64 {
        return None;
    }
    ids.extend((since..writes.sequence).map(|sequence| writes.ids[(sequence % WRITE_CAPACITY as u64) as usize]));
    Some(writes.sequence)
}

pub(crate) enum Listed {
    Nothing,
    Slots(Arc<Vec<u32>>),
    Ancestors(Vec<usize>),
}

impl Listed {
    pub(crate) fn ancestors(instances: &[Instance]) -> Self {
        if instances.is_empty() {
            return Self::Nothing;
        }
        let mut ids: Vec<usize> = instances.iter().map(Instance::ptr_id).collect();
        ids.sort_unstable();
        ids.dedup();
        Self::Ancestors(ids)
    }

    pub(crate) fn contains(&self, slot: u32, part: &Instance) -> bool {
        match self {
            Self::Nothing => false,
            Self::Slots(slots) => slots.binary_search(&slot).is_ok(),
            Self::Ancestors(ids) => {
                let has = |id: usize| if ids.len() <= 8 { ids.contains(&id) } else { ids.binary_search(&id).is_ok() };
                has(part.ptr_id()) || part.ancestors().any(|ancestor| has(ancestor.ptr_id()))
            }
        }
    }
}

struct Plane {
    normal: [f32; 3],
    offset: f32,
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn convex(planes: &[Plane], origin: [f32; 3], direction: [f32; 3]) -> Option<(f32, [f32; 3])> {
    let mut enter = f32::NEG_INFINITY;
    let mut exit = f32::INFINITY;
    let mut normal = [0.0; 3];
    for plane in planes {
        let denominator = dot(plane.normal, direction);
        let numerator = plane.offset - dot(plane.normal, origin);
        if denominator.abs() < EPSILON {
            if numerator < 0.0 {
                return None;
            }
            continue;
        }
        let t = numerator / denominator;
        if denominator < 0.0 {
            if t > enter {
                enter = t;
                normal = plane.normal;
            }
        } else if t < exit {
            exit = t;
        }
        if enter > exit {
            return None;
        }
    }
    (enter >= 0.0 && enter <= exit).then_some((enter, normal))
}

fn box_planes(half: [f32; 3]) -> [Plane; 6] {
    let plane = |axis: usize, sign: f32| {
        let mut normal = [0.0; 3];
        normal[axis] = sign;
        Plane { normal, offset: half[axis] }
    };
    [plane(0, 1.0), plane(0, -1.0), plane(1, 1.0), plane(1, -1.0), plane(2, 1.0), plane(2, -1.0)]
}

fn wedge_planes(half: [f32; 3]) -> [Plane; 5] {
    let length = (half[2] * half[2] + half[1] * half[1]).sqrt().max(EPSILON);
    [
        Plane { normal: [1.0, 0.0, 0.0], offset: half[0] },
        Plane { normal: [-1.0, 0.0, 0.0], offset: half[0] },
        Plane { normal: [0.0, -1.0, 0.0], offset: half[1] },
        Plane { normal: [0.0, 0.0, 1.0], offset: half[2] },
        Plane { normal: [0.0, half[2] / length, -half[1] / length], offset: 0.0 },
    ]
}

fn sphere(radius: f32, origin: [f32; 3], direction: [f32; 3]) -> Option<(f32, [f32; 3])> {
    let a = dot(direction, direction);
    let b = 2.0 * dot(origin, direction);
    let c = dot(origin, origin) - radius * radius;
    let discriminant = b * b - 4.0 * a * c;
    if discriminant < 0.0 || a < EPSILON {
        return None;
    }
    let t = (-b - discriminant.sqrt()) / (2.0 * a);
    if t < 0.0 {
        return None;
    }
    let point = [origin[0] + direction[0] * t, origin[1] + direction[1] * t, origin[2] + direction[2] * t];
    Some((t, [point[0] / radius, point[1] / radius, point[2] / radius]))
}

fn cylinder(radius: f32, half_length: f32, origin: [f32; 3], direction: [f32; 3]) -> Option<(f32, [f32; 3])> {
    let mut enter = f32::NEG_INFINITY;
    let mut exit = f32::INFINITY;
    let mut normal = [0.0; 3];
    if direction[0].abs() < EPSILON {
        if origin[0].abs() > half_length {
            return None;
        }
    } else {
        let a = (-half_length - origin[0]) / direction[0];
        let b = (half_length - origin[0]) / direction[0];
        let (near, far) = if a < b { (a, b) } else { (b, a) };
        enter = near;
        exit = far;
        normal = [-direction[0].signum(), 0.0, 0.0];
    }
    let a = direction[1] * direction[1] + direction[2] * direction[2];
    let b = 2.0 * (origin[1] * direction[1] + origin[2] * direction[2]);
    let c = origin[1] * origin[1] + origin[2] * origin[2] - radius * radius;
    if a < EPSILON {
        if c > 0.0 {
            return None;
        }
    } else {
        let discriminant = b * b - 4.0 * a * c;
        if discriminant < 0.0 {
            return None;
        }
        let root = discriminant.sqrt();
        let near = (-b - root) / (2.0 * a);
        let far = (-b + root) / (2.0 * a);
        if near > enter {
            enter = near;
            let y = origin[1] + direction[1] * near;
            let z = origin[2] + direction[2] * near;
            normal = [0.0, y / radius, z / radius];
        }
        exit = exit.min(far);
    }
    (enter >= 0.0 && enter <= exit).then_some((enter, normal))
}

pub(crate) type Clip<'a> = Option<(&'a crate::overlap_box::Snapshot, crate::overlap_box::LayerKey)>;

pub(crate) fn shown(clip: Clip, origin: Vector3, unit: Vector3, distance: f32) -> bool {
    clip.is_none_or(|(snapshot, key)| snapshot.visible(key, (origin + unit * distance).to_vec3()))
}

pub(crate) fn overlap_snapshot() -> Option<Arc<crate::overlap_box::Snapshot>> {
    crate::overlap_box::active().then(crate::overlap_box::snapshot).filter(|snapshot| !snapshot.is_empty())
}

fn intersect_mesh_part(data: &MeshData, cframe: CFrame, size: Vector3, origin: Vector3, direction: Vector3, clip: Clip) -> Option<(f32, Vector3)> {
    let scale = size.to_vec3() / data.size.max(Vec3::splat(1e-4));
    let inverse = cframe.inverse();
    let local_origin = inverse.point_to_world_space(origin).to_vec3() / scale;
    let local_direction = inverse.vector_to_world_space(direction).to_vec3() / scale;
    let (distance, normal) = match clip {
        None => crate::mesh::intersect_mesh(data, local_origin, local_direction)?,
        Some(_) => crate::mesh::intersect_mesh_where(data, local_origin, local_direction, |distance| shown(clip, origin, direction, distance))?,
    };
    let world_normal = cframe.vector_to_world_space(Vector3::from_vec3((normal / scale).normalize_or_zero())).unit();
    Some((distance, world_normal))
}

pub fn intersect_part(state: &BasePartState, origin: Vector3, direction: Vector3) -> Option<(f32, Vector3)> {
    if !state.mesh_id.is_empty()
        && let Some(data) = crate::mesh::registered_mesh(&state.mesh_id)
    {
        return intersect_mesh_part(&data, state.cframe, state.size, origin, direction, None);
    }
    intersect_shape(state.shape, state.cframe, state.size, origin, direction)
}

pub(crate) fn intersect_clipped(mesh: Option<&MeshData>, shape: PartShape, cframe: CFrame, size: Vector3, origin: Vector3, unit: Vector3, clip: Clip) -> Option<(f32, Vector3)> {
    match mesh {
        Some(data) => intersect_mesh_part(data, cframe, size, origin, unit, clip),
        None => intersect_shape(shape, cframe, size, origin, unit).filter(|(distance, _)| shown(clip, origin, unit, *distance)),
    }
}

pub fn intersect_shape(shape: PartShape, cframe: CFrame, size: Vector3, origin: Vector3, direction: Vector3) -> Option<(f32, Vector3)> {
    let inverse = cframe.inverse();
    let local_origin = inverse.point_to_world_space(origin);
    let local_direction = inverse.vector_to_world_space(direction);
    let o = [local_origin.x, local_origin.y, local_origin.z];
    let d = [local_direction.x, local_direction.y, local_direction.z];
    let half = [size.x * 0.5, size.y * 0.5, size.z * 0.5];
    let hit = match shape {
        PartShape::Block => convex(&box_planes(half), o, d),
        PartShape::Wedge => convex(&wedge_planes(half), o, d),
        PartShape::Ball => sphere(half[0].min(half[1]).min(half[2]), o, d),
        PartShape::Cylinder => cylinder(half[1].min(half[2]), half[0], o, d),
    }?;
    let normal = cframe.vector_to_world_space(Vector3::new(hit.1[0], hit.1[1], hit.1[2])).unit();
    Some((hit.0, normal))
}

fn sphere_reachable(center: Vector3, radius: f32, origin: Vector3, direction: Vector3, length: f32) -> bool {
    let offset = center - origin;
    let along = offset.dot(direction).clamp(0.0, length);
    let closest = origin + direction * along;
    (center - closest).magnitude() <= radius
}

struct MeshBounds {
    data: Weak<MeshData>,
    min: Vec3,
    max: Vec3,
}

static MESH_BOUNDS: LazyLock<Mutex<(HashMap<usize, MeshBounds>, usize)>> = LazyLock::new(|| Mutex::new((HashMap::new(), 0)));

pub(crate) fn mesh_bounds(data: &Arc<MeshData>) -> (Vec3, Vec3) {
    let key = Arc::as_ptr(data) as usize;
    if let Some(known) = MESH_BOUNDS.lock().0.get(&key)
        && known.data.upgrade().is_some_and(|alive| Arc::ptr_eq(&alive, data))
    {
        return (known.min, known.max);
    }
    let (min, max) = data
        .positions
        .iter()
        .fold((Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY)), |(min, max), position| {
            let point = Vec3::from_array(*position);
            (min.min(point), max.max(point))
        });
    let mut cache = MESH_BOUNDS.lock();
    let (map, live) = &mut *cache;
    if map.len() > 64 && map.len() > *live * 2 {
        map.retain(|_, known| known.data.strong_count() > 0);
        *live = map.len();
    }
    map.insert(key, MeshBounds { data: Arc::downgrade(data), min, max });
    (min, max)
}

struct BrutePart {
    flags: u8,
    shape: PartShape,
    cframe: CFrame,
    size: Vector3,
    mesh: Option<String>,
}

fn part_hit(part: &BasePart, origin: Vector3, unit: Vector3, length: f32, mask: FlagMask, listed: &Listed, include: bool, overlap: Option<&crate::overlap_box::Snapshot>) -> Option<RayHit> {
    let union = part.class_name() == "Union";
    let probe = part.read(|state| BrutePart {
        flags: state_flags(union, state),
        shape: state.shape,
        cframe: state.cframe,
        size: state.size,
        mesh: (!state.mesh_id.is_empty()).then(|| state.mesh_id.clone()),
    });
    if !mask.passes(probe.flags) || listed.contains(u32::MAX, part.instance()) != include {
        return None;
    }
    if !sphere_reachable(Vector3::from_vec3(probe.cframe.position), probe.size.magnitude() * 0.5, origin, unit, length) {
        return None;
    }
    let registered = probe.mesh.as_deref().and_then(crate::mesh::registered_mesh);
    let clip = overlap.and_then(|snapshot| snapshot.part_key(part.instance()).map(|key| (snapshot, key)));
    let (distance, normal) = intersect_clipped(registered.as_deref(), probe.shape, probe.cframe, probe.size, origin, unit, clip)?;
    (distance <= length).then(|| RayHit { part: part.clone(), position: origin + unit * distance, normal, distance })
}

pub fn raycast_parts<'a>(parts: impl IntoIterator<Item = &'a BasePart>, origin: Vector3, direction: Vector3, filter: &RayFilter) -> Option<RayHit> {
    let length = direction.magnitude();
    if length < EPSILON {
        return None;
    }
    let unit = direction * (1.0 / length);
    let mask = filter.flag_mask();
    let listed = Listed::ancestors(&filter.instances);
    let overlap = overlap_snapshot();
    let mut best: Option<RayHit> = None;
    for part in parts {
        let Some(hit) = part_hit(part, origin, unit, length, mask, &listed, filter.includes(), overlap.as_deref()) else {
            continue;
        };
        if best.as_ref().is_some_and(|best| best.distance <= hit.distance) {
            continue;
        }
        best = Some(hit);
    }
    best
}

pub fn raycast_all<'a>(parts: impl IntoIterator<Item = &'a BasePart>, origin: Vector3, direction: Vector3, filter: &RayFilter) -> Vec<RayHit> {
    let length = direction.magnitude();
    if length < EPSILON {
        return Vec::new();
    }
    let unit = direction * (1.0 / length);
    let mask = filter.flag_mask();
    let listed = Listed::ancestors(&filter.instances);
    let overlap = overlap_snapshot();
    let mut hits: Vec<RayHit> = parts.into_iter().filter_map(|part| part_hit(part, origin, unit, length, mask, &listed, filter.includes(), overlap.as_deref())).collect();
    hits.sort_by(|a, b| a.distance.total_cmp(&b.distance));
    hits
}

pub fn workspace_of(root: &Instance) -> Option<Instance> {
    if root.class_name() == "Workspace" { Some(root.clone()) } else { root.find_first_child_of_class("Workspace") }
}

pub(crate) fn viewport_parts(workspace: &Instance) -> std::collections::HashSet<usize> {
    let frames = workspace.cached_class_matching("viewport-frames", &["ViewportFrame"], |instance| instance.class_name() == "ViewportFrame");
    let mut parts = std::collections::HashSet::new();
    for frame in frames.iter() {
        parts.extend(frame.cached_matching("parts", |instance| instance.is_a("BasePart")).iter().map(Instance::ptr_id));
    }
    parts
}

pub fn excluded_parts(workspace: &Instance) -> Arc<std::collections::HashSet<usize>> {
    cache::excluded(workspace)
}

pub fn workspace_parts(root: &Instance) -> Vec<BasePart> {
    let Some(workspace) = workspace_of(root) else {
        return Vec::new();
    };
    let excluded = cache::excluded(&workspace);
    workspace.cached_descendants().iter().filter(|instance| excluded.is_empty() || !excluded.contains(&instance.ptr_id())).filter_map(BasePart::cast).collect()
}

pub fn parts_near(root: &Instance, center: Vec3, reach: f32) -> Vec<BasePart> {
    let Some(workspace) = workspace_of(root) else {
        return Vec::new();
    };
    match cache::scene(&workspace) {
        Some(scene) => scene.near(center, reach),
        None => workspace_parts(&workspace),
    }
}

pub fn scene(root: &Instance) -> Option<RayScene> {
    cache::scene(&workspace_of(root)?)
}

pub fn raycast(root: &Instance, origin: Vector3, direction: Vector3, filter: &RayFilter) -> Option<RayHit> {
    let workspace = workspace_of(root)?;
    let (scene, listed) = cache::prepare(&workspace, filter)?;
    scene.nearest(origin, direction, filter, &listed)
}

pub fn raycast_all_in(root: &Instance, origin: Vector3, direction: Vector3, filter: &RayFilter) -> Vec<RayHit> {
    let Some(workspace) = workspace_of(root) else {
        return Vec::new();
    };
    let Some((scene, listed)) = cache::prepare(&workspace, filter) else {
        return Vec::new();
    };
    scene.all(origin, direction, filter, &listed)
}

pub struct Terrain {
    service: Instance,
    field: crate::voxel::field::SharedField,
}

impl Terrain {
    pub fn of(workspace: &Instance, filter: &RayFilter) -> Option<Self> {
        let service = workspace.parent()?.find_first_child_of_class("VoxelService")?;
        let listed = filter.instances.contains(&service);
        if listed != filter.includes() {
            return None;
        }
        let field = service.with_state(|state: &crate::instance::voxel::VoxelServiceState| state.field.clone())?;
        Some(Self { service, field })
    }

    pub fn hit(&self, origin: Vector3, direction: Vector3, limit: Option<f32>) -> Option<CastResult> {
        let guard = self.field.try_read()?;
        if guard.block_count() == 0 {
            return None;
        }
        let origin = origin.to_vec3();
        let direction = direction.to_vec3();
        let length = limit.unwrap_or(direction.length()).min(direction.length());
        let (distance, normal) = guard.raycast(origin, direction, length)?;
        let position = origin + direction.normalize_or_zero() * distance;
        let material = guard.material_at(position - normal * guard.voxel_size() * 0.5).and_then(|id| guard.palette().get(id as usize)).and_then(|entry| entry.material.upgrade());
        Some(CastResult { instance: self.service.clone(), position: Vector3::from_vec3(position), normal: Vector3::from_vec3(normal), distance, material })
    }
}

pub fn merge_terrain(terrain: Option<&Terrain>, origin: Vector3, direction: Vector3, part: Option<RayHit>) -> Option<CastResult> {
    let limit = part.as_ref().map(|hit| hit.distance);
    if let Some(hit) = terrain.and_then(|terrain| terrain.hit(origin, direction, limit)) {
        return Some(hit);
    }
    part.map(|hit| CastResult {
        instance: hit.part.instance().clone(),
        position: hit.position,
        normal: hit.normal,
        distance: hit.distance,
        material: hit.part.material().map(|material| material.instance().clone()),
    })
}

pub struct BatchScene {
    scene: RayScene,
    listed: Listed,
    filter: RayFilter,
    terrain: Option<Terrain>,
}

impl BatchScene {
    pub fn new(workspace: &Instance, filter: RayFilter) -> Option<Self> {
        let scene = cache::scene(workspace)?;
        let listed = scene.resolve(&filter);
        let terrain = Terrain::of(workspace, &filter);
        Some(Self { scene, listed, filter, terrain })
    }

    pub fn cast(&self, origin: Vector3, direction: Vector3) -> Option<CastResult> {
        let part = self.scene.nearest(origin, direction, &self.filter, &self.listed);
        merge_terrain(self.terrain.as_ref(), origin, direction, part)
    }

    pub fn refine(&self, origin: Vector3, direction: Vector3, gpu: [u32; 4]) -> (Option<CastResult>, bool) {
        let (part, fallback) = self.scene.refine(origin, direction, &self.filter, &self.listed, gpu);
        (merge_terrain(self.terrain.as_ref(), origin, direction, part), fallback)
    }

    pub fn gpu_scene(&self, workspace: &Instance) -> Arc<GpuScene> {
        cache::gpu_scene(workspace, &self.scene)
    }

    pub fn mask(&self) -> Vec<u32> {
        self.scene.mask(&self.filter, &self.listed)
    }
}

pub fn cast(workspace: &Instance, origin: Vector3, direction: Vector3, filter: &RayFilter) -> Option<CastResult> {
    let part = raycast(workspace, origin, direction, filter);
    merge_terrain(Terrain::of(workspace, filter).as_ref(), origin, direction, part)
}

#[cfg(test)]
mod tests;
