pub mod fbx;
pub mod import;
pub mod simplify;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Weak};
use std::time::{Duration, Instant};

use bevy::asset::RenderAssetUsages;
use bevy::math::{Mat4, Quat, Vec3};
use bevy::mesh::{Indices, Mesh, PrimitiveTopology, VertexAttributeValues};
use parking_lot::Mutex;

pub const MODEL_EXTENSIONS: [&str; 1] = ["fbx"];

#[derive(Debug)]
pub struct SkinData {
    pub joints: Vec<[u16; 4]>,
    pub weights: Vec<[f32; 4]>,
    pub bones: Vec<usize>,
    pub inverse_bind: Vec<Mat4>,
    pub bind: Mat4,
}

#[derive(Debug)]
pub struct MeshData {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub uvs: Vec<[f32; 2]>,
    pub indices: Vec<u32>,
    pub size: Vec3,
    pub color: [f32; 3],
    pub texture: Option<String>,
    pub skin: Option<SkinData>,
    pub colors: Option<Vec<[f32; 4]>>,
}

impl MeshData {
    pub fn to_bevy(&self) -> Mesh {
        let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD)
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.positions.clone())
            .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, self.normals.clone())
            .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, self.uvs.clone())
            .with_inserted_indices(Indices::U32(self.indices.clone()));
        if let Some(colors) = &self.colors {
            mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, colors.clone());
        }
        if let Some(skin) = self.skin.as_ref().filter(|skin| skin.bones.len() <= crate::animation::MAX_SKIN_JOINTS && skin.joints.len() == self.positions.len()) {
            mesh.insert_attribute(Mesh::ATTRIBUTE_JOINT_INDEX, VertexAttributeValues::Uint16x4(skin.joints.clone()));
            mesh.insert_attribute(Mesh::ATTRIBUTE_JOINT_WEIGHT, skin.weights.clone());
            if mesh.generate_skinned_mesh_bounds().is_err() {
                mesh.remove_attribute(Mesh::ATTRIBUTE_JOINT_INDEX);
                mesh.remove_attribute(Mesh::ATTRIBUTE_JOINT_WEIGHT);
            }
        }
        let _ = mesh.generate_tangents();
        mesh
    }

    pub fn triangles(&self) -> impl Iterator<Item = [Vec3; 3]> + '_ {
        self.indices.chunks_exact(3).map(|triangle| {
            [0, 1, 2].map(|corner| Vec3::from_array(self.positions[triangle[corner] as usize]))
        })
    }
}

#[derive(Debug)]
pub struct ModelMesh {
    pub name: String,
    pub node: usize,
    pub data: Arc<MeshData>,
    pub transform: Mat4,
}

#[derive(Debug, Clone)]
pub struct ModelNode {
    pub name: String,
    pub parent: Option<usize>,
    pub translation: Vec3,
    pub rotation: Quat,
    pub scale: Vec3,
    pub world: Mat4,
    pub is_bone: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Keyframe {
    pub time: f32,
    pub translation: Vec3,
    pub rotation: Quat,
    pub scale: Vec3,
}

#[derive(Debug, Clone)]
pub struct NodeTrack {
    pub node: String,
    pub keys: Vec<Keyframe>,
}

#[derive(Debug, Clone)]
pub struct AnimationClip {
    pub name: String,
    pub duration: f32,
    pub tracks: Vec<NodeTrack>,
}

#[derive(Debug)]
pub struct ModelData {
    pub nodes: Vec<ModelNode>,
    pub meshes: Vec<ModelMesh>,
    pub animations: Vec<AnimationClip>,
}

impl ModelData {
    pub fn mesh(&self, name: &str) -> Option<&ModelMesh> {
        self.meshes.iter().find(|mesh| mesh.name == name)
    }

    pub fn animation(&self, name: &str) -> Option<&AnimationClip> {
        self.animations.iter().find(|clip| clip.name == name)
    }

    pub fn is_skinned(&self) -> bool {
        self.meshes.iter().any(|mesh| mesh.data.skin.is_some())
    }

    pub fn bounds(&self) -> Option<(Vec3, Vec3)> {
        self.meshes
            .iter()
            .map(|mesh| {
                let center = mesh.transform.w_axis.truncate();
                let half = mesh.data.size * 0.5;
                (center - half, center + half)
            })
            .reduce(|(min, max), (low, high)| (min.min(low), max.max(high)))
    }

