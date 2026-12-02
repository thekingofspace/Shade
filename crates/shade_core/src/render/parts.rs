use std::collections::{HashMap, HashSet};
use std::f32::consts::FRAC_PI_2;
use std::path::{Path, PathBuf};

use bevy::asset::RenderAssetUsages;
use bevy::light::NotShadowCaster;
use bevy::mesh::UvChannel;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;

use super::ActiveGame;
use super::batches::{BatchKey, BatchedPart, Batches, Member, Membership};
use super::nanite::NaniteAssets;
use super::nanite_shapes::{Choice, choose};
use crate::nanite::{CellLod, MemberUpdate};
use super::shad::{ShadMaterial, ShadUniform, ShaderGraphs};
use super::shadow_dither::{PartMaterial, part_material};
use super::textures::{TextureCache, TextureKey};
use crate::shading::CompiledShader;
use crate::datatypes::Color3;
use crate::enums::PartShape;
use crate::enums::TextureMapping;
use crate::instance::parts::{BasePartState, MaterialState};
use crate::instance::shadable::ShadableState;
use crate::instance::texture::TextureState;
use crate::shading::parameters::{ShaderParameters, ShaderTextures, values_for};
use crate::instance::{BasePart, Instance};
use crate::preload::ItemState;
use crate::scene::ActiveProject;

const GLOW_NITS: f32 = 4000.0;
const STUDS_PER_TILE: f32 = 4.0;
const SCALE_QUANTUM: f32 = 100.0;

#[derive(Component)]
pub struct PartVisual(pub BasePart);

struct ShapeMeshes {
    block: Handle<Mesh>,
    ball: Handle<Mesh>,
    cylinder: Handle<Mesh>,
    wedge: Handle<Mesh>,
}

impl ShapeMeshes {
    fn get(&self, shape: PartShape) -> Handle<Mesh> {
        match shape {
            PartShape::Block => self.block.clone(),
            PartShape::Ball => self.ball.clone(),
            PartShape::Cylinder => self.cylinder.clone(),
            PartShape::Wedge => self.wedge.clone(),
        }
    }
}

#[derive(Clone, Default, PartialEq)]
struct Textures {
    base: Option<Handle<Image>>,
    normal: Option<Handle<Image>>,
    metal_roughness: Option<Handle<Image>>,
    depth: Option<Handle<Image>>,
    occlusion: Option<Handle<Image>>,
    emissive: Option<Handle<Image>>,
}

impl Textures {
    fn any(&self) -> bool {
        self.base.is_some() || self.normal.is_some() || self.metal_roughness.is_some() || self.depth.is_some() || self.occlusion.is_some() || self.emissive.is_some()
    }
}

#[derive(Clone, PartialEq)]
struct Look {
    color: Color3,
    transparency: f32,
    surface: Option<MaterialState>,
    textures: Textures,
    glow: Option<(Color3, f32)>,
    repeat: f32,
    mesh_mapping: bool,
    authored_base: bool,
}

#[derive(Clone, PartialEq, Eq, Hash)]
enum TiledSource {
    Shape(PartShape),
    Model(String),
    Lod(String, u16),
}

struct TiledMesh {
    handle: Handle<Mesh>,
    last_used: u64,
}

type TiledKey = (TiledSource, [i32; 3]);

const MAX_TILED_JOBS: usize = 8;

struct TiledMeshes {
    entries: HashMap<TiledKey, TiledMesh>,
    frame: u64,
    pending: HashSet<TiledKey>,
    latest: HashMap<TiledSource, Handle<Mesh>>,
    sender: crossbeam_channel::Sender<(TiledKey, Option<Mesh>)>,
    receiver: crossbeam_channel::Receiver<(TiledKey, Option<Mesh>)>,
}

impl Default for TiledMeshes {
    fn default() -> Self {
        let (sender, receiver) = crossbeam_channel::unbounded();
        Self { entries: HashMap::new(), frame: 0, pending: HashSet::new(), latest: HashMap::new(), sender, receiver }
    }
}

impl TiledMeshes {
    fn get(&mut self, source: TiledSource, scale: Vec3, root: Option<&Path>, meshes: &mut Assets<Mesh>, lod: Option<&std::sync::Arc<crate::mesh::MeshData>>) -> Option<Handle<Mesh>> {
        let quantized = (scale * SCALE_QUANTUM).round().as_ivec3().to_array();
        let key = (source, quantized);
        let frame = self.frame;
        if let Some(entry) = self.entries.get_mut(&key) {
            entry.last_used = frame;
            self.latest.insert(key.0.clone(), entry.handle.clone());
            return Some(entry.handle.clone());
        }
        match &key.0 {
            TiledSource::Shape(shape) => {
                let tiled = tile_mesh(shape_mesh(*shape), scale)?;
                let handle = meshes.add(tiled);
                self.latest.insert(key.0.clone(), handle.clone());
                self.entries.insert(key, TiledMesh { handle: handle.clone(), last_used: frame });
                Some(handle)
            }
            TiledSource::Model(_) | TiledSource::Lod(..) => {
                if !self.pending.contains(&key) && self.pending.len() < MAX_TILED_JOBS {
                    let data = match &key.0 {
                        TiledSource::Lod(..) => lod.cloned(),
                        TiledSource::Model(mesh_id) => crate::mesh::registered_mesh(mesh_id).or_else(|| {
                            let (path, name) = crate::mesh::split_mesh_id(mesh_id);
                            let model = crate::mesh::request(&root?.join(path))?;
                            crate::mesh::resolve_mesh(&model, name)
                        }),
                        TiledSource::Shape(_) => None,
                    };
                    if let Some(data) = data {
                        self.pending.insert(key.clone());
                        let sender = self.sender.clone();
                        let job = key.clone();
                        crate::tasks::spawn_blocking(move || {
                            let _ = sender.send((job, tile_mesh(data.to_bevy(), scale)));
                        });
                    }
                }
                self.latest.get(&key.0).cloned()
            }
        }
    }

    fn ready(&self, source: &TiledSource, scale: Vec3) -> bool {
        let quantized = (scale * SCALE_QUANTUM).round().as_ivec3().to_array();
        self.entries.contains_key(&(source.clone(), quantized))
    }

    fn poll(&mut self, meshes: &mut Assets<Mesh>) {
        for (key, mesh) in self.receiver.try_iter() {
            self.pending.remove(&key);
            let Some(mesh) = mesh else {
                continue;
            };
            let handle = meshes.add(mesh);
            self.latest.insert(key.0.clone(), handle.clone());
            self.entries.insert(key, TiledMesh { handle, last_used: self.frame });
        }
    }

    fn sweep(&mut self, meshes: &mut Assets<Mesh>) {
        self.poll(meshes);
        self.frame += 1;
        let frame = self.frame;
        let mut removed = Vec::new();
        self.entries.retain(|_, entry| {
            let keep = frame.saturating_sub(entry.last_used) < MESH_EVICT_FRAMES;
            if !keep {
                meshes.remove(&entry.handle);
                removed.push(entry.handle.id());
            }
            keep
        });
        if !removed.is_empty() {
            self.latest.retain(|_, handle| !removed.contains(&handle.id()));
        }
    }
}

