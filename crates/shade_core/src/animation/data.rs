use std::collections::BTreeMap;

use bevy::math::{EulerRot, Mat4, Quat, Vec3};
use serde::{Deserialize, Serialize};

pub const ANIMATION_EXTENSION: &str = "shadanim";
pub const ANIMATION_FORMAT: u32 = 1;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum EasingStyle {
    Linear,
    Constant,
    Sine,
    Quad,
    #[default]
    Cubic,
    Quart,
    Quint,
    Expo,
    Circ,
    Back,
    Elastic,
    Bounce,
    Bezier,
}

impl EasingStyle {
    pub const ALL: [EasingStyle; 13] = [
        EasingStyle::Linear,
        EasingStyle::Constant,
        EasingStyle::Sine,
        EasingStyle::Quad,
        EasingStyle::Cubic,
        EasingStyle::Quart,
        EasingStyle::Quint,
        EasingStyle::Expo,
        EasingStyle::Circ,
        EasingStyle::Back,
        EasingStyle::Elastic,
        EasingStyle::Bounce,
        EasingStyle::Bezier,
    ];

    pub fn name(self) -> &'static str {
        match self {
            EasingStyle::Linear => "Linear",
            EasingStyle::Constant => "Constant",
            EasingStyle::Sine => "Sine",
            EasingStyle::Quad => "Quad",
            EasingStyle::Cubic => "Cubic",
            EasingStyle::Quart => "Quart",
            EasingStyle::Quint => "Quint",
            EasingStyle::Expo => "Expo",
            EasingStyle::Circ => "Circ",
            EasingStyle::Back => "Back",
            EasingStyle::Elastic => "Elastic",
            EasingStyle::Bounce => "Bounce",
            EasingStyle::Bezier => "Bezier",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum EasingDirection {
    In,
    Out,
    #[default]
    InOut,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Easing {
    #[serde(default)]
    pub style: EasingStyle,
    #[serde(default)]
    pub direction: EasingDirection,
    #[serde(default = "default_overshoot")]
    pub overshoot: f32,
    #[serde(default = "default_handle_out")]
    pub handle_out: [f32; 2],
    #[serde(default = "default_handle_in")]
    pub handle_in: [f32; 2],
}

fn default_overshoot() -> f32 {
    1.70158
}

fn default_handle_out() -> [f32; 2] {
    [0.33, 0.0]
}

fn default_handle_in() -> [f32; 2] {
    [0.67, 1.0]
}

impl Default for Easing {
    fn default() -> Self {
        Self {
            style: EasingStyle::default(),
            direction: EasingDirection::default(),
            overshoot: default_overshoot(),
            handle_out: default_handle_out(),
            handle_in: default_handle_in(),
        }
    }
}

fn bounce_out(t: f32) -> f32 {
    let (n, d) = (7.5625, 2.75);
    if t < 1.0 / d {
        n * t * t
    } else if t < 2.0 / d {
        let t = t - 1.5 / d;
        n * t * t + 0.75
    } else if t < 2.5 / d {
        let t = t - 2.25 / d;
        n * t * t + 0.9375
    } else {
        let t = t - 2.625 / d;
        n * t * t + 0.984375
    }
}

fn ease_in(style: EasingStyle, t: f32, overshoot: f32) -> f32 {
    use std::f32::consts::PI;
    match style {
        EasingStyle::Linear | EasingStyle::Bezier => t,
        EasingStyle::Constant => 0.0,
        EasingStyle::Sine => 1.0 - (t * PI / 2.0).cos(),
        EasingStyle::Quad => t * t,
        EasingStyle::Cubic => t * t * t,
        EasingStyle::Quart => t.powi(4),
        EasingStyle::Quint => t.powi(5),
        EasingStyle::Expo => {
            if t <= 0.0 {
                0.0
            } else {
                2f32.powf(10.0 * t - 10.0)
            }
        }
        EasingStyle::Circ => 1.0 - (1.0 - t * t).max(0.0).sqrt(),
        EasingStyle::Back => (overshoot + 1.0) * t * t * t - overshoot * t * t,
        EasingStyle::Elastic => {
            if t <= 0.0 || t >= 1.0 {
                t
            } else {
                let period = 0.3 / (overshoot / 1.70158).max(0.1);
                -(2f32.powf(10.0 * t - 10.0)) * ((t * 10.0 - 10.75) * (2.0 * PI) / (period * 10.0)).sin()
            }
        }
        EasingStyle::Bounce => 1.0 - bounce_out(1.0 - t),
    }
}

fn cubic_bezier(x1: f32, y1: f32, x2: f32, y2: f32, x: f32) -> f32 {
    let sample = |a: f32, b: f32, t: f32| {
        let u = 1.0 - t;
        3.0 * u * u * t * a + 3.0 * u * t * t * b + t * t * t
    };
    let (mut low, mut high) = (0.0f32, 1.0f32);
    let mut t = x;
    for _ in 0..24 {
        let estimate = sample(x1, x2, t);
        if (estimate - x).abs() < 1e-5 {
            break;
        }
        if estimate < x {
            low = t;
        } else {
            high = t;
        }
        t = (low + high) * 0.5;
    }
    sample(y1, y2, t)
}

impl Easing {
    pub fn apply(&self, t: f32) -> f32 {
        let t = t.clamp(0.0, 1.0);
        if self.style == EasingStyle::Bezier {
            return cubic_bezier(self.handle_out[0].clamp(0.0, 1.0), self.handle_out[1], self.handle_in[0].clamp(0.0, 1.0), self.handle_in[1], t);
        }
        if self.style == EasingStyle::Constant {
            return if t >= 1.0 { 1.0 } else { 0.0 };
        }
        match self.direction {
            EasingDirection::In => ease_in(self.style, t, self.overshoot),
            EasingDirection::Out => 1.0 - ease_in(self.style, 1.0 - t, self.overshoot),
            EasingDirection::InOut => {
                if t < 0.5 {
                    ease_in(self.style, t * 2.0, self.overshoot) * 0.5
                } else {
                    1.0 - ease_in(self.style, (1.0 - t) * 2.0, self.overshoot) * 0.5
                }
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub position: Vec3,
    pub rotation: Quat,
    pub scale: Vec3,
}

impl Default for Pose {
    fn default() -> Self {
        Self { position: Vec3::ZERO, rotation: Quat::IDENTITY, scale: Vec3::ONE }
    }
}

impl Pose {
    pub fn lerp(&self, other: &Pose, alpha: f32) -> Pose {
        Pose {
            position: self.position.lerp(other.position, alpha),
            rotation: self.rotation.slerp(other.rotation, alpha),
            scale: self.scale.lerp(other.scale, alpha),
        }
    }

    pub fn blend_over(&self, base: &Pose, weight: f32) -> Pose {
        base.lerp(self, weight.clamp(0.0, 1.0))
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Key {
    pub time: f32,
    #[serde(default)]
    pub position: [f32; 3],
    #[serde(default)]
    pub rotation: [f32; 3],
    #[serde(default = "unit_scale")]
    pub scale: [f32; 3],
    #[serde(default)]
    pub easing: Easing,
}

fn unit_scale() -> [f32; 3] {
    [1.0, 1.0, 1.0]
}

impl Key {
    pub fn new(time: f32, pose: &Pose) -> Self {
        let (x, y, z) = pose.rotation.to_euler(EulerRot::XYZ);
        Self {
            time,
            position: pose.position.to_array(),
            rotation: [x.to_degrees(), y.to_degrees(), z.to_degrees()],
            scale: pose.scale.to_array(),
            easing: Easing::default(),
        }
    }

    pub fn pose(&self) -> Pose {
        let [x, y, z] = self.rotation;
        Pose {
            position: Vec3::from_array(self.position),
            rotation: Quat::from_euler(EulerRot::XYZ, x.to_radians(), y.to_radians(), z.to_radians()),
            scale: Vec3::from_array(self.scale),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum TrackSpace {
    #[default]
    Rest,
    Model,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Track {
    pub target: String,
    #[serde(default)]
    pub space: TrackSpace,
    pub keys: Vec<Key>,
}

impl Track {
    pub fn sample(&self, time: f32) -> Option<Pose> {
        let first = self.keys.first()?;
        if time <= first.time || self.keys.len() == 1 {
            return Some(first.pose());
        }
        let last = self.keys.last()?;
        if time >= last.time {
            return Some(last.pose());
        }
        let index = self.keys.partition_point(|key| key.time <= time).max(1);
        let (from, to) = (&self.keys[index - 1], &self.keys[index]);
        let span = (to.time - from.time).max(1e-6);
        let alpha = from.easing.apply((time - from.time) / span);
        Some(from.pose().lerp(&to.pose(), alpha))
    }

    pub fn sort(&mut self) {
        self.keys.sort_by(|a, b| a.time.total_cmp(&b.time));
    }
}

pub const MAX_SKIN_JOINTS: usize = 256;

#[derive(Clone, Debug, PartialEq)]
pub struct SkinClip {
    pub target: String,
    pub joints: usize,
    pub times: Vec<f32>,
    pub poses: Vec<Pose>,
    pub rest: Vec<Pose>,
    pub inverse_bindposes: std::sync::Arc<[Mat4]>,
}

fn decompose(matrix: Mat4) -> Pose {
    let (scale, rotation, position) = matrix.to_scale_rotation_translation();
    Pose { position, rotation: rotation.normalize(), scale }
}

impl SkinClip {
    pub fn blend(&self, time: f32, weight: f32, joints: &mut [Pose]) {
        let frames = self.times.len();
        if frames == 0 || joints.len() != self.joints || self.poses.len() != frames * self.joints {
            return;
        }
        let index = self.times.partition_point(|at| *at <= time);
        let (from, to, alpha) = if index == 0 {
            (0, 0, 0.0)
        } else if index >= frames {
            (frames - 1, frames - 1, 0.0)
        } else {
            let span = (self.times[index] - self.times[index - 1]).max(1e-6);
            (index - 1, index, ((time - self.times[index - 1]) / span).clamp(0.0, 1.0))
        };
        let (first, second) = (&self.poses[from * self.joints..(from + 1) * self.joints], &self.poses[to * self.joints..(to + 1) * self.joints]);
        for ((joint, a), b) in joints.iter_mut().zip(first).zip(second) {
            *joint = a.lerp(b, alpha).blend_over(joint, weight);
        }
    }

    pub fn joint_matrix(pose: &Pose, inverse_bindpose: &Mat4) -> Mat4 {
        Mat4::from_scale_rotation_translation(pose.scale, pose.rotation, pose.position) * *inverse_bindpose
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum EventValue {
    Number(f64),
    Flag(bool),
    Text(String),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AnimationEvent {
    pub time: f32,
    pub name: String,
    #[serde(default)]
    pub values: BTreeMap<String, EventValue>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum AnimationPriority {
    Idle,
    #[default]
    Movement,
    Action,
    Action2,
    Action3,
    Action4,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AnimationData {
    pub format: u32,
    #[serde(default)]
    pub name: String,
    pub length: f32,
    #[serde(default)]
    pub looped: bool,
    #[serde(default)]
    pub priority: AnimationPriority,
    #[serde(default)]
    pub tracks: Vec<Track>,
    #[serde(default)]
    pub events: Vec<AnimationEvent>,
    #[serde(skip)]
    pub skins: Vec<SkinClip>,
}

impl Default for AnimationData {
    fn default() -> Self {
        Self {
            format: ANIMATION_FORMAT,
            name: String::new(),
            length: 1.0,
            looped: false,
            priority: AnimationPriority::default(),
            tracks: Vec::new(),
            events: Vec::new(),
            skins: Vec::new(),
        }
    }
}

impl AnimationData {
    pub fn parse(bytes: &[u8]) -> Result<Self, String> {
        let data: Self = serde_json::from_slice(bytes).map_err(|error| format!("Invalid animation: {error}"))?;
        if data.format > ANIMATION_FORMAT {
            return Err(format!("Animation format {} is newer than this engine supports", data.format));
        }
        Ok(data.normalized())
    }

    pub fn normalized(mut self) -> Self {
        for track in &mut self.tracks {
            track.sort();
        }
        self.events.sort_by(|a, b| a.time.total_cmp(&b.time));
        let last_key = self.tracks.iter().filter_map(|track| track.keys.last().map(|key| key.time)).fold(0.0f32, f32::max);
        self.length = self.length.max(last_key).max(0.001);
        self
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_default()
    }

    pub fn track(&self, target: &str) -> Option<&Track> {
        self.tracks.iter().find(|track| track.target == target)
    }

    pub fn track_mut(&mut self, target: &str) -> &mut Track {
        if let Some(index) = self.tracks.iter().position(|track| track.target == target) {
            return &mut self.tracks[index];
        }
        self.tracks.push(Track { target: target.to_string(), space: TrackSpace::Rest, keys: Vec::new() });
        self.tracks.last_mut().expect("track was just pushed")
    }

    pub fn events_between(&self, from: f32, to: f32) -> impl Iterator<Item = &AnimationEvent> {
        self.events.iter().filter(move |event| event.time > from && event.time <= to)
    }

    pub fn from_clip(clip: &crate::mesh::AnimationClip, model: &crate::mesh::ModelData) -> Self {
        let mut data = AnimationData { name: clip.name.clone(), length: clip.duration, looped: true, ..AnimationData::default() };
        let node_index = |name: &str| model.nodes.iter().position(|node| node.name == name);
        let node_tracks: Vec<Option<&crate::mesh::NodeTrack>> = model.nodes.iter().map(|node| clip.tracks.iter().find(|track| track.node == node.name)).collect();
        let mut animated: Vec<bool> = Vec::with_capacity(model.nodes.len());
        for (index, node) in model.nodes.iter().enumerate() {
            let moves = node_tracks[index].is_some() || node.parent.filter(|parent| *parent < index).is_some_and(|parent| animated[parent]);
            animated.push(moves);
        }
        let world_at = |frame: usize| -> Vec<bevy::math::Mat4> {
            let mut world: Vec<bevy::math::Mat4> = Vec::with_capacity(model.nodes.len());
            for (index, node) in model.nodes.iter().enumerate() {
                let local = node_tracks[index]
                    .and_then(|track| track.keys.get(frame.min(track.keys.len().saturating_sub(1))))
                    .map(|key| bevy::math::Mat4::from_scale_rotation_translation(key.scale, key.rotation, key.translation))
                    .unwrap_or_else(|| bevy::math::Mat4::from_scale_rotation_translation(node.scale, node.rotation, node.translation));
                let parent = node.parent.filter(|parent| *parent < index).map(|parent| world[parent]).unwrap_or(bevy::math::Mat4::IDENTITY);
                world.push(parent * local);
            }
            world
        };
        let frames = clip.tracks.iter().map(|track| track.keys.len()).max().unwrap_or(0);
        let times: Vec<f32> = clip.tracks.iter().find(|track| track.keys.len() == frames).map(|track| track.keys.iter().map(|key| key.time).collect()).unwrap_or_default();
        let samples: Vec<Vec<bevy::math::Mat4>> = (0..frames).map(world_at).collect();
        let origin = model.root_position();
        let from_root = bevy::math::Mat4::from_translation(-origin);
        for mesh in &model.meshes {
            if let Some(skin) = mesh.data.skin.as_ref().filter(|skin| skin.bones.iter().any(|bone| animated.get(*bone).copied().unwrap_or(false))).and_then(|skin| skin_clip(mesh, skin, &samples, &times)) {
                data.skins.push(skin);
                continue;
            }
            let Some(index) = node_index(&model.nodes[mesh.node].name) else {
                continue;
            };
            let inverse_rest = model.nodes[index].world.inverse();
            let center = mesh.transform.w_axis.truncate();
            let offset = center - origin;
            let to_part = bevy::math::Mat4::from_translation(center);
            let keys: Vec<Key> = samples
                .iter()
                .zip(&times)
                .map(|(world, time)| {
                    let placed = from_root * world[index] * inverse_rest * to_part;
                    let (scale, rotation, translation) = placed.to_scale_rotation_translation();
                    Key::new(*time, &Pose { position: translation - rotation * offset, rotation, scale })
                })
                .map(|mut key| {
                    key.easing.style = EasingStyle::Linear;
                    key
                })
                .collect();
            if keys.windows(2).any(|pair| pair[0].position != pair[1].position || pair[0].rotation != pair[1].rotation || pair[0].scale != pair[1].scale) {
                data.tracks.push(Track { target: mesh.name.clone(), space: TrackSpace::Model, keys });
            }
        }
        data.normalized()
    }
}

fn skin_clip(mesh: &crate::mesh::ModelMesh, skin: &crate::mesh::SkinData, samples: &[Vec<Mat4>], times: &[f32]) -> Option<SkinClip> {
    let joints = skin.bones.len();
    let valid = joints > 0 && joints <= MAX_SKIN_JOINTS && skin.inverse_bind.len() == joints && times.len() == samples.len();
    if !valid || samples.is_empty() || samples.iter().any(|world| skin.bones.iter().any(|bone| *bone >= world.len())) {
        return None;
    }
    let center = mesh.transform.w_axis.truncate();
    let to_center = Mat4::from_translation(-center);
    let to_mesh = to_center * skin.bind.inverse();
    let poses = samples.iter().flat_map(|world| skin.bones.iter().map(move |bone| decompose(to_mesh * world[*bone]))).collect();
    let rest = skin.inverse_bind.iter().map(|bind| decompose(to_center * bind.inverse())).collect();
    let inverse_bindposes: Vec<Mat4> = skin.inverse_bind.iter().map(|bind| *bind * Mat4::from_translation(center)).collect();
    Some(SkinClip { target: mesh.name.clone(), joints, times: times.to_vec(), poses, rest, inverse_bindposes: inverse_bindposes.into() })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    #[test]
    fn easing_curves_and_track_sampling() {
        for style in EasingStyle::ALL {
            let easing = Easing { style, ..Easing::default() };
            if style != EasingStyle::Constant {
                assert!(easing.apply(0.0).abs() < 1e-4, "{style:?} starts at 0");
            }
            assert!((easing.apply(1.0) - 1.0).abs() < 1e-3, "{style:?} ends at 1");
        }
        let back = Easing { style: EasingStyle::Back, direction: EasingDirection::Out, ..Easing::default() };
        assert!((0..100).any(|step| back.apply(step as f32 / 100.0) > 1.0), "Back overshoots");
        let bezier = Easing { style: EasingStyle::Bezier, handle_out: [0.0, 1.0], handle_in: [1.0, 1.0], ..Easing::default() };
        assert!(bezier.apply(0.3) > 0.5);

        let mut data = AnimationData::default();
        let track = data.track_mut("Arm");
        track.keys.push(Key::new(0.0, &Pose::default()));
        let mut moved = Key::new(1.0, &Pose { position: Vec3::new(0.0, 2.0, 0.0), ..Pose::default() });
        moved.easing.style = EasingStyle::Linear;
        track.keys.push(moved);
        track.keys[0].easing.style = EasingStyle::Linear;
        let data = AnimationData::parse(data.to_json().as_bytes()).unwrap();
        let pose = data.track("Arm").unwrap().sample(0.5).unwrap();
        assert!((pose.position.y - 1.0).abs() < 1e-4);
        assert_eq!(data.length, 1.0);
    }

    fn test_mesh(size: Vec3) -> std::sync::Arc<crate::mesh::MeshData> {
        std::sync::Arc::new(crate::mesh::MeshData {
            positions: vec![[0.0; 3]; 3],
            normals: vec![[0.0, 1.0, 0.0]; 3],
            uvs: vec![[0.0; 2]; 3],
            indices: vec![0, 1, 2],
            size,
            color: [1.0; 3],
            texture: None,
            skin: None,
            colors: None,
        })
    }

    fn compose(nodes: &[crate::mesh::ModelNode], locals: &[bevy::math::Mat4]) -> Vec<bevy::math::Mat4> {
        let mut world: Vec<bevy::math::Mat4> = Vec::new();
        for (index, node) in nodes.iter().enumerate() {
            let parent = node.parent.map(|parent| world[parent]).unwrap_or(bevy::math::Mat4::IDENTITY);
            world.push(parent * locals[index]);
        }
        world
    }

    #[test]
    fn fbx_clips_pose_parts_like_the_file() {
        use crate::datatypes::{CFrame, Vector3};
        use crate::instance::{BasePart, ClassHandle};
        use crate::mesh::{AnimationClip, Keyframe, ModelData, ModelMesh, ModelNode, NodeTrack};
        use bevy::math::Mat4;

        let node = |name: &str, parent: Option<usize>, translation: Vec3| ModelNode {
            name: name.to_string(),
            parent,
            translation,
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
            world: Mat4::IDENTITY,
            is_bone: false,
        };
        let mut nodes = vec![node("Frame", None, Vec3::new(-2.0, 0.0, 1.0)), node("Door", None, Vec3::new(6.0, 0.5, -3.0)), node("Knob", Some(1), Vec3::new(2.5, 1.5, 0.2))];
        let rest_locals: Vec<Mat4> = nodes.iter().map(|node| Mat4::from_scale_rotation_translation(node.scale, node.rotation, node.translation)).collect();
        let rest_world = compose(&nodes, &rest_locals);
        for (node, world) in nodes.iter_mut().zip(&rest_world) {
            node.world = *world;
        }
        let meshes = vec![
            ModelMesh { name: String::from("Frame"), node: 0, data: test_mesh(Vec3::new(1.0, 3.0, 1.0)), transform: Mat4::from_translation(Vec3::new(-2.0, 1.5, 1.0)) },
            ModelMesh { name: String::from("Door"), node: 1, data: test_mesh(Vec3::new(3.0, 3.0, 0.2)), transform: Mat4::from_translation(Vec3::new(7.5, 2.0, -3.0)) },
            ModelMesh { name: String::from("Knob"), node: 2, data: test_mesh(Vec3::new(0.2, 0.2, 0.2)), transform: Mat4::from_translation(Vec3::new(8.5, 2.0, -2.7)) },
        ];
        let frames = 5;
        let key = |frame: usize, translation: Vec3, rotation: Quat, scale: Vec3| Keyframe { time: frame as f32 * 0.25, translation, rotation, scale };
        let door: Vec<Keyframe> = (0..frames).map(|frame| key(frame, nodes[1].translation, Quat::from_rotation_y(-(frame as f32) * 0.45), Vec3::ONE)).collect();
        let knob: Vec<Keyframe> = (0..frames)
            .map(|frame| key(frame, nodes[2].translation, Quat::from_rotation_x(frame as f32 * 0.3), Vec3::splat(1.0 + frame as f32 * 0.1)))
            .collect();
        let clip = AnimationClip {
            name: String::from("Open"),
            duration: 1.0,
            tracks: vec![NodeTrack { node: String::from("Door"), keys: door.clone() }, NodeTrack { node: String::from("Knob"), keys: knob.clone() }],
        };
        let model = std::sync::Arc::new(ModelData { nodes: nodes.clone(), meshes, animations: vec![clip] });
        let rig = crate::mesh::import::build_model("models/Door.fbx", "Door", &model);
        let root = rig.primary_part().expect("the rig has a root part");
        let origin = root.cframe().position;
        assert!(origin.distance(Vec3::ZERO) > 1.0 && origin.distance(nodes[1].translation) > 1.0, "the pivot is away from the root part and the file origin");

        let data = AnimationData::from_clip(&model.animations[0], &model);
        let targets: Vec<&str> = data.tracks.iter().map(|track| track.target.as_str()).collect();
        assert_eq!(targets, ["Door", "Knob"]);
        let placement = CFrame::from_quaternion(Vector3::new(10.0, -3.0, 4.0), Quat::from_rotation_y(0.7) * Quat::from_rotation_x(0.2));
        for track in &data.tracks {
            let mesh = model.mesh(&track.target).unwrap();
            let part = rig.instance().find_first_child(&track.target, false).and_then(|part| part.cast::<BasePart>()).unwrap();
            let rest = crate::animation::Rest::capture(&root.cframe(), &part);
            for frame in 0..frames {
                let locals: Vec<Mat4> = rest_locals
                    .iter()
                    .enumerate()
                    .map(|(index, local)| match index {
                        1 => Mat4::from_scale_rotation_translation(door[frame].scale, door[frame].rotation, door[frame].translation),
                        2 => Mat4::from_scale_rotation_translation(knob[frame].scale, knob[frame].rotation, knob[frame].translation),
                        _ => *local,
                    })
                    .collect();
                let world = compose(&nodes, &locals);
                let expected = world[mesh.node] * rest_world[mesh.node].inverse() * mesh.transform;
                let (expected_scale, expected_rotation, expected_position) = expected.to_scale_rotation_translation();
                let pose = track.sample(frame as f32 * 0.25).unwrap();
                let posed = rest.posed(root.cframe(), track.space, crate::animation::pose_cframe(&pose));
                assert!(posed.position.distance(expected_position) < 1e-3, "{} frame {frame}: {} != {}", track.target, posed.position, expected_position);
                let rotation = Quat::from_mat3(&posed.rotation);
                assert!(rotation.angle_between(expected_rotation) < 1e-3, "{} frame {frame} rotation", track.target);
                let size = rest.size.to_vec3() * pose.scale;
                assert!(size.distance(mesh.data.size * expected_scale) < 1e-3, "{} frame {frame} size", track.target);
                let moved = rest.posed(placement * root.cframe(), track.space, crate::animation::pose_cframe(&pose));
                let expected_moved = placement * CFrame::from_parts(expected_position, bevy::math::Mat3::from_quat(expected_rotation));
                assert!(moved.position.distance(expected_moved.position) < 1e-3, "{} frame {frame} after moving the model", track.target);
            }
        }
    }

    pub(crate) fn skinned_arm() -> std::sync::Arc<crate::mesh::ModelData> {
        use crate::mesh::{AnimationClip, Keyframe, MeshData, ModelData, ModelMesh, ModelNode, NodeTrack, SkinData};
        let node = |name: &str, parent: Option<usize>, translation: Vec3, world: Mat4| ModelNode {
            name: name.to_string(),
            parent,
            translation,
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
            world,
            is_bone: true,
        };
        let nodes = vec![
            node("Shoulder", None, Vec3::ZERO, Mat4::IDENTITY),
            node("Elbow", Some(0), Vec3::Y, Mat4::from_translation(Vec3::Y)),
            ModelNode { is_bone: false, ..node("Sleeve", None, Vec3::ZERO, Mat4::IDENTITY) },
        ];
        let lift = Vec3::new(0.0, 5.0, 0.0);
        let center = Vec3::new(0.0, 1.25, 0.0) - lift;
        let positions = [[0.0, 0.5, 0.0], [0.5, 1.0, 0.0], [0.0, 2.0, 0.0]].map(|point| (Vec3::from_array(point) - lift - center).to_array()).to_vec();
        let skin = SkinData {
            joints: vec![[0, 0, 0, 0], [0, 1, 0, 0], [1, 0, 0, 0]],
            weights: vec![[1.0, 0.0, 0.0, 0.0], [0.5, 0.5, 0.0, 0.0], [1.0, 0.0, 0.0, 0.0]],
            bones: vec![0, 1],
            inverse_bind: vec![Mat4::from_translation(lift), Mat4::from_translation(-Vec3::Y) * Mat4::from_translation(lift)],
            bind: Mat4::from_translation(lift),
        };
        let data = MeshData {
            positions,
            normals: vec![[0.0, 0.0, 1.0]; 3],
            uvs: vec![[0.0; 2]; 3],
            indices: vec![0, 1, 2],
            size: Vec3::new(0.5, 1.5, 0.001),
            color: [1.0; 3],
            texture: None,
            skin: Some(skin),
            colors: None,
        };
        let bend = |frame: usize| Keyframe { time: frame as f32 * 0.5, translation: Vec3::Y, rotation: Quat::from_rotation_z(frame as f32 * std::f32::consts::FRAC_PI_4), scale: Vec3::ONE };
        let clip = AnimationClip { name: String::from("Bend"), duration: 1.0, tracks: vec![NodeTrack { node: String::from("Elbow"), keys: (0..3).map(bend).collect() }] };
        let mesh = ModelMesh { name: String::from("Sleeve"), node: 2, data: std::sync::Arc::new(data), transform: Mat4::from_translation(center) };
        std::sync::Arc::new(ModelData { nodes, meshes: vec![mesh], animations: vec![clip] })
    }

    #[test]
    fn fbx_skins_bend_vertices_with_their_bones() {
        let model = skinned_arm();
        let mesh = &model.meshes[0];
        let skin = mesh.data.skin.as_ref().unwrap();
        let data = AnimationData::from_clip(&model.animations[0], &model);
        assert!(data.tracks.is_empty(), "a skinned mesh is bent by its bones instead of moved");
        let clip = &data.skins[0];
        assert_eq!((clip.target.as_str(), clip.joints), ("Sleeve", 2));
        let center = mesh.transform.w_axis.truncate();
        let skinned = |joints: &[Pose], vertex: usize| {
            let local = Vec3::from_array(mesh.data.positions[vertex]);
            let blended = (0..4).fold(Mat4::ZERO, |sum, slot| {
                let joint = skin.joints[vertex][slot] as usize;
                sum + SkinClip::joint_matrix(&joints[joint], &clip.inverse_bindposes[joint]) * skin.weights[vertex][slot]
            });
            blended.transform_point3(local) + center
        };
        for vertex in 0..3 {
            let rest = skinned(&clip.rest, vertex);
            assert!(rest.distance(Vec3::from_array(mesh.data.positions[vertex]) + center) < 1e-4, "the rest pose is the bind pose");
        }
        let mut joints = clip.rest.clone();
        clip.blend(1.0, 1.0, &mut joints);
        let lift = Vec3::new(0.0, 5.0, 0.0);
        assert!(skinned(&joints, 2).distance(Vec3::new(-1.0, 1.0, 0.0) - lift) < 1e-4, "the tip turns around the elbow in mesh space: {}", skinned(&joints, 2));
        assert!(skinned(&joints, 0).distance(Vec3::new(0.0, 0.5, 0.0) - lift) < 1e-4, "vertices on the still bone stay");
        let mut half = clip.rest.clone();
        clip.blend(1.0, 0.5, &mut half);
        let tip = skinned(&half, 2);
        assert!(tip.x < -0.1 && tip.x > -0.9, "half weight bends half way: {tip}");
    }
}
