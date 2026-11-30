use std::collections::BTreeMap;

use bevy::math::{EulerRot, Quat, Vec3};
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
        let world_at = |frame: usize| -> Vec<bevy::math::Mat4> {
            let mut world: Vec<bevy::math::Mat4> = Vec::with_capacity(model.nodes.len());
            for (index, node) in model.nodes.iter().enumerate() {
                let local = clip
                    .tracks
                    .iter()
                    .find(|track| track.node == node.name)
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
        for mesh in &model.meshes {
            let Some(index) = node_index(&model.nodes[mesh.node].name) else {
                continue;
            };
            let rest = model.nodes[index].world;
            let inverse_rest = rest.inverse();
            let keys: Vec<Key> = samples
                .iter()
                .zip(&times)
                .map(|(world, time)| {
                    let delta = world[index] * inverse_rest;
                    let (scale, rotation, translation) = delta.to_scale_rotation_translation();
                    Key::new(*time, &Pose { position: translation, rotation, scale })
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

#[cfg(test)]
mod tests {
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
}
