use std::collections::HashMap;
use std::path::{Path, PathBuf};

use bevy::asset::RenderAssetUsages;
use bevy::image::{CompressedImageFormats, Image, ImageAddressMode, ImageSampler, ImageSamplerDescriptor, ImageType};
use bevy::prelude::*;
use crossbeam_channel::{Receiver, Sender, unbounded};
use image::{DynamicImage, RgbaImage};

use crate::tasks::spawn_blocking;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum TextureKey {
    Image { path: PathBuf, srgb: bool },
    MetalRoughness { roughness: Option<PathBuf>, metalness: Option<PathBuf> },
    Height { path: PathBuf },
    Ui { path: PathBuf, pixelated: bool },
}

enum Slot {
    Loading,
    Ready(Handle<Image>),
    Failed,
}

const EVICT_AFTER_FRAMES: u64 = 600;

#[derive(Resource)]
pub struct TextureCache {
    slots: HashMap<TextureKey, Slot>,
    used: HashMap<TextureKey, u64>,
    frame: u64,
    sender: Sender<(TextureKey, Result<Image, String>)>,
    receiver: Receiver<(TextureKey, Result<Image, String>)>,
    revision: u64,
    sizes: HashMap<TextureKey, UVec2>,
    misses: u64,
    failures: u64,
}

impl Default for TextureCache {
    fn default() -> Self {
        let (sender, receiver) = unbounded();
        Self { slots: HashMap::new(), used: HashMap::new(), frame: 0, sender, receiver, revision: 0, sizes: HashMap::new(), misses: 0, failures: 0 }
    }
}

fn usages() -> RenderAssetUsages {
    RenderAssetUsages::RENDER_WORLD
}

fn repeating() -> ImageSampler {
    let mut descriptor = ImageSamplerDescriptor::linear();
    descriptor.set_address_mode(ImageAddressMode::Repeat);
    ImageSampler::Descriptor(descriptor)
}

fn with_repeat(mut image: Image) -> Image {
    image.sampler = repeating();
    image
}

fn decode(path: &Path, srgb: bool) -> Result<Image, String> {
    let bytes = crate::pack::read(path).map_err(|error| format!("{}: {error}", path.display()))?;
    let extension = path.extension().map(|extension| extension.to_string_lossy().to_lowercase()).unwrap_or_default();
    Image::from_buffer(&bytes, ImageType::Extension(&extension), CompressedImageFormats::NONE, srgb, repeating(), usages())
        .map_err(|error| format!("{}: {error}", path.display()))
}

fn decode_ui(path: &Path, pixelated: bool) -> Result<Image, String> {
    let bytes = crate::pack::read(path).map_err(|error| format!("{}: {error}", path.display()))?;
    let extension = path.extension().map(|extension| extension.to_string_lossy().to_lowercase()).unwrap_or_default();
    let sampler = if pixelated { ImageSampler::nearest() } else { ImageSampler::linear() };
    Image::from_buffer(&bytes, ImageType::Extension(&extension), CompressedImageFormats::NONE, true, sampler, usages())
        .map_err(|error| format!("{}: {error}", path.display()))
}

fn channel(path: &Option<PathBuf>) -> Result<Option<image::GrayImage>, String> {
    let Some(path) = path else {
        return Ok(None);
    };
    let bytes = crate::pack::read(path).map_err(|error| format!("{}: {error}", path.display()))?;
    let image = image::load_from_memory(&bytes).map_err(|error| format!("{}: {error}", path.display()))?;
    Ok(Some(image.to_luma8()))
}

fn depth_from_height(path: &Path) -> Result<Image, String> {
    let height = channel(&Some(path.to_path_buf()))?.ok_or("missing height map")?;
    let depth = image::GrayImage::from_fn(height.width(), height.height(), |x, y| image::Luma([255 - height.get_pixel(x, y).0[0]]));
    Ok(with_repeat(Image::from_dynamic(DynamicImage::ImageLuma8(depth), false, usages())))
}

