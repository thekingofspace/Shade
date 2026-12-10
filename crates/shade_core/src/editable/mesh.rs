use std::collections::HashMap;
use std::sync::{Arc, LazyLock};

use bevy::math::{Vec2, Vec3};
use parking_lot::{Mutex, RwLock};
use uuid::Uuid;

use crate::instance::parts::BasePartState;
use crate::instance::{Instance, WeakInstance};
use crate::mesh::MeshData;

pub const PREFIX: &str = "editable://";
pub const MAX_VERTICES: usize = 1_000_000;

#[derive(Clone, Debug, PartialEq)]
pub struct Vertex {
    pub position: Vec3,
    pub normal: Option<Vec3>,
    pub uv: Vec2,
    pub color: [f32; 4],
}

#[derive(Clone, Debug, Default)]
pub struct Geometry {
    vertices: Vec<Option<Vertex>>,
    faces: Vec<Option<[u32; 3]>>,
}

fn closest_on_triangle(point: Vec3, a: Vec3, b: Vec3, c: Vec3) -> (Vec3, Vec3) {
    let ab = b - a;
    let ac = c - a;
    let ap = point - a;
    let d1 = ab.dot(ap);
    let d2 = ac.dot(ap);
    if d1 <= 0.0 && d2 <= 0.0 {
        return (a, Vec3::X);
    }
    let bp = point - b;
    let d3 = ab.dot(bp);
    let d4 = ac.dot(bp);
    if d3 >= 0.0 && d4 <= d3 {
        return (b, Vec3::Y);
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        let v = d1 / (d1 - d3);
        return (a + ab * v, Vec3::new(1.0 - v, v, 0.0));
    }
    let cp = point - c;
    let d5 = ab.dot(cp);
    let d6 = ac.dot(cp);
    if d6 >= 0.0 && d5 <= d6 {
        return (c, Vec3::Z);
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        let w = d2 / (d2 - d6);
        return (a + ac * w, Vec3::new(1.0 - w, 0.0, w));
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        let w = (d4 - d3) / ((d4 - d3) + (d5 - d6));
        return (b + (c - b) * w, Vec3::new(0.0, 1.0 - w, w));
    }
    let denominator = 1.0 / (va + vb + vc);
    let v = vb * denominator;
    let w = vc * denominator;
    (a + ab * v + ac * w, Vec3::new(1.0 - v - w, v, w))
}

impl Geometry {
    fn slot(id: u32) -> Option<usize> {
        (id as usize).checked_sub(1)
    }

    pub fn add_vertex(&mut self, position: Vec3) -> Result<u32, String> {
        if self.vertices.len() >= MAX_VERTICES {
            return Err(format!("an EditableMesh holds at most {MAX_VERTICES} vertices"));
        }
        self.vertices.push(Some(Vertex { position, normal: None, uv: Vec2::ZERO, color: [1.0; 4] }));
        Ok(self.vertices.len() as u32)
    }

    pub fn vertex(&self, id: u32) -> Option<&Vertex> {
        self.vertices.get(Self::slot(id)?)?.as_ref()
    }

    pub fn vertex_mut(&mut self, id: u32) -> Option<&mut Vertex> {
        self.vertices.get_mut(Self::slot(id)?)?.as_mut()
    }

    pub fn remove_vertex(&mut self, id: u32) -> bool {
        let Some(slot) = Self::slot(id).filter(|slot| self.vertices.get(*slot).is_some_and(Option::is_some)) else {
            return false;
        };
        self.vertices[slot] = None;
        for face in &mut self.faces {
            if face.is_some_and(|corners| corners.contains(&id)) {
                *face = None;
            }
        }
        true
    }

    pub fn add_face(&mut self, corners: [u32; 3]) -> Result<u32, String> {
        for corner in corners {
            if self.vertex(corner).is_none() {
                return Err(format!("vertex {corner} does not exist"));
            }
        }
        if corners[0] == corners[1] || corners[1] == corners[2] || corners[0] == corners[2] {
            return Err(String::from("a triangle needs three different vertices"));
        }
        self.faces.push(Some(corners));
        Ok(self.faces.len() as u32)
    }

    pub fn face(&self, id: u32) -> Option<[u32; 3]> {
        *self.faces.get(Self::slot(id)?)?
    }

    pub fn set_face(&mut self, id: u32, corners: [u32; 3]) -> Result<(), String> {
        let slot = Self::slot(id).filter(|slot| self.faces.get(*slot).is_some_and(Option::is_some)).ok_or_else(|| format!("face {id} does not exist"))?;
        for corner in corners {
            if self.vertex(corner).is_none() {
                return Err(format!("vertex {corner} does not exist"));
            }
        }
        self.faces[slot] = Some(corners);
        Ok(())
    }

