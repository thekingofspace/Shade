use std::collections::{HashMap, HashSet};

use avian3d::prelude::{Collider, RigidBody};
use bevy::asset::{Handle, RenderAssetUsages, uuid_handle};
use bevy::camera::visibility::NoFrustumCulling;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::pbr::{ExtendedMaterial, MaterialExtension, MaterialPlugin};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, ShaderType};
use bevy::shader::{Shader, ShaderRef};
use crossbeam_channel::{Receiver, Sender, unbounded};

use super::ActiveGame;
use super::parts::map_path;
use super::textures::{TextureCache, TextureKey};
use crate::instance::parts::MaterialState;
use crate::instance::voxel::{VoxelServiceState, resolve_waves};
use crate::scene::ActiveProject;
use crate::voxel::field::{BLOCK, MAX_WAVE_TRAINS, PaletteEntry, SharedField, VoxelField, WaveSource, WaveSpec};
use crate::voxel::mesh::{BladeSeed, MeshData, ShorePoint, mesh_block};

const SHADER: Handle<Shader> = uuid_handle!("4b2e8f61-93d7-4c15-a8e0-6f1d2c7b9a35");
const PREPASS_SHADER: Handle<Shader> = uuid_handle!("7c3a9d12-5e8f-4b61-9a07-d2e4f6b8c193");
const STUDS_PER_TILE: f32 = 4.0;

pub type VoxelMaterial = ExtendedMaterial<StandardMaterial, VoxelSurface>;

const TRAIN_VECTORS: usize = MAX_WAVE_TRAINS * 2;

#[derive(Clone, Copy, Debug, PartialEq, ShaderType)]
pub struct VoxelSlots {
    pub colors: [Vec4; 4],
    pub surface: [Vec4; 4],
    pub emissive: [Vec4; 4],
    pub waves: [Vec4; 4],
    pub water_a: [Vec4; 4],
    pub water_b: [Vec4; 4],
    pub water_c: [Vec4; 4],
    pub water_d: [Vec4; 4],
    pub trains: [Vec4; TRAIN_VECTORS * 4],
}

impl Default for VoxelSlots {
    fn default() -> Self {
        Self {
            colors: [Vec4::ZERO; 4],
            surface: [Vec4::ZERO; 4],
            emissive: [Vec4::ZERO; 4],
            waves: [Vec4::ZERO; 4],
            water_a: [Vec4::ZERO; 4],
            water_b: [Vec4::ZERO; 4],
            water_c: [Vec4::ONE; 4],
            water_d: [Vec4::new(0.9, 0.94, 0.96, 0.36); 4],
            trains: [Vec4::ZERO; TRAIN_VECTORS * 4],
        }
    }
}

#[derive(Asset, TypePath, AsBindGroup, Clone, Debug, Default)]
pub struct VoxelSurface {
    #[uniform(100)]
    pub slots: VoxelSlots,
    #[texture(101)]
    #[sampler(102)]
    pub texture_0: Option<Handle<Image>>,
    #[texture(103)]
    #[sampler(104)]
    pub texture_1: Option<Handle<Image>>,
    #[texture(105)]
    #[sampler(106)]
    pub texture_2: Option<Handle<Image>>,
    #[texture(107)]
    #[sampler(108)]
    pub texture_3: Option<Handle<Image>>,
    #[texture(109)]
    #[sampler(110)]
    pub foam: Option<Handle<Image>>,
}

