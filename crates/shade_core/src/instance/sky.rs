use super::ClassDescriptor;
use super::class::ClassMeta;
use super::classes::BASE_INSTANCE;
use super::lighting::SKYBOX_PARENTS;
use super::props::{asset_property, bool_property, color_property, enum_property, number_property, state_handle, tracked_fields};
use crate::datatypes::Color3;
use crate::enums::{CLOUD_QUALITY, CloudQuality};

pub const SKY_FACES: [&str; 6] = ["Right", "Left", "Top", "Bottom", "Front", "Back"];

#[derive(Clone, Debug, PartialEq)]
pub struct SkyImageState {
    pub enabled: bool,
    pub panorama: String,
    pub right: String,
    pub left: String,
    pub top: String,
    pub bottom: String,
    pub front: String,
    pub back: String,
    pub rotation: f32,
    pub tint: Color3,
    pub brightness: f32,
    pub use_for_lighting: bool,
    pub lighting_brightness: f32,
    pub show_sun: bool,
    pub show_moon: bool,
    pub show_stars: bool,
    pub apply_fog: bool,
}

impl Default for SkyImageState {
    fn default() -> Self {
        Self {
            enabled: true,
            panorama: String::new(),
            right: String::new(),
            left: String::new(),
            top: String::new(),
            bottom: String::new(),
            front: String::new(),
            back: String::new(),
            rotation: 0.0,
            tint: Color3::WHITE,
            brightness: 1.0,
            use_for_lighting: true,
            lighting_brightness: 1.0,
            show_sun: false,
            show_moon: false,
            show_stars: false,
            apply_fog: true,
        }
    }
}

tracked_fields!(SkyImageState {
    enabled => "Enabled",
    panorama => "Panorama",
    right => "Right",
    left => "Left",
    top => "Top",
    bottom => "Bottom",
    front => "Front",
    back => "Back",
    rotation => "Rotation",
    tint => "Tint",
    brightness => "Brightness",
    use_for_lighting => "UseForLighting",
    lighting_brightness => "LightingBrightness",
    show_sun => "ShowSun",
    show_moon => "ShowMoon",
    show_stars => "ShowStars",
    apply_fog => "ApplyFog",
});

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum SkySource {
    Panorama(String),
    Faces([String; 6]),
}

impl SkyImageState {
    pub fn faces(&self) -> [&str; 6] {
        [&self.right, &self.left, &self.top, &self.bottom, &self.front, &self.back]
    }

    pub fn source(&self) -> Option<SkySource> {
        let panorama = self.panorama.trim();
        if !panorama.is_empty() {
            return Some(SkySource::Panorama(panorama.to_string()));
        }
        let faces = self.faces().map(|face| face.trim().to_string());
        faces.iter().any(|face| !face.is_empty()).then_some(SkySource::Faces(faces))
    }
}

pub static SKY_IMAGE: ClassDescriptor = ClassDescriptor {
    name: "SkyImage",
    superclass: Some(&BASE_INSTANCE),
    is_abstract: false,
    meta: ClassMeta::new("🖼").creatable("Lighting").parents(SKYBOX_PARENTS),
    properties: &[
        bool_property!(SkyImageState, "Enabled", "Sky", enabled),
        asset_property!(SkyImageState, "Panorama", "Image", panorama, Image),
        number_property!(SkyImageState, "Rotation", "Image", rotation, 0.0, 360.0),
        color_property!(SkyImageState, "Tint", "Image", tint),
        number_property!(SkyImageState, "Brightness", "Image", brightness, 0.0, 10.0),
        asset_property!(SkyImageState, "Right", "Faces", right, Image),
        asset_property!(SkyImageState, "Left", "Faces", left, Image),
        asset_property!(SkyImageState, "Top", "Faces", top, Image),
        asset_property!(SkyImageState, "Bottom", "Faces", bottom, Image),
        asset_property!(SkyImageState, "Front", "Faces", front, Image),
        asset_property!(SkyImageState, "Back", "Faces", back, Image),
        bool_property!(SkyImageState, "UseForLighting", "Lighting", use_for_lighting),
        number_property!(SkyImageState, "LightingBrightness", "Lighting", lighting_brightness, 0.0, 10.0),
        bool_property!(SkyImageState, "ShowSun", "Overlay", show_sun),
        bool_property!(SkyImageState, "ShowMoon", "Overlay", show_moon),
        bool_property!(SkyImageState, "ShowStars", "Overlay", show_stars),
        bool_property!(SkyImageState, "ApplyFog", "Overlay", apply_fog),
    ],
    new_state: || Box::new(SkyImageState::default()),
};

#[derive(Clone, Debug, PartialEq)]
pub struct VolumetricCloudsState {
    pub enabled: bool,
    pub cover: f32,
    pub density: f32,
    pub altitude: f32,
    pub thickness: f32,
    pub scale: f32,
    pub detail: f32,
    pub color: Color3,
    pub absorption: f32,
    pub cast_shadows: bool,
    pub speed: f32,
    pub wind_angle: f32,
    pub distance: f32,
    pub quality: CloudQuality,
}

