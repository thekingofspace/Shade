use std::collections::HashMap;
use std::f32::consts::{PI, TAU};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use bevy::asset::RenderAssetUsages;
use bevy::image::{Image, ImageSampler};
use bevy::light::{AtmosphereEnvironmentMapLight, EnvironmentMapLight, GeneratedEnvironmentMapLight};
use bevy::pbr::generate::{GeneratorBindGroups, GeneratorPipelines, RenderEnvironmentMap, filtering_system};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, PipelineCache, TextureDimension, TextureFormat, TextureViewDescriptor, TextureViewDimension};
use bevy::render::sync_world::MainEntity;
use bevy::render::{Render, RenderApp, RenderSystems};
use crossbeam_channel::{Receiver, Sender, unbounded};
use parking_lot::Mutex;

use super::environment::Environment;
use crate::enums::LightingTechnology;
use crate::instance::sky::SkySource;
use crate::scene::ActiveProject;
use crate::tasks::spawn_blocking;

pub const DISPLAY_FACE_LIMIT: u32 = 1024;
pub const LIGHTING_FACE: u32 = 256;
const MIN_FACE: u32 = 16;
const MAX_SUPERSAMPLE: u32 = 3;
const REALISTIC_INTENSITY: f32 = 1500.0;
const SOFT_INTENSITY: f32 = 2000.0;
const HIGHLIGHT_RATIO: f32 = 24.0;
const HIGHLIGHT_FLOOR: f32 = 1.0;

#[derive(Clone, Debug, PartialEq, Eq)]
struct SkyKey {
    root: PathBuf,
    source: SkySource,
}

type Built = Result<(Image, Image), String>;

#[derive(Resource)]
pub struct SkyImageCache {
    key: Option<SkyKey>,
    display: Option<Handle<Image>>,
    lighting: Option<Handle<Image>>,
    lighting_source: Option<Image>,
    sender: Sender<(SkyKey, Built)>,
    receiver: Receiver<(SkyKey, Built)>,
}

impl Default for SkyImageCache {
    fn default() -> Self {
        let (sender, receiver) = unbounded();
        Self { key: None, display: None, lighting: None, lighting_source: None, sender, receiver }
    }
}

impl SkyImageCache {
    pub fn display(&self) -> Option<Handle<Image>> {
        self.display.clone()
    }

    pub fn lighting(&self) -> Option<Handle<Image>> {
        self.lighting.clone()
    }
}

#[derive(Component)]
pub struct SkyImageLight {
    source: AssetId<Image>,
}

static FILTERED: LazyLock<Mutex<HashMap<Entity, u32>>> = LazyLock::new(Default::default);
const FILTER_PASSES: u32 = 2;

pub struct SkyImagePlugin;

impl Plugin for SkyImagePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<SkyImageCache>().add_systems(
            Update,
            (prepare_sky_image, apply_sky_lighting)
                .chain()
                .after(super::environment::gather_environment)
                .before(super::environment::apply_atmosphere),
        );
        app.add_systems(Update, throttle_atmosphere_lighting.after(super::environment::apply_atmosphere));
        if let Some(render_app) = app.get_sub_app_mut(RenderApp) {
            render_app.add_systems(Render, note_filtered.after(filtering_system).before(RenderSystems::Render));
        }
    }
}

const SKY_KEY_STEPS: f32 = 256.0;
const HAZE_KEY_STEPS: f32 = 50.0;

#[derive(Component)]
pub struct AtmosphereLighting {
    source: Handle<Image>,
    key: [i32; 7],
}

fn atmosphere_key(environment: &Environment) -> [i32; 7] {
    let quantize = |value: f32, steps: f32| (value * steps).round() as i32;
    [
        quantize(environment.sun.x, SKY_KEY_STEPS),
        quantize(environment.sun.y, SKY_KEY_STEPS),
        quantize(environment.sun.z, SKY_KEY_STEPS),
        quantize(environment.moon.x, SKY_KEY_STEPS),
        quantize(environment.moon.y, SKY_KEY_STEPS),
        quantize(environment.moon.z, SKY_KEY_STEPS),
        quantize(environment.haze(), HAZE_KEY_STEPS),
    ]
}