impl MaterialExtension for VoxelSurface {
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

#[derive(Component)]
pub struct VoxelBlock(pub IVec3);

#[derive(Clone, PartialEq)]
struct SlotLook {
    color: Vec4,
    surface: Vec4,
    emissive: Vec4,
    texture: Option<Handle<Image>>,
    wave: Option<(Vec4, [Vec4; TRAIN_VECTORS])>,
    water: [Vec4; 4],
}

fn linear(color: [f32; 3]) -> Vec3 {
    let linear = Color::srgb(color[0], color[1], color[2]).to_linear();
    Vec3::new(linear.red, linear.green, linear.blue)
}

fn water_uniforms(look: Option<&crate::voxel::field::WaterLook>) -> [Vec4; 4] {
    match look {
        Some(look) => {
            let foam = linear(look.foam_color);
            [linear(look.shallow).extend(look.clarity), linear(look.deep).extend(1.0), Vec4::new(look.whitecaps, look.shore_foam, look.ripples, look.scatter), foam.extend(look.reflectance)]
        }
        None => [Vec4::ZERO, Vec4::ZERO, Vec4::ONE, Vec4::new(0.9, 0.94, 0.96, 0.36)],
    }
}

struct SharedMaterial {
    handle: Handle<VoxelMaterial>,
    last_used: u64,
}

struct BlockVisual {
    entity: Entity,
    mesh: Handle<Mesh>,
    material: Option<u64>,
    slots: [u8; 4],
    origin: Vec3,
    seeds: std::sync::Arc<Vec<BladeSeed>>,
    shore: Vec<ShorePoint>,
    revision: u64,
}

pub struct BladeSource<'a> {
    pub coord: IVec3,
    pub origin: Vec3,
    pub size: f32,
    pub seeds: &'a std::sync::Arc<Vec<BladeSeed>>,
    pub revision: u64,
}

struct MeshResult {
    epoch: u64,
    coord: IVec3,
    generation: u64,
    voxel_size: f32,
    data: MeshData,
    collider: Option<Collider>,
}

#[derive(Resource)]
pub struct VoxelRenderer {
    service: Option<usize>,
    field: Option<SharedField>,
    blocks: HashMap<IVec3, BlockVisual>,
    queued: HashSet<IVec3>,
    inflight: HashMap<IVec3, u64>,
    generation: u64,
    epoch: u64,
    palette: Vec<PaletteEntry>,
    voxel_size: f32,
    shared: HashMap<u64, SharedMaterial>,
    frame: u64,
    sender: Sender<MeshResult>,
    receiver: Receiver<MeshResult>,
}

impl VoxelRenderer {
    pub fn epoch(&self) -> u64 {
        self.epoch
    }

    pub fn palette(&self) -> &[PaletteEntry] {
        &self.palette
    }

    pub fn field(&self) -> Option<&SharedField> {
        self.field.as_ref()
    }

    pub fn blade_sources(&self) -> impl Iterator<Item = BladeSource<'_>> {
        self.blocks.iter().filter(|(_, block)| !block.seeds.is_empty()).map(|(coord, block)| BladeSource { coord: *coord, origin: block.origin, size: self.voxel_size, seeds: &block.seeds, revision: block.revision })
    }
}

impl Default for VoxelRenderer {
    fn default() -> Self {
        let (sender, receiver) = unbounded();
        Self {
            service: None,
            field: None,
            blocks: HashMap::new(),
            queued: HashSet::new(),
            inflight: HashMap::new(),
            generation: 0,
            epoch: 0,
            palette: Vec::new(),
            voxel_size: 1.0,
            shared: HashMap::new(),
            frame: 0,
            sender,
            receiver,
        }
    }
}

pub struct VoxelPlugin;

impl Plugin for VoxelPlugin {
    fn build(&self, app: &mut App) {
        let mut shaders = app.world_mut().resource_mut::<Assets<Shader>>();
        shaders.insert(SHADER.id(), Shader::from_wesl(super::voxel_shaders::main_source(), "shade/voxel.wesl")).expect("voxel shader handle is free");
        shaders
            .insert(PREPASS_SHADER.id(), Shader::from_wesl(super::voxel_shaders::prepass_source(), "shade/voxel_prepass.wesl"))
            .expect("voxel prepass shader handle is free");
        app.add_plugins(MaterialPlugin::<VoxelMaterial>::default()).init_resource::<VoxelRenderer>();
    }
}

