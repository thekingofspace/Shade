use bevy::math::UVec2;
use bevy::pbr::{AtmosphereSettings, ScreenSpaceAmbientOcclusionQualityLevel};

use crate::enums::{CloudQuality, GraphicsQuality, ReflectionQuality};
use crate::instance::lighting::{LightManagerState, PostProcessingState};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Detail {
    #[default]
    Full,
    Reduced,
    Minimal,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Limits {
    pub level: GraphicsQuality,
    pub cloud_quality: Option<CloudQuality>,
    pub medium_steps: Option<i32>,
    pub ambient_occlusion: bool,
    pub occlusion_detail: Detail,
    pub atmosphere_detail: Detail,
    pub shadow_detail: Detail,
    pub light_shadow_views: Option<usize>,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            level: GraphicsQuality::Automatic,
            cloud_quality: None,
            medium_steps: None,
            ambient_occlusion: true,
            occlusion_detail: Detail::Full,
            atmosphere_detail: Detail::Full,
            shadow_detail: Detail::Full,
            light_shadow_views: None,
        }
    }
}

struct Preset {
    shadows: bool,
    ambient_occlusion: bool,
    glow: bool,
    transmission: bool,
    organic: bool,
    triplanar: bool,
    volumetric_steps: Option<i32>,
    clouds: Option<CloudQuality>,
    medium_steps: i32,
    probes: bool,
    reflections: Option<ReflectionQuality>,
    depth_of_field: bool,
    motion_blur: bool,
    occlusion_detail: Detail,
    atmosphere_detail: Detail,
    shadow_detail: Detail,
    light_shadow_views: Option<usize>,
}

fn preset(level: GraphicsQuality) -> Option<Preset> {
    match level {
        GraphicsQuality::Automatic | GraphicsQuality::Ultra => None,
        GraphicsQuality::Low => Some(Preset {
            shadows: false,
            ambient_occlusion: false,
            glow: false,
            transmission: false,
            organic: false,
            triplanar: false,
            volumetric_steps: None,
            clouds: None,
            medium_steps: 16,
            probes: false,
            reflections: None,
            depth_of_field: false,
            motion_blur: false,
            occlusion_detail: Detail::Minimal,
            atmosphere_detail: Detail::Reduced,
            shadow_detail: Detail::Minimal,
            light_shadow_views: Some(0),
        }),
        GraphicsQuality::Medium => Some(Preset {
            shadows: true,
            ambient_occlusion: true,
            glow: true,
            transmission: true,
            organic: false,
            triplanar: true,
            volumetric_steps: Some(24),
            clouds: Some(CloudQuality::Low),
            medium_steps: 24,
            probes: true,
            reflections: None,
            depth_of_field: true,
            motion_blur: false,
            occlusion_detail: Detail::Minimal,
            atmosphere_detail: Detail::Reduced,
            shadow_detail: Detail::Reduced,
            light_shadow_views: Some(24),
        }),
        GraphicsQuality::High => Some(Preset {
            shadows: true,
            ambient_occlusion: true,
            glow: true,
            transmission: true,
            organic: true,
            triplanar: true,
            volumetric_steps: Some(48),
            clouds: Some(CloudQuality::Medium),
            medium_steps: 48,
            probes: true,
            reflections: Some(ReflectionQuality::Medium),
            depth_of_field: true,
            motion_blur: true,
            occlusion_detail: Detail::Reduced,
            atmosphere_detail: Detail::Full,
            shadow_detail: Detail::Full,
            light_shadow_views: Some(60),
        }),
    }
}

fn cloud_rank(quality: CloudQuality) -> u8 {
    match quality {
        CloudQuality::Low => 0,
        CloudQuality::Medium => 1,
        CloudQuality::High => 2,
    }
}

fn reflection_rank(quality: ReflectionQuality) -> u8 {
    match quality {
        ReflectionQuality::Low => 0,
        ReflectionQuality::Medium => 1,
        ReflectionQuality::High => 2,
    }
}

pub fn cap_clouds(quality: CloudQuality, limits: &Limits) -> CloudQuality {
    match limits.cloud_quality {
        Some(cap) if cloud_rank(cap) < cloud_rank(quality) => cap,
        _ => quality,
    }
}

