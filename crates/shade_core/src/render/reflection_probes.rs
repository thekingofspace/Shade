use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};

use bevy::asset::RenderAssetUsages;
use bevy::camera::{Exposure, ImageRenderTarget, RenderTarget};
use bevy::render::view::{DebandDither, Tonemapping};
use bevy::light::{AmbientLight, EnvironmentMapLight, GeneratedEnvironmentMapLight, LightProbe, ParallaxCorrection};
use bevy::pbr::{AtmosphereSettings, DistanceFog};
use bevy::prelude::*;
use bevy::render::extract_resource::{ExtractResource, ExtractResourcePlugin};
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_resource::{Extent3d, Origin3d, PipelineCache, TextureAspect, TextureDimension, TextureFormat, TextureUsages, TextureViewDescriptor, TextureViewDimension};
use bevy::render::renderer::{PendingCommandBuffers, RenderDevice, RenderGraph, RenderGraphSystems};
use bevy::render::texture::GpuImage;
use bevy::pbr::generate::{GeneratorBindGroups, IntermediateTextures, RenderEnvironmentMap};
use bevy::render::{Render, RenderApp, RenderSystems};

use super::environment::Environment;
use super::{ActiveGame, GameCamera};
use crate::enums::ReflectionProbeMode;
use crate::instance::Instance;
use crate::instance::light_effects::ReflectionProbeState;

pub const FACES: [(Vec3, Vec3); 6] = [
    (Vec3::X, Vec3::Y),
    (Vec3::NEG_X, Vec3::Y),
    (Vec3::Y, Vec3::Z),
    (Vec3::NEG_Y, Vec3::NEG_Z),
    (Vec3::NEG_Z, Vec3::Y),
    (Vec3::Z, Vec3::Y),
];
const FILTER_FRAMES: u8 = 4;
const CAMERA_ORDER: isize = -60;
const NEAR: f32 = 0.05;
const MAX_RETRIES: u8 = 6;

static INCOMPLETE_CAPTURES: AtomicU64 = AtomicU64::new(0);

#[derive(Component)]
pub struct ProbeVisual;

#[derive(Component)]
pub struct ProbeCamera;

#[derive(Clone)]
pub struct ProbeCopy {
    pub face: AssetId<Image>,
    pub cube: AssetId<Image>,
    pub layer: u32,
    pub size: u32,
}

#[derive(Resource, Clone, Default, ExtractResource)]
#[extract_app(RenderApp)]
pub struct ProbeCopies(pub Vec<ProbeCopy>);

struct Rig {
    images: Vec<Handle<Image>>,
    cameras: Vec<Entity>,
}

struct Probe {
    entity: Entity,
    cube: Handle<Image>,
    size: u32,
    rig: Option<Rig>,
    pending: Vec<usize>,
    captured: bool,
    refreshes: u64,
    timer: f32,
    filter: u8,
    exposure: f32,
    mode: ReflectionProbeMode,
    incomplete: u64,
    retries: u8,
}

#[derive(Resource, Default)]
pub struct ProbeRenderer {
    probes: HashMap<usize, Probe>,
}

impl ProbeRenderer {
    pub fn active(&self) -> bool {
        !self.probes.is_empty()
    }

    pub fn capturing(&self) -> usize {
        self.probes.values().filter(|probe| !probe.pending.is_empty()).count()
    }
}

pub fn face_transform(position: Vec3, face: usize) -> Transform {
    let (forward, up) = FACES[face];
    Transform::from_translation(position).looking_to(forward, up)
}

fn cube_image(size: u32) -> Image {
    let mut image = Image::new_uninit(Extent3d { width: size, height: size, depth_or_array_layers: 6 }, TextureDimension::D2, TextureFormat::Rgba16Float, RenderAssetUsages::all());
    image.texture_descriptor.usage = TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST;
    image.texture_view_descriptor = Some(TextureViewDescriptor { dimension: Some(TextureViewDimension::Cube), ..default() });
    image
}

fn face_image(size: u32) -> Image {
    let mut image = Image::new_target_texture(size, size, TextureFormat::Rgba16Float, None);
    image.texture_descriptor.usage |= TextureUsages::COPY_SRC;
    image
}

fn collect(game: &Instance) -> Vec<Instance> {
    let Some(workspace) = game.find_first_child_of_class("Workspace") else {
        return Vec::new();
    };
    workspace.cached_class_matching("reflection_probes", &["ReflectionProbe"], |instance| instance.class_name() == "ReflectionProbe").to_vec()
}

pub fn exposure_compensation(ev100: f32) -> f32 {
    1.2 * 2f32.powf(ev100)
}

