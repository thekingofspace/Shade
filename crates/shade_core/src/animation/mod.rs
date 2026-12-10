pub mod data;
pub mod rig;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Weak};

use bevy::math::Mat3;
use parking_lot::Mutex;

pub use rig::{Rig, bone_parent_frame, bone_world, nearest_bone};
pub use data::{
    ANIMATION_EXTENSION, AnimationData, AnimationEvent, AnimationPriority, Easing, EasingDirection, EasingStyle, EventValue, Key, MAX_SKIN_JOINTS, Pose,
    SkinClip, Track, TrackSpace,
};

use crate::datatypes::{CFrame, Vector3};
use crate::instance::{BasePart, ClassHandle, Instance, Model, Variant, WeakInstance};
use crate::signal::GameBindableInput;

const ANIMATION_MARKER: &str = "#anim:";

pub fn clip_id(path: &str, clip: &str) -> String {
    format!("{path}{ANIMATION_MARKER}{clip}")
}

pub fn is_animation_path(path: &str) -> bool {
    path.contains(ANIMATION_MARKER) || Path::new(path).extension().and_then(|extension| extension.to_str()) == Some(ANIMATION_EXTENSION)
}

static CACHE: LazyLock<Mutex<HashMap<PathBuf, Weak<AnimationData>>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

pub fn load_blocking(root: &Path, id: &str) -> Result<Arc<AnimationData>, String> {
    let key = root.join(id);
    if let Some(cached) = CACHE.lock().get(&key).and_then(Weak::upgrade) {
        return Ok(cached);
    }
    let data = match id.split_once(ANIMATION_MARKER) {
        Some((file, clip)) => {
            let model = crate::mesh::load_blocking(&root.join(file))?;
            let source = model.animation(clip).ok_or_else(|| format!("{file} has no animation named {clip}"))?;
            AnimationData::from_clip(source, &model)
        }
        None => {
            let bytes = crate::pack::read(&key).map_err(|error| format!("{id}: {error}"))?;
            AnimationData::parse(&bytes)?
        }
    };
    let data = Arc::new(data);
    CACHE.lock().insert(key, Arc::downgrade(&data));
    Ok(data)
}

pub fn invalidate(root: &Path, id: &str) {
    CACHE.lock().remove(&root.join(id));
}

pub fn prune_cache() {
    let mut cache = CACHE.lock();
    cache.retain(|_, data| data.strong_count() > 0);
    crate::memory::shrink_map(&mut cache);
}

#[derive(Clone, Copy, Debug)]
pub struct Rest {
    pub offset: CFrame,
    pub size: Vector3,
    pub pivot: CFrame,
}

impl Rest {
    pub fn capture(root: &CFrame, part: &BasePart) -> Self {
        let (cframe, size, pivot) = part.read(|state| (state.cframe, state.size, state.pivot));
        Self { offset: root.inverse() * cframe, size, pivot }
    }

    pub fn posed(&self, root: CFrame, space: TrackSpace, transform: CFrame) -> CFrame {
        match space {
            TrackSpace::Rest => root * self.offset * self.pivot * transform * self.pivot.inverse(),
            TrackSpace::Model => root * transform * self.offset,
        }
    }

    pub fn transform_of(&self, root: CFrame, space: TrackSpace, world: CFrame) -> CFrame {
        match space {
            TrackSpace::Rest => self.pivot.inverse() * self.offset.inverse() * root.inverse() * world * self.pivot,
            TrackSpace::Model => root.inverse() * world * self.offset.inverse(),
        }
    }
}

#[derive(Debug)]
pub struct TrackState {
    pub playing: bool,
    pub time: f32,
    pub speed: f32,
    pub weight: f32,
    pub target_weight: f32,
    pub fade_rate: f32,
    pub looped: bool,
    pub priority: AnimationPriority,
    pub stopping: bool,
}