    pub fn remove_face(&mut self, id: u32) -> bool {
        match Self::slot(id).and_then(|slot| self.faces.get_mut(slot)) {
            Some(face) if face.is_some() => {
                *face = None;
                true
            }
            _ => false,
        }
    }

    pub fn remove_unused(&mut self) -> usize {
        let mut used = vec![false; self.vertices.len()];
        for corners in self.faces.iter().flatten() {
            for corner in corners {
                if let Some(slot) = Self::slot(*corner) {
                    used[slot] = true;
                }
            }
        }
        let mut removed = 0;
        for (slot, vertex) in self.vertices.iter_mut().enumerate() {
            if vertex.is_some() && !used[slot] {
                *vertex = None;
                removed += 1;
            }
        }
        removed
    }

    pub fn clear(&mut self) {
        self.vertices.clear();
        self.faces.clear();
    }

    pub fn vertex_ids(&self) -> Vec<u32> {
        self.vertices.iter().enumerate().filter(|(_, vertex)| vertex.is_some()).map(|(slot, _)| slot as u32 + 1).collect()
    }

    pub fn face_ids(&self) -> Vec<u32> {
        self.faces.iter().enumerate().filter(|(_, face)| face.is_some()).map(|(slot, _)| slot as u32 + 1).collect()
    }

    fn live_faces(&self) -> impl Iterator<Item = (u32, [u32; 3])> + '_ {
        self.faces.iter().enumerate().filter_map(|(slot, face)| face.map(|corners| (slot as u32 + 1, corners)))
    }

    fn corners(&self, face: [u32; 3]) -> Option<[Vec3; 3]> {
        Some([self.vertex(face[0])?.position, self.vertex(face[1])?.position, self.vertex(face[2])?.position])
    }

    pub fn adjacent_faces(&self, vertex: u32) -> Vec<u32> {
        self.live_faces().filter(|(_, corners)| corners.contains(&vertex)).map(|(id, _)| id).collect()
    }

    pub fn adjacent_vertices(&self, vertex: u32) -> Vec<u32> {
        let mut found: Vec<u32> = self.live_faces().filter(|(_, corners)| corners.contains(&vertex)).flat_map(|(_, corners)| corners).filter(|corner| *corner != vertex).collect();
        found.sort_unstable();
        found.dedup();
        found
    }

    pub fn closest_vertex(&self, point: Vec3) -> Option<u32> {
        self.vertices
            .iter()
            .enumerate()
            .filter_map(|(slot, vertex)| vertex.as_ref().map(|vertex| (slot as u32 + 1, vertex.position.distance_squared(point))))
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(id, _)| id)
    }

    pub fn within_sphere(&self, center: Vec3, radius: f32) -> Vec<u32> {
        let limit = radius * radius;
        self.vertices
            .iter()
            .enumerate()
            .filter_map(|(slot, vertex)| vertex.as_ref().filter(|vertex| vertex.position.distance_squared(center) <= limit).map(|_| slot as u32 + 1))
            .collect()
    }

    pub fn bounds(&self) -> Option<(Vec3, Vec3)> {
        self.vertices.iter().flatten().map(|vertex| (vertex.position, vertex.position)).reduce(|(low, high), (other, _)| (low.min(other), high.max(other)))
    }

    pub fn closest_point(&self, point: Vec3) -> Option<(u32, Vec3, Vec3)> {
        let mut best: Option<(u32, Vec3, Vec3, f32)> = None;
        for (id, face) in self.live_faces() {
            let Some([a, b, c]) = self.corners(face) else {
                continue;
            };
            let (closest, weights) = closest_on_triangle(point, a, b, c);
            let distance = closest.distance_squared(point);
            if best.is_none_or(|(_, _, _, current)| distance < current) {
                best = Some((id, closest, weights, distance));
            }
        }
        best.map(|(id, closest, weights, _)| (id, closest, weights))
    }

    pub fn raycast(&self, origin: Vec3, direction: Vec3) -> Option<(u32, Vec3, Vec3, f32)> {
        let length = direction.length();
        let unit = direction.try_normalize()?;
        let mut best: Option<(u32, Vec3, Vec3, f32)> = None;
        for (id, face) in self.live_faces() {
            let Some([a, b, c]) = self.corners(face) else {
                continue;
            };
            let edge1 = b - a;
            let edge2 = c - a;
            let p = unit.cross(edge2);
            let determinant = edge1.dot(p);
            if determinant.abs() < 1e-8 {
                continue;
            }
            let inverse = 1.0 / determinant;
            let t_vector = origin - a;
            let u = t_vector.dot(p) * inverse;
            if !(0.0..=1.0).contains(&u) {
                continue;
            }
            let q = t_vector.cross(edge1);
            let v = unit.dot(q) * inverse;
            if v < 0.0 || u + v > 1.0 {
                continue;
            }
            let distance = edge2.dot(q) * inverse;
            if distance < 0.0 || distance > length {
                continue;
            }
            if best.is_none_or(|(_, _, _, current)| distance < current) {
                best = Some((id, origin + unit * distance, Vec3::new(1.0 - u - v, u, v), distance));
            }
        }
        best
    }

    pub fn reset_normals(&mut self) {
        for vertex in self.vertices.iter_mut().flatten() {
            vertex.normal = None;
        }
    }

    pub fn from_mesh(data: &MeshData) -> Self {
        let mut geometry = Geometry::default();
        for (index, position) in data.positions.iter().enumerate() {
            geometry.vertices.push(Some(Vertex {
                position: Vec3::from_array(*position),
                normal: data.normals.get(index).map(|normal| Vec3::from_array(*normal)),
                uv: data.uvs.get(index).map(|uv| Vec2::from_array(*uv)).unwrap_or(Vec2::ZERO),
                color: data.colors.as_ref().and_then(|colors| colors.get(index).copied()).unwrap_or([data.color[0], data.color[1], data.color[2], 1.0]),
            }));
        }
        for triangle in data.indices.chunks_exact(3) {
            geometry.faces.push(Some([triangle[0] + 1, triangle[1] + 1, triangle[2] + 1]));
        }
        geometry
    }

    pub fn to_mesh(&self) -> MeshData {
        let mut remap: Vec<u32> = vec![u32::MAX; self.vertices.len()];
        let mut positions = Vec::new();
        let mut uvs = Vec::new();
        let mut colors = Vec::new();
        let mut explicit = Vec::new();
        for (slot, vertex) in self.vertices.iter().enumerate() {
            if let Some(vertex) = vertex {
                remap[slot] = positions.len() as u32;
                positions.push(vertex.position.to_array());
                uvs.push(vertex.uv.to_array());
                colors.push(vertex.color);
                explicit.push(vertex.normal);
            }
        }
        let mut indices = Vec::new();
        let mut accumulated = vec![Vec3::ZERO; positions.len()];
        for (_, corners) in self.live_faces() {
            let mapped = corners.map(|corner| remap[corner as usize - 1]);
            let [a, b, c] = mapped.map(|index| Vec3::from_array(positions[index as usize]));
            let normal = (b - a).cross(c - a);
            for index in mapped {
                accumulated[index as usize] += normal;
            }
            indices.extend_from_slice(&mapped);
        }
        let normals = accumulated
            .iter()
            .zip(&explicit)
            .map(|(sum, explicit)| explicit.unwrap_or_else(|| sum.try_normalize().unwrap_or(Vec3::Y)).to_array())
            .collect();
        let size = self.bounds().map(|(low, high)| (high - low).max(Vec3::splat(0.001))).unwrap_or(Vec3::splat(0.001));
        MeshData { positions, normals, uvs, indices, size, color: [1.0; 3], texture: None, skin: None, colors: Some(colors) }
    }
}

