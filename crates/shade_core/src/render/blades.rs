use std::collections::{HashMap, HashSet};
use std::f32::consts::TAU;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use bevy::asset::{Handle, RenderAssetUsages, uuid_handle};
use bevy::light::NotShadowReceiver;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::mesh::MeshVertexBufferLayoutRef;
use bevy::pbr::{ExtendedMaterial, MaterialExtension, MaterialPipeline, MaterialPipelineKey, MaterialPlugin};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, RenderPipelineDescriptor, ShaderType, SpecializedMeshPipelineError};
use bevy::shader::{Shader, ShaderRef};
use crossbeam_channel::{Receiver, Sender, unbounded};

use super::ActiveGame;
use super::shad::ShadKey;
use super::parts::map_path;
use super::textures::{TextureCache, TextureKey};
use super::voxels::VoxelRenderer;
use crate::enums::BladeStyle;
use crate::instance::parts::{BasePartState, MaterialState};
use crate::instance::shadable::ShadableState;
use crate::instance::voxel::BladeModifierState;
use crate::instance::{BasePart, ClassHandle, Instance};
use crate::scene::ActiveProject;
use crate::voxel::mesh::BladeSeed;

const SHADER: Handle<Shader> = uuid_handle!("e1b7a5c3-2d94-4f08-8c61-93a0d5f2b7e4");
const PREPASS_SHADER: Handle<Shader> = uuid_handle!("5f9c2e81-7a36-4d0b-b4e2-1c8d6a9f3e70");
const VERTEX_SHADER: Handle<Shader> = uuid_handle!("a83c6e12-4f57-4b9d-9e01-6c2d7f8b5a14");
const BENDERS: usize = 16;
const MAX_BENDER_SIZE: f32 = 24.0;

pub type BladeMaterial = ExtendedMaterial<StandardMaterial, BladeSurface>;

#[derive(Clone, Copy, Debug, Default, PartialEq, ShaderType)]
pub struct BladeUniform {
    pub color: Vec4,
    pub tip: Vec4,
    pub wind: Vec4,
    pub flags: Vec4,
    pub benders: [Vec4; BENDERS],
}

#[derive(Asset, TypePath, AsBindGroup, Clone, Debug, Default)]
pub struct BladeSurface {
    #[uniform(100)]
    pub blade: BladeUniform,
}

impl MaterialExtension for BladeSurface {
    fn vertex_shader() -> ShaderRef {
        ShaderRef::Handle(SHADER)
    }

    fn fragment_shader() -> ShaderRef {
        ShaderRef::Handle(SHADER)
    }

    fn prepass_vertex_shader() -> ShaderRef {
        ShaderRef::Handle(PREPASS_SHADER)
    }
}

#[derive(Asset, TypePath, AsBindGroup, Clone, Debug)]
#[bind_group_data(ShadKey)]
pub struct BladeShadMaterial {
    #[uniform(0)]
    pub uniform: super::shad::ShadUniform,
    #[texture(1)]
    #[sampler(2)]
    pub texture_0: Option<Handle<Image>>,
    #[texture(3)]
    #[sampler(4)]
    pub texture_1: Option<Handle<Image>>,
    #[texture(5)]
    #[sampler(6)]
    pub texture_2: Option<Handle<Image>>,
    #[texture(7)]
    #[sampler(8)]
    pub texture_3: Option<Handle<Image>>,
    #[texture(9)]
    #[sampler(10)]
    pub foam: Option<Handle<Image>>,
    #[uniform(100)]
    pub blade: BladeUniform,
    pub shader: u64,
    pub alpha_mode: AlphaMode,
}

impl From<&BladeShadMaterial> for ShadKey {
    fn from(material: &BladeShadMaterial) -> Self {
        Self { shader: material.shader, ..ShadKey::default() }
    }
}

impl Material for BladeShadMaterial {
    fn vertex_shader() -> ShaderRef {
        ShaderRef::Handle(VERTEX_SHADER)
    }

