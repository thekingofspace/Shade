use std::collections::{HashMap, HashSet};
use std::f32::consts::FRAC_PI_2;
use std::path::{Path, PathBuf};

use bevy::asset::RenderAssetUsages;
use bevy::light::NotShadowCaster;
use bevy::mesh::UvChannel;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;

use super::ActiveGame;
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
    fn get(&mut self, source: TiledSource, scale: Vec3, root: Option<&Path>, meshes: &mut Assets<Mesh>) -> Option<Handle<Mesh>> {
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
            TiledSource::Model(mesh_id) => {
                if !self.pending.contains(&key) && self.pending.len() < MAX_TILED_JOBS {
                    let data = crate::mesh::registered_mesh(mesh_id).or_else(|| {
                        let (path, name) = crate::mesh::split_mesh_id(mesh_id);
                        let model = crate::mesh::request(&root?.join(path))?;
                        crate::mesh::resolve_mesh(&model, name)
                    });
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

struct Visual {
    entity: Entity,
    layer: Option<usize>,
    material: Handle<PartMaterial>,
    look: Option<Look>,
    shadow: Option<bool>,
    shaded: Option<Handle<ShadMaterial>>,
    shaded_state: Option<ShadState>,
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
        slots[slot] = map_path(root, path).and_then(|path| textures.get(TextureKey::Image { path, srgb: true }));
    }
    slots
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
    ShadState {
        shader: compiled.id,
        uniform: ShadUniform {
            color: Vec4::new(color.red, color.green, color.blue, alpha),
            surface: Vec4::new(roughness, metalness, 0.0, 0.0),
            emissive,
            params: shader_parameters(compiled, look.surface.as_ref().map(|surface| &surface.parameters)),
        },
        textures: shader_textures(compiled, look.surface.as_ref().map(|surface| &surface.textures), textures, root),
        blend: alpha < 1.0 || compiled.transparent,
    }
}

fn overlay_state(compiled: &CompiledShader, shadable: &ShadableState, textures: &mut TextureCache, root: &Path) -> ShadState {
    let color = shadable.color.to_bevy().to_linear();
    ShadState {
        shader: compiled.id,
        uniform: ShadUniform {
            color: Vec4::new(color.red, color.green, color.blue, 1.0 - shadable.transparency),
            surface: Vec4::new(0.5, 0.0, 0.0, 0.0),
            emissive: Vec4::ZERO,
            params: shader_parameters(compiled, Some(&shadable.parameters)),
        },
        textures: shader_textures(compiled, Some(&shadable.textures), textures, root),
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

#[derive(Resource, Default)]
pub struct PartRenderer {
    visuals: HashMap<usize, Visual>,
    overlays: HashMap<usize, Overlay>,
    meshes: Option<ShapeMeshes>,
    models: ModelMeshes,
    tiled: TiledMeshes,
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

fn with_tangents(mesh: Mesh) -> Mesh {
    match mesh.clone().with_generated_tangents() {
        Ok(mesh) => mesh,
        Err(_) => mesh,
    }
}

fn shape_mesh(shape: PartShape) -> Mesh {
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
                    .descendants()
                    .into_iter()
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
    let parts = game.0.as_ref().map(collect).unwrap_or_default();
    let root = project.as_ref().map(|project| project.vfs.root().to_path_buf());
    let mut seen = HashSet::with_capacity(parts.len());
    let mut seen_overlays = HashSet::new();
    let renderer = &mut *renderer;
    renderer.models.sweep(&mut meshes);
    renderer.tiled.sweep(&mut meshes);
    let shape_meshes = renderer.meshes.as_ref().expect("meshes created above");
    let model_meshes = &mut renderer.models;
    let tiled_meshes = &mut renderer.tiled;
    let overlays = &mut renderer.overlays;
    for (part, visible) in parts {
        let key = part.ptr_id();
        seen.insert(key);
        let mut state = part.read(Clone::clone);
        if let Some(union) = crate::instance::parts::union_ancestor(crate::instance::ClassHandle::instance(&part))
            && let Some((color, use_part_color)) = union.with_state(|union: &BasePartState| (union.color, union.use_part_color))
            && use_part_color
        {
            state.color = color;
        }
        let visual = renderer.visuals.entry(key).or_insert_with(|| {
            let material = materials.add(part_material(StandardMaterial::default()));
            let entity = commands
                .spawn((
                    PartVisual(part.clone()),
                    Mesh3d(shape_meshes.get(state.shape)),
                    MeshMaterial3d(material.clone()),
                    Transform::default(),
                    Visibility::default(),
                ))
                .id();
            Visual { entity, layer: None, material, look: None, shadow: None, shaded: None, shaded_state: None }
        });
        let layer = super::viewport_frames::layer_for(crate::instance::ClassHandle::instance(&part));
        if visual.layer != layer {
            match layer {
                Some(layer) => commands.entity(visual.entity).insert(bevy::camera::visibility::RenderLayers::from_layers(&[layer])),
                None => commands.entity(visual.entity).remove::<bevy::camera::visibility::RenderLayers>(),
            };
            visual.layer = layer;
        }
        let is_mesh = !state.mesh_id.is_empty() && crate::instance::ClassHandle::instance(&part).is_a("MeshPart");
        let model_mesh = if is_mesh { model_meshes.get(&state.mesh_id, root.as_deref(), &mut meshes) } else { None };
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
        let shown = visible && state.transparency < 1.0 && (!is_mesh || model_mesh.is_some());
        let texture_id = if is_mesh { Some(state.texture_id.clone()).filter(|id| !id.is_empty()) } else { None };
        let mesh_texture = texture_id.and_then(|id| map_path(root.as_deref()?, &id)).and_then(|path| textures.get(TextureKey::Image { path, srgb: true }));
        let surface = state.material().and_then(|material| material.with_state(|surface: &MaterialState| surface.clone()));
        let texture = crate::instance::ClassHandle::instance(&part)
            .find_first_child_of_class("Texture")
            .and_then(|texture| texture.with_state(|texture: &TextureState| texture.clone()));
        let mut resolved = match &texture {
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
        let mut placement: Option<(Transform, Handle<Mesh>)> = None;
        if let Ok((mut transform, mut visibility, mut mesh)) = entities.get_mut(visual.entity) {
            let mut target = state.cframe.to_transform();
            target.scale = match &model_mesh {
                Some((_, native, _)) => state.size.to_vec3() / native.max(Vec3::splat(0.0001)),
                None => scale_for(&state),
            };
            if *transform != target {
                *transform = target;
            }
            let desired = if shown { Visibility::Inherited } else { Visibility::Hidden };
            if *visibility != desired {
                *visibility = desired;
            }
            let (source, base) = match &model_mesh {
                Some((handle, _, _)) => (TiledSource::Model(state.mesh_id.clone()), handle.clone()),
                None => (TiledSource::Shape(state.shape), shape_meshes.get(state.shape)),
            };
            let chosen = if textured { tiled_meshes.get(source, target.scale, root.as_deref(), &mut meshes).unwrap_or(base) } else { base };
            if mesh.0 != chosen {
                mesh.0 = chosen.clone();
            }
            placement = Some((target, chosen));
        }
        let shadables: Vec<(usize, ShadableState)> = crate::instance::ClassHandle::instance(&part)
            .children()
            .into_iter()
            .filter(|child| child.class_name() == "Shadable")
            .filter_map(|child| child.with_state(|shadable: &ShadableState| shadable.clone()).map(|shadable| (child.ptr_id(), shadable)))
            .collect();
        for (key, shadable) in shadables {
            let Some((placed, mesh_handle)) = placement.clone() else {
                continue;
            };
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
                    commands.entity(visual.entity).remove::<MeshMaterial3d<ShadMaterial>>().insert(MeshMaterial3d(visual.material.clone()));
                    shaded.remove(&handle);
                    visual.shaded_state = None;
                }
            }
        }
        if visual.look.as_ref() != Some(&look) {
            if let Some(mut material) = materials.get_mut(&visual.material) {
                apply_look(&mut material.base, &look);
            }
            visual.look = Some(look);
        }
        if visual.shadow != Some(state.cast_shadow) {
            let mut entity = commands.entity(visual.entity);
            if state.cast_shadow {
                entity.remove::<NotShadowCaster>();
            } else {
                entity.insert(NotShadowCaster);
            }
            visual.shadow = Some(state.cast_shadow);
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
    renderer.visuals.retain(|key, visual| {
        let keep = seen.contains(key);
        if !keep {
            commands.entity(visual.entity).despawn();
            materials.remove(&visual.material);
            if let Some(handle) = &visual.shaded {
                shaded.remove(handle);
            }
        }
        keep
    });
}