type AtmosphereCamera<'a> = (Entity, &'a AtmosphereEnvironmentMapLight, Option<&'a GeneratedEnvironmentMapLight>, Has<EnvironmentMapLight>, Option<&'a mut AtmosphereLighting>);

pub fn throttle_atmosphere_lighting(
    mut commands: Commands,
    environment: Res<Environment>,
    mut cameras: Query<AtmosphereCamera, super::hooks::GameViews>,
    stale: Query<Entity, (With<AtmosphereLighting>, Without<AtmosphereEnvironmentMapLight>)>,
) {
    for entity in &stale {
        forget_filtered(entity);
        commands.entity(entity).remove::<AtmosphereLighting>();
    }
    let key = atmosphere_key(&environment);
    for (entity, light, generated, has_light, state) in &mut cameras {
        match (generated, state) {
            (Some(generated), None) => {
                forget_filtered(entity);
                commands.entity(entity).insert(AtmosphereLighting { source: generated.environment_map.clone(), key });
            }
            (Some(generated), Some(mut state)) => {
                if generated.environment_map != state.source || state.key != key {
                    state.source = generated.environment_map.clone();
                    state.key = key;
                    forget_filtered(entity);
                } else if has_light && take_filtered(entity) {
                    commands.entity(entity).remove::<GeneratedEnvironmentMapLight>();
                }
            }
            (None, Some(mut state)) => {
                if state.key != key || !has_light {
                    state.key = key;
                    forget_filtered(entity);
                    commands.entity(entity).insert(GeneratedEnvironmentMapLight {
                        environment_map: state.source.clone(),
                        intensity: light.intensity,
                        rotation: Quat::IDENTITY,
                        affects_lightmapped_mesh_diffuse: light.affects_lightmapped_mesh_diffuse,
                    });
                }
            }
            (None, None) => {}
        }
    }
}

fn note_filtered(
    views: Query<&MainEntity, (With<RenderEnvironmentMap>, With<GeneratorBindGroups>)>,
    pipelines: Option<Res<GeneratorPipelines>>,
    cache: Res<PipelineCache>,
) {
    let Some(pipelines) = pipelines else {
        return;
    };
    let ready = [pipelines.downsample_first, pipelines.downsample_second, pipelines.copy, pipelines.radiance, pipelines.irradiance]
        .into_iter()
        .all(|id| cache.get_compute_pipeline(id).is_some());
    if !ready || views.is_empty() {
        return;
    }
    let compiling = cache.waiting_pipelines().next().is_some();
    let mut filtered = FILTERED.lock();
    for view in &views {
        let passes = filtered.entry(view.id()).or_default();
        if *passes > 0 || !compiling {
            *passes += 1;
        }
    }
}

fn take_filtered(entity: Entity) -> bool {
    let mut filtered = FILTERED.lock();
    if filtered.get(&entity).is_some_and(|passes| *passes >= FILTER_PASSES) {
        filtered.remove(&entity);
        return true;
    }
    false
}

fn forget_filtered(entity: Entity) {
    FILTERED.lock().remove(&entity);
}

pub fn rotation(degrees: f32) -> Quat {
    Quat::from_rotation_y(degrees.to_radians())
}

pub fn prepare_sky_image(
    mut environment: ResMut<Environment>,
    project: Option<Res<ActiveProject>>,
    mut cache: ResMut<SkyImageCache>,
    mut images: ResMut<Assets<Image>>,
) {
    let root = project.as_ref().map(|project| project.vfs.root().to_path_buf());
    let desired = environment
        .sky_image
        .as_ref()
        .and_then(|image| image.source())
        .zip(root)
        .map(|(source, root)| SkyKey { root, source });
    if desired != cache.key {
        cache.key = desired.clone();
        cache.display = None;
        cache.lighting = None;
        if let Some(key) = desired {
            let sender = cache.sender.clone();
            spawn_blocking(move || {
                let built = build(&key.root, &key.source);
                let _ = sender.send((key, built));
            });
        }
    }
    if cache.key.is_none() {
        cache.lighting_source = None;
        if let Some(handle) = cache.lighting.take() {
            images.remove(&handle);
        }
    }
    for (key, built) in cache.receiver.try_iter().collect::<Vec<_>>() {
        if Some(&key) != cache.key.as_ref() {
            continue;
        }
        match built {
            Ok((display, lighting)) => {
                cache.display = Some(images.add(display));
                cache.lighting_source = Some(lighting);
                if let Some(handle) = cache.lighting.take() {
                    images.remove(&handle);
                }
            }
            Err(message) => bevy::log::warn!("sky image failed to load: {message}"),
        }
    }
    let wanted = environment.manager.sky_lighting_enabled && environment.sky_image.as_ref().is_some_and(|image| image.use_for_lighting);
    environment.sky_lighting = sync_lighting(&mut cache, &mut images, wanted);
}