fn probe_transform(instance: &Instance, state: &ReflectionProbeState) -> Transform {
    let cframe = crate::instance::medium::world_cframe(instance, state.cframe);
    let mut transform = cframe.to_transform();
    transform.scale = state.size.to_vec3().abs().max(Vec3::splat(0.1));
    transform
}

#[derive(Clone)]
struct CameraLook {
    exposure: Exposure,
    ambient: Option<AmbientLight>,
    fog: Option<DistanceFog>,
    clear: Color,
    atmosphere: bool,
}

fn spawn_rig(commands: &mut Commands, images: &mut Assets<Image>, size: u32, position: Vec3, look: &CameraLook) -> Rig {
    let mut rig = Rig { images: Vec::with_capacity(6), cameras: Vec::with_capacity(6) };
    for face in 0..6 {
        let image = images.add(face_image(size));
        let mut camera = commands.spawn((
            ProbeCamera,
            Camera3d::default(),
            Camera { order: CAMERA_ORDER - face as isize, is_active: false, clear_color: ClearColorConfig::Custom(look.clear), ..default() },
            RenderTarget::Image(ImageRenderTarget { handle: image.clone(), scale_factor: 1.0 }),
            Projection::Perspective(PerspectiveProjection { fov: std::f32::consts::FRAC_PI_2, aspect_ratio: 1.0, near: NEAR, ..default() }),
            face_transform(position, face),
            bevy::camera::Hdr,
            Tonemapping::None,
            DebandDither::Disabled,
            Msaa::Off,
            look.exposure,
        ));
        if let Some(ambient) = look.ambient.clone() {
            camera.insert(ambient);
        }
        if let Some(fog) = look.fog.clone() {
            camera.insert(fog);
        }
        if look.atmosphere {
            camera.insert(AtmosphereSettings::default());
        }
        rig.cameras.push(camera.id());
        rig.images.push(image);
    }
    rig
}

fn drop_rig(commands: &mut Commands, images: &mut Assets<Image>, rig: Rig) {
    for camera in rig.cameras {
        commands.entity(camera).try_despawn();
    }
    for image in rig.images {
        images.remove(image.id());
    }
}