const MESH_BATCH: usize = 24;

fn max_inflight() -> usize {
    std::thread::available_parallelism().map(|count| count.get()).unwrap_or(4).clamp(2, 16)
}

fn look_for(entry: Option<&PaletteEntry>, textures: &mut TextureCache, root: Option<&std::path::Path>, voxel_size: f32) -> SlotLook {
    let wave = entry.filter(|entry| entry.water).map(|entry| match entry.wave {
        Some(spec) => {
            let baked = spec.bake(voxel_size);
            (Vec4::new(1.0, baked.count as f32, baked.amplitude, 0.0), baked.uniforms())
        }
        None => (Vec4::new(1.0, 0.0, 0.0, 0.0), [Vec4::ZERO; TRAIN_VECTORS]),
    });
    let water = water_uniforms(entry.and_then(|entry| entry.water_look.as_ref()));
    let state = entry.and_then(|entry| entry.material.upgrade()).and_then(|material| material.with_state(|state: &MaterialState| state.clone()));
    if state.is_none()
        && let Some(surface) = entry.and_then(|entry| entry.surface.as_ref())
    {
        let color = linear(surface.color);
        let texture = root.and_then(|root| map_path(root, &surface.color_map)).and_then(|path| textures.get(TextureKey::Image { path, srgb: true }));
        return SlotLook {
            color: color.extend(if texture.is_some() { 1.0 } else { 0.0 }),
            surface: Vec4::new(surface.roughness, surface.metalness, STUDS_PER_TILE / surface.repeat.max(0.01), 0.0),
            emissive: Vec4::ZERO,
            texture,
            wave,
            water,
        };
    }
    match state {
        Some(state) => {
            let color = state.color.to_bevy().to_linear();
            let emissive = state.emissive.to_bevy().to_linear();
            let texture = root.and_then(|root| map_path(root, &state.color_map)).and_then(|path| textures.get(TextureKey::Image { path, srgb: true }));
            SlotLook {
                color: Vec4::new(color.red, color.green, color.blue, if texture.is_some() { 1.0 } else { 0.0 }),
                surface: Vec4::new(state.roughness, state.metalness, STUDS_PER_TILE / state.repeat.max(0.01), 0.0),
                emissive: Vec4::new(emissive.red, emissive.green, emissive.blue, 0.0) * crate::instance::parts::emissive_luminance(state.emissive_strength),
                texture,
                wave,
                water,
            }
        }
        None => SlotLook { color: Vec4::new(0.36, 0.33, 0.29, 0.0), surface: Vec4::new(0.9, 0.0, STUDS_PER_TILE, 0.0), emissive: Vec4::ZERO, texture: None, wave, water },
    }
}

fn surface_for(looks: &[SlotLook]) -> VoxelSurface {
    let mut slots = VoxelSlots::default();
    let mut textures: [Option<Handle<Image>>; 4] = Default::default();
    for (index, look) in looks.iter().enumerate().take(4) {
        slots.colors[index] = look.color;
        slots.surface[index] = look.surface;
        slots.emissive[index] = look.emissive;
        slots.water_a[index] = look.water[0];
        slots.water_b[index] = look.water[1];
        slots.water_c[index] = look.water[2];
        slots.water_d[index] = look.water[3];
        if let Some((header, trains)) = look.wave {
            slots.waves[index] = header;
            slots.trains[index * TRAIN_VECTORS..(index + 1) * TRAIN_VECTORS].copy_from_slice(&trains);
        }
        textures[index] = look.texture.clone();
    }
    let [texture_0, texture_1, texture_2, texture_3] = textures;
    VoxelSurface { slots, texture_0, texture_1, texture_2, texture_3, foam: Some(super::water::FOAM_MAP) }
}