fn sync_lighting(cache: &mut SkyImageCache, images: &mut Assets<Image>, wanted: bool) -> bool {
    if wanted && cache.lighting.is_none() {
        cache.lighting = cache.lighting_source.clone().map(|image| images.add(image));
    } else if !wanted && let Some(handle) = cache.lighting.take() {
        images.remove(&handle);
    }
    wanted && cache.lighting.is_some()
}

type LightCamera<'a> = (
    Entity,
    Option<&'a mut GeneratedEnvironmentMapLight>,
    Option<&'a mut EnvironmentMapLight>,
    Option<&'a SkyImageLight>,
);

pub fn apply_sky_lighting(
    mut commands: Commands,
    environment: Res<Environment>,
    cache: Res<SkyImageCache>,
    mut cameras: Query<LightCamera, super::hooks::GameViews>,
) {
    let desired = environment.sky_image.as_ref().filter(|_| environment.sky_lighting).zip(cache.lighting()).map(|(image, handle)| {
        let base = if environment.technology == LightingTechnology::Realistic { REALISTIC_INTENSITY } else { SOFT_INTENSITY };
        let intensity = base * image.lighting_brightness * environment.manager.ambient_brightness;
        (handle, intensity, rotation(image.rotation))
    });
    for (entity, generated, light, ours) in &mut cameras {
        match &desired {
            Some((handle, intensity, rotation)) => {
                let owned = ours.is_some_and(|ours| ours.source == handle.id());
                let filtering = generated.as_ref().is_some_and(|generated| generated.environment_map == *handle);
                if !owned || (!filtering && light.is_none()) {
                    forget_filtered(entity);
                    commands.entity(entity).remove::<EnvironmentMapLight>().insert((
                        GeneratedEnvironmentMapLight { environment_map: handle.clone(), intensity: *intensity, rotation: *rotation, ..default() },
                        SkyImageLight { source: handle.id() },
                    ));
                    continue;
                }
                if filtering && light.is_some() && take_filtered(entity) {
                    commands.entity(entity).remove::<GeneratedEnvironmentMapLight>();
                }
                if let Some(mut generated) = generated
                    && (generated.intensity != *intensity || generated.rotation != *rotation)
                {
                    generated.intensity = *intensity;
                    generated.rotation = *rotation;
                }
                if let Some(mut light) = light
                    && (light.intensity != *intensity || light.rotation != *rotation)
                {
                    light.intensity = *intensity;
                    light.rotation = *rotation;
                }
            }
            None => {
                if ours.is_some() {
                    forget_filtered(entity);
                    commands.entity(entity).remove::<(GeneratedEnvironmentMapLight, EnvironmentMapLight, SkyImageLight)>();
                }
            }
        }
    }
}

#[derive(Clone, Debug)]
pub struct Pixels {
    pub width: u32,
    pub height: u32,
    pub data: Vec<[f32; 4]>,
}

impl Pixels {
    fn texel(&self, x: i64, y: i64, wrap: bool) -> [f32; 4] {
        let width = self.width as i64;
        let height = self.height as i64;
        let x = if wrap { x.rem_euclid(width) } else { x.clamp(0, width - 1) };
        let y = y.clamp(0, height - 1);
        self.data[(y * width + x) as usize]
    }

    pub fn sample(&self, u: f32, v: f32, wrap: bool) -> [f32; 4] {
        let x = u * self.width as f32 - 0.5;
        let y = v * self.height as f32 - 0.5;
        let (x0, y0) = (x.floor(), y.floor());
        let (fx, fy) = (x - x0, y - y0);
        let (x0, y0) = (x0 as i64, y0 as i64);
        let a = self.texel(x0, y0, wrap);
        let b = self.texel(x0 + 1, y0, wrap);
        let c = self.texel(x0, y0 + 1, wrap);
        let d = self.texel(x0 + 1, y0 + 1, wrap);
        std::array::from_fn(|channel| {
            let top = a[channel] + (b[channel] - a[channel]) * fx;
            let bottom = c[channel] + (d[channel] - c[channel]) * fx;
            top + (bottom - top) * fy
        })
    }
}