struct Entry {
    owner: WeakInstance,
    geometry: Arc<RwLock<Geometry>>,
    data: Option<Arc<MeshData>>,
}

static STORE: LazyLock<Mutex<HashMap<Uuid, Entry>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

pub fn mesh_id(uuid: Uuid) -> String {
    format!("{PREFIX}{uuid}")
}

fn source_of(mesh_id: &str) -> Option<Uuid> {
    Uuid::parse_str(mesh_id.strip_prefix(PREFIX)?).ok()
}

fn sweep(store: &mut HashMap<Uuid, Entry>) -> Vec<Entry> {
    let dead: Vec<Uuid> = store.iter().filter(|(_, entry)| entry.owner.upgrade().is_none_or(|owner| owner.is_destroyed())).map(|(uuid, _)| *uuid).collect();
    let removed = dead.iter().filter_map(|uuid| store.remove(uuid)).collect();
    crate::memory::shrink_map(store);
    removed
}

pub fn sweep_store() {
    let removed = sweep(&mut STORE.lock());
    drop(removed);
}

pub fn release(instance: &Instance) {
    let removed = STORE.lock().remove(&instance.uuid());
    drop(removed);
}

pub fn stored_meshes() -> usize {
    STORE.lock().len()
}

pub fn geometry(instance: &Instance) -> Arc<RwLock<Geometry>> {
    let uuid = instance.uuid();
    let mut store = STORE.lock();
    if let Some(entry) = store.get(&uuid) {
        return entry.geometry.clone();
    }
    let current = instance.with_state(|state: &BasePartState| state.mesh_id.clone()).unwrap_or_default();
    let copied = source_of(&current).and_then(|source| store.get(&source)).map(|entry| entry.geometry.read().clone());
    let copied = copied.or_else(|| crate::mesh::registered_mesh(&current).map(|data| Geometry::from_mesh(&data)));
    let geometry = Arc::new(RwLock::new(copied.unwrap_or_default()));
    let removed = if store.len() > 64 { sweep(&mut store) } else { Vec::new() };
    store.insert(uuid, Entry { owner: WeakInstance::from(Some(instance)), geometry: geometry.clone(), data: None });
    drop(store);
    drop(removed);
    commit(instance);
    geometry
}