pub struct TrackShared {
    pub name: String,
    pub data: Arc<AnimationData>,
    pub state: Mutex<TrackState>,
    pub stopped: GameBindableInput,
    pub ended: GameBindableInput,
    pub did_loop: GameBindableInput,
    pub keyframe_reached: GameBindableInput,
    pub markers: Mutex<HashMap<String, GameBindableInput>>,
    bones: Mutex<Option<(Weak<Rig>, Arc<[u32]>)>>,
}

impl TrackShared {
    pub fn new(name: String, data: Arc<AnimationData>) -> Arc<Self> {
        Arc::new(Self {
            name,
            state: Mutex::new(TrackState {
                playing: false,
                time: 0.0,
                speed: 1.0,
                weight: 0.0,
                target_weight: 1.0,
                fade_rate: 0.0,
                looped: data.looped,
                priority: data.priority,
                stopping: false,
            }),
            data,
            stopped: GameBindableInput::new("Stopped"),
            ended: GameBindableInput::new("Ended"),
            did_loop: GameBindableInput::new("DidLoop"),
            keyframe_reached: GameBindableInput::new("KeyframeReached"),
            markers: Mutex::new(HashMap::new()),
            bones: Mutex::new(None),
        })
    }

    pub fn bone_tracks(&self, rig: &Arc<Rig>) -> Arc<[u32]> {
        let mut cache = self.bones.lock();
        if let Some((owner, targets)) = cache.as_ref()
            && std::ptr::eq(owner.as_ptr(), Arc::as_ptr(rig))
        {
            return targets.clone();
        }
        let targets: Arc<[u32]> = rig
            .bones
            .iter()
            .map(|bone| self.data.tracks.iter().position(|track| track.target == bone.name).map_or(u32::MAX, |index| index as u32))
            .collect();
        *cache = Some((Arc::downgrade(rig), targets.clone()));
        targets
    }

    pub fn marker(&self, name: &str) -> GameBindableInput {
        self.markers.lock().entry(name.to_string()).or_insert_with(|| GameBindableInput::new("MarkerReached")).clone()
    }

    pub fn play(&self, fade: f32, weight: f32, speed: f32) {
        let mut state = self.state.lock();
        if !state.playing || state.stopping {
            state.time = if state.playing { state.time } else { 0.0 };
            if !state.playing {
                state.weight = if fade <= 0.0 { weight } else { 0.0 };
            }
        }
        state.playing = true;
        state.stopping = false;
        state.target_weight = weight.max(0.0);
        state.speed = speed;
        state.fade_rate = if fade <= 0.0 { f32::INFINITY } else { 1.0 / fade };
    }

    pub fn stop(&self, fade: f32) {
        let mut state = self.state.lock();
        if !state.playing {
            return;
        }
        state.stopping = true;
        state.target_weight = 0.0;
        state.fade_rate = if fade <= 0.0 { f32::INFINITY } else { 1.0 / fade };
    }
}

#[derive(Default)]
pub struct AnimatorState {
    pub tracks: Vec<Arc<TrackShared>>,
    pub rest: HashMap<String, Rest>,
    pub rig: Option<Arc<Rig>>,
    skinned: Arc<Mutex<Vec<WeakInstance>>>,
}

impl Clone for AnimatorState {
    fn clone(&self) -> Self {
        Self { tracks: Vec::new(), rest: self.rest.clone(), rig: None, skinned: Arc::default() }
    }
}

#[derive(Clone, Debug, Default)]
pub struct SkinPose {
    pub joints: Vec<Pose>,
    pub inverse_bindposes: Arc<[bevy::math::Mat4]>,
    pub serial: u64,
}

static SKIN_SERIAL: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

static SKINNED: LazyLock<Mutex<Vec<WeakInstance>>> = LazyLock::new(|| Mutex::new(Vec::new()));

pub fn skin_serial(part: &Instance) -> Option<u64> {
    part.existing_extra(|pose: &mut SkinPose| pose.serial)
}

pub fn read_skin_pose<R>(part: &Instance, read: impl FnOnce(&SkinPose) -> R) -> Option<R> {
    part.existing_extra(|pose: &mut SkinPose| read(pose))
}