    fn fragment_shader() -> ShaderRef {
        ShaderRef::Handle(super::shad::DEFAULT_SHADER)
    }

    fn prepass_vertex_shader() -> ShaderRef {
        ShaderRef::Handle(PREPASS_SHADER)
    }

    fn alpha_mode(&self) -> AlphaMode {
        self.alpha_mode
    }

    fn specialize(_pipeline: &MaterialPipeline, descriptor: &mut RenderPipelineDescriptor, _layout: &MeshVertexBufferLayoutRef, key: MaterialPipelineKey<Self>) -> Result<(), SpecializedMeshPipelineError> {
        descriptor.primitive.cull_mode = None;
        let prepass = descriptor.vertex.shader_defs.iter().any(|definition| matches!(definition, bevy::shader::ShaderDefVal::Bool(name, true) if name == "PREPASS_PIPELINE"));
        if !prepass
            && let Some(handle) = super::shad::surface_shader(key.bind_group_data.shader)
            && let Some(fragment) = descriptor.fragment.as_mut()
        {
            fragment.shader = handle;
        }
        Ok(())
    }
}

#[derive(Component)]
pub struct BladeVisual;

#[derive(Clone, Copy, PartialEq)]
struct Geometry {
    height: f32,
    height_variation: f32,
    width: f32,
    style: BladeStyle,
    color_variation: f32,
    max_slope: f32,
}

impl Geometry {
    fn of(state: &BladeModifierState) -> Self {
        Self { height: state.height, height_variation: state.height_variation, width: state.width, style: state.style, color_variation: state.color_variation, max_slope: state.max_slope }
    }

    fn key(&self) -> u64 {
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        [self.height, self.height_variation, self.width, self.color_variation, self.max_slope].map(f32::to_bits).hash(&mut hasher);
        (self.style as u8).hash(&mut hasher);
        hasher.finish()
    }
}

struct Visual {
    entity: Entity,
    mesh: Handle<Mesh>,
    key: (u64, u32, u64),
    shaded: Option<Handle<BladeShadMaterial>>,
}

struct BuildResult {
    epoch: u64,
    slot: (IVec3, usize),
    key: (u64, u32, u64),
    origin: Vec3,
    mesh: Option<Mesh>,
}

#[derive(Resource)]
pub struct BladeRenderer {
    epoch: u64,
    visuals: HashMap<(IVec3, usize), Visual>,
    inflight: HashSet<(IVec3, usize)>,
    empty: HashMap<(IVec3, usize), (u64, u32, u64)>,
    materials: HashMap<usize, Handle<BladeMaterial>>,
    shaded: HashMap<usize, Handle<BladeShadMaterial>>,
    densities: HashMap<usize, (f32, i32)>,
    sender: Sender<BuildResult>,
    receiver: Receiver<BuildResult>,
}

impl Default for BladeRenderer {
    fn default() -> Self {
        let (sender, receiver) = unbounded();
        Self { epoch: u64::MAX, visuals: HashMap::new(), inflight: HashSet::new(), empty: HashMap::new(), materials: HashMap::new(), shaded: HashMap::new(), densities: HashMap::new(), sender, receiver }
    }
}

pub struct BladePlugin;

impl Plugin for BladePlugin {
    fn build(&self, app: &mut App) {
        let mut shaders = app.world_mut().resource_mut::<Assets<Shader>>();
        shaders.insert(SHADER.id(), Shader::from_wesl(super::blade_shaders::main_source(), "shade/blades.wesl")).expect("blade shader handle is free");
        shaders.insert(PREPASS_SHADER.id(), Shader::from_wesl(super::blade_shaders::prepass_source(), "shade/blades_prepass.wesl")).expect("blade prepass shader handle is free");
        shaders.insert(VERTEX_SHADER.id(), Shader::from_wesl(super::blade_shaders::vertex_source(), "shade/blades_vertex.wesl")).expect("blade vertex shader handle is free");
        app.add_plugins((MaterialPlugin::<BladeMaterial>::default(), MaterialPlugin::<BladeShadMaterial>::default())).init_resource::<BladeRenderer>();
    }
}

