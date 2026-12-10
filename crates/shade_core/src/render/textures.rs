use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use bevy::asset::RenderAssetUsages;
use bevy::image::{CompressedImageFormats, Image, ImageAddressMode, ImageSampler, ImageSamplerDescriptor, ImageType};
use bevy::render::render_resource::TextureFormat;
use bevy::prelude::*;
use crossbeam_channel::{Receiver, Sender, unbounded};
use image::{DynamicImage, RgbaImage};

use crate::tasks::spawn_blocking;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum TextureKey {
    Image { path: PathBuf, srgb: bool },
    Normal { path: PathBuf },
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
const ANISOTROPY: u16 = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MapKind {
    Color,
    Linear,
    Normal,
}

impl MapKind {
    pub fn key(self, path: PathBuf) -> TextureKey {
        match self {
            Self::Color => TextureKey::Image { path, srgb: true },
            Self::Linear => TextureKey::Image { path, srgb: false },
            Self::Normal => TextureKey::Normal { path },
        }
    }
}

pub fn mip_levels(width: u32, height: u32) -> u32 {
    32 - width.max(height).max(1).leading_zeros()
}

pub fn mip_bytes(width: u32, height: u32, texel: usize) -> usize {
    (0..mip_levels(width, height)).map(|level| ((width >> level).max(1) * (height >> level).max(1)) as usize * texel).sum()
}

#[derive(Clone, Copy, PartialEq)]
enum Texel {
    Unorm8,
    Unorm16,
    Float32,
}

impl Texel {
    fn size(self) -> usize {
        match self {
            Self::Unorm8 => 1,
            Self::Unorm16 => 2,
            Self::Float32 => 4,
        }
    }
}

fn texel_layout(format: TextureFormat) -> Option<(usize, Texel, bool)> {
    Some(match format {
        TextureFormat::Rgba8UnormSrgb => (4, Texel::Unorm8, true),
        TextureFormat::Rgba8Unorm => (4, Texel::Unorm8, false),
        TextureFormat::Rg8Unorm => (2, Texel::Unorm8, false),
        TextureFormat::R8Unorm => (1, Texel::Unorm8, false),
        TextureFormat::Rgba16Unorm => (4, Texel::Unorm16, false),
        TextureFormat::Rg16Unorm => (2, Texel::Unorm16, false),
        TextureFormat::R16Unorm => (1, Texel::Unorm16, false),
        TextureFormat::Rgba32Float => (4, Texel::Float32, false),
        TextureFormat::R32Float => (1, Texel::Float32, false),
        _ => return None,
    })
}

fn srgb_to_linear(value: f32) -> f32 {
    if value <= 0.04045 { value / 12.92 } else { ((value + 0.055) / 1.055).powf(2.4) }
}

static SRGB_DECODE: LazyLock<[f32; 256]> = LazyLock::new(|| std::array::from_fn(|index| srgb_to_linear(index as f32 / 255.0)));
static SRGB_ROUNDING: LazyLock<[f32; 255]> = LazyLock::new(|| std::array::from_fn(|index| srgb_to_linear((index as f32 + 0.5) / 255.0)));

fn encode_srgb(linear: f32) -> u8 {
    SRGB_ROUNDING.partition_point(|threshold| *threshold < linear) as u8
}

struct MipFormat {
    channels: usize,
    texel: Texel,
    srgb: bool,
}

impl MipFormat {
    fn read(&self, bytes: &[u8], index: usize) -> f32 {
        match self.texel {
            Texel::Unorm8 if self.srgb && index % self.channels < 3 => SRGB_DECODE[bytes[index] as usize],
            Texel::Unorm8 => bytes[index] as f32 / 255.0,
            Texel::Unorm16 => u16::from_le_bytes([bytes[index * 2], bytes[index * 2 + 1]]) as f32 / 65535.0,
            Texel::Float32 => f32::from_le_bytes([bytes[index * 4], bytes[index * 4 + 1], bytes[index * 4 + 2], bytes[index * 4 + 3]]),
        }
    }

    fn write(&self, values: &[f32], out: &mut Vec<u8>) {
        out.reserve(values.len() * self.texel.size());
        for (index, value) in values.iter().enumerate() {
            match self.texel {
                Texel::Unorm8 if self.srgb && index % self.channels < 3 => out.push(encode_srgb(*value)),
                Texel::Unorm8 => out.push((value.clamp(0.0, 1.0) * 255.0).round() as u8),
                Texel::Unorm16 => out.extend_from_slice(&((value.clamp(0.0, 1.0) * 65535.0).round() as u16).to_le_bytes()),
                Texel::Float32 => out.extend_from_slice(&value.to_le_bytes()),
            }
        }
    }
}

fn downsample(fetch: impl Fn(usize) -> f32, width: usize, height: usize, channels: usize, normal: bool) -> (Vec<f32>, usize, usize) {
    let (next_width, next_height) = ((width / 2).max(1), (height / 2).max(1));
    let mut values = Vec::with_capacity(next_width * next_height * channels);
    for y in 0..next_height {
        let rows = [(2 * y).min(height - 1), (2 * y + 1).min(height - 1)];
        for x in 0..next_width {
            let columns = [(2 * x).min(width - 1), (2 * x + 1).min(width - 1)];
            let start = values.len();
            for channel in 0..channels {
                let mut sum = 0.0;
                for row in rows {
                    for column in columns {
                        sum += fetch((row * width + column) * channels + channel);
                    }
                }
                values.push(sum * 0.25);
            }
            if normal {
                let texel = &mut values[start..start + 3];
                let vector = Vec3::new(texel[0], texel[1], texel[2]) * 2.0 - Vec3::ONE;
                let unit = vector.try_normalize().unwrap_or(Vec3::Z) * 0.5 + Vec3::splat(0.5);
                texel.copy_from_slice(&unit.to_array());
            }
        }
    }
    (values, next_width, next_height)
}

pub fn with_mips(mut image: Image, kind: MapKind) -> Image {
    let descriptor = &image.texture_descriptor;
    let Some((channels, texel, srgb)) = texel_layout(descriptor.format) else {
        return image;
    };
    let (width, height) = (descriptor.size.width as usize, descriptor.size.height as usize);
    let levels = mip_levels(width as u32, height as u32);
    if levels <= 1 || descriptor.mip_level_count != 1 || descriptor.size.depth_or_array_layers != 1 {
        return image;
    }
    let format = MipFormat { channels, texel, srgb };
    let normal = kind == MapKind::Normal && channels >= 3;
    let Some(base) = image.data.take() else {
        return image;
    };
    if base.len() != width * height * channels * texel.size() {
        image.data = Some(base);
        return image;
    }
    let mut out = Vec::with_capacity(mip_bytes(width as u32, height as u32, channels * texel.size()));
    out.extend_from_slice(&base);
    let (mut level, mut level_width, mut level_height) = downsample(|index| format.read(&base, index), width, height, channels, normal);
    drop(base);
    for _ in 1..levels {
        format.write(&level, &mut out);
        if level_width == 1 && level_height == 1 {
            break;
        }
        let (next, next_width, next_height) = downsample(|index| level[index], level_width, level_height, channels, normal);
        level = next;
        level_width = next_width;
        level_height = next_height;
    }
    image.data = Some(out);
    image.texture_descriptor.mip_level_count = levels;
    image
}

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
    descriptor.anisotropy_clamp = ANISOTROPY;
    ImageSampler::Descriptor(descriptor)
}