pub fn skinned_parts() -> Vec<Instance> {
    let mut registry = SKINNED.lock();
    if registry.is_empty() {
        return Vec::new();
    }
    let mut live: Vec<Instance> = Vec::with_capacity(registry.len());
    let mut seen = std::collections::HashSet::with_capacity(registry.len());
    registry.retain(|weak| match weak.upgrade() {
        Some(part) if skin_serial(&part).is_some() && seen.insert(part.ptr_id()) => {
            live.push(part);
            true
        }
        _ => false,
    });
    live
}

fn set_skin_pose(part: &Instance, joints: Vec<Pose>, inverse_bindposes: Arc<[bevy::math::Mat4]>) {
    let serial = SKIN_SERIAL.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let mut pose = Some(SkinPose { joints, inverse_bindposes, serial });
    let replaced = part
        .existing_extra(|slot: &mut SkinPose| {
            if let Some(pose) = pose.take() {
                *slot = pose;
            }
        })
        .is_some();
    if !replaced && let Some(pose) = pose {
        part.with_extra(|slot: &mut SkinPose| *slot = pose);
        SKINNED.lock().push(part.downgrade());
    }
}

fn clear_skin_pose(part: &Instance) {
    drop(part.take_extra::<SkinPose>());
}

impl crate::instance::TrackedState for AnimatorState {
    fn changed_properties(_: &Self, _: &Self) -> Vec<&'static str> {
        Vec::new()
    }
}

pub fn rig_of(animator: &Instance) -> Result<(Model, BasePart), String> {
    let controller = animator.parent().filter(|parent| parent.class_name() == "AnimationController");
    let model = controller
        .and_then(|controller| controller.parent())
        .and_then(|parent| parent.cast::<Model>())
        .ok_or_else(|| String::from("An Animator must be inside an AnimationController that is inside a Model"))?;
    let root = model.primary_part().ok_or_else(|| String::from("Animated models need a PrimaryPart as their root part"))?;
    if !root.anchored() {
        return Err(format!("The root part {} must be Anchored to be animated", root.name()));
    }
    Ok((model, root))
}

pub fn rig_parts(model: &Model, root: &BasePart) -> HashMap<String, BasePart> {
    let mut parts = HashMap::new();
    for part in model.parts() {
        if part.instance() != root.instance() {
            parts.entry(part.name()).or_insert(part);
        }
    }
    parts
}

pub fn capture_rest(animator: &Instance, data: &AnimationData) -> Result<(), String> {
    let (model, root) = rig_of(animator)?;
    let parts = rig_parts(&model, &root);
    let root_cframe = root.cframe();
    let needs_rig = animator.with_state(|state: &AnimatorState| state.rig.is_none()).unwrap_or(true);
    let captured = needs_rig.then(|| Arc::new(Rig::capture(&model, &root)));
    animator.update_state(|state: &mut AnimatorState| {
        if let Some(rig) = captured {
            state.rig = Some(rig);
        }
        let rig = state.rig.clone().unwrap_or_default();
        for track in &data.tracks {
            if state.rest.contains_key(&track.target) || rig.index(&track.target).is_some() {
                continue;
            }
            if let Some(part) = parts.get(&track.target)
                && !rig.contains_part(part)
            {
                state.rest.insert(track.target.clone(), Rest::capture(&root_cframe, part));
            }
        }
    });
    Ok(())
}

pub fn pose_cframe(pose: &Pose) -> CFrame {
    CFrame::from_parts(pose.position, Mat3::from_quat(pose.rotation))
}

fn event_values(event: &AnimationEvent) -> Vec<Variant> {
    event
        .values
        .values()
        .map(|value| match value {
            EventValue::Number(number) => Variant::Number(*number),
            EventValue::Flag(flag) => Variant::Bool(*flag),
            EventValue::Text(text) => Variant::String(text.clone()),
        })
        .collect()
}

