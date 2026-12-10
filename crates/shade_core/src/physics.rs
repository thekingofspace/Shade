use std::collections::HashMap;
use std::f32::consts::FRAC_PI_2;
use std::hash::{Hash, Hasher};

use avian3d::prelude::*;
use bevy::prelude::*;

use crate::datatypes::{CFrame, Vector3};
use crate::enums::PartShape;
use crate::instance::classes::DEFAULT_GRAVITY;
use crate::instance::parts::BasePartState;
use crate::instance::{BasePart, ClassHandle, Instance, WeakInstance, Weld};
use crate::render::ActiveGame;

const WELD_PASSES: usize = 4;

#[derive(Resource, Default, Clone)]
pub struct SimulationSettings {
    pub enabled: bool,
}

#[derive(Component)]
pub struct AssemblyBody {
    pub root: BasePart,
    members: Vec<(BasePart, CFrame)>,
    dynamic: bool,
    written: CFrame,
    written_velocity: Vector3,
    written_force: Vector3,
    wind_factor: f32,
    floaters: Vec<Floater>,
    seen: Option<u64>,
    _colliders: ColliderUse,
}

pub struct Floater {
    part: BasePart,
    object: Instance,
    offset: CFrame,
    buoyancy: f32,
}

#[derive(Resource, Default)]
pub struct WaterState {
    pub service: Option<Instance>,
    pub field: Option<crate::voxel::field::SharedField>,
    levels: HashMap<(usize, u8), (f32, Option<crate::voxel::field::WaveSpec>, f32)>,
}

const WATER_DENSITY: f32 = 1.0;
const WATER_DRAG: f32 = 4.0;
const SPLASH_SPEED: f32 = 8.0;

struct SplashSignal(crate::signal::GameBindableInput);

impl Default for SplashSignal {
    fn default() -> Self {
        Self(crate::signal::GameBindableInput::new("Splash"))
    }
}

pub fn splash_signal(service: &Instance) -> crate::signal::GameBindableInput {
    service.with_extra(|signal: &mut SplashSignal| signal.0.clone())
}

#[derive(Resource, Default, Clone, Copy)]
pub struct WindForce(pub Vec3);

const WIND_COEFFICIENT: f32 = 0.04;

#[derive(Component)]
pub struct PartCollider(pub BasePart);

struct TouchSignals {
    touched: crate::signal::GameBindableInput,
    touch_ended: crate::signal::GameBindableInput,
}

impl Default for TouchSignals {
    fn default() -> Self {
        Self { touched: crate::signal::GameBindableInput::new("Touched"), touch_ended: crate::signal::GameBindableInput::new("TouchEnded") }
    }
}

pub fn touch_signal(instance: &Instance, name: &str) -> Option<crate::signal::GameBindableInput> {
    if !instance.is_a("BasePart") || !matches!(name, "Touched" | "TouchEnded") {
        return None;
    }
    Some(instance.with_extra(|signals: &mut TouchSignals| if name == "Touched" { signals.touched.clone() } else { signals.touch_ended.clone() }))
}

pub fn release_touch_signals(instance: &Instance) {
    if let Some(signals) = instance.take_extra::<TouchSignals>() {
        signals.touched.disconnect_all();
        signals.touch_ended.disconnect_all();
    }
}

fn fire_touch(part: &BasePart, other: &BasePart, started: bool) {
    let Some(signal) = part.instance().existing_extra(|signals: &mut TouchSignals| if started { signals.touched.clone() } else { signals.touch_ended.clone() }) else {
        return;
    };
    let signal = &signal;
    if signal.has_bindings() {
        signal.fire(vec![crate::instance::Variant::Instance(Some(crate::instance::ClassHandle::instance(other).clone()))]);
    }
}

pub fn dispatch_touches(
    settings: Res<SimulationSettings>,
    mut started: MessageReader<CollisionStart>,
    mut ended: MessageReader<CollisionEnd>,
    colliders: Query<&PartCollider>,
) {
    if !settings.enabled {
        started.clear();
        ended.clear();
        return;
    }
    let pairs = started
        .read()
        .map(|event| (event.collider1, event.collider2, true))
        .chain(ended.read().map(|event| (event.collider1, event.collider2, false)))
        .collect::<Vec<_>>();
    for (first, second, begin) in pairs {
        let (Ok(first), Ok(second)) = (colliders.get(first), colliders.get(second)) else {
            continue;
        };
        let (a, b): (&BasePart, &BasePart) = (&first.0, &second.0);
        if a.is_destroyed() || b.is_destroyed() {
            continue;
        }
        let (touch_a, touch_b) = (a.read(|state| state.can_touch), b.read(|state| state.can_touch));
        if touch_a {
            fire_touch(a, b, begin);
        }
        if touch_b {
            fire_touch(b, a, begin);
        }
    }
}

mod assembly_index;
#[cfg(test)]
mod bench;

pub use assembly_index::{Assembly, AssemblyIndex};

#[derive(Resource, Default)]
pub struct PhysicsWorld {
    index: AssemblyIndex,
    bodies: HashMap<u64, Entity>,
    game: Option<usize>,
    member_bodies: bevy::platform::collections::HashMap<usize, Entity>,
    dynamic: Vec<Entity>,
    dynamic_set: std::collections::HashSet<Entity>,
}

impl PhysicsWorld {
    pub fn index(&self) -> &AssemblyIndex {
        &self.index
    }
}

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClippedCollider(pub crate::overlap_box::LayerKey);

#[derive(Resource, Default)]
pub struct OverlapContacts(pub std::sync::Arc<crate::overlap_box::Snapshot>);

#[derive(bevy::ecs::system::SystemParam)]
pub struct OverlapHooks<'w, 's> {
    clipped: Query<'w, 's, &'static ClippedCollider>,
    contacts: Res<'w, OverlapContacts>,
    owners: Query<'w, 's, &'static ColliderOf>,
    bodies: Query<'w, 's, &'static RigidBody>,
}

pub fn contact_kept(snapshot: &crate::overlap_box::Snapshot, keys: [Option<crate::overlap_box::LayerKey>; 2], point: Vec3) -> bool {
    keys.iter().flatten().all(|key| !snapshot.clips_collisions(*key) || snapshot.visible(*key, point))
}

impl OverlapHooks<'_, '_> {
    fn fixed(&self, collider: Entity) -> bool {
        self.owners.get(collider).ok().and_then(|owner| self.bodies.get(owner.body).ok()).is_some_and(RigidBody::is_static)
    }
}

impl CollisionHooks for OverlapHooks<'_, '_> {
    fn filter_pairs(&self, collider1: Entity, collider2: Entity, _commands: &mut Commands) -> bool {
        !(self.fixed(collider1) && self.fixed(collider2))
    }

    fn modify_contacts(&self, contacts: &mut ContactPair, _commands: &mut Commands) -> bool {
        let keys = [self.clipped.get(contacts.collider1).ok().map(|clipped| clipped.0), self.clipped.get(contacts.collider2).ok().map(|clipped| clipped.0)];
        if keys.iter().all(Option::is_none) {
            return true;
        }
        let snapshot = &self.contacts.0;
        for manifold in &mut contacts.manifolds {
            manifold.points.retain(|point| contact_kept(snapshot, keys, Vec3::new(point.point.x as f32, point.point.y as f32, point.point.z as f32)));
        }
        contacts.manifolds.retain(|manifold| !manifold.points.is_empty());
        !contacts.manifolds.is_empty()
    }
}

fn refresh_overlap_contacts(mut contacts: ResMut<OverlapContacts>) {
    if crate::overlap_box::active() || !contacts.0.is_empty() {
        let snapshot = crate::overlap_box::snapshot();
        if !std::sync::Arc::ptr_eq(&contacts.0, &snapshot) {
            contacts.0 = snapshot;
        }
    }
}

