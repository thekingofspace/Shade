use bevy::asset::RenderAssetUsages;
use bevy::image::{Image, ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
use bevy::math::{IVec3, Vec3};
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use rayon::prelude::*;

pub const SHAPE_SIZE: u32 = 64;
pub const DETAIL_SIZE: u32 = 32;
pub const WEATHER_SIZE: u32 = 256;

fn hash(x: i32, y: i32, z: i32, seed: u32) -> u32 {
    let mut h = seed ^ 0x9e37_79b9;
    for value in [x as u32, y as u32, z as u32] {
        h ^= value.wrapping_mul(0x85eb_ca6b);
        h = h.rotate_left(13).wrapping_mul(0xc2b2_ae35);
        h ^= h >> 16;
    }
    h = h.wrapping_mul(0x27d4_eb2d);
    h ^ (h >> 15)
}

fn unit(value: u32) -> f32 {
    (value >> 8) as f32 / (1u32 << 24) as f32
}

fn wrap(cell: IVec3, period: i32) -> IVec3 {
    IVec3::new(cell.x.rem_euclid(period), cell.y.rem_euclid(period), cell.z.rem_euclid(period))
}

pub fn worley(point: Vec3, period: i32, seed: u32) -> f32 {
    let cell = point.floor();
    let base = IVec3::new(cell.x as i32, cell.y as i32, cell.z as i32);
    let mut nearest = f32::MAX;
    for z in -1..=1 {
        for y in -1..=1 {
            for x in -1..=1 {
                let neighbour = base + IVec3::new(x, y, z);
                let wrapped = wrap(neighbour, period);
                let jitter = Vec3::new(
                    unit(hash(wrapped.x, wrapped.y, wrapped.z, seed)),
                    unit(hash(wrapped.x, wrapped.y, wrapped.z, seed ^ 0x68e3_1da4)),
                    unit(hash(wrapped.x, wrapped.y, wrapped.z, seed ^ 0xb529_7a4d)),
                );
                let feature = neighbour.as_vec3() + jitter;
                nearest = nearest.min(feature.distance_squared(point));
            }
        }
    }
    1.0 - nearest.sqrt().clamp(0.0, 1.0)
}

fn gradient(cell: IVec3, period: i32, seed: u32) -> Vec3 {
    let wrapped = wrap(cell, period);
    match hash(wrapped.x, wrapped.y, wrapped.z, seed) % 12 {
        0 => Vec3::new(1.0, 1.0, 0.0),
        1 => Vec3::new(-1.0, 1.0, 0.0),
        2 => Vec3::new(1.0, -1.0, 0.0),
        3 => Vec3::new(-1.0, -1.0, 0.0),
        4 => Vec3::new(1.0, 0.0, 1.0),
        5 => Vec3::new(-1.0, 0.0, 1.0),
        6 => Vec3::new(1.0, 0.0, -1.0),
        7 => Vec3::new(-1.0, 0.0, -1.0),
        8 => Vec3::new(0.0, 1.0, 1.0),
        9 => Vec3::new(0.0, -1.0, 1.0),
        10 => Vec3::new(0.0, 1.0, -1.0),
        _ => Vec3::new(0.0, -1.0, -1.0),
    }
}

fn fade(t: f32) -> f32 {
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

pub fn perlin(point: Vec3, period: i32, seed: u32) -> f32 {
    let cell = point.floor();
    let base = IVec3::new(cell.x as i32, cell.y as i32, cell.z as i32);
    let local = point - cell;
    let blend = Vec3::new(fade(local.x), fade(local.y), fade(local.z));
    let corner = |x: i32, y: i32, z: i32| {
        let offset = IVec3::new(x, y, z);
        gradient(base + offset, period, seed).dot(local - offset.as_vec3())
    };
    let x00 = corner(0, 0, 0) + (corner(1, 0, 0) - corner(0, 0, 0)) * blend.x;
    let x10 = corner(0, 1, 0) + (corner(1, 1, 0) - corner(0, 1, 0)) * blend.x;
    let x01 = corner(0, 0, 1) + (corner(1, 0, 1) - corner(0, 0, 1)) * blend.x;
    let x11 = corner(0, 1, 1) + (corner(1, 1, 1) - corner(0, 1, 1)) * blend.x;
    let y0 = x00 + (x10 - x00) * blend.y;
    let y1 = x01 + (x11 - x01) * blend.y;
    y0 + (y1 - y0) * blend.z
}

pub fn perlin_fbm(uv: Vec3, frequency: i32, octaves: u32, seed: u32) -> f32 {
    let mut total = 0.0;
    let mut amplitude = 1.0;
    let mut weight = 0.0;
    let mut period = frequency;
    for octave in 0..octaves {
        total += perlin(uv * period as f32, period, seed.wrapping_add(octave)) * amplitude;
        weight += amplitude;
        amplitude *= 0.5;
        period *= 2;
    }
    (total / weight * 0.5 + 0.5).clamp(0.0, 1.0)
}

pub fn worley_fbm(uv: Vec3, frequency: i32, seed: u32) -> f32 {
    worley(uv * frequency as f32, frequency, seed) * 0.625
        + worley(uv * (frequency * 2) as f32, frequency * 2, seed ^ 0x51ed_270b) * 0.25
        + worley(uv * (frequency * 4) as f32, frequency * 4, seed ^ 0x2545_f491) * 0.125
}

fn remap(value: f32, low: f32, high: f32, new_low: f32, new_high: f32) -> f32 {
    new_low + (value - low) / (high - low).max(1e-5) * (new_high - new_low)
}

fn byte(value: f32) -> u8 {
    (value.clamp(0.0, 1.0) * 255.0).round() as u8
}

fn texel_uv(index: u32, size: u32, depth: u32) -> Vec3 {
    let x = index % size;
    let y = (index / size) % size;
    let z = if depth > 1 { index / (size * size) } else { 0 };
    (Vec3::new(x as f32, y as f32, z as f32) + 0.5) / size as f32
}

pub fn shape_sample(uv: Vec3) -> f32 {
    let perlin = perlin_fbm(uv, 4, 6, 11);
    let billow = (perlin * 2.0 - 1.0).abs();
    let cells = worley_fbm(uv, 4, 23);
    let perlin_worley = remap(1.0 - billow, 0.0, 1.0, cells, 1.0);
    let erosion = worley_fbm(uv, 8, 37) * 0.625 + worley_fbm(uv, 16, 41) * 0.375;
    remap(perlin_worley, erosion - 1.0, 1.0, 0.0, 1.0)
}

fn shape() -> Vec<u8> {
    let samples: Vec<f32> = (0..SHAPE_SIZE * SHAPE_SIZE * SHAPE_SIZE).into_par_iter().map(|index| shape_sample(texel_uv(index, SHAPE_SIZE, SHAPE_SIZE))).collect();
    equalize(&samples).into_iter().map(byte).collect()
}

pub fn detail_texel(uv: Vec3) -> [u8; 4] {
    [byte(worley_fbm(uv, 2, 53)), byte(worley_fbm(uv, 4, 59)), byte(worley_fbm(uv, 8, 61)), 255]
}

pub fn weather_sample(uv: Vec3) -> [f32; 2] {
    let flat = Vec3::new(uv.x, uv.y, 0.37);
    let broad = perlin_fbm(flat, 6, 4, 71);
    let cells = worley_fbm(flat, 8, 73);
    let coverage = broad * 0.6 + cells * 0.4;
    let towering = perlin_fbm(flat, 5, 3, 79);
    [coverage, towering]
}

pub fn equalize(values: &[f32]) -> Vec<f32> {
    let mut order: Vec<usize> = (0..values.len()).collect();
    order.sort_by(|a, b| values[*a].total_cmp(&values[*b]));
    let mut ranks = vec![0.0; values.len()];
    let count = values.len().max(1) as f32;
    for (rank, index) in order.into_iter().enumerate() {
        ranks[index] = (rank as f32 + 0.5) / count;
    }
    ranks
}

fn weather() -> Vec<u8> {
    let samples: Vec<[f32; 2]> = (0..WEATHER_SIZE * WEATHER_SIZE).into_par_iter().map(|index| weather_sample(texel_uv(index, WEATHER_SIZE, 1))).collect();
    let coverage = equalize(&samples.iter().map(|sample| sample[0]).collect::<Vec<_>>());
    coverage.iter().zip(&samples).flat_map(|(coverage, sample)| [byte(*coverage), byte(sample[1]), 0, 255]).collect()
}

fn generate(size: u32, depth: u32, texel: fn(Vec3) -> [u8; 4]) -> Vec<u8> {
    (0..size * size * depth).into_par_iter().flat_map_iter(|index| texel(texel_uv(index, size, depth))).collect()
}

fn image(size: u32, depth: u32, data: Vec<u8>, format: TextureFormat) -> Image {
    let dimension = if depth > 1 { TextureDimension::D3 } else { TextureDimension::D2 };
    let mut image = Image::new(
        Extent3d { width: size, height: size, depth_or_array_layers: depth },
        dimension,
        data,
        format,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        address_mode_w: ImageAddressMode::Repeat,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        ..ImageSamplerDescriptor::default()
    });
    image
}

pub struct CloudNoiseImages {
    pub shape: Image,
    pub detail: Image,
    pub weather: Image,
}

pub fn build() -> CloudNoiseImages {
    CloudNoiseImages {
        shape: image(SHAPE_SIZE, SHAPE_SIZE, shape(), TextureFormat::R8Unorm),
        detail: image(DETAIL_SIZE, DETAIL_SIZE, generate(DETAIL_SIZE, DETAIL_SIZE, detail_texel), TextureFormat::Rgba8Unorm),
        weather: image(WEATHER_SIZE, 1, weather(), TextureFormat::Rgba8Unorm),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noise_tiles_across_its_period() {
        let point = Vec3::new(0.3, 2.7, 1.1);
        for period in [2, 4, 8] {
            let shift = Vec3::new(period as f32, 0.0, period as f32);
            assert!((worley(point, period, 3) - worley(point + shift, period, 3)).abs() < 1e-5);
            assert!((perlin(point, period, 3) - perlin(point + shift, period, 3)).abs() < 1e-5);
        }
        let edge = Vec3::new(0.999, 0.5, 0.25);
        let wrapped = Vec3::new(-0.001, 0.5, 0.25);
        assert!((worley_fbm(edge, 4, 9) - worley_fbm(wrapped, 4, 9)).abs() < 0.02);
    }

    #[test]
    fn noise_stays_in_range_and_varies() {
        let samples: Vec<f32> = (0..200).map(|index| perlin_fbm(texel_uv(index * 37, 16, 16), 4, 4, 5)).collect();
        assert!(samples.iter().all(|value| (0.0..=1.0).contains(value)));
        let spread = samples.iter().cloned().fold(f32::MIN, f32::max) - samples.iter().cloned().fold(f32::MAX, f32::min);
        assert!(spread > 0.2);
        let texel = shape_sample(Vec3::splat(0.4));
        assert_eq!(texel, shape_sample(Vec3::splat(0.4)));
        assert_eq!(texel_uv(16 * 16 + 17, 16, 16), (Vec3::new(1.0, 1.0, 1.0) + 0.5) / 16.0);
    }

    #[test]
    fn weather_coverage_is_spread_evenly() {
        let samples: Vec<f32> = (0..1024).map(|index| weather_sample(texel_uv(index, 32, 1))[0]).collect();
        let ranks = equalize(&samples);
        for cover in [0.1f32, 0.5, 0.9] {
            let cloudy = ranks.iter().filter(|rank| **rank > 1.0 - cover).count() as f32 / ranks.len() as f32;
            assert!((cloudy - cover).abs() < 0.01);
        }
        let brightest = samples.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1)).unwrap().0;
        assert!(ranks[brightest] > 0.99);
    }
}
