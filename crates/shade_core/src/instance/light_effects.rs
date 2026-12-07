use super::class::ClassMeta;
use super::classes::{BASE_INSTANCE, read, write};
use super::props::{asset_property, bool_property, cframe_property, color_property, enum_property, int_property, number_property, state_handle, tracked_fields, vector3_property};
use super::{ClassDescriptor, Instance, PropertyDescriptor, PropertyKind, Variant};
use crate::datatypes::{CFrame, Color3, Vector3};
use crate::enums::{LENS_FLARE_STYLE, LIGHT_TEXTURE_LAYOUT, LensFlareStyle, LightTextureLayout, REFLECTION_PROBE_MODE, ReflectionProbeMode};

pub const LIGHT_EFFECT_PARENTS: &[&str] = &["Light", "TimeOfDay"];
pub const MAX_GHOSTS: i32 = 8;

#[derive(Clone, Debug, PartialEq)]
pub struct FogVolumeState {
    pub cframe: CFrame,
    pub size: Vector3,
    pub enabled: bool,
    pub color: Color3,
    pub density: f32,
    pub absorption: f32,
    pub scattering: f32,
    pub asymmetry: f32,
    pub light_intensity: f32,
    pub light_tint: Color3,
    pub noise: f32,
    pub wind: Vector3,
    pub follow_camera: bool,
}

impl Default for FogVolumeState {
    fn default() -> Self {
        Self {
            cframe: CFrame::IDENTITY,
            size: Vector3::new(32.0, 12.0, 32.0),
            enabled: true,
            color: Color3::WHITE,
            density: 0.03,
            absorption: 0.3,
            scattering: 0.3,
            asymmetry: 0.5,
            light_intensity: 1.0,
            light_tint: Color3::WHITE,
            noise: 0.0,
            wind: Vector3::new(0.0, 0.0, 0.0),
            follow_camera: false,
        }
    }
}

tracked_fields!(FogVolumeState {
    cframe => "CFrame",
    size => "Size",
    enabled => "Enabled",
    color => "Color",
    density => "Density",
    absorption => "Absorption",
    scattering => "Scattering",
    asymmetry => "ScatteringAsymmetry",
    light_intensity => "LightIntensity",
    light_tint => "LightTint",
    noise => "Noise",
    wind => "Wind",
    follow_camera => "FollowCamera",
});

pub static FOG_VOLUME: ClassDescriptor = ClassDescriptor {
    name: "FogVolume",
    superclass: Some(&BASE_INSTANCE),
    is_abstract: false,
    meta: ClassMeta::new("🌫").creatable("Lighting"),
    properties: &[
        cframe_property!(FogVolumeState, "CFrame", "Transform", cframe),
        PropertyDescriptor {
            name: "Position",
            kind: PropertyKind::Vector3,
            category: "Transform",
            read_only: false,
            serialized: false,
            get: |instance| Variant::Vector3(read(instance, |state: &FogVolumeState| state.cframe.position())),
            set: Some(|instance, value| {
                let position = value.vector3_value()?;
                write(instance, |state: &mut FogVolumeState| state.cframe = state.cframe.with_position(position))
            }),
        },
        vector3_property!(FogVolumeState, "Size", "Transform", size),
        bool_property!(FogVolumeState, "FollowCamera", "Transform", follow_camera),
        bool_property!(FogVolumeState, "Enabled", "Fog", enabled),
        color_property!(FogVolumeState, "Color", "Fog", color),
        number_property!(FogVolumeState, "Density", "Fog", density, 0.0, 10.0),
        number_property!(FogVolumeState, "Absorption", "Fog", absorption, 0.0, 10.0),
        number_property!(FogVolumeState, "Scattering", "Fog", scattering, 0.0, 10.0),
        number_property!(FogVolumeState, "ScatteringAsymmetry", "Fog", asymmetry, -0.95, 0.95),
        number_property!(FogVolumeState, "LightIntensity", "Light", light_intensity, 0.0, 100.0),
        color_property!(FogVolumeState, "LightTint", "Light", light_tint),
        number_property!(FogVolumeState, "Noise", "Noise", noise, 0.0, 1.0),
        vector3_property!(FogVolumeState, "Wind", "Noise", wind),
    ],
    new_state: || Box::new(FogVolumeState::default()),
};

#[derive(Clone, Debug, PartialEq)]
pub struct LightTextureState {
    pub enabled: bool,
    pub texture: String,
    pub layout: LightTextureLayout,
    pub tiled: bool,
    pub tile_size: f32,
}