impl Default for VolumetricCloudsState {
    fn default() -> Self {
        Self {
            enabled: true,
            cover: 0.5,
            density: 0.5,
            altitude: 600.0,
            thickness: 500.0,
            scale: 1.0,
            detail: 0.6,
            color: Color3::WHITE,
            absorption: 0.3,
            cast_shadows: true,
            speed: 10.0,
            wind_angle: 30.0,
            distance: 20_000.0,
            quality: CloudQuality::Medium,
        }
    }
}

tracked_fields!(VolumetricCloudsState {
    enabled => "Enabled",
    cover => "Cover",
    density => "Density",
    altitude => "Altitude",
    thickness => "Thickness",
    scale => "Scale",
    detail => "Detail",
    color => "Color",
    absorption => "Absorption",
    cast_shadows => "CastShadows",
    speed => "Speed",
    wind_angle => "WindAngle",
    distance => "Distance",
    quality => "Quality",
});

pub static VOLUMETRIC_CLOUDS: ClassDescriptor = ClassDescriptor {
    name: "VolumetricClouds",
    superclass: Some(&BASE_INSTANCE),
    is_abstract: false,
    meta: ClassMeta::new("☁").creatable("Lighting").parents(SKYBOX_PARENTS),
    properties: &[
        bool_property!(VolumetricCloudsState, "Enabled", "Clouds", enabled),
        number_property!(VolumetricCloudsState, "Cover", "Clouds", cover, 0.0, 1.0),
        number_property!(VolumetricCloudsState, "Density", "Clouds", density, 0.0, 1.0),
        enum_property!(VolumetricCloudsState, "Quality", "Clouds", quality, CloudQuality, CLOUD_QUALITY),
        number_property!(VolumetricCloudsState, "Distance", "Clouds", distance, 500.0, 100_000.0),
        number_property!(VolumetricCloudsState, "Altitude", "Shape", altitude, -10_000.0, 50_000.0),
        number_property!(VolumetricCloudsState, "Thickness", "Shape", thickness, 10.0, 10_000.0),
        number_property!(VolumetricCloudsState, "Scale", "Shape", scale, 0.05, 20.0),
        number_property!(VolumetricCloudsState, "Detail", "Shape", detail, 0.0, 1.0),
        color_property!(VolumetricCloudsState, "Color", "Lighting", color),
        number_property!(VolumetricCloudsState, "Absorption", "Lighting", absorption, 0.0, 1.0),
        bool_property!(VolumetricCloudsState, "CastShadows", "Lighting", cast_shadows),
        number_property!(VolumetricCloudsState, "Speed", "Wind", speed, 0.0, 1000.0),
        number_property!(VolumetricCloudsState, "WindAngle", "Wind", wind_angle, 0.0, 360.0),
    ],
    new_state: || Box::new(VolumetricCloudsState::default()),
};

state_handle!(SkyImage: super::Instance => SKY_IMAGE, SkyImageState, creatable);
state_handle!(VolumetricClouds: super::Instance => VOLUMETRIC_CLOUDS, VolumetricCloudsState, creatable);

pub static SKY_CLASSES: [&ClassDescriptor; 2] = [&SKY_IMAGE, &VOLUMETRIC_CLOUDS];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::instance::{ClassExt, ClassHandle, Instance, Variant};

    #[test]
    fn sky_classes_live_in_the_skybox_and_pick_a_source() {
        let skybox = Instance::new("Skybox").unwrap();
        let folder = Instance::new("Folder").unwrap();
        for class in SKY_CLASSES {
            assert!(class.accepts_parent(&skybox));
            assert!(!class.accepts_parent(&folder));
        }

        let sky = SkyImage::new();
        assert_eq!(sky.read(SkyImageState::source), None);
        sky.set_property("Top", Variant::String("sky\\up.png".into())).unwrap();
        assert_eq!(
            sky.read(SkyImageState::source),
            Some(SkySource::Faces(["", "", "sky/up.png", "", "", ""].map(String::from)))
        );
        sky.set_property("Panorama", Variant::String(" hdri/field.hdr ".into())).unwrap();
        assert_eq!(sky.read(SkyImageState::source), Some(SkySource::Panorama("hdri/field.hdr".into())));
        sky.set_property("Rotation", Variant::Number(400.0)).unwrap();
        assert_eq!(sky.read(|state| state.rotation), 360.0);
    }

    #[test]
    fn volumetric_clouds_quality_round_trips() {
        let clouds = VolumetricClouds::new();
        assert_eq!(clouds.read(|state| state.quality), CloudQuality::Medium);
        clouds.set_property("Quality", Variant::String("High".into())).unwrap();
        assert_eq!(clouds.read(|state| state.quality), CloudQuality::High);
        clouds.set_property("Thickness", Variant::Number(1.0)).unwrap();
        assert_eq!(clouds.read(|state| state.thickness), 10.0);
        assert!(VolumetricClouds::cast(clouds.instance()).is_some());
    }
}
