use super::class::ClassMeta;
use super::classes::BASE_INSTANCE;
use super::props::{
    asset_property, bool_property, color_sequence_property, enum_property, number_property, number_sequence_property, state_handle, tracked_fields, vector3_property,
};
use super::{ClassDescriptor, Instance};
use crate::datatypes::{CFrame, ColorSequence, NumberSequence, Vector3};
use crate::enums::{TEXTURE_MODE, TextureMode};

pub const MAX_LIFETIME: f32 = 20.0;
pub const MIN_LIFETIME: f32 = 0.01;

#[derive(Clone, Debug, PartialEq)]
pub struct TrailState {
    pub point0: Vector3,
    pub point1: Vector3,
    pub enabled: bool,
    pub lifetime: f32,
    pub min_length: f32,
    pub max_length: f32,
    pub color: ColorSequence,
    pub transparency: NumberSequence,
    pub width_scale: NumberSequence,
    pub face_camera: bool,
    pub light_emission: f32,
    pub light_influence: f32,
    pub brightness: f32,
    pub texture: String,
    pub texture_length: f32,
    pub texture_mode: TextureMode,
}

impl Default for TrailState {
    fn default() -> Self {
        Self {
            point0: Vector3::new(0.0, 0.5, 0.0),
            point1: Vector3::new(0.0, -0.5, 0.0),
            enabled: true,
            lifetime: 2.0,
            min_length: 0.1,
            max_length: 0.0,
            color: ColorSequence::default(),
            transparency: NumberSequence::constant(0.5),
            width_scale: NumberSequence::constant(1.0),
            face_camera: false,
            light_emission: 0.0,
            light_influence: 0.0,
            brightness: 1.0,
            texture: String::new(),
            texture_length: 1.0,
            texture_mode: TextureMode::Stretch,
        }
    }
}

tracked_fields!(TrailState {
    point0 => "Point0",
    point1 => "Point1",
    enabled => "Enabled",
    lifetime => "Lifetime",
    min_length => "MinLength",
    max_length => "MaxLength",
    color => "Color",
    transparency => "Transparency",
    width_scale => "WidthScale",
    face_camera => "FaceCamera",
    light_emission => "LightEmission",
    light_influence => "LightInfluence",
    brightness => "Brightness",
    texture => "Texture",
    texture_length => "TextureLength",
    texture_mode => "TextureMode",
});

pub static TRAIL: ClassDescriptor = ClassDescriptor {
    name: "Trail",
    superclass: Some(&BASE_INSTANCE),
    is_abstract: false,
    meta: ClassMeta::new("〰").creatable("Rendering").parents(&["BasePart", "Bone"]),
    properties: &[
        vector3_property!(TrailState, "Point0", "Points", point0),
        vector3_property!(TrailState, "Point1", "Points", point1),
        bool_property!(TrailState, "Enabled", "Emission", enabled),
        number_property!(TrailState, "Lifetime", "Emission", lifetime, MIN_LIFETIME, MAX_LIFETIME),
        number_property!(TrailState, "MinLength", "Emission", min_length, 0.0, 1.0e6),
        number_property!(TrailState, "MaxLength", "Emission", max_length, 0.0, 1.0e6),
        number_sequence_property!(TrailState, "WidthScale", "Emission", width_scale),
        color_sequence_property!(TrailState, "Color", "Appearance", color),
        number_sequence_property!(TrailState, "Transparency", "Appearance", transparency),
        bool_property!(TrailState, "FaceCamera", "Appearance", face_camera),
        number_property!(TrailState, "LightEmission", "Appearance", light_emission, 0.0, 1.0),
        number_property!(TrailState, "LightInfluence", "Appearance", light_influence, 0.0, 1.0),
        number_property!(TrailState, "Brightness", "Appearance", brightness, 0.0, 1000.0),
        asset_property!(TrailState, "Texture", "Appearance", texture, Image),
        number_property!(TrailState, "TextureLength", "Appearance", texture_length, 0.001, 1.0e6),
        enum_property!(TrailState, "TextureMode", "Appearance", texture_mode, TextureMode, TEXTURE_MODE),
    ],
    new_state: || Box::new(TrailState::default()),
};