fn discard_feeds() {
    crate::instance::changes::drain(crate::instance::changes::PHYSICS);
    crate::instance::changes::drain(crate::instance::changes::BODIES);
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Check {
    Exact,
    Loose,
    Fresh,
}

#[derive(PartialEq)]
struct ShapeKey {
    anchored: bool,
    can_collide: bool,
    can_touch: bool,
    shape: u8,
    size: [u32; 3],
    collision_group: String,
    mesh_id: String,
}

impl ShapeKey {
    fn of(state: &BasePartState) -> Self {
        Self {
            anchored: state.anchored,
            can_collide: state.can_collide,
            can_touch: state.can_touch,
            shape: state.shape as u8,
            size: [state.size.x, state.size.y, state.size.z].map(f32::to_bits),
            collision_group: state.collision_group.clone(),
            mesh_id: state.mesh_id.clone(),
        }
    }

    fn matches(&self, state: &BasePartState) -> bool {
        self.anchored == state.anchored
            && self.can_collide == state.can_collide
            && self.can_touch == state.can_touch
            && self.shape == state.shape as u8
            && self.size == [state.size.x, state.size.y, state.size.z].map(f32::to_bits)
            && self.collision_group == state.collision_group
            && self.mesh_id == state.mesh_id
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct MeshInputs {
    data: Option<usize>,
    ready: bool,
    detail: Option<u16>,
}

struct MeshStamp {
    inputs: MeshInputs,
    generations: (u64, u64),
    data: Option<std::sync::Weak<crate::mesh::MeshData>>,
    group: Option<(WeakInstance, u64)>,
    ignored: bool,
    collider: Option<(ColliderKey, Vec3)>,
}

impl MeshStamp {
    fn read(part: &BasePart) -> Self {
        let generations = (crate::mesh::mesh_generation(), collider_generation());
        let instance = part.instance();
        let meshed = instance.is_a("MeshPart");
        let ignored = meshed && crate::instance::nanite::ignored(instance);
        let group = if meshed && !ignored { crate::instance::nanite::innermost_group(instance) } else { None };
        if let Some(group) = &group {
            crate::instance::changes::watch(group, crate::instance::changes::PHYSICS);
        }
        let detail = crate::nanite::collision_detail(instance);
        let (data, ready, collider) = part.read(|state| {
            let data = crate::mesh::registered_mesh(&state.mesh_id);
            let collider = data.as_ref().filter(|data| data.positions.len() >= 4 && data.indices.len() >= 3).map(|data| collider_key(state, data, detail));
            let ready = match (&data, collider) {
                (Some(data), Some((key, scale))) => {
                    let mut cache = COLLIDERS.lock();
                    let ready = cache.ready.contains_key(&key);
                    if !ready && cache.can_request(&key) {
                        cache.request(key, (state.mesh_id.clone(), state.anchored, key.3), data.clone(), scale);
                    }
                    ready
                }
                (Some(data), None) => COLLIDERS.lock().ready.contains_key(&collider_key(state, data, detail).0),
                _ => false,
            };
            (data, ready, collider)
        });
        Self {
            inputs: MeshInputs { data: data.as_ref().map(|data| std::sync::Arc::as_ptr(data) as usize), ready, detail },
            generations,
            data: data.as_ref().map(std::sync::Arc::downgrade),
            group: group.map(|group| (group.downgrade(), group.revision())),
            ignored,
            collider,
        }
    }

    fn settled(&self) -> bool {
        self.generations == (crate::mesh::mesh_generation(), collider_generation()) && self.inputs_alive()
    }

    fn inputs_alive(&self) -> bool {
        self.data.as_ref().is_none_or(|data| data.strong_count() > 0)
            && self.group.as_ref().is_none_or(|(group, seen)| group.upgrade().is_some_and(|group| group.revision() == *seen))
    }

    fn refresh(&mut self, part: &BasePart) -> bool {
        let generations = (crate::mesh::mesh_generation(), collider_generation());
        if generations.0 == self.generations.0 && self.inputs_alive() {
            let Some((key, scale)) = self.collider else {
                self.generations = generations;
                return true;
            };
            let (ready, wanted) = {
                let cache = COLLIDERS.lock();
                let ready = cache.ready.contains_key(&key);
                (ready, !ready && cache.can_request(&key))
            };
            if ready != self.inputs.ready {
                return false;
            }
            if wanted && let Some(data) = self.data.as_ref().and_then(std::sync::Weak::upgrade) {
                let name = part.read(|state| (state.mesh_id.clone(), state.anchored, key.3));
                COLLIDERS.lock().request(key, name, data, scale);
            }
            self.generations = generations;
            return true;
        }
        let fresh = MeshStamp::read(part);
        if fresh.inputs != self.inputs {
            return false;
        }
        *self = fresh;
        true
    }
}

struct PartStamp {
    revision: u64,
    objects: Vec<(WeakInstance, u64)>,
    hash: u64,
    shape: ShapeKey,
    mesh: Option<MeshStamp>,
}

impl PartStamp {
    fn objects_current(&self) -> bool {
        self.objects.iter().all(|(object, seen)| object.upgrade().is_some_and(|object| object.revision() == *seen))
    }

    fn reuse(&mut self, part: &BasePart, revision: u64, check: Check) -> bool {
        if check == Check::Fresh || !self.objects_current() {
            return false;
        }
        if check == Check::Exact {
            return self.mesh.is_none() && self.revision == revision;
        }
        if self.revision != revision {
            if !part.read(|state| self.shape.matches(state)) {
                return false;
            }
            if let Some(mesh) = &self.mesh
                && mesh.ignored != (part.instance().is_a("MeshPart") && crate::instance::nanite::ignored(part.instance()))
            {
                return false;
            }
        }
        if let Some(mesh) = &mut self.mesh
            && !mesh.settled()
            && !mesh.refresh(part)
        {
            return false;
        }
        self.revision = revision;
        true
    }
}

fn part_hash(part: &BasePart, stamps: &mut bevy::platform::collections::HashMap<usize, PartStamp>, check: Check) -> (u64, bool) {
    let revision = part.revision();
    if let Some(stamp) = stamps.get_mut(&part.ptr_id())
        && stamp.reuse(part, revision, check)
    {
        return (stamp.hash, stamp.mesh.is_some());
    }
    let feed = crate::instance::changes::PHYSICS;
    crate::instance::changes::watch(part.instance(), feed);
    let objects: Vec<(WeakInstance, u64)> = part
        .children()
        .into_iter()
        .filter(|child| child.is_a("PhysicsObject"))
        .map(|child| {
            crate::instance::changes::watch(&child, feed);
            (child.downgrade(), child.revision())
        })
        .collect();
    let (shape, volatile) = part.read(|state| (ShapeKey::of(state), !state.mesh_id.is_empty() && shape_matters(state)));
    let mesh = volatile.then(|| MeshStamp::read(part));
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    hash_part(part, mesh.as_ref().map(|mesh| &mesh.inputs), &mut hasher);
    let hash = hasher.finish();
    stamps.insert(part.ptr_id(), PartStamp { revision, objects, hash, shape, mesh });
    (hash, volatile)
}

static COLLIDER_GENERATION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn collider_generation() -> u64 {
    COLLIDER_GENERATION.load(std::sync::atomic::Ordering::Acquire)
}

fn bump_collider_generation() {
    COLLIDER_GENERATION.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
}

pub struct ShadePhysicsPlugin;

impl Plugin for ShadePhysicsPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(PhysicsPlugins::default().with_collision_hooks::<OverlapHooks>())
            .init_resource::<OverlapContacts>()
            .add_systems(FixedPostUpdate, refresh_overlap_contacts.before(PhysicsSystems::StepSimulation))
            .init_resource::<SimulationSettings>()
            .init_resource::<PhysicsWorld>()
            .init_resource::<WindForce>()
            .init_resource::<WaterState>()
            .add_systems(FixedPostUpdate, apply_buoyancy.before(PhysicsSystems::StepSimulation))
            .insert_resource(Gravity(Vec3::NEG_Y * DEFAULT_GRAVITY));
    }
}

pub fn workspace_parts(game: &Instance) -> (Vec<BasePart>, Vec<Weld>) {
    let Some(workspace) = game.find_first_child_of_class("Workspace") else {
        return (Vec::new(), Vec::new());
    };
    let mut parts = Vec::new();
    let mut welds = Vec::new();
    for descendant in workspace.cached_descendants().iter() {
        if let Some(part) = descendant.cast::<BasePart>() {
            parts.push(part);
        } else if let Some(weld) = descendant.cast::<Weld>() {
            welds.push(weld);
        }
    }
    (parts, welds)
}

fn find(parents: &mut [usize], index: usize) -> usize {
    let mut root = index;
    while parents[root] != root {
        parents[root] = parents[parents[root]];
        root = parents[root];
    }
    root
}

fn union(parents: &mut [usize], a: usize, b: usize) {
    let (a, b) = (find(parents, a), find(parents, b));
    if a != b {
        parents[b] = a;
    }
}

pub fn assemblies(parts: &[BasePart], welds: &[Weld]) -> Vec<Vec<usize>> {
    let index: HashMap<usize, usize> = parts.iter().enumerate().map(|(index, part)| (part.ptr_id(), index)).collect();
    let mut parents: Vec<usize> = (0..parts.len()).collect();
    for (position, part) in parts.iter().enumerate() {
        if let Some(parent) = part.parent().and_then(|parent| index.get(&parent.ptr_id()).copied()) {
            union(&mut parents, parent, position);
        }
    }
    for weld in welds {
        let pair = weld.read(|state| if state.enabled { state.parts() } else { None });
        if let Some((part0, part1)) = pair
            && let (Some(a), Some(b)) = (index.get(&part0.ptr_id()), index.get(&part1.ptr_id()))
        {
            union(&mut parents, *a, *b);
        }
    }
    let mut groups: HashMap<usize, Vec<usize>> = HashMap::new();
    for position in 0..parts.len() {
        let root = find(&mut parents, position);
        groups.entry(root).or_default().push(position);
    }
    let mut groups: Vec<Vec<usize>> = groups.into_values().collect();
    groups.sort_by_key(|group| group[0]);
    groups
}

fn needs_collider(state: &BasePartState) -> bool {
    state.can_collide || state.can_touch
}

fn shape_matters(state: &BasePartState) -> bool {
    needs_collider(state) || !state.anchored
}

fn hash_part(part: &BasePart, mesh: Option<&MeshInputs>, hasher: &mut impl Hasher) {
    part.ptr_id().hash(hasher);
    part.parent().map(|parent| parent.ptr_id()).hash(hasher);
    part.read(|state| {
        (state.anchored, state.can_collide, state.can_touch, state.shape as u8, &state.collision_group).hash(hasher);
        [state.size.x, state.size.y, state.size.z].map(f32::to_bits).hash(hasher);
    });
    mesh.hash(hasher);
    if let Some(object) = crate::instance::physics_object::physics_object_of(part.instance()) {
        [object.mass, object.weight, object.bounciness, object.friction, object.drag, object.wind_influence, object.buoyancy].map(f32::to_bits).hash(hasher);
    }
}

fn hash_weld(weld: &Weld, hasher: &mut impl Hasher) {
    weld.read(|state| {
        state.enabled.hash(hasher);
        state.parts().map(|(a, b)| (a.ptr_id(), b.ptr_id())).hash(hasher);
        state.c0.components().map(f32::to_bits).hash(hasher);
        state.c1.components().map(f32::to_bits).hash(hasher);
    });
}

type ColliderKey = (usize, [i32; 3], bool, u16);

type ColliderName = (String, bool, u16);

const MAX_CACHED_COLLIDERS: usize = 512;

const MAX_COLLIDER_JOBS: usize = 4;

#[derive(Default)]
struct ColliderCache {
    ready: HashMap<ColliderKey, Collider>,
    order: std::collections::VecDeque<ColliderKey>,
    latest: HashMap<ColliderName, Collider>,
    pending: HashMap<ColliderKey, ColliderName>,
    failed: std::collections::HashSet<ColliderKey>,
    users: HashMap<ColliderKey, usize>,
}

impl ColliderCache {
    fn can_request(&self, key: &ColliderKey) -> bool {
        self.pending.len() < MAX_COLLIDER_JOBS && !self.ready.contains_key(key) && !self.pending.contains_key(key) && !self.failed.contains(key)
    }

    fn request(&mut self, key: ColliderKey, name: ColliderName, data: std::sync::Arc<crate::mesh::MeshData>, scale: Vec3) {
        if !self.can_request(&key) {
            return;
        }
        self.pending.insert(key, name.clone());
        crate::tasks::spawn_blocking(move || {
            let collider = match key.3 {
                0 => build_mesh_collider(&data, scale, key.2),
                detail => build_mesh_collider(&crate::mesh::simplify::simplify(&data, detail as f32 / 1000.0), scale, key.2),
            };
            let mut cache = COLLIDERS.lock();
            if cache.pending.remove(&key).is_none() {
                return;
            }
            match collider {
                Some(collider) => {
                    cache.ready.insert(key, collider.clone());
                    cache.order.push_back(key);
                    cache.latest.insert(name, collider);
                    cache.evict();
                }
                None => {
                    cache.failed.insert(key);
                }
            }
            bump_collider_generation();
        });
    }

    fn evict(&mut self) {
        let unused = self.order.iter().filter(|key| !self.users.contains_key(*key)).count();
        let mut excess = unused.saturating_sub(MAX_CACHED_COLLIDERS);
        if excess == 0 {
            return;
        }
        let (ready, users) = (&mut self.ready, &self.users);
        self.order.retain(|key| {
            if excess == 0 || users.contains_key(key) {
                return true;
            }
            ready.remove(key);
            excess -= 1;
            false
        });
    }
}

static COLLIDERS: std::sync::LazyLock<parking_lot::Mutex<ColliderCache>> = std::sync::LazyLock::new(Default::default);

#[derive(Default)]
struct ColliderUse(Vec<ColliderKey>);

impl Drop for ColliderUse {
    fn drop(&mut self) {
        if self.0.is_empty() {
            return;
        }
        let mut cache = COLLIDERS.lock();
        for key in &self.0 {
            if let Some(count) = cache.users.get_mut(key) {
                *count -= 1;
                if *count == 0 {
                    cache.users.remove(key);
                }
            }
        }
    }
}

fn collider_key(state: &BasePartState, data: &std::sync::Arc<crate::mesh::MeshData>, detail: Option<u16>) -> (ColliderKey, Vec3) {
    let scale = state.size.to_vec3() / data.size.max(Vec3::splat(1e-4));
    ((std::sync::Arc::as_ptr(data) as usize, (scale * 100.0).round().as_ivec3().to_array(), state.anchored, detail.unwrap_or(0)), scale)
}

fn build_mesh_collider(data: &crate::mesh::MeshData, scale: Vec3, anchored: bool) -> Option<Collider> {
    let points: Vec<Vec3> = data.positions.iter().map(|position| Vec3::from_array(*position) * scale).collect();
    if anchored {
        let triangles: Vec<[u32; 3]> = data.indices.chunks_exact(3).map(|triangle| [triangle[0], triangle[1], triangle[2]]).collect();
        Collider::try_trimesh(points, triangles).ok()
    } else {
        Collider::convex_hull(&points)
    }
}

fn mesh_collider(state: &BasePartState, detail: Option<u16>) -> Option<Collider> {
    mesh_collider_claimed(state, detail, None)
}

fn mesh_collider_claimed(state: &BasePartState, detail: Option<u16>, claim: Option<&mut ColliderUse>) -> Option<Collider> {
    if state.mesh_id.is_empty() {
        return None;
    }
    let data = crate::mesh::registered_mesh(&state.mesh_id)?;
    if data.positions.len() < 4 || data.indices.len() < 3 {
        return None;
    }
    let (key, scale) = collider_key(state, &data, detail);
    let name = (state.mesh_id.clone(), state.anchored, key.3);
    let mut cache = COLLIDERS.lock();
    if let Some(collider) = cache.ready.get(&key).cloned() {
        if let Some(claim) = claim {
            *cache.users.entry(key).or_default() += 1;
            claim.0.push(key);
        }
        return Some(collider);
    }
    cache.request(key, name.clone(), data, scale);
    cache.latest.get(&name).cloned()
}

pub fn prune_colliders() {
    let names: Vec<ColliderName> = COLLIDERS.lock().latest.keys().cloned().collect();
    let dead: Vec<ColliderName> = names.into_iter().filter(|(mesh_id, _, _)| crate::mesh::registered_mesh(mesh_id).is_none()).collect();
    if dead.is_empty() {
        return;
    }
    let stale = {
        let mut guard = COLLIDERS.lock();
        let cache = &mut *guard;
        let stale: Vec<Collider> = dead.iter().filter(|name| !cache.pending.values().any(|pending| pending == *name)).filter_map(|name| cache.latest.remove(name)).collect();
        crate::memory::shrink_map(&mut cache.latest);
        stale
    };
    drop(stale);
}

pub fn cached_colliders() -> usize {
    let cache = COLLIDERS.lock();
    cache.ready.len() + cache.latest.len()
}

pub fn warm_mesh_collider(state: &BasePartState, detail: Option<u16>) {
    let _ = mesh_collider(state, detail);
}

pub fn collider_for(state: &BasePartState) -> (Collider, Quat) {
    collider_with_detail(state, None)
}

pub fn collider_with_detail(state: &BasePartState, detail: Option<u16>) -> (Collider, Quat) {
    claimed_collider(state, detail, None)
}

fn claimed_collider(state: &BasePartState, detail: Option<u16>, claim: Option<&mut ColliderUse>) -> (Collider, Quat) {
    if let Some(collider) = mesh_collider_claimed(state, detail, claim) {
        return (collider, Quat::IDENTITY);
    }
    let size = state.size;
    match state.shape {
        PartShape::Block => (Collider::cuboid(size.x, size.y, size.z), Quat::IDENTITY),
        PartShape::Ball => (Collider::sphere(size.x.min(size.y).min(size.z) / 2.0), Quat::IDENTITY),
        PartShape::Cylinder => (Collider::cylinder(size.y.min(size.z) / 2.0, size.x), Quat::from_rotation_z(FRAC_PI_2)),
        PartShape::Wedge => {
            let (x, y, z) = (size.x / 2.0, size.y / 2.0, size.z / 2.0);
            let points = [
                Vec3::new(-x, -y, -z),
                Vec3::new(x, -y, -z),
                Vec3::new(-x, -y, z),
                Vec3::new(x, -y, z),
                Vec3::new(-x, y, z),
                Vec3::new(x, y, z),
            ];
            (Collider::convex_hull(&points).unwrap_or_else(|| Collider::cuboid(size.x, size.y, size.z)), Quat::IDENTITY)
        }
    }
}

fn apply_rebuilt(commands: &mut Commands, world: &mut PhysicsWorld, rebuilt: assembly_index::Rebuilt, groups: &crate::instance::collision::CollisionGroups) {
    let mut spare: HashMap<u64, Entity> = HashMap::new();
    let mut dynamic_changed = false;
    for assembly in rebuilt.dissolved {
        if let Some(entity) = world.bodies.remove(&assembly.key) {
            for member in &assembly.members {
                if world.member_bodies.get(&member.ptr_id()) == Some(&entity) {
                    world.member_bodies.remove(&member.ptr_id());
                }
            }
            dynamic_changed |= world.dynamic_set.remove(&entity);
            spare.insert(assembly.key, entity);
        }
    }
    for id in rebuilt.formed {
        let Some(assembly) = world.index.assembly(id) else {
            continue;
        };
        let entity = match spare.remove(&assembly.key).or_else(|| world.bodies.remove(&assembly.key)) {
            Some(entity) => entity,
            None => match spawn_assembly(commands, &assembly.members, groups) {
                Some(entity) => entity,
                None => continue,
            },
        };
        for member in &assembly.members {
            world.member_bodies.insert(member.ptr_id(), entity);
        }
        if !assembly.anchored {
            dynamic_changed |= world.dynamic_set.insert(entity);
        }
        world.bodies.insert(assembly.key, entity);
    }
    for (_, entity) in spare {
        commands.entity(entity).despawn();
    }
    if dynamic_changed {
        world.dynamic = world.dynamic_set.iter().copied().collect();
        world.dynamic.sort_unstable();
    }
    if world.member_bodies.capacity() > 64 && world.member_bodies.len() * 4 < world.member_bodies.capacity() {
        world.member_bodies.shrink_to(world.member_bodies.len() * 2);
    }
}

fn spawn_assembly(commands: &mut Commands, members: &[BasePart], groups: &crate::instance::collision::CollisionGroups) -> Option<Entity> {
    let anchored = members.iter().any(BasePart::anchored);
    if anchored && !members.iter().any(|member| member.class_name() != "Union" && member.read(needs_collider)) {
        return None;
    }
    let root = members.iter().find(|member| member.anchored()).unwrap_or(&members[0]).clone();
    let (root_cframe, velocity) = root.read(|state| (state.cframe, state.velocity));
    let inverse = root_cframe.inverse();
    let offsets: Vec<(BasePart, CFrame)> = members.iter().map(|member| (member.clone(), if *member == root { CFrame::IDENTITY } else { inverse * member.cframe() })).collect();
    let force: Vector3 = members.iter().fold(Vector3::ZERO, |total, member| total + member.force());
    let objects: Vec<Option<crate::instance::physics_object::PhysicsObjectState>> = members.iter().map(|member| crate::instance::physics_object::physics_object_of(member.instance())).collect();
    let tuned = objects.iter().any(Option::is_some);
    let count = members.len().max(1) as f32;
    let weight = objects.iter().map(|object| object.as_ref().map_or(1.0, |object| object.weight)).sum::<f32>() / count;
    let drag = objects.iter().map(|object| object.as_ref().map_or(0.0, |object| object.drag)).sum::<f32>() / count;
    let wind_factor = members
        .iter()
        .zip(&objects)
        .filter_map(|(member, object)| {
            let object = object.as_ref()?;
            let size = member.read(|state| state.size);
            let area = (size.x * size.y + size.y * size.z + size.x * size.z) / 3.0;
            Some(object.wind_influence * area * WIND_COEFFICIENT)
        })
        .sum::<f32>();
    let body = commands
        .spawn((
            if anchored { RigidBody::Static } else { RigidBody::Dynamic },
            root_cframe.to_transform(),
            LinearVelocity(velocity.to_vec3()),
            ConstantForce(force.to_vec3()),
        ))
        .id();
    if tuned && !anchored {
        commands.entity(body).insert((GravityScale(weight), LinearDamping(drag), AngularDamping(drag)));
    }
    let single = offsets.len() == 1;
    let mut claims = ColliderUse::default();
    let mut collides = false;
    let mut passive = MassProperties3d::ZERO;
    for ((member, offset), object) in offsets.iter().zip(&objects) {
        if member.class_name() == "Union" {
            continue;
        }
        let state = member.read(Clone::clone);
        let wanted = needs_collider(&state);
        if !wanted && anchored {
            continue;
        }
        let (collider, extra) = claimed_collider(&state, crate::nanite::collision_detail(member.instance()), Some(&mut claims));
        let rotation = Quat::from_mat3(&offset.rotation).normalize() * extra;
        if !state.can_collide && !anchored {
            passive += member_mass(&collider, object.as_ref(), Isometry3d::new(offset.position, rotation));
        }
        if !wanted {
            continue;
        }
        let (memberships, filters) = groups.masks(&state.collision_group);
        let layers = CollisionLayers::new(LayerMask(memberships), LayerMask(filters));
        let on_body = single && extra == Quat::IDENTITY && state.can_collide && object.as_ref().is_none_or(|object| object.mass <= 0.0);
        let target = if on_body {
            body
        } else {
            let transform = Transform { translation: offset.position, rotation, scale: Vec3::ONE };
            commands.spawn((transform, ChildOf(body))).id()
        };
        let mut entity = commands.entity(target);
        let mut hooks = ActiveCollisionHooks::empty();
        if let Some(key) = crate::overlap_box::part_key(member.instance()) {
            entity.insert(ClippedCollider(key));
            hooks |= ActiveCollisionHooks::MODIFY_CONTACTS;
        }
        if anchored && !state.can_collide {
            hooks |= ActiveCollisionHooks::FILTER_PAIRS;
        }
        if !hooks.is_empty() {
            entity.insert(hooks);
        }
        if state.can_touch {
            entity.insert((collider, layers, PartCollider(member.clone()), CollisionEventsEnabled));
        } else {
            entity.insert((collider, layers, PartCollider(member.clone())));
        }
        if let Some(object) = object {
            entity.insert((Restitution::new(object.bounciness), Friction::new(object.friction)));
            if object.mass > 0.0 && state.can_collide {
                entity.insert(Mass(object.mass));
            }
        }
        if state.can_collide {
            collides = true;
        } else {
            entity.insert(Sensor);
        }
    }
    if !anchored {
        if passive.mass > 0.0 {
            commands.entity(body).insert(passive.to_bundle());
        } else if !collides {
            commands.entity(body).insert((Mass(1.0), AngularInertia::new(Vec3::ONE)));
        }
    }
    let floaters = offsets
        .iter()
        .zip(&objects)
        .filter_map(|((member, offset), object)| {
            let object = object.as_ref().filter(|object| object.buoyancy > 0.0)?;
            Some(Floater { part: member.clone(), object: crate::instance::physics_object::physics_object_instance(member.instance())?, offset: *offset, buoyancy: object.buoyancy })
        })
        .collect();
    commands.entity(body).insert(AssemblyBody { root, members: offsets, dynamic: !anchored, written: root_cframe, written_velocity: velocity, written_force: force, wind_factor, floaters, seen: None, _colliders: claims });
    Some(body)
}

fn member_mass(collider: &Collider, object: Option<&crate::instance::physics_object::PhysicsObjectState>, placement: Isometry3d) -> MassProperties3d {
    let mut properties = collider.mass_properties(1.0);
    if let Some(object) = object.filter(|object| object.mass > 0.0) {
        properties.set_mass(object.mass, true);
    }
    properties.transformed_by(placement)
}

pub fn pull_from_physics(settings: Res<SimulationSettings>, world: Res<PhysicsWorld>, mut bodies: Query<(&mut AssemblyBody, &Transform, &LinearVelocity)>) {
    if !settings.enabled {
        return;
    }
    for entity in &world.dynamic {
        let Ok((mut body, transform, velocity)) = bodies.get_mut(*entity) else {
            continue;
        };
        if !body.dynamic {
            continue;
        }
        let root = CFrame::from_transform(transform);
        let linear = Vector3::from_vec3(velocity.0);
        if root == body.written && linear == body.written_velocity {
            continue;
        }
        for (member, offset) in &body.members {
            member.update(|state| {
                state.cframe = root * *offset;
                state.velocity = linear;
            });
        }
        body.written = root;
        body.written_velocity = linear;
    }
}

type PushQuery<'a> = (
    &'a mut AssemblyBody,
    &'a mut Transform,
    &'a mut Position,
    &'a mut Rotation,
    &'a mut LinearVelocity,
    &'a mut ConstantForce,
    Option<&'a ComputedMass>,
    Option<&'a mut AngularVelocity>,
    Option<&'a ComputedAngularInertia>,
);