pub fn apply(level: GraphicsQuality, manager: &mut LightManagerState, post: Option<&mut PostProcessingState>) -> Limits {
    let Some(preset) = preset(level) else {
        return Limits { level, ..Limits::default() };
    };
    manager.shadows_enabled &= preset.shadows;
    manager.glow_enabled &= preset.glow;
    manager.transmission_enabled &= preset.transmission;
    manager.organic_patterns_enabled &= preset.organic;
    manager.triplanar_mapping_enabled &= preset.triplanar;
    manager.reflection_probes_enabled &= preset.probes;
    match preset.volumetric_steps {
        Some(steps) => manager.volumetric_steps = manager.volumetric_steps.min(steps),
        None => {
            manager.volumetrics_enabled = false;
            manager.sun_volumetric = false;
        }
    }
    if preset.clouds.is_none() {
        manager.volumetric_clouds_enabled = false;
    }
    if let Some(post) = post {
        match preset.reflections {
            Some(cap) if reflection_rank(post.reflection_quality) > reflection_rank(cap) => post.reflection_quality = cap,
            Some(_) => {}
            None => post.screen_space_reflections = false,
        }
        post.depth_of_field &= preset.depth_of_field;
        post.motion_blur &= preset.motion_blur;
    }
    Limits {
        level,
        cloud_quality: preset.clouds,
        medium_steps: Some(preset.medium_steps),
        ambient_occlusion: preset.ambient_occlusion,
        occlusion_detail: preset.occlusion_detail,
        atmosphere_detail: preset.atmosphere_detail,
        shadow_detail: preset.shadow_detail,
        light_shadow_views: preset.light_shadow_views,
    }
}

pub fn cap_medium_steps(steps: i32, limits: &Limits) -> i32 {
    limits.medium_steps.map_or(steps, |cap| steps.min(cap))
}

pub fn occlusion_quality(detail: Detail) -> ScreenSpaceAmbientOcclusionQualityLevel {
    match detail {
        Detail::Full => ScreenSpaceAmbientOcclusionQualityLevel::High,
        Detail::Reduced => ScreenSpaceAmbientOcclusionQualityLevel::Medium,
        Detail::Minimal => ScreenSpaceAmbientOcclusionQualityLevel::Low,
    }
}

pub fn atmosphere_settings(detail: Detail) -> AtmosphereSettings {
    let full = AtmosphereSettings::default();
    match detail {
        Detail::Full => full,
        Detail::Reduced | Detail::Minimal => AtmosphereSettings {
            transmittance_lut_samples: 30,
            multiscattering_lut_dirs: 32,
            multiscattering_lut_samples: 16,
            sky_view_lut_size: UVec2::new(320, 160),
            sky_view_lut_samples: 12,
            aerial_view_lut_samples: 8,
            ..full
        },
    }
}

pub fn sun_shadow_map(detail: Detail) -> usize {
    match detail {
        Detail::Full => 2048,
        Detail::Reduced | Detail::Minimal => 1024,
    }
}

pub fn sun_cascade_count(detail: Detail) -> usize {
    match detail {
        Detail::Full | Detail::Reduced => 4,
        Detail::Minimal => 2,
    }
}

pub fn light_shadow_map(detail: Detail) -> usize {
    match detail {
        Detail::Full => 1024,
        Detail::Reduced | Detail::Minimal => 512,
    }
}

#[cfg(test)]
mod tests {
    use bevy::prelude::*;

    use super::*;
    use crate::instance::{ClassExt, ClassHandle, DataModel, Instance, Variant};
    use crate::render::ActiveGame;
    use crate::render::environment::{Environment, gather_environment};

    const SWITCHES: [&str; 14] = [
        "VolumetricsEnabled",
        "ReflectionProbesEnabled",
        "SkyLightingEnabled",
        "VolumetricCloudsEnabled",
        "GlowEnabled",
        "LensFlaresEnabled",
        "LightTexturesEnabled",
        "PostVolumesEnabled",
        "TrailsEnabled",
        "EffectMediumsEnabled",
        "TransmissionEnabled",
        "OrganicPatternsEnabled",
        "TriplanarMappingEnabled",
        "ShadowsEnabled",
    ];

    #[test]
    fn light_manager_switches_default_on_and_round_trip() {
        let manager = Instance::new("LightManager").unwrap();
        for name in SWITCHES {
            assert_eq!(manager.get_property(name).ok(), Some(Variant::Bool(true)), "{name} defaults on");
            let descriptor = manager.class().find_property(name).unwrap_or_else(|| panic!("{name} exists"));
            assert!(descriptor.serialized && !descriptor.read_only, "{name} is saved and writable");
            manager.set_property(name, Variant::Bool(false)).unwrap();
            assert_eq!(manager.get_property(name).ok(), Some(Variant::Bool(false)));
        }
    }

    #[test]
    fn volumetric_tuning_hides_while_volumetrics_are_off() {
        let manager = Instance::new("LightManager").unwrap();
        assert!(manager.class().property_shown(&manager, "VolumetricSteps"));
        assert!(manager.class().property_shown(&manager, "SunVolumetric"));
        manager.set_property("VolumetricsEnabled", Variant::Bool(false)).unwrap();
        assert!(!manager.class().property_shown(&manager, "VolumetricSteps"));
        assert!(!manager.class().property_shown(&manager, "SunVolumetric"));
        assert!(manager.class().property_shown(&manager, "GlowEnabled"));
    }