fn lod_bucket(distance: f32, state: &BladeModifierState) -> u32 {
    let near = state.lod_distance.max(1.0);
    let far = state.draw_distance.max(near + 1.0);
    if distance <= near {
        return 100;
    }
    if distance >= far {
        return 0;
    }
    let fraction = 1.0 - (distance - near) / (far - near);
    match fraction {
        f if f > 0.75 => 50,
        f if f > 0.5 => 25,
        f if f > 0.25 => 12,
        _ => 5,
    }
}

struct Builder {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    uvs: Vec<[f32; 2]>,
    extras: Vec<[f32; 2]>,
    colors: Vec<[f32; 4]>,
    indices: Vec<u32>,
}

impl Builder {
    fn vertex(&mut self, position: Vec3, normal: Vec3, uv: [f32; 2], extra: [f32; 2], color: [f32; 4]) -> u32 {
        self.positions.push(position.to_array());
        self.normals.push(normal.to_array());
        self.uvs.push(uv);
        self.extras.push(extra);
        self.colors.push(color);
        (self.positions.len() - 1) as u32
    }

    fn card(&mut self, root: Vec3, up: Vec3, side: Vec3, height: f32, width: f32, normal: Vec3, extra: [f32; 2], color: [f32; 4]) {
        let half = side * width * 0.5;
        let top = root + up * height;
        let a = self.vertex(root - half, normal, [0.0, 0.0], extra, color);
        let b = self.vertex(root + half, normal, [1.0, 0.0], extra, color);
        let c = self.vertex(top + half, normal, [1.0, 1.0], extra, color);
        let d = self.vertex(top - half, normal, [0.0, 1.0], extra, color);
        self.indices.extend_from_slice(&[a, b, c, a, c, d]);
    }
}