fn with_repeat(mut image: Image) -> Image {
    image.sampler = repeating();
    image
}

fn decode(path: &Path, kind: MapKind) -> Result<Image, String> {
    let bytes = crate::pack::read(path).map_err(|error| format!("{}: {error}", path.display()))?;
    let extension = path.extension().map(|extension| extension.to_string_lossy().to_lowercase()).unwrap_or_default();
    Image::from_buffer(&bytes, ImageType::Extension(&extension), CompressedImageFormats::NONE, kind == MapKind::Color, repeating(), usages())
        .map(|image| with_mips(image, kind))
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
    Ok(with_mips(with_repeat(Image::from_dynamic(DynamicImage::ImageLuma8(depth), false, usages())), MapKind::Linear))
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
    Ok(with_mips(with_repeat(Image::from_dynamic(DynamicImage::ImageRgba8(combined), false, usages())), MapKind::Linear))
}

impl TextureCache {
    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn get(&mut self, key: TextureKey) -> Option<Handle<Image>> {
        match self.used.get_mut(&key) {
            Some(last) => *last = self.frame,
            None => {
                self.used.insert(key.clone(), self.frame);
            }
        }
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
                TextureKey::Image { path, srgb } => decode(path, if *srgb { MapKind::Color } else { MapKind::Linear }),
                TextureKey::Normal { path } => decode(path, MapKind::Normal),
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
            recent || matches!(slot, Slot::Loading) || matches!(slot, Slot::Ready(handle) if super::parts::held_elsewhere(handle, 1))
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

#[cfg(test)]
mod tests {
    use image::{DynamicImage, ImageFormat, Rgb32FImage, RgbImage};

    #[test]
    fn every_documented_image_format_decodes() {
        let folder = std::env::temp_dir().join(format!("shade-textures-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&folder).expect("folder");
        let color = DynamicImage::ImageRgb8(RgbImage::from_pixel(4, 2, image::Rgb([200, 100, 50])));
        let float = DynamicImage::ImageRgb32F(Rgb32FImage::from_pixel(4, 2, image::Rgb([0.8, 0.4, 0.2])));
        let cases = [
            ("png", ImageFormat::Png, &color),
            ("jpg", ImageFormat::Jpeg, &color),
            ("jpeg", ImageFormat::Jpeg, &color),
            ("webp", ImageFormat::WebP, &color),
            ("bmp", ImageFormat::Bmp, &color),
            ("tga", ImageFormat::Tga, &color),
            ("gif", ImageFormat::Gif, &color),
            ("hdr", ImageFormat::Hdr, &float),
            ("exr", ImageFormat::OpenExr, &float),
        ];
        for (extension, format, source) in cases {
            let path = folder.join(format!("sample.{extension}"));
            source.save_with_format(&path, format).unwrap_or_else(|error| panic!("{extension}: {error}"));
            let image = super::decode(&path, super::MapKind::Color).unwrap_or_else(|error| panic!("{extension}: {error}"));
            assert_eq!((image.width(), image.height()), (4, 2), "{extension}");
            assert_eq!(image.texture_descriptor.mip_level_count, 3, "{extension}");
            let ui = super::decode_ui(&path, false).unwrap_or_else(|error| panic!("{extension}: {error}"));
            assert_eq!((ui.width(), ui.height()), (4, 2), "{extension}");
        }
        let _ = std::fs::remove_dir_all(&folder);
    }

    fn image(width: u32, height: u32, format: super::TextureFormat, data: Vec<u8>) -> super::Image {
        super::Image::new(
            bevy::render::render_resource::Extent3d { width, height, depth_or_array_layers: 1 },
            bevy::render::render_resource::TextureDimension::D2,
            data,
            format,
            super::usages(),
        )
    }

    fn level(image: &super::Image, level: u32, texel: usize) -> &[u8] {
        let (width, height) = (image.width(), image.height());
        let start: usize = (0..level).map(|index| ((width >> index).max(1) * (height >> index).max(1)) as usize * texel).sum();
        let size = ((width >> level).max(1) * (height >> level).max(1)) as usize * texel;
        &image.data.as_ref().unwrap()[start..start + size]
    }

    #[test]
    fn mip_chains_cover_every_level_down_to_one_texel() {
        use super::{MapKind, TextureFormat, mip_bytes, mip_levels, with_mips};
        assert_eq!(mip_levels(1, 1), 1);
        assert_eq!(mip_levels(1024, 1024), 11);
        assert_eq!(mip_levels(5, 3), 3);
        assert_eq!(mip_levels(1024, 256), 11);
        assert_eq!(mip_bytes(4, 4, 4), (16 + 4 + 1) * 4);
        let full = 1024 * 1024 * 4;
        let chained = mip_bytes(1024, 1024, 4);
        assert!(chained > full && chained * 3 < full * 4 + 16, "{chained}");
        for (format, texel) in [(TextureFormat::Rgba8UnormSrgb, 4), (TextureFormat::Rgba8Unorm, 4), (TextureFormat::R8Unorm, 1), (TextureFormat::Rgba16Unorm, 8), (TextureFormat::Rgba32Float, 16)] {
            let mipped = with_mips(image(5, 3, format, vec![0u8; 5 * 3 * texel]), MapKind::Linear);
            assert_eq!(mipped.texture_descriptor.mip_level_count, 3, "{format:?}");
            assert_eq!(mipped.texture_descriptor.format, format);
            assert_eq!(mipped.data.as_ref().unwrap().len(), (15 + 2 + 1) * texel, "{format:?}");
        }
        let tall = with_mips(image(1, 8, TextureFormat::R8Unorm, (0..8).map(|value| value * 32).collect()), MapKind::Linear);
        assert_eq!(tall.texture_descriptor.mip_level_count, 4);
        assert_eq!(level(&tall, 1, 1), &[16, 80, 144, 208]);
        assert_eq!(level(&tall, 3, 1), &[112]);
        let single = with_mips(image(1, 1, TextureFormat::Rgba8Unorm, vec![1, 2, 3, 4]), MapKind::Color);
        assert_eq!(single.texture_descriptor.mip_level_count, 1);
        let unsupported = with_mips(image(4, 4, TextureFormat::Bgra8Unorm, vec![0; 64]), MapKind::Color);
        assert_eq!(unsupported.texture_descriptor.mip_level_count, 1);
    }

    #[test]
    fn color_mips_average_in_linear_light() {
        use super::{MapKind, TextureFormat, with_mips};
        let checker: Vec<u8> = (0..4).flat_map(|index| if index % 3 == 0 { [255, 255, 255, 255] } else { [0, 0, 0, 0] }).collect();
        let srgb = with_mips(image(2, 2, TextureFormat::Rgba8UnormSrgb, checker.clone()), MapKind::Color);
        assert_eq!(level(&srgb, 1, 4), &[188, 188, 188, 128]);
        let linear = with_mips(image(2, 2, TextureFormat::Rgba8Unorm, checker), MapKind::Linear);
        assert_eq!(level(&linear, 1, 4), &[128, 128, 128, 128]);
        for value in 0..=255u8 {
            assert_eq!(super::encode_srgb(super::SRGB_DECODE[value as usize]), value);
        }
    }

    #[test]
    fn normal_mips_are_renormalised() {
        use super::{MapKind, TextureFormat, with_mips};
        let encode = |x: f32, y: f32, z: f32| {
            let unit = bevy::math::Vec3::new(x, y, z).normalize();
            [((unit.x * 0.5 + 0.5) * 255.0).round() as u8, ((unit.y * 0.5 + 0.5) * 255.0).round() as u8, ((unit.z * 0.5 + 0.5) * 255.0).round() as u8, 200]
        };
        let texels: Vec<u8> = [encode(1.0, 0.0, 1.0), encode(-1.0, 0.0, 1.0), encode(0.0, 1.0, 1.0), encode(0.0, -1.0, 1.0)].concat();
        let normal = with_mips(image(2, 2, TextureFormat::Rgba8Unorm, texels.clone()), MapKind::Normal);
        let top = level(&normal, 1, 4);
        let decoded = bevy::math::Vec3::new(top[0] as f32, top[1] as f32, top[2] as f32) / 255.0 * 2.0 - bevy::math::Vec3::ONE;
        assert!((decoded.length() - 1.0).abs() < 0.02, "{decoded:?}");
        assert!(decoded.z > 0.99, "{decoded:?}");
        assert_eq!(top[3], 200);
        let plain = with_mips(image(2, 2, TextureFormat::Rgba8Unorm, texels), MapKind::Linear);
        let flat = level(&plain, 1, 4);
        let averaged = bevy::math::Vec3::new(flat[0] as f32, flat[1] as f32, flat[2] as f32) / 255.0 * 2.0 - bevy::math::Vec3::ONE;
        assert!(averaged.length() < 0.8, "{averaged:?}");
    }

    #[test]
    fn part_textures_sample_trilinear_and_anisotropic_but_gui_images_keep_one_level() {
        let folder = std::env::temp_dir().join(format!("shade-mips-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&folder).expect("folder");
        let path = folder.join("map.png");
        DynamicImage::ImageRgb8(RgbImage::from_pixel(64, 32, image::Rgb([10, 20, 30]))).save_with_format(&path, ImageFormat::Png).unwrap();
        let part = super::decode(&path, super::MapKind::Color).unwrap();
        assert_eq!(part.texture_descriptor.mip_level_count, 7);
        let super::ImageSampler::Descriptor(sampler) = &part.sampler else { panic!("part textures carry their own sampler") };
        assert_eq!(sampler.mipmap_filter, bevy::image::ImageFilterMode::Linear);
        assert_eq!(sampler.anisotropy_clamp, super::ANISOTROPY);
        let normal = super::decode(&path, super::MapKind::Normal).unwrap();
        assert_eq!(normal.texture_descriptor.format, super::TextureFormat::Rgba8Unorm);
        assert_eq!(normal.texture_descriptor.mip_level_count, 7);
        let ui = super::decode_ui(&path, false).unwrap();
        assert_eq!(ui.texture_descriptor.mip_level_count, 1);
        assert_eq!(ui.data.as_ref().unwrap().len(), 64 * 32 * 4);
        let _ = std::fs::remove_dir_all(&folder);
    }
}