state_handle!(Trail: Instance => TRAIL, TrailState, creatable);

pub static TRAIL_CLASSES: [&ClassDescriptor; 1] = [&TRAIL];

pub fn parent_frame(instance: &Instance) -> Option<CFrame> {
    let parent = instance.parent()?;
    if let Some(part) = parent.cast::<super::BasePart>() {
        return Some(part.cframe());
    }
    parent.cast::<super::Bone>().map(|bone| crate::animation::rig::bone_world(&bone))
}

pub fn world_points(instance: &Instance) -> Option<(Vector3, Vector3)> {
    let (point0, point1) = instance.with_state(|state: &TrailState| (state.point0, state.point1))?;
    let frame = parent_frame(instance)?;
    Some((frame * point0, frame * point1))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::datatypes::{Color3, NumberSequenceKeypoint};
    use crate::instance::{Bone, ClassHandle, Part, Variant};

    fn close(a: Vector3, b: Vector3) -> bool {
        (a - b).magnitude() < 1.0e-4
    }

    #[test]
    fn points_follow_a_moving_part() {
        let part = Part::new();
        let trail = Trail::new();
        trail.update(|state| {
            state.point0 = Vector3::new(1.0, 0.0, 0.0);
            state.point1 = Vector3::new(0.0, 2.0, 0.0);
        });
        assert_eq!(world_points(trail.instance()), None);
        trail.set_parent(Some(part.instance())).unwrap();
        part.update(|state| state.cframe = CFrame::from_position(10.0, 0.0, 0.0));
        let (a, b) = world_points(trail.instance()).unwrap();
        assert!(close(a, Vector3::new(11.0, 0.0, 0.0)) && close(b, Vector3::new(10.0, 2.0, 0.0)));
        part.update(|state| state.cframe = CFrame::from_position(10.0, 0.0, 0.0) * CFrame::from_euler_angles_xyz(0.0, 0.0, std::f32::consts::FRAC_PI_2));
        let (a, b) = world_points(trail.instance()).unwrap();
        assert!(close(a, Vector3::new(10.0, 1.0, 0.0)), "{a:?}");
        assert!(close(b, Vector3::new(8.0, 0.0, 0.0)), "{b:?}");
        let folder = Instance::new("Folder").unwrap();
        trail.set_parent(Some(&folder)).unwrap();
        assert_eq!(world_points(trail.instance()), None);
    }

    #[test]
    fn points_follow_a_posed_bone() {
        let part = Part::new();
        part.update(|state| state.cframe = CFrame::from_position(0.0, 5.0, 0.0));
        let bone = Bone::new();
        bone.update(|state| {
            state.cframe = CFrame::from_position(0.0, 1.0, 0.0);
            state.transform = CFrame::from_euler_angles_xyz(0.0, 0.0, std::f32::consts::FRAC_PI_2);
        });
        bone.set_parent(Some(part.instance())).unwrap();
        let trail = Trail::new();
        trail.update(|state| state.point0 = Vector3::new(2.0, 0.0, 0.0));
        trail.set_parent(Some(bone.instance())).unwrap();
        let (a, _) = world_points(trail.instance()).unwrap();
        assert!(close(a, Vector3::new(0.0, 8.0, 0.0)), "{a:?}");
    }

    fn configured() -> Trail {
        let trail = Trail::new();
        let instance = trail.instance();
        instance.set_property("Point0", Variant::Vector3(Vector3::new(0.0, 3.0, 0.0))).unwrap();
        instance.set_property("Lifetime", Variant::Number(0.75)).unwrap();
        instance.set_property("MaxLength", Variant::Number(12.0)).unwrap();
        instance.set_property("Color", Variant::ColorSequence(ColorSequence::between(Color3::new(1.0, 0.0, 0.0), Color3::new(0.0, 0.0, 1.0)))).unwrap();
        let fade = NumberSequence::from_keypoints(vec![
            NumberSequenceKeypoint { time: 0.0, value: 0.0, envelope: 0.0 },
            NumberSequenceKeypoint { time: 0.4, value: 0.2, envelope: 0.0 },
            NumberSequenceKeypoint { time: 1.0, value: 1.0, envelope: 0.0 },
        ])
        .unwrap();
        instance.set_property("Transparency", Variant::NumberSequence(fade)).unwrap();
        instance.set_property("WidthScale", Variant::NumberSequence(NumberSequence::between(1.0, 0.25))).unwrap();
        instance.set_property("FaceCamera", Variant::Bool(true)).unwrap();
        instance.set_property("LightEmission", Variant::Number(1.0)).unwrap();
        instance.set_property("Texture", Variant::String(String::from("textures/streak.png"))).unwrap();
        instance.set_property("TextureMode", Variant::String(String::from("Wrap"))).unwrap();
        instance.set_property("TextureLength", Variant::Number(4.0)).unwrap();
        trail
    }

    #[test]
    fn properties_clamp_and_coerce() {
        let trail = configured();
        let instance = trail.instance();
        instance.set_property("Lifetime", Variant::Number(500.0)).unwrap();
        instance.set_property("LightInfluence", Variant::Number(-2.0)).unwrap();
        trail.read(|state| {
            assert_eq!(state.lifetime, MAX_LIFETIME);
            assert_eq!(state.light_influence, 0.0);
            assert_eq!(state.texture_mode, TextureMode::Wrap);
        });
        instance.set_property("Color", Variant::Color3(Color3::new(0.0, 1.0, 0.0))).unwrap();
        trail.read(|state| assert_eq!(state.color, ColorSequence::constant(Color3::new(0.0, 1.0, 0.0))));
    }

    #[test]
    fn trails_round_trip_through_json_binary_ssmf_and_clone() {
        let part = Part::new();
        part.set_name("Blade").unwrap();
        let trail = configured();
        trail.set_name("Swing").unwrap();
        trail.set_parent(Some(part.instance())).unwrap();
        let expected = trail.read(|state| state.clone());
        let check = |root: &Instance| {
            let copy = root.find_first_child("Swing", false).expect("the trail survives");
            assert_eq!(copy.class_name(), "Trail");
            assert_eq!(copy.with_state(|state: &TrailState| state.clone()).unwrap(), expected);
        };
        let json = crate::project::encode_model(part.instance()).unwrap();
        check(&crate::project::load_model_bytes(&json).unwrap());
        let binary = crate::binary::encode(&crate::project::serialize_instance(part.instance()).unwrap());
        assert!(crate::binary::is_binary(&binary));
        check(&crate::project::load_model_bytes(&binary).unwrap());
        let collected = crate::ssmf::collect(&[part.instance().clone()], &|_| None, &|_| Some(vec![1, 2, 3]));
        assert!(collected.package.assets.contains_key("textures/streak.png"));
        let package = crate::ssmf::decode(&crate::ssmf::encode(&collected.package)).unwrap();
        check(&crate::ssmf::instantiate(&package).unwrap()[0]);
        let copy = part.instance().clone_instance().unwrap();
        check(&copy);
        assert_ne!(copy.find_first_child("Swing", false).unwrap().uuid(), trail.uuid());
    }

    #[test]
    fn clones_start_with_an_empty_path() {
        let part = Part::new();
        let trail = Trail::new();
        trail.set_parent(Some(part.instance())).unwrap();
        let state = trail.read(|state| state.clone());
        trail.instance().with_extra(|path: &mut crate::trail::TrailPath| {
            path.step(0.0, Some((bevy::math::Vec3::ZERO, bevy::math::Vec3::Y)), &state);
            path.step(0.1, Some((bevy::math::Vec3::X, bevy::math::Vec3::new(1.0, 1.0, 0.0))), &state);
        });
        let copy = part.instance().clone_instance().unwrap();
        let copied = copy.find_first_child_of_class("Trail").unwrap();
        assert!(copied.existing_extra(|path: &mut crate::trail::TrailPath| path.point_count()).is_none());
        crate::trail::clear(trail.instance());
        assert!(trail.instance().existing_extra(|path: &mut crate::trail::TrailPath| path.is_empty()).unwrap());
    }
}
