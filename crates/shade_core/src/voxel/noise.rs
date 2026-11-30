use bevy::math::{Vec2, Vec3};

fn hash(x: i32, y: i32, z: i32, seed: u32) -> f32 {
    let mut value = (x as u32).wrapping_mul(0x8da6_b343) ^ (y as u32).wrapping_mul(0xd816_3841) ^ (z as u32).wrapping_mul(0xcb1a_b31f) ^ seed.wrapping_mul(0x9e37_79b9);
    value ^= value >> 15;
    value = value.wrapping_mul(0x2c1b_3c6d);
    value ^= value >> 12;
    value = value.wrapping_mul(0x297a_2d39);
    value ^= value >> 15;
    (value & 0x00ff_ffff) as f32 / 16_777_215.0
}

fn fade(t: f32) -> f32 {
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

pub fn value3(point: Vec3, seed: u32) -> f32 {
    let base = point.floor();
    let (x, y, z) = (base.x as i32, base.y as i32, base.z as i32);
    let local = point - base;
    let (u, v, w) = (fade(local.x), fade(local.y), fade(local.z));
    let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;
    let x00 = lerp(hash(x, y, z, seed), hash(x + 1, y, z, seed), u);
    let x10 = lerp(hash(x, y + 1, z, seed), hash(x + 1, y + 1, z, seed), u);
    let x01 = lerp(hash(x, y, z + 1, seed), hash(x + 1, y, z + 1, seed), u);
    let x11 = lerp(hash(x, y + 1, z + 1, seed), hash(x + 1, y + 1, z + 1, seed), u);
    lerp(lerp(x00, x10, v), lerp(x01, x11, v), w)
}

pub fn fbm3(point: Vec3, octaves: u32, seed: u32) -> f32 {
    let mut total = 0.0;
    let mut amplitude = 0.5;
    let mut weight = 0.0;
    let mut position = point;
    for octave in 0..octaves.max(1) {
        total += value3(position, seed.wrapping_add(octave * 7919)) * amplitude;
        weight += amplitude;
        amplitude *= 0.5;
        position = position * 2.03 + Vec3::splat(17.1);
    }
    total / weight
}

pub fn fbm2(point: Vec2, octaves: u32, seed: u32) -> f32 {
    fbm3(Vec3::new(point.x, 0.37, point.y), octaves, seed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noise_is_bounded_and_deterministic() {
        for index in 0..200 {
            let point = Vec3::new(index as f32 * 0.37, index as f32 * -1.13, index as f32 * 0.71);
            let value = fbm3(point, 4, 9);
            assert!((0.0..=1.0).contains(&value));
            assert_eq!(value, fbm3(point, 4, 9));
        }
        assert_ne!(value3(Vec3::new(0.5, 0.5, 0.5), 1), value3(Vec3::new(0.5, 0.5, 0.5), 2));
    }
}
