use super::class::ClassMeta;
use super::classes::BASE_INSTANCE;
use super::props::{asset_property, bool_property, color_property, enum_property, int_property, number_property, state_handle, tracked_fields};
use super::{ClassDescriptor, Instance};
use crate::datatypes::{Color3, Vector3};
use crate::enums::{DEPTH_OF_FIELD_MODE, DepthOfFieldMode, HIGHLIGHT_DEPTH_MODE, HighlightDepthMode, NORMAL_ID, NormalId, REFLECTION_QUALITY, ReflectionQuality, TONEMAPPER, Tonemapper};
use super::{PropertyDescriptor, PropertyKind, Variant, WeakInstance};
use super::classes::{read, write};

pub const SKYBOX_PARENTS: &[&str] = &["Skybox"];
pub const LIGHTING_PARENTS: &[&str] = &["LightingService"];
pub const PART_PARENTS: &[&str] = &["BasePart"];

#[derive(Clone, Debug, PartialEq)]
pub struct TimeOfDayState {
    pub clock_time: f32,
    pub cycle_speed: f32,
    pub latitude: f32,
    pub sun_texture: String,
    pub sun_size: f32,
    pub sun_color: Color3,
    pub sun_brightness: f32,
    pub moon_texture: String,
    pub moon_size: f32,
    pub moon_color: Color3,
    pub moon_brightness: f32,
    pub moon_phase: f32,
    pub stars_enabled: bool,
    pub star_count: f32,
    pub star_brightness: f32,
    pub star_texture: String,
    pub sun_rays: bool,
    pub sun_rays_intensity: f32,
    pub sun_rays_spread: f32,
    pub day_sky_color: Color3,
    pub day_horizon_color: Color3,
    pub sunset_color: Color3,
    pub night_sky_color: Color3,
    pub night_horizon_color: Color3,
}

impl Default for TimeOfDayState {
    fn default() -> Self {
        Self {
            clock_time: 14.0,
            cycle_speed: 0.0,
            latitude: 23.5,
            sun_texture: String::new(),
            sun_size: 2.5,
            sun_color: Color3::new(1.0, 0.95, 0.86),
            sun_brightness: 1.0,
            moon_texture: String::new(),
            moon_size: 2.0,
            moon_color: Color3::new(0.82, 0.87, 1.0),
            moon_brightness: 0.35,
            moon_phase: 0.5,
            stars_enabled: true,
            star_count: 3000.0,
            star_brightness: 1.0,
            star_texture: String::new(),
            sun_rays: true,
            sun_rays_intensity: 0.25,
            sun_rays_spread: 0.4,
            day_sky_color: Color3::new(0.24, 0.47, 0.85),
            day_horizon_color: Color3::new(0.66, 0.79, 0.93),
            sunset_color: Color3::new(0.98, 0.52, 0.28),
            night_sky_color: Color3::new(0.06, 0.09, 0.2),
            night_horizon_color: Color3::new(0.13, 0.17, 0.3),
        }
    }
}

tracked_fields!(TimeOfDayState {
    clock_time => "ClockTime",
    cycle_speed => "CycleSpeed",
    latitude => "Latitude",
    sun_texture => "SunTexture",
    sun_size => "SunSize",
    sun_color => "SunColor",
    sun_brightness => "SunBrightness",
    moon_texture => "MoonTexture",
    moon_size => "MoonSize",
    moon_color => "MoonColor",
    moon_brightness => "MoonBrightness",
    moon_phase => "MoonPhase",
    stars_enabled => "StarsEnabled",
    star_count => "StarCount",
    star_brightness => "StarBrightness",
    star_texture => "StarTexture",
    sun_rays => "SunRays",
    sun_rays_intensity => "SunRaysIntensity",
    sun_rays_spread => "SunRaysSpread",
    day_sky_color => "DaySkyColor",
    day_horizon_color => "DayHorizonColor",
    sunset_color => "SunsetColor",
    night_sky_color => "NightSkyColor",
    night_horizon_color => "NightHorizonColor",
});

pub fn celestial_direction(clock_time: f32, latitude: f32, opposite: bool) -> Vector3 {
    let hour_angle = (clock_time / 24.0) * std::f32::consts::TAU - std::f32::consts::PI;
    let hour_angle = if opposite { hour_angle + std::f32::consts::PI } else { hour_angle };
    let tilt = latitude.clamp(-89.0, 89.0).to_radians();
    let height = hour_angle.cos();
    Vector3::new(-hour_angle.sin(), height * tilt.cos(), height * tilt.sin()).unit()
}