pub fn adopt(instance: &Instance, geometry: Geometry) {
    let uuid = instance.uuid();
    let removed = {
        let mut store = STORE.lock();
        let removed = if store.len() > 64 { sweep(&mut store) } else { Vec::new() };
        store.insert(uuid, Entry { owner: WeakInstance::from(Some(instance)), geometry: Arc::new(RwLock::new(geometry)), data: None });
        removed
    };
    drop(removed);
    commit(instance);
}

pub fn commit(instance: &Instance) {
    let uuid = instance.uuid();
    let Some(geometry) = STORE.lock().get(&uuid).map(|entry| entry.geometry.clone()) else {
        return;
    };
    let data = Arc::new(geometry.read().to_mesh());
    let id = mesh_id(uuid);
    crate::mesh::register_mesh(&id, &data);
    let native = crate::datatypes::Vector3::from_vec3(data.size);
    if let Some(entry) = STORE.lock().get_mut(&uuid) {
        entry.data = Some(data);
    }
    instance.update_state(|state: &mut BasePartState| {
        let follows = state.mesh_size == crate::datatypes::Vector3::ZERO || state.size == state.mesh_size || state.size == BasePartState::default().size;
        if state.mesh_id != id || state.mesh_hold.is_none() {
            state.set_mesh_id(id);
        }
        if follows {
            state.size = native;
        }
        state.mesh_size = native;
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn destroyed_or_dropped_meshes_leave_the_store() {
        let mesh = Instance::new("EditableMesh").unwrap();
        let uuid = mesh.uuid();
        geometry(&mesh).write().add_vertex(Vec3::ONE).unwrap();
        assert!(STORE.lock().contains_key(&uuid));
        mesh.destroy().unwrap();
        assert!(!STORE.lock().contains_key(&uuid), "Destroy releases the geometry");
        let dropped = Instance::new("EditableMesh").unwrap();
        let uuid = dropped.uuid();
        let _ = geometry(&dropped);
        drop(dropped);
        sweep_store();
        assert!(!STORE.lock().contains_key(&uuid), "the sweep releases meshes whose instance is gone");
    }

    #[test]
    fn geometry_edits_queries_and_conversions() {
        let mut geometry = Geometry::default();
        let a = geometry.add_vertex(Vec3::new(0.0, 0.0, 0.0)).unwrap();
        let b = geometry.add_vertex(Vec3::new(4.0, 0.0, 0.0)).unwrap();
        let c = geometry.add_vertex(Vec3::new(0.0, 0.0, 4.0)).unwrap();
        let d = geometry.add_vertex(Vec3::new(9.0, 9.0, 9.0)).unwrap();
        let face = geometry.add_face([a, c, b]).unwrap();
        assert!(geometry.add_face([a, a, b]).is_err());
        assert_eq!(geometry.face(face), Some([a, c, b]));
        assert_eq!(geometry.adjacent_vertices(a), vec![b, c]);
        assert_eq!(geometry.closest_vertex(Vec3::new(3.5, 0.0, 0.2)), Some(b));
        assert_eq!(geometry.within_sphere(Vec3::ZERO, 4.5), vec![a, b, c]);
        let (hit_face, point, _, distance) = geometry.raycast(Vec3::new(1.0, 5.0, 1.0), Vec3::new(0.0, -10.0, 0.0)).unwrap();
        assert_eq!(hit_face, face);
        assert!((distance - 5.0).abs() < 1e-4 && point.y.abs() < 1e-4);
        let (closest_face, closest, _) = geometry.closest_point(Vec3::new(1.0, 3.0, 1.0)).unwrap();
        assert_eq!(closest_face, face);
        assert!(closest.y.abs() < 1e-4);
        assert_eq!(geometry.remove_unused(), 1);
        assert!(geometry.vertex(d).is_none());
        let mesh = geometry.to_mesh();
        assert_eq!(mesh.indices.len(), 3);
        assert!(mesh.normals[0][1] > 0.99, "triangle wound a, c, b faces up: {:?}", mesh.normals[0]);
        let back = Geometry::from_mesh(&mesh);
        assert_eq!(back.face_ids().len(), 1);
        assert!(geometry.remove_vertex(a));
        assert!(geometry.face(face).is_none());
    }
}
