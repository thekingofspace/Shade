use bevy::asset::{AssetPath, embedded_asset, embedded_path};
use bevy::camera::visibility::NoFrustumCulling;
use bevy::core_pipeline::fullscreen_material::{FullscreenMaterial, FullscreenMaterialPlugin};
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::light::atmosphere::{Falloff, PhaseFunction, ScatteringMedium, ScatteringTerm};
use bevy::light::{Atmosphere as PlanetAtmosphere, AtmosphereEnvironmentMapLight, NotShadowCaster, NotShadowReceiver, SunDisk};
use bevy::pbr::AtmosphereSettings;
use bevy::mesh::MeshVertexBufferLayoutRef;
use bevy::pbr::{DistanceFog, FogFalloff, MaterialPipeline, MaterialPipelineKey, MaterialPlugin};
use bevy::post_process::bloom::{Bloom, BloomPrefilter};
use bevy::post_process::effect_stack::{ChromaticAberration, Vignette};
use bevy::prelude::*;
use bevy::render::RenderApp;
use bevy::render::extract_component::ExtractComponent;
use bevy::render::render_resource::{AsBindGroup, RenderPipelineDescriptor, ShaderType, SpecializedMeshPipelineError};
use bevy::render::view::{ColorGrading, ColorGradingGlobal, ColorGradingSection};
use bevy::shader::ShaderRef;

use super::cloud_layers::{self, CloudLayer, CloudLayerUniform, CloudOffsets, MAX_CLOUD_LAYERS};
use super::sky_image::SkyImageCache;
use super::textures::{TextureCache, TextureKey};
use super::{ActiveGame, GameCamera, SunLight};
use crate::datatypes::Color3;
use crate::enums::LightingTechnology;
use crate::instance::lighting::{AtmosphereState, LightManagerState, PostProcessingState, TimeOfDayState};
use crate::instance::sky::SkyImageState;
use crate::instance::{Atmosphere, ClassHandle, LightManager, PostProcessing, SkyImage, TimeOfDay};
use crate::physics::SimulationSettings;
use crate::scene::ActiveProject;

const VOID_COLOR: Color = Color::srgb(0.09, 0.09, 0.10);
const FIXED_SUN: Vec3 = Vec3::new(30.0, 60.0, 20.0);
const DOME_RADIUS: f32 = 50.0;
const STAR_CELLS: f32 = 246_000.0;
const ENVIRONMENT_INTENSITY: f32 = 1.0;
const DEFAULT_BLOOM: f32 = 0.08;
const FOG_MODE_COVER: f32 = 0.35;
pub const NEAR_PLANE: f32 = 0.1;
pub const HORIZON_DISTANCE: f32 = 4000.0;
const MOONLIGHT_LUX: f32 = 1400.0;
const NIGHT_AMBIENT: f32 = 120.0;
const SKY_IMAGE_AMBIENT: f32 = 0.15;

fn embedded(path: std::path::PathBuf) -> ShaderRef {
    ShaderRef::Path(AssetPath::from_path_buf(path).with_source("embedded"))
}

#[derive(Clone, Copy, Debug, Default, ShaderType)]
pub struct SkyUniform {
    pub sun_direction: Vec4,
    pub moon_direction: Vec4,
    pub sun_color: Vec4,
    pub moon_color: Vec4,
    pub zenith_color: Vec4,
    pub horizon_color: Vec4,
    pub haze_color: Vec4,
    pub cloud_motion: Vec4,
    pub haze: Vec4,
    pub decay_color: Vec4,
    pub stars: Vec4,
    pub star_axis: Vec4,
    pub rays: Vec4,
    pub textures: Vec4,
    pub image: Vec4,
    pub image_tint: Vec4,
    pub image_rotation: Vec4,
    pub clouds: [CloudLayerUniform; MAX_CLOUD_LAYERS],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SkyKey {
    pub depth: bool,
}

#[derive(Asset, TypePath, AsBindGroup, Clone, Debug, Default)]
#[bind_group_data(SkyKey)]
pub struct SkyMaterial {
    #[uniform(0)]
    pub sky: SkyUniform,
    #[texture(1)]
    #[sampler(2)]
    pub sun_texture: Option<Handle<Image>>,
    #[texture(3)]
    #[sampler(4)]
    pub moon_texture: Option<Handle<Image>>,
    #[texture(5)]
    #[sampler(6)]
    pub star_texture: Option<Handle<Image>>,
    #[texture(7, dimension = "cube")]
    #[sampler(8)]
    pub sky_image: Option<Handle<Image>>,
}

impl From<&SkyMaterial> for SkyKey {
    fn from(material: &SkyMaterial) -> Self {
        Self { depth: material.sky.haze.w > 0.5 }
    }
}

impl Material for SkyMaterial {
    fn vertex_shader() -> ShaderRef {
        embedded(embedded_path!("sky.wesl"))
    }