impl TimeOfDayState {
    pub fn sun_direction(&self) -> Vector3 {
        celestial_direction(self.clock_time, self.latitude, false)
    }

    pub fn moon_direction(&self) -> Vector3 {
        celestial_direction(self.clock_time, self.latitude, true)
    }
}

pub static TIME_OF_DAY: ClassDescriptor = ClassDescriptor {
    name: "TimeOfDay",
    superclass: Some(&BASE_INSTANCE),
    is_abstract: false,
    meta: ClassMeta::new("🕑").creatable("Lighting").parents(SKYBOX_PARENTS),
    properties: &[
        number_property!(TimeOfDayState, "ClockTime", "Time", clock_time, 0.0, 24.0),
        number_property!(TimeOfDayState, "CycleSpeed", "Time", cycle_speed, -1440.0, 1440.0),
        number_property!(TimeOfDayState, "Latitude", "Time", latitude, -90.0, 90.0),
        asset_property!(TimeOfDayState, "SunTexture", "Sun", sun_texture, Image),
        number_property!(TimeOfDayState, "SunSize", "Sun", sun_size, 0.1, 45.0),
        color_property!(TimeOfDayState, "SunColor", "Sun", sun_color),
        number_property!(TimeOfDayState, "SunBrightness", "Sun", sun_brightness, 0.0, 10.0),
        bool_property!(TimeOfDayState, "SunRays", "Sun", sun_rays),
        number_property!(TimeOfDayState, "SunRaysIntensity", "Sun", sun_rays_intensity, 0.0, 1.0),
        number_property!(TimeOfDayState, "SunRaysSpread", "Sun", sun_rays_spread, 0.0, 1.0),
        asset_property!(TimeOfDayState, "MoonTexture", "Moon", moon_texture, Image),
        number_property!(TimeOfDayState, "MoonSize", "Moon", moon_size, 0.1, 45.0),
        color_property!(TimeOfDayState, "MoonColor", "Moon", moon_color),
        number_property!(TimeOfDayState, "MoonBrightness", "Moon", moon_brightness, 0.0, 10.0),
        number_property!(TimeOfDayState, "MoonPhase", "Moon", moon_phase, 0.0, 1.0),
        bool_property!(TimeOfDayState, "StarsEnabled", "Stars", stars_enabled),
        number_property!(TimeOfDayState, "StarCount", "Stars", star_count, 0.0, 20000.0),
        number_property!(TimeOfDayState, "StarBrightness", "Stars", star_brightness, 0.0, 5.0),
        asset_property!(TimeOfDayState, "StarTexture", "Stars", star_texture, Image),
        color_property!(TimeOfDayState, "DaySkyColor", "Sky", day_sky_color),
        color_property!(TimeOfDayState, "DayHorizonColor", "Sky", day_horizon_color),
        color_property!(TimeOfDayState, "SunsetColor", "Sky", sunset_color),
        color_property!(TimeOfDayState, "NightSkyColor", "Sky", night_sky_color),
        color_property!(TimeOfDayState, "NightHorizonColor", "Sky", night_horizon_color),
    ],
    new_state: || Box::new(TimeOfDayState::default()),
};

#[derive(Clone, Debug, PartialEq)]
pub struct CloudsState {
    pub enabled: bool,
    pub cover: f32,
    pub density: f32,
    pub color: Color3,
    pub scale: f32,
    pub speed: f32,
    pub wind_angle: f32,
    pub altitude: f32,
    pub stretch: f32,
}

pub const DEFAULT_CLOUD_ALTITUDE: f32 = 2000.0;

impl Default for CloudsState {
    fn default() -> Self {
        Self { enabled: true, cover: 0.45, density: 0.8, color: Color3::WHITE, scale: 1.0, speed: 1.0, wind_angle: 30.0, altitude: DEFAULT_CLOUD_ALTITUDE, stretch: 1.0 }
    }
}

tracked_fields!(CloudsState {
    enabled => "Enabled",
    cover => "Cover",
    density => "Density",
    color => "Color",
    scale => "Scale",
    speed => "Speed",
    wind_angle => "WindAngle",
    altitude => "Altitude",
    stretch => "Stretch",
});

