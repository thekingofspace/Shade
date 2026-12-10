use std::collections::{HashMap, HashSet};

use bevy::asset::RenderAssetUsages;
use bevy::image::{ImageAddressMode, ImageSampler, ImageSamplerDescriptor};
use bevy::light::{FogVolume, VolumetricFog, VolumetricLight};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

use super::environment::Environment;
use super::fog_masks::{self, Display, MaskState};
use super::{ActiveGame, GameCamera};
use crate::instance::Instance;
use crate::instance::lighting::LightManagerState;
use crate::instance::light_effects::FogVolumeState;

pub const NOISE_SIZE: usize = 32;
pub const NOISE_LEVELS: f32 = 10.0;
const NOISE_OCTAVES: u32 = 4;
const MAX_LIGHT_COMPENSATION: f32 = 64.0;
const FOG_SHADER: &str = include_str!("volumetric_fog.wesl");
const BEVY_FOG_SHADER: &str = "bevy_pbr/volumetric_fog/volumetric_fog.wesl";

pub fn override_fog_shader(app: &mut App) {
    if let Some(registry) = app.world().get_resource::<bevy::asset::io::embedded::EmbeddedAssetRegistry>() {
        let source = std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/src/render/volumetric_fog.wesl"));
        registry.insert_asset(source, std::path::Path::new(BEVY_FOG_SHADER), FOG_SHADER.as_bytes());
    }
}

#[derive(Component)]
pub struct FogVolumeVisual;

#[derive(Default)]
struct Volume {
    entity: Option<Entity>,
    offset: Vec3,
    mask: Option<Box<MaskState>>,
}

#[derive(Resource, Default)]
pub struct FogVolumeRenderer {
    volumes: HashMap<usize, Volume>,
    noise: Option<std::sync::Arc<Vec<u8>>>,
    noise_pending: Option<crossbeam_channel::Receiver<Vec<u8>>>,
    textures: HashMap<u8, Handle<Image>>,
}

impl FogVolumeRenderer {
    pub fn active(&self) -> bool {
        self.volumes.values().any(|volume| volume.entity.is_some())
    }
}

fn hash(x: i32, y: i32, z: i32, seed: u32) -> f32 {
    let mut value = (x as u32).wrapping_mul(0x8da6_b343) ^ (y as u32).wrapping_mul(0xd816_3841) ^ (z as u32).wrapping_mul(0xcb1a_b31f) ^ seed.wrapping_mul(0x9e37_79b9);
    value ^= value >> 13;
    value = value.wrapping_mul(0x5bd1_e995);
    value ^= value >> 15;
    (value & 0xffff) as f32 / 65535.0
}