fn material_key(looks: &[SlotLook]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    for look in looks {
        for value in [look.color, look.surface, look.emissive, look.water[0], look.water[1], look.water[2], look.water[3]] {
            value.to_array().map(f32::to_bits).hash(&mut hasher);
        }
        look.texture.as_ref().map(|texture| texture.id()).hash(&mut hasher);
        if let Some((header, trains)) = &look.wave {
            for value in std::iter::once(header).chain(trains.iter()) {
                value.to_array().map(f32::to_bits).hash(&mut hasher);
            }
        }
    }
    hasher.finish()
}

fn build_mesh(data: &MeshData) -> Mesh {
    let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, data.positions.clone());
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, data.normals.clone());
    mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, data.weights.clone());
    if data.depths.len() == data.positions.len() {
        mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, data.depths.clone());
    }
    mesh.insert_indices(Indices::U32(data.indices.clone()));
    mesh
}

fn has_water(palette: &[PaletteEntry], slots: &[u8; 4]) -> bool {
    slots.iter().any(|slot| palette.get(*slot as usize).is_some_and(|entry| entry.water))
}

fn refresh_waves(field: &mut VoxelField) {
    let updates: Vec<(usize, Option<WaveSpec>)> = field
        .palette()
        .iter()
        .enumerate()
        .filter(|(_, entry)| entry.wave_sources.iter().any(|source| matches!(source, WaveSource::Modifier(_))))
        .filter_map(|(index, entry)| {
            let wave = resolve_waves(&entry.wave_sources);
            (wave != entry.wave).then_some((index, wave))
        })
        .collect();
    for (index, wave) in updates {
        field.set_wave(index, wave);
    }
}