impl Default for LightTextureState {
    fn default() -> Self {
        Self { enabled: true, texture: String::new(), layout: LightTextureLayout::CrossVertical, tiled: true, tile_size: 64.0 }
    }
}

tracked_fields!(LightTextureState {
    enabled => "Enabled",
    texture => "Texture",
    layout => "Layout",
    tiled => "Tiled",
    tile_size => "TileSize",
});

pub static LIGHT_TEXTURE: ClassDescriptor = ClassDescriptor {
    name: "LightTexture",
    superclass: Some(&BASE_INSTANCE),
    is_abstract: false,
    meta: ClassMeta::new("🖼").creatable("Lights").parents(LIGHT_EFFECT_PARENTS),
    properties: &[
        bool_property!(LightTextureState, "Enabled", "Texture", enabled),
        asset_property!(LightTextureState, "Texture", "Texture", texture, Image),
        enum_property!(LightTextureState, "Layout", "Point Light", layout, LightTextureLayout, LIGHT_TEXTURE_LAYOUT),
        bool_property!(LightTextureState, "Tiled", "Sun", tiled),
        number_property!(LightTextureState, "TileSize", "Sun", tile_size, 0.5, 10000.0),
    ],
    new_state: || Box::new(LightTextureState::default()),
};

#[derive(Clone, Debug, PartialEq)]
pub struct LensFlareState {
    pub enabled: bool,
    pub intensity: f32,
    pub color: Color3,
    pub size: f32,
    pub ghost_count: i32,
    pub style: LensFlareStyle,
    pub occlusion: bool,
}

impl Default for LensFlareState {
    fn default() -> Self {
        Self { enabled: true, intensity: 1.0, color: Color3::WHITE, size: 1.0, ghost_count: 4, style: LensFlareStyle::Ghosts, occlusion: true }
    }
}

tracked_fields!(LensFlareState {
    enabled => "Enabled",
    intensity => "Intensity",
    color => "Color",
    size => "Size",
    ghost_count => "GhostCount",
    style => "Style",
    occlusion => "Occlusion",
});

pub static LENS_FLARE: ClassDescriptor = ClassDescriptor {
    name: "LensFlare",
    superclass: Some(&BASE_INSTANCE),
    is_abstract: false,
    meta: ClassMeta::new("✨").creatable("Lights").parents(LIGHT_EFFECT_PARENTS),
    properties: &[
        bool_property!(LensFlareState, "Enabled", "Flare", enabled),
        number_property!(LensFlareState, "Intensity", "Flare", intensity, 0.0, 10.0),
        color_property!(LensFlareState, "Color", "Flare", color),
        number_property!(LensFlareState, "Size", "Flare", size, 0.05, 10.0),
        int_property!(LensFlareState, "GhostCount", "Flare", ghost_count, 0, MAX_GHOSTS),
        enum_property!(LensFlareState, "Style", "Flare", style, LensFlareStyle, LENS_FLARE_STYLE),
        bool_property!(LensFlareState, "Occlusion", "Flare", occlusion),
    ],
    new_state: || Box::new(LensFlareState::default()),
};

#[derive(Clone, Debug, PartialEq)]
pub struct ReflectionProbeState {
    pub cframe: CFrame,
    pub size: Vector3,
    pub enabled: bool,
    pub mode: ReflectionProbeMode,
    pub resolution: i32,
    pub intensity: f32,
    pub falloff: f32,
    pub update_interval: f32,
    pub box_projection: bool,
    pub refreshes: u64,
}

impl Default for ReflectionProbeState {
    fn default() -> Self {
        Self {
            cframe: CFrame::IDENTITY,
            size: Vector3::new(32.0, 16.0, 32.0),
            enabled: true,
            mode: ReflectionProbeMode::Baked,
            resolution: 256,
            intensity: 1.0,
            falloff: 0.2,
            update_interval: 1.0,
            box_projection: true,
            refreshes: 0,
        }
    }
}

tracked_fields!(ReflectionProbeState {
    cframe => "CFrame",
    size => "Size",
    enabled => "Enabled",
    mode => "Mode",
    resolution => "Resolution",
    intensity => "Intensity",
    falloff => "Falloff",
    update_interval => "UpdateInterval",
    box_projection => "BoxProjection",
});

impl ReflectionProbeState {
    pub fn face_size(&self) -> u32 {
        let wanted = self.resolution.clamp(16, 1024) as u32;
        let below = 1u32 << (31 - wanted.leading_zeros());
        if wanted - below > below.saturating_mul(2) - wanted { below.saturating_mul(2).min(1024) } else { below }
    }
}

