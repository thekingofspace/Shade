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
use super::shad::{ShadMaterial, ShadPart, ShadParts, ShadUniform, ShaderGraphs};
use super::shadow_dither::{PartMaterial, part_material};
use super::textures::{MapKind, TextureCache, TextureKey};
use crate::shading::CompiledShader;
use crate::datatypes::Color3;
use crate::enums::PartShape;
use crate::enums::{MaterialPattern, TextureMapping};
use crate::instance::parts::{BasePartState, MaterialState};
use crate::instance::shadable::ShadableState;
use crate::instance::texture::TextureState;
use crate::shading::parameters::{ShaderParameters, ShaderTextures, values_for};
use crate::instance::{BasePart, Instance};
use crate::overlap_box::LayerKey;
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
    mapping: TextureMapping,
    pattern: MaterialPattern,
    authored_base: bool,
    clip: Option<LayerKey>,
    instanced: bool,
}

fn shared_transparency(transparency: f32) -> f32 {
    if 1.0 - transparency < 1.0 { 0.5 } else { transparency }
}

fn instanced_look(look: Look) -> Look {
    Look {
        color: Color3::WHITE,
        transparency: shared_transparency(look.transparency),
        surface: look.surface.map(|surface| MaterialState { color: Color3::WHITE, ..surface }),
        instanced: true,
        ..look
    }
}

fn instanceable(look: &Look) -> bool {
    let color = surface_color(look);
    let unit = |value: f32| (0.0..=1.0).contains(&value);
    unit(color.r) && unit(color.g) && unit(color.b) && look.surface.as_ref().is_none_or(|surface| surface.emits() || surface.glow <= 0.0)
}

const GLOW_TAG: u32 = 1 << 30;
const GLOW_STEPS: f32 = 1000.0;
const PLACE_SHIFT: u32 = 16;
const PLACE_OFFSET: u32 = 0xFFF;
const PLACE_QUARTER: u32 = 0x3000;

fn placement_bits(seed: u32, offset: bool, rotation: bool) -> u32 {
    let mut bits = 0;
    if offset {
        bits |= seed & PLACE_OFFSET;
    }
    if rotation {
        bits |= seed & PLACE_QUARTER;
    }
    bits << PLACE_SHIFT
}

fn tiled_maps(look: &Look) -> bool {
    let textures = &look.textures;
    look.mapping != TextureMapping::Mesh
        && ((textures.base.is_some() && !look.authored_base)
            || textures.normal.is_some()
            || textures.metal_roughness.is_some()
            || textures.depth.is_some()
            || textures.occlusion.is_some()
            || textures.emissive.is_some())
}

fn organic(look: &Look) -> bool {
    look.pattern == MaterialPattern::Organic && tiled_maps(look)
}

fn glow_tag(glow: f32) -> u32 {
    GLOW_TAG | ((glow.clamp(0.0, 10.0) * GLOW_STEPS).round() as u32 & 0xFFFF)
}

fn part_tint(surface: Option<&MaterialState>, part: Color3) -> Color3 {
    match surface.map(|surface| surface.color_mode) {
        Some(crate::enums::MaterialColorMode::Replace) => Color3::WHITE,
        _ => part,
    }
}

fn surface_color(look: &Look) -> Color3 {
    let tint = look.surface.as_ref().map(|surface| surface.color).unwrap_or(Color3::WHITE);
    Color3::new(look.color.r * tint.r, look.color.g * tint.g, look.color.b * tint.b)
}

fn emissive_light(surface: &MaterialState, base: Color3) -> LinearRgba {
    if surface.emits() {
        surface.emissive.to_bevy().to_linear() * crate::instance::parts::emissive_luminance(surface.emissive_strength)
    } else if surface.glow > 0.0 {
        base.to_bevy().to_linear() * surface.glow.min(1.0)
    } else {
        LinearRgba::BLACK
    }
}

