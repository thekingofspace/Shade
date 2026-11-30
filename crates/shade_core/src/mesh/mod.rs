pub mod fbx;
pub mod import;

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
        if let Some(skin) = &self.skin {
            mesh.insert_attribute(Mesh::ATTRIBUTE_JOINT_INDEX, VertexAttributeValues::Uint16x4(skin.joints.clone()));
            mesh.insert_attribute(Mesh::ATTRIBUTE_JOINT_WEIGHT, skin.weights.clone());
        }
        match mesh.clone().with_generated_tangents() {
            Ok(mesh) => mesh,
            Err(_) => mesh,
        }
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
    Failed(String),
}

const KEEP_ALIVE: Duration = Duration::from_secs(10);

static MODELS: LazyLock<Mutex<HashMap<PathBuf, Slot>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

fn parse(path: &Path) -> Result<ModelData, String> {
    match path.extension().and_then(|extension| extension.to_str()).map(str::to_ascii_lowercase).as_deref() {
        Some("fbx") => fbx::load(path),
        _ => Err(format!("{} is not a supported model format", path.display())),
    }
}

fn expire(models: &mut HashMap<PathBuf, Slot>) {
    let now = Instant::now();
    for slot in models.values_mut() {
        if let Slot::Ready { keep, .. } = slot
            && keep.as_ref().is_some_and(|(_, touched)| now.duration_since(*touched) > KEEP_ALIVE)
        {
            *keep = None;
        }
    }
    models.retain(|_, slot| !matches!(slot, Slot::Ready { model, keep: None } if model.strong_count() == 0));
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
            models.insert(path.to_path_buf(), Slot::Failed(message.clone()));
            Err(message)
        }
    }
}

pub fn cached(path: &Path) -> Option<Arc<ModelData>> {
    let mut models = MODELS.lock();
    expire(&mut models);
    models.get_mut(path).and_then(take)
}

pub fn failure(path: &Path) -> Option<String> {
    match MODELS.lock().get(path) {
        Some(Slot::Failed(message)) => Some(message.clone()),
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
    expire(&mut models);
    match models.get_mut(path) {
        Some(Slot::Loading | Slot::Failed(_)) => return None,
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
    MODELS.lock().remove(path);
}

pub fn intersect_mesh(data: &MeshData, origin: Vec3, direction: Vec3) -> Option<(f32, Vec3)> {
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
        if t >= 0.0 && best.is_none_or(|(current, _)| t < current) {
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

static MESH_INDEX: LazyLock<Mutex<HashMap<String, Weak<MeshData>>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

pub fn register_mesh(mesh_id: &str, data: &Arc<MeshData>) {
    let mut index = MESH_INDEX.lock();
    index.retain(|_, mesh| mesh.strong_count() > 0);
    index.insert(mesh_id.to_string(), Arc::downgrade(data));
}

pub fn registered_mesh(mesh_id: &str) -> Option<Arc<MeshData>> {
    MESH_INDEX.lock().get(mesh_id).and_then(Weak::upgrade)
}

pub fn resolve_mesh(model: &ModelData, name: Option<&str>) -> Option<Arc<MeshData>> {
    match name {
        Some(name) => model.mesh(name).map(|mesh| mesh.data.clone()),
        None => model.meshes.first().map(|mesh| mesh.data.clone()),
    }
}