pub static CLOUDS: ClassDescriptor = ClassDescriptor {
    name: "Clouds",
    superclass: Some(&BASE_INSTANCE),
    is_abstract: false,
    meta: ClassMeta::new("☁").creatable("Lighting").parents(SKYBOX_PARENTS),
    properties: &[
        bool_property!(CloudsState, "Enabled", "Clouds", enabled),
        number_property!(CloudsState, "Cover", "Clouds", cover, 0.0, 1.0),
        number_property!(CloudsState, "Density", "Clouds", density, 0.0, 1.0),
        color_property!(CloudsState, "Color", "Clouds", color),
        number_property!(CloudsState, "Scale", "Clouds", scale, 0.1, 10.0),
        number_property!(CloudsState, "Altitude", "Clouds", altitude, 100.0, 20000.0),
        number_property!(CloudsState, "Speed", "Wind", speed, 0.0, 50.0),
        number_property!(CloudsState, "WindAngle", "Wind", wind_angle, 0.0, 360.0),
        number_property!(CloudsState, "Stretch", "Wind", stretch, 1.0, 8.0),
    ],
    new_state: || Box::new(CloudsState::default()),
};

#[derive(Clone, Debug, PartialEq)]
pub struct AtmosphereState {
    pub density: f32,
    pub offset: f32,
    pub color: Color3,
    pub decay: Color3,
    pub glare: f32,
    pub haze: f32,
    pub fog_height: f32,
}

impl Default for AtmosphereState {
    fn default() -> Self {
        Self {
            density: 0.35,
            offset: 0.25,
            color: Color3::new(0.78, 0.81, 0.86),
            decay: Color3::new(0.58, 0.47, 0.40),
            glare: 0.3,
            haze: 1.0,
            fog_height: 0.0,
        }
    }
}

tracked_fields!(AtmosphereState {
    density => "Density",
    offset => "Offset",
    color => "Color",
    decay => "Decay",
    glare => "Glare",
    haze => "Haze",
    fog_height => "FogHeight",
});

const THIN_FOG: f32 = 0.3;
const MAX_VISIBILITY: f32 = 1.0e7;

impl AtmosphereState {
    pub fn visibility(&self) -> f32 {
        let density = self.density.clamp(0.0, 1.0);
        let thin = (THIN_FOG / density.max(1e-4)).max(1.0).powi(2);
        (12.0 + (1.0 - density).powi(3) * 2400.0 * thin).min(MAX_VISIBILITY)
    }
}

pub static ATMOSPHERE: ClassDescriptor = ClassDescriptor {
    name: "Atmosphere",
    superclass: Some(&BASE_INSTANCE),
    is_abstract: false,
    meta: ClassMeta::new("🌫").creatable("Lighting").parents(SKYBOX_PARENTS),
    properties: &[
        number_property!(AtmosphereState, "Density", "Fog", density, 0.0, 1.0),
        number_property!(AtmosphereState, "Offset", "Fog", offset, 0.0, 1.0),
        color_property!(AtmosphereState, "Color", "Fog", color),
        color_property!(AtmosphereState, "Decay", "Fog", decay),
        number_property!(AtmosphereState, "FogHeight", "Fog", fog_height, 0.0, 1.0),
        number_property!(AtmosphereState, "Glare", "Haze", glare, 0.0, 10.0),
        number_property!(AtmosphereState, "Haze", "Haze", haze, 0.0, 10.0),
    ],
    new_state: || Box::new(AtmosphereState::default()),
};

#[derive(Clone, Debug, PartialEq)]
pub struct PostProcessingState {
    pub enabled: bool,
    pub exposure: f32,
    pub brightness: f32,
    pub contrast: f32,
    pub saturation: f32,
    pub temperature: f32,
    pub tint: f32,
    pub hue: f32,
    pub tint_color: Color3,
    pub bloom_intensity: f32,
    pub bloom_threshold: f32,
    pub vignette: f32,
    pub vignette_color: Color3,
    pub chromatic_aberration: f32,
    pub shader: String,
    pub depth_of_field: bool,
    pub focus_distance: f32,
    pub aperture: f32,
    pub depth_of_field_mode: DepthOfFieldMode,
    pub max_blur: f32,
    pub motion_blur: bool,
    pub shutter_angle: f32,
    pub motion_blur_samples: i32,
    pub screen_space_reflections: bool,
    pub reflection_quality: ReflectionQuality,
    pub tonemapper: Tonemapper,
    pub color_grading_lut: String,
    pub lut_intensity: f32,
}