#[allow(clippy::too_many_arguments)]
pub fn render_voxels(
    mut commands: Commands,
    game: Res<ActiveGame>,
    project: Option<Res<ActiveProject>>,
    mut renderer: ResMut<VoxelRenderer>,
    mut textures: ResMut<TextureCache>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<VoxelMaterial>>,
    time: Res<Time>,
    cameras: Query<&GlobalTransform, With<super::GameCamera>>,
) {
    crate::voxel::field::set_wave_clock(time.elapsed_secs_wrapped());
    let renderer = &mut *renderer;
    let service = game.0.as_ref().and_then(|game| game.find_first_child_of_class("VoxelService"));
    let key = service.as_ref().map(|service| service.ptr_id());
    if key != renderer.service {
        for (_, block) in renderer.blocks.drain() {
            commands.entity(block.entity).try_despawn();
        }
        renderer.shared.clear();
        renderer.queued.clear();
        renderer.inflight.clear();
        renderer.palette.clear();
        renderer.epoch += 1;
        renderer.service = key;
        renderer.field = service.as_ref().and_then(|service| service.with_state(|state: &VoxelServiceState| state.field.clone()));
    }
    let Some(field) = renderer.field.clone() else {
        return;
    };
    if let Some(mut guard) = field.try_write() {
        refresh_waves(&mut guard);
        let dirty = guard.take_dirty();
        renderer.queued.extend(dirty);
        if guard.palette().len() != renderer.palette.len() || guard.palette() != renderer.palette.as_slice() {
            renderer.palette = guard.palette().to_vec();
        }
    }
    let capacity = (max_inflight() * MESH_BATCH).saturating_sub(renderer.inflight.len());
    if capacity > 0 && !renderer.queued.is_empty() {
        let focus = cameras.iter().next().map(|camera| camera.translation()).unwrap_or(Vec3::ZERO) / (BLOCK as f32 * renderer.voxel_size.max(0.01));
        let mut ready: Vec<IVec3> = renderer.queued.iter().filter(|coord| !renderer.inflight.contains_key(coord)).copied().collect();
        let distance = |coord: &IVec3| (coord.as_vec3() + Vec3::splat(0.5)).distance_squared(focus);
        if ready.len() > capacity {
            ready.select_nth_unstable_by(capacity, |a, b| distance(a).total_cmp(&distance(b)));
            ready.truncate(capacity);
        }
        ready.sort_by(|a, b| distance(a).total_cmp(&distance(b)));
        for batch in ready.chunks(MESH_BATCH) {
            let mut jobs = Vec::with_capacity(batch.len());
            for coord in batch {
                renderer.queued.remove(coord);
                renderer.generation += 1;
                renderer.inflight.insert(*coord, renderer.generation);
                jobs.push((*coord, renderer.generation));
            }
            let field = field.clone();
            let sender = renderer.sender.clone();
            let epoch = renderer.epoch;
            crate::tasks::spawn_blocking(move || {
                for (coord, generation) in jobs {
                    let (mut data, voxel_size, palette) = {
                        let guard = field.read();
                        let data = mesh_block(&guard, coord);
                        let palette = crate::voxel::terrain::grass::has_graph_seeds(&data.seeds).then(|| guard.palette().to_vec());
                        (data, guard.voxel_size(), palette)
                    };
                    if let Some(palette) = palette {
                        crate::voxel::terrain::grass::shade_seeds(&mut data.seeds, &palette, (coord * BLOCK).as_vec3() * voxel_size);
                    }
                    let collider = (!data.collider.is_empty()).then(|| {
                        let vertices: Vec<Vec3> = data.positions.iter().map(|position| Vec3::from_array(*position)).collect();
                        Collider::trimesh(vertices, data.collider.clone())
                    });
                    if sender.send(MeshResult { epoch, coord, generation, voxel_size, data, collider }).is_err() {
                        return;
                    }
                }
            });
        }
    }
    let root = project.as_ref().map(|project| project.vfs.root().to_path_buf());
    for mut result in renderer.receiver.try_iter().collect::<Vec<_>>() {
        if result.epoch != renderer.epoch {
            continue;
        }
        if renderer.inflight.get(&result.coord) == Some(&result.generation) {
            renderer.inflight.remove(&result.coord);
        }
        if result.data.is_empty() {
            if let Some(block) = renderer.blocks.remove(&result.coord) {
                commands.entity(block.entity).try_despawn();
            }
            continue;
        }
        let origin = (result.coord * BLOCK).as_vec3() * result.voxel_size;
        renderer.voxel_size = result.voxel_size;
        renderer.generation += 1;
        let revision = renderer.generation;
        let seeds = std::sync::Arc::new(std::mem::take(&mut result.data.seeds));
        let shore = std::mem::take(&mut result.data.shore);
        let mesh = build_mesh(&result.data);
        let waving = has_water(&renderer.palette, &result.data.slots);
        let block = match renderer.blocks.remove(&result.coord) {
            Some(mut block) => {
                block.mesh = meshes.add(mesh);
                commands.entity(block.entity).insert(Mesh3d(block.mesh.clone()));
                block.slots = result.data.slots;
                block.origin = origin;
                block.seeds = seeds;
                block.shore = shore;
                block.revision = revision;
                commands.entity(block.entity).insert(Transform::from_translation(origin));
                block
            }
            None => {
                let mesh = meshes.add(mesh);
                let entity = commands.spawn((VoxelBlock(result.coord), Mesh3d(mesh.clone()), Transform::from_translation(origin), Visibility::default())).id();
                BlockVisual { entity, mesh, material: None, slots: result.data.slots, origin, seeds, shore, revision }
            }
        };
        let mut entity = commands.entity(block.entity);
        match result.collider {
            Some(collider) => {
                entity.insert((RigidBody::Static, collider));
            }
            None => {
                entity.remove::<(RigidBody, Collider)>();
            }
        }
        if waving {
            entity.insert(NoFrustumCulling);
        } else {
            entity.remove::<NoFrustumCulling>();
        }
        renderer.blocks.insert(result.coord, block);
    }
    let palette = renderer.palette.clone();
    let voxel_size = renderer.voxel_size;
    renderer.frame += 1;
    let frame = renderer.frame;
    let renderer_shared = &mut renderer.shared;
    let mut looks_cache: HashMap<u8, SlotLook> = HashMap::new();
    for block in renderer.blocks.values_mut() {
        let looks: Vec<SlotLook> = block.slots.iter().map(|slot| looks_cache.entry(*slot).or_insert_with(|| look_for(palette.get(*slot as usize), &mut textures, root.as_deref(), voxel_size)).clone()).collect();
        let key = material_key(&looks);
        let shared = renderer_shared.entry(key).or_insert_with(|| SharedMaterial {
            handle: materials.add(ExtendedMaterial { base: StandardMaterial { base_color: Color::WHITE, ..default() }, extension: surface_for(&looks) }),
            last_used: frame,
        });
        shared.last_used = frame;
        if block.material != Some(key) {
            commands.entity(block.entity).insert(MeshMaterial3d(shared.handle.clone()));
            block.material = Some(key);
        }
    }
    renderer_shared.retain(|_, shared| frame.saturating_sub(shared.last_used) < 120);
}