pub static REFLECTION_PROBE: ClassDescriptor = ClassDescriptor {
    name: "ReflectionProbe",
    superclass: Some(&BASE_INSTANCE),
    is_abstract: false,
    meta: ClassMeta::new("🪞").creatable("Lighting"),
    properties: &[
        cframe_property!(ReflectionProbeState, "CFrame", "Transform", cframe),
        PropertyDescriptor {
            name: "Position",
            kind: PropertyKind::Vector3,
            category: "Transform",
            read_only: false,
            serialized: false,
            get: |instance| Variant::Vector3(read(instance, |state: &ReflectionProbeState| state.cframe.position())),
            set: Some(|instance, value| {
                let position = value.vector3_value()?;
                write(instance, |state: &mut ReflectionProbeState| state.cframe = state.cframe.with_position(position))
            }),
        },
        vector3_property!(ReflectionProbeState, "Size", "Transform", size),
        bool_property!(ReflectionProbeState, "Enabled", "Probe", enabled),
        enum_property!(ReflectionProbeState, "Mode", "Probe", mode, ReflectionProbeMode, REFLECTION_PROBE_MODE),
        int_property!(ReflectionProbeState, "Resolution", "Probe", resolution, 16, 1024),
        number_property!(ReflectionProbeState, "Intensity", "Probe", intensity, 0.0, 10.0),
        number_property!(ReflectionProbeState, "Falloff", "Probe", falloff, 0.0, 1.0),
        number_property!(ReflectionProbeState, "UpdateInterval", "Probe", update_interval, 0.0, 600.0),
        bool_property!(ReflectionProbeState, "BoxProjection", "Probe", box_projection),
    ],
    new_state: || Box::new(ReflectionProbeState::default()),
};

state_handle!(FogVolume: Instance => FOG_VOLUME, FogVolumeState, creatable);
state_handle!(LightTexture: Instance => LIGHT_TEXTURE, LightTextureState, creatable);
state_handle!(LensFlare: Instance => LENS_FLARE, LensFlareState, creatable);
state_handle!(ReflectionProbe: Instance => REFLECTION_PROBE, ReflectionProbeState, creatable);

pub static LIGHT_EFFECT_CLASSES: [&ClassDescriptor; 4] = [&FOG_VOLUME, &LIGHT_TEXTURE, &LENS_FLARE, &REFLECTION_PROBE];

pub fn request_refresh(probe: &Instance) {
    probe.with_state_quiet(|state: &mut ReflectionProbeState| state.refreshes = state.refreshes.wrapping_add(1));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::instance::{ClassExt, ClassHandle, Part, PointLight, TimeOfDay};

    #[test]
    fn light_effects_attach_to_lights_and_the_sun() {
        let part = Part::new();
        let light = PointLight::new();
        light.set_parent(Some(part.instance())).unwrap();
        assert!(LIGHT_TEXTURE.accepts_parent(light.instance()));
        assert!(LENS_FLARE.accepts_parent(TimeOfDay::new().instance()));
        assert!(!LENS_FLARE.accepts_parent(part.instance()));
        let flare = LensFlare::new();
        flare.set_property("GhostCount", Variant::Number(40.0)).unwrap();
        assert_eq!(flare.read(|state| state.ghost_count), MAX_GHOSTS);
    }

    #[test]
    fn probe_resolution_snaps_to_powers_of_two() {
        let sizes = [(16, 16), (100, 128), (256, 256), (300, 256), (400, 512), (1024, 1024), (2000, 1024)];
        for (resolution, expected) in sizes {
            let state = ReflectionProbeState { resolution, ..ReflectionProbeState::default() };
            assert_eq!(state.face_size(), expected, "resolution {resolution}");
        }
        let probe = ReflectionProbe::new();
        let before = probe.read(|state| state.refreshes);
        request_refresh(probe.instance());
        assert_eq!(probe.read(|state| state.refreshes), before + 1);
    }

    #[test]
    fn fog_volumes_round_trip_their_properties() {
        let fog = FogVolume::new();
        fog.set_property("Density", Variant::Number(50.0)).unwrap();
        fog.set_property("Position", Variant::Vector3(Vector3::new(1.0, 2.0, 3.0))).unwrap();
        fog.read(|state| {
            assert_eq!(state.density, 10.0);
            assert_eq!(state.cframe.position(), Vector3::new(1.0, 2.0, 3.0));
        });
    }
}