    fn fragment_shader() -> ShaderRef {
        embedded(embedded_path!("sky.wesl"))
    }

    fn enable_prepass() -> bool {
        false
    }

    fn enable_shadows() -> bool {
        false
    }

    fn specialize(
        _pipeline: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _layout: &MeshVertexBufferLayoutRef,
        key: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        descriptor.primitive.cull_mode = None;
        if let Some(depth) = descriptor.depth_stencil.as_mut() {
            depth.depth_write_enabled = Some(true);
        }
        if key.bind_group_data.depth {
            descriptor.vertex.shader_defs.push("SKY_DEPTH".into());
            if let Some(fragment) = descriptor.fragment.as_mut() {
                fragment.shader_defs.push("SKY_DEPTH".into());
            }
        }
        Ok(())
    }
}

#[derive(Component, ExtractComponent, Clone, Copy, ShaderType, Default)]
#[extract_app(RenderApp)]
pub struct ShadePostEffect {
    pub tint: Vec4,
}

impl FullscreenMaterial for ShadePostEffect {
    fn fragment_shader() -> ShaderRef {
        embedded(embedded_path!("post.wesl"))
    }
}

#[derive(Component)]
pub struct SkyDome;

#[derive(Resource, Clone, Default)]
pub struct Environment {
    pub has_sky: bool,
    pub has_time: bool,
    pub time: TimeOfDayState,
    pub clouds: Vec<CloudLayer>,
    pub sky_image: Option<SkyImageState>,
    pub sky_lighting: bool,
    pub atmosphere: Option<AtmosphereState>,
    pub post: Option<PostProcessingState>,
    pub manager: LightManagerState,
    pub quality: super::quality::Limits,
    pub technology: LightingTechnology,
    pub sun: Vec3,
    pub moon: Vec3,
    pub day: f32,
    pub sunset: f32,
}

#[derive(Resource, Default)]
pub struct SkyState {
    material: Option<Handle<SkyMaterial>>,
    cloud_offsets: CloudOffsets,
    medium: Option<Handle<ScatteringMedium>>,
    medium_haze: Option<i32>,
}

fn hazy_medium(haze: f32) -> ScatteringMedium {
    let mie = 1.0 + haze * 40.0;
    ScatteringMedium::new(
        256,
        256,
        [
            ScatteringTerm {
                absorption: Vec3::ZERO,
                scattering: Vec3::new(5.802e-6, 13.558e-6, 33.100e-6),
                falloff: Falloff::Exponential { scale: 8.0 / 60.0 },
                phase: PhaseFunction::Rayleigh,
            },
            ScatteringTerm {
                absorption: Vec3::splat(3.996e-6),
                scattering: Vec3::splat(0.444e-6) * mie,
                falloff: Falloff::Exponential { scale: (1.2 + haze * 6.0) / 60.0 },
                phase: PhaseFunction::Mie { asymmetry: 0.8 - haze * 0.3 },
            },
            ScatteringTerm {
                absorption: Vec3::new(0.650e-6, 1.881e-6, 0.085e-6),
                scattering: Vec3::ZERO,
                falloff: Falloff::Tent { center: 0.75, width: 0.3 },
                phase: PhaseFunction::Isotropic,
            },
        ],
    )
    .with_label("shade_atmosphere")
}

#[derive(Component)]
pub struct Planet;

impl Environment {
    pub fn sky_light(&self) -> f32 {
        if self.has_sky { smoothstep(-0.14, 0.05, self.sun.y) } else { 1.0 }
    }

    pub fn fog_color(&self) -> Option<Color3> {
        let atmosphere = self.atmosphere.as_ref()?;
        let time = &self.time;
        let dusk = mix(atmosphere.color, mix(atmosphere.decay, time.sunset_color, 0.6), 0.55);
        let lit = mix(atmosphere.color, dusk, self.sunset);
        let glow = mix(scale(time.night_horizon_color, 1.25), time.moon_color, (time.moon_brightness * 0.12).min(0.2));
        let luminance = glow.r * 0.3 + glow.g * 0.55 + glow.b * 0.15;
        let moonlit = mix(glow, Color3::new(luminance, luminance, luminance * 1.08), 0.7);
        Some(mix(moonlit, lit, self.sky_light()))
    }

    pub fn haze(&self) -> f32 {
        self.atmosphere.as_ref().map(|atmosphere| atmosphere.density.clamp(0.0, 1.0).powf(1.5)).unwrap_or(0.0)
    }