fn advance(track: &TrackShared, delta: f32) {
    let mut fire_events = Vec::new();
    let (mut looped_now, mut ended_now, mut stopped_now) = (false, false, false);
    {
        let mut state = track.state.lock();
        if !state.playing {
            return;
        }
        let step = if state.fade_rate.is_finite() { state.fade_rate * delta } else { f32::INFINITY };
        state.weight = if state.weight < state.target_weight {
            (state.weight + step).min(state.target_weight)
        } else {
            (state.weight - step).max(state.target_weight)
        };
        let length = track.data.length.max(0.001);
        let previous = state.time;
        let mut next = previous + delta * state.speed;
        if next >= length {
            fire_events.extend(track.data.events_between(previous, length).cloned());
            if state.looped {
                next %= length;
                fire_events.extend(track.data.events_between(-1.0, next).cloned());
                looped_now = true;
            } else {
                next = length;
                ended_now = !state.stopping;
                state.stopping = true;
                state.target_weight = 0.0;
                if !state.fade_rate.is_finite() {
                    state.weight = 0.0;
                }
            }
        } else {
            fire_events.extend(track.data.events_between(previous, next).cloned());
        }
        state.time = next.max(0.0);
        if state.stopping && state.weight <= 0.0 {
            state.playing = false;
            state.stopping = false;
            stopped_now = true;
        }
    }
    for event in fire_events {
        let values = event_values(&event);
        let mut keyframe_args = vec![Variant::String(event.name.clone())];
        keyframe_args.extend(values.iter().cloned());
        track.keyframe_reached.fire(keyframe_args);
        if let Some(marker) = track.markers.lock().get(&event.name) {
            marker.fire(values);
        }
    }
    if looped_now {
        track.did_loop.fire(Vec::new());
    }
    if ended_now {
        track.ended.fire(Vec::new());
    }
    if stopped_now {
        track.stopped.fire(Vec::new());
    }
}

pub fn step_animator(animator: &Instance, delta: f32) {
    let Some((tracks, rest, rig, skinned)) =
        animator.with_state(|state: &AnimatorState| (state.tracks.clone(), state.rest.clone(), state.rig.clone(), state.skinned.clone()))
    else {
        return;
    };
    if tracks.is_empty() {
        return;
    }
    pose_animator(animator, &tracks, &rest, rig.as_ref(), &skinned, delta);
    let prune = tracks.iter().any(|track| Arc::strong_count(track) <= 2 && !track.state.lock().playing);
    drop(tracks);
    if prune {
        let removed = animator.with_state_mut(|state: &mut AnimatorState| {
            let (kept, removed): (Vec<_>, Vec<_>) = std::mem::take(&mut state.tracks).into_iter().partition(|track| Arc::strong_count(track) > 1 || track.state.lock().playing);
            state.tracks = kept;
            removed
        });
        drop(removed);
    }
}

type Active<'a> = Vec<(&'a Arc<TrackShared>, f32, f32)>;

fn pose_animator(animator: &Instance, tracks: &[Arc<TrackShared>], rest: &HashMap<String, Rest>, rig: Option<&Arc<Rig>>, skinned: &Mutex<Vec<WeakInstance>>, delta: f32) {
    for track in tracks {
        advance(track, delta);
    }
    let Ok((model, root)) = rig_of(animator) else {
        return;
    };
    let mut active: Active = Vec::new();
    let mut priorities: Vec<AnimationPriority> = Vec::new();
    for track in tracks {
        let state = track.state.lock();
        if state.playing {
            active.push((track, state.time, state.weight));
            priorities.push(state.priority);
        }
    }
    if priorities.windows(2).any(|pair| pair[0] > pair[1]) {
        let mut order: Vec<usize> = (0..active.len()).collect();
        order.sort_by_key(|index| priorities[*index]);
        active = order.into_iter().map(|index| active[index]).collect();
    }
    if let Some(rig) = rig.filter(|rig| !rig.is_empty()) {
        let mut poses = vec![Pose::default(); rig.bones.len()];
        for (track, time, weight) in &active {
            let targets = track.bone_tracks(rig);
            for (pose, target) in poses.iter_mut().zip(targets.iter()) {
                if let Some(source) = track.data.tracks.get(*target as usize)
                    && let Some(sampled) = source.sample(*time)
                {
                    *pose = sampled.blend_over(pose, *weight);
                }
            }
        }
        let transforms: Vec<CFrame> = poses.iter().map(pose_cframe).collect();
        rig.pose_animated(&transforms);
    }
    let skins_active = active.iter().any(|(track, _, _)| !track.data.skins.is_empty());
    let parts = (!rest.is_empty() || skins_active).then(|| rig_parts(&model, &root));
    if let Some(parts) = &parts
        && !rest.is_empty()
    {
        pose_rest_parts(&active, rest, parts, root.cframe());
    }
    let posed = match &parts {
        Some(parts) if skins_active => pose_skins(&active, parts),
        _ => Vec::new(),
    };
    let previous = std::mem::take(&mut *skinned.lock());
    if !previous.is_empty() {
        for part in previous.iter().filter_map(WeakInstance::upgrade) {
            if !posed.contains(&part) {
                clear_skin_pose(&part);
            }
        }
    }
    if !posed.is_empty() {
        *skinned.lock() = posed.iter().map(Instance::downgrade).collect();
    }
}