impl Default for PostProcessingState {
    fn default() -> Self {
        Self {
            enabled: true,
            exposure: 0.0,
            brightness: 0.0,
            contrast: 0.0,
            saturation: 0.0,
            temperature: 0.0,
            tint: 0.0,
            hue: 0.0,
            tint_color: Color3::WHITE,
            bloom_intensity: 0.12,
            bloom_threshold: 0.0,
            vignette: 0.0,
            vignette_color: Color3::BLACK,
            chromatic_aberration: 0.0,
            shader: String::new(),
            depth_of_field: false,
            focus_distance: 30.0,
            aperture: 2.8,
            depth_of_field_mode: DepthOfFieldMode::Gaussian,
            max_blur: 48.0,
            motion_blur: false,
            shutter_angle: 180.0,
            motion_blur_samples: 4,
            screen_space_reflections: false,
            reflection_quality: ReflectionQuality::Medium,
            tonemapper: Tonemapper::Automatic,
            color_grading_lut: String::new(),
            lut_intensity: 1.0,
        }
    }
}

tracked_fields!(PostProcessingState {
    enabled => "Enabled",
    exposure => "Exposure",
    brightness => "Brightness",
    contrast => "Contrast",
    saturation => "Saturation",
    temperature => "Temperature",
    tint => "Tint",
    hue => "Hue",
    tint_color => "TintColor",
    bloom_intensity => "BloomIntensity",
    bloom_threshold => "BloomThreshold",
    vignette => "Vignette",
    vignette_color => "VignetteColor",
    chromatic_aberration => "ChromaticAberration",
    shader => "Shader",
    depth_of_field => "DepthOfField",
    focus_distance => "FocusDistance",
    aperture => "Aperture",
    depth_of_field_mode => "DepthOfFieldMode",
    max_blur => "MaxBlur",
    motion_blur => "MotionBlur",
    shutter_angle => "ShutterAngle",
    motion_blur_samples => "MotionBlurSamples",
    screen_space_reflections => "ScreenSpaceReflections",
    reflection_quality => "ReflectionQuality",
    tonemapper => "Tonemapper",
    color_grading_lut => "ColorGradingLUT",
    lut_intensity => "LUTIntensity",
});

const DEPTH_OF_FIELD_TUNING: [&str; 4] = ["FocusDistance", "Aperture", "DepthOfFieldMode", "MaxBlur"];
const MOTION_BLUR_TUNING: [&str; 2] = ["ShutterAngle", "MotionBlurSamples"];
const REFLECTION_TUNING: [&str; 1] = ["ReflectionQuality"];

pub static POST_PROCESSING: ClassDescriptor = ClassDescriptor {
    name: "PostProcessing",
    superclass: Some(&BASE_INSTANCE),
    is_abstract: false,
    meta: ClassMeta::new("🎞").creatable("Lighting").parents(LIGHTING_PARENTS).toggles(&[
        ("DepthOfField", &DEPTH_OF_FIELD_TUNING),
        ("MotionBlur", &MOTION_BLUR_TUNING),
        ("ScreenSpaceReflections", &REFLECTION_TUNING),
    ]),
    properties: &[
        bool_property!(PostProcessingState, "Enabled", "Behavior", enabled),
        number_property!(PostProcessingState, "Exposure", "Color", exposure, -8.0, 8.0),
        number_property!(PostProcessingState, "Brightness", "Color", brightness, -1.0, 1.0),
        number_property!(PostProcessingState, "Contrast", "Color", contrast, -1.0, 1.0),
        number_property!(PostProcessingState, "Saturation", "Color", saturation, -1.0, 1.0),
        number_property!(PostProcessingState, "Temperature", "Color", temperature, -1.0, 1.0),
        number_property!(PostProcessingState, "Tint", "Color", tint, -1.0, 1.0),
        number_property!(PostProcessingState, "Hue", "Color", hue, -180.0, 180.0),
        color_property!(PostProcessingState, "TintColor", "Color", tint_color),
        number_property!(PostProcessingState, "BloomIntensity", "Bloom", bloom_intensity, 0.0, 1.0),
        number_property!(PostProcessingState, "BloomThreshold", "Bloom", bloom_threshold, 0.0, 10.0),
        number_property!(PostProcessingState, "Vignette", "Lens", vignette, 0.0, 1.0),
        color_property!(PostProcessingState, "VignetteColor", "Lens", vignette_color),
        number_property!(PostProcessingState, "ChromaticAberration", "Lens", chromatic_aberration, 0.0, 1.0),
        asset_property!(PostProcessingState, "Shader", "Shader", shader, Shader),
        enum_property!(PostProcessingState, "Tonemapper", "Tone Mapping", tonemapper, Tonemapper, TONEMAPPER),
        asset_property!(PostProcessingState, "ColorGradingLUT", "Tone Mapping", color_grading_lut, Any),
        number_property!(PostProcessingState, "LUTIntensity", "Tone Mapping", lut_intensity, 0.0, 1.0),
        bool_property!(PostProcessingState, "DepthOfField", "Depth of Field", depth_of_field),
        number_property!(PostProcessingState, "FocusDistance", "Depth of Field", focus_distance, 0.1, 10000.0),
        number_property!(PostProcessingState, "Aperture", "Depth of Field", aperture, 0.5, 64.0),
        enum_property!(PostProcessingState, "DepthOfFieldMode", "Depth of Field", depth_of_field_mode, DepthOfFieldMode, DEPTH_OF_FIELD_MODE),
        number_property!(PostProcessingState, "MaxBlur", "Depth of Field", max_blur, 1.0, 128.0),
        bool_property!(PostProcessingState, "MotionBlur", "Motion Blur", motion_blur),
        number_property!(PostProcessingState, "ShutterAngle", "Motion Blur", shutter_angle, 0.0, 360.0),
        int_property!(PostProcessingState, "MotionBlurSamples", "Motion Blur", motion_blur_samples, 1, 32),
        bool_property!(PostProcessingState, "ScreenSpaceReflections", "Reflections", screen_space_reflections),
        enum_property!(PostProcessingState, "ReflectionQuality", "Reflections", reflection_quality, ReflectionQuality, REFLECTION_QUALITY),
    ],
    new_state: || Box::new(PostProcessingState::default()),
};