    pub fn root_position(&self) -> Vec3 {
        match self.bounds() {
            Some((min, max)) => Vec3::new((min.x + max.x) * 0.5, min.y, (min.z + max.z) * 0.5),
            None => Vec3::new(0.0, -0.5, 0.0),
        }
    }
}

pub fn is_model_path(path: &str) -> bool {
    Path::new(path).extension().and_then(|extension| extension.to_str()).is_some_and(|extension| {
        MODEL_EXTENSIONS.iter().any(|known| known.eq_ignore_ascii_case(extension))
    })
}

pub fn split_mesh_id(mesh_id: &str) -> (&str, Option<&str>) {
    match mesh_id.split_once('#') {
        Some((path, name)) if !name.is_empty() => (path, Some(name)),
        Some((path, _)) => (path, None),
        None => (mesh_id, None),
    }
}

pub fn mesh_id(path: &str, mesh: &str) -> String {
    format!("{path}#{mesh}")
}

enum Slot {
    Loading,
    Ready { model: Weak<ModelData>, keep: Option<(Arc<ModelData>, Instant)> },
    Failed(String, Instant),
}

const KEEP_ALIVE: Duration = Duration::from_secs(10);
const FAILED_RETRY: Duration = Duration::from_secs(30);

static MODELS: LazyLock<Mutex<HashMap<PathBuf, Slot>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

fn parse(path: &Path) -> Result<ModelData, String> {
    match path.extension().and_then(|extension| extension.to_str()).map(str::to_ascii_lowercase).as_deref() {
        Some("fbx") => fbx::load(path),
        _ => Err(format!("{} is not a supported model format", path.display())),
    }
}

fn expire(models: &mut HashMap<PathBuf, Slot>) -> Vec<Weak<ModelData>> {
    let now = Instant::now();
    let mut expired = Vec::new();
    for slot in models.values_mut() {
        if let Slot::Ready { keep, .. } = slot
            && keep.as_ref().is_some_and(|(_, touched)| now.duration_since(*touched) > KEEP_ALIVE)
        {
            expired.extend(keep.take().map(|(model, _)| model));
        }
    }
    let expired: Vec<Weak<ModelData>> = expired.into_iter().map(|model| Arc::downgrade(&model)).collect();
    models.retain(|_, slot| match slot {
        Slot::Ready { model, keep: None } => model.strong_count() > 0,
        Slot::Failed(_, at) => now.duration_since(*at) < FAILED_RETRY,
        _ => true,
    });
    crate::memory::shrink_map(models);
    expired
}

pub fn expire_models() {
    let expired = expire(&mut MODELS.lock());
    drop(expired);
}

pub fn cached_models() -> usize {
    MODELS.lock().values().filter(|slot| matches!(slot, Slot::Ready { model, keep } if keep.is_some() || model.strong_count() > 0)).count()
}

pub fn registered_meshes() -> usize {
    MESH_INDEX.lock().values().filter(|entry| entry.data.strong_count() > 0).count()
}

fn take(slot: &mut Slot) -> Option<Arc<ModelData>> {
    let Slot::Ready { model, keep } = slot else {
        return None;
    };
    let strong = keep.as_ref().map(|(model, _)| model.clone()).or_else(|| model.upgrade())?;
    *keep = Some((strong.clone(), Instant::now()));
    Some(strong)
}

fn store(path: &Path, result: Result<ModelData, String>) -> Result<Arc<ModelData>, String> {
    let mut models = MODELS.lock();
    match result {
        Ok(model) => {
            let model = Arc::new(model);
            models.insert(path.to_path_buf(), Slot::Ready { model: Arc::downgrade(&model), keep: Some((model.clone(), Instant::now())) });
            Ok(model)
        }
        Err(message) => {
            models.insert(path.to_path_buf(), Slot::Failed(message.clone(), Instant::now()));
            Err(message)
        }
    }
}

pub fn cached(path: &Path) -> Option<Arc<ModelData>> {
    let mut models = MODELS.lock();
    let expired = expire(&mut models);
    let model = models.get_mut(path).and_then(take);
    drop(models);
    drop(expired);
    model
}

pub fn failure(path: &Path) -> Option<String> {
    match MODELS.lock().get(path) {
        Some(Slot::Failed(message, _)) => Some(message.clone()),
        _ => None,
    }
}

pub fn load_blocking(path: &Path) -> Result<Arc<ModelData>, String> {
    if let Some(model) = cached(path) {
        return Ok(model);
    }
    store(path, parse(path))
}

pub async fn load(path: PathBuf) -> Result<Arc<ModelData>, String> {
    if let Some(model) = cached(&path) {
        return Ok(model);
    }
    let parsed = crate::tasks::spawn_blocking({
        let path = path.clone();
        move || parse(&path)
    })
    .await
    .map_err(|error| error.to_string())?;
    store(&path, parsed)
}

pub fn request(path: &Path) -> Option<Arc<ModelData>> {
    let mut models = MODELS.lock();
    let _expired = expire(&mut models);
    match models.get_mut(path) {
        Some(Slot::Loading | Slot::Failed(..)) => return None,
        Some(slot) => {
            if let Some(model) = take(slot) {
                return Some(model);
            }
        }
        None => {}
    }
    models.insert(path.to_path_buf(), Slot::Loading);
    let path = path.to_path_buf();
    crate::tasks::spawn_blocking(move || {
        let _ = store(&path, parse(&path));
    });
    None
}

pub fn forget(path: &Path) {
    let removed = MODELS.lock().remove(path);
    drop(removed);
}

pub fn intersect_mesh(data: &MeshData, origin: Vec3, direction: Vec3) -> Option<(f32, Vec3)> {
    intersect_mesh_where(data, origin, direction, |_| true)
}

pub fn intersect_mesh_where(data: &MeshData, origin: Vec3, direction: Vec3, accept: impl Fn(f32) -> bool) -> Option<(f32, Vec3)> {
    let mut best: Option<(f32, Vec3)> = None;
    for [a, b, c] in data.triangles() {
        let edge1 = b - a;
        let edge2 = c - a;
        let p = direction.cross(edge2);
        let determinant = edge1.dot(p);
        if determinant.abs() < 1e-8 {
            continue;
        }
        let inverse = 1.0 / determinant;
        let offset = origin - a;
        let u = offset.dot(p) * inverse;
        if !(0.0..=1.0).contains(&u) {
            continue;
        }
        let q = offset.cross(edge1);
        let v = direction.dot(q) * inverse;
        if v < 0.0 || u + v > 1.0 {
            continue;
        }
        let t = edge2.dot(q) * inverse;
        if t >= 0.0 && best.is_none_or(|(current, _)| t < current) && accept(t) {
            let mut normal = edge1.cross(edge2).normalize_or_zero();
            if normal.dot(direction) > 0.0 {
                normal = -normal;
            }
            best = Some((t, normal));
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mesh_ids_and_triangle_hits() {
        assert_eq!(split_mesh_id("models/Door.fbx#Handle"), ("models/Door.fbx", Some("Handle")));
        assert_eq!(split_mesh_id("models/Door.fbx"), ("models/Door.fbx", None));
        assert!(is_model_path("a/B.FBX"));
        let data = MeshData {
            positions: vec![[-1.0, 0.0, -1.0], [1.0, 0.0, -1.0], [0.0, 0.0, 1.0]],
            normals: vec![[0.0, 1.0, 0.0]; 3],
            uvs: vec![[0.0, 0.0]; 3],
            indices: vec![0, 1, 2],
            size: Vec3::new(2.0, 0.001, 2.0),
            color: [1.0; 3],
            texture: None,
            skin: None,
            colors: None,
        };
        let (distance, normal) = intersect_mesh(&data, Vec3::new(0.0, 5.0, 0.0), Vec3::NEG_Y).unwrap();
        assert!((distance - 5.0).abs() < 1e-5);
        assert!(normal.y > 0.99);
        assert!(intersect_mesh(&data, Vec3::new(5.0, 5.0, 0.0), Vec3::NEG_Y).is_none());
    }

    fn tent_model() -> ModelData {
        let positions = vec![[-1.0, -0.5, -1.0], [1.0, -0.5, -1.0], [-1.0, -0.5, 1.0], [-1.0, -0.5, -1.0], [-1.0, -0.5, 1.0], [-1.0, 0.5, -1.0]];
        let data = MeshData {
            normals: vec![[0.0, 1.0, 0.0]; positions.len()],
            uvs: vec![[0.0, 0.0]; positions.len()],
            indices: (0..positions.len() as u32).collect(),
            positions,
            size: Vec3::new(2.0, 1.0, 2.0),
            color: [1.0; 3],
            texture: None,
            skin: None,
            colors: None,
        };
        let center = Vec3::new(3.0, 2.0, -1.0);
        let node = ModelNode {
            name: String::from("Tent"),
            parent: None,
            translation: center,
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
            world: Mat4::from_translation(center),
            is_bone: false,
        };
        ModelData { nodes: vec![node], meshes: vec![ModelMesh { name: String::from("Tent"), node: 0, data: Arc::new(data), transform: Mat4::from_translation(center) }], animations: Vec::new() }
    }

    fn age(path: &Path) {
        if let Some(Slot::Ready { keep: Some((_, touched)), .. }) = MODELS.lock().get_mut(path) {
            *touched = Instant::now().checked_sub(KEEP_ALIVE * 2).unwrap_or(*touched);
        }
    }

    #[test]
    fn mesh_parts_keep_their_mesh_after_the_model_cache_expires() {
        use crate::datatypes::Vector3;
        use crate::instance::{BasePart, ClassHandle};

        let file = "keepalive-test/Tent.fbx";
        let model = store(Path::new(file), Ok(tent_model())).unwrap();
        let rig = import::build_model(file, "Tent", &model);
        drop(model);
        let part = rig.instance().find_first_child("Tent", false).and_then(|part| part.cast::<BasePart>()).unwrap();
        let id = mesh_id(file, "Tent");
        assert!(registered_mesh(&id).is_some());
        let trimesh = |state: &crate::instance::parts::BasePartState| crate::physics::collider_for(state).0.shape().as_trimesh().is_some();
        let ready = (0..500).any(|_| {
            std::thread::sleep(Duration::from_millis(10));
            part.read(|state| trimesh(state))
        });
        assert!(ready, "the mesh collider is built");

        age(Path::new(file));
        assert!(cached(Path::new("keepalive-test/Other.fbx")).is_none());
        assert!(registered_mesh(&id).is_some(), "a live MeshPart keeps its mesh data after the model cache lets the file go");
        let state = part.read(|state| state.clone());
        assert!(trimesh(&state), "physics still uses the mesh collider");
        let center = state.cframe.position;
        let down = |x: f32, z: f32| crate::raycast::intersect_part(&state, Vector3::new(center.x + x, center.y + 5.0, center.z + z), Vector3::new(0.0, -1.0, 0.0));
        assert!(down(0.6, 0.6).is_none(), "the ray passes beside the mesh instead of hitting a block");
        assert!(down(-0.5, -0.5).is_some_and(|(distance, _)| (distance - 5.5).abs() < 1e-4));
        drop(state);

        drop(part);
        drop(rig);
        assert!(registered_mesh(&id).is_none(), "the mesh data is released once no part uses it");
    }

    #[test]
    fn model_keep_alives_expire_without_new_requests() {
        let file = Path::new("keepalive-test/Expiring.fbx");
        let model = store(file, Ok(tent_model())).unwrap();
        let weak = Arc::downgrade(&model);
        drop(model);
        assert!(weak.upgrade().is_some(), "a fresh model is kept for a while");
        age(file);
        expire_models();
        assert!(weak.upgrade().is_none(), "the timer releases it without another request");
        assert!(MODELS.lock().get(file).is_none());
        store(Path::new("keepalive-test/Broken.fbx"), Err(String::from("broken"))).unwrap_err();
        if let Some(Slot::Failed(_, at)) = MODELS.lock().get_mut(Path::new("keepalive-test/Broken.fbx")) {
            *at = Instant::now().checked_sub(FAILED_RETRY * 2).unwrap_or(*at);
        }
        expire_models();
        assert!(failure(Path::new("keepalive-test/Broken.fbx")).is_none(), "failed slots are retried later");
    }

    #[test]
    fn idle_mesh_holds_release_their_data() {
        let id = "hold-test/Idle.fbx#Idle";
        let data = tent_model().meshes[0].data.clone();
        register_mesh(id, &data);
        let hold = hold_mesh(id).unwrap();
        drop(data);
        assert!(registered_mesh(id).is_some(), "the hold keeps the data");
        let mut in_use = std::collections::HashSet::new();
        in_use.insert(id.to_string());
        release_idle_holds(&in_use);
        assert!(registered_mesh(id).is_some());
        release_idle_holds(&std::collections::HashSet::new());
        if let Some(entry) = MESH_INDEX.lock().get_mut(id) {
            entry.idle_since = Instant::now().checked_sub(HOLD_GRACE * 2);
        }
        release_idle_holds(&std::collections::HashSet::new());
        assert!(registered_mesh(id).is_none(), "a mesh nothing in a Workspace uses is released");
        let again = tent_model().meshes[0].data.clone();
        register_mesh(id, &again);
        drop(again);
        assert!(registered_mesh(id).is_some(), "registering again refills the hold");
        drop(hold);
    }

    #[test]
    fn imports_split_fbx_meshes_when_available() {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../DoorsAssets");
        let Ok(entries) = std::fs::read_dir(&folder) else {
            return;
        };
        let mut checked = 0;
        for entry in entries.flatten().filter(|entry| is_model_path(&entry.file_name().to_string_lossy())).take(4) {
            let model = load_blocking(&entry.path()).unwrap_or_else(|error| panic!("{error}"));
            assert!(!model.meshes.is_empty(), "{} has meshes", entry.path().display());
            for mesh in &model.meshes {
                assert_eq!(mesh.data.positions.len(), mesh.data.indices.len());
                assert!(mesh.data.size.min_element() > 0.0);
            }
            checked += 1;
        }
        assert!(checked > 0);
    }
}

pub struct MeshHold(Mutex<Option<Arc<MeshData>>>);

#[derive(Default)]
struct IndexedMesh {
    data: Weak<MeshData>,
    hold: Weak<MeshHold>,
    idle_since: Option<Instant>,
}

const HOLD_GRACE: Duration = Duration::from_secs(10);

pub fn release_idle_holds(in_use: &std::collections::HashSet<String>) -> usize {
    let now = Instant::now();
    let released: Vec<Arc<MeshData>> = {
        let mut index = MESH_INDEX.lock();
        let mut released = Vec::new();
        for (id, entry) in index.iter_mut() {
            if in_use.contains(id) || id.starts_with(crate::editable::mesh::PREFIX) {
                entry.idle_since = None;
                continue;
            }
            let Some(hold) = entry.hold.upgrade() else {
                continue;
            };
            let since = *entry.idle_since.get_or_insert(now);
            if now.duration_since(since) >= HOLD_GRACE
                && let Some(data) = hold.0.lock().take()
            {
                released.push(data);
            }
        }
        released
    };
    if !released.is_empty() {
        MESH_GENERATION.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
    }
    released.len()
}

pub fn held_meshes() -> usize {
    MESH_INDEX.lock().values().filter_map(|entry| entry.hold.upgrade()).filter(|hold| hold.0.lock().is_some()).count()
}

impl IndexedMesh {
    fn live(&self) -> bool {
        self.data.strong_count() > 0 || self.hold.strong_count() > 0
    }
}

static MESH_INDEX: LazyLock<Mutex<HashMap<String, IndexedMesh>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

static MESH_INDEX_PRUNE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(64);

static MESH_GENERATION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

pub fn mesh_generation() -> u64 {
    MESH_GENERATION.load(std::sync::atomic::Ordering::Acquire)
}

pub fn register_mesh(mesh_id: &str, data: &Arc<MeshData>) {
    let replaced = {
        let mut index = MESH_INDEX.lock();
        if index.len() >= MESH_INDEX_PRUNE.load(std::sync::atomic::Ordering::Relaxed) {
            index.retain(|_, entry| entry.live());
            crate::memory::shrink_map(&mut index);
            MESH_INDEX_PRUNE.store((index.len() * 2).max(64), std::sync::atomic::Ordering::Relaxed);
        }
        let entry = index.entry(mesh_id.to_string()).or_default();
        if entry.data.as_ptr() != Arc::as_ptr(data) {
            entry.data = Arc::downgrade(data);
            MESH_GENERATION.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
        }
        entry.idle_since = None;
        entry.hold.upgrade().and_then(|hold| hold.0.lock().replace(data.clone()))
    };
    drop(replaced);
}

pub fn registered_mesh(mesh_id: &str) -> Option<Arc<MeshData>> {
    MESH_INDEX.lock().get(mesh_id).and_then(|entry| entry.data.upgrade())
}

pub fn hold_mesh(mesh_id: &str) -> Option<Arc<MeshHold>> {
    if mesh_id.is_empty() {
        return None;
    }
    let mut index = MESH_INDEX.lock();
    let entry = index.entry(mesh_id.to_string()).or_default();
    if let Some(hold) = entry.hold.upgrade() {
        return Some(hold);
    }
    let hold = Arc::new(MeshHold(Mutex::new(entry.data.upgrade())));
    entry.hold = Arc::downgrade(&hold);
    Some(hold)
}

pub fn resolve_mesh(model: &ModelData, name: Option<&str>) -> Option<Arc<MeshData>> {
    match name {
        Some(name) => model.mesh(name).map(|mesh| mesh.data.clone()),
        None => model.meshes.first().map(|mesh| mesh.data.clone()),
    }
}