const SHORE_STAMPS: usize = 1200;
const SHORE_RADIUS: f32 = 2.0;

pub fn stamp_shores(time: Res<Time>, renderer: Res<VoxelRenderer>, cameras: Query<&GlobalTransform, With<super::GameCamera>>) {
    let delta = time.delta_secs();
    let Some(focus) = cameras.iter().next().map(|camera| camera.translation()) else {
        return;
    };
    if delta <= 0.0 || renderer.blocks.is_empty() || !focus.is_finite() {
        return;
    }
    let reach = crate::voxel::foam::FOAM_SPAN * 0.5;
    let block_span = BLOCK as f32 * renderer.voxel_size;
    let focus = Vec2::new(focus.x, focus.z);
    let mut points: Vec<(Vec3, u8)> = Vec::new();
    for block in renderer.blocks.values() {
        if block.shore.is_empty() {
            continue;
        }
        let center = Vec2::new(block.origin.x, block.origin.z) + Vec2::splat(block_span * 0.5);
        if (center - focus).abs().max_element() > reach + block_span {
            continue;
        }
        for point in &block.shore {
            let world = block.origin + Vec3::from_array(point.position);
            if (Vec2::new(world.x, world.z) - focus).abs().max_element() <= reach {
                points.push((world, point.palette));
            }
        }
    }
    if points.is_empty() {
        return;
    }
    let stride = points.len().div_ceil(SHORE_STAMPS);
    let offset = (renderer.frame as usize) % stride;
    let clock = crate::voxel::field::wave_clock();
    let mut baked: HashMap<u8, Option<crate::voxel::field::BakedWaves>> = HashMap::new();
    for (world, palette) in points.into_iter().skip(offset).step_by(stride) {
        let waves = baked.entry(palette).or_insert_with(|| renderer.palette.get(palette as usize).and_then(|entry| entry.wave).map(|wave| wave.bake(renderer.voxel_size)));
        let surge = match waves {
            Some(waves) if waves.amplitude > 0.0 => {
                let height = waves.sample(Vec2::new(world.x, world.z), clock).0.y / waves.amplitude;
                let rough = (waves.amplitude / 2.0).clamp(0.3, 1.5);
                ((height + 0.2) / 1.0).clamp(0.0, 1.0).powf(1.5) * rough
            }
            _ => 0.0,
        };
        let strength = renderer.palette.get(palette as usize).and_then(|entry| entry.water_look.as_ref()).map(|look| look.shore_foam).unwrap_or(1.0);
        let rate = (0.12 + 1.3 * surge) * strength;
        crate::voxel::foam::queue(crate::voxel::foam::FoamStamp::circle(world, SHORE_RADIUS * (1.0 + surge * 0.5), rate * delta * stride as f32));
    }
}