pub const DEFAULT_SHADOW_DRAW_DISTANCE: f32 = 150.0;
pub const MIN_SHADOW_DRAW_DISTANCE: f32 = 10.0;
pub const MAX_SHADOW_DRAW_DISTANCE: f32 = 20000.0;

#[derive(Clone, Debug, PartialEq)]
pub struct LightManagerState {
    pub enabled: bool,
    pub brightness: f32,
    pub range_scale: f32,
    pub shadows_enabled: bool,
    pub shadow_draw_distance: f32,
    pub ambient_color: Color3,
    pub ambient_brightness: f32,
    pub volumetrics_enabled: bool,
    pub volumetric_steps: i32,
    pub sun_volumetric: bool,
    pub reflection_probes_enabled: bool,
    pub sky_lighting_enabled: bool,
    pub volumetric_clouds_enabled: bool,
    pub glow_enabled: bool,
    pub lens_flares_enabled: bool,
    pub light_textures_enabled: bool,
    pub post_volumes_enabled: bool,
    pub trails_enabled: bool,
    pub effect_mediums_enabled: bool,
    pub transmission_enabled: bool,
    pub organic_patterns_enabled: bool,
    pub triplanar_mapping_enabled: bool,
}

impl Default for LightManagerState {
    fn default() -> Self {
        Self {
            enabled: true,
            brightness: 1.0,
            range_scale: 1.0,
            shadows_enabled: true,
            shadow_draw_distance: DEFAULT_SHADOW_DRAW_DISTANCE,
            ambient_color: Color3::WHITE,
            ambient_brightness: 1.0,
            volumetrics_enabled: true,
            volumetric_steps: 64,
            sun_volumetric: false,
            reflection_probes_enabled: true,
            sky_lighting_enabled: true,
            volumetric_clouds_enabled: true,
            glow_enabled: true,
            lens_flares_enabled: true,
            light_textures_enabled: true,
            post_volumes_enabled: true,
            trails_enabled: true,
            effect_mediums_enabled: true,
            transmission_enabled: true,
            organic_patterns_enabled: true,
            triplanar_mapping_enabled: true,
        }
    }
}

tracked_fields!(LightManagerState {
    enabled => "Enabled",
    brightness => "Brightness",
    range_scale => "RangeScale",
    shadows_enabled => "ShadowsEnabled",
    shadow_draw_distance => "ShadowDrawDistance",
    ambient_color => "AmbientColor",
    ambient_brightness => "AmbientBrightness",
    volumetrics_enabled => "VolumetricsEnabled",
    volumetric_steps => "VolumetricSteps",
    sun_volumetric => "SunVolumetric",
    reflection_probes_enabled => "ReflectionProbesEnabled",
    sky_lighting_enabled => "SkyLightingEnabled",
    volumetric_clouds_enabled => "VolumetricCloudsEnabled",
    glow_enabled => "GlowEnabled",
    lens_flares_enabled => "LensFlaresEnabled",
    light_textures_enabled => "LightTexturesEnabled",
    post_volumes_enabled => "PostVolumesEnabled",
    trails_enabled => "TrailsEnabled",
    effect_mediums_enabled => "EffectMediumsEnabled",
    transmission_enabled => "TransmissionEnabled",
    organic_patterns_enabled => "OrganicPatternsEnabled",
    triplanar_mapping_enabled => "TriplanarMappingEnabled",
});