fn tile_mesh(mut mesh: Mesh, scale: Vec3) -> Option<Mesh> {
    if mesh.indices().is_some() {
        mesh.duplicate_vertices();
    }
    let positions: Vec<Vec3> = match mesh.attribute(Mesh::ATTRIBUTE_POSITION)? {
        bevy::mesh::VertexAttributeValues::Float32x3(values) => values.iter().map(|value| Vec3::from_array(*value) * scale).collect(),
        _ => return None,
    };
    let original: Vec<[f32; 2]> = match mesh.attribute(Mesh::ATTRIBUTE_UV_0) {
        Some(bevy::mesh::VertexAttributeValues::Float32x2(values)) => values.clone(),
        _ => vec![[0.0, 0.0]; positions.len()],
    };
    let mut tiled = Vec::with_capacity(positions.len());
    for triangle in positions.chunks(3) {
        let normal = match triangle {
            [a, b, c] => (*b - *a).cross(*c - *a),
            _ => Vec3::Y,
        };
        let magnitude = normal.abs();
        for point in triangle {
            let uv = if magnitude.x >= magnitude.y && magnitude.x >= magnitude.z {
                Vec2::new(-normal.x.signum() * point.z, -point.y)
            } else if magnitude.y >= magnitude.z {
                Vec2::new(point.x, normal.y.signum() * point.z)
            } else {
                Vec2::new(normal.z.signum() * point.x, -point.y)
            };
            tiled.push((uv / STUDS_PER_TILE).to_array());
        }
    }
    let count = positions.len() as u32;
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_1, original);
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, tiled);
    mesh.remove_attribute(Mesh::ATTRIBUTE_TANGENT);
    mesh.insert_indices(Indices::U32((0..count).collect()));
    Some(with_tangents(mesh))
}

#[derive(Clone, Copy)]
struct NaniteBase {
    shape: PartShape,
    transform: Transform,
    cast_shadow: bool,
    visible: bool,
    shown: bool,
    batchable: bool,
}

struct Visual {
    entity: Entity,
    instance: crate::instance::WeakInstance,
    layer: Option<usize>,
    material: Option<Handle<PartMaterial>>,
    look: Option<Look>,
    shadow: Option<bool>,
    shaded: Option<Handle<ShadMaterial>>,
    shaded_state: Option<ShadState>,
    settled: Option<Settled>,
    settled_frame: u64,
    shown: bool,
    batchable: Option<Member>,
    batch: Option<(BatchKey, Membership)>,
    base: Option<NaniteBase>,
    tint: Option<Color3>,
    tag: u32,
}

type RevisionStamp = Option<(crate::instance::WeakInstance, u64)>;

struct Settled {
    structure: u64,
    layers: u64,
    revision: u64,
    children: u64,
    layer: Option<usize>,
    union: RevisionStamp,
    material: RevisionStamp,
    visible: bool,
    manager: (bool, u32),
    lod: Option<CellLod>,
}

fn stamp_holds(stamp: &RevisionStamp) -> bool {
    stamp.as_ref().is_none_or(|(weak, revision)| weak.upgrade().is_some_and(|instance| instance.revision() == *revision))
}

impl Settled {
    fn holds(&mut self, instance: &Instance, structure: u64, layers: u64, visible: bool, manager: (bool, u32)) -> bool {
        if self.visible != visible
            || self.manager != manager
            || self.revision != instance.revision()
            || self.children != instance.children_revision()
            || !stamp_holds(&self.material)
            || !stamp_holds(&self.union)
        {
            return false;
        }
        if self.structure != structure || self.layers != layers {
            let union = crate::instance::parts::union_ancestor(instance).map(|union| union.downgrade());
            if super::viewport_frames::layer_for(instance) != self.layer || union != self.union.as_ref().map(|(weak, _)| weak.clone()) {
                return false;
            }
            self.structure = structure;
            self.layers = layers;
        }
        true
    }
}

#[derive(Clone, PartialEq)]
struct ShadState {
    shader: u64,
    uniform: ShadUniform,
    textures: [Option<Handle<Image>>; 4],
    blend: bool,
}

pub(super) fn shader_textures(compiled: &CompiledShader, overrides: Option<&ShaderTextures>, textures: &mut TextureCache, root: &Path) -> [Option<Handle<Image>>; 4] {
    let mut slots: [Option<Handle<Image>>; 4] = Default::default();
    for (slot, path) in compiled.textures.iter().enumerate().take(4) {
        let path = compiled
            .texture_names
            .get(slot)
            .filter(|name| !name.is_empty())
            .and_then(|name| overrides?.get(name))
            .unwrap_or(path);
        slots[slot] = if path.starts_with(crate::editable::image::PREFIX) {
            super::editable_images::lookup(path).map(|(handle, _)| handle)
        } else {
            map_path(root, path).and_then(|path| textures.get(TextureKey::Image { path, srgb: true }))
        };
    }
    slots
}

pub(super) fn texture_mask(textures: &[Option<Handle<Image>>; 4]) -> f32 {
    textures.iter().enumerate().filter(|(_, texture)| texture.is_some()).map(|(slot, _)| 1u32 << slot).sum::<u32>() as f32
}

pub(super) fn shader_parameters(compiled: &CompiledShader, set: Option<&ShaderParameters>) -> [Vec4; crate::shading::parameters::MAX_PARAMETERS] {
    values_for(&compiled.parameters, set).map(Vec4::from_array)
}

fn shad_state(compiled: &CompiledShader, look: &Look, textures: &mut TextureCache, root: &Path) -> ShadState {
    let tint = look.surface.as_ref().map(|surface| surface.color).unwrap_or(Color3::WHITE);
    let color = Color3::new(look.color.r * tint.r, look.color.g * tint.g, look.color.b * tint.b).to_bevy().to_linear();
    let alpha = 1.0 - look.transparency;
    let (roughness, metalness, emissive) = match &look.surface {
        Some(surface) => {
            let emissive = surface.emissive.to_bevy().to_linear() * surface.emissive_strength;
            (surface.roughness, surface.metalness, Vec4::new(emissive.red, emissive.green, emissive.blue, 0.0))
        }
        None => (0.5, 0.0, Vec4::ZERO),
    };
    let images = shader_textures(compiled, look.surface.as_ref().map(|surface| &surface.textures), textures, root);
    ShadState {
        shader: compiled.id,
        uniform: ShadUniform {
            color: Vec4::new(color.red, color.green, color.blue, alpha),
            surface: Vec4::new(roughness, metalness, 0.0, texture_mask(&images)),
            emissive,
            params: shader_parameters(compiled, look.surface.as_ref().map(|surface| &surface.parameters)),
        },
        textures: images,
        blend: alpha < 1.0 || compiled.transparent,
    }
}

fn overlay_state(compiled: &CompiledShader, shadable: &ShadableState, textures: &mut TextureCache, root: &Path) -> ShadState {
    let color = shadable.color.to_bevy().to_linear();
    let images = shader_textures(compiled, Some(&shadable.textures), textures, root);
    ShadState {
        shader: compiled.id,
        uniform: ShadUniform {
            color: Vec4::new(color.red, color.green, color.blue, 1.0 - shadable.transparency),
            surface: Vec4::new(0.5, 0.0, 0.0, texture_mask(&images)),
            emissive: Vec4::ZERO,
            params: shader_parameters(compiled, Some(&shadable.parameters)),
        },
        textures: images,
        blend: true,
    }
}

#[derive(Component)]
pub struct ShadableVisual;

struct Overlay {
    entity: Entity,
    layer: Option<usize>,
    material: Handle<ShadMaterial>,
    state: Option<ShadState>,
}

fn shad_material(state: &ShadState) -> ShadMaterial {
    let mut material = ShadMaterial {
        uniform: state.uniform,
        texture_0: None,
        texture_1: None,
        texture_2: None,
        texture_3: None,
        foam: Some(super::water::FOAM_MAP),
        shader: state.shader,
        alpha_mode: if state.blend { AlphaMode::Blend } else { AlphaMode::Opaque },
    };
    material.set_textures(state.textures.clone());
    material
}

struct SharedLook {
    look: Look,
    handle: Handle<PartMaterial>,
    users: usize,
}

#[derive(Default)]
struct LookMaterials {
    buckets: HashMap<u64, Vec<SharedLook>>,
}

fn look_hash(look: &Look) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    for value in [look.color.r, look.color.g, look.color.b, look.transparency, look.repeat] {
        value.to_bits().hash(&mut hasher);
    }
    look.mesh_mapping.hash(&mut hasher);
    look.authored_base.hash(&mut hasher);
    look.surface.is_some().hash(&mut hasher);
    if let Some((color, strength)) = look.glow {
        for value in [color.r, color.g, color.b, strength] {
            value.to_bits().hash(&mut hasher);
        }
    }
    let textures = &look.textures;
    for texture in [&textures.base, &textures.normal, &textures.metal_roughness, &textures.depth, &textures.occlusion, &textures.emissive] {
        texture.as_ref().map(Handle::id).hash(&mut hasher);
    }
    hasher.finish()
}