fn pose_rest_parts(active: &Active<'_>, rest: &HashMap<String, Rest>, parts: &HashMap<String, BasePart>, root_cframe: CFrame) {
    let sample = |name: &str| {
        let mut pose = Pose::default();
        let mut space = TrackSpace::Rest;
        for (track, time, weight) in active {
            if let Some(source) = track.data.track(name)
                && let Some(sampled) = source.sample(*time)
            {
                pose = sampled.blend_over(&pose, *weight);
                space = source.space;
            }
        }
        (pose, space)
    };
    let mut targets: Vec<(&String, &Rest)> = rest.iter().collect();
    targets.sort_by_cached_key(|(name, _)| parts.get(*name).map(|part| part.ancestors().count()).unwrap_or(0));
    let finished = active.is_empty();
    for (name, rest_pose) in targets {
        let Some(part) = parts.get(name) else {
            continue;
        };
        let (cframe, size) = if finished {
            (root_cframe * rest_pose.offset, rest_pose.size)
        } else {
            let (pose, space) = sample(name);
            (rest_pose.posed(root_cframe, space, pose_cframe(&pose)), Vector3::new(rest_pose.size.x * pose.scale.x, rest_pose.size.y * pose.scale.y, rest_pose.size.z * pose.scale.z))
        };
        if part.cframe() != cframe {
            part.set_cframe(cframe);
        }
        if part.size() != size {
            part.set_size(size);
        }
    }
}

fn pose_skins(active: &Active<'_>, parts: &HashMap<String, BasePart>) -> Vec<Instance> {
    let mut targets: Vec<&str> = Vec::new();
    for (track, _, _) in active {
        for skin in &track.data.skins {
            if !targets.contains(&skin.target.as_str()) {
                targets.push(&skin.target);
            }
        }
    }
    let mut posed = Vec::with_capacity(targets.len());
    for target in targets {
        let Some(part) = parts.get(target) else {
            continue;
        };
        let mut blended: Option<(&SkinClip, Vec<Pose>)> = None;
        for (track, time, weight) in active {
            for skin in track.data.skins.iter().filter(|skin| skin.target == target) {
                let (first, joints) = blended.get_or_insert_with(|| (skin, skin.rest.clone()));
                if Arc::ptr_eq(&first.inverse_bindposes, &skin.inverse_bindposes) || first.inverse_bindposes == skin.inverse_bindposes {
                    skin.blend(*time, *weight, joints);
                }
            }
        }
        if let Some((first, joints)) = blended {
            set_skin_pose(part.instance(), joints, first.inverse_bindposes.clone());
            posed.push(part.instance().clone());
        }
    }
    posed
}

impl TrackShared {
    pub fn release(&self) {
        {
            let mut state = self.state.lock();
            state.playing = false;
            state.stopping = false;
            state.weight = 0.0;
        }
        self.stopped.disconnect_all();
        self.ended.disconnect_all();
        self.did_loop.disconnect_all();
        self.keyframe_reached.disconnect_all();
        for marker in self.markers.lock().values() {
            marker.disconnect_all();
        }
    }
}