fn build(seeds: &[BladeSeed], palettes: &[u8], kind: u8, geometry: Geometry, lod: u32) -> Option<Mesh> {
    let fraction = lod as f32 / 100.0;
    let min_up = geometry.max_slope.clamp(0.0, 180.0).to_radians().cos();
    let widen = 1.0 + (1.0 - fraction) * 1.8;
    let mut builder = Builder { positions: Vec::new(), normals: Vec::new(), uvs: Vec::new(), extras: Vec::new(), colors: Vec::new(), indices: Vec::new() };
    for seed in seeds {
        if seed.kind != kind || !palettes.contains(&seed.palette) || seed.random[0] >= fraction {
            continue;
        }
        let surface = Vec3::from_array(seed.normal);
        if surface.y < min_up {
            continue;
        }
        let root = Vec3::from_array(seed.position) - surface * 0.02;
        let height = geometry.height * seed.scale * (1.0 - geometry.height_variation.clamp(0.0, 1.0) * seed.random[1]);
        if height <= 0.001 {
            continue;
        }
        let width = geometry.width * widen;
        let yaw = seed.random[2] * TAU;
        let side = Vec3::new(yaw.cos(), 0.0, yaw.sin());
        let up = (Vec3::Y * 0.75 + surface * 0.25).normalize();
        let forward = side.cross(up).normalize_or_zero();
        let lean = (seed.random[1] - 0.5) * 0.5;
        let variation = geometry.color_variation.clamp(0.0, 1.0);
        let shade = 1.0 + (seed.random[0] - 0.5) * variation * 0.6;
        let color = [
            shade * (1.0 - variation * 0.25 * seed.random[2]) * seed.tint[0],
            shade * (1.0 + variation * 0.1 * (seed.random[1] - 0.5)) * seed.tint[1],
            shade * (1.0 - variation * 0.3 * seed.random[1]) * seed.tint[2],
            1.0,
        ];
        let extra = [height, seed.random[2]];
        let lit = (forward * 0.35 + Vec3::Y * 0.65).normalize();
        match geometry.style {
            BladeStyle::Blade => {
                let levels = [0.0f32, 0.4, 0.75];
                let widths = [1.0f32, 0.72, 0.4];
                let mut rows = Vec::with_capacity(3);
                for (level, scale) in levels.iter().zip(widths) {
                    let center = root + up * height * level + forward * height * lean * level * level;
                    let half = side * width * scale * 0.5;
                    let left = builder.vertex(center - half, lit, [0.0, *level], extra, color);
                    let right = builder.vertex(center + half, lit, [1.0, *level], extra, color);
                    rows.push((left, right));
                }
                let tip = builder.vertex(root + up * height + forward * height * lean, lit, [0.5, 1.0], extra, color);
                for pair in rows.windows(2) {
                    let ((a, b), (c, d)) = (pair[0], pair[1]);
                    builder.indices.extend_from_slice(&[a, b, d, a, d, c]);
                }
                let (c, d) = rows[2];
                builder.indices.extend_from_slice(&[c, d, tip]);
            }
            BladeStyle::Flat => builder.card(root, up, side, height, width * 6.0, lit, extra, color),
            BladeStyle::Cross => {
                builder.card(root, up, side, height, width * 6.0, lit, extra, color);
                builder.card(root, up, forward, height, width * 6.0, lit, extra, color);
            }
        }
    }
    if builder.indices.is_empty() {
        return None;
    }
    let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, builder.positions);
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, builder.normals);
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, builder.uvs);
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_1, builder.extras);
    mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, builder.colors);
    mesh.insert_indices(Indices::U32(builder.indices));
    Some(mesh)
}

fn benders(game: &Instance, camera: Vec3, reach: f32) -> [Vec4; BENDERS] {
    let mut found: Vec<(f32, Vec4)> = Vec::new();
    if let Some(workspace) = game.find_first_child_of_class("Workspace") {
        for part in workspace.cached_matching("parts", |instance| instance.is_a("BasePart")).iter().filter_map(BasePart::cast) {
            let (position, size, transparency) = part.read(|state: &BasePartState| (state.cframe.position().to_vec3(), state.size.to_vec3(), state.transparency));
            let radius = size.max_element() * 0.5;
            if radius > MAX_BENDER_SIZE || transparency >= 1.0 {
                continue;
            }
            let distance = position.distance(camera);
            if distance > reach {
                continue;
            }
            found.push((distance, position.extend(radius)));
        }
    }
    found.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut result = [Vec4::ZERO; BENDERS];
    for (slot, (_, value)) in found.into_iter().take(BENDERS).enumerate() {
        result[slot] = value;
    }
    result
}