fn combine(roughness: &Option<PathBuf>, metalness: &Option<PathBuf>) -> Result<Image, String> {
    let roughness = channel(roughness)?;
    let metalness = channel(metalness)?;
    let (width, height) = roughness
        .as_ref()
        .map(|image| image.dimensions())
        .or_else(|| metalness.as_ref().map(|image| image.dimensions()))
        .ok_or("no maps to combine")?;
    let sample = |image: &Option<image::GrayImage>, x: u32, y: u32| -> u8 {
        image.as_ref().map(|image| {
            let (w, h) = image.dimensions();
            image.get_pixel(x * w / width, y * h / height).0[0]
        }).unwrap_or(255)
    };
    let combined = RgbaImage::from_fn(width, height, |x, y| image::Rgba([0, sample(&roughness, x, y), sample(&metalness, x, y), 255]));
    Ok(with_repeat(Image::from_dynamic(DynamicImage::ImageRgba8(combined), false, usages())))
}

impl TextureCache {
    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn get(&mut self, key: TextureKey) -> Option<Handle<Image>> {
        self.used.insert(key.clone(), self.frame);
        match self.slots.get(&key) {
            Some(Slot::Ready(handle)) => return Some(handle.clone()),
            Some(Slot::Loading) => {
                self.misses += 1;
                return None;
            }
            Some(Slot::Failed) => {
                self.failures += 1;
                return None;
            }
            None => {}
        }
        self.misses += 1;
        self.slots.insert(key.clone(), Slot::Loading);
        let sender = self.sender.clone();
        spawn_blocking(move || {
            let result = match &key {
                TextureKey::Image { path, srgb } => decode(path, *srgb),
                TextureKey::MetalRoughness { roughness, metalness } => combine(roughness, metalness),
                TextureKey::Height { path } => depth_from_height(path),
                TextureKey::Ui { path, pixelated } => decode_ui(path, *pixelated),
            };
            let _ = sender.send((key, result));
        });
        None
    }

    pub fn misses(&self) -> u64 {
        self.misses
    }

    pub fn failures(&self) -> u64 {
        self.failures
    }

    pub fn since(&self, misses: u64, failures: u64) -> crate::preload::ItemState {
        if self.misses != misses {
            crate::preload::ItemState::Pending
        } else if self.failures != failures {
            crate::preload::ItemState::Failed
        } else {
            crate::preload::ItemState::Ready
        }
    }

    pub fn prepare(&mut self, key: TextureKey) -> crate::preload::ItemState {
        let (misses, failures) = (self.misses, self.failures);
        let _ = self.get(key);
        self.since(misses, failures)
    }

    pub fn resident(&self) -> usize {
        self.slots.len()
    }

    pub fn sweep(&mut self) {
        self.frame += 1;
        let frame = self.frame;
        let used = &mut self.used;
        let before = self.slots.len();
        self.slots.retain(|key, slot| {
            let recent = used.get(key).is_some_and(|last| frame.saturating_sub(*last) < EVICT_AFTER_FRAMES);
            recent || matches!(slot, Slot::Loading)
        });
        let slots = &self.slots;
        self.sizes.retain(|key, _| slots.contains_key(key));
        used.retain(|_, last| frame.saturating_sub(*last) < EVICT_AFTER_FRAMES);
        if self.slots.len() != before {
            self.revision += 1;
        }
    }

    pub fn poll(&mut self, images: &mut Assets<Image>) {
        for (key, result) in self.receiver.try_iter().collect::<Vec<_>>() {
            let slot = match result {
                Ok(image) => {
                    self.sizes.insert(key.clone(), image.size());
                    Slot::Ready(images.add(image))
                }
                Err(message) => {
                    bevy::log::warn!("texture failed to load: {message}");
                    Slot::Failed
                }
            };
            self.slots.insert(key, slot);
            self.revision += 1;
        }
    }

    pub fn size(&self, key: &TextureKey) -> Option<UVec2> {
        self.sizes.get(key).copied()
    }

    pub fn clear(&mut self) {
        self.slots.clear();
        self.sizes.clear();
        self.revision += 1;
    }
}