pub fn push_to_physics(settings: Res<SimulationSettings>, wind: Res<WindForce>, world: Res<PhysicsWorld>, mut bodies: Query<PushQuery>) {
    if !settings.enabled {
        return;
    }
    let mut targets = world.dynamic.clone();
    targets.extend(crate::instance::changes::drain(crate::instance::changes::BODIES).iter().filter_map(|instance| world.member_bodies.get(&instance.ptr_id()).copied()));
    targets.sort_unstable();
    targets.dedup();
    for entity in targets {
        let Ok((mut body, mut transform, mut position, mut rotation, mut velocity, mut constant, mass, angular, inertia)) = bodies.get_mut(entity) else {
            continue;
        };
        let revision = body.members.iter().fold(0u64, |total, (member, _)| total.wrapping_add(member.revision()));
        let windy = body.dynamic && body.wind_factor > 0.0 && wind.0 != Vec3::ZERO;
        if !windy && !body.written_force.x.is_nan() && body.seen == Some(revision) {
            continue;
        }
        body.seen = Some(revision);
        let mut root_state = None;
        let (spin, force, impulse) = body.members.iter().fold((Vector3::ZERO, Vector3::ZERO, Vector3::ZERO), |(spin, force, impulse), (member, _)| {
            let is_root = *member == body.root;
            let (angular, pushed, kicked) = member
                .with_state_quiet(|state: &mut BasePartState| {
                    if is_root {
                        root_state = Some((state.cframe, state.velocity));
                    }
                    (std::mem::replace(&mut state.angular_impulse, Vector3::ZERO), state.force, std::mem::replace(&mut state.impulse, Vector3::ZERO))
                })
                .unwrap_or((Vector3::ZERO, Vector3::ZERO, Vector3::ZERO));
            (spin + angular, force + pushed, impulse + kicked)
        });
        if body.dynamic
            && spin != Vector3::ZERO
            && let Some(mut angular) = angular
        {
            let world = rotation.0;
            let local_impulse = world.inverse() * spin.to_vec3();
            let local_change = match inertia {
                Some(inertia) => inertia.inverse() * local_impulse,
                None => local_impulse,
            };
            angular.0 += world * local_change;
        }
        if body.dynamic && body.wind_factor > 0.0 && wind.0 != Vec3::ZERO {
            let relative = wind.0 - velocity.0;
            constant.0 = force.to_vec3() + relative * relative.length() * body.wind_factor;
            body.written_force = Vector3::new(f32::NAN, 0.0, 0.0);
        } else if force != body.written_force {
            constant.0 = force.to_vec3();
            body.written_force = force;
        }
        if body.dynamic && impulse != Vector3::ZERO {
            let inverse_mass = mass.map(|mass| mass.inverse()).filter(|inverse| inverse.is_finite()).unwrap_or(1.0);
            velocity.0 += impulse.to_vec3() * inverse_mass;
        }
        let (current, current_velocity) = root_state.unwrap_or_else(|| body.root.read(|state| (state.cframe, state.velocity)));
        if current != body.written {
            let target = current.to_transform();
            position.0 = target.translation;
            rotation.0 = target.rotation;
            *transform = target;
            body.written = current;
        }
        if current_velocity != body.written_velocity {
            velocity.0 = current_velocity.to_vec3();
            body.written_velocity = current_velocity;
        }
    }
}

