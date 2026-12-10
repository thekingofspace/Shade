use std::collections::HashMap;
use std::sync::LazyLock;
use std::sync::atomic::{AtomicU64, Ordering};

use bevy::asset::RenderAssetUsages;
use bevy::image::ImageSampler;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use parking_lot::RwLock;

static TEXTURES: LazyLock<RwLock<HashMap<String, (Handle<Image>, UVec2)>>> = LazyLock::new(|| RwLock::new(HashMap::new()));
static GENERATION: AtomicU64 = AtomicU64::new(0);

#[derive(Resource, Default)]
pub struct EditableTextures {
    uploaded: HashMap<String, (Handle<Image>, u64)>,
}

pub fn generation() -> u64 {
    GENERATION.load(Ordering::Acquire)
}

pub fn lookup(path: &str) -> Option<(Handle<Image>, UVec2)> {
    TEXTURES.read().get(path).cloned()
}

fn image_of(pixels: &crate::editable::image::Pixels) -> Image {
    let mut image = Image::new(
        Extent3d { width: pixels.width, height: pixels.height, depth_or_array_layers: 1 },
        TextureDimension::D2,
        pixels.data.clone(),
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = if pixels.pixelated { ImageSampler::nearest() } else { ImageSampler::linear() };
    image
}

pub fn sync_editable_images(mut textures: ResMut<EditableTextures>, mut images: ResMut<Assets<Image>>) {
    let entries = crate::editable::image::all();
    let mut table = HashMap::with_capacity(entries.len());
    for (path, pixels) in entries {
        let Some(pixels) = pixels.try_read() else {
            if let Some((handle, _)) = textures.uploaded.get(&path) {
                table.insert(path.clone(), (handle.clone(), TEXTURES.read().get(&path).map(|entry| entry.1).unwrap_or(UVec2::ONE)));
            }
            continue;
        };
        let size = UVec2::new(pixels.width, pixels.height);
        let handle = match textures.uploaded.get_mut(&path) {
            Some((handle, revision)) => {
                if *revision != pixels.revision {
                    *revision = pixels.revision;
                    let _ = images.insert(handle.id(), image_of(&pixels));
                }
                handle.clone()
            }
            None => {
                let handle = images.add(image_of(&pixels));
                textures.uploaded.insert(path.clone(), (handle.clone(), pixels.revision));
                handle
            }
        };
        table.insert(path, (handle, size));
    }
    textures.uploaded.retain(|path, (handle, _)| {
        let keep = table.contains_key(path);
        if !keep {
            images.remove(handle.id());
        }
        keep
    });
    let mut current = TEXTURES.write();
    let reshaped = current.len() != table.len() || table.iter().any(|(path, (handle, _))| current.get(path).is_none_or(|(known, _)| known.id() != handle.id()));
    *current = table;
    drop(current);
    if reshaped {
        GENERATION.fetch_add(1, Ordering::AcqRel);
    }
}