    #[test]
    fn gathered_environment_follows_switches_and_preset_live() {
        let game = DataModel::new(None);
        let lighting = game.lighting().unwrap();
        let manager = lighting.instance().find_first_child_of_class("LightManager").unwrap_or_else(|| {
            let manager = Instance::new("LightManager").unwrap();
            manager.set_parent(Some(lighting.instance())).unwrap();
            manager
        });
        let mut app = App::new();
        app.insert_resource(ActiveGame(Some(game.instance().clone()))).init_resource::<Environment>().add_systems(Update, gather_environment);
        app.update();
        let environment = app.world().resource::<Environment>();
        assert!(environment.manager.glow_enabled && environment.manager.volumetrics_enabled && environment.quality.ambient_occlusion);
        manager.set_property("GlowEnabled", Variant::Bool(false)).unwrap();
        app.update();
        assert!(!app.world().resource::<Environment>().manager.glow_enabled, "a switch applies on the next frame");
        let run = crate::instance::game::get_service(game.instance(), "RunService").unwrap();
        run.set_property("GraphicsQuality", Variant::String("Low".into())).unwrap();
        app.update();
        let environment = app.world().resource::<Environment>();
        assert!(!environment.manager.volumetrics_enabled && !environment.manager.shadows_enabled && !environment.quality.ambient_occlusion);
        assert_eq!(environment.quality.level, GraphicsQuality::Low);
        assert_eq!(manager.get_property("VolumetricsEnabled").ok(), Some(Variant::Bool(true)), "the preset never writes the instance");
        run.set_property("GraphicsQuality", Variant::String("Automatic".into())).unwrap();
        app.update();
        let environment = app.world().resource::<Environment>();
        assert!(environment.manager.volumetrics_enabled && !environment.manager.glow_enabled);
    }

    fn everything_on() -> (LightManagerState, PostProcessingState) {
        let post = PostProcessingState { screen_space_reflections: true, reflection_quality: ReflectionQuality::High, depth_of_field: true, motion_blur: true, ..PostProcessingState::default() };
        (LightManagerState { sun_volumetric: true, volumetric_steps: 128, ..LightManagerState::default() }, post)
    }

    #[test]
    fn automatic_and_ultra_keep_the_game_settings() {
        for level in [GraphicsQuality::Automatic, GraphicsQuality::Ultra] {
            let (mut manager, mut post) = everything_on();
            let limits = apply(level, &mut manager, Some(&mut post));
            assert_eq!((manager, post), everything_on());
            assert_eq!(limits.cloud_quality, None);
            assert!(limits.ambient_occlusion);
            assert_eq!(limits, Limits { level, ..Limits::default() }, "every detail stays full");
        }
    }

    #[test]
    fn low_turns_every_expensive_feature_off() {
        let (mut manager, mut post) = everything_on();
        let limits = apply(GraphicsQuality::Low, &mut manager, Some(&mut post));
        assert!(!manager.shadows_enabled && !manager.glow_enabled && !manager.transmission_enabled);
        assert!(!manager.organic_patterns_enabled && !manager.triplanar_mapping_enabled);
        assert!(!manager.volumetrics_enabled && !manager.sun_volumetric && !manager.volumetric_clouds_enabled && !manager.reflection_probes_enabled);
        assert!(!post.screen_space_reflections && !post.depth_of_field && !post.motion_blur);
        assert!(!limits.ambient_occlusion);
        assert_eq!((limits.atmosphere_detail, limits.shadow_detail), (Detail::Reduced, Detail::Minimal));
        assert_eq!(sun_cascade_count(limits.shadow_detail), 2);
        assert!(manager.lens_flares_enabled && manager.trails_enabled, "cheap effects stay as set");
    }

    #[test]
    fn medium_and_high_cap_without_enabling() {
        let (mut manager, mut post) = everything_on();
        let limits = apply(GraphicsQuality::Medium, &mut manager, Some(&mut post));
        assert_eq!(manager.volumetric_steps, 24);
        assert!(!manager.organic_patterns_enabled && manager.triplanar_mapping_enabled && manager.glow_enabled);
        assert!(!post.screen_space_reflections && post.depth_of_field && !post.motion_blur);
        assert_eq!(cap_clouds(CloudQuality::High, &limits), CloudQuality::Low);
        assert_eq!((cap_medium_steps(128, &limits), cap_medium_steps(8, &limits)), (24, 8));
        let (mut manager, mut post) = everything_on();
        let limits = apply(GraphicsQuality::High, &mut manager, Some(&mut post));
        assert_eq!((manager.volumetric_steps, post.reflection_quality), (48, ReflectionQuality::Medium));
        assert_eq!(cap_clouds(CloudQuality::High, &limits), CloudQuality::Medium);
        assert_eq!(cap_clouds(CloudQuality::Low, &limits), CloudQuality::Low);
        let mut off = LightManagerState { glow_enabled: false, volumetric_steps: 16, ..LightManagerState::default() };
        apply(GraphicsQuality::High, &mut off, None);
        assert!(!off.glow_enabled, "a preset never turns a switch back on");
        assert_eq!(off.volumetric_steps, 16);
    }
}