pub fn texel_direction(face: usize, u: f32, v: f32) -> Vec3 {
    let gpu = match face {
        0 => Vec3::new(1.0, -v, -u),
        1 => Vec3::new(-1.0, -v, u),
        2 => Vec3::new(u, 1.0, v),
        3 => Vec3::new(u, -1.0, -v),
        4 => Vec3::new(u, -v, 1.0),
        _ => Vec3::new(-u, -v, -1.0),
    };
    Vec3::new(gpu.x, gpu.y, -gpu.z).normalize()
}

const USER_FACES: [(Vec3, Vec3, Vec3); 6] = [
    (Vec3::X, Vec3::Z, Vec3::Y),
    (Vec3::NEG_X, Vec3::NEG_Z, Vec3::Y),
    (Vec3::Y, Vec3::X, Vec3::Z),
    (Vec3::NEG_Y, Vec3::X, Vec3::NEG_Z),
    (Vec3::NEG_Z, Vec3::X, Vec3::Y),
    (Vec3::Z, Vec3::NEG_X, Vec3::Y),
];

pub fn face_lookup(direction: Vec3) -> (usize, f32, f32) {
    let abs = direction.abs();
    let face = if abs.x >= abs.y && abs.x >= abs.z {
        if direction.x >= 0.0 { 0 } else { 1 }
    } else if abs.y >= abs.z {
        if direction.y >= 0.0 { 2 } else { 3 }
    } else if direction.z <= 0.0 {
        4
    } else {
        5
    };
    let (forward, right, up) = USER_FACES[face];
    let depth = direction.dot(forward).max(1e-6);
    let x = direction.dot(right) / depth;
    let y = direction.dot(up) / depth;
    (face, (x + 1.0) * 0.5, (1.0 - y) * 0.5)
}

pub fn panorama_lookup(direction: Vec3) -> (f32, f32) {
    let u = 0.5 + direction.x.atan2(-direction.z) / TAU;
    let v = direction.y.clamp(-1.0, 1.0).acos() / PI;
    (u, v)
}

pub fn face_size(source_face: u32, limit: u32) -> u32 {
    let size = source_face.clamp(MIN_FACE, limit.max(MIN_FACE));
    1 << (31 - size.leading_zeros())
}

pub struct Cube {
    pub size: u32,
    pub faces: Vec<Vec<[f32; 4]>>,
}

impl Cube {
    pub fn build(size: u32, supersample: u32, sample: impl Fn(Vec3) -> [f32; 4] + Sync) -> Self {
        use rayon::prelude::*;
        let steps = supersample.max(1);
        let weight = 1.0 / (steps * steps) as f32;
        let faces = (0..6usize)
            .into_par_iter()
            .map(|face| {
                (0..size * size)
                    .into_par_iter()
                    .map(|index| {
                        let (x, y) = (index % size, index / size);
                        let mut total = [0.0f32; 4];
                        for sy in 0..steps {
                            for sx in 0..steps {
                                let u = (x as f32 + (sx as f32 + 0.5) / steps as f32) / size as f32 * 2.0 - 1.0;
                                let v = (y as f32 + (sy as f32 + 0.5) / steps as f32) / size as f32 * 2.0 - 1.0;
                                let value = sample(texel_direction(face, u, v));
                                for channel in 0..4 {
                                    total[channel] += value[channel] * weight;
                                }
                            }
                        }
                        total
                    })
                    .collect()
            })
            .collect();
        Self { size, faces }
    }