const VOLUMETRIC_TUNING: [&str; 2] = ["VolumetricSteps", "SunVolumetric"];

pub static LIGHT_MANAGER: ClassDescriptor = ClassDescriptor {
    name: "LightManager",
    superclass: Some(&BASE_INSTANCE),
    is_abstract: false,
    meta: ClassMeta::new("🎚").creatable("Lighting").parents(LIGHTING_PARENTS).toggles(&[("VolumetricsEnabled", &VOLUMETRIC_TUNING)]),
    properties: &[
        bool_property!(LightManagerState, "Enabled", "Lights", enabled),
        number_property!(LightManagerState, "Brightness", "Lights", brightness, 0.0, 10.0),
        number_property!(LightManagerState, "RangeScale", "Lights", range_scale, 0.0, 10.0),
        bool_property!(LightManagerState, "ShadowsEnabled", "Lights", shadows_enabled),
        number_property!(LightManagerState, "ShadowDrawDistance", "Lights", shadow_draw_distance, MIN_SHADOW_DRAW_DISTANCE, MAX_SHADOW_DRAW_DISTANCE),
        color_property!(LightManagerState, "AmbientColor", "Ambient", ambient_color),
        number_property!(LightManagerState, "AmbientBrightness", "Ambient", ambient_brightness, 0.0, 10.0),
        bool_property!(LightManagerState, "VolumetricsEnabled", "Volumetrics", volumetrics_enabled),
        int_property!(LightManagerState, "VolumetricSteps", "Volumetrics", volumetric_steps, 4, 256),
        bool_property!(LightManagerState, "SunVolumetric", "Volumetrics", sun_volumetric),
        bool_property!(LightManagerState, "ReflectionProbesEnabled", "Reflections", reflection_probes_enabled),
        bool_property!(LightManagerState, "SkyLightingEnabled", "Reflections", sky_lighting_enabled),
        bool_property!(LightManagerState, "VolumetricCloudsEnabled", "Sky", volumetric_clouds_enabled),
        bool_property!(LightManagerState, "GlowEnabled", "Effects", glow_enabled),
        bool_property!(LightManagerState, "LensFlaresEnabled", "Effects", lens_flares_enabled),
        bool_property!(LightManagerState, "LightTexturesEnabled", "Effects", light_textures_enabled),
        bool_property!(LightManagerState, "PostVolumesEnabled", "Effects", post_volumes_enabled),
        bool_property!(LightManagerState, "TrailsEnabled", "Effects", trails_enabled),
        bool_property!(LightManagerState, "EffectMediumsEnabled", "Effects", effect_mediums_enabled),
        bool_property!(LightManagerState, "TransmissionEnabled", "Materials", transmission_enabled),
        bool_property!(LightManagerState, "OrganicPatternsEnabled", "Materials", organic_patterns_enabled),
        bool_property!(LightManagerState, "TriplanarMappingEnabled", "Materials", triplanar_mapping_enabled),
    ],
    new_state: || Box::new(LightManagerState::default()),
};

#[derive(Clone, Debug, PartialEq)]
pub struct LightState {
    pub enabled: bool,
    pub color: Color3,
    pub brightness: f32,
    pub range: f32,
    pub cast_shadow: bool,
    pub angle: f32,
    pub face: NormalId,
    pub volumetric: bool,
}

impl Default for LightState {
    fn default() -> Self {
        Self { enabled: true, color: Color3::WHITE, brightness: 1.0, range: 16.0, cast_shadow: false, angle: 90.0, face: NormalId::Front, volumetric: false }
    }
}

tracked_fields!(LightState {
    enabled => "Enabled",
    color => "Color",
    brightness => "Brightness",
    range => "Range",
    cast_shadow => "CastShadow",
    angle => "Angle",
    face => "Face",
    volumetric => "Volumetric",
});