pub fn release_animator(animator: &Instance) {
    let (tracks, rig, skinned) = animator
        .with_state_mut(|state: &mut AnimatorState| (std::mem::take(&mut state.tracks), state.rig.take(), std::mem::take(&mut *state.skinned.lock())))
        .unwrap_or_default();
    for track in tracks {
        track.release();
    }
    for part in skinned.iter().filter_map(WeakInstance::upgrade) {
        clear_skin_pose(&part);
    }
    drop(rig);
}

pub fn step_all(game: &Instance, delta: f32) {
    for animator in crate::instance::game::live_class_matching(game, "animators", &["Animator"], |instance| instance.class_name() == "Animator").iter() {
        step_animator(animator, delta);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stopped_tracks_nobody_holds_are_pruned() {
        let animator = Instance::new("Animator").unwrap();
        let data = Arc::new(AnimationData::default());
        let held = TrackShared::new(String::from("Held"), data.clone());
        let playing = TrackShared::new(String::from("Playing"), data.clone());
        playing.play(0.0, 1.0, 1.0);
        animator.with_state_mut(|state: &mut AnimatorState| {
            for index in 0..100 {
                state.tracks.push(TrackShared::new(format!("Loaded{index}"), data.clone()));
            }
            state.tracks.push(held.clone());
            state.tracks.push(playing.clone());
        });
        step_animator(&animator, 0.016);
        let names: Vec<String> = animator.with_state(|state: &AnimatorState| state.tracks.iter().map(|track| track.name.clone()).collect()).unwrap();
        assert_eq!(names, ["Held", "Playing"]);
        let copy = animator.clone_instance().unwrap();
        assert!(copy.with_state(|state: &AnimatorState| state.tracks.is_empty() && state.rig.is_none()).unwrap(), "a clone gets its own tracks and rig");
        release_animator(&copy);
        assert!(playing.state.lock().playing, "releasing the clone leaves the original playing");
    }

    #[test]
    fn fbx_clips_pose_skinned_meshes_while_they_play() {
        let file = data::tests::skinned_arm();
        let rig = crate::mesh::import::build_model("skin-test/Arm.fbx", "Arm", &file);
        let controller = Instance::new("AnimationController").unwrap();
        controller.attach_unchecked(rig.instance());
        let animator = Instance::new("Animator").unwrap();
        animator.attach_unchecked(&controller);
        let data = Arc::new(AnimationData::from_clip(&file.animations[0], &file));
        capture_rest(&animator, &data).unwrap();
        let track = TrackShared::new(String::from("Bend"), data);
        animator.with_state_mut(|state: &mut AnimatorState| state.tracks.push(track.clone()));
        let sleeve = rig.instance().find_first_child("Sleeve", false).unwrap();
        let at_rest = sleeve.get_property("CFrame").unwrap();
        step_animator(&animator, 0.1);
        assert!(skin_serial(&sleeve).is_none(), "nothing is posed before the track plays");
        track.play(0.0, 1.0, 1.0);
        step_animator(&animator, 0.5);
        let first = skin_serial(&sleeve).expect("a playing clip poses the skin");
        assert!(skinned_parts().contains(&sleeve));
        assert_eq!(read_skin_pose(&sleeve, |pose| pose.joints.len()), Some(2));
        step_animator(&animator, 0.1);
        assert!(skin_serial(&sleeve).unwrap() > first);
        assert_eq!(sleeve.get_property("CFrame").unwrap(), at_rest, "the skinned part itself stays put");
        track.stop(0.0);
        step_animator(&animator, 0.1);
        assert!(skin_serial(&sleeve).is_none(), "a stopped clip returns the skin to its bind pose");
        track.play(0.0, 1.0, 1.0);
        step_animator(&animator, 0.1);
        assert!(skin_serial(&sleeve).is_some());
        release_animator(&animator);
        assert!(skin_serial(&sleeve).is_none(), "releasing the animator clears its poses");
    }
}