type ProbeCameraQuery<'a> = (Entity, &'a mut Camera, &'a mut Transform, &'a mut Exposure, Option<&'a mut AmbientLight>, Option<&'a mut DistanceFog>, Has<AtmosphereSettings>);

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn render_reflection_probes(
    mut commands: Commands,
    game: Res<ActiveGame>,
    environment: Res<Environment>,
    clear: Res<ClearColor>,
    time: Res<Time>,
    mut renderer: ResMut<ProbeRenderer>,
    mut copies: ResMut<ProbeCopies>,
    mut images: ResMut<Assets<Image>>,
    game_cameras: Query<(&Exposure, Option<&AmbientLight>, Option<&DistanceFog>), (With<GameCamera>, Without<ProbeCamera>)>,
    mut probe_cameras: Query<ProbeCameraQuery, (With<ProbeCamera>, Without<GameCamera>, Without<ProbeVisual>)>,
    mut visuals: Query<(&mut LightProbe, &mut Transform, &mut ParallaxCorrection, Option<&mut EnvironmentMapLight>, Has<GeneratedEnvironmentMapLight>), (With<ProbeVisual>, Without<ProbeCamera>)>,
) {
    copies.0.clear();
    let enabled = environment.manager.reflection_probes_enabled;
    let found = if enabled { game.0.as_ref().map(collect).unwrap_or_default() } else { Vec::new() };
    let physical = environment.physical();
    let look = game_cameras.iter().next().map(|(exposure, ambient, fog)| CameraLook { exposure: *exposure, ambient: ambient.cloned(), fog: fog.cloned(), clear: clear.0, atmosphere: physical });
    let renderer = &mut *renderer;
    let mut seen = HashSet::with_capacity(found.len());
    let delta = time.delta_secs();
    for instance in found {
        let Some(state) = instance.with_state(|state: &ReflectionProbeState| state.clone()) else {
            continue;
        };
        if !state.enabled {
            continue;
        }
        let key = instance.ptr_id();
        let size = state.face_size();
        if renderer.probes.get(&key).is_some_and(|probe| probe.size != size)
            && let Some(old) = renderer.probes.remove(&key)
        {
            commands.entity(old.entity).try_despawn();
            images.remove(old.cube.id());
            if let Some(rig) = old.rig {
                drop_rig(&mut commands, &mut images, rig);
            }
        }
        seen.insert(key);
        let transform = probe_transform(&instance, &state);
        let parallax = if state.box_projection { ParallaxCorrection::Auto } else { ParallaxCorrection::None };
        let falloff = Vec3::splat(state.falloff.clamp(0.0, 1.0));
        let probe = renderer.probes.entry(key).or_insert_with(|| {
            let cube = images.add(cube_image(size));
            let entity = commands.spawn((ProbeVisual, LightProbe { falloff }, transform, parallax, Visibility::Visible)).id();
            Probe { entity, cube, size, rig: None, pending: Vec::new(), captured: false, refreshes: state.refreshes, timer: 0.0, filter: 0, exposure: 1.0, mode: state.mode, incomplete: 0, retries: 0 }
        });
        let Some(look) = look.as_ref() else {
            continue;
        };
        let refresh = probe.refreshes != state.refreshes || probe.mode != state.mode;
        if refresh {
            probe.retries = 0;
        }
        probe.refreshes = state.refreshes;
        probe.mode = state.mode;
        probe.timer += delta;
        let due = probe.pending.is_empty()
            && match state.mode {
                ReflectionProbeMode::Baked => !probe.captured || refresh,
                ReflectionProbeMode::Realtime => !probe.captured || refresh || probe.timer >= state.update_interval,
            };
        let mut fresh = false;
        if due {
            probe.timer = 0.0;
            probe.pending = (0..6).rev().collect();
            probe.exposure = exposure_compensation(look.exposure.ev100);
            probe.incomplete = INCOMPLETE_CAPTURES.load(Ordering::Acquire);
            if probe.rig.is_none() {
                probe.rig = Some(spawn_rig(&mut commands, &mut images, size, transform.translation, look));
                fresh = true;
            }
        }
        let face = if fresh { None } else { probe.pending.pop() };
        if let Some(rig) = &probe.rig {
            for (index, camera) in rig.cameras.iter().enumerate() {
                let Ok((entity, mut camera, mut camera_transform, mut exposure, ambient, fog, atmosphere)) = probe_cameras.get_mut(*camera) else {
                    continue;
                };
                let active = face == Some(index);
                if camera.is_active != active {
                    camera.is_active = active;
                }
                if !active {
                    continue;
                }
                let target = face_transform(transform.translation, index);
                if *camera_transform != target {
                    *camera_transform = target;
                }
                if exposure.ev100 != look.exposure.ev100 {
                    *exposure = look.exposure;
                }
                if let (Some(mut ambient), Some(wanted)) = (ambient, look.ambient.as_ref()) {
                    ambient.color = wanted.color;
                    ambient.brightness = wanted.brightness;
                }
                if let (Some(mut fog), Some(wanted)) = (fog, look.fog.as_ref()) {
                    *fog = wanted.clone();
                }
                camera.clear_color = ClearColorConfig::Custom(look.clear);
                if atmosphere != look.atmosphere {
                    if look.atmosphere {
                        commands.entity(entity).insert(AtmosphereSettings::default());
                    } else {
                        commands.entity(entity).remove::<AtmosphereSettings>();
                    }
                }
                copies.0.push(ProbeCopy { face: rig.images[index].id(), cube: probe.cube.id(), layer: index as u32, size });
            }
        }
        if face.is_some() && probe.pending.is_empty() {
            probe.captured = true;
            probe.filter = FILTER_FRAMES + 1;
        }
        let intensity = probe.exposure * state.intensity;
        if let Ok((mut light_probe, mut current, mut correction, environment_map, generated)) = visuals.get_mut(probe.entity) {
            if *current != transform {
                *current = transform;
            }
            if light_probe.falloff != falloff {
                light_probe.falloff = falloff;
            }
            if std::mem::discriminant(&*correction) != std::mem::discriminant(&parallax) {
                *correction = parallax;
            }
            if let Some(mut map) = environment_map
                && map.intensity != intensity
            {
                map.intensity = intensity;
            }
            if probe.filter > 0 {
                probe.filter -= 1;
                if probe.filter == FILTER_FRAMES {
                    commands.entity(probe.entity).insert(GeneratedEnvironmentMapLight { environment_map: probe.cube.clone(), intensity, ..default() });
                } else if probe.filter == 0 && generated {
                    commands.entity(probe.entity).remove::<GeneratedEnvironmentMapLight>();
                    if INCOMPLETE_CAPTURES.load(Ordering::Acquire) != probe.incomplete && probe.retries < MAX_RETRIES {
                        probe.retries += 1;
                        probe.captured = false;
                    } else if state.mode == ReflectionProbeMode::Baked
                        && let Some(rig) = probe.rig.take()
                    {
                        probe.retries = 0;
                        drop_rig(&mut commands, &mut images, rig);
                    }
                }
            }
        }
    }
    renderer.probes.retain(|key, probe| {
        let keep = seen.contains(key);
        if !keep {
            commands.entity(probe.entity).try_despawn();
            images.remove(probe.cube.id());
            if let Some(rig) = probe.rig.take() {
                drop_rig(&mut commands, &mut images, rig);
            }
        }
        keep
    });
}

