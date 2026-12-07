use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use bevy::asset::RenderAssetUsages;
use bevy::image::ImageSampler;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use parking_lot::RwLock;

use super::ActiveGame;
use crate::enums::ResamplerMode;
use crate::instance::gui::GuiObjectState;
use crate::instance::sound::SoundServiceState;
use crate::instance::{Instance, WeakInstance};

const TEXTURE_KEEP: f32 = 2.0;

static TEXTURES: LazyLock<RwLock<HashMap<usize, (Handle<Image>, UVec2)>>> = LazyLock::new(|| RwLock::new(HashMap::new()));

struct Entry {
    instance: WeakInstance,
    handle: Handle<Image>,
    size: UVec2,
    pixelated: bool,
    unseen: f32,
}

#[derive(Resource, Default)]
pub struct VideoTextures {
    entries: HashMap<usize, Entry>,
}

impl VideoTextures {
    pub fn count(&self) -> usize {
        self.entries.len()
    }
}

pub fn lookup(instance: &Instance) -> Option<(Handle<Image>, UVec2)> {
    TEXTURES.read().get(&instance.ptr_id()).cloned()
}

fn frame_image(frame: crate::video::Frame, pixelated: bool) -> Image {
    let mut image = Image::new(
        Extent3d { width: frame.width.max(1), height: frame.height.max(1), depth_or_array_layers: 1 },
        TextureDimension::D2,
        frame.rgba,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = if pixelated { ImageSampler::nearest() } else { ImageSampler::linear() };
    image
}

fn upload(textures: &mut VideoTextures, images: &mut Assets<Image>, instance: &Instance, frame: crate::video::Frame, pixelated: bool) {
    let key = instance.ptr_id();
    let size = UVec2::new(frame.width, frame.height);
    if frame.rgba.len() != (frame.width as usize) * (frame.height as usize) * 4 {
        return;
    }
    if let Some(entry) = textures.entries.get_mut(&key)
        && entry.size == size
        && entry.pixelated == pixelated
        && let Some(mut image) = images.get_mut(&entry.handle)
    {
        image.data = Some(frame.rgba);
        return;
    }
    if let Some(old) = textures.entries.remove(&key) {
        images.remove(old.handle.id());
    }
    let handle = images.add(frame_image(frame, pixelated));
    textures.entries.insert(key, Entry { instance: instance.downgrade(), handle, size, pixelated, unseen: 0.0 });
}

fn gain(game: Option<&Instance>) -> f32 {
    let play_when_unfocused = game
        .and_then(|game| crate::instance::game::get_service(game, "SoundService"))
        .and_then(|service| service.with_state(|state: &SoundServiceState| state.play_when_unfocused))
        .unwrap_or(true);
    if !play_when_unfocused && !crate::input::snapshot().focused { 0.0 } else { 1.0 }
}

pub fn step_videos(
    game: Res<ActiveGame>,
    project: Option<Res<crate::scene::ActiveProject>>,
    simulation: Res<crate::physics::SimulationSettings>,
    time: Res<Time>,
    output: Res<crate::output::OutputSink>,
    mut textures: ResMut<VideoTextures>,
    mut images: ResMut<Assets<Image>>,
) {
    let drawn = crate::video::take_drawn();
    let mut videos: Vec<Instance> = game.0.as_ref().map(|game| crate::instance::game::live_class_matching(game, "videos", &["VideoFrame"], crate::video::is_video).to_vec()).unwrap_or_default();
    for popup in crate::popup::active() {
        videos.extend(popup.gui.descendants().into_iter().filter(crate::video::is_video));
    }
    let root = project.as_ref().map(|project| project.vfs.root().to_path_buf());
    let delta = time.delta_secs();
    let gain = gain(game.0.as_ref());
    let mut visited = HashSet::with_capacity(videos.len());
    for instance in &videos {
        let key = instance.ptr_id();
        if !visited.insert(key) {
            continue;
        }
        let is_drawn = drawn.contains(&key);
        if let Some(entry) = textures.entries.get_mut(&key) {
            entry.unseen = if is_drawn { 0.0 } else { entry.unseen + delta };
            if entry.unseen > TEXTURE_KEEP
                && let Some(entry) = textures.entries.remove(&key)
            {
                images.remove(entry.handle.id());
            }
        }
        let context = crate::video::StepContext {
            delta,
            simulating: simulation.enabled,
            root: root.as_deref(),
            drawn: is_drawn,
            has_texture: textures.entries.contains_key(&key),
            gain,
        };
        let result = crate::video::step(instance, &context);
        if let Some(message) = &result.failure {
            output.warn(message.clone());
        }
        if result.clear
            && let Some(entry) = textures.entries.remove(&key)
        {
            images.remove(entry.handle.id());
        }
        if let Some(frame) = result.frame {
            let pixelated = instance.with_state(|state: &GuiObjectState| state.resample_mode == ResamplerMode::Pixelated).unwrap_or(false);
            upload(&mut textures, &mut images, instance, frame, pixelated);
        }
    }
    crate::video::close_unvisited(&visited);
    textures.entries.retain(|key, entry| {
        let keep = visited.contains(key) && entry.instance.upgrade().is_some();
        if !keep {
            images.remove(entry.handle.id());
        }
        keep
    });
    crate::memory::shrink_map(&mut textures.entries);
    if textures.entries.is_empty() && TEXTURES.read().is_empty() {
        return;
    }
    let table: HashMap<usize, (Handle<Image>, UVec2)> = textures.entries.iter().map(|(key, entry)| (*key, (entry.handle.clone(), entry.size))).collect();
    *TEXTURES.write() = table;
}