const LIGHT_BASE_PROPERTIES: [super::PropertyDescriptor; 6] = [
    bool_property!(LightState, "Enabled", "Light", enabled),
    color_property!(LightState, "Color", "Light", color),
    number_property!(LightState, "Brightness", "Light", brightness, 0.0, 100.0),
    number_property!(LightState, "Range", "Light", range, 0.0, 120.0),
    bool_property!(LightState, "CastShadow", "Light", cast_shadow),
    bool_property!(LightState, "Volumetric", "Light", volumetric),
];

pub static LIGHT: ClassDescriptor = ClassDescriptor {
    name: "Light",
    superclass: Some(&BASE_INSTANCE),
    is_abstract: true,
    meta: ClassMeta::new("💡").parents(PART_PARENTS),
    properties: &LIGHT_BASE_PROPERTIES,
    new_state: || Box::new(LightState::default()),
};

pub static POINT_LIGHT: ClassDescriptor = ClassDescriptor {
    name: "PointLight",
    superclass: Some(&LIGHT),
    is_abstract: false,
    meta: ClassMeta::new("💡").creatable("Lights").parents(PART_PARENTS),
    properties: &[],
    new_state: || Box::new(LightState::default()),
};

const DIRECTIONAL_LIGHT_PROPERTIES: [super::PropertyDescriptor; 2] = [
    number_property!(LightState, "Angle", "Light", angle, 0.0, 180.0),
    enum_property!(LightState, "Face", "Light", face, NormalId, NORMAL_ID),
];

pub static SPOT_LIGHT: ClassDescriptor = ClassDescriptor {
    name: "SpotLight",
    superclass: Some(&LIGHT),
    is_abstract: false,
    meta: ClassMeta::new("🔦").creatable("Lights").parents(PART_PARENTS),
    properties: &DIRECTIONAL_LIGHT_PROPERTIES,
    new_state: || Box::new(LightState::default()),
};

pub static SURFACE_LIGHT: ClassDescriptor = ClassDescriptor {
    name: "SurfaceLight",
    superclass: Some(&LIGHT),
    is_abstract: false,
    meta: ClassMeta::new("🔲").creatable("Lights").parents(PART_PARENTS),
    properties: &DIRECTIONAL_LIGHT_PROPERTIES,
    new_state: || Box::new(LightState::default()),
};

pub static PART_LIGHT: ClassDescriptor = ClassDescriptor {
    name: "PartLight",
    superclass: Some(&LIGHT),
    is_abstract: false,
    meta: ClassMeta::new("🔆").creatable("Lights").parents(PART_PARENTS),
    properties: &[],
    new_state: || Box::new(LightState { range: 12.0, ..LightState::default() }),
};

#[derive(Clone)]
pub struct HighlightState {
    pub adornee: WeakInstance,
    pub enabled: bool,
    pub fill_color: Color3,
    pub fill_transparency: f32,
    pub outline_color: Color3,
    pub outline_transparency: f32,
    pub depth_mode: HighlightDepthMode,
}

impl Default for HighlightState {
    fn default() -> Self {
        Self {
            adornee: WeakInstance::new(),
            enabled: true,
            fill_color: Color3::new(1.0, 0.0, 0.0),
            fill_transparency: 0.5,
            outline_color: Color3::WHITE,
            outline_transparency: 0.0,
            depth_mode: HighlightDepthMode::AlwaysOnTop,
        }
    }
}

impl crate::instance::TrackedState for HighlightState {
    fn changed_properties(before: &Self, after: &Self) -> Vec<&'static str> {
        let mut changed = Vec::new();
        let checks = [
            ("Adornee", before.adornee.upgrade() != after.adornee.upgrade()),
            ("Enabled", before.enabled != after.enabled),
            ("FillColor", before.fill_color != after.fill_color),
            ("FillTransparency", before.fill_transparency != after.fill_transparency),
            ("OutlineColor", before.outline_color != after.outline_color),
            ("OutlineTransparency", before.outline_transparency != after.outline_transparency),
            ("DepthMode", before.depth_mode != after.depth_mode),
        ];
        changed.extend(checks.into_iter().filter(|(_, differs)| *differs).map(|(name, _)| name));
        changed
    }
}

impl HighlightState {
    pub fn target(&self, highlight: &Instance) -> Option<Instance> {
        self.adornee.upgrade().filter(|adornee| !adornee.is_destroyed()).or_else(|| highlight.parent())
    }
}