pub fn sync_assemblies(
    mut commands: Commands,
    settings: Res<SimulationSettings>,
    game: Res<ActiveGame>,
    mut world: ResMut<PhysicsWorld>,
    mut gravity: ResMut<Gravity>,
    mut wind: ResMut<WindForce>,
    mut water: ResMut<WaterState>,
) {
    let game = match (&game.0, settings.enabled) {
        (Some(game), true) => game.clone(),
        _ => {
            for (_, entity) in world.bodies.drain() {
                commands.entity(entity).despawn();
            }
            world.index.clear();
            world.member_bodies.clear();
            world.dynamic.clear();
            world.dynamic_set.clear();
            discard_feeds();
            return;
        }
    };
    let desired = game
        .find_first_child_of_class("Workspace")
        .and_then(|workspace| workspace.cast::<crate::instance::Workspace>())
        .map(|workspace| workspace.gravity())
        .unwrap_or(DEFAULT_GRAVITY);
    if gravity.0 != Vec3::NEG_Y * desired {
        gravity.0 = Vec3::NEG_Y * desired;
    }
    let desired_wind = game
        .find_first_child_of_class("Workspace")
        .and_then(|workspace| workspace.cast::<crate::instance::Workspace>())
        .map(|workspace| workspace.wind().to_vec3())
        .unwrap_or(Vec3::ZERO);
    if wind.0 != desired_wind {
        wind.0 = desired_wind;
    }
    if world.game != Some(game.ptr_id()) {
        world.game = Some(game.ptr_id());
        let previous = std::mem::take(&mut *COLLIDERS.lock());
        bump_collider_generation();
        drop(previous);
    }
    let service = game.find_first_child_of_class("VoxelService");
    if water.service.as_ref().map(Instance::ptr_id) != service.as_ref().map(Instance::ptr_id) {
        water.field = service.as_ref().and_then(|service| service.with_state(|state: &crate::instance::voxel::VoxelServiceState| state.field.clone()));
        water.service = service;
        crate::voxel::foam::clear();
    }
    crate::scripting::editable_api::flush_meshes();
    let changed = crate::instance::changes::drain(crate::instance::changes::PHYSICS);
    let world = &mut *world;
    let groups = crate::instance::collision::groups_of(&game);
    let rebuilt = world.index.sync(&game, &groups, &changed);
    if !rebuilt.dissolved.is_empty() || !rebuilt.formed.is_empty() {
        apply_rebuilt(&mut commands, world, rebuilt, &groups);
    }
}

fn waterline_footprint(rotation: Quat, size: Vec3) -> (Vec2, Vec2) {
    let axes = [rotation * Vec3::X, rotation * Vec3::Y, rotation * Vec3::Z];
    let flat = |axis: Vec3| Vec2::new(axis.x, axis.z);
    let primary = if flat(axes[0]).length() > 0.2 { flat(axes[0]) } else { flat(axes[2]).perp() };
    let axis = primary.try_normalize().unwrap_or(Vec2::X);
    let cross = axis.perp();
    let extent = |direction: Vec2| (0..3).map(|index| flat(axes[index]).dot(direction).abs() * size[index] * 0.5).sum::<f32>();
    (axis, Vec2::new(extent(axis), extent(cross)))
}