fn glow_of(look: &Look) -> f32 {
    match &look.surface {
        Some(surface) if look.transparency <= 0.0 => surface.glow.max(0.0),
        _ => 0.0,
    }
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
        let latest = &self.latest;
        self.entries.retain(|key, entry| {
            let own = 1 + usize::from(latest.get(&key.0) == Some(&entry.handle));
            let keep = frame.saturating_sub(entry.last_used) < MESH_EVICT_FRAMES || held_elsewhere(&entry.handle, own);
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
    shaded: Option<(ShadState, Handle<ShadMaterial>)>,
    slot: u32,
    settled: Option<Settled>,
    settled_frame: u64,
    shown: bool,
    batchable: Option<Member>,
    batch: Option<(BatchKey, Membership)>,
    base: Option<NaniteBase>,
    tint: Option<Color3>,
    tag: u32,
    cold: bool,
    tint_slot: u32,
}

type RevisionStamp = Option<(crate::instance::WeakInstance, u64)>;

#[derive(Clone, Copy, PartialEq)]
struct Manager {
    enabled: bool,
    brightness: u32,
    transmission: bool,
    triplanar: bool,
    organic: bool,
    glow: bool,
}

impl Manager {
    fn of(manager: &crate::instance::lighting::LightManagerState) -> Self {
        Self {
            enabled: manager.enabled,
            brightness: manager.brightness.to_bits(),
            transmission: manager.transmission_enabled,
            triplanar: manager.triplanar_mapping_enabled,
            organic: manager.organic_patterns_enabled,
            glow: manager.glow_enabled,
        }
    }
}

struct RenderKey {
    size: crate::datatypes::Vector3,
    color: Color3,
    transparency: f32,
    cast_shadow: bool,
    material: crate::instance::WeakInstance,
    shape: PartShape,
    mesh_id: String,
    texture_id: String,
    mesh_size: crate::datatypes::Vector3,
}

impl RenderKey {
    fn of(state: &BasePartState) -> Self {
        Self {
            size: state.size,
            color: state.color,
            transparency: state.transparency,
            cast_shadow: state.cast_shadow,
            material: state.material.clone(),
            shape: state.shape,
            mesh_id: state.mesh_id.clone(),
            texture_id: state.texture_id.clone(),
            mesh_size: state.mesh_size,
        }
    }

    fn matches(&self, state: &BasePartState) -> bool {
        self.transparency == state.transparency && self.matches_apart_from_transparency(state)
    }

    fn matches_apart_from_transparency(&self, state: &BasePartState) -> bool {
        self.size == state.size
            && self.color == state.color
            && self.cast_shadow == state.cast_shadow
            && self.material == state.material
            && self.shape == state.shape
            && self.mesh_id == state.mesh_id
            && self.texture_id == state.texture_id
            && self.mesh_size == state.mesh_size
    }
}

struct Settled {
    structure: u64,
    layers: u64,
    revision: u64,
    children: u64,
    layer: Option<usize>,
    union: RevisionStamp,
    material: RevisionStamp,
    visible: bool,
    manager: Manager,
    lod: Option<CellLod>,
    clip: Option<LayerKey>,
    style: u64,
    key: RenderKey,
    scale: Vec3,
    movable: bool,
    shaders: Option<u64>,
}

enum Check {
    Holds,
    Moved(crate::datatypes::CFrame, Option<f32>),
    Stale,
}

fn blended(transparency: f32) -> bool {
    1.0 - transparency < 1.0 && transparency < 1.0
}

fn clip_key(instance: &Instance) -> Option<LayerKey> {
    crate::overlap_box::part_key(instance)
}

fn stamp_holds(stamp: &RevisionStamp) -> bool {
    stamp.as_ref().is_none_or(|(weak, revision)| weak.upgrade().is_some_and(|instance| instance.revision() == *revision))
}

impl Settled {
    #[allow(clippy::too_many_arguments)]
    fn check(&mut self, part: &BasePart, structure: u64, layers: u64, visible: bool, manager: Manager, style: u64, shaders: u64) -> Check {
        let instance = crate::instance::ClassHandle::instance(part);
        if self.visible != visible
            || self.manager != manager
            || self.shaders.is_some_and(|revision| revision != shaders)
            || self.children != instance.children_revision()
            || !stamp_holds(&self.material)
            || !stamp_holds(&self.union)
        {
            return Check::Stale;
        }
        if self.structure != structure || self.layers != layers || self.style != style {
            let union = crate::instance::parts::union_ancestor(instance).map(|union| union.downgrade());
            if super::viewport_frames::layer_for(instance) != self.layer || union != self.union.as_ref().map(|(weak, _)| weak.clone()) || clip_key(instance) != self.clip {
                return Check::Stale;
            }
            self.structure = structure;
            self.layers = layers;
            self.style = style;
        }
        let revision = instance.revision();
        if self.revision == revision {
            return Check::Holds;
        }
        if !self.movable {
            return Check::Stale;
        }
        let moved = part.read(|state| {
            if self.key.matches(state) {
                Some((state.cframe, None))
            } else if self.key.matches_apart_from_transparency(state) {
                Some((state.cframe, Some(state.transparency)))
            } else {
                None
            }
        });
        match moved {
            Some((cframe, faded)) => {
                self.revision = revision;
                Check::Moved(cframe, faded)
            }
            None => Check::Stale,
        }
    }
}

#[derive(Clone, PartialEq)]
struct ShadState {
    shader: u64,
    uniform: ShadUniform,
    textures: [Option<Handle<Image>>; 4],
    blend: bool,
    triplanar: bool,
    organic: bool,
}

fn shad_hash(state: &ShadState) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    state.shader.hash(&mut hasher);
    let uniform = &state.uniform;
    for vector in [uniform.color, uniform.surface, uniform.emissive, uniform.extra].iter().chain(uniform.params.iter()) {
        vector.to_array().map(f32::to_bits).hash(&mut hasher);
    }
    for texture in &state.textures {
        texture.as_ref().map(Handle::id).hash(&mut hasher);
    }
    (state.blend, state.triplanar, state.organic).hash(&mut hasher);
    hasher.finish()
}

fn linear_part(color: Color3, alpha: f32, data: Vec4) -> ShadPart {
    let linear = color.to_bevy().to_linear();
    ShadPart { color: Vec4::new(linear.red, linear.green, linear.blue, alpha), data }
}

pub(super) fn shader_textures(compiled: &CompiledShader, overrides: Option<&ShaderTextures>, textures: &mut TextureCache, root: &Path) -> [Option<Handle<Image>>; 4] {
    shader_textures_with(compiled, overrides, &|_| None, textures, root)
}

pub(super) fn shader_textures_with(
    compiled: &CompiledShader,
    overrides: Option<&ShaderTextures>,
    fallback: &dyn Fn(&str) -> Option<(String, MapKind)>,
    textures: &mut TextureCache,
    root: &Path,
) -> [Option<Handle<Image>>; 4] {
    let mut slots: [Option<Handle<Image>>; 4] = Default::default();
    for (slot, path) in compiled.textures.iter().enumerate().take(4) {
        let name = compiled.texture_names.get(slot).filter(|name| !name.is_empty());
        let (path, kind) = match name.and_then(|name| overrides?.get(name)) {
            Some(path) => (path.clone(), MapKind::Color),
            None => name.and_then(|name| fallback(name)).unwrap_or_else(|| (path.clone(), MapKind::Color)),
        };
        slots[slot] = if path.starts_with(crate::editable::image::PREFIX) {
            super::editable_images::lookup(&path).map(|(handle, _)| handle)
        } else {
            map_path(root, &path).and_then(|path| textures.get(kind.key(path)))
        };
    }
    slots
}

fn shader_textures_ready(compiled: &CompiledShader, overrides: Option<&ShaderTextures>, fallback: &dyn Fn(&str) -> Option<(String, MapKind)>, images: &[Option<Handle<Image>>; 4]) -> bool {
    compiled.textures.iter().enumerate().take(4).all(|(slot, path)| {
        let name = compiled.texture_names.get(slot).filter(|name| !name.is_empty());
        let path = match name.and_then(|name| overrides?.get(name)) {
            Some(path) => path.clone(),
            None => name.and_then(|name| fallback(name)).map(|(path, _)| path).unwrap_or_else(|| path.clone()),
        };
        path.trim().is_empty() || images[slot].is_some()
    })
}

pub(super) fn texture_mask(textures: &[Option<Handle<Image>>; 4]) -> f32 {
    textures.iter().enumerate().filter(|(_, texture)| texture.is_some()).map(|(slot, _)| 1u32 << slot).sum::<u32>() as f32
}

pub(super) fn shader_parameters(compiled: &CompiledShader, set: Option<&ShaderParameters>) -> [Vec4; crate::shading::parameters::MAX_PARAMETERS] {
    values_for(&compiled.parameters, set).map(Vec4::from_array)
}

fn map_fallback(maps: Option<&MaterialState>, name: &str) -> Option<(String, MapKind)> {
    let maps = maps?;
    let (path, kind) = match name {
        "ColorMap" => (&maps.color_map, MapKind::Color),
        "NormalMap" => (&maps.normal_map, MapKind::Normal),
        "RoughnessMap" => (&maps.roughness_map, MapKind::Linear),
        "MetalnessMap" => (&maps.metalness_map, MapKind::Linear),
        "EmissiveMap" => (&maps.emissive_map, MapKind::Color),
        "OcclusionMap" => (&maps.occlusion_map, MapKind::Linear),
        "HeightMap" => (&maps.height_map, MapKind::Linear),
        _ => return None,
    };
    let path = path.trim();
    (!path.is_empty()).then(|| (path.to_string(), kind))
}

const MAP_COLOR: u32 = 0;
const MAP_NORMAL: u32 = 1;
const MAP_METAL_ROUGHNESS: u32 = 2;
const MAP_EMISSIVE: u32 = 3;
const MAP_OCCLUSION: u32 = 4;
const MAP_HAS_ROUGHNESS: u32 = 1 << 15;
const MAP_HAS_METALNESS: u32 = 1 << 16;
const MAP_MESH_UVS: u32 = 1 << 17;
const MAP_COLOR_MESH_UVS: u32 = 1 << 18;

fn place_base_maps(images: &mut [Option<Handle<Image>>; 4], declared: usize, look: &Look, maps: Option<&MaterialState>) -> u32 {
    let mut code = 0u32;
    let mut free = (declared.min(crate::shading::MAX_TEXTURES)..crate::shading::MAX_TEXTURES).filter(|slot| images[*slot].is_none()).collect::<Vec<_>>().into_iter();
    let textures = &look.textures;
    for (map, texture) in [(MAP_COLOR, &textures.base), (MAP_NORMAL, &textures.normal), (MAP_METAL_ROUGHNESS, &textures.metal_roughness), (MAP_EMISSIVE, &textures.emissive), (MAP_OCCLUSION, &textures.occlusion)] {
        let Some(texture) = texture else {
            continue;
        };
        let Some(slot) = free.next() else {
            break;
        };
        images[slot] = Some(texture.clone());
        code |= (slot as u32 + 1) << (map * 3);
        if map == MAP_METAL_ROUGHNESS {
            let has = |path: Option<&String>| path.is_some_and(|path| !path.trim().is_empty());
            if has(maps.map(|maps| &maps.roughness_map)) {
                code |= MAP_HAS_ROUGHNESS;
            }
            if has(maps.map(|maps| &maps.metalness_map)) {
                code |= MAP_HAS_METALNESS;
            }
        }
    }
    if look.mapping == TextureMapping::Mesh {
        code |= MAP_MESH_UVS;
    }
    if look.authored_base {
        code |= MAP_COLOR_MESH_UVS;
    }
    code
}

fn shad_state(compiled: &CompiledShader, look: &Look, maps: Option<&MaterialState>, place: u32, viewport: bool, textures: &mut TextureCache, root: &Path) -> (ShadState, ShadPart) {
    let alpha = 1.0 - look.transparency;
    let (roughness, metalness, emissive) = match &look.surface {
        Some(surface) if surface.emits() => {
            let emissive = emissive_light(surface, Color3::WHITE);
            (surface.roughness, surface.metalness, Vec4::new(emissive.red, emissive.green, emissive.blue, 0.0))
        }
        Some(surface) if surface.glow > 0.0 => (surface.roughness, surface.metalness, Vec4::new(0.0, 0.0, 0.0, surface.glow.min(1.0))),
        Some(surface) => (surface.roughness, surface.metalness, Vec4::ZERO),
        None => (0.5, 0.0, Vec4::ZERO),
    };
    let fallback = |name: &str| map_fallback(maps, name);
    let mut images = shader_textures_with(compiled, look.surface.as_ref().map(|surface| &surface.textures), &fallback, textures, root);
    let mask = texture_mask(&images);
    let code = place_base_maps(&mut images, compiled.textures.len(), look, maps);
    let glow = if viewport { 0.0 } else { glow_of(look) };
    let state = ShadState {
        shader: compiled.id,
        uniform: ShadUniform {
            color: Vec4::ONE,
            surface: Vec4::new(roughness, metalness, 0.0, mask),
            emissive,
            extra: Vec4::new(code as f32, look.repeat.max(0.0001), 0.0, super::overlap_box::encode_key(look.clip)),
            params: shader_parameters(compiled, look.surface.as_ref().map(|surface| &surface.parameters)),
        },
        textures: images,
        blend: alpha < 1.0 || compiled.transparent,
        triplanar: look.mapping == TextureMapping::Triplanar && look.textures.any(),
        organic: organic(look),
    };
    (state, linear_part(surface_color(look), alpha, Vec4::new((place >> PLACE_SHIFT) as f32, glow, 0.0, 0.0)))
}

fn overlay_state(compiled: &CompiledShader, shadable: &ShadableState, textures: &mut TextureCache, root: &Path, clip: Option<LayerKey>) -> (ShadState, ShadPart) {
    let images = shader_textures(compiled, Some(&shadable.textures), textures, root);
    let state = ShadState {
        shader: compiled.id,
        uniform: ShadUniform {
            color: Vec4::ONE,
            surface: Vec4::new(0.5, 0.0, 0.0, texture_mask(&images)),
            emissive: Vec4::ZERO,
            extra: Vec4::new(0.0, 0.0, 0.0, super::overlap_box::encode_key(clip)),
            params: shader_parameters(compiled, Some(&shadable.parameters)),
        },
        textures: images,
        blend: true,
        triplanar: false,
        organic: false,
    };
    (state, linear_part(shadable.color, 1.0 - shadable.transparency, Vec4::ZERO))
}

#[derive(Component)]
pub struct ShadableVisual;

struct Overlay {
    entity: Entity,
    layer: Option<usize>,
    material: Handle<ShadMaterial>,
    state: ShadState,
    slot: u32,
}

fn shad_material(state: &ShadState) -> ShadMaterial {
    let mut material = ShadMaterial {
        uniform: state.uniform,
        texture_0: None,
        texture_1: None,
        texture_2: None,
        texture_3: None,
        foam: Some(super::water::FOAM_MAP),
        overlap_data: super::overlap_box::OVERLAP_DATA,
        parts: super::shad::SHAD_PARTS,
        shader: state.shader,
        alpha_mode: match (state.blend, state.uniform.extra.w > 0.0) {
            (true, _) => AlphaMode::Blend,
            (false, true) => AlphaMode::Mask(0.0),
            (false, false) => AlphaMode::Opaque,
        },
        triplanar: state.triplanar,
        organic: state.organic,
    };
    material.set_textures(state.textures.clone());
    material
}

struct Shared<K, M: Asset> {
    key: K,
    handle: Handle<M>,
    users: usize,
}

struct SharedMaterials<K, M: Asset> {
    buckets: HashMap<u64, Vec<Shared<K, M>>>,
}

impl<K, M: Asset> Default for SharedMaterials<K, M> {
    fn default() -> Self {
        Self { buckets: HashMap::new() }
    }
}

impl<K: PartialEq + Clone, M: Asset> SharedMaterials<K, M> {
    fn share(&mut self, hash: u64, key: &K, materials: &mut Assets<M>, make: impl FnOnce() -> M) -> Handle<M> {
        let bucket = self.buckets.entry(hash).or_default();
        if let Some(shared) = bucket.iter_mut().find(|shared| shared.key == *key) {
            shared.users += 1;
            return shared.handle.clone();
        }
        let handle = materials.add(make());
        bucket.push(Shared { key: key.clone(), handle: handle.clone(), users: 1 });
        handle
    }

    fn unshare(&mut self, hash: u64, handle: &Handle<M>, materials: &mut Assets<M>) {
        let Some(bucket) = self.buckets.get_mut(&hash) else {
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
            self.buckets.remove(&hash);
        }
    }

    #[cfg(test)]
    fn count(&self) -> usize {
        self.buckets.values().map(Vec::len).sum()
    }
}

type LookMaterials = SharedMaterials<Look, PartMaterial>;
type ShadLooks = SharedMaterials<ShadState, ShadMaterial>;

fn look_hash(look: &Look) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    for value in [look.color.r, look.color.g, look.color.b, look.transparency, look.repeat] {
        value.to_bits().hash(&mut hasher);
    }
    look.mapping.hash(&mut hasher);
    look.pattern.hash(&mut hasher);
    look.authored_base.hash(&mut hasher);
    look.clip.hash(&mut hasher);
    look.instanced.hash(&mut hasher);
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

fn look_material(look: &Look) -> PartMaterial {
    let mut material = part_material(StandardMaterial::default());
    apply_look(&mut material.base, look);
    material.extension.triplanar = look.mapping == TextureMapping::Triplanar && look.textures.any();
    material.extension.organic = organic(look);
    material.extension.instanced = look.instanced;
    if look.clip.is_some() {
        material.extension.overlap = true;
        material.extension.overlap_key = super::overlap_box::key_vector(look.clip);
        if material.base.alpha_mode == AlphaMode::Opaque {
            material.base.alpha_mode = AlphaMode::Mask(0.0);
        }
    }
    material
}

impl LookMaterials {
    fn acquire(&mut self, look: &Look, materials: &mut Assets<PartMaterial>) -> Handle<PartMaterial> {
        self.share(look_hash(look), look, materials, || look_material(look))
    }

    fn release(&mut self, look: &Look, handle: &Handle<PartMaterial>, materials: &mut Assets<PartMaterial>) {
        self.unshare(look_hash(look), handle, materials);
    }
}

impl ShadLooks {
    fn acquire(&mut self, state: &ShadState, materials: &mut Assets<ShadMaterial>) -> Handle<ShadMaterial> {
        self.share(shad_hash(state), state, materials, || shad_material(state))
    }

    fn release(&mut self, state: &ShadState, handle: &Handle<ShadMaterial>, materials: &mut Assets<ShadMaterial>) {
        self.unshare(shad_hash(state), handle, materials);
    }
}

struct PartTints(ShadParts);

impl Default for PartTints {
    fn default() -> Self {
        Self(ShadParts::for_buffer(super::shadow_dither::PART_DATA))
    }
}

#[derive(Resource, Default)]
pub struct PartRenderer {
    looks: LookMaterials,
    shads: ShadLooks,
    parts: ShadParts,
    tints: PartTints,
    visuals: HashMap<usize, Visual>,
    overlays: HashMap<usize, Overlay>,
    meshes: Option<ShapeMeshes>,
    models: ModelMeshes,
    tiled: TiledMeshes,
    tracker: super::part_tracking::PartTracker,
    batches: Batches,
    batch_materials: HashMap<Option<LayerKey>, (Look, Handle<PartMaterial>)>,
    frame: u64,
    unsettled: HashSet<usize>,
    cold: std::collections::BinaryHeap<std::cmp::Reverse<(u64, usize)>>,
    manager: Option<Manager>,
    nanite: NaniteAssets,
    glowing: HashSet<usize>,
    overlap_style: u64,
}

fn batch_look(clip: Option<LayerKey>) -> Look {
    Look { color: Color3::WHITE, transparency: 0.0, surface: None, textures: Textures::default(), glow: None, repeat: 1.0, mapping: TextureMapping::Tiled, pattern: MaterialPattern::Regular, authored_base: false, clip, instanced: false }
}

impl PartRenderer {
    pub fn visual_entity(&self, part: usize) -> Option<Entity> {
        self.visuals.get(&part).map(|visual| visual.entity)
    }

    pub fn glowing(&self) -> bool {
        !self.glowing.is_empty() || super::overlap_box::edge_glow_active()
    }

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
        let mapping = texture.as_ref().map(|texture| texture.mapping).or_else(|| surface.as_ref().map(|surface| surface.mapping)).unwrap_or(TextureMapping::Tiled);
        if (resolved.any() || mesh_texture.is_some()) && mapping != TextureMapping::Triplanar {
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
            let maps = texture.as_ref().map(texture_surface).unwrap_or_else(|| surface.clone());
            let fallback = |name: &str| map_fallback(Some(&maps), name);
            result = result.and(prepare_shader_with(graphs, shaders, textures, root, &surface.shader, Some(&surface.textures), &fallback));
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
    colored: bool,
}

struct MeshJob {
    id: String,
    source: usize,
    mesh: Mesh,
    size: Vec3,
    texture: Option<String>,
    colored: bool,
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

pub(super) fn held_elsewhere<A: Asset>(handle: &Handle<A>, own: usize) -> bool {
    match handle {
        Handle::Strong(strong) => std::sync::Arc::strong_count(strong) > own,
        Handle::Uuid(..) => false,
    }
}

impl ModelMeshes {
    fn build(&mut self, mesh_id: &str, data: std::sync::Arc<crate::mesh::MeshData>) {
        self.pending.insert(mesh_id.to_string());
        let sender = self.sender.clone();
        let id = mesh_id.to_string();
        crate::tasks::spawn_blocking(move || {
            let mesh = data.to_bevy();
            let _ = sender.send(MeshJob { id, source: std::sync::Arc::as_ptr(&data) as usize, mesh, size: data.size, texture: data.texture.clone(), colored: data.colors.is_some() });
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

    fn colored(&self, mesh_id: &str) -> bool {
        self.loaded.get(mesh_id).is_some_and(|entry| entry.colored)
    }

    fn poll(&mut self, meshes: &mut Assets<Mesh>) {
        for job in self.receiver.try_iter() {
            self.pending.remove(&job.id);
            match self.loaded.get_mut(&job.id) {
                Some(entry) => {
                    entry.source = job.source;
                    entry.size = job.size;
                    entry.texture = job.texture;
                    entry.colored = job.colored;
                    if let Some(mut mesh) = meshes.get_mut(&entry.handle) {
                        *mesh = job.mesh;
                    }
                }
                None => {
                    let handle = meshes.add(job.mesh);
                    self.loaded.insert(job.id, LoadedMesh { handle, size: job.size, texture: job.texture, last_used: self.frame, source: job.source, colored: job.colored });
                }
            }
        }
    }

    fn sweep(&mut self, meshes: &mut Assets<Mesh>) {
        self.poll(meshes);
        self.frame += 1;
        let frame = self.frame;
        self.loaded.retain(|_, entry| {
            let keep = frame.saturating_sub(entry.last_used) < MESH_EVICT_FRAMES || held_elsewhere(&entry.handle, 1);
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
    prepare_shader_with(graphs, shaders, textures, root, shader, overrides, &|_| None)
}

fn prepare_shader_with(
    graphs: &mut ShaderGraphs,
    shaders: &mut Assets<bevy::shader::Shader>,
    textures: &mut TextureCache,
    root: Option<&Path>,
    shader: &str,
    overrides: Option<&ShaderTextures>,
    fallback: &dyn Fn(&str) -> Option<(String, MapKind)>,
) -> ItemState {
    let Some(root) = root else {
        return ItemState::Failed;
    };
    let Some(path) = map_path(root, shader) else {
        return ItemState::Ready;
    };
    match graphs.get(&path, Some(root), shaders) {
        Some(compiled) => {
            let (misses, failures) = (textures.misses(), textures.failures());
            let _ = shader_textures_with(&compiled, overrides, fallback, textures, root);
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

fn resolve_complete(cache: &mut TextureCache, root: Option<&Path>, surface: &MaterialState) -> (Textures, bool) {
    let textures = resolve_textures(cache, root, surface);
    let wanted = |path: &str| !path.trim().is_empty();
    let complete = (!wanted(&surface.color_map) || textures.base.is_some())
        && (!wanted(&surface.normal_map) || textures.normal.is_some())
        && (!wanted(&surface.occlusion_map) || textures.occlusion.is_some())
        && (!wanted(&surface.emissive_map) || textures.emissive.is_some())
        && (!wanted(&surface.height_map) || textures.depth.is_some())
        && (!(wanted(&surface.roughness_map) || wanted(&surface.metalness_map)) || textures.metal_roughness.is_some());
    (textures, complete)
}

fn resolve_textures(cache: &mut TextureCache, root: Option<&Path>, surface: &MaterialState) -> Textures {
    let Some(root) = root else {
        return Textures::default();
    };
    let mut image = |path: &str, kind: MapKind| map_path(root, path).and_then(|path| cache.get(kind.key(path)));
    let base = image(&surface.color_map, MapKind::Color);
    let normal = image(&surface.normal_map, MapKind::Normal);
    let occlusion = image(&surface.occlusion_map, MapKind::Linear);
    let emissive = image(&surface.emissive_map, MapKind::Color);
    let depth = map_path(root, &surface.height_map).and_then(|path| cache.get(TextureKey::Height { path }));
    let roughness = map_path(root, &surface.roughness_map);
    let metalness = map_path(root, &surface.metalness_map);
    let metal_roughness = (roughness.is_some() || metalness.is_some())
        .then(|| cache.get(TextureKey::MetalRoughness { roughness, metalness }))
        .flatten();
    Textures { base, normal, metal_roughness, depth, occlusion, emissive }
}

fn apply_look(material: &mut StandardMaterial, look: &Look) {
    let color = surface_color(look);
    let alpha = 1.0 - look.transparency;
    material.base_color = color.to_bevy_alpha(if look.instanced { 1.0 } else { alpha });
    let transmission = look.surface.as_ref().map(|surface| surface.transmission.clamp(0.0, 1.0)).unwrap_or(0.0);
    material.alpha_mode = if alpha < 1.0 {
        AlphaMode::Blend
    } else if transmission > 0.0 {
        AlphaMode::Mask(0.0)
    } else {
        AlphaMode::Opaque
    };
    match &look.surface {
        Some(surface) => {
            material.perceptual_roughness = surface.roughness;
            material.metallic = surface.metalness;
            material.emissive = emissive_light(surface, color);
            material.parallax_depth_scale = surface.height_scale;
            material.specular_transmission = transmission;
            material.ior = surface.ior.clamp(1.0, 3.0);
            material.thickness = surface.thickness.max(0.0);
            material.attenuation_color = surface.attenuation_color.to_bevy();
            material.attenuation_distance = if surface.attenuation_distance > 0.0 { surface.attenuation_distance } else { f32::INFINITY };
        }
        None => {
            material.perceptual_roughness = 0.5;
            material.metallic = 0.0;
            material.emissive = LinearRgba::BLACK;
            material.specular_transmission = 0.0;
            material.ior = 1.5;
            material.thickness = 0.0;
            material.attenuation_color = Color::WHITE;
            material.attenuation_distance = f32::INFINITY;
        }
    }
    if let Some((glow, strength)) = look.glow {
        material.emissive = glow.to_bevy().to_linear() * (strength * GLOW_NITS) + material.emissive;
    }
    let tiled_channel = if look.mapping == TextureMapping::Mesh { UvChannel::Uv1 } else { UvChannel::Uv0 };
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
    mut buffers: ResMut<Assets<bevy::render::storage::ShaderBuffer>>,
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
    let renderer = &mut *renderer;
    let tracked = renderer.tracker.sync(game.0.as_ref(), layers);
    let structure = renderer.tracker.epoch();
    let sweep = tracked.resynced;
    for key in &tracked.removed {
        if let Some(visual) = renderer.visuals.remove(key) {
            release_visual(*key, visual, &mut renderer.looks, &mut renderer.batches, &mut renderer.unsettled, &mut renderer.glowing, &mut renderer.shads, &mut renderer.parts, &mut renderer.tints.0, &mut commands, &mut materials, &mut shaded);
        }
    }
    for key in &tracked.moved {
        if let Some(settled) = renderer.visuals.get_mut(key).and_then(|visual| visual.settled.as_mut()) {
            settled.structure = u64::MAX;
        }
    }
    let root = project.as_ref().map(|project| project.vfs.root().to_path_buf());
    let mut seen_overlays = HashSet::new();
    let manager = Manager::of(&environment.manager);
    let shader_revision = graphs.revision().wrapping_add(super::editable_images::generation().wrapping_mul(0x9E37_79B9_7F4A_7C15));
    let changed = crate::instance::changes::drain(crate::instance::changes::RENDER);
    let mut table = crate::nanite::table();
    let relevelled = table.take_changed();
    let overlap_style = if crate::overlap_box::active() { crate::overlap_box::snapshot().style } else { 0 };
    let mut full = sweep || renderer.manager != Some(manager) || renderer.overlap_style != overlap_style;
    renderer.manager = Some(manager);
    renderer.overlap_style = overlap_style;
    let mut work: Vec<usize> = Vec::new();
    if !full {
        let tracker = &renderer.tracker;
        for instance in &changed {
            let key = instance.ptr_id();
            if tracker.contains(key) {
                work.push(key);
            } else if let Some(parent) = instance.parent().filter(|parent| tracker.contains(parent.ptr_id())) {
                work.push(parent.ptr_id());
            } else if instance.class_name() == "Union" {
                work.extend(instance.cached_descendants().iter().map(Instance::ptr_id).filter(|key| tracker.contains(*key)));
            } else if instance.is_a("Material") {
                full = true;
                break;
            }
        }
    }
    if full {
        work = renderer.tracker.keys();
    } else {
        work.extend(tracked.moved.iter().copied());
        work.extend(tracked.parents.iter().copied());
        work.extend(renderer.unsettled.iter().copied());
        while let Some(&std::cmp::Reverse((due, key))) = renderer.cold.peek()
            && due <= renderer.frame
        {
            renderer.cold.pop();
            if let Some(visual) = renderer.visuals.get_mut(&key) {
                visual.cold = false;
            }
            work.push(key);
        }
        work.extend(relevelled.iter().copied());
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
    let shads = &mut renderer.shads;
    let slots = &mut renderer.parts;
    for key in work {
        let Some((part, visible)) = renderer.tracker.get(key).cloned() else {
            continue;
        };
        let part = &part;
        let settled_lod = table.lod(key);
        if let Some(visual) = renderer.visuals.get_mut(&key)
            && let Some(settled) = visual.settled.as_mut()
        {
            match settled.check(part, structure, layers, visible, manager, overlap_style, shader_revision) {
                Check::Holds => {
                    let current = settled.lod == settled_lod;
                    if current || restyle(key, visual, settled_lod, nanite, &mut renderer.batches, shape_meshes, &mut meshes, &mut entities, &mut commands) {
                        if let Some(settled) = visual.settled.as_mut() {
                            settled.lod = settled_lod;
                        }
                        if visual.batch.is_none()
                            && let Some(member) = &visual.batchable
                        {
                            if renderer.frame >= visual.settled_frame + super::batches::COLD_FRAMES {
                                let batch_key = BatchKey::of(member);
                                visual.batch = Some((batch_key, renderer.batches.join(batch_key, key, member.clone())));
                            } else if !visual.cold {
                                renderer.cold.push(std::cmp::Reverse((visual.settled_frame + super::batches::COLD_FRAMES, key)));
                                visual.cold = true;
                            }
                        }
                        continue;
                    }
                }
                Check::Moved(cframe, faded)
                    if visual.batch.is_none()
                        && settled.lod.is_none()
                        && settled_lod.is_none()
                        && !table.contains(key)
                        && faded.is_none_or(|transparency| visual.tint_slot != 0 && blended(settled.key.transparency) && blended(transparency)) =>
                {
                    if let Some(transparency) = faded {
                        if let Some(mut entry) = renderer.tints.0.get(visual.tint_slot) {
                            entry.color.w = 1.0 - transparency;
                            renderer.tints.0.set(visual.tint_slot, entry);
                        }
                        settled.key.transparency = transparency;
                    }
                    let mut transform = cframe.to_transform();
                    transform.scale = settled.scale;
                    if let Ok((mut current, _, _)) = entities.get_mut(visual.entity)
                        && *current != transform
                    {
                        *current = transform;
                    }
                    if let Some(member) = visual.batchable.as_mut() {
                        member.transform = transform;
                    }
                    if let Some(base) = visual.base.as_mut() {
                        base.transform = transform;
                    }
                    visual.settled_frame = renderer.frame;
                    if visual.batchable.is_some() && !visual.cold {
                        renderer.cold.push(std::cmp::Reverse((renderer.frame + super::batches::COLD_FRAMES, key)));
                        visual.cold = true;
                    }
                    continue;
                }
                _ => {}
            }
            visual.settled = None;
        }
        let part = part.clone();
        let instance = crate::instance::ClassHandle::instance(&part);
        let revision = instance.revision();
        let children = instance.children_revision();
        let layer = super::viewport_frames::layer_for(instance);
        let clip = clip_key(instance);
        let union = crate::instance::parts::union_ancestor(instance);
        let union_stamp = union.as_ref().map(|union| (union.downgrade(), union.revision()));
        let mut state = part.read(Clone::clone);
        let render_key = RenderKey::of(&state);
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
                slot: 0,
                settled: None,
                settled_frame: 0,
                shown: false,
                batchable: None,
                batch: None,
                base: None,
                tint: None,
                tag: 0,
                cold: false,
                tint_slot: 0,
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
        let wants_mesh_texture = texture_id.is_some();
        let mesh_texture = texture_id.and_then(|id| map_path(root.as_deref()?, &id)).and_then(|path| textures.get(TextureKey::Image { path, srgb: true }));
        let surface = state.material().and_then(|material| material.with_state(|surface: &MaterialState| surface.clone())).map(|mut surface| {
            if !environment.manager.transmission_enabled {
                surface.transmission = 0.0;
            }
            surface
        });
        let texture = crate::instance::ClassHandle::instance(&part)
            .find_first_child_of_class("Texture")
            .and_then(|texture| texture.with_state(|texture: &TextureState| texture.clone()));
        let (mut resolved, maps_complete) = match &texture {
            _ if stripped => (Textures::default(), true),
            Some(texture) => resolve_complete(&mut textures, root.as_deref(), &texture_surface(texture)),
            None => surface.as_ref().map(|surface| resolve_complete(&mut textures, root.as_deref(), surface)).unwrap_or((Textures::default(), true)),
        };
        let mesh_texture_complete = !wants_mesh_texture || mesh_texture.is_some();
        let authored_base = resolved.base.is_none() && mesh_texture.is_some();
        if resolved.base.is_none() {
            resolved.base = mesh_texture;
        }
        let repeat = texture.as_ref().map(|texture| texture.repeat).or_else(|| surface.as_ref().map(|surface| surface.repeat)).unwrap_or(1.0);
        let mapping = match texture.as_ref().map(|texture| texture.mapping).or_else(|| surface.as_ref().map(|surface| surface.mapping)).unwrap_or(TextureMapping::Tiled) {
            TextureMapping::Triplanar if !environment.manager.triplanar_mapping_enabled => TextureMapping::Tiled,
            mapping => mapping,
        };
        let pattern = match texture.as_ref().map(|texture| texture.pattern).or_else(|| surface.as_ref().map(|surface| surface.pattern)).unwrap_or(MaterialPattern::Regular) {
            _ if !environment.manager.organic_patterns_enabled => MaterialPattern::Regular,
            pattern => pattern,
        };
        let (random_offset, random_rotation) = texture
            .as_ref()
            .map(|texture| (texture.random_offset, texture.random_rotation))
            .or_else(|| surface.as_ref().map(|surface| (surface.random_offset, surface.random_rotation)))
            .unwrap_or((true, false));
        let tint = texture.as_ref().map(|texture| texture.color).unwrap_or(Color3::WHITE);
        let part_color = part_tint(surface.as_ref(), state.color);
        let color = Color3::new(part_color.r * tint.r, part_color.g * tint.g, part_color.b * tint.b);
        let textured = resolved.any();
        let tiles = textured && mapping != TextureMapping::Triplanar;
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
        let lod_complete = match (&model_mesh, lod.and_then(|lod| lod.mesh_detail())) {
            (Some(_), Some(detail)) => lod_mesh.as_ref().is_some_and(|found| found.detail == detail),
            _ => true,
        };
        let desired = if shown && visual.batch.is_none() { Visibility::Inherited } else { Visibility::Hidden };
        let (source, base) = match (&model_mesh, &lod_mesh) {
            (Some(_), Some(found)) => (TiledSource::Lod(state.mesh_id.clone(), found.detail), found.handle.clone()),
            (Some((handle, _, _)), None) => (TiledSource::Model(state.mesh_id.clone()), handle.clone()),
            (None, _) => (TiledSource::Shape(state.shape), variant.unwrap_or_else(|| shape_meshes.get(state.shape))),
        };
        let first_source = tiles.then(|| source.clone());
        let chosen = if tiles {
            let lod_data = lod_mesh.as_ref().map(|found| &found.data);
            tiled_meshes
                .get(source, target.scale, root.as_deref(), &mut meshes, lod_data)
                .or_else(|| lod_mesh.as_ref().and_then(|_| tiled_meshes.get(TiledSource::Model(state.mesh_id.clone()), target.scale, root.as_deref(), &mut meshes, None)))
                .unwrap_or(base)
        } else {
            base
        };
        let tiles_complete = first_source.is_none_or(|first| tiled_meshes.ready(&first, target.scale));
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
            let (desired, instance_data) = overlay_state(&compiled, &shadable, &mut textures, root, clip);
            let overlay = overlays.entry(key).or_insert_with(|| {
                let material = shads.acquire(&desired, &mut shaded);
                let slot = slots.allocate(instance_data);
                let entity = commands
                    .spawn((ShadableVisual, Mesh3d(mesh_handle.clone()), MeshMaterial3d(material.clone()), bevy::mesh::MeshTag::new(slot), target, desired_visibility, NotShadowCaster))
                    .id();
                Overlay { entity, layer: None, material, state: desired.clone(), slot }
            });
            slots.set(overlay.slot, instance_data);
            if overlay.layer != layer {
                match layer {
                    Some(layer) => commands.entity(overlay.entity).insert(bevy::camera::visibility::RenderLayers::from_layers(&[layer])),
                    None => commands.entity(overlay.entity).remove::<bevy::camera::visibility::RenderLayers>(),
                };
                overlay.layer = layer;
            }
            if overlay.state != desired {
                let handle = shads.acquire(&desired, &mut shaded);
                shads.release(&overlay.state, &overlay.material, &mut shaded);
                commands.entity(overlay.entity).insert(MeshMaterial3d(handle.clone()));
                overlay.material = handle;
                overlay.state = desired;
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
        let maps = texture.as_ref().map(texture_surface).or_else(|| surface.clone());
        let look = Look { color, transparency: state.transparency, surface, textures: resolved, glow, repeat, mapping, pattern, authored_base, clip, instanced: false };
        let place = if tiled_maps(&look) { placement_bits(instance.seed(), random_offset, random_rotation) } else { 0 };
        let graph = look
            .surface
            .as_ref()
            .filter(|_| !stripped)
            .and_then(|surface| map_path(root.as_deref()?, &surface.shader))
            .and_then(|path| graphs.get(&path, root.as_deref(), &mut shaders));
        let mut shader_ready = false;
        match (graph, root.as_deref()) {
            (Some(compiled), Some(root)) => {
                let (desired, mut instance_data) = shad_state(&compiled, &look, maps.as_ref(), place, layer.is_some(), &mut textures, root);
                shader_ready = shader_textures_ready(&compiled, look.surface.as_ref().map(|surface| &surface.textures), &|name| map_fallback(maps.as_ref(), name), &desired.textures);
                if !environment.manager.glow_enabled {
                    instance_data.data.y = 0.0;
                }
                if visual.slot == 0 {
                    visual.slot = slots.allocate(instance_data);
                } else {
                    slots.set(visual.slot, instance_data);
                }
                match &visual.shaded {
                    Some((state, _)) if *state == desired => {}
                    _ => {
                        let handle = shads.acquire(&desired, &mut shaded);
                        let mut entity = commands.entity(visual.entity);
                        match visual.shaded.take() {
                            Some((state, previous)) => shads.release(&state, &previous, &mut shaded),
                            None => {
                                entity.remove::<MeshMaterial3d<PartMaterial>>();
                            }
                        }
                        entity.insert(MeshMaterial3d(handle.clone()));
                        visual.shaded = Some((desired, handle));
                    }
                }
            }
            _ => {
                if let Some((state, handle)) = visual.shaded.take() {
                    let mut entity = commands.entity(visual.entity);
                    entity.remove::<MeshMaterial3d<ShadMaterial>>();
                    if let Some(material) = &visual.material {
                        entity.insert(MeshMaterial3d(material.clone()));
                    }
                    shads.release(&state, &handle, &mut shaded);
                }
                slots.release(visual.slot);
                visual.slot = 0;
            }
        }
        let tint = (look.surface.is_none() && !look.textures.any()).then_some(look.color);
        let alpha = 1.0 - look.transparency;
        let instanced = visual.shaded.is_none()
            && match tint {
                Some(_) => alpha < 1.0,
                None => !(is_mesh && model_meshes.colored(&state.mesh_id)) && instanceable(&look),
            };
        let part_color = instanced.then(|| surface_color(&look));
        let look = match tint {
            Some(_) if instanced => Look { color: Color3::WHITE, transparency: shared_transparency(look.transparency), instanced: true, ..look },
            Some(_) => Look { color: Color3::WHITE, ..look },
            None if instanced => instanced_look(look),
            None => look,
        };
        let glowing = if environment.manager.glow_enabled { glow_of(&look) } else { 0.0 };
        let classic_tag = place | if glowing > 0.0 && layer.is_none() { glow_tag(glowing) } else { 0 };
        match part_color {
            Some(color) => {
                let split = |tag: u32| ((tag & 0xFFFF) as f32, (tag >> 16) as f32);
                let (place_low, place_high) = split(classic_tag);
                let entry = match tint {
                    Some(tint) => {
                        let (tint_low, tint_high) = split(super::shadow_dither::color_tag(tint));
                        ShadPart { color: Vec4::new(1.0, 1.0, 1.0, alpha), data: Vec4::new(place_low, place_high, tint_low, tint_high) }
                    }
                    None => linear_part(color, alpha, Vec4::new(place_low, place_high, 0.0, 0.0)),
                };
                if visual.tint_slot == 0 {
                    visual.tint_slot = renderer.tints.0.allocate(entry);
                } else {
                    renderer.tints.0.set(visual.tint_slot, entry);
                }
            }
            None => {
                renderer.tints.0.release(visual.tint_slot);
                visual.tint_slot = 0;
            }
        }
        let tag = match tint {
            _ if instanced => visual.tint_slot,
            Some(color) => super::shadow_dither::color_tag(color),
            None if visual.shaded.is_some() => visual.slot,
            None => classic_tag,
        };
        if glowing > 0.0 && shown && layer.is_none() {
            renderer.glowing.insert(key);
        } else {
            renderer.glowing.remove(&key);
        }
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
        let editable = is_mesh && state.mesh_id.starts_with(crate::editable::mesh::PREFIX);
        let complete = !(editable && model_meshes.pending.contains(&state.mesh_id)) && (!is_mesh || stripped || model_mesh.is_some()) && lod_complete && maps_complete && mesh_texture_complete && tiles_complete;
        let shader_free = visual.look.as_ref().is_none_or(|look| look.surface.as_ref().is_none_or(|surface| surface.shader.trim().is_empty()));
        let resident = spawned && complete && shadable_count == 0 && ((shader_free && visual.shaded.is_none()) || (visual.shaded.is_some() && shader_ready));
        let classic = resident && plain && visual.look.as_ref().is_some_and(|look| look.surface.is_none());
        let movable = !editable && lod.is_none() && !table.contains(key) && choice.rotation.is_none();
        visual.settled = resident.then(|| Settled {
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
            clip,
            style: overlap_style,
            key: render_key,
            scale: target.scale,
            movable,
            shaders: (!shader_free).then_some(shader_revision),
        });
        visual.shown = shown;
        visual.settled_frame = renderer.frame;
        let batch_base = classic && shown_base && layer.is_none() && visual.look.as_ref().is_some_and(|look| look.glow.is_none() && look.transparency <= 0.0);
        visual.base = classic.then_some(NaniteBase { shape: state.shape, transform: base_transform, cast_shadow: state.cast_shadow, visible, shown: shown_base, batchable: batch_base });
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
                clip,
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
            if visual.batchable.is_some() && visual.batch.is_none() && !visual.cold {
                renderer.cold.push(std::cmp::Reverse((renderer.frame + super::batches::COLD_FRAMES, key)));
                visual.cold = true;
            }
        } else {
            renderer.unsettled.insert(key);
        }
    }
    let shads = &mut renderer.shads;
    let slots = &mut renderer.parts;
    renderer.overlays.retain(|key, overlay| {
        let keep = seen_overlays.contains(key);
        if !keep {
            commands.entity(overlay.entity).despawn();
            shads.release(&overlay.state, &overlay.material, &mut shaded);
            slots.release(overlay.slot);
        }
        keep
    });
    crate::memory::shrink_map(&mut renderer.overlays);
    if sweep {
        let stale: Vec<usize> = renderer.visuals.keys().copied().filter(|key| !renderer.tracker.contains(*key)).collect();
        for key in stale {
            if let Some(visual) = renderer.visuals.remove(&key) {
                release_visual(key, visual, &mut renderer.looks, &mut renderer.batches, &mut renderer.unsettled, &mut renderer.glowing, &mut renderer.shads, &mut renderer.parts, &mut renderer.tints.0, &mut commands, &mut materials, &mut shaded);
            }
        }
    }
    if sweep || !tracked.removed.is_empty() {
        crate::memory::shrink_map(&mut renderer.visuals);
    }
    renderer.parts.upload(&mut buffers);
    renderer.tints.0.upload(&mut buffers);
    if !renderer.batches.busy() {
        return;
    }
    let used = renderer.batches.clips();
    let stale: Vec<Option<LayerKey>> = renderer.batch_materials.keys().filter(|clip| !used.contains(clip)).copied().collect();
    for clip in stale {
        if let Some((look, handle)) = renderer.batch_materials.remove(&clip) {
            renderer.looks.release(&look, &handle, &mut materials);
        }
    }
    if renderer.batches.is_empty() {
        return;
    }
    for clip in used {
        if !renderer.batch_materials.contains_key(&clip) {
            let look = batch_look(clip);
            let handle = renderer.looks.acquire(&look, &mut materials);
            renderer.batch_materials.insert(clip, (look, handle));
        }
    }
    let handles: HashMap<Option<LayerKey>, Handle<PartMaterial>> = renderer.batch_materials.iter().map(|(clip, (_, handle))| (*clip, handle.clone())).collect();
    let fallback = handles.get(&None).cloned().unwrap_or_default();
    let pick = |clip: Option<LayerKey>| handles.get(&clip).cloned().unwrap_or_else(|| fallback.clone());
    for (batch_key, part, membership) in renderer.batches.update(&mut commands, &mut meshes, &pick) {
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
fn release_visual(
    key: usize,
    visual: Visual,
    looks: &mut LookMaterials,
    batches: &mut Batches,
    unsettled: &mut HashSet<usize>,
    glowing: &mut HashSet<usize>,
    shads: &mut ShadLooks,
    slots: &mut ShadParts,
    tints: &mut ShadParts,
    commands: &mut Commands,
    materials: &mut Assets<PartMaterial>,
    shaded: &mut Assets<ShadMaterial>,
) {
    glowing.remove(&key);
    if let Some((batch_key, _)) = visual.batch {
        batches.forget(batch_key, key);
    }
    unsettled.remove(&key);
    if let Some(instance) = visual.instance.upgrade() {
        crate::instance::changes::unwatch(&instance, crate::instance::changes::RENDER);
    }
    commands.entity(visual.entity).despawn();
    if let (Some(look), Some(material)) = (&visual.look, &visual.material) {
        looks.release(look, material, materials);
    }
    if let Some((state, handle)) = &visual.shaded {
        shads.release(state, handle, shaded);
    }
    slots.release(visual.slot);
    tints.release(visual.tint_slot);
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
        Look { color, transparency: 0.0, surface: None, textures: Textures::default(), glow: None, repeat: 1.0, mapping: TextureMapping::Tiled, pattern: MaterialPattern::Regular, authored_base: false, clip: None, instanced: false }
    }

    fn decode_placement(tag: u32) -> Option<(f32, f32, u32)> {
        let active = tag & 0x8000_0000 == 0 && tag & 0x3FFF_0000 != 0;
        active.then(|| (((tag >> 16) & 63) as f32 / 64.0, ((tag >> 22) & 63) as f32 / 64.0, (tag >> 28) & 3))
    }

    fn textured(pattern: MaterialPattern, mapping: TextureMapping) -> Look {
        let mut images = Assets::<Image>::default();
        let textures = Textures { base: Some(images.add(Image::default())), normal: Some(images.add(Image::default())), ..Textures::default() };
        Look { textures, pattern, mapping, ..surfaced(MaterialState::default()) }
    }

    fn surface(update: impl FnOnce(&mut MaterialState)) -> MaterialState {
        let mut state = MaterialState::default();
        update(&mut state);
        state
    }

    fn surfaced(state: MaterialState) -> Look {
        Look { surface: Some(state), ..look(Color3::WHITE) }
    }

    #[test]
    fn new_material_options_are_part_of_look_sharing() {
        let mut materials = Assets::<PartMaterial>::default();
        let mut looks = LookMaterials::default();
        let variants = [
            surfaced(MaterialState::default()),
            Look { mapping: TextureMapping::Triplanar, ..surfaced(MaterialState::default()) },
            surfaced(surface(|state| state.transmission = 0.8)),
            surfaced(surface(|state| state.ior = 1.33)),
            surfaced(surface(|state| state.thickness = 2.0)),
            surfaced(surface(|state| state.attenuation_distance = 4.0)),
            surfaced(surface(|state| state.glow = 2.0)),
            surfaced(surface(|state| state.color_mode = crate::enums::MaterialColorMode::Replace)),
            surfaced(surface(|state| state.mapping = TextureMapping::Triplanar)),
            surfaced(surface(|state| state.pattern = MaterialPattern::Organic)),
            surfaced(surface(|state| state.random_offset = false)),
            surfaced(surface(|state| state.random_rotation = true)),
            Look { pattern: MaterialPattern::Organic, ..surfaced(MaterialState::default()) },
        ];
        let handles: Vec<Handle<PartMaterial>> = variants.iter().map(|look| looks.acquire(look, &mut materials)).collect();
        assert_eq!(looks.count(), variants.len());
        for (look, handle) in variants.iter().zip(&handles) {
            assert_eq!(&looks.acquire(look, &mut materials), handle);
        }
        assert_eq!(looks.count(), variants.len());
    }

    #[test]
    fn replace_mode_ignores_the_part_color() {
        let replace = surface(|state| {
            state.color_mode = crate::enums::MaterialColorMode::Replace;
            state.color = Color3::new(0.2, 0.4, 0.6);
        });
        let red = part_tint(Some(&replace), Color3::new(1.0, 0.0, 0.0));
        let blue = part_tint(Some(&replace), Color3::new(0.0, 0.0, 1.0));
        assert_eq!(red, blue);
        assert_eq!(surface_color(&Look { color: red, ..surfaced(replace.clone()) }), Color3::new(0.2, 0.4, 0.6));
        let mut materials = Assets::<PartMaterial>::default();
        let mut looks = LookMaterials::default();
        let first = looks.acquire(&Look { color: red, ..surfaced(replace.clone()) }, &mut materials);
        let second = looks.acquire(&Look { color: blue, ..surfaced(replace) }, &mut materials);
        assert_eq!(first, second);
        let multiply = surface(|state| state.color = Color3::new(0.5, 0.5, 0.5));
        let tinted = Look { color: part_tint(Some(&multiply), Color3::new(1.0, 0.0, 0.0)), ..surfaced(multiply) };
        assert_eq!(surface_color(&tinted), Color3::new(0.5, 0.0, 0.0));
        assert_eq!(part_tint(None, Color3::new(1.0, 0.0, 0.0)), Color3::new(1.0, 0.0, 0.0));
    }

    #[test]
    fn transmission_reaches_the_standard_material() {
        let mut material = StandardMaterial::default();
        apply_look(&mut material, &surfaced(surface(|state| {
            state.transmission = 0.9;
            state.ior = 1.33;
            state.thickness = 1.5;
            state.attenuation_color = Color3::new(0.2, 0.8, 0.4);
        })));
        assert_eq!(material.specular_transmission, 0.9);
        assert_eq!(material.ior, 1.33);
        assert_eq!(material.thickness, 1.5);
        assert!(material.attenuation_distance.is_infinite());
        assert!(matches!(material.alpha_mode, AlphaMode::Mask(cutoff) if cutoff == 0.0));
        apply_look(&mut material, &Look { transparency: 0.5, ..surfaced(surface(|state| {
            state.transmission = 0.9;
            state.attenuation_distance = 3.0;
        })) });
        assert_eq!(material.alpha_mode, AlphaMode::Blend);
        assert_eq!(material.attenuation_distance, 3.0);
        apply_look(&mut material, &look(Color3::WHITE));
        assert_eq!((material.specular_transmission, material.alpha_mode), (0.0, AlphaMode::Opaque));
    }

    #[test]
    fn emissive_strength_is_linear_when_small_and_compressed_when_large() {
        use crate::instance::parts::emissive_luminance;
        assert_eq!(emissive_luminance(0.0), 0.0);
        assert_eq!(emissive_luminance(-3.0), 0.0);
        for strength in [1.0f32, 2.0, 4.0, 6.0] {
            assert!((emissive_luminance(strength) - strength).abs() / strength < 0.025, "{strength}");
        }
        assert!((emissive_luminance(1000.0) - 200.0).abs() < 0.01);
        let mut previous = 0.0;
        for step in 1..=1000 {
            let value = emissive_luminance(step as f32);
            assert!(value > previous);
            previous = value;
        }
        let lava = surface(|state| {
            state.emissive = Color3::new(1.0, 0.5, 0.0);
            state.emissive_strength = 4.0;
            state.glow = 2.0;
        });
        let light = emissive_light(&lava, Color3::new(0.1, 0.1, 0.1));
        assert!((light.red - 3.94).abs() < 0.01 && light.blue == 0.0);
        let neon = surface(|state| state.glow = 0.5);
        let light = emissive_light(&neon, Color3::new(1.0, 0.0, 0.0));
        assert_eq!((light.red, light.green), (0.5, 0.0));
    }

    #[test]
    fn glow_tags_stay_clear_of_color_tags() {
        let tag = glow_tag(2.5);
        assert_eq!(tag & 0xC000_0000, GLOW_TAG);
        assert_eq!(tag & 0xFFFF, 2500);
        assert_eq!(glow_tag(50.0) & 0xFFFF, 10000);
        assert_ne!(super::super::shadow_dither::color_tag(Color3::new(1.0, 1.0, 1.0)) & (1 << 31), 0);
        assert_eq!(glow_of(&Look { transparency: 0.5, ..surfaced(surface(|state| state.glow = 3.0)) }), 0.0);
        assert_eq!(glow_of(&surfaced(surface(|state| state.glow = 3.0))), 3.0);
        assert_eq!(glow_of(&look(Color3::WHITE)), 0.0);
    }

    #[test]
    fn base_maps_take_the_free_shader_slots() {
        let mut images = Assets::<Image>::default();
        let mut handle = || Some(images.add(Image::default()));
        let textures = Textures { base: handle(), normal: handle(), metal_roughness: handle(), emissive: handle(), occlusion: handle(), depth: None };
        let look = Look { textures, ..surfaced(MaterialState::default()) };
        let maps = surface(|state| state.roughness_map = String::from("rough.png"));
        let mut slots: [Option<Handle<Image>>; 4] = Default::default();
        slots[0] = handle();
        let code = place_base_maps(&mut slots, 1, &look, Some(&maps));
        assert_eq!(code & 7, 2);
        assert_eq!((code >> 3) & 7, 3);
        assert_eq!((code >> 6) & 7, 4);
        assert_eq!((code >> 9) & 7, 0);
        assert_eq!(code & MAP_HAS_ROUGHNESS, MAP_HAS_ROUGHNESS);
        assert_eq!(code & MAP_HAS_METALNESS, 0);
        assert_eq!(slots[1], look.textures.base);
        assert_eq!(slots[3], look.textures.metal_roughness);
        let mut full: [Option<Handle<Image>>; 4] = Default::default();
        assert_eq!(place_base_maps(&mut full, 4, &look, None) & 0x7FFF, 0);
        let mesh = Look { mapping: TextureMapping::Mesh, authored_base: true, ..look.clone() };
        let mut empty: [Option<Handle<Image>>; 4] = Default::default();
        let code = place_base_maps(&mut empty, 0, &mesh, None);
        assert_eq!(code & (MAP_MESH_UVS | MAP_COLOR_MESH_UVS), MAP_MESH_UVS | MAP_COLOR_MESH_UVS);
        assert!(empty.iter().all(Option::is_some));
        assert!(map_fallback(Some(&maps), "RoughnessMap") == Some((String::from("rough.png"), MapKind::Linear)));
        assert!(map_fallback(Some(&maps), "ColorMap").is_none());
        assert!(map_fallback(Some(&maps), "Pattern").is_none());
    }

    #[test]
    fn placement_bits_pack_offset_and_rotation_beside_glow() {
        let seed = 0xDEAD_BEEF;
        let both = placement_bits(seed, true, true);
        assert_eq!(both & !0x3FFF_0000, 0);
        assert_eq!(both >> PLACE_SHIFT, seed & (PLACE_OFFSET | PLACE_QUARTER));
        assert_eq!(placement_bits(seed, false, false), 0);
        assert_eq!(placement_bits(seed, true, false) >> PLACE_SHIFT, seed & PLACE_OFFSET);
        assert_eq!(placement_bits(seed, false, true) >> PLACE_SHIFT, seed & PLACE_QUARTER);
        let (u, v, quarter) = decode_placement(both).unwrap();
        assert_eq!(u, (seed & 63) as f32 / 64.0);
        assert_eq!(v, ((seed >> 6) & 63) as f32 / 64.0);
        assert_eq!(quarter, (seed >> 12) & 3);
        let glowing = both | glow_tag(2.5);
        assert_eq!(decode_placement(glowing), decode_placement(both));
        assert_eq!(glowing & 0xC000_0000, GLOW_TAG);
        assert_eq!(glowing & 0xFFFF, 2500);
        assert_eq!(decode_placement(glow_tag(2.5)), None);
        assert_eq!(decode_placement(super::super::shadow_dither::color_tag(Color3::new(1.0, 1.0, 1.0))), None);
        for seed in [0u32, 1, 63, 64, 4095, 4096, 0x3000, 0xFFFF_FFFF] {
            let bits = placement_bits(seed, true, true);
            assert_eq!(bits & (GLOW_TAG | 0x8000_0000 | 0xFFFF), 0);
            assert_eq!(decode_placement(bits | glow_tag(10.0)), decode_placement(bits));
        }
    }

    #[test]
    fn only_tiled_maps_are_placed() {
        assert!(tiled_maps(&textured(MaterialPattern::Regular, TextureMapping::Tiled)));
        assert!(tiled_maps(&textured(MaterialPattern::Regular, TextureMapping::Triplanar)));
        assert!(!tiled_maps(&textured(MaterialPattern::Regular, TextureMapping::Mesh)));
        assert!(!tiled_maps(&surfaced(MaterialState::default())));
        let mut images = Assets::<Image>::default();
        let authored = Look { textures: Textures { base: Some(images.add(Image::default())), ..Textures::default() }, authored_base: true, ..surfaced(MaterialState::default()) };
        assert!(!tiled_maps(&authored));
    }

    #[test]
    fn hundred_parts_with_one_material_share_one_part_material() {
        let mut materials = Assets::<PartMaterial>::default();
        let mut looks = LookMaterials::default();
        let brick = textured(MaterialPattern::Regular, TextureMapping::Tiled);
        let parts: Vec<Instance> = (0..100).map(|_| Instance::new("Part").unwrap()).collect();
        let handles: Vec<Handle<PartMaterial>> = parts.iter().map(|_| looks.acquire(&brick, &mut materials)).collect();
        assert_eq!(looks.count(), 1);
        assert_eq!(materials.len(), 1);
        assert!(handles.iter().all(|handle| *handle == handles[0]));
        let tags: HashSet<u32> = parts.iter().map(|part| placement_bits(part.seed(), true, false)).collect();
        assert!(tags.len() > 95);
        let organic = Look { pattern: MaterialPattern::Organic, ..brick.clone() };
        let organic_handles: Vec<Handle<PartMaterial>> = parts.iter().map(|_| looks.acquire(&organic, &mut materials)).collect();
        assert_eq!(looks.count(), 2);
        assert_eq!(materials.len(), 2);
        assert!(organic_handles.iter().all(|handle| *handle == organic_handles[0]));
    }

    #[test]
    fn regular_parts_never_get_the_organic_variant() {
        use super::super::shadow_dither::ShadowDitherKey;
        let mut materials = Assets::<PartMaterial>::default();
        let mut looks = LookMaterials::default();
        let mut key = |look: &Look| {
            let handle = looks.acquire(look, &mut materials);
            ShadowDitherKey::from(&materials.get(&handle).unwrap().extension)
        };
        let regular = key(&textured(MaterialPattern::Regular, TextureMapping::Tiled));
        assert!(!regular.organic && !regular.triplanar);
        let regular_triplanar = key(&textured(MaterialPattern::Regular, TextureMapping::Triplanar));
        assert!(!regular_triplanar.organic && regular_triplanar.triplanar);
        assert!(!key(&look(Color3::WHITE)).organic);
        assert!(!key(&Look { pattern: MaterialPattern::Organic, ..surfaced(MaterialState::default()) }).organic);
        assert!(!key(&textured(MaterialPattern::Organic, TextureMapping::Mesh)).organic);
        assert!(key(&textured(MaterialPattern::Organic, TextureMapping::Tiled)).organic);
        let both = key(&textured(MaterialPattern::Organic, TextureMapping::Triplanar));
        assert!(both.organic && both.triplanar);
    }

    #[test]
    fn textured_parts_in_many_colours_share_one_instanced_material() {
        let mut materials = Assets::<PartMaterial>::default();
        let mut looks = LookMaterials::default();
        let brick = textured(MaterialPattern::Regular, TextureMapping::Tiled);
        let handles: Vec<Handle<PartMaterial>> = (0..360)
            .map(|index| {
                let tinted = surface(|state| state.color = Color3::new(0.5, 1.0, index as f32 / 359.0));
                let look = Look { color: Color3::new(index as f32 / 359.0, 0.25, 1.0), surface: Some(tinted), ..brick.clone() };
                assert!(instanceable(&look));
                looks.acquire(&instanced_look(look), &mut materials)
            })
            .collect();
        assert_eq!(materials.len(), 1);
        assert!(handles.iter().all(|handle| *handle == handles[0]));
        let material = materials.get(&handles[0]).unwrap();
        assert!(material.extension.instanced);
        assert_eq!(material.base.base_color.to_linear(), LinearRgba::WHITE);
        assert_ne!(looks.acquire(&brick, &mut materials), handles[0]);
        assert!(!instanceable(&Look { color: Color3::new(1.5, 0.0, 0.0), ..brick.clone() }));
        assert!(!instanceable(&Look { surface: Some(surface(|state| state.glow = 1.0)), ..brick.clone() }));
        let lava = surface(|state| {
            state.glow = 1.0;
            state.emissive = Color3::new(1.0, 0.5, 0.0);
            state.emissive_strength = 2.0;
        });
        assert!(instanceable(&Look { surface: Some(lava), ..brick.clone() }));
        let faded: Vec<Handle<PartMaterial>> = (1..100).map(|index| looks.acquire(&instanced_look(Look { transparency: index as f32 / 100.0, ..brick.clone() }), &mut materials)).collect();
        assert!(faded.iter().all(|handle| *handle == faded[0]));
        let faded_material = materials.get(&faded[0]).unwrap();
        assert_eq!((faded_material.base.alpha_mode, faded_material.base.base_color.alpha()), (AlphaMode::Blend, 1.0));
        assert_eq!(materials.len(), 3);
        assert_eq!(shared_transparency(0.0), 0.0);
        assert_eq!(glow_of(&Look { transparency: shared_transparency(0.3), ..surfaced(surface(|state| state.glow = 2.0)) }), 0.0);
    }

    #[test]
    fn caches_keep_entries_that_are_still_drawn() {
        let mut meshes = Assets::<Mesh>::default();
        let handle = meshes.add(Cuboid::new(1.0, 1.0, 1.0).mesh().build());
        assert!(!held_elsewhere(&handle, 1));
        let drawn = Mesh3d(handle.clone());
        assert!(held_elsewhere(&handle, 1));
        assert!(!held_elsewhere(&handle, 2));
        drop(drawn);
        assert!(!held_elsewhere(&handle, 1));
    }

    #[test]
    fn render_keys_ignore_movement_and_physics_state() {
        let part = Instance::new("Part").unwrap().cast::<BasePart>().unwrap();
        let key = part.read(RenderKey::of);
        part.update(|state| {
            state.cframe = crate::datatypes::CFrame::from_position(4.0, 5.0, 6.0);
            state.velocity = crate::datatypes::Vector3::new(1.0, 0.0, 0.0);
            state.anchored = !state.anchored;
        });
        assert!(part.read(|state| key.matches(state)));
        part.update(|state| state.transparency = 0.4);
        assert!(part.read(|state| !key.matches(state) && key.matches_apart_from_transparency(state)));
        assert!(blended(0.4) && !blended(0.0) && !blended(1.0));
        part.update(|state| state.color = Color3::new(0.1, 0.2, 0.3));
        assert!(!part.read(|state| key.matches_apart_from_transparency(state)));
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

    const TINT_SHADER: &str = "fn surface(input: ShadeInput) -> ShadeOutput {\n    var out = shade_output(input);\n    let base = texture(\"ColorMap\", input.uv).rgb;\n    let mask = texture(\"NormalMap\", input.uv).a;\n    out.color = mix(base, input.color, mask);\n    return out;\n}\n";

    fn brick_look(color: Color3, transparency: f32) -> Look {
        let mut images = Assets::<Image>::default();
        let textures = Textures { base: Some(images.add(Image::default())), normal: Some(images.add(Image::default())), ..Textures::default() };
        let surface = surface(|state| {
            state.shader = String::from("materials/TintMask.shadcode");
            state.color_map = String::from("materials/Brick/color.png");
            state.normal_map = String::from("materials/Brick/normal.png");
            state.repeat = 0.5;
        });
        Look { color, transparency, textures, ..surfaced(surface) }
    }

    fn with_textures(mut look: Look, from: &Look) -> Look {
        look.textures = from.textures.clone();
        look
    }

    #[test]
    fn shader_parts_share_one_shad_material_per_look() {
        let compiled = crate::shading::compile_code(TINT_SHADER).unwrap();
        let mut cache = TextureCache::default();
        let mut materials = Assets::<ShadMaterial>::default();
        let mut shads = ShadLooks::default();
        let mut slots = ShadParts::default();
        let reference = brick_look(Color3::WHITE, 0.0);
        let parts: Vec<Instance> = (0..100).map(|_| Instance::new("Part").unwrap()).collect();
        let mut handles = Vec::new();
        let mut states = Vec::new();
        let mut assigned = Vec::new();
        for (index, part) in parts.iter().enumerate() {
            let look = with_textures(brick_look(Color3::new(index as f32 / 100.0, 0.5, 1.0 - index as f32 / 100.0), 0.0), &reference);
            let place = placement_bits(part.seed(), true, true);
            let (state, data) = shad_state(&compiled, &look, look.surface.as_ref(), place, false, &mut cache, Path::new("/project"));
            handles.push(shads.acquire(&state, &mut materials));
            assigned.push(slots.allocate(data));
            states.push(state);
        }
        assert_eq!(shads.count(), 1);
        assert_eq!(materials.len(), 1);
        assert!(handles.iter().all(|handle| *handle == handles[0]));
        let material = materials.get(&handles[0]).unwrap();
        assert_eq!(material.uniform.color, Vec4::ONE);
        assert_eq!(material.uniform.surface.z, 0.0);
        assert_eq!(material.parts, super::super::shad::SHAD_PARTS);
        assert_eq!(super::super::shad::ShadKey::from(material), super::super::shad::ShadKey { shader: compiled.id, instanced: true, ..Default::default() });
        let unique: HashSet<u32> = assigned.iter().copied().collect();
        assert_eq!(unique.len(), 100);
        assert!(!unique.contains(&0));
        let colors: HashSet<[u32; 4]> = assigned.iter().map(|slot| slots.get(*slot).unwrap().color.to_array().map(f32::to_bits)).collect();
        assert_eq!(colors.len(), 100);
        let translucent = with_textures(brick_look(Color3::WHITE, 0.4), &reference);
        let (blend, _) = shad_state(&compiled, &translucent, translucent.surface.as_ref(), 0, false, &mut cache, Path::new("/project"));
        let glass = with_textures(brick_look(Color3::new(1.0, 0.0, 0.0), 0.7), &reference);
        let (blend_too, _) = shad_state(&compiled, &glass, glass.surface.as_ref(), 0, false, &mut cache, Path::new("/project"));
        assert!(blend.blend && blend == blend_too);
        let blended = shads.acquire(&blend, &mut materials);
        assert_ne!(blended, handles[0]);
        assert_eq!(materials.get(&blended).unwrap().alpha_mode, AlphaMode::Blend);
        let triplanar = Look { mapping: TextureMapping::Triplanar, pattern: MaterialPattern::Organic, ..with_textures(brick_look(Color3::WHITE, 0.0), &reference) };
        let (variant, _) = shad_state(&compiled, &triplanar, triplanar.surface.as_ref(), 0, false, &mut cache, Path::new("/project"));
        let variant = shads.acquire(&variant, &mut materials);
        let key = super::super::shad::ShadKey::from(materials.get(&variant).unwrap());
        assert!(key.triplanar && key.organic && key.instanced);
        assert_eq!(shads.count(), 3);
        for (state, handle) in states.iter().zip(&handles).skip(1) {
            shads.release(state, handle, &mut materials);
        }
        assert_eq!(materials.len(), 3);
        shads.release(&states[0], &handles[0], &mut materials);
        assert_eq!(materials.len(), 2);
        assert!(materials.get(&handles[0]).is_none());
        shads.release(&blend, &blended, &mut materials);
        assert_eq!(shads.count(), 1);
    }

    #[test]
    fn per_part_shader_data_carries_color_alpha_placement_and_glow() {
        let compiled = crate::shading::compile_code(TINT_SHADER).unwrap();
        let mut cache = TextureCache::default();
        let mut look = brick_look(Color3::new(0.5, 0.25, 1.0), 0.25);
        if let Some(surface) = look.surface.as_mut() {
            surface.color = Color3::new(0.5, 1.0, 1.0);
            surface.glow = 0.5;
        }
        let place = placement_bits(0x2ABC, true, true);
        let (state, data) = shad_state(&compiled, &look, look.surface.as_ref(), place, false, &mut cache, Path::new("/project"));
        let expected = Color3::new(0.25, 0.25, 1.0).to_bevy().to_linear();
        assert!((data.color - Vec4::new(expected.red, expected.green, expected.blue, 0.75)).abs().max_element() < 1e-6, "{:?}", data.color);
        assert_eq!(data.data.x as u32, 0x2ABC & (PLACE_OFFSET | PLACE_QUARTER));
        assert_eq!(data.data.y, 0.0);
        assert_eq!(state.uniform.emissive, Vec4::new(0.0, 0.0, 0.0, 0.5));
        look.transparency = 0.0;
        let (opaque, data) = shad_state(&compiled, &look, look.surface.as_ref(), place, false, &mut cache, Path::new("/project"));
        assert_eq!(data.data.y, 0.5);
        assert_eq!(opaque.uniform.extra.z, 0.0);
        let (_, viewport) = shad_state(&compiled, &look, look.surface.as_ref(), place, true, &mut cache, Path::new("/project"));
        assert_eq!(viewport.data.y, 0.0);
        let mut slots = ShadParts::default();
        assert_eq!(slots.get(0), Some(ShadPart::DEFAULT));
        let first = slots.allocate(data);
        let second = slots.allocate(viewport);
        assert_eq!((first, second), (1, 2));
        assert_eq!(slots.get(first), Some(data));
        slots.release(first);
        slots.release(first);
        assert_eq!(slots.live(), 1);
        assert_eq!(slots.allocate(viewport), first);
        slots.release(0);
        assert_eq!(slots.get(0), Some(ShadPart::DEFAULT));
        let capacity = slots.capacity();
        let extra: Vec<u32> = (0..capacity).map(|_| slots.allocate(data)).collect();
        assert!(slots.capacity() >= capacity * 2);
        assert_eq!(slots.get(*extra.last().unwrap()), Some(data));
        let mut buffers = Assets::<bevy::render::storage::ShaderBuffer>::default();
        let _ = buffers.insert(super::super::shad::SHAD_PARTS.id(), bevy::render::storage::ShaderBuffer::default());
        slots.upload(&mut buffers);
        let uploaded = buffers.get(super::super::shad::SHAD_PARTS.id()).unwrap();
        assert_eq!(uploaded.buffer_size() as usize, slots.capacity() * 32);
    }

    #[test]
    fn shadable_overlays_differing_only_in_color_share_a_material() {
        let compiled = crate::shading::compile_code(TINT_SHADER).unwrap();
        let mut cache = TextureCache::default();
        let red = ShadableState { color: Color3::new(1.0, 0.0, 0.0), transparency: 0.2, ..ShadableState::default() };
        let blue = ShadableState { color: Color3::new(0.0, 0.0, 1.0), transparency: 0.6, ..ShadableState::default() };
        let (first, red_data) = overlay_state(&compiled, &red, &mut cache, Path::new("/project"), None);
        let (second, blue_data) = overlay_state(&compiled, &blue, &mut cache, Path::new("/project"), None);
        assert!(first == second);
        assert_ne!(red_data, blue_data);
        assert_eq!(red_data.color.w, 0.8);
        let mut materials = Assets::<ShadMaterial>::default();
        let mut shads = ShadLooks::default();
        assert_eq!(shads.acquire(&first, &mut materials), shads.acquire(&second, &mut materials));
        assert_eq!(materials.len(), 1);
    }
}