impl LookMaterials {
    fn acquire(&mut self, look: &Look, materials: &mut Assets<PartMaterial>) -> Handle<PartMaterial> {
        let bucket = self.buckets.entry(look_hash(look)).or_default();
        if let Some(shared) = bucket.iter_mut().find(|shared| shared.look == *look) {
            shared.users += 1;
            return shared.handle.clone();
        }
        let mut material = part_material(StandardMaterial::default());
        apply_look(&mut material.base, look);
        let handle = materials.add(material);
        bucket.push(SharedLook { look: look.clone(), handle: handle.clone(), users: 1 });
        handle
    }

    fn release(&mut self, look: &Look, handle: &Handle<PartMaterial>, materials: &mut Assets<PartMaterial>) {
        let key = look_hash(look);
        let Some(bucket) = self.buckets.get_mut(&key) else {
            materials.remove(handle);
            return;
        };
        match bucket.iter().position(|shared| shared.handle == *handle) {
            Some(index) => {
                bucket[index].users -= 1;
                if bucket[index].users == 0 {
                    let shared = bucket.swap_remove(index);
                    materials.remove(&shared.handle);
                }
            }
            None => {
                materials.remove(handle);
            }
        }
        if bucket.is_empty() {
            self.buckets.remove(&key);
        }
    }

    #[cfg(test)]
    fn count(&self) -> usize {
        self.buckets.values().map(Vec::len).sum()
    }
}

#[derive(Resource, Default)]
pub struct PartRenderer {
    looks: LookMaterials,
    visuals: HashMap<usize, Visual>,
    overlays: HashMap<usize, Overlay>,
    meshes: Option<ShapeMeshes>,
    models: ModelMeshes,
    tiled: TiledMeshes,
    collected: Option<(PartScope, std::sync::Arc<Vec<(BasePart, bool)>>)>,
    swept: Option<PartScope>,
    batches: Batches,
    batch_material: Option<(Look, Handle<PartMaterial>)>,
    frame: u64,
    index: HashMap<usize, usize>,
    unsettled: HashSet<usize>,
    cold: std::collections::VecDeque<(u64, usize)>,
    manager: Option<(bool, u32)>,
    nanite: NaniteAssets,
}

fn render_scope(game: &Instance) -> u64 {
    let revision = |name: &str| game.find_first_child_of_class(name).map(|service| service.subtree_revision().wrapping_add((service.ptr_id() as u64).rotate_left(17))).unwrap_or(0);
    let mut scope = revision("Workspace").wrapping_mul(0x9E37_79B9_7F4A_7C15).wrapping_add(revision("RenderedStorage"));
    if super::viewport_frames::has_layers() {
        scope = scope.wrapping_mul(0x9E37_79B9_7F4A_7C15).wrapping_add(revision("GameUI"));
    }
    scope.wrapping_mul(0x9E37_79B9_7F4A_7C15).wrapping_add(super::viewport_frames::layers_revision())
}

fn batch_look() -> Look {
    Look { color: Color3::WHITE, transparency: 0.0, surface: None, textures: Textures::default(), glow: None, repeat: 1.0, mesh_mapping: false, authored_base: false }
}

type PartScope = (Option<usize>, u64);