    pub fn downsample(&self, size: u32) -> Cube {
        if size >= self.size {
            return Cube { size: self.size, faces: self.faces.clone() };
        }
        let factor = self.size / size;
        let weight = 1.0 / (factor * factor) as f32;
        let faces = self
            .faces
            .iter()
            .map(|face| {
                (0..size * size)
                    .map(|index| {
                        let (x, y) = (index % size, index / size);
                        let mut total = [0.0f32; 4];
                        for dy in 0..factor {
                            for dx in 0..factor {
                                let texel = face[((y * factor + dy) * self.size + x * factor + dx) as usize];
                                for channel in 0..4 {
                                    total[channel] += texel[channel] * weight;
                                }
                            }
                        }
                        total
                    })
                    .collect()
            })
            .collect();
        Cube { size, faces }
    }

    pub fn tame_highlights(&mut self) {
        let mut levels: Vec<f32> = self.faces.iter().flatten().map(|texel| luminance(texel)).collect();
        if levels.is_empty() {
            return;
        }
        let middle = levels.len() / 2;
        let median = *levels.select_nth_unstable_by(middle, |a, b| a.total_cmp(b)).1;
        let cap = (median * HIGHLIGHT_RATIO).max(HIGHLIGHT_FLOOR);
        for texel in self.faces.iter_mut().flatten() {
            let level = luminance(texel);
            if level > cap {
                let scale = cap / level;
                for channel in &mut texel[..3] {
                    *channel *= scale;
                }
            }
        }
    }

    pub fn image(&self, format: TextureFormat) -> Image {
        let mut data = Vec::with_capacity((self.size * self.size * 6 * 8) as usize);
        for texel in self.faces.iter().flatten() {
            match format {
                TextureFormat::Rgba8UnormSrgb => {
                    data.extend([encode_srgb(texel[0]), encode_srgb(texel[1]), encode_srgb(texel[2]), (texel[3].clamp(0.0, 1.0) * 255.0).round() as u8]);
                }
                _ => {
                    for channel in texel {
                        data.extend(half(*channel).to_le_bytes());
                    }
                }
            }
        }
        let mut image = Image::new(
            Extent3d { width: self.size, height: self.size, depth_or_array_layers: 6 },
            TextureDimension::D2,
            data,
            format,
            RenderAssetUsages::RENDER_WORLD,
        );
        image.texture_view_descriptor = Some(TextureViewDescriptor { dimension: Some(TextureViewDimension::Cube), ..default() });
        image.sampler = ImageSampler::linear();
        image
    }
}

fn luminance(texel: &[f32; 4]) -> f32 {
    0.2126 * texel[0] + 0.7152 * texel[1] + 0.0722 * texel[2]
}

pub fn half(value: f32) -> u16 {
    let sign = ((value.to_bits() >> 16) & 0x8000) as u16;
    let magnitude = value.abs();
    if magnitude.is_nan() {
        return sign | 0x7e00;
    }
    if magnitude >= 65504.0 {
        return sign | 0x7bff;
    }
    if magnitude < 6.103_515_6e-5 {
        return sign | (magnitude / 5.960_464_5e-8).round() as u16;
    }
    let bits = magnitude.to_bits();
    let exponent = ((bits >> 23) & 0xff) + 15 - 127;
    let mantissa = bits & 0x7f_ffff;
    let mut packed = (exponent << 10) | (mantissa >> 13);
    let rest = mantissa & 0x1fff;
    if rest > 0x1000 || (rest == 0x1000 && packed & 1 == 1) {
        packed += 1;
    }
    sign | packed as u16
}

fn srgb_to_linear(value: f32) -> f32 {
    if value <= 0.04045 { value / 12.92 } else { ((value + 0.055) / 1.055).powf(2.4) }
}

fn encode_srgb(value: f32) -> u8 {
    let value = value.clamp(0.0, 1.0);
    let encoded = if value <= 0.003_130_8 { value * 12.92 } else { 1.055 * value.powf(1.0 / 2.4) - 0.055 };
    (encoded * 255.0).round() as u8
}

fn decode(path: &Path) -> Result<(Pixels, bool), String> {
    let bytes = crate::pack::read(path).map_err(|error| format!("{}: {error}", path.display()))?;
    let format = image::ImageFormat::from_path(path).or_else(|_| image::guess_format(&bytes)).map_err(|error| format!("{}: {error}", path.display()))?;
    let decoded = image::load_from_memory_with_format(&bytes, format).map_err(|error| format!("{}: {error}", path.display()))?;
    let hdr = matches!(decoded, image::DynamicImage::ImageRgb32F(_) | image::DynamicImage::ImageRgba32F(_));
    let rgba = decoded.into_rgba32f();
    let (width, height) = rgba.dimensions();
    let data = rgba
        .pixels()
        .map(|pixel| {
            let [r, g, b, a] = pixel.0;
            if hdr { [r.max(0.0), g.max(0.0), b.max(0.0), 1.0] } else { [srgb_to_linear(r), srgb_to_linear(g), srgb_to_linear(b), a] }
        })
        .collect();
    Ok((Pixels { width, height, data }, hdr))
}