fn copy_probe_faces(copies: Option<Res<ProbeCopies>>, images: Res<RenderAssets<GpuImage>>, pipelines: Res<PipelineCache>, device: Res<RenderDevice>, mut pending: ResMut<PendingCommandBuffers>) {
    let Some(copies) = copies.filter(|copies| !copies.0.is_empty()) else {
        return;
    };
    let mut encoder = device.create_command_encoder(&bevy::render::render_resource::CommandEncoderDescriptor { label: Some("shade_probe_copy") });
    let mut recorded = false;
    for copy in &copies.0 {
        let (Some(face), Some(cube)) = (images.get(copy.face), images.get(copy.cube)) else {
            continue;
        };
        if face.texture_descriptor.size.width != copy.size || cube.texture_descriptor.size.width != copy.size {
            continue;
        }
        encoder.copy_texture_to_texture(
            wgpu::TexelCopyTextureInfo { texture: &face.texture, mip_level: 0, origin: Origin3d::ZERO, aspect: TextureAspect::All },
            wgpu::TexelCopyTextureInfo { texture: &cube.texture, mip_level: 0, origin: Origin3d { x: 0, y: 0, z: copy.layer }, aspect: TextureAspect::All },
            Extent3d { width: copy.size, height: copy.size, depth_or_array_layers: 1 },
        );
        recorded = true;
    }
    if recorded {
        pending.push_encoder(encoder, "shade_probe_copy");
        if pipelines.waiting_pipelines().next().is_some() {
            INCOMPLETE_CAPTURES.fetch_add(1, Ordering::AcqRel);
        }
    }
}

type FilterScratch = (Or<(With<IntermediateTextures>, With<GeneratorBindGroups>)>, Without<RenderEnvironmentMap>);

fn release_filter_scratch(mut commands: Commands, stale: Query<Entity, FilterScratch>) {
    for entity in &stale {
        commands.entity(entity).remove::<(IntermediateTextures, GeneratorBindGroups)>();
    }
}

pub struct ReflectionProbePlugin;

impl Plugin for ReflectionProbePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<ProbeRenderer>().init_resource::<ProbeCopies>().add_plugins(ExtractResourcePlugin::<ProbeCopies>::default());
        if let Some(render_app) = app.get_sub_app_mut(RenderApp) {
            render_app
                .add_systems(RenderGraph, copy_probe_faces.in_set(RenderGraphSystems::Render).after(bevy::core_pipeline::schedule::camera_driver))
                .add_systems(Render, release_filter_scratch.in_set(RenderSystems::PrepareResources));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cube_face(direction: Vec3) -> (usize, Vec2) {
        let sample = Vec3::new(direction.x, direction.y, -direction.z);
        let magnitude = sample.abs();
        let (face, major, sc, tc) = if magnitude.x >= magnitude.y && magnitude.x >= magnitude.z {
            if sample.x > 0.0 { (0, sample.x, -sample.z, -sample.y) } else { (1, sample.x, sample.z, -sample.y) }
        } else if magnitude.y >= magnitude.z {
            if sample.y > 0.0 { (2, sample.y, sample.x, sample.z) } else { (3, sample.y, sample.x, -sample.z) }
        } else if sample.z > 0.0 {
            (4, sample.z, sample.x, -sample.y)
        } else {
            (5, sample.z, -sample.x, -sample.y)
        };
        (face, Vec2::new(sc, tc) / major.abs())
    }

    #[test]
    fn face_cameras_match_the_cubemap_layout() {
        for face in 0..6 {
            let transform = face_transform(Vec3::ZERO, face);
            for (screen, expected) in [(Vec2::new(0.5, 0.25), Vec2::new(0.5, -0.25)), (Vec2::new(-0.3, 0.6), Vec2::new(-0.3, -0.6)), (Vec2::ZERO, Vec2::ZERO)] {
                let direction = (transform.forward().as_vec3() + transform.right().as_vec3() * screen.x + transform.up().as_vec3() * screen.y).normalize();
                let (hit, uv) = cube_face(direction);
                assert_eq!(hit, face, "face {face} screen {screen}");
                assert!((uv - expected).length() < 1e-4, "face {face} screen {screen}: {uv} != {expected}");
            }
        }
        assert!((exposure_compensation(0.0) - 1.2).abs() < 1e-6);
        assert!((exposure_compensation(9.7) * Exposure { ev100: 9.7 }.exposure() - 1.0).abs() < 1e-4);
    }
}