pub static HIGHLIGHT: ClassDescriptor = ClassDescriptor {
    name: "Highlight",
    superclass: Some(&BASE_INSTANCE),
    is_abstract: false,
    meta: ClassMeta::new("✳").creatable("Rendering"),
    properties: &[
        PropertyDescriptor {
            name: "Adornee",
            kind: PropertyKind::Instance("BaseInstance"),
            category: "Highlight",
            read_only: false,
            serialized: true,
            get: |instance| Variant::Instance(read(instance, |state: &HighlightState| state.adornee.upgrade())),
            set: Some(|instance, value| {
                let target = value.instance_value()?;
                write(instance, |state: &mut HighlightState| state.adornee = target.as_ref().map(Instance::downgrade).unwrap_or_default())
            }),
        },
        bool_property!(HighlightState, "Enabled", "Highlight", enabled),
        color_property!(HighlightState, "FillColor", "Fill", fill_color),
        number_property!(HighlightState, "FillTransparency", "Fill", fill_transparency, 0.0, 1.0),
        color_property!(HighlightState, "OutlineColor", "Outline", outline_color),
        number_property!(HighlightState, "OutlineTransparency", "Outline", outline_transparency, 0.0, 1.0),
        enum_property!(HighlightState, "DepthMode", "Highlight", depth_mode, HighlightDepthMode, HIGHLIGHT_DEPTH_MODE),
    ],
    new_state: || Box::new(HighlightState::default()),
};

state_handle!(Highlight: Instance => HIGHLIGHT, HighlightState, creatable);
state_handle!(TimeOfDay: Instance => TIME_OF_DAY, TimeOfDayState, creatable);
state_handle!(Clouds: Instance => CLOUDS, CloudsState, creatable);
state_handle!(Atmosphere: Instance => ATMOSPHERE, AtmosphereState, creatable);
state_handle!(PostProcessing: Instance => POST_PROCESSING, PostProcessingState, creatable);
state_handle!(LightManager: Instance => LIGHT_MANAGER, LightManagerState, creatable);
state_handle!(Light: Instance => LIGHT, LightState);
state_handle!(PointLight: Light => POINT_LIGHT, LightState, creatable);
state_handle!(SpotLight: Light => SPOT_LIGHT, LightState, creatable);
state_handle!(SurfaceLight: Light => SURFACE_LIGHT, LightState, creatable);
state_handle!(PartLight: Light => PART_LIGHT, LightState, creatable);

pub static LIGHTING_CLASSES: [&ClassDescriptor; 11] =
    [&TIME_OF_DAY, &CLOUDS, &ATMOSPHERE, &POST_PROCESSING, &LIGHT_MANAGER, &LIGHT, &POINT_LIGHT, &SPOT_LIGHT, &SURFACE_LIGHT, &PART_LIGHT, &HIGHLIGHT];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::instance::{ClassExt, ClassHandle, Part, Variant};

    #[test]
    fn lights_inherit_shared_properties_and_sun_tracks_time() {
        let part = Part::new();
        let spot = SpotLight::new();
        spot.set_parent(Some(part.instance())).unwrap();
        spot.set_property("Brightness", Variant::Number(4.0)).unwrap();
        spot.set_property("Face", Variant::String("Top".into())).unwrap();
        assert_eq!(spot.read(|state| (state.brightness, state.face)), (4.0, NormalId::Top));
        assert!(Light::cast(spot.instance()).is_some());
        assert!(SPOT_LIGHT.accepts_parent(part.instance()));
        assert!(!SPOT_LIGHT.accepts_parent(&Instance::new("Folder").unwrap()));

        let noon = TimeOfDayState { clock_time: 12.0, ..TimeOfDayState::default() };
        let midnight = TimeOfDayState { clock_time: 0.0, ..TimeOfDayState::default() };
        assert!(noon.sun_direction().y > 0.8);
        assert!(midnight.sun_direction().y < -0.8);
        assert!(midnight.moon_direction().y > 0.8);
    }

    #[test]
    fn thin_atmospheres_fade_out_smoothly() {
        let visibility = |density: f32| AtmosphereState { density, ..AtmosphereState::default() }.visibility();
        let mut previous = f32::INFINITY;
        for step in 1..=100 {
            let current = visibility(step as f32 / 100.0);
            assert!(current < previous, "visibility shrinks as density grows ({step})");
            previous = current;
        }
        assert!(visibility(0.06) > 40_000.0, "a light haze stays far away: {}", visibility(0.06));
        assert!((visibility(0.3) - 835.2).abs() < 0.5);
        assert!((visibility(0.8) - 31.2).abs() < 0.5);
        assert!((visibility(1.0) - 12.0).abs() < 1e-3);
        assert!(visibility(0.0).is_finite());
    }
}