    pub fn fog_cover(&self) -> f32 {
        self.atmosphere.as_ref().map(|atmosphere| smoothstep(0.25, 0.95, atmosphere.density)).unwrap_or(0.0)
    }

    pub fn fog_mode(&self) -> bool {
        self.physical() && self.fog_cover() > FOG_MODE_COVER
    }

    pub fn fog_dimming(&self) -> f32 {
        self.atmosphere.as_ref().map(|atmosphere| 1.0 - 0.75 * atmosphere.density.clamp(0.0, 1.0).powf(1.5)).unwrap_or(1.0)
    }

    pub fn physical(&self) -> bool {
        self.has_sky && self.technology == LightingTechnology::Realistic && self.sky_image.is_none()
    }

    pub fn night(&self) -> f32 {
        if self.has_sky { 1.0 - self.day } else { 0.0 }
    }
}

pub struct EnvironmentPlugin;

impl Plugin for EnvironmentPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "sky.wesl");
        embedded_asset!(app, "post.wesl");
        app.add_plugins((MaterialPlugin::<SkyMaterial>::default(), FullscreenMaterialPlugin::<ShadePostEffect>::default()))
            .init_resource::<Environment>()
            .init_resource::<SkyState>();
    }
}


pub fn sun_cascades(distance: f32, detail: super::quality::Detail) -> bevy::light::CascadeShadowConfig {
    let distance = if distance.is_finite() {
        distance.clamp(crate::instance::lighting::MIN_SHADOW_DRAW_DISTANCE, crate::instance::lighting::MAX_SHADOW_DRAW_DISTANCE)
    } else {
        crate::instance::lighting::DEFAULT_SHADOW_DRAW_DISTANCE
    };
    bevy::light::CascadeShadowConfigBuilder {
        maximum_distance: distance,
        first_cascade_far_bound: (distance / 15.0).max(10.0).min(distance * 0.5),
        num_cascades: super::quality::sun_cascade_count(detail),
        ..default()
    }
    .build()
}

