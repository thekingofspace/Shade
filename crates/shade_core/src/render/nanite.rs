use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use bevy::prelude::*;

use super::ActiveGame;
use super::batches::ShapeData;
use super::nanite_shapes::{VariantKey, variant_mesh};
use crate::mesh::MeshData;

const MAX_LOD_JOBS: usize = 4;
const LOD_EVICT_FRAMES: u64 = 900;

struct Variant {
    handle: Handle<Mesh>,
    geometry: Option<Arc<ShapeData>>,
}

type LodKey = (String, u16);

struct LodMesh {
    handle: Handle<Mesh>,
    data: Arc<MeshData>,
    source: usize,
    last_used: u64,
}

struct LodJob {
    key: LodKey,
    source: usize,
    data: Arc<MeshData>,
    mesh: Mesh,
}

pub struct LodMeshes {
    entries: HashMap<LodKey, LodMesh>,
    by_id: HashMap<String, Vec<u16>>,
    pending: HashSet<LodKey>,
    frame: u64,
    sender: crossbeam_channel::Sender<LodJob>,
    receiver: crossbeam_channel::Receiver<LodJob>,
}

impl Default for LodMeshes {
    fn default() -> Self {
        let (sender, receiver) = crossbeam_channel::unbounded();
        Self { entries: HashMap::new(), by_id: HashMap::new(), pending: HashSet::new(), frame: 0, sender, receiver }
    }
}

pub struct LodLookup {
    pub handle: Handle<Mesh>,
    pub data: Arc<MeshData>,
    pub detail: u16,
}

impl LodMeshes {
    fn start(&mut self, key: LodKey, data: Arc<MeshData>) {
        if self.pending.len() >= MAX_LOD_JOBS || !self.pending.insert(key.clone()) {
            return;
        }
        let sender = self.sender.clone();
        crate::tasks::spawn_blocking(move || {
            let source = Arc::as_ptr(&data) as usize;
            let simplified = Arc::new(crate::mesh::simplify::simplify(&data, key.1 as f32 / 1000.0));
            let mesh = simplified.to_bevy();
            let _ = sender.send(LodJob { key, source, data: simplified, mesh });
        });
    }

    pub fn get(&mut self, mesh_id: &str, detail: u16) -> Option<LodLookup> {
        let key = (mesh_id.to_string(), detail);
        let frame = self.frame;
        if let Some(entry) = self.entries.get_mut(&key) {
            entry.last_used = frame;
            let found = LodLookup { handle: entry.handle.clone(), data: entry.data.clone(), detail };
            if !self.pending.contains(&key)
                && mesh_id.starts_with(crate::editable::mesh::PREFIX)
                && let Some(source) = crate::mesh::registered_mesh(mesh_id)
                && Arc::as_ptr(&source) as usize != entry.source
            {
                self.start(key, source);
            }
            return Some(found);
        }
        if !self.pending.contains(&key)
            && let Some(source) = crate::mesh::registered_mesh(mesh_id)
        {
            self.start(key, source);
        }
        let nearest = self.by_id.get(mesh_id)?.iter().min_by_key(|ready| ready.abs_diff(detail)).copied()?;
        let entry = self.entries.get_mut(&(mesh_id.to_string(), nearest))?;
        entry.last_used = frame;
        Some(LodLookup { handle: entry.handle.clone(), data: entry.data.clone(), detail: nearest })
    }

    fn poll(&mut self, meshes: &mut Assets<Mesh>) {
        for job in self.receiver.try_iter() {
            self.pending.remove(&job.key);
            match self.entries.get_mut(&job.key) {
                Some(entry) => {
                    entry.source = job.source;
                    entry.data = job.data;
                    if let Some(mut mesh) = meshes.get_mut(&entry.handle) {
                        *mesh = job.mesh;
                    }
                }
                None => {
                    let handle = meshes.add(job.mesh);
                    self.by_id.entry(job.key.0.clone()).or_default().push(job.key.1);
                    self.entries.insert(job.key, LodMesh { handle, data: job.data, source: job.source, last_used: self.frame });
                }
            }
        }
    }

    fn sweep(&mut self, meshes: &mut Assets<Mesh>) {
        self.poll(meshes);
        self.frame += 1;
        let frame = self.frame;
        let mut dropped = Vec::new();
        self.entries.retain(|key, entry| {
            let keep = frame.saturating_sub(entry.last_used) < LOD_EVICT_FRAMES || super::parts::held_elsewhere(&entry.handle, 1);
            if !keep {
                meshes.remove(&entry.handle);
                dropped.push(key.clone());
            }
            keep
        });
        for (id, detail) in dropped {
            if let Some(details) = self.by_id.get_mut(&id) {
                details.retain(|known| *known != detail);
                if details.is_empty() {
                    self.by_id.remove(&id);
                }
            }
        }
        crate::memory::shrink_map(&mut self.entries);
    }

    pub fn resident(&self) -> usize {
        self.entries.len()
    }
}

#[derive(Default)]
pub struct NaniteAssets {
    variants: HashMap<VariantKey, Variant>,
    pub lods: LodMeshes,
}

impl NaniteAssets {
    pub(super) fn variant(&mut self, key: VariantKey, meshes: &mut Assets<Mesh>) -> (Handle<Mesh>, Option<Arc<ShapeData>>) {
        let variant = self.variants.entry(key).or_insert_with(|| {
            let mesh = super::parts::with_tangents(variant_mesh(key));
            let geometry = ShapeData::from_mesh(&mesh).map(Arc::new);
            Variant { handle: meshes.add(mesh), geometry }
        });
        (variant.handle.clone(), variant.geometry.clone())
    }

    pub(super) fn sweep(&mut self, meshes: &mut Assets<Mesh>) {
        self.lods.sweep(meshes);
    }

    pub fn variant_count(&self) -> usize {
        self.variants.len()
    }
}

pub fn evaluate_nanite(game: Res<ActiveGame>, time: Res<Time>) {
    let camera = game.current_camera().map(|camera| camera.cframe().position);
    crate::nanite::table().step(game.0.as_ref(), camera, time.delta_secs_f64());
}