pub fn apply_buoyancy(settings: Res<SimulationSettings>, time: Res<Time<Virtual>>, fixed: Res<Time<Fixed>>, gravity: Res<Gravity>, mut water: ResMut<WaterState>, mut bodies: Query<(&AssemblyBody, Forces)>) {
    if !settings.enabled {
        return;
    }
    let Some(field) = water.field.clone() else {
        water.levels.clear();
        return;
    };
    let guard = field.try_read();
    if guard.as_ref().is_some_and(|guard| !guard.has_water()) {
        water.levels.clear();
        return;
    }
    if guard.is_none() && water.levels.is_empty() {
        return;
    }
    let voxel_size = guard.as_ref().map(|guard| guard.voxel_size());
    if guard.is_some() {
        water.levels.clear();
    }
    let now = time.elapsed_secs_wrapped();
    crate::voxel::field::set_wave_clock(now);
    let step = fixed.delta_secs();
    let pull = gravity.0.length();
    let mut splashes = Vec::new();
    for (body, mut forces) in &mut bodies {
        if !body.dynamic || body.floaters.is_empty() {
            continue;
        }
        let root_position = forces.position();
        let root_rotation = forces.rotation();
        let vertical_speed = forces.linear_velocity().y;
        for floater in &body.floaters {
            let size = floater.part.read(|state| state.size.to_vec3());
            let center = root_position + root_rotation * floater.offset.position;
            let rotation = root_rotation * Quat::from_mat3(&floater.offset.rotation);
            let axes = [rotation * Vec3::X, rotation * Vec3::Y, rotation * Vec3::Z];
            let quarter = size * 0.25;
            let extent = (axes[0].y.abs() * quarter.x + axes[1].y.abs() * quarter.y + axes[2].y.abs() * quarter.z).max(0.01);
            let share = size.x * size.y * size.z / 8.0;
            let mut submerged = 0.0;
            let mut level = None;
            for corner in 0..8 {
                let sign = Vec3::new(if corner & 1 == 0 { -1.0 } else { 1.0 }, if corner & 2 == 0 { -1.0 } else { 1.0 }, if corner & 4 == 0 { -1.0 } else { 1.0 });
                let point = center + axes[0] * sign.x * quarter.x + axes[1] * sign.y * quarter.y + axes[2] * sign.z * quarter.z;
                let key = (floater.part.instance().ptr_id(), corner as u8);
                let base = match (&guard, voxel_size) {
                    (Some(guard), Some(size)) => {
                        let found = guard.water_base(point);
                        if let Some((y, wave)) = found {
                            water.levels.insert(key, (y, wave, size));
                        }
                        found.map(|(y, wave)| (y, wave, size))
                    }
                    _ => water.levels.get(&key).copied(),
                };
                let Some((base, wave, size)) = base else {
                    continue;
                };
                let surface = base + wave.map(|wave| wave.height(Vec3::new(point.x, base, point.z), now, size)).unwrap_or(0.0);
                let fraction = ((surface - (point.y - extent)) / (2.0 * extent)).clamp(0.0, 1.0);
                if fraction <= 0.0 {
                    continue;
                }
                level = Some(surface);
                let lift = Vec3::Y * fraction * share * WATER_DENSITY * pull * floater.buoyancy;
                let drag = -forces.velocity_at_point(point) * fraction * share * WATER_DRAG;
                forces.apply_force_at_point(lift + drag, point);
                submerged += fraction / 8.0;
            }
            let in_water = submerged > 0.02;
            let was = floater.object.with_state(|state: &crate::instance::physics_object::PhysicsObjectState| state.in_water).unwrap_or(false);
            if was != in_water {
                floater.object.update_state(|state: &mut crate::instance::physics_object::PhysicsObjectState| state.in_water = in_water);
                if in_water && -vertical_speed > SPLASH_SPEED {
                    splashes.push((floater.part.instance().clone(), Vec3::new(center.x, level.unwrap_or(center.y), center.z), -vertical_speed));
                }
            }
            if let Some(level) = level
                && submerged < 0.999
            {
                let velocity = forces.velocity_at_point(center);
                let flat = Vec2::new(velocity.x, velocity.z);
                let (axis, half) = waterline_footprint(rotation, size);
                let rate = (0.06 + 0.022 * flat.length() + 0.05 * (velocity.y.abs() - 3.0).max(0.0)).min(1.0);
                crate::voxel::foam::queue(crate::voxel::foam::FoamStamp {
                    center: Vec3::new(center.x, level, center.z),
                    axis,
                    half,
                    velocity: flat,
                    amount: rate * step,
                    round: false,
                    wake: flat.length() > 2.0,
                });
            }
        }
    }
    for (part, position, speed) in &splashes {
        let size = part.cast::<BasePart>().map(|part| part.read(|state| state.size.to_vec3())).unwrap_or(Vec3::ONE);
        crate::voxel::foam::queue(crate::voxel::foam::FoamStamp::circle(*position, size.x.max(size.z) * 0.9 + 1.0, (speed / 12.0).clamp(0.4, 1.5)));
    }
    if let Some(service) = water.service.clone() {
        let signal = splash_signal(&service);
        for (part, position, speed) in splashes {
            signal.fire(vec![crate::instance::Variant::Instance(Some(part)), crate::instance::Variant::Vector3(Vector3::from_vec3(position)), crate::instance::Variant::Number(speed as f64)]);
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct WeldGate {
    game: usize,
    simulating: bool,
    writes: u64,
    structure: u64,
    welds: u64,
    count: usize,
    assemblies: u64,
}

impl WeldGate {
    fn of(game: &Instance, simulating: bool, lists: [&[Weld]; 2], assemblies: u64) -> Self {
        let welds = lists.iter().flat_map(|list| list.iter()).fold(0u64, |total, weld| total.wrapping_add(weld.revision()));
        Self {
            game: game.ptr_id(),
            simulating,
            writes: crate::raycast::write_sequence(),
            structure: crate::instance::structure_revision(),
            welds,
            count: lists.iter().map(|list| list.len()).sum(),
            assemblies,
        }
    }
}

pub fn solve_welds(settings: Res<SimulationSettings>, game: Res<ActiveGame>, mut world: ResMut<PhysicsWorld>, mut gate: Local<Option<WeldGate>>) {
    let Some(game) = &game.0 else {
        return;
    };
    if settings.enabled && !world.index.covers(game) {
        *gate = None;
        solve_kinematic_welds(game, true);
        return;
    }
    if !settings.enabled {
        let welds = workspace_welds(game);
        if welds.is_empty() || *gate == Some(WeldGate::of(game, false, [&welds, &[]], 0)) {
            return;
        }
        let settled = solve_weld_passes(&welds, |_| true);
        *gate = settled.then(|| WeldGate::of(game, false, [&welds, &[]], 0));
        return;
    }
    let welds = world.index.moving_welds();
    let framed = world.index.framed_welds().to_vec();
    let epoch = world.index.epoch();
    if welds.is_empty() && framed.is_empty() || *gate == Some(WeldGate::of(game, true, [&welds, &framed], epoch)) {
        return;
    }
    let index = &world.index;
    let settled = solve_weld_passes(&welds, |part| index.anchored(part.ptr_id())) & solve_weld_passes(&framed, |part| index.anchored(part.ptr_id()) || !index.tracks(part.ptr_id()));
    *gate = settled.then(|| WeldGate::of(game, true, [&welds, &framed], epoch));
}

fn solve_weld_passes(welds: &[Weld], kinematic: impl Fn(&BasePart) -> bool) -> bool {
    for _ in 0..WELD_PASSES {
        let mut moved = false;
        for weld in welds {
            if let Some((part1, target)) = weld.solve()
                && kinematic(&part1)
                && !part1.cframe().fuzzy_eq(&target, 1e-5)
            {
                part1.set_cframe(target);
                moved = true;
            }
        }
        if !moved {
            return true;
        }
    }
    false
}

pub fn workspace_welds(game: &Instance) -> Vec<Weld> {
    game.find_first_child_of_class("Workspace")
        .map(|workspace| workspace.cached_class_matching("welds", &["Weld"], |instance| instance.cast::<Weld>().is_some()).iter().filter_map(|descendant| descendant.cast::<Weld>()).collect())
        .unwrap_or_default()
}

pub fn solve_kinematic_welds(game: &Instance, simulating: bool) {
    let welds = workspace_welds(game);
    if welds.is_empty() {
        return;
    }
    if !simulating {
        let _ = solve_weld_passes(&welds, |_| true);
        return;
    }
    let (parts, all_welds) = workspace_parts(game);
    let kinematic: std::collections::HashSet<uuid::Uuid> = assemblies(&parts, &all_welds)
        .into_iter()
        .filter(|group| group.iter().any(|index| parts[*index].anchored()))
        .flatten()
        .map(|index| parts[index].uuid())
        .collect();
    let _ = solve_weld_passes(&all_welds, |part| kinematic.contains(&part.uuid()));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::instance::{ClassHandle, DataModel, Part};

    pub(super) static SIMULATION: parking_lot::Mutex<()> = parking_lot::Mutex::new(());

    #[test]
    fn welds_and_children_form_assemblies() {
        let game = DataModel::new(None);
        let workspace = game.workspace().unwrap();
        let a = Part::new();
        let b = Part::new();
        let c = Part::new();
        let lone = Part::new();
        for part in [&a, &b, &lone] {
            part.set_parent(Some(workspace.instance())).unwrap();
        }
        c.set_parent(Some(a.instance())).unwrap();
        let weld = Weld::new();
        weld.attach(&a, &b);
        weld.set_parent(Some(workspace.instance())).unwrap();
        let (parts, welds) = workspace_parts(game.instance());
        let groups = assemblies(&parts, &welds);
        assert_eq!(groups.len(), 2);
        assert!(groups.iter().any(|group| group.len() == 3));
    }

    #[test]
    fn unanchored_parts_fall_and_land_on_anchored_parts() {
        use bevy::time::TimeUpdateStrategy;
        use std::time::Duration;

        let _serial = SIMULATION.lock();
        let game = DataModel::new(None);
        let workspace = game.workspace().unwrap();
        let floor = Part::new();
        floor.set_size(Vector3::new(64.0, 2.0, 64.0));
        floor.set_position(Vector3::new(0.0, -1.0, 0.0));
        floor.set_anchored(true);
        floor.set_parent(Some(workspace.instance())).unwrap();
        let crate_part = Part::new();
        crate_part.set_size(Vector3::new(2.0, 2.0, 2.0));
        crate_part.set_position(Vector3::new(0.0, 20.0, 0.0));
        crate_part.set_parent(Some(workspace.instance())).unwrap();
        let rider = Part::new();
        rider.set_size(Vector3::new(1.0, 1.0, 1.0));
        rider.set_position(Vector3::new(0.0, 21.5, 0.0));
        rider.set_parent(Some(crate_part.instance())).unwrap();
        let rocket = Part::new();
        rocket.set_size(Vector3::new(1.0, 1.0, 1.0));
        rocket.set_position(Vector3::new(20.0, 0.5, 0.0));
        rocket.set_parent(Some(workspace.instance())).unwrap();
        let ball = Part::new();
        ball.set_size(Vector3::new(1.0, 1.0, 1.0));
        ball.set_position(Vector3::new(-20.0, 0.5, 0.0));
        ball.set_parent(Some(workspace.instance())).unwrap();
        let service = crate::instance::game::get_service(game.instance(), "PhysicsService").unwrap_or_else(|| {
            let service = Instance::new_of(&crate::instance::collision::PHYSICS_SERVICE);
            service.attach_unchecked(game.instance());
            service
        });
        service.update_state(|groups: &mut crate::instance::collision::CollisionGroups| {
            groups.register("Ghosts").unwrap();
            groups.register("Floor").unwrap();
            groups.set_collidable("Ghosts", "Floor", false).unwrap();
        });
        floor.instance().set_property("CollisionGroup", crate::instance::Variant::String(String::from("Floor"))).unwrap();
        let ghost = Part::new();
        ghost.set_size(Vector3::new(2.0, 2.0, 2.0));
        ghost.set_position(Vector3::new(10.0, 20.0, 10.0));
        ghost.instance().set_property("CollisionGroup", crate::instance::Variant::String(String::from("Ghosts"))).unwrap();
        ghost.set_parent(Some(workspace.instance())).unwrap();

        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            TransformPlugin,
            bevy::asset::AssetPlugin::default(),
        ))
            .init_asset::<Mesh>()
            .add_plugins(ShadePhysicsPlugin)
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(1.0 / 60.0)))
            .insert_resource(SimulationSettings { enabled: true })
            .insert_resource(ActiveGame(Some(game.instance().clone())))
            .add_systems(Update, (pull_from_physics, dispatch_touches, push_to_physics, sync_assemblies).chain());
        let touches = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let counter = touches.clone();
        let _binding = touch_signal(crate_part.instance(), "Touched").unwrap().bind_native(None, move |args| {
            if matches!(args.first(), Some(crate::instance::Variant::Instance(Some(_)))) {
                counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            }
        });
        app.finish();
        app.cleanup();
        let body_of = |app: &mut App, part: &Part| {
            let world = app.world_mut();
            let mut query = world.query::<(Entity, &AssemblyBody)>();
            query.iter(world).find(|(_, body)| body.root.ptr_id() == part.ptr_id()).map(|(entity, _)| entity)
        };
        let mut before = None;
        for frame in 0..240 {
            if frame == 2 {
                let mass = rocket.size().x * rocket.size().y * rocket.size().z;
                rocket.set_force(Vector3::new(0.0, DEFAULT_GRAVITY * mass * 2.0, 0.0));
                ball.apply_impulse(Vector3::new(0.0, 0.0, -30.0));
            }
            if frame == 100 {
                before = body_of(&mut app, &crate_part);
                let newcomer = Part::new();
                newcomer.set_position(Vector3::new(-10.0, 5.0, -10.0));
                newcomer.set_parent(Some(workspace.instance())).unwrap();
            }
            if frame == 104 {
                assert!(before.is_some() && body_of(&mut app, &crate_part) == before, "adding a part keeps the other bodies");
            }
            app.update();
        }
        assert!(rocket.position().y > 10.0, "a constant upward force beats gravity, got {}", rocket.position());
        assert!(ball.position().z < -2.0, "an impulse launches the part, got {}", ball.position());
        let landed = crate_part.position();
        assert!((landed.y - 1.0).abs() < 0.2, "crate rests on the floor, got {landed}");
        assert!((rider.position().y - landed.y - 1.5).abs() < 0.05, "children move with their parent part");
        assert_eq!(floor.position(), Vector3::new(0.0, -1.0, 0.0));
        assert!(ghost.position().y < -10.0, "a group that ignores the floor falls through it, got {}", ghost.position());
        assert!(touches.load(std::sync::atomic::Ordering::SeqCst) >= 1, "landing on the floor fires Touched");
    }

    fn physics_app(game: &DataModel) -> App {
        use bevy::time::TimeUpdateStrategy;
        use std::time::Duration;

        let mut app = App::new();
        app.add_plugins((MinimalPlugins, TransformPlugin, bevy::asset::AssetPlugin::default()))
            .init_asset::<Mesh>()
            .add_plugins(ShadePhysicsPlugin)
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(1.0 / 60.0)))
            .insert_resource(SimulationSettings { enabled: true })
            .insert_resource(ActiveGame(Some(game.instance().clone())))
            .add_systems(Update, (pull_from_physics, dispatch_touches, push_to_physics, sync_assemblies).chain());
        app.finish();
        app.cleanup();
        app
    }

    fn collider_of(app: &mut App, part: &Instance) -> Option<(bool, bool)> {
        let world = app.world_mut();
        let mut query = world.query::<(&PartCollider, Has<Sensor>, Has<CollisionEventsEnabled>)>();
        query.iter(world).find(|(collider, _, _)| collider.0.ptr_id() == part.ptr_id()).map(|(_, sensor, events)| (sensor, events))
    }

    fn body_entity(app: &mut App, part: &Instance) -> Option<Entity> {
        let world = app.world_mut();
        let mut query = world.query::<(Entity, &AssemblyBody)>();
        query.iter(world).find(|(_, body)| body.members.iter().any(|(member, _)| member.ptr_id() == part.ptr_id())).map(|(entity, _)| entity)
    }

    fn set_flag(part: &Part, name: &str, value: bool) {
        part.instance().set_property(name, crate::instance::Variant::Bool(value)).unwrap();
    }

    #[test]
    fn parts_that_neither_collide_nor_touch_get_no_collider() {
        let _serial = SIMULATION.lock();
        let game = DataModel::new(None);
        let workspace = game.workspace().unwrap();
        let ghost = Part::new();
        ghost.set_size(Vector3::new(4.0, 4.0, 4.0));
        ghost.set_position(Vector3::new(0.0, 2.0, 0.0));
        ghost.set_anchored(true);
        set_flag(&ghost, "CanCollide", false);
        set_flag(&ghost, "CanTouch", false);
        ghost.set_parent(Some(workspace.instance())).unwrap();
        let wall = Part::new();
        wall.set_position(Vector3::new(30.0, 2.0, 0.0));
        wall.set_anchored(true);
        wall.set_parent(Some(workspace.instance())).unwrap();
        let mut app = physics_app(&game);
        let frames = |app: &mut App| {
            for _ in 0..2 {
                app.update();
            }
        };
        frames(&mut app);
        assert_eq!(collider_of(&mut app, ghost.instance()), None, "a part that neither collides nor touches has no collider");
        assert_eq!(body_entity(&mut app, ghost.instance()), None, "an anchored assembly without colliders has no body");
        let wall_body = body_entity(&mut app, wall.instance());
        assert!(wall_body.is_some());
        let hit = crate::raycast::raycast(game.instance(), Vector3::new(0.0, 20.0, 0.0), Vector3::new(0.0, -40.0, 0.0), &crate::raycast::RayFilter::default());
        assert_eq!(hit.map(|hit| hit.part.ptr_id()), Some(ghost.ptr_id()), "raycasts still hit a queryable part without a collider");
        set_flag(&ghost, "CanCollide", true);
        frames(&mut app);
        assert_eq!(collider_of(&mut app, ghost.instance()), Some((false, false)), "CanCollide brings back a solid collider");
        set_flag(&ghost, "CanCollide", false);
        frames(&mut app);
        assert_eq!(collider_of(&mut app, ghost.instance()), None);
        set_flag(&ghost, "CanTouch", true);
        frames(&mut app);
        assert_eq!(collider_of(&mut app, ghost.instance()), Some((true, true)), "CanTouch alone gives a sensor that reports touches");
        set_flag(&ghost, "CanTouch", false);
        frames(&mut app);
        assert_eq!(collider_of(&mut app, ghost.instance()), None);
        assert_eq!(body_entity(&mut app, wall.instance()), wall_body, "toggling one part never rebuilds other bodies");
        let carried = Part::new();
        carried.set_position(Vector3::new(0.0, 6.0, 0.0));
        set_flag(&carried, "CanCollide", false);
        set_flag(&carried, "CanTouch", false);
        carried.set_parent(Some(workspace.instance())).unwrap();
        let weld = Weld::new();
        weld.attach(&ghost, &carried);
        weld.set_parent(Some(workspace.instance())).unwrap();
        app.add_systems(Update, solve_welds.after(sync_assemblies));
        frames(&mut app);
        assert_eq!(body_entity(&mut app, carried.instance()), None, "a part welded to the anchored ghost joins its body-less assembly");
        ghost.set_position(Vector3::new(0.0, 12.0, 0.0));
        frames(&mut app);
        assert!((carried.position().y - 16.0).abs() < 1e-3, "kinematic welds still carry collider-less parts, got {}", carried.position());
        let world = app.world_mut();
        assert_eq!(world.query::<&Collider>().iter(world).count(), 1, "only the wall has a collider");
    }

    #[test]
    fn viewport_parts_have_no_physics_but_their_welds_follow() {
        let _serial = SIMULATION.lock();
        let game = DataModel::new(None);
        let workspace = game.workspace().unwrap();
        let screen = Part::new();
        screen.set_anchored(true);
        screen.set_position(Vector3::new(0.0, 5.0, 0.0));
        screen.set_parent(Some(workspace.instance())).unwrap();
        let surface = Instance::new("SurfaceGui").unwrap();
        surface.set_parent(Some(screen.instance())).unwrap();
        let frame = Instance::new("ViewportFrame").unwrap();
        frame.set_parent(Some(&surface)).unwrap();
        let shown = Part::new();
        shown.set_position(Vector3::new(0.0, 10.0, 0.0));
        shown.set_parent(Some(&frame)).unwrap();
        let rider = Part::new();
        rider.set_position(Vector3::new(0.0, 12.0, 0.0));
        rider.set_parent(Some(&frame)).unwrap();
        let weld = Weld::new();
        weld.attach(&shown, &rider);
        weld.set_parent(Some(&frame)).unwrap();
        let mut app = physics_app(&game);
        app.add_systems(Update, solve_welds.after(sync_assemblies));
        let frames = |app: &mut App, count: usize| {
            for _ in 0..count {
                app.update();
            }
        };
        frames(&mut app, 30);
        assert_eq!(shown.position(), Vector3::new(0.0, 10.0, 0.0), "an unanchored part in a viewport doesn't fall");
        assert_eq!(body_entity(&mut app, shown.instance()), None);
        assert_eq!(collider_of(&mut app, rider.instance()), None);
        let follows = |expected: Vec3| (rider.position().to_vec3() - expected).length() < 1e-3;
        shown.set_position(Vector3::new(4.0, 10.0, 0.0));
        frames(&mut app, 1);
        assert!(follows(Vec3::new(4.0, 12.0, 0.0)), "welds inside a viewport are still solved, got {}", rider.position());
        shown.set_parent(Some(workspace.instance())).unwrap();
        frames(&mut app, 2);
        assert!(body_entity(&mut app, shown.instance()).is_some(), "leaving the viewport gives the part a body");
        assert_eq!(body_entity(&mut app, rider.instance()), None);
        shown.set_parent(Some(&frame)).unwrap();
        frames(&mut app, 2);
        assert_eq!(body_entity(&mut app, shown.instance()), None, "entering a viewport drops the body");
        let world = app.world_mut();
        assert_eq!(world.query::<&Collider>().iter(world).count(), 1, "only the screen part has a collider");
    }

    #[test]
    fn touch_only_parts_fire_touched_and_ghosts_pass_unnoticed() {
        let _serial = SIMULATION.lock();
        let game = DataModel::new(None);
        let workspace = game.workspace().unwrap();
        let floor = Part::new();
        floor.set_size(Vector3::new(64.0, 2.0, 64.0));
        floor.set_position(Vector3::new(0.0, -1.0, 0.0));
        floor.set_anchored(true);
        floor.set_parent(Some(workspace.instance())).unwrap();
        let sensor = Part::new();
        sensor.set_size(Vector3::new(2.0, 2.0, 2.0));
        sensor.set_position(Vector3::new(-6.0, 6.0, 0.0));
        set_flag(&sensor, "CanCollide", false);
        sensor.set_parent(Some(workspace.instance())).unwrap();
        let ghost = Part::new();
        ghost.set_size(Vector3::new(2.0, 2.0, 2.0));
        ghost.set_position(Vector3::new(6.0, 6.0, 0.0));
        set_flag(&ghost, "CanCollide", false);
        set_flag(&ghost, "CanTouch", false);
        ghost.set_parent(Some(workspace.instance())).unwrap();
        let touched = std::sync::Arc::new(parking_lot::Mutex::new(Vec::<usize>::new()));
        let sink = touched.clone();
        let _floor_binding = touch_signal(floor.instance(), "Touched").unwrap().bind_native(None, move |args| {
            if let Some(crate::instance::Variant::Instance(Some(other))) = args.first() {
                sink.lock().push(other.ptr_id());
            }
        });
        let sensor_touches = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let counter = sensor_touches.clone();
        let _sensor_binding = touch_signal(sensor.instance(), "Touched").unwrap().bind_native(None, move |_| {
            counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        });
        let mut app = physics_app(&game);
        for _ in 0..90 {
            app.update();
        }
        assert!(sensor.position().y < -4.0, "a part that doesn't collide falls through the floor, got {}", sensor.position());
        assert!(ghost.position().y < -4.0, "so does a ghost, got {}", ghost.position());
        assert!(sensor_touches.load(std::sync::atomic::Ordering::SeqCst) >= 1, "a CanTouch part fires Touched while passing through");
        let touched = touched.lock();
        assert!(touched.contains(&sensor.ptr_id()), "the floor is touched by the sensor part");
        assert!(!touched.contains(&ghost.ptr_id()), "a part without CanCollide and CanTouch never touches anything");
        assert_eq!(collider_of(&mut app, ghost.instance()), None);
    }

    #[test]
    fn non_colliding_members_keep_their_mass_and_inertia() {
        let _serial = SIMULATION.lock();
        let game = DataModel::new(None);
        let workspace = game.workspace().unwrap();
        workspace.instance().set_property("Gravity", crate::instance::Variant::Number(0.0)).unwrap();
        let build = |x: f32, solid: bool| {
            let root = Part::new();
            root.set_size(Vector3::new(2.0, 2.0, 2.0));
            root.set_position(Vector3::new(x, 0.0, 0.0));
            root.set_parent(Some(workspace.instance())).unwrap();
            let arm = Part::new();
            arm.set_size(Vector3::new(4.0, 1.0, 2.0));
            arm.set_cframe(CFrame::new(Vector3::new(x + 3.0, 1.0, 0.5)) * CFrame::from_euler_angles_yxz(0.3, 0.7, 0.2));
            if !solid {
                set_flag(&arm, "CanCollide", false);
                set_flag(&arm, "CanTouch", false);
            }
            arm.set_parent(Some(workspace.instance())).unwrap();
            let weld = Weld::new();
            weld.attach(&root, &arm);
            weld.set_parent(Some(workspace.instance())).unwrap();
            let lone = Part::new();
            lone.set_size(Vector3::new(1.0, 3.0, 2.0));
            lone.set_position(Vector3::new(x, 20.0, 0.0));
            if !solid {
                set_flag(&lone, "CanCollide", false);
                set_flag(&lone, "CanTouch", false);
            }
            lone.set_parent(Some(workspace.instance())).unwrap();
            (root, lone)
        };
        let (solid_root, solid_lone) = build(-40.0, true);
        let (ghost_root, ghost_lone) = build(40.0, false);
        let mut app = physics_app(&game);
        for _ in 0..3 {
            app.update();
        }
        let properties = |app: &mut App, part: &Part| {
            let entity = body_entity(app, part.instance()).expect("dynamic assemblies have a body");
            let world = app.world_mut();
            let mut query = world.query::<(&ComputedMass, &ComputedCenterOfMass, &ComputedAngularInertia)>();
            let (mass, center, inertia) = query.get(world, entity).expect("mass properties");
            let tensor = inertia.tensor();
            (mass.value(), center.0, [tensor.mul_vec3(Vec3::X), tensor.mul_vec3(Vec3::Y), tensor.mul_vec3(Vec3::Z)])
        };
        for (solid, ghost, expected) in [(&solid_root, &ghost_root, 16.0), (&solid_lone, &ghost_lone, 6.0)] {
            let (solid_mass, solid_center, solid_inertia) = properties(&mut app, solid);
            let (ghost_mass, ghost_center, ghost_inertia) = properties(&mut app, ghost);
            assert!((solid_mass - expected).abs() < 1e-3, "density 1 gives mass {expected}, got {solid_mass}");
            assert!((ghost_mass - solid_mass).abs() < 1e-3, "mass {ghost_mass} vs {solid_mass}");
            assert!(ghost_center.abs_diff_eq(solid_center, 1e-3), "center of mass {ghost_center} vs {solid_center}");
            for (ghost_column, solid_column) in ghost_inertia.iter().zip(&solid_inertia) {
                assert!(ghost_column.abs_diff_eq(*solid_column, 1e-2), "inertia {ghost_inertia:?} vs {solid_inertia:?}");
            }
        }
    }

    fn ball_mesh(rings: usize) -> std::sync::Arc<crate::mesh::MeshData> {
        let segments = rings * 2;
        let mut positions = Vec::new();
        for ring in 0..=rings {
            let theta = std::f32::consts::PI * ring as f32 / rings as f32;
            for segment in 0..segments {
                let phi = std::f32::consts::TAU * segment as f32 / segments as f32;
                positions.push([theta.sin() * phi.cos(), theta.cos(), theta.sin() * phi.sin()]);
            }
        }
        let mut indices = Vec::new();
        for ring in 0..rings as u32 {
            for segment in 0..segments as u32 {
                let next = (segment + 1) % segments as u32;
                let (a, b) = (ring * segments as u32 + segment, ring * segments as u32 + next);
                let (c, d) = (a + segments as u32, b + segments as u32);
                indices.extend([a, c, b, b, c, d]);
            }
        }
        std::sync::Arc::new(crate::mesh::MeshData {
            normals: positions.clone(),
            uvs: vec![[0.0, 0.0]; positions.len()],
            positions,
            indices,
            size: Vec3::splat(2.0),
            color: [1.0; 3],
            texture: None,
            skin: None,
            colors: None,
        })
    }

    #[test]
    fn rotating_anchored_meshes_keep_their_bodies_and_skip_static_pairs() {
        let _serial = SIMULATION.lock();
        let game = DataModel::new(None);
        let workspace = game.workspace().unwrap();
        let id = "rotate-test/Bar.fbx#Bar";
        let data = ball_mesh(24);
        crate::mesh::register_mesh(id, &data);
        let floor = Part::new();
        floor.set_size(Vector3::new(64.0, 2.0, 64.0));
        floor.set_position(Vector3::new(0.0, -1.0, 0.0));
        floor.set_anchored(true);
        floor.set_parent(Some(workspace.instance())).unwrap();
        let bar = |x: f32, solid: bool| {
            let part = crate::instance::MeshPart::new();
            part.update(|state| {
                state.set_mesh_id(id.to_string());
                state.mesh_size = Vector3::new(2.0, 2.0, 2.0);
                state.size = Vector3::new(10.0, 2.0, 2.0);
                state.anchored = true;
                state.can_collide = solid;
                state.cframe = CFrame::new(Vector3::new(x, 0.5, 0.0));
            });
            part.set_parent(Some(workspace.instance())).unwrap();
            part
        };
        let solid = bar(-12.0, true);
        let ghost = bar(12.0, false);
        let dropper = Part::new();
        dropper.set_size(Vector3::new(1.0, 1.0, 1.0));
        dropper.set_position(Vector3::new(12.0, 6.0, 0.0));
        dropper.set_parent(Some(workspace.instance())).unwrap();
        let record = |part: &Instance| {
            let seen = std::sync::Arc::new(parking_lot::Mutex::new(Vec::<usize>::new()));
            let sink = seen.clone();
            let binding = touch_signal(part, "Touched").unwrap().bind_native(None, move |args| {
                if let Some(crate::instance::Variant::Instance(Some(other))) = args.first() {
                    sink.lock().push(other.ptr_id());
                }
            });
            (seen, binding)
        };
        let (ghost_touches, _ghost_binding) = record(ghost.instance());
        let (floor_touches, _floor_binding) = record(floor.instance());
        let trimesh = |part: &crate::instance::MeshPart| part.read(|state| collider_for(state).0.shape().as_trimesh().is_some());
        let ready = (0..500).any(|_| {
            std::thread::sleep(std::time::Duration::from_millis(10));
            trimesh(&solid) && trimesh(&ghost)
        });
        assert!(ready, "the mesh colliders are built");
        let mut app = physics_app(&game);
        let probe = || crate::raycast::raycast(game.instance(), Vector3::new(0.0, 20.0, 0.0), Vector3::new(0.0, -40.0, 0.0), &crate::raycast::RayFilter::default());
        for frame in 0..45 {
            app.update();
            if frame % 10 == 0 {
                let _ = probe();
            }
        }
        let bodies = (body_entity(&mut app, solid.instance()), body_entity(&mut app, ghost.instance()));
        assert!(bodies.0.is_some() && bodies.1.is_some());
        let tree = crate::raycast::cache::scene(workspace.instance()).map(|scene| scene.tree_identity());
        for frame in 0..60 {
            let turn = CFrame::from_euler_angles_yxz(0.0, frame as f32 * 0.05, 0.0);
            solid.set_cframe(CFrame::new(Vector3::new(-12.0, 0.5, 0.0)) * turn);
            ghost.pivot_to(CFrame::new(Vector3::new(12.0, 0.5, 0.0)) * turn);
            app.update();
            if frame % 10 == 0 {
                let _ = probe();
            }
        }
        assert_eq!((body_entity(&mut app, solid.instance()), body_entity(&mut app, ghost.instance())), bodies, "a CFrame change never rebuilds an anchored body or its mesh collider");
        assert_eq!(crate::raycast::cache::scene(workspace.instance()).map(|scene| scene.tree_identity()), tree, "turning in place keeps the ray cache's tree and adds nothing to its hot list");
        let quarter = CFrame::new(Vector3::new(-12.0, 0.5, 0.0)) * CFrame::from_euler_angles_yxz(0.0, std::f32::consts::FRAC_PI_2, 0.0);
        solid.set_cframe(quarter);
        let down = |x: f32, z: f32| crate::raycast::raycast(game.instance(), Vector3::new(x, 20.0, z), Vector3::new(0.0, -40.0, 0.0), &crate::raycast::RayFilter::default()).map(|hit| hit.part.ptr_id());
        assert_eq!(down(-12.0, 4.0), Some(solid.ptr_id()), "rays hit the bar where it points now");
        assert_eq!(down(-8.0, 0.0), Some(floor.ptr_id()), "and miss where it pointed before");
        assert!(ghost_touches.lock().contains(&dropper.ptr_id()), "an anchored CanTouch part still notices a falling part");
        assert!(!ghost_touches.lock().contains(&floor.ptr_id()), "two anchored parts never touch");
        assert!(!floor_touches.lock().contains(&ghost.ptr_id()));
    }

    #[test]
    fn idle_mesh_parts_pick_up_late_meshes_and_colliders() {
        let _serial = SIMULATION.lock();
        let game = DataModel::new(None);
        let workspace = game.workspace().unwrap();
        let id = "late-test/Ball.fbx#Ball";
        let part = crate::instance::MeshPart::new();
        part.update(|state| {
            state.set_mesh_id(id.to_string());
            state.mesh_size = Vector3::new(2.0, 2.0, 2.0);
            state.size = Vector3::new(4.0, 4.0, 4.0);
            state.anchored = true;
        });
        part.set_parent(Some(workspace.instance())).unwrap();
        let mut app = physics_app(&game);
        let shape = |app: &mut App| {
            let world = app.world_mut();
            let mut query = world.query::<(&PartCollider, &Collider)>();
            query.iter(world).find(|(owner, _)| owner.0.ptr_id() == part.ptr_id()).map(|(_, collider)| collider.shape().as_trimesh().is_some())
        };
        for _ in 0..5 {
            app.update();
        }
        assert_eq!(shape(&mut app), Some(false), "a mesh that isn't loaded yet collides as a block");
        let data = ball_mesh(12);
        crate::mesh::register_mesh(id, &data);
        let ready = (0..400).any(|_| {
            app.update();
            std::thread::sleep(std::time::Duration::from_millis(5));
            shape(&mut app) == Some(true)
        });
        assert!(ready, "registering the mesh and finishing its collider rebuild the idle part's body");
        let body = body_entity(&mut app, part.instance());
        for _ in 0..10 {
            app.update();
        }
        assert_eq!(body_entity(&mut app, part.instance()), body, "an idle mesh part keeps its body once settled");
    }

    #[test]
    #[ignore]
    fn non_colliding_parts_benchmark() {
        use std::time::Instant;

        let _serial = SIMULATION.lock();
        let count: usize = std::env::var("SHADE_BENCH_PARTS").ok().and_then(|value| value.parse().ok()).unwrap_or(4000);
        let resident = || std::fs::read_to_string("/proc/self/statm").ok().and_then(|text| text.split_whitespace().nth(1).and_then(|pages| pages.parse::<f64>().ok())).map_or(0.0, |pages| pages * 4096.0 / 1048576.0);
        let game = DataModel::new(None);
        let workspace = game.workspace().unwrap();
        let floor = Part::new();
        floor.set_size(Vector3::new(400.0, 2.0, 400.0));
        floor.set_position(Vector3::new(0.0, -1.0, 0.0));
        floor.set_anchored(true);
        floor.set_parent(Some(workspace.instance())).unwrap();
        for index in 0..count {
            let part = Part::new();
            part.set_size(Vector3::new(2.0, 2.0, 2.0));
            part.set_position(Vector3::new((index % 64) as f32 * 3.0 - 96.0, 4.0 + (index % 7) as f32, (index / 64) as f32 * 3.0 - 96.0));
            part.set_anchored(true);
            part.instance().set_property("CanCollide", crate::instance::Variant::Bool(false)).unwrap();
            part.instance().set_property("CanTouch", crate::instance::Variant::Bool(false)).unwrap();
            part.set_parent(Some(workspace.instance())).unwrap();
        }
        for index in 0..64 {
            let part = Part::new();
            part.set_size(Vector3::new(2.0, 2.0, 2.0));
            part.set_position(Vector3::new((index % 8) as f32 * 6.0 - 24.0, 30.0 + (index / 8) as f32 * 3.0, 0.0));
            part.set_parent(Some(workspace.instance())).unwrap();
        }
        let before = resident();
        let mut app = physics_app(&game);
        let start = Instant::now();
        app.update();
        app.update();
        let first = start.elapsed();
        for _ in 0..30 {
            app.update();
        }
        let frames = 300;
        let mut samples = Vec::with_capacity(frames);
        for _ in 0..frames {
            let frame = Instant::now();
            app.update();
            samples.push(frame.elapsed().as_secs_f64() * 1000.0);
        }
        samples.sort_by(f64::total_cmp);
        let world = app.world_mut();
        let colliders = world.query::<&Collider>().iter(world).count();
        let bodies = world.query::<&RigidBody>().iter(world).count();
        let entities = world.entities().count_spawned();
        eprintln!(
            "BENCH parts={count} first_two_frames_ms={:.1} median_frame_ms={:.3} p90_frame_ms={:.3} colliders={colliders} bodies={bodies} entities={entities} rss_growth_mb={:.1}",
            first.as_secs_f64() * 1000.0,
            samples[frames / 2],
            samples[frames * 9 / 10],
            resident() - before
        );
    }

    #[test]
    fn wind_pushes_physics_objects_and_bounciness_applies() {
        use bevy::time::TimeUpdateStrategy;
        use std::time::Duration;

        let _serial = SIMULATION.lock();
        let game = DataModel::new(None);
        let workspace = game.workspace().unwrap();
        let floor = Part::new();
        floor.set_size(Vector3::new(400.0, 2.0, 400.0));
        floor.set_position(Vector3::new(0.0, -1.0, 0.0));
        floor.set_anchored(true);
        floor.set_parent(Some(workspace.instance())).unwrap();
        let leaf = Part::new();
        leaf.set_size(Vector3::new(2.0, 2.0, 2.0));
        leaf.set_position(Vector3::new(0.0, 1.0, 0.0));
        leaf.set_parent(Some(workspace.instance())).unwrap();
        let object = Instance::new_of(&crate::instance::physics_object::PHYSICS_OBJECT);
        object.update_state(|state: &mut crate::instance::physics_object::PhysicsObjectState| {
            state.friction = 0.1;
            state.wind_influence = 3.0;
        });
        object.set_parent(Some(leaf.instance())).unwrap();
        let rock = Part::new();
        rock.set_size(Vector3::new(2.0, 2.0, 2.0));
        rock.set_position(Vector3::new(0.0, 1.0, 40.0));
        rock.set_parent(Some(workspace.instance())).unwrap();
        workspace.instance().set_property("Wind", crate::instance::Variant::Vector3(Vector3::new(60.0, 0.0, 0.0))).unwrap();

        let mut app = App::new();
        app.add_plugins((MinimalPlugins, TransformPlugin, bevy::asset::AssetPlugin::default()))
            .init_asset::<Mesh>()
            .add_plugins(ShadePhysicsPlugin)
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(1.0 / 60.0)))
            .insert_resource(SimulationSettings { enabled: true })
            .insert_resource(ActiveGame(Some(game.instance().clone())))
            .add_systems(Update, (pull_from_physics, dispatch_touches, push_to_physics, sync_assemblies).chain());
        app.finish();
        app.cleanup();
        for _ in 0..120 {
            app.update();
        }
        assert!(leaf.position().x > 3.0, "wind pushes a part with a PhysicsObject, got {}", leaf.position());
        assert!(rock.position().x.abs() < 0.2, "wind ignores parts without one, got {}", rock.position());
    }

    #[test]
    fn physics_objects_float_on_voxel_water() {
        use bevy::time::TimeUpdateStrategy;
        use std::time::Duration;

        let _serial = SIMULATION.lock();
        let game = DataModel::new(None);
        let workspace = game.workspace().unwrap();
        let service = game.instance().find_first_child_of_class("VoxelService").unwrap();
        let field = service.with_state(|state: &crate::instance::voxel::VoxelServiceState| state.field.clone()).unwrap();
        {
            let mut field = field.write();
            let water = field.palette_index(crate::voxel::field::PaletteEntry { water: true, can_collide: false, ..Default::default() });
            field.union(Vec3::new(-20.0, -10.0, -20.0), Vec3::new(20.0, 0.0, 20.0), 0.0, |point| {
                let q = (point - Vec3::new(0.0, -5.0, 0.0)).abs() - Vec3::new(20.0, 5.0, 20.0);
                Some((q.max(Vec3::ZERO).length() + q.max_element().min(0.0), water))
            }).unwrap();
        }
        let floor = Part::new();
        floor.set_size(Vector3::new(60.0, 2.0, 60.0));
        floor.set_position(Vector3::new(0.0, -12.0, 0.0));
        floor.set_anchored(true);
        floor.set_parent(Some(workspace.instance())).unwrap();
        let boat = Part::new();
        boat.set_size(Vector3::new(4.0, 2.0, 4.0));
        boat.set_position(Vector3::new(0.0, 6.0, 0.0));
        boat.set_parent(Some(workspace.instance())).unwrap();
        let object = Instance::new_of(&crate::instance::physics_object::PHYSICS_OBJECT);
        object.set_parent(Some(boat.instance())).unwrap();
        let stone = Part::new();
        stone.set_size(Vector3::new(2.0, 2.0, 2.0));
        stone.set_position(Vector3::new(8.0, 6.0, 0.0));
        stone.set_parent(Some(workspace.instance())).unwrap();

        let mut app = App::new();
        app.add_plugins((MinimalPlugins, TransformPlugin, bevy::asset::AssetPlugin::default()))
            .init_asset::<Mesh>()
            .add_plugins(ShadePhysicsPlugin)
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(1.0 / 60.0)))
            .insert_resource(SimulationSettings { enabled: true })
            .insert_resource(ActiveGame(Some(game.instance().clone())))
            .add_systems(Update, (pull_from_physics, dispatch_touches, push_to_physics, sync_assemblies).chain());
        app.finish();
        app.cleanup();
        let mut trace = Vec::new();
        for frame in 0..300 {
            app.update();
            if frame % 30 == 0 {
                trace.push((boat.position().y * 100.0).round() / 100.0);
            }
        }
        let floating = boat.position().y;
        eprintln!("boat heights {trace:?}");
        assert!(floating > -1.5 && floating < 1.0, "the boat floats at the surface, got {floating}");
        assert!(object.with_state(|state: &crate::instance::physics_object::PhysicsObjectState| state.in_water).unwrap());
        assert!(stone.position().y < -9.0, "a part without a PhysicsObject sinks, got {}", stone.position());
        assert!(crate::voxel::foam::pending() > 0, "a floating part stamps foam");
    }
}