fn smoothstep(edge0: f32, edge1: f32, value: f32) -> f32 {
    let t = ((value - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn mix(a: Color3, b: Color3, t: f32) -> Color3 {
    a.lerp(b, t.clamp(0.0, 1.0))
}

fn scale(color: Color3, amount: f32) -> Color3 {
    Color3::new(color.r * amount, color.g * amount, color.b * amount)
}

fn linear(color: Color3) -> Vec3 {
    let linear = color.to_bevy().to_linear();
    Vec3::new(linear.red, linear.green, linear.blue)
}

fn linear4(color: Color3, w: f32) -> Vec4 {
    linear(color).extend(w)
}

pub fn advance_time_of_day(game: Res<ActiveGame>, settings: Res<SimulationSettings>, time: Res<Time>) {
    if !settings.enabled {
        return;
    }
    let Some(skybox) = game.data_model().and_then(|game| game.lighting()).and_then(|lighting| lighting.skybox()) else {
        return;
    };
    for clock in skybox.children().iter().filter_map(TimeOfDay::cast) {
        let speed = clock.read(|state| state.cycle_speed);
        if speed != 0.0 {
            let hours = speed * time.delta_secs() / 60.0;
            clock.update(|state| state.clock_time = (state.clock_time + hours).rem_euclid(24.0));
        }
    }
}

pub fn gather_environment(game: Res<ActiveGame>, mut environment: ResMut<Environment>) {
    let lighting = game.data_model().and_then(|game| game.lighting());
    let technology = lighting.as_ref().map(|lighting| lighting.technology()).unwrap_or_default();
    let skybox = lighting.as_ref().and_then(|lighting| lighting.skybox());
    let sky_children = skybox.as_ref().map(|skybox| skybox.children()).unwrap_or_default();
    let lighting_children = lighting.as_ref().map(|lighting| lighting.children()).unwrap_or_default();
    let clock = sky_children.iter().find_map(TimeOfDay::cast);
    let has_time = clock.is_some();
    let time = clock.map(|clock| clock.read(Clone::clone)).unwrap_or_default();
    let clouds = cloud_layers::gather(&sky_children);
    let sky_image = sky_children
        .iter()
        .filter_map(SkyImage::cast)
        .map(|image| image.read(Clone::clone))
        .find(|image| image.enabled && image.source().is_some());
    let atmosphere = sky_children.iter().find_map(Atmosphere::cast).map(|atmosphere| atmosphere.read(Clone::clone));
    let mut post = lighting_children
        .iter()
        .filter_map(PostProcessing::cast)
        .map(|post| post.read(Clone::clone))
        .find(|post| post.enabled);
    let mut manager = lighting_children.iter().find_map(LightManager::cast).map(|manager| manager.read(Clone::clone)).unwrap_or_default();
    let level = game
        .0
        .as_ref()
        .and_then(|game| crate::instance::game::get_service(game, "RunService"))
        .and_then(|service| service.with_state(|state: &crate::instance::classes::RunServiceState| state.graphics_quality))
        .unwrap_or_default();
    let quality = super::quality::apply(level, &mut manager, post.as_mut());
    let sun = time.sun_direction().to_vec3();
    let moon = time.moon_direction().to_vec3();
    let day = smoothstep(-0.12, 0.2, sun.y);
    let sunset = (-(sun.y / 0.18).powi(2)).exp() * smoothstep(-0.35, -0.08, sun.y);
    *environment = Environment {
        has_sky: skybox.is_some(),
        has_time,
        time,
        clouds,
        sky_image,
        sky_lighting: false,
        atmosphere,
        post,
        manager,
        quality,
        technology,
        sun,
        moon,
        day,
        sunset,
    };
}

fn looking_from(direction: Vec3) -> Transform {
    let up = if direction.y.abs() > 0.99 { Vec3::Z } else { Vec3::Y };
    Transform::from_translation(direction * 100.0).looking_to(-direction, up)
}

const DAY_EV100: f32 = 9.7;
const NIGHT_EV100: f32 = 7.9;

#[derive(Component, Clone, Copy, PartialEq)]
pub struct AtmosphereDetail(super::quality::Detail);

type AtmosphereCamera<'a> = (Entity, Has<AtmosphereSettings>, Option<&'a AtmosphereDetail>);

pub fn apply_atmosphere(
    mut commands: Commands,
    environment: Res<Environment>,
    mut state: ResMut<SkyState>,
    mut mediums: ResMut<Assets<ScatteringMedium>>,
    planets: Query<Entity, With<Planet>>,
    cameras: Query<AtmosphereCamera, super::hooks::GameViews>,
    suns: Query<Entity, With<SunLight>>,
    windows: Query<(), With<bevy::window::PrimaryWindow>>,
) {
    let physical = environment.physical() && !windows.is_empty();
    let haze = environment.haze();
    let quantized = (haze * 50.0).round() as i32;
    if physical && state.medium_haze != Some(quantized) {
        state.medium_haze = Some(quantized);
        match state.medium.clone() {
            Some(handle) => {
                if let Some(mut medium) = mediums.get_mut(&handle) {
                    *medium = hazy_medium(haze);
                }
            }
            None => state.medium = Some(mediums.add(hazy_medium(haze))),
        }
    }
    if physical && planets.is_empty() {
        let medium = state.medium.clone().unwrap_or_else(|| mediums.add(hazy_medium(haze)));
        commands.spawn((Planet, PlanetAtmosphere::earth(medium)));
    } else if !physical {
        for planet in &planets {
            commands.entity(planet).despawn();
        }
    }
    let detail = AtmosphereDetail(environment.quality.atmosphere_detail);
    for (camera, has_atmosphere, applied) in &cameras {
        let mut camera = commands.entity(camera);
        if physical && !has_atmosphere {
            camera.insert((super::quality::atmosphere_settings(detail.0), detail, AtmosphereEnvironmentMapLight { intensity: ENVIRONMENT_INTENSITY, ..default() }));
        } else if physical && applied != Some(&detail) {
            camera.insert((super::quality::atmosphere_settings(detail.0), detail));
        } else if !physical && has_atmosphere {
            camera.remove::<(AtmosphereSettings, AtmosphereDetail, AtmosphereEnvironmentMapLight)>();
        }
    }
    let disk = physical && environment.has_time && !environment.fog_mode() && environment.sun.y > -0.05;
    for sun in &suns {
        if disk {
            let time = &environment.time;
            commands.entity(sun).insert(SunDisk { angular_size: time.sun_size.to_radians(), intensity: time.sun_brightness.max(0.0) * environment.fog_dimming() });
        } else {
            commands.entity(sun).remove::<SunDisk>();
        }
    }
}

pub fn apply_sun(
    environment: Res<Environment>,
    mut suns: Query<(Entity, &mut DirectionalLight, &mut Transform, Option<&mut bevy::light::CascadeShadowConfig>), With<SunLight>>,
    mut cameras: Query<(&mut Tonemapping, &mut AmbientLight, &mut bevy::camera::Exposure), super::hooks::GameViews>,
    mut shadow_map: ResMut<bevy::light::DirectionalLightShadowMap>,
    mut commands: Commands,
) {
    let realistic = environment.technology == LightingTechnology::Realistic;
    let (base_illuminance, base_ambient, tonemapping) = if realistic {
        (10_000.0, 250.0, Tonemapping::TonyMcMapface)
    } else {
        (6_000.0, 900.0, Tonemapping::ReinhardLuminance)
    };
    let tonemapping = super::post_extras::tonemapping(environment.post.as_ref()).unwrap_or(tonemapping);
    let time = &environment.time;
    let (direction, illuminance, color) = if !environment.has_sky {
        (FIXED_SUN.normalize(), base_illuminance, Color3::WHITE)
    } else if environment.sun.y > -0.04 {
        let strength = smoothstep(-0.04, 0.15, environment.sun.y);
        let warm = mix(time.sun_color, Color3::new(1.0, 0.62, 0.38), environment.sunset * 0.7);
        (environment.sun, base_illuminance * time.sun_brightness * strength * environment.fog_dimming(), warm)
    } else {
        let phase = 1.0 - (time.moon_phase - 0.5).abs() * 2.0;
        let strength = smoothstep(-0.04, 0.2, environment.moon.y) * (0.1 + phase * 0.9);
        let cool = Color3::new(time.moon_color.r * 0.85, time.moon_color.g * 0.9, time.moon_color.b);
        (environment.moon, MOONLIGHT_LUX * time.moon_brightness * strength, cool)
    };
    let cascades = sun_cascades(environment.manager.shadow_draw_distance, environment.quality.shadow_detail);
    let map_size = super::quality::sun_shadow_map(environment.quality.shadow_detail);
    if shadow_map.size != map_size {
        shadow_map.size = map_size;
    }
    for (entity, mut light, mut transform, config) in &mut suns {
        match config {
            Some(mut config) => {
                if config.bounds != cascades.bounds || config.minimum_distance != cascades.minimum_distance {
                    *config = cascades.clone();
                }
            }
            None => {
                commands.entity(entity).insert(cascades.clone());
            }
        }
        let target = looking_from(direction).with_scale(transform.scale);
        if *transform != target {
            *transform = target;
        }
        let bevy_color = color.to_bevy();
        if light.illuminance != illuminance || light.color != bevy_color || light.shadow_maps_enabled != realistic {
            light.illuminance = illuminance;
            light.color = bevy_color;
            light.shadow_maps_enabled = realistic;
        }
        super::fog_volumes::sun_volumetric(&mut commands, entity, &environment);
    }
    let daylight = if environment.has_sky { 0.22 + 0.78 * environment.day } else { 1.0 };
    let base_ambient = if environment.physical() { NIGHT_AMBIENT + (90.0 - NIGHT_AMBIENT) * environment.day } else { base_ambient };
    let ambient_tint = if environment.has_sky {
        mix(time.night_horizon_color.lerp(Color3::new(0.55, 0.62, 0.85), 0.6), mix(Color3::WHITE, time.day_horizon_color, 0.25), environment.day)
    } else {
        Color3::WHITE
    };
    let ambient_color = Color3::new(
        ambient_tint.r * environment.manager.ambient_color.r,
        ambient_tint.g * environment.manager.ambient_color.g,
        ambient_tint.b * environment.manager.ambient_color.b,
    )
    .to_bevy();
    let brightness = if environment.sky_lighting {
        base_ambient * SKY_IMAGE_AMBIENT
    } else if environment.physical() {
        base_ambient
    } else {
        base_ambient * daylight
    } * environment.manager.ambient_brightness;
    let ev100 = DAY_EV100 + (NIGHT_EV100 - DAY_EV100) * (1.0 - environment.sky_light());
    for (mut camera_tonemapping, mut ambient, mut exposure) in &mut cameras {
        if (exposure.ev100 - ev100).abs() > 1e-3 {
            exposure.ev100 = ev100;
        }
        if *camera_tonemapping != tonemapping {
            *camera_tonemapping = tonemapping;
        }
        if ambient.brightness != brightness || ambient.color != ambient_color {
            ambient.brightness = brightness;
            ambient.color = ambient_color;
        }
    }
}

fn texture(cache: &mut TextureCache, root: Option<&std::path::Path>, path: &str) -> Option<Handle<Image>> {
    let root = root?;
    let path = path.trim();
    if path.is_empty() {
        return None;
    }
    cache.get(TextureKey::Image { path: root.join(path), srgb: true })
}

fn sky_uniform(environment: &Environment, offsets: &CloudOffsets, elapsed: f32, textures: [bool; 3], image_ready: bool) -> SkyUniform {
    let time = &environment.time;
    let (day, sunset) = (environment.day, environment.sunset);
    let zenith = mix(mix(time.night_sky_color, time.day_sky_color, day), scale(time.sunset_color, 0.55), sunset * 0.25);
    let horizon = mix(mix(time.night_horizon_color, time.day_horizon_color, day), time.sunset_color, sunset * 0.75);
    let fog = environment.fog_color();
    let (decay, haze) = match &environment.atmosphere {
        Some(atmosphere) => {
            let offset = 0.05 + atmosphere.offset * 0.6 + atmosphere.fog_height * 0.5;
            let strength = atmosphere.haze + atmosphere.density.powf(1.5) * 9.0;
            (linear4(atmosphere.decay, 0.25 + sunset * 0.6), Vec4::new(strength, atmosphere.glare, offset, 0.0))
        }
        None => (linear4(time.sunset_color, sunset * 0.6), Vec4::new(0.6, 0.2, 0.2, 0.0)),
    };
    let haze_color = fog.unwrap_or_else(|| scale(horizon, 0.7));
    let physical = environment.physical();
    let night = environment.night();
    let fog_mode = environment.fog_mode();
    let (zenith, horizon, decay, haze) = if physical && !fog_mode {
        let fade = night.powf(1.5);
        let strength = if fog.is_some() { haze.x } else { haze.x * night };
        (scale(time.night_sky_color, fade), scale(time.night_horizon_color, fade), Vec4::ZERO, Vec4::new(strength, 0.0, haze.z, 1.0))
    } else if fog_mode {
        (zenith, horizon, decay, Vec4::new(haze.x, haze.y, haze.z, 2.0))
    } else {
        (zenith, horizon, decay, haze)
    };
    let fog_distance = environment.atmosphere.as_ref().map(|atmosphere| (atmosphere.visibility() * 1.5).clamp(60.0, HORIZON_DISTANCE)).unwrap_or(HORIZON_DISTANCE);
    let sky_depth = if fog_mode { NEAR_PLANE / fog_distance } else { NEAR_PLANE / HORIZON_DISTANCE };
    let sun_through_fog = 1.0 - environment.fog_cover() * 0.85;
    let celestial = if environment.has_time { 1.0 } else { 0.0 };
    let image = environment.sky_image.as_ref().filter(|_| image_ready);
    let shown = |flag: fn(&SkyImageState) -> bool| image.is_none_or(flag) as u8 as f32;
    let sun_visible = smoothstep(-0.05, 0.02, environment.sun.y) * celestial * shown(|image| image.show_sun);
    let sun_tint = mix(time.sun_color, Color3::new(1.0, 0.55, 0.3), sunset * 0.6);
    let moon_visible = smoothstep(-0.05, 0.05, environment.moon.y) * celestial * shown(|image| image.show_moon);
    let moonlit = scale(time.moon_color, (time.moon_brightness * 0.5).min(0.4));
    let cloud_night = mix(scale(time.night_horizon_color, 1.3), moonlit, 0.35);
    let cloud_boost = if environment.physical() { 1.35 } else { 1.0 };
    let clouds = cloud_layers::uniforms(
        &environment.clouds,
        |clouds| {
            let lit = mix(cloud_night, scale(clouds.color, cloud_boost), environment.sky_light());
            linear(mix(lit, mix(clouds.color, time.sunset_color, 0.65), sunset * 0.6))
        },
        offsets,
    );
    let fogged = image.is_none_or(|image| image.apply_fog) as u8 as f32;
    let haze = Vec4::new(haze.x * fogged, haze.y, haze.z, haze.w);
    let tilt = time.latitude.clamp(-89.0, 89.0).to_radians();
    let night = (1.0 - day).powi(2) * if time.stars_enabled { celestial } else { 0.0 } * shown(|image| image.show_stars);
    let (image, image_tint, image_rotation) = match image {
        Some(image) => (
            Vec4::new(1.0, image.brightness, 1.0 - fogged, 0.0),
            linear4(image.tint, 1.0),
            Vec4::from(super::sky_image::rotation(image.rotation)),
        ),
        None => (Vec4::ZERO, Vec4::ONE, Vec4::new(0.0, 0.0, 0.0, 1.0)),
    };
    SkyUniform {
        sun_direction: environment.sun.extend((time.sun_size * 0.5).to_radians()),
        moon_direction: environment.moon.extend((time.moon_size * 0.5).to_radians()),
        sun_color: linear4(sun_tint, time.sun_brightness * sun_visible * sun_through_fog),
        moon_color: linear4(time.moon_color, time.moon_brightness * moon_visible * 2.0),
        zenith_color: linear4(zenith, 1.0),
        horizon_color: linear4(horizon, 1.0),
        haze_color: linear4(haze_color, 1.0),
        cloud_motion: Vec4::new(environment.clouds.len() as f32, 0.0, sky_depth, elapsed),
        haze,
        decay_color: decay,
        stars: Vec4::new((time.star_count / STAR_CELLS).clamp(0.0, 1.0), time.star_brightness * 2.5, night, environment.fog_cover() * fogged),
        star_axis: Vec4::new(0.0, -tilt.sin(), tilt.cos(), time.clock_time / 24.0 * std::f32::consts::TAU),
        rays: Vec4::new(
            time.sun_rays_intensity,
            time.sun_rays_spread,
            if time.sun_rays && environment.has_time { 1.0 } else { 0.0 },
            time.moon_phase,
        ),
        textures: Vec4::new(textures[0] as u8 as f32, textures[1] as u8 as f32, textures[2] as u8 as f32, day),
        image,
        image_tint,
        image_rotation,
        clouds,
    }
}

#[allow(clippy::too_many_arguments)]
pub fn apply_sky(
    mut commands: Commands,
    environment: Res<Environment>,
    project: Option<Res<ActiveProject>>,
    time: Res<Time>,
    mut state: ResMut<SkyState>,
    mut materials: ResMut<Assets<SkyMaterial>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut cache: ResMut<TextureCache>,
    sky_images: Res<SkyImageCache>,
    mut clear: ResMut<ClearColor>,
    cameras: Query<&Transform, (With<GameCamera>, Without<SkyDome>)>,
    mut domes: Query<(Entity, &mut Transform, &mut Visibility), With<SkyDome>>,
) {
    let desired_clear = if environment.has_sky { linear_color(&environment) } else { VOID_COLOR };
    if clear.0 != desired_clear {
        clear.0 = desired_clear;
    }
    let camera = cameras.iter().next().map(|transform| transform.translation).unwrap_or_default();
    if !environment.has_sky {
        for (_, _, mut visibility) in &mut domes {
            if *visibility != Visibility::Hidden {
                *visibility = Visibility::Hidden;
            }
        }
        return;
    }
    state.cloud_offsets.advance(&environment.clouds, time.delta_secs());
    let root = project.as_ref().map(|project| project.vfs.root().to_path_buf());
    let sun_texture = texture(&mut cache, root.as_deref(), &environment.time.sun_texture);
    let moon_texture = texture(&mut cache, root.as_deref(), &environment.time.moon_texture);
    let star_texture = texture(&mut cache, root.as_deref(), &environment.time.star_texture);
    let sky_image = sky_images.display();
    let uniform = sky_uniform(
        environment.as_ref(),
        &state.cloud_offsets,
        time.elapsed_secs_wrapped(),
        [sun_texture.is_some(), moon_texture.is_some(), star_texture.is_some()],
        sky_image.is_some(),
    );
    let material = SkyMaterial { sky: uniform, sun_texture, moon_texture, star_texture, sky_image };
    let handle = match &state.material {
        Some(handle) => {
            if let Some(mut existing) = materials.get_mut(handle) {
                *existing = material;
            }
            handle.clone()
        }
        None => {
            let handle = materials.add(material);
            state.material = Some(handle.clone());
            handle
        }
    };
    if domes.is_empty() {
        commands.spawn((
            SkyDome,
            Mesh3d(meshes.add(Sphere::new(DOME_RADIUS).mesh().uv(48, 24))),
            MeshMaterial3d(handle),
            Transform::from_translation(camera),
            Visibility::Visible,
            NoFrustumCulling,
            NotShadowCaster,
            NotShadowReceiver,
        ));
        return;
    }
    for (_, mut transform, mut visibility) in &mut domes {
        if transform.translation != camera {
            transform.translation = camera;
        }
        if *visibility != Visibility::Visible {
            *visibility = Visibility::Visible;
        }
    }
}

fn linear_color(environment: &Environment) -> Color {
    let time = &environment.time;
    mix(time.night_horizon_color, time.day_horizon_color, environment.day).to_bevy()
}

type CameraEffects<'a> = (
    Entity,
    Option<&'a mut DistanceFog>,
    Option<&'a mut ColorGrading>,
    Option<&'a mut Bloom>,
);

pub fn apply_camera_effects(
    mut commands: Commands,
    environment: Res<Environment>,
    mut cameras: Query<CameraEffects, super::hooks::GameViews>,
) {
    let time = &environment.time;
    let realistic = environment.technology == LightingTechnology::Realistic;
    for (entity, fog, grading, bloom) in &mut cameras {
        let mut camera = commands.entity(entity);
        match environment.atmosphere.as_ref().filter(|atmosphere| environment.has_sky && atmosphere.density > 0.0) {
            Some(atmosphere) => {
                let haze = environment.fog_color().unwrap_or(atmosphere.color).to_bevy();
                let glare = scale(time.sun_color, (atmosphere.glare * 0.35).min(1.0) * environment.day).to_bevy_alpha(1.0);
                let desired = DistanceFog {
                    color: haze,
                    directional_light_color: glare,
                    directional_light_exponent: 8.0 + 24.0 / (1.0 + atmosphere.glare),
                    falloff: FogFalloff::from_visibility(atmosphere.visibility()),
                };
                match fog {
                    Some(mut fog) => *fog = desired,
                    None => {
                        camera.insert(desired);
                    }
                }
            }
            None => {
                if fog.is_some() {
                    camera.remove::<DistanceFog>();
                }
            }
        }
        let default_bloom = if realistic { DEFAULT_BLOOM } else { 0.0 };
        let post = environment.post.clone().unwrap_or_else(|| PostProcessingState { bloom_intensity: default_bloom, ..PostProcessingState::default() });
        let night = environment.night();
        let section = ColorGradingSection { saturation: 1.0, contrast: 1.0 + post.contrast + night * 0.08, gamma: 1.0, gain: 1.0 + post.brightness, lift: 0.0 };
        let desired = ColorGrading {
            global: ColorGradingGlobal {
                exposure: post.exposure,
                temperature: post.temperature - night * 0.1,
                tint: post.tint,
                hue: post.hue.to_radians(),
                post_saturation: (1.0 + post.saturation) * (1.0 - night * 0.35),
                ..ColorGradingGlobal::default()
            },
            shadows: section,
            midtones: section,
            highlights: section,
        };
        match grading {
            Some(mut grading) => {
                if *grading != desired {
                    *grading = desired;
                }
            }
            None => {
                camera.insert(desired);
            }
        }
        let bloom_intensity = post.bloom_intensity;
        match (bloom, bloom_intensity > 0.0) {
            (Some(mut bloom), true) => {
                if bloom.intensity != bloom_intensity || bloom.prefilter.threshold != post.bloom_threshold {
                    bloom.intensity = bloom_intensity;
                    bloom.prefilter = BloomPrefilter { threshold: post.bloom_threshold, threshold_softness: 0.5 };
                }
            }
            (None, true) => {
                camera.insert(Bloom {
                    intensity: bloom_intensity,
                    prefilter: BloomPrefilter { threshold: post.bloom_threshold, threshold_softness: 0.5 },
                    ..Bloom::NATURAL
                });
            }
            (Some(_), false) => {
                camera.remove::<Bloom>();
            }
            (None, false) => {}
        }
        if environment.post.is_some() && post.vignette > 0.0 {
            camera.insert(Vignette { intensity: post.vignette, color: post.vignette_color.to_bevy(), ..Vignette::default() });
        } else {
            camera.remove::<Vignette>();
        }
        if environment.post.is_some() && post.chromatic_aberration > 0.0 {
            camera.insert(ChromaticAberration { intensity: post.chromatic_aberration * 0.05, ..ChromaticAberration::default() });
        } else {
            camera.remove::<ChromaticAberration>();
        }
        if environment.post.is_some() && post.tint_color != Color3::WHITE {
            camera.insert(ShadePostEffect { tint: linear4(post.tint_color, 1.0) });
        } else {
            camera.remove::<ShadePostEffect>();
        }
    }

}

#[cfg(test)]
mod shadow_distance_tests {
    use super::sun_cascades;

    #[test]
    fn default_shadow_distance_matches_the_old_cascades() {
        let config = sun_cascades(crate::instance::lighting::DEFAULT_SHADOW_DRAW_DISTANCE, super::super::quality::Detail::Full);
        let old = bevy::light::CascadeShadowConfigBuilder::default().build();
        assert_eq!(config.bounds, old.bounds);
        assert_eq!(config.minimum_distance, old.minimum_distance);
    }

    #[test]
    fn far_shadow_distance_stretches_every_cascade() {
        let config = sun_cascades(1200.0, super::super::quality::Detail::Full);
        assert!((config.bounds.last().copied().unwrap() - 1200.0).abs() < 1.0, "{:?}", config.bounds);
        assert!((config.bounds[0] - 80.0).abs() < 0.01, "{:?}", config.bounds);
        let full = super::super::quality::Detail::Full;
        let clamped = sun_cascades(f32::NAN, full);
        assert_eq!(clamped.bounds, sun_cascades(150.0, full).bounds);
        assert!(sun_cascades(1.0e9, full).bounds.last().copied().unwrap() <= crate::instance::lighting::MAX_SHADOW_DRAW_DISTANCE + 1.0);
    }
}