#[allow(clippy::too_many_arguments)]
pub fn render_blades(
    mut commands: Commands,
    game: Res<ActiveGame>,
    project: Option<Res<ActiveProject>>,
    voxels: Res<VoxelRenderer>,
    mut renderer: ResMut<BladeRenderer>,
    mut textures: ResMut<TextureCache>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<BladeMaterial>>,
    mut shaded_materials: ResMut<Assets<BladeShadMaterial>>,
    mut graphs: ResMut<super::shad::ShaderGraphs>,
    mut shaders: ResMut<Assets<Shader>>,
    cameras: Query<&Transform, With<super::GameCamera>>,
) {
    let renderer = &mut *renderer;
    if renderer.epoch != voxels.epoch() {
        for (_, visual) in renderer.visuals.drain() {
            commands.entity(visual.entity).try_despawn();
            meshes.remove(&visual.mesh);
        }
        for (_, material) in renderer.materials.drain() {
            materials.remove(&material);
        }
        for (_, material) in renderer.shaded.drain() {
            shaded_materials.remove(&material);
        }
        renderer.inflight.clear();
        renderer.empty.clear();
        renderer.densities.clear();
        renderer.epoch = voxels.epoch();
    }
    let camera = cameras.iter().next().map(|transform| transform.translation).unwrap_or(Vec3::ZERO);
    let mut modifiers: HashMap<usize, (Option<Instance>, BladeModifierState, Vec<u8>, u8)> = HashMap::new();
    for (id, entry) in voxels.palette().iter().enumerate() {
        let Some(modifier) = entry.blades.upgrade().filter(|modifier| !modifier.is_destroyed()) else {
            continue;
        };
        let Some(state) = modifier.with_state(|state: &BladeModifierState| state.clone()) else {
            continue;
        };
        modifiers.entry(modifier.ptr_id()).or_insert_with(|| (Some(modifier.clone()), state, Vec::new(), 0)).2.push(id as u8);
    }
    let mut reseed = false;
    for (id, entry) in voxels.palette().iter().enumerate() {
        let Some(grass) = &entry.grass else {
            continue;
        };
        for (index, layer) in grass.0.layers.iter().enumerate() {
            modifiers.entry(layer.key as usize).or_insert_with(|| (None, layer.state.clone(), Vec::new(), index as u8 + 1)).2.push(id as u8);
        }
    }
    for (key, (instance, state, _, _)) in &modifiers {
        if instance.is_none() {
            continue;
        }
        let density = (state.density, state.seed);
        match renderer.densities.insert(*key, density) {
            Some(previous) if previous != density => reseed = true,
            _ => {}
        }
    }
    if reseed && let Some(field) = voxels.field() {
        let field = field.clone();
        crate::tasks::spawn_blocking(move || field.write().mark_all());
    }
    let root = project.as_ref().map(|project| project.vfs.root().to_path_buf());
    let wind = game
        .0
        .as_ref()
        .and_then(|game| game.find_first_child_of_class("Workspace"))
        .and_then(|workspace| workspace.cast::<crate::instance::Workspace>())
        .map(|workspace| workspace.wind().to_vec3())
        .unwrap_or(Vec3::ZERO);
    let reach = modifiers.values().map(|(_, state, _, _)| state.draw_distance).fold(0.0, f32::max);
    let nearby = if modifiers.values().any(|(_, state, _, _)| state.bend_around_parts && state.enabled) {
        game.0.as_ref().map(|game| benders(game, camera, reach)).unwrap_or([Vec4::ZERO; BENDERS])
    } else {
        [Vec4::ZERO; BENDERS]
    };
    for (key, (_, state, _, _)) in &modifiers {
        let texture = state
            .material
            .upgrade()
            .and_then(|material| material.with_state(|look: &MaterialState| look.color_map.clone()))
            .and_then(|path| root.as_deref().and_then(|root| map_path(root, &path)))
            .and_then(|path| textures.get(TextureKey::Image { path, srgb: true }));
        let color = state.color.to_bevy().to_linear();
        let tip = state.tip_color.to_bevy().to_linear();
        let uniform = BladeUniform {
            color: Vec4::new(color.red, color.green, color.blue, 1.0),
            tip: Vec4::new(tip.red, tip.green, tip.blue, 1.0),
            wind: wind.extend(state.stiffness),
            flags: Vec4::new(if state.affected_by_wind { 1.0 } else { 0.0 }, if state.bend_around_parts { 1.0 } else { 0.0 }, 0.0, 0.0),
            benders: if state.bend_around_parts { nearby } else { [Vec4::ZERO; BENDERS] },
        };
        let handle = renderer
            .materials
            .entry(*key)
            .or_insert_with(|| {
                materials.add(ExtendedMaterial {
                    base: StandardMaterial { base_color: Color::WHITE, double_sided: true, cull_mode: None, perceptual_roughness: 0.85, reflectance: 0.25, ..default() },
                    extension: BladeSurface::default(),
                })
            })
            .clone();
        if let Some(existing) = materials.get(&handle)
            && (existing.extension.blade != uniform || existing.base.base_color_texture != texture)
            && let Some(mut existing) = materials.get_mut(&handle)
        {
            existing.extension.blade = uniform;
            existing.base.base_color_texture = texture.clone();
        }
        let shadable = modifiers[key]
            .0
            .as_ref()
            .map(Instance::children)
            .unwrap_or_default()
            .into_iter()
            .filter(|child| child.class_name() == "Shadable")
            .find_map(|child| child.with_state(|shadable: &ShadableState| shadable.clone()).filter(|shadable| shadable.enabled));
        let compiled = shadable.as_ref().and_then(|shadable| {
            let root = root.as_deref()?;
            graphs.get(&map_path(root, &shadable.shader)?, Some(root), &mut shaders)
        });
        match (shadable, compiled, root.as_deref()) {
            (Some(shadable), Some(compiled), Some(root)) => {
                let tint = shadable.color.to_bevy().to_linear();
                let images = super::parts::shader_textures(&compiled, Some(&shadable.textures), &mut textures, root);
                let desired = BladeShadMaterial {
                    uniform: super::shad::ShadUniform {
                        color: Vec4::new(color.red * tint.red, color.green * tint.green, color.blue * tint.blue, 1.0 - shadable.transparency),
                        surface: Vec4::new(0.85, 0.0, 0.0, super::parts::texture_mask(&images)),
                        emissive: Vec4::ZERO,
                        extra: Vec4::ZERO,
                        params: super::parts::shader_parameters(&compiled, Some(&shadable.parameters)),
                    },
                    texture_0: None,
                    texture_1: None,
                    texture_2: None,
                    texture_3: None,
                    foam: Some(super::water::FOAM_MAP),
                    blade: uniform,
                    shader: compiled.id,
                    alpha_mode: if shadable.transparency > 0.0 || compiled.transparent { AlphaMode::Blend } else { AlphaMode::Opaque },
                };
                let [texture_0, texture_1, texture_2, texture_3] = images;
                let desired = BladeShadMaterial { texture_0, texture_1, texture_2, texture_3, ..desired };
                let handle = renderer.shaded.entry(*key).or_insert_with(|| shaded_materials.add(desired.clone())).clone();
                let changed = shaded_materials.get(&handle).is_some_and(|existing| {
                    existing.uniform != desired.uniform
                        || existing.blade != desired.blade
                        || existing.shader != desired.shader
                        || existing.alpha_mode != desired.alpha_mode
                        || [&existing.texture_0, &existing.texture_1, &existing.texture_2, &existing.texture_3] != [&desired.texture_0, &desired.texture_1, &desired.texture_2, &desired.texture_3]
                });
                if changed && let Some(mut existing) = shaded_materials.get_mut(&handle) {
                    *existing = desired;
                }
            }
            _ => {
                if let Some(handle) = renderer.shaded.remove(key) {
                    shaded_materials.remove(&handle);
                }
            }
        }
    }
    let mut wanted: HashSet<(IVec3, usize)> = HashSet::new();
    let mut launches: Vec<(f32, (IVec3, usize), (u64, u32, u64), Vec3, Arc<Vec<BladeSeed>>, Vec<u8>, u8, Geometry)> = Vec::new();
    for source in voxels.blade_sources() {
        let center = source.origin + Vec3::splat(8.0 * source.size);
        let distance = center.distance(camera);
        for (key, (_, state, palettes, kind)) in &modifiers {
            if !state.enabled || !source.seeds.iter().any(|seed| seed.kind == *kind && palettes.contains(&seed.palette)) {
                continue;
            }
            let lod = lod_bucket(distance, state);
            if lod == 0 {
                continue;
            }
            let slot = (source.coord, *key);
            wanted.insert(slot);
            let geometry = Geometry::of(state);
            let visual_key = (source.revision, lod, geometry.key());
            if renderer.visuals.get(&slot).is_some_and(|visual| visual.key == visual_key) || renderer.inflight.contains(&slot) || renderer.empty.get(&slot) == Some(&visual_key) {
                continue;
            }
            launches.push((distance, slot, visual_key, source.origin, source.seeds.clone(), palettes.clone(), *kind, geometry));
        }
    }
    if launches.len() > 16 {
        launches.select_nth_unstable_by(16, |a, b| a.0.total_cmp(&b.0));
        launches.truncate(16);
    }
    for (_, slot, key, origin, seeds, palettes, kind, geometry) in launches {
        renderer.inflight.insert(slot);
        let sender = renderer.sender.clone();
        let epoch = renderer.epoch;
        crate::tasks::spawn_blocking(move || {
            let mesh = build(&seeds, &palettes, kind, geometry, key.1);
            let _ = sender.send(BuildResult { epoch, slot, key, origin, mesh });
        });
    }
    for result in renderer.receiver.try_iter().collect::<Vec<_>>() {
        if result.epoch != renderer.epoch {
            continue;
        }
        renderer.inflight.remove(&result.slot);
        let Some(material) = renderer.materials.get(&result.slot.1).cloned() else {
            continue;
        };
        match (result.mesh, renderer.visuals.get_mut(&result.slot)) {
            (None, _) => {
                renderer.empty.insert(result.slot, result.key);
                if let Some(visual) = renderer.visuals.remove(&result.slot) {
                    commands.entity(visual.entity).try_despawn();
                    meshes.remove(&visual.mesh);
                }
            }
            (Some(mesh), Some(visual)) => {
                if let Some(mut existing) = meshes.get_mut(&visual.mesh) {
                    *existing = mesh;
                }
                visual.key = result.key;
                commands.entity(visual.entity).insert(Transform::from_translation(result.origin));
                if visual.shaded.is_none() {
                    commands.entity(visual.entity).insert(MeshMaterial3d(material));
                }
            }
            (Some(mesh), None) => {
                let mesh = meshes.add(mesh);
                let entity = commands.spawn((BladeVisual, Mesh3d(mesh.clone()), MeshMaterial3d(material), Transform::from_translation(result.origin), Visibility::default(), NotShadowReceiver)).id();
                renderer.visuals.insert(result.slot, Visual { entity, mesh, key: result.key, shaded: None });
            }
        }
    }
    for (slot, visual) in renderer.visuals.iter_mut() {
        let desired = renderer.shaded.get(&slot.1).cloned();
        if visual.shaded == desired {
            continue;
        }
        let mut entity = commands.entity(visual.entity);
        match &desired {
            Some(handle) => {
                entity.insert(MeshMaterial3d(handle.clone())).remove::<MeshMaterial3d<BladeMaterial>>();
            }
            None => {
                if let Some(material) = renderer.materials.get(&slot.1) {
                    entity.insert(MeshMaterial3d(material.clone())).remove::<MeshMaterial3d<BladeShadMaterial>>();
                }
            }
        }
        visual.shaded = desired;
    }
    renderer.empty.retain(|slot, _| wanted.contains(slot));
    renderer.visuals.retain(|slot, visual| {
        let keep = wanted.contains(slot) || renderer.inflight.contains(slot);
        if !keep {
            commands.entity(visual.entity).try_despawn();
            meshes.remove(&visual.mesh);
        }
        keep
    });
    let live: HashSet<usize> = modifiers.keys().copied().collect();
    renderer.materials.retain(|key, material| {
        let keep = live.contains(key);
        if !keep {
            materials.remove(material);
        }
        keep
    });
    renderer.shaded.retain(|key, material| {
        let keep = live.contains(key);
        if !keep {
            shaded_materials.remove(material);
        }
        keep
    });
}