fn build(root: &Path, source: &SkySource) -> Built {
    let (cube, hdr) = match source {
        SkySource::Panorama(path) => {
            let (panorama, hdr) = decode(&root.join(path))?;
            let per_face = panorama.width / 4;
            let size = face_size(per_face, DISPLAY_FACE_LIMIT);
            let supersample = per_face.div_ceil(size).clamp(1, MAX_SUPERSAMPLE);
            let cube = Cube::build(size, supersample, |direction| {
                let (u, v) = panorama_lookup(direction);
                panorama.sample(u, v, true)
            });
            (cube, hdr)
        }
        SkySource::Faces(paths) => {
            let mut faces = Vec::with_capacity(6);
            let mut hdr = false;
            for path in paths {
                if path.is_empty() {
                    faces.push(None);
                    continue;
                }
                let (pixels, face_hdr) = decode(&root.join(path))?;
                hdr |= face_hdr;
                faces.push(Some(pixels));
            }
            let largest = faces.iter().flatten().map(|face| face.width.max(face.height)).max().unwrap_or(MIN_FACE);
            let size = face_size(largest, DISPLAY_FACE_LIMIT);
            let supersample = largest.div_ceil(size).clamp(1, MAX_SUPERSAMPLE);
            let cube = Cube::build(size, supersample, |direction| {
                let (face, u, v) = face_lookup(direction);
                faces[face].as_ref().map(|pixels| pixels.sample(u, v, false)).unwrap_or([0.0, 0.0, 0.0, 1.0])
            });
            (cube, hdr)
        }
    };
    let mut lighting = cube.downsample(LIGHTING_FACE);
    lighting.tame_highlights();
    let display_format = if hdr { TextureFormat::Rgba16Float } else { TextureFormat::Rgba8UnormSrgb };
    Ok((cube.image(display_format), lighting.image(TextureFormat::Rgba16Float)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atmosphere_lighting_refilters_only_when_the_sky_moves() {
        let at = |degrees: f32| Environment { sun: Vec3::new(degrees.to_radians().cos(), degrees.to_radians().sin(), 0.0), moon: Vec3::NEG_Y, ..Default::default() };
        assert_eq!(atmosphere_key(&at(30.0)), atmosphere_key(&at(30.0)));
        assert_eq!(atmosphere_key(&at(30.0)), atmosphere_key(&at(30.05)), "tiny clock steps reuse the filtered map");
        assert_ne!(atmosphere_key(&at(30.0)), atmosphere_key(&at(31.0)), "a degree of sun movement refilters");
    }

    #[test]
    fn sky_lighting_switch_frees_the_lighting_map() {
        let mut images = Assets::<Image>::default();
        let mut cache = SkyImageCache::default();
        assert!(!sync_lighting(&mut cache, &mut images, true), "nothing to light with before the image is decoded");
        cache.lighting_source = Some(Image::default());
        assert!(sync_lighting(&mut cache, &mut images, true));
        let handle = cache.lighting().expect("the lighting map is added while wanted");
        assert!(images.get(&handle).is_some());
        assert!(!sync_lighting(&mut cache, &mut images, false));
        assert!(cache.lighting().is_none() && images.get(&handle).is_none() && images.is_empty(), "turning it off frees the GPU copy");
        assert!(cache.lighting_source.is_some(), "the decoded copy stays so it comes back without decoding again");
        assert!(sync_lighting(&mut cache, &mut images, true));
        assert_eq!(images.len(), 1);
    }

    #[test]
    fn user_faces_land_on_matching_cube_layers() {
        let colors: Vec<Pixels> =
            (0..6).map(|face| Pixels { width: 4, height: 4, data: vec![[face as f32, 0.0, 0.0, 1.0]; 16] }).collect();
        let cube = Cube::build(8, 1, |direction| {
            let (face, u, v) = face_lookup(direction);
            colors[face].sample(u, v, false)
        });
        for (layer, face) in cube.faces.iter().enumerate() {
            assert!(face.iter().all(|texel| texel[0] == layer as f32), "layer {layer}");
        }
    }

    #[test]
    fn face_corners_follow_the_viewer_inside_the_cube() {
        let (face, u, v) = face_lookup(Vec3::new(-1.0, 1.0, -1.0).normalize() * 0.999 + Vec3::new(0.0, 0.0, -0.001));
        assert_eq!(face, 4);
        assert!(u < 0.01 && v < 0.01);
        let (face, u, v) = face_lookup(Vec3::new(1.0, -0.2, 0.0).normalize());
        assert_eq!(face, 0);
        assert!((u - 0.5).abs() < 1e-5 && v > 0.5);
        let (face, u, v) = face_lookup(Vec3::new(0.0, 1.0, 0.5).normalize());
        assert_eq!(face, 2);
        assert!((u - 0.5).abs() < 1e-5 && v < 0.5);
        for face in 0..6 {
            let direction = texel_direction(face, 0.3, -0.6);
            let (lookup, u, v) = face_lookup(direction);
            assert_eq!(lookup, face);
            assert!((u - 0.65).abs() < 1e-4 && (v - 0.2).abs() < 1e-4, "face {face}: {u} {v}");
        }
    }

    #[test]
    fn panorama_center_faces_front_and_rows_run_top_down() {
        let (u, v) = panorama_lookup(Vec3::NEG_Z);
        assert!((u - 0.5).abs() < 1e-6 && (v - 0.5).abs() < 1e-6);
        let (u, _) = panorama_lookup(Vec3::X);
        assert!((u - 0.75).abs() < 1e-6);
        let (_, v) = panorama_lookup(Vec3::Y);
        assert!(v < 1e-6);
    }

    #[test]
    fn face_sizes_are_powers_of_two_within_limits() {
        assert_eq!(face_size(1000, DISPLAY_FACE_LIMIT), 512);
        assert_eq!(face_size(4096, DISPLAY_FACE_LIMIT), 1024);
        assert_eq!(face_size(3, DISPLAY_FACE_LIMIT), MIN_FACE);
        assert_eq!(face_size(256, LIGHTING_FACE), 256);
    }

    #[test]
    fn downsampling_keeps_energy() {
        let cube = Cube::build(16, 2, |direction| [direction.y.max(0.0) * 4.0, 1.0, 0.0, 1.0]);
        let small = cube.downsample(4);
        let sum = |cube: &Cube| cube.faces.iter().flatten().map(|texel| texel[0]).sum::<f32>() / (cube.size * cube.size) as f32;
        assert!((sum(&cube) - sum(&small)).abs() < 1e-3);
        assert_eq!(small.faces[0].len(), 16);
    }

    #[test]
    fn lighting_copy_caps_the_sun_but_keeps_the_sky() {
        let sun = Vec3::new(0.3, 0.8, -0.5).normalize();
        let mut cube = Cube::build(16, 1, |direction| if direction.dot(sun) > 0.99 { [5.0e4, 4.0e4, 3.0e4, 1.0] } else { [2.0, 2.0, 2.0, 1.0] });
        cube.tame_highlights();
        let brightest = cube.faces.iter().flatten().map(luminance).fold(0.0f32, f32::max);
        assert!((brightest - 48.0).abs() < 1e-2);
        assert!(cube.faces.iter().flatten().any(|texel| texel[0] == 2.0));
        let warm = cube.faces.iter().flatten().find(|texel| luminance(texel) > 40.0).unwrap();
        assert!(warm[0] > warm[2]);
    }

    #[test]
    fn half_floats_round_trip_known_values() {
        assert_eq!(half(1.0), 0x3c00);
        assert_eq!(half(0.5), 0x3800);
        assert_eq!(half(-2.0), 0xc000);
        assert_eq!(half(65504.0), 0x7bff);
        assert_eq!(half(1.0e9), 0x7bff);
        assert_eq!(half(0.0), 0);
        assert_eq!(half(5.960_464_5e-8), 1);
        assert_eq!(half(1.000_976_6), 0x3c01);
    }
}