impl PartRenderer {
    pub(super) fn prepare_mesh(&mut self, mesh_id: &str, root: Option<&Path>, meshes: &mut Assets<Mesh>) -> ItemState {
        match self.models.get(mesh_id, root, meshes) {
            Some(_) => ItemState::Ready,
            None => mesh_state(mesh_id, root),
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn prepare_part(
        &mut self,
        part: &BasePart,
        root: Option<&Path>,
        textures: &mut TextureCache,
        meshes: &mut Assets<Mesh>,
        graphs: &mut ShaderGraphs,
        shaders: &mut Assets<bevy::shader::Shader>,
    ) -> ItemState {
        let instance = crate::instance::ClassHandle::instance(part);
        let state = part.read(Clone::clone);
        let (misses, failures) = (textures.misses(), textures.failures());
        let mut result = ItemState::Ready;
        let is_mesh = !state.mesh_id.is_empty() && instance.is_a("MeshPart");
        let model_mesh = if is_mesh { self.models.get(&state.mesh_id, root, meshes) } else { None };
        if is_mesh && model_mesh.is_none() {
            result = result.and(mesh_state(&state.mesh_id, root));
        }
        let lod = crate::nanite::table().lod(instance.ptr_id());
        let lod_mesh = match (&model_mesh, lod.and_then(|lod| lod.mesh_detail())) {
            (Some(_), Some(detail)) => match self.nanite.lods.get(&state.mesh_id, detail) {
                Some(found) if found.detail == detail => Some(found),
                _ => {
                    result = result.and(ItemState::Pending);
                    None
                }
            },
            _ => None,
        };
        if !is_mesh {
            let mut transform = state.cframe.to_transform();
            transform.scale = scale_for(&state);
            if let Some(key) = choose(state.shape, &transform, lod.as_ref()).key {
                let _ = self.nanite.variant(key, meshes);
            }
        }
        let texture_id = if is_mesh { Some(state.texture_id.clone()).filter(|id| !id.trim().is_empty()) } else { None };
        let mesh_texture = texture_id.and_then(|id| map_path(root?, &id)).and_then(|path| textures.get(TextureKey::Image { path, srgb: true }));
        let surface = state.material().and_then(|material| material.with_state(|surface: &MaterialState| surface.clone()));
        let texture = instance.find_first_child_of_class("Texture").and_then(|texture| texture.with_state(|texture: &TextureState| texture.clone()));
        let resolved = match &texture {
            Some(texture) => resolve_textures(textures, root, &texture_surface(texture)),
            None => surface.as_ref().map(|surface| resolve_textures(textures, root, surface)).unwrap_or_default(),
        };
        if resolved.any() || mesh_texture.is_some() {
            let (source, scale) = match (&model_mesh, &lod_mesh) {
                (Some((_, native, _)), Some(found)) => (TiledSource::Lod(state.mesh_id.clone(), found.detail), state.size.to_vec3() / native.max(Vec3::splat(0.0001))),
                (Some((_, native, _)), None) => (TiledSource::Model(state.mesh_id.clone()), state.size.to_vec3() / native.max(Vec3::splat(0.0001))),
                (None, _) => (TiledSource::Shape(state.shape), scale_for(&state)),
            };
            let _ = self.tiled.get(source.clone(), scale, root, meshes, lod_mesh.as_ref().map(|found| &found.data));
            if !self.tiled.ready(&source, scale) {
                result = result.and(ItemState::Pending);
            }
        }
        if let Some(surface) = &surface
            && !surface.shader.trim().is_empty()
        {
            result = result.and(prepare_shader(graphs, shaders, textures, root, &surface.shader, Some(&surface.textures)));
        }
        for shadable in instance.children().into_iter().filter(|child| child.class_name() == "Shadable") {
            if let Some((shader, overrides)) = shadable.with_state(|shadable: &ShadableState| (shadable.shader.clone(), shadable.textures.clone()))
                && !shader.trim().is_empty()
            {
                result = result.and(prepare_shader(graphs, shaders, textures, root, &shader, Some(&overrides)));
            }
        }
        result.and(textures.since(misses, failures))
    }
}

struct LoadedMesh {
    handle: Handle<Mesh>,
    size: Vec3,
    texture: Option<String>,
    last_used: u64,
    source: usize,
}

struct MeshJob {
    id: String,
    source: usize,
    mesh: Mesh,
    size: Vec3,
    texture: Option<String>,
}

struct ModelMeshes {
    loaded: HashMap<String, LoadedMesh>,
    frame: u64,
    pending: HashSet<String>,
    sender: crossbeam_channel::Sender<MeshJob>,
    receiver: crossbeam_channel::Receiver<MeshJob>,
}

impl Default for ModelMeshes {
    fn default() -> Self {
        let (sender, receiver) = crossbeam_channel::unbounded();
        Self { loaded: HashMap::new(), frame: 0, pending: HashSet::new(), sender, receiver }
    }
}

const MESH_EVICT_FRAMES: u64 = 900;

impl ModelMeshes {
    fn build(&mut self, mesh_id: &str, data: std::sync::Arc<crate::mesh::MeshData>) {
        self.pending.insert(mesh_id.to_string());
        let sender = self.sender.clone();
        let id = mesh_id.to_string();
        crate::tasks::spawn_blocking(move || {
            let mesh = data.to_bevy();
            let _ = sender.send(MeshJob { id, source: std::sync::Arc::as_ptr(&data) as usize, mesh, size: data.size, texture: data.texture.clone() });
        });
    }

    fn get(&mut self, mesh_id: &str, root: Option<&Path>, _meshes: &mut Assets<Mesh>) -> Option<(Handle<Mesh>, Vec3, Option<String>)> {
        let frame = self.frame;
        let busy = self.pending.contains(mesh_id);
        if let Some(entry) = self.loaded.get_mut(mesh_id) {
            entry.last_used = frame;
            let result = (entry.handle.clone(), entry.size, entry.texture.clone());
            if !busy
                && mesh_id.starts_with(crate::editable::mesh::PREFIX)
                && let Some(data) = crate::mesh::registered_mesh(mesh_id)
                && std::sync::Arc::as_ptr(&data) as usize != entry.source
            {
                self.build(mesh_id, data);
            }
            return Some(result);
        }
        if busy {
            return None;
        }
        let data = crate::mesh::registered_mesh(mesh_id).or_else(|| {
            let (path, name) = crate::mesh::split_mesh_id(mesh_id);
            let model = crate::mesh::request(&root?.join(path))?;
            let data = crate::mesh::resolve_mesh(&model, name)?;
            crate::mesh::register_mesh(mesh_id, &data);
            Some(data)
        })?;
        self.build(mesh_id, data);
        None
    }

    fn poll(&mut self, meshes: &mut Assets<Mesh>) {
        for job in self.receiver.try_iter() {
            self.pending.remove(&job.id);
            match self.loaded.get_mut(&job.id) {
                Some(entry) => {
                    entry.source = job.source;
                    entry.size = job.size;
                    entry.texture = job.texture;
                    if let Some(mut mesh) = meshes.get_mut(&entry.handle) {
                        *mesh = job.mesh;
                    }
                }
                None => {
                    let handle = meshes.add(job.mesh);
                    self.loaded.insert(job.id, LoadedMesh { handle, size: job.size, texture: job.texture, last_used: self.frame, source: job.source });
                }
            }
        }
    }

    fn sweep(&mut self, meshes: &mut Assets<Mesh>) {
        self.poll(meshes);
        self.frame += 1;
        let frame = self.frame;
        self.loaded.retain(|_, entry| {
            let keep = frame.saturating_sub(entry.last_used) < MESH_EVICT_FRAMES;
            if !keep {
                meshes.remove(&entry.handle);
            }
            keep
        });
    }
}

fn wedge_mesh() -> Mesh {
    let (x, y, z) = (0.5, 0.5, 0.5);
    let a = [-x, -y, -z];
    let b = [x, -y, -z];
    let c = [-x, -y, z];
    let d = [x, -y, z];
    let e = [-x, y, z];
    let f = [x, y, z];
    let slope = Vec3::new(0.0, 1.0, -1.0).normalize().to_array();
    let faces: [([[f32; 3]; 4], [f32; 3]); 3] = [
        ([a, b, d, c], [0.0, -1.0, 0.0]),
        ([c, d, f, e], [0.0, 0.0, 1.0]),
        ([b, a, e, f], slope),
    ];
    let mut positions = Vec::new();
    let mut normals = Vec::new();
    let mut uvs = Vec::new();
    let mut indices = Vec::new();
    for (corners, normal) in faces {
        let start = positions.len() as u32;
        positions.extend(corners);
        normals.extend([normal; 4]);
        uvs.extend([[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]]);
        indices.extend([start, start + 1, start + 2, start, start + 2, start + 3]);
    }
    for (corners, normal) in [([a, c, e], [-1.0, 0.0, 0.0]), ([b, f, d], [1.0, 0.0, 0.0])] {
        let start = positions.len() as u32;
        positions.extend(corners);
        normals.extend([normal; 3]);
        uvs.extend([[0.0, 1.0], [1.0, 1.0], [1.0, 0.0]]);
        indices.extend([start, start + 1, start + 2]);
    }
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uvs)
        .with_inserted_indices(Indices::U32(indices))
}

pub(super) fn with_tangents(mesh: Mesh) -> Mesh {
    match mesh.clone().with_generated_tangents() {
        Ok(mesh) => mesh,
        Err(_) => mesh,
    }
}

pub(super) fn shape_mesh(shape: PartShape) -> Mesh {
    match shape {
        PartShape::Block => Cuboid::new(1.0, 1.0, 1.0).mesh().build(),
        PartShape::Ball => Sphere::new(0.5).mesh().uv(32, 18),
        PartShape::Cylinder => Cylinder::new(0.5, 1.0).mesh().resolution(32).build().rotated_by(Quat::from_rotation_z(FRAC_PI_2)),
        PartShape::Wedge => wedge_mesh(),
    }
}

fn shape_meshes(meshes: &mut Assets<Mesh>) -> ShapeMeshes {
    ShapeMeshes {
        block: meshes.add(with_tangents(Cuboid::new(1.0, 1.0, 1.0).mesh().build())),
        ball: meshes.add(with_tangents(Sphere::new(0.5).mesh().uv(32, 18))),
        cylinder: meshes.add(with_tangents(Cylinder::new(0.5, 1.0).mesh().resolution(32).build().rotated_by(Quat::from_rotation_z(FRAC_PI_2)))),
        wedge: meshes.add(with_tangents(wedge_mesh())),
    }
}

fn scale_for(state: &BasePartState) -> Vec3 {
    let size = state.size;
    match state.shape {
        PartShape::Ball => Vec3::splat(size.x.min(size.y).min(size.z)),
        PartShape::Cylinder => {
            let diameter = size.y.min(size.z);
            Vec3::new(size.x, diameter, diameter)
        }
        PartShape::Block | PartShape::Wedge => size.to_vec3(),
    }
}

fn texture_surface(texture: &TextureState) -> MaterialState {
    MaterialState {
        color_map: texture.color_map.clone(),
        normal_map: texture.normal_map.clone(),
        roughness_map: texture.roughness_map.clone(),
        metalness_map: texture.metalness_map.clone(),
        emissive_map: texture.emissive_map.clone(),
        occlusion_map: texture.occlusion_map.clone(),
        height_map: texture.height_map.clone(),
        height_scale: texture.height_scale,
        repeat: texture.repeat,
        ..MaterialState::default()
    }
}

pub(super) fn map_path(root: &Path, relative: &str) -> Option<PathBuf> {
    let relative = relative.trim();
    (!relative.is_empty()).then(|| root.join(relative))
}

pub(super) fn has_maps(surface: &MaterialState) -> bool {
    [&surface.color_map, &surface.normal_map, &surface.roughness_map, &surface.metalness_map, &surface.emissive_map, &surface.occlusion_map, &surface.height_map]
        .iter()
        .any(|map| !map.trim().is_empty())
}

pub(super) fn prepare_surface(cache: &mut TextureCache, root: Option<&Path>, surface: &MaterialState) -> ItemState {
    let (misses, failures) = (cache.misses(), cache.failures());
    let _ = resolve_textures(cache, root, surface);
    cache.since(misses, failures)
}

pub(super) fn prepare_shader(graphs: &mut ShaderGraphs, shaders: &mut Assets<bevy::shader::Shader>, textures: &mut TextureCache, root: Option<&Path>, shader: &str, overrides: Option<&ShaderTextures>) -> ItemState {
    let Some(root) = root else {
        return ItemState::Failed;
    };
    let Some(path) = map_path(root, shader) else {
        return ItemState::Ready;
    };
    match graphs.get(&path, Some(root), shaders) {
        Some(compiled) => {
            let (misses, failures) = (textures.misses(), textures.failures());
            let _ = shader_textures(&compiled, overrides, textures, root);
            textures.since(misses, failures)
        }
        None if graphs.library.error_for(&path).is_some() => ItemState::Failed,
        None => ItemState::Pending,
    }
}

fn mesh_state(mesh_id: &str, root: Option<&Path>) -> ItemState {
    if mesh_id.starts_with(crate::editable::mesh::PREFIX) {
        return if crate::mesh::registered_mesh(mesh_id).is_some() { ItemState::Pending } else { ItemState::Failed };
    }
    let Some(root) = root else {
        return ItemState::Failed;
    };
    let (file, name) = crate::mesh::split_mesh_id(mesh_id);
    let full = root.join(file);
    if crate::mesh::failure(&full).is_some() {
        return ItemState::Failed;
    }
    match crate::mesh::cached(&full) {
        Some(model) if crate::mesh::resolve_mesh(&model, name).is_none() => ItemState::Failed,
        _ => ItemState::Pending,
    }
}

fn resolve_textures(cache: &mut TextureCache, root: Option<&Path>, surface: &MaterialState) -> Textures {
    let Some(root) = root else {
        return Textures::default();
    };
    let mut image = |path: &str, srgb: bool| map_path(root, path).and_then(|path| cache.get(TextureKey::Image { path, srgb }));
    let base = image(&surface.color_map, true);
    let normal = image(&surface.normal_map, false);
    let occlusion = image(&surface.occlusion_map, false);
    let emissive = image(&surface.emissive_map, true);
    let depth = map_path(root, &surface.height_map).and_then(|path| cache.get(TextureKey::Height { path }));
    let roughness = map_path(root, &surface.roughness_map);
    let metalness = map_path(root, &surface.metalness_map);
    let metal_roughness = (roughness.is_some() || metalness.is_some())
        .then(|| cache.get(TextureKey::MetalRoughness { roughness, metalness }))
        .flatten();
    Textures { base, normal, metal_roughness, depth, occlusion, emissive }
}

fn apply_look(material: &mut StandardMaterial, look: &Look) {
    let tint = look.surface.as_ref().map(|surface| surface.color).unwrap_or(Color3::WHITE);
    let color = Color3::new(look.color.r * tint.r, look.color.g * tint.g, look.color.b * tint.b);
    let alpha = 1.0 - look.transparency;
    material.base_color = color.to_bevy_alpha(alpha);
    material.alpha_mode = if alpha < 1.0 { AlphaMode::Blend } else { AlphaMode::Opaque };
    match &look.surface {
        Some(surface) => {
            material.perceptual_roughness = surface.roughness;
            material.metallic = surface.metalness;
            let emissive = surface.emissive.to_bevy().to_linear() * surface.emissive_strength;
            material.emissive = emissive;
            material.parallax_depth_scale = surface.height_scale;
        }
        None => {
            material.perceptual_roughness = 0.5;
            material.metallic = 0.0;
            material.emissive = LinearRgba::BLACK;
        }
    }
    if let Some((glow, strength)) = look.glow {
        material.emissive = glow.to_bevy().to_linear() * (strength * GLOW_NITS) + material.emissive;
    }
    let tiled_channel = if look.mesh_mapping { UvChannel::Uv1 } else { UvChannel::Uv0 };
    material.uv_transform = bevy::math::Affine2::from_scale(Vec2::splat(look.repeat.max(0.0001)));
    material.base_color_channel = if look.authored_base { UvChannel::Uv1 } else { tiled_channel.clone() };
    material.normal_map_channel = tiled_channel.clone();
    material.metallic_roughness_channel = tiled_channel.clone();
    material.occlusion_channel = tiled_channel.clone();
    material.emissive_channel = tiled_channel;
    material.base_color_texture = look.textures.base.clone();
    material.normal_map_texture = look.textures.normal.clone();
    material.metallic_roughness_texture = look.textures.metal_roughness.clone();
    material.depth_map = look.textures.depth.clone();
    material.occlusion_texture = look.textures.occlusion.clone();
    material.emissive_texture = look.textures.emissive.clone();
}

fn collect(game: &Instance) -> Vec<(BasePart, bool)> {
    let mut parts: Vec<(BasePart, bool)> = super::viewport_frames::viewport_parts(game)
        .into_iter()
        .filter(|instance| instance.class_name() != "Union")
        .filter_map(|instance| instance.cast::<BasePart>())
        .map(|part| (part, true))
        .collect();
    for (service, visible) in [("Workspace", true), ("RenderedStorage", false)] {
        if let Some(container) = game.find_first_child_of_class(service) {
            parts.extend(
                container
                    .cached_descendants()
                    .iter()
                    .filter(|instance| instance.class_name() != "Union")
                    .filter_map(|instance| instance.cast::<BasePart>())
                    .map(|part| (part, visible)),
            );
        }
    }
    parts
}

#[allow(clippy::too_many_arguments)]
pub fn render_parts(
    mut commands: Commands,
    game: Res<ActiveGame>,
    project: Option<Res<ActiveProject>>,
    environment: Res<super::environment::Environment>,
    mut renderer: ResMut<PartRenderer>,
    mut textures: ResMut<TextureCache>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<PartMaterial>>,
    mut images: ResMut<Assets<Image>>,
    mut shaded: ResMut<Assets<ShadMaterial>>,
    mut graphs: ResMut<ShaderGraphs>,
    mut shaders: ResMut<Assets<bevy::shader::Shader>>,
    mut entities: Query<(&mut Transform, &mut Visibility, &mut Mesh3d), With<PartVisual>>,
    mut overlay_entities: Query<(&mut Transform, &mut Visibility, &mut Mesh3d), (With<ShadableVisual>, Without<PartVisual>)>,
) {
    crate::scripting::editable_api::flush_meshes();
    textures.sweep();
    textures.poll(&mut images);
    if renderer.meshes.is_none() {
        renderer.meshes = Some(shape_meshes(&mut meshes));
    }
    if !renderer.batches.has_geometry()
        && let Some(shapes) = &renderer.meshes
        && let (Some(block), Some(wedge), Some(cylinder)) = (meshes.get(&shapes.block), meshes.get(&shapes.wedge), meshes.get(&shapes.cylinder))
        && let Some(geometry) = super::batches::ShapeGeometry::new(block, wedge, cylinder)
    {
        renderer.batches.set_geometry(geometry);
    }
    renderer.frame += 1;
    let layers = super::viewport_frames::layers_revision();
    let structure = game.0.as_ref().map(render_scope).unwrap_or(0);
    let scope: PartScope = (game.0.as_ref().map(Instance::ptr_id), structure);
    let renderer = &mut *renderer;
    if renderer.collected.as_ref().is_none_or(|(collected, _)| *collected != scope) {
        let parts = game.0.as_ref().map(collect).unwrap_or_default();
        renderer.index = parts.iter().enumerate().map(|(index, (part, _))| (part.ptr_id(), index)).collect();
        renderer.collected = Some((scope, std::sync::Arc::new(parts)));
    }
    let parts = renderer.collected.as_ref().map(|(_, parts)| parts.clone()).unwrap_or_default();
    let sweep = renderer.swept != Some(scope);
    let root = project.as_ref().map(|project| project.vfs.root().to_path_buf());
    let mut seen = HashSet::with_capacity(if sweep { parts.len() } else { 0 });
    let mut seen_overlays = HashSet::new();
    let manager = (environment.manager.enabled, environment.manager.brightness.to_bits());
    let changed = crate::instance::changes::drain(crate::instance::changes::RENDER);
    let mut table = crate::nanite::table();
    let relevelled = table.take_changed();
    let mut full = sweep || renderer.manager != Some(manager);
    renderer.manager = Some(manager);
    let mut work: Vec<usize> = Vec::new();
    if !full {
        for instance in &changed {
            let found = renderer.index.get(&instance.ptr_id()).or_else(|| instance.parent().and_then(|parent| renderer.index.get(&parent.ptr_id())));
            match found {
                Some(index) => work.push(*index),
                None => {
                    full = true;
                    break;
                }
            }
        }
    }
    if full {
        work = (0..parts.len()).collect();
    } else {
        work.extend(renderer.unsettled.iter().filter_map(|key| renderer.index.get(key)));
        while let Some(&(due, key)) = renderer.cold.front()
            && due <= renderer.frame
        {
            renderer.cold.pop_front();
            if let Some(index) = renderer.index.get(&key) {
                work.push(*index);
            }
        }
        work.extend(relevelled.iter().filter_map(|key| renderer.index.get(key)));
        work.sort_unstable();
        work.dedup();
    }
    renderer.models.sweep(&mut meshes);
    renderer.tiled.sweep(&mut meshes);
    renderer.nanite.sweep(&mut meshes);
    let shape_meshes = renderer.meshes.as_ref().expect("meshes created above");
    let model_meshes = &mut renderer.models;
    let tiled_meshes = &mut renderer.tiled;
    let overlays = &mut renderer.overlays;
    let nanite = &mut renderer.nanite;
    for index in work {
        let (part, visible) = &parts[index];
        let visible = *visible;
        let key = part.ptr_id();
        if sweep {
            seen.insert(key);
        }
        let settled_lod = table.lod(key);
        if let Some(visual) = renderer.visuals.get_mut(&key)
            && let Some(settled) = visual.settled.as_mut()
            && settled.holds(crate::instance::ClassHandle::instance(part), structure, layers, visible, manager)
        {
            let current = settled.lod == settled_lod;
            if current || restyle(key, visual, settled_lod, nanite, &mut renderer.batches, shape_meshes, &mut meshes, &mut entities, &mut commands) {
                if let Some(settled) = visual.settled.as_mut() {
                    settled.lod = settled_lod;
                }
                if visual.batch.is_none()
                    && renderer.frame >= visual.settled_frame + super::batches::COLD_FRAMES
                    && let Some(member) = &visual.batchable
                {
                    let batch_key = BatchKey::of(member);
                    visual.batch = Some((batch_key, renderer.batches.join(batch_key, key, member.clone())));
                }
                continue;
            }
            visual.settled = None;
        }
        let part = part.clone();
        let instance = crate::instance::ClassHandle::instance(&part);
        let revision = instance.revision();
        let children = instance.children_revision();
        let layer = super::viewport_frames::layer_for(instance);
        let union = crate::instance::parts::union_ancestor(instance);
        let union_stamp = union.as_ref().map(|union| (union.downgrade(), union.revision()));
        let mut state = part.read(Clone::clone);
        let material_stamp = state.material.upgrade().map(|material| (state.material.clone(), material.revision()));
        if let Some(union) = &union
            && let Some((color, use_part_color)) = union.with_state(|union: &BasePartState| (union.color, union.use_part_color))
            && use_part_color
        {
            state.color = color;
        }
        let visual = renderer.visuals.entry(key).or_insert_with(|| {
            let entity = commands.spawn((PartVisual(part.clone()), Mesh3d(shape_meshes.get(state.shape)), Transform::default(), Visibility::default())).id();
            Visual {
                entity,
                instance: crate::instance::ClassHandle::instance(&part).downgrade(),
                layer: None,
                material: None,
                look: None,
                shadow: None,
                shaded: None,
                shaded_state: None,
                settled: None,
                settled_frame: 0,
                shown: false,
                batchable: None,
                batch: None,
                base: None,
                tint: None,
                tag: 0,
            }
        });
        if let Some((batch_key, membership)) = visual.batch.take() {
            visual.batch = renderer.batches.leave(batch_key, key, membership).map(|membership| (batch_key, membership));
            if visual.batch.is_none() {
                commands.entity(visual.entity).remove::<BatchedPart>();
            }
        }
        if visual.layer != layer {
            match layer {
                Some(layer) => commands.entity(visual.entity).insert(bevy::camera::visibility::RenderLayers::from_layers(&[layer])),
                None => commands.entity(visual.entity).remove::<bevy::camera::visibility::RenderLayers>(),
            };
            visual.layer = layer;
        }
        let is_mesh = !state.mesh_id.is_empty() && crate::instance::ClassHandle::instance(&part).is_a("MeshPart");
        let stripped = visible && state.transparency >= 1.0;
        let model_mesh = if is_mesh && !stripped { model_meshes.get(&state.mesh_id, root.as_deref(), &mut meshes) } else { None };
        if let Some((_, native, _)) = &model_mesh
            && state.mesh_size == crate::datatypes::Vector3::ZERO
        {
            let native = crate::datatypes::Vector3::from_vec3(*native);
            let default = BasePartState::default().size;
            part.update(|part| {
                part.mesh_size = native;
                if part.size == default {
                    part.size = native;
                }
            });
            state.mesh_size = native;
        }
        let lod = if table.contains(key) {
            table.update_member(
                key,
                MemberUpdate {
                    position: state.cframe.position,
                    size: state.size.to_vec3(),
                    quality: crate::instance::nanite::quality_override(instance),
                    ignore: crate::instance::nanite::ignored(instance),
                },
            )
        } else {
            None
        };
        let shown_base = visible && state.transparency < 1.0 && (!is_mesh || model_mesh.is_some());
        let culled = visible && lod.is_some_and(|lod| lod.culled);
        let shown = shown_base && !culled;
        let texture_id = if is_mesh && !stripped { Some(state.texture_id.clone()).filter(|id| !id.is_empty()) } else { None };
        let mesh_texture = texture_id.and_then(|id| map_path(root.as_deref()?, &id)).and_then(|path| textures.get(TextureKey::Image { path, srgb: true }));
        let surface = state.material().and_then(|material| material.with_state(|surface: &MaterialState| surface.clone()));
        let texture = crate::instance::ClassHandle::instance(&part)
            .find_first_child_of_class("Texture")
            .and_then(|texture| texture.with_state(|texture: &TextureState| texture.clone()));
        let mut resolved = match &texture {
            _ if stripped => Textures::default(),
            Some(texture) => resolve_textures(&mut textures, root.as_deref(), &texture_surface(texture)),
            None => surface.as_ref().map(|surface| resolve_textures(&mut textures, root.as_deref(), surface)).unwrap_or_default(),
        };
        let authored_base = resolved.base.is_none() && mesh_texture.is_some();
        if resolved.base.is_none() {
            resolved.base = mesh_texture;
        }
        let repeat = texture.as_ref().map(|texture| texture.repeat).or_else(|| surface.as_ref().map(|surface| surface.repeat)).unwrap_or(1.0);
        let mesh_mapping = texture.as_ref().is_some_and(|texture| texture.mapping == TextureMapping::Mesh);
        let tint = texture.as_ref().map(|texture| texture.color).unwrap_or(Color3::WHITE);
        let color = Color3::new(state.color.r * tint.r, state.color.g * tint.g, state.color.b * tint.b);
        let textured = resolved.any();
        let mut target = state.cframe.to_transform();
        target.scale = match &model_mesh {
            Some((_, native, _)) => state.size.to_vec3() / native.max(Vec3::splat(0.0001)),
            None => scale_for(&state),
        };
        let base_transform = target;
        let choice = if model_mesh.is_none() && !is_mesh && !textured { choose(state.shape, &target, lod.as_ref()) } else { Choice::FULL };
        if let Some(rotation) = choice.rotation {
            target.rotation = rotation;
        }
        let (variant, geometry) = match choice.key {
            Some(variant) => {
                let (handle, geometry) = nanite.variant(variant, &mut meshes);
                (Some(handle), geometry)
            }
            None => (None, None),
        };
        let lod_mesh = match (&model_mesh, lod.and_then(|lod| lod.mesh_detail())) {
            (Some(_), Some(detail)) => nanite.lods.get(&state.mesh_id, detail),
            _ => None,
        };
        let desired = if shown && visual.batch.is_none() { Visibility::Inherited } else { Visibility::Hidden };
        let (source, base) = match (&model_mesh, &lod_mesh) {
            (Some(_), Some(found)) => (TiledSource::Lod(state.mesh_id.clone(), found.detail), found.handle.clone()),
            (Some((handle, _, _)), None) => (TiledSource::Model(state.mesh_id.clone()), handle.clone()),
            (None, _) => (TiledSource::Shape(state.shape), variant.unwrap_or_else(|| shape_meshes.get(state.shape))),
        };
        let chosen = if textured {
            let lod_data = lod_mesh.as_ref().map(|found| &found.data);
            tiled_meshes
                .get(source, target.scale, root.as_deref(), &mut meshes, lod_data)
                .or_else(|| lod_mesh.as_ref().and_then(|_| tiled_meshes.get(TiledSource::Model(state.mesh_id.clone()), target.scale, root.as_deref(), &mut meshes, None)))
                .unwrap_or(base)
        } else {
            base
        };
        let spawned = match entities.get_mut(visual.entity) {
            Ok((mut transform, mut visibility, mut mesh)) => {
                if *transform != target {
                    *transform = target;
                }
                if *visibility != desired {
                    *visibility = desired;
                }
                if mesh.0 != chosen {
                    mesh.0 = chosen.clone();
                }
                true
            }
            Err(_) => {
                commands.entity(visual.entity).insert((target, desired, Mesh3d(chosen.clone())));
                false
            }
        };
        let plain = spawned && !textured && texture.is_none() && !is_mesh;
        let placement: (Transform, Handle<Mesh>) = (target, chosen);
        let shadables: Vec<(usize, ShadableState)> = crate::instance::ClassHandle::instance(&part)
            .children()
            .into_iter()
            .filter(|child| child.class_name() == "Shadable")
            .filter_map(|child| child.with_state(|shadable: &ShadableState| shadable.clone()).map(|shadable| (child.ptr_id(), shadable)))
            .collect();
        let shadable_count = shadables.len();
        for (key, shadable) in shadables {
            let (placed, mesh_handle) = placement.clone();
            let compiled = root.as_deref().and_then(|root| map_path(root, &shadable.shader)).and_then(|path| graphs.get(&path, root.as_deref(), &mut shaders));
            let (Some(compiled), Some(root)) = (compiled, root.as_deref()) else {
                continue;
            };
            seen_overlays.insert(key);
            let size = state.size.to_vec3().max(Vec3::splat(0.0001));
            let mut target = placed;
            target.scale *= (size + Vec3::splat(2.0 * shadable.inflate)) / size;
            let desired_visibility = if shown && shadable.enabled && shadable.transparency < 1.0 { Visibility::Inherited } else { Visibility::Hidden };
            let desired = overlay_state(&compiled, &shadable, &mut textures, root);
            let overlay = overlays.entry(key).or_insert_with(|| {
                let material = shaded.add(shad_material(&desired));
                let entity = commands
                    .spawn((ShadableVisual, Mesh3d(mesh_handle.clone()), MeshMaterial3d(material.clone()), target, desired_visibility, NotShadowCaster))
                    .id();
                Overlay { entity, layer: None, material, state: Some(desired.clone()) }
            });
            if overlay.layer != layer {
                match layer {
                    Some(layer) => commands.entity(overlay.entity).insert(bevy::camera::visibility::RenderLayers::from_layers(&[layer])),
                    None => commands.entity(overlay.entity).remove::<bevy::camera::visibility::RenderLayers>(),
                };
                overlay.layer = layer;
            }
            if overlay.state.as_ref() != Some(&desired) {
                if let Some(mut material) = shaded.get_mut(&overlay.material) {
                    *material = shad_material(&desired);
                }
                overlay.state = Some(desired);
            }
            if let Ok((mut transform, mut visibility, mut mesh)) = overlay_entities.get_mut(overlay.entity) {
                if *transform != target {
                    *transform = target;
                }
                if *visibility != desired_visibility {
                    *visibility = desired_visibility;
                }
                if mesh.0 != mesh_handle {
                    mesh.0 = mesh_handle;
                }
            }
        }
        let glow = super::lights::part_glow(crate::instance::ClassHandle::instance(&part), &environment.manager);
        let look = Look { color, transparency: state.transparency, surface, textures: resolved, glow, repeat, mesh_mapping, authored_base };
        let graph = look
            .surface
            .as_ref()
            .filter(|_| !stripped)
            .and_then(|surface| map_path(root.as_deref()?, &surface.shader))
            .and_then(|path| graphs.get(&path, root.as_deref(), &mut shaders));
        match (graph, root.as_deref()) {
            (Some(compiled), Some(root)) => {
                let desired = shad_state(&compiled, &look, &mut textures, root);
                match &visual.shaded {
                    Some(handle) => {
                        if visual.shaded_state.as_ref() != Some(&desired)
                            && let Some(mut material) = shaded.get_mut(handle)
                        {
                            *material = shad_material(&desired);
                        }
                    }
                    None => {
                        let handle = shaded.add(shad_material(&desired));
                        commands.entity(visual.entity).remove::<MeshMaterial3d<PartMaterial>>().insert(MeshMaterial3d(handle.clone()));
                        visual.shaded = Some(handle);
                    }
                }
                visual.shaded_state = Some(desired);
            }
            _ => {
                if let Some(handle) = visual.shaded.take() {
                    let mut entity = commands.entity(visual.entity);
                    entity.remove::<MeshMaterial3d<ShadMaterial>>();
                    if let Some(material) = &visual.material {
                        entity.insert(MeshMaterial3d(material.clone()));
                    }
                    shaded.remove(&handle);
                    visual.shaded_state = None;
                }
            }
        }
        let tint = (look.surface.is_none() && !look.textures.any()).then_some(look.color);
        let look = match tint {
            Some(_) => Look { color: Color3::WHITE, ..look },
            None => look,
        };
        let tag = tint.map(super::shadow_dither::color_tag).unwrap_or(0);
        if visual.tag != tag {
            if tag == 0 {
                commands.entity(visual.entity).remove::<bevy::mesh::MeshTag>();
            } else {
                commands.entity(visual.entity).insert(bevy::mesh::MeshTag::new(tag));
            }
            visual.tag = tag;
        }
        visual.tint = tint;
        if visual.look.as_ref() != Some(&look) {
            let handle = renderer.looks.acquire(&look, &mut materials);
            if let (Some(previous), Some(old)) = (visual.look.take(), visual.material.take()) {
                renderer.looks.release(&previous, &old, &mut materials);
            }
            if visual.shaded.is_none() {
                commands.entity(visual.entity).insert(MeshMaterial3d(handle.clone()));
            }
            visual.material = Some(handle);
            visual.look = Some(look);
        }
        let casts = lod.is_none_or(|lod| lod.casts);
        let shadow = state.cast_shadow && casts;
        if visual.shadow != Some(shadow) {
            let mut entity = commands.entity(visual.entity);
            if shadow {
                entity.remove::<NotShadowCaster>();
            } else {
                entity.insert(NotShadowCaster);
            }
            visual.shadow = Some(shadow);
        }
        visual.settled = (plain && shadable_count == 0 && visual.shaded.is_none() && visual.look.as_ref().is_some_and(|look| look.surface.is_none())).then(|| Settled {
            structure,
            layers,
            revision,
            children,
            layer,
            union: union_stamp,
            material: material_stamp,
            visible,
            manager,
            lod,
        });
        visual.shown = shown;
        visual.settled_frame = renderer.frame;
        let batch_base = visual.settled.is_some() && shown_base && layer.is_none() && visual.look.as_ref().is_some_and(|look| look.glow.is_none() && look.transparency <= 0.0);
        visual.base = visual.settled.is_some().then_some(NaniteBase { shape: state.shape, transform: base_transform, cast_shadow: state.cast_shadow, visible, shown: shown_base, batchable: batch_base });
        visual.batchable = visual
            .look
            .as_ref()
            .filter(|_| batch_base && (super::batches::batchable_shape(state.shape) || geometry.is_some()))
            .map(|look| Member {
                shape: state.shape,
                transform: target,
                color: tint.unwrap_or(look.color).to_bevy().to_linear().to_f32_array(),
                shadow: state.cast_shadow,
                geometry: geometry.clone(),
                casts,
                hidden: culled,
            });
        if visual.settled.is_some() {
            renderer.unsettled.remove(&key);
            let feed = crate::instance::changes::RENDER;
            crate::instance::changes::watch(instance, feed);
            for child in instance.children() {
                crate::instance::changes::watch(&child, feed);
            }
            if let Some(material) = state.material.upgrade() {
                crate::instance::changes::watch(&material, feed);
            }
            if let Some(union) = &union {
                crate::instance::changes::watch(union, feed);
            }
            if visual.batchable.is_some() && visual.batch.is_none() {
                renderer.cold.push_back((renderer.frame + super::batches::COLD_FRAMES, key));
            }
        } else {
            renderer.unsettled.insert(key);
        }
    }
    renderer.overlays.retain(|key, overlay| {
        let keep = seen_overlays.contains(key);
        if !keep {
            commands.entity(overlay.entity).despawn();
            shaded.remove(&overlay.material);
        }
        keep
    });
    crate::memory::shrink_map(&mut renderer.overlays);
    if sweep {
        renderer.swept = Some(scope);
        let looks = &mut renderer.looks;
        let batches = &mut renderer.batches;
        let unsettled = &mut renderer.unsettled;
        renderer.visuals.retain(|key, visual| {
            let keep = seen.contains(key);
            if !keep {
                if let Some((batch_key, _)) = visual.batch {
                    batches.forget(batch_key, *key);
                }
                unsettled.remove(key);
                if let Some(instance) = visual.instance.upgrade() {
                    crate::instance::changes::unwatch(&instance, crate::instance::changes::RENDER);
                }
                commands.entity(visual.entity).despawn();
                if let (Some(look), Some(material)) = (&visual.look, &visual.material) {
                    looks.release(look, material, &mut materials);
                }
                if let Some(handle) = &visual.shaded {
                    shaded.remove(handle);
                }
            }
            keep
        });
        crate::memory::shrink_map(&mut renderer.visuals);
    }
    if renderer.batches.is_empty() {
        return;
    }
    let material = match &renderer.batch_material {
        Some((_, handle)) => handle.clone(),
        None => {
            let look = batch_look();
            let handle = renderer.looks.acquire(&look, &mut materials);
            renderer.batch_material = Some((look, handle.clone()));
            handle
        }
    };
    for (batch_key, part, membership) in renderer.batches.update(&mut commands, &mut meshes, &material) {
        let Some(visual) = renderer.visuals.get_mut(&part) else {
            continue;
        };
        match (visual.batch, membership) {
            (Some((current, Membership::Joining)), Some(Membership::Drawn)) if current == batch_key => {
                visual.batch = Some((batch_key, Membership::Drawn));
                if let Ok((_, mut visibility, _)) = entities.get_mut(visual.entity) {
                    *visibility = Visibility::Hidden;
                }
                if visual.shown {
                    commands.entity(visual.entity).insert(BatchedPart);
                }
            }
            (Some((current, Membership::Leaving)), None) if current == batch_key => {
                visual.batch = None;
                if let Ok((_, mut visibility, _)) = entities.get_mut(visual.entity) {
                    *visibility = if visual.shown { Visibility::Inherited } else { Visibility::Hidden };
                }
                commands.entity(visual.entity).remove::<BatchedPart>();
            }
            _ => {}
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn restyle(
    key: usize,
    visual: &mut Visual,
    lod: Option<CellLod>,
    nanite: &mut NaniteAssets,
    batches: &mut Batches,
    shapes: &ShapeMeshes,
    meshes: &mut Assets<Mesh>,
    entities: &mut Query<(&mut Transform, &mut Visibility, &mut Mesh3d), With<PartVisual>>,
    commands: &mut Commands,
) -> bool {
    let Some(base) = visual.base else {
        return false;
    };
    let choice = choose(base.shape, &base.transform, lod.as_ref());
    let (handle, geometry) = match choice.key {
        Some(variant) => nanite.variant(variant, meshes),
        None => (shapes.get(base.shape), None),
    };
    let batchable = base.batchable && (super::batches::batchable_shape(base.shape) || geometry.is_some());
    if batchable != visual.batchable.is_some() {
        return false;
    }
    let Ok((mut current, mut visibility, mut mesh)) = entities.get_mut(visual.entity) else {
        return false;
    };
    let mut transform = base.transform;
    if let Some(rotation) = choice.rotation {
        transform.rotation = rotation;
    }
    let culled = base.visible && lod.is_some_and(|lod| lod.culled);
    let shown = base.shown && !culled;
    let casts = lod.is_none_or(|lod| lod.casts);
    let shadow = base.cast_shadow && casts;
    let desired = if shown && visual.batch.is_none() { Visibility::Inherited } else { Visibility::Hidden };
    if *current != transform {
        *current = transform;
    }
    if *visibility != desired {
        *visibility = desired;
    }
    if mesh.0 != handle {
        mesh.0 = handle;
    }
    if visual.shadow != Some(shadow) {
        let mut entity = commands.entity(visual.entity);
        if shadow {
            entity.remove::<NotShadowCaster>();
        } else {
            entity.insert(NotShadowCaster);
        }
        visual.shadow = Some(shadow);
    }
    visual.shown = shown;
    if let Some(member) = visual.batchable.as_mut() {
        member.transform = transform;
        member.geometry = geometry;
        member.casts = casts;
        member.hidden = culled;
    }
    if let (Some((batch_key, membership)), Some(member)) = (visual.batch, visual.batchable.as_ref())
        && membership != Membership::Leaving
    {
        batches.restyle(batch_key, key, member.clone());
        if membership == Membership::Drawn {
            if shown {
                commands.entity(visual.entity).insert(BatchedPart);
            } else {
                commands.entity(visual.entity).remove::<BatchedPart>();
            }
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn look(color: Color3) -> Look {
        Look { color, transparency: 0.0, surface: None, textures: Textures::default(), glow: None, repeat: 1.0, mesh_mapping: false, authored_base: false }
    }

    #[test]
    fn parts_with_the_same_look_share_one_material() {
        let mut materials = Assets::<PartMaterial>::default();
        let mut looks = LookMaterials::default();
        let red = look(Color3::new(1.0, 0.0, 0.0));
        let blue = look(Color3::new(0.0, 0.0, 1.0));
        let handles: Vec<Handle<PartMaterial>> = (0..1000).map(|index| looks.acquire(if index % 2 == 0 { &red } else { &blue }, &mut materials)).collect();
        assert_eq!(looks.count(), 2);
        assert_eq!(materials.len(), 2);
        assert_eq!(handles[0], handles[2]);
        assert_ne!(handles[0], handles[1]);
        for (index, handle) in handles.iter().enumerate().skip(2) {
            looks.release(if index % 2 == 0 { &red } else { &blue }, handle, &mut materials);
        }
        assert_eq!(looks.count(), 2);
        looks.release(&red, &handles[0], &mut materials);
        assert_eq!(looks.count(), 1);
        assert_eq!(materials.len(), 1);
        looks.release(&blue, &handles[1], &mut materials);
        assert_eq!(looks.count(), 0);
        assert_eq!(materials.len(), 0);
    }
}