fn smooth(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

fn lattice(point: Vec3, period: i32, seed: u32) -> f32 {
    let base = point.floor();
    let fraction = point - base;
    let (x0, y0, z0) = (base.x as i32, base.y as i32, base.z as i32);
    let corner = |dx: i32, dy: i32, dz: i32| hash((x0 + dx).rem_euclid(period), (y0 + dy).rem_euclid(period), (z0 + dz).rem_euclid(period), seed);
    let (u, v, w) = (smooth(fraction.x), smooth(fraction.y), smooth(fraction.z));
    let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;
    let x00 = lerp(corner(0, 0, 0), corner(1, 0, 0), u);
    let x10 = lerp(corner(0, 1, 0), corner(1, 1, 0), u);
    let x01 = lerp(corner(0, 0, 1), corner(1, 0, 1), u);
    let x11 = lerp(corner(0, 1, 1), corner(1, 1, 1), u);
    lerp(lerp(x00, x10, v), lerp(x01, x11, v), w)
}

pub fn tiling_noise(size: usize) -> Vec<u8> {
    let mut values = Vec::with_capacity(size * size * size);
    let mut low = f32::MAX;
    let mut high = f32::MIN;
    for z in 0..size {
        for y in 0..size {
            for x in 0..size {
                let mut total = 0.0;
                let mut amplitude = 1.0;
                for octave in 0..NOISE_OCTAVES {
                    let period = 4 << octave;
                    let scale = period as f32 / size as f32;
                    let point = Vec3::new(x as f32, y as f32, z as f32) * scale;
                    total += lattice(point, period, octave + 1) * amplitude;
                    amplitude *= 0.5;
                }
                low = low.min(total);
                high = high.max(total);
                values.push(total);
            }
        }
    }
    let range = (high - low).max(1e-5);
    values.into_iter().map(|value| (((value - low) / range).powf(1.6) * 255.0).round() as u8).collect()
}

pub fn noise_level(noise: f32) -> u8 {
    (noise.clamp(0.0, 1.0) * NOISE_LEVELS).round() as u8
}

pub fn noise_amount(level: u8) -> f32 {
    level as f32 / NOISE_LEVELS
}

pub fn mixed_noise(base: &[u8], level: u8) -> Vec<u8> {
    let amount = noise_amount(level);
    base.iter().map(|value| (((1.0 - amount) + amount * (*value as f32 / 255.0)) * 255.0).round() as u8).collect()
}

pub fn noise_compensation(level: u8, base: &[u8]) -> f32 {
    if base.is_empty() {
        return 1.0;
    }
    let mean = base.iter().map(|value| *value as f32 / 255.0).sum::<f32>() / base.len() as f32;
    let amount = noise_amount(level);
    1.0 / ((1.0 - amount) + amount * mean).max(0.05)
}

fn noise_image(data: Vec<u8>) -> Image {
    let size = NOISE_SIZE as u32;
    let mut image = Image::new(Extent3d { width: size, height: size, depth_or_array_layers: size }, TextureDimension::D3, data, TextureFormat::R8Unorm, RenderAssetUsages::RENDER_WORLD);
    let mut sampler = ImageSamplerDescriptor::linear();
    sampler.set_address_mode(ImageAddressMode::Repeat);
    image.sampler = ImageSampler::Descriptor(sampler);
    image
}

fn collect(game: &Instance) -> Vec<Instance> {
    let Some(workspace) = game.find_first_child_of_class("Workspace") else {
        return Vec::new();
    };
    workspace.cached_class_matching("fog_volumes", &["FogVolume"], |instance| instance.class_name() == "FogVolume").to_vec()
}

fn shown(state: &FogVolumeState, manager: &LightManagerState) -> bool {
    state.enabled && manager.volumetrics_enabled && state.density > 0.0 && state.size.x > 0.0 && state.size.y > 0.0 && state.size.z > 0.0
}

pub fn light_compensation(density: f32, absorption: f32, scattering: f32, size: Vec3) -> f32 {
    let radius = (size.abs() * 0.5).length();
    (0.5 * density.max(0.0) * radius * (absorption + scattering).max(0.0)).exp().min(MAX_LIGHT_COMPENSATION)
}

pub fn volume_transform(instance: &Instance, state: &FogVolumeState, camera: Option<Vec3>) -> Transform {
    let cframe = crate::instance::medium::world_cframe(instance, state.cframe);
    let mut transform = cframe.to_transform();
    if state.follow_camera
        && let Some(camera) = camera
    {
        transform.translation = camera + state.cframe.position().to_vec3();
    }
    transform.scale = state.size.to_vec3().abs().max(Vec3::splat(0.01));
    transform
}

#[allow(clippy::too_many_arguments)]
pub fn render_fog_volumes(
    mut commands: Commands,
    game: Res<ActiveGame>,
    environment: Res<Environment>,
    time: Res<Time>,
    mut renderer: ResMut<FogVolumeRenderer>,
    mut images: ResMut<Assets<Image>>,
    mut visuals: Query<(&mut FogVolume, &mut Transform), (With<FogVolumeVisual>, Without<GameCamera>)>,
    camera_transforms: Query<&Transform, (With<GameCamera>, Without<FogVolumeVisual>)>,
    mut cameras: Query<(Entity, Option<&mut VolumetricFog>), super::hooks::GameViews>,
) {
    let manager = &environment.manager;
    let found = game.0.as_ref().map(collect).unwrap_or_default();
    let camera = camera_transforms.iter().next().map(|transform| transform.translation);
    let renderer = &mut *renderer;
    if let Some(receiver) = &renderer.noise_pending
        && let Ok(noise) = receiver.try_recv()
    {
        renderer.noise = Some(std::sync::Arc::new(noise));
        renderer.noise_pending = None;
    }
    let overlap = crate::overlap_box::active().then(crate::overlap_box::snapshot);
    let mut seen = HashSet::with_capacity(found.len());
    let delta = time.delta_secs();
    for instance in found {
        let Some(state) = instance.with_state(|state: &FogVolumeState| state.clone()) else {
            continue;
        };
        if !shown(&state, manager) {
            continue;
        }
        let key = instance.ptr_id();
        seen.insert(key);
        let transform = volume_transform(&instance, &state, camera);
        let level = noise_level(state.noise);
        let base = if level == 0 {
            None
        } else if let Some(base) = renderer.noise.clone() {
            Some(base)
        } else {
            if renderer.noise_pending.is_none() {
                let (sender, receiver) = crossbeam_channel::bounded(1);
                crate::tasks::spawn_blocking(move || {
                    let _ = sender.send(tiling_noise(NOISE_SIZE));
                });
                renderer.noise_pending = Some(receiver);
            }
            None
        };
        let density = state.density * base.as_deref().map_or(1.0, |base| noise_compensation(level, base));
        let volume = renderer.volumes.entry(key).or_default();
        let scale = transform.scale;
        volume.offset -= state.wind.to_vec3() / scale * delta;
        volume.offset = Vec3::new(volume.offset.x.rem_euclid(1.0), volume.offset.y.rem_euclid(1.0), volume.offset.z.rem_euclid(1.0));
        let layer = overlap.as_ref().and_then(|snapshot| snapshot.part_key(&instance).map(|layer| (snapshot, layer)));
        let display = match layer {
            Some((snapshot, layer)) => {
                let request = fog_masks::Request {
                    snapshot,
                    key: layer,
                    transform,
                    noise: (level > 0).then_some((level, volume.offset)),
                    base: base.as_ref(),
                    displayed: volume.entity.is_some(),
                };
                fog_masks::update(volume.mask.get_or_insert_with(Box::default), request, &mut images)
            }
            None => {
                if let Some(image) = volume.mask.take().and_then(|mut mask| mask.take_image()) {
                    images.remove(&image);
                }
                Display::Plain
            }
        };
        let (transform, texture, offset) = match display {
            Display::Hidden => {
                if let Some(entity) = volume.entity.take() {
                    commands.entity(entity).despawn();
                }
                continue;
            }
            Display::Plain => (transform, base.as_ref().map(|base| renderer.textures.entry(level).or_insert_with(|| images.add(noise_image(mixed_noise(base, level)))).clone()), volume.offset),
            Display::Masked(transform, image) => (transform, Some(image), Vec3::ZERO),
        };
        let desired = FogVolume {
            fog_color: state.color.to_bevy(),
            density_factor: density,
            density_texture: texture,
            density_texture_offset: offset,
            absorption: state.absorption,
            scattering: state.scattering,
            scattering_asymmetry: state.asymmetry.clamp(-0.95, 0.95),
            light_tint: state.light_tint.to_bevy(),
            light_intensity: state.light_intensity * light_compensation(density, state.absorption, state.scattering, transform.scale),
        };
        let Some(entity) = volume.entity else {
            volume.entity = Some(commands.spawn((FogVolumeVisual, desired, transform, Visibility::Visible)).id());
            continue;
        };
        if let Ok((mut fog, mut current)) = visuals.get_mut(entity) {
            if *current != transform {
                *current = transform;
            }
            let differs = fog.fog_color != desired.fog_color
                || fog.density_factor != desired.density_factor
                || fog.density_texture != desired.density_texture
                || fog.density_texture_offset != desired.density_texture_offset
                || fog.absorption != desired.absorption
                || fog.scattering != desired.scattering
                || fog.scattering_asymmetry != desired.scattering_asymmetry
                || fog.light_tint != desired.light_tint
                || fog.light_intensity != desired.light_intensity;
            if differs {
                *fog = desired;
            }
        }
    }
    renderer.volumes.retain(|key, volume| {
        let keep = seen.contains(key);
        if !keep {
            if let Some(entity) = volume.entity.take() {
                commands.entity(entity).despawn();
            }
            if let Some(image) = volume.mask.take().and_then(|mut mask| mask.take_image()) {
                images.remove(&image);
            }
        }
        keep
    });
    if renderer.volumes.is_empty() && !renderer.textures.is_empty() {
        for (_, texture) in renderer.textures.drain() {
            images.remove(&texture);
        }
    }
    let active = renderer.active();
    let steps = manager.volumetric_steps.clamp(4, 256) as u32;
    let ambient = environment.fog_color().unwrap_or(crate::datatypes::Color3::WHITE).to_bevy();
    let ambient_intensity = 0.05 + 0.1 * environment.sky_light();
    for (entity, fog) in &mut cameras {
        match (fog, active) {
            (Some(mut fog), true) => {
                if fog.step_count != steps || fog.ambient_color != ambient || (fog.ambient_intensity - ambient_intensity).abs() > 1e-3 {
                    fog.step_count = steps;
                    fog.ambient_color = ambient;
                    fog.ambient_intensity = ambient_intensity;
                }
            }
            (None, true) => {
                commands.entity(entity).insert(VolumetricFog { ambient_color: ambient, ambient_intensity, jitter: 0.0, step_count: steps });
            }
            (Some(_), false) => {
                commands.entity(entity).remove::<VolumetricFog>();
            }
            (None, false) => {}
        }
    }
}

pub fn sun_volumetric(commands: &mut Commands, sun: Entity, environment: &Environment) {
    let manager = &environment.manager;
    if manager.sun_volumetric && manager.volumetrics_enabled {
        commands.entity(sun).insert(VolumetricLight);
    } else {
        commands.entity(sun).remove::<VolumetricLight>();
    }
}

pub fn light_volumetric(state_volumetric: bool, manager: &LightManagerState) -> bool {
    state_volumetric && manager.volumetrics_enabled
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::datatypes::{CFrame, Vector3};
    use crate::instance::light_effects::FogVolume as FogVolumeInstance;
    use crate::instance::{ClassHandle, Part};

    #[test]
    fn noise_tiles_and_mixes() {
        let base = tiling_noise(8);
        assert_eq!(base.len(), 512);
        assert!(base.iter().any(|value| *value > 200));
        assert!(base.iter().any(|value| *value < 50));
        assert!(mixed_noise(&base, 0).iter().all(|value| *value == 255));
        let full = mixed_noise(&base, 10);
        assert_eq!(full, base);
        assert_eq!(noise_level(0.04), 0);
        assert_eq!(noise_level(0.55), 6);
        assert!((noise_compensation(0, &base) - 1.0).abs() < 1e-6);
        assert!(noise_compensation(10, &base) > 1.0);
        assert!((light_compensation(0.0, 0.3, 0.3, Vec3::splat(100.0)) - 1.0).abs() < 1e-6);
        let small = light_compensation(0.03, 0.3, 0.3, Vec3::splat(10.0));
        let large = light_compensation(0.03, 0.3, 0.3, Vec3::splat(100.0));
        assert!(small > 1.0 && large > small);
        assert_eq!(light_compensation(10.0, 10.0, 10.0, Vec3::splat(1000.0)), MAX_LIGHT_COMPENSATION);
    }

    #[test]
    fn volumes_follow_parts_and_the_camera() {
        let part = Part::new();
        part.update(|state| state.cframe = CFrame::from_position(10.0, 0.0, 0.0));
        let fog = FogVolumeInstance::new();
        fog.set_parent(Some(part.instance())).unwrap();
        let state = FogVolumeState { cframe: CFrame::from_position(0.0, 5.0, 0.0), size: Vector3::new(4.0, 2.0, 6.0), ..FogVolumeState::default() };
        let transform = volume_transform(fog.instance(), &state, None);
        assert_eq!(transform.translation, Vec3::new(10.0, 5.0, 0.0));
        assert_eq!(transform.scale, Vec3::new(4.0, 2.0, 6.0));
        let following = FogVolumeState { follow_camera: true, ..state };
        let transform = volume_transform(fog.instance(), &following, Some(Vec3::new(1.0, 1.0, 1.0)));
        assert_eq!(transform.translation, Vec3::new(1.0, 6.0, 1.0));
        let manager = LightManagerState::default();
        assert!(shown(&FogVolumeState::default(), &manager));
        assert!(!shown(&FogVolumeState::default(), &LightManagerState { volumetrics_enabled: false, ..manager.clone() }));
        assert!(!shown(&FogVolumeState { density: 0.0, ..FogVolumeState::default() }, &manager));
    }
}
