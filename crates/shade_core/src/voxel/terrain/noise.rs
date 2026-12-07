#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NoiseKind {
    Perlin,
    Simplex,
    Value,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FractalKind {
    Fbm,
    Ridged,
    Billow,
    Turbulence,
}

#[inline]
pub fn hash3(x: i32, y: i32, z: i32, seed: u32) -> u32 {
    let mut value = seed.wrapping_mul(0x9e37_79b9) ^ (x as u32).wrapping_mul(0x8da6_b343) ^ (y as u32).wrapping_mul(0xd816_3841) ^ (z as u32).wrapping_mul(0xcb1a_b31f);
    value ^= value >> 15;
    value = value.wrapping_mul(0x2c1b_3c6d);
    value ^= value >> 12;
    value = value.wrapping_mul(0x297a_2d39);
    value ^= value >> 15;
    value
}

#[inline]
pub fn unit(hash: u32) -> f32 {
    (hash & 0x00ff_ffff) as f32 / 16_777_215.0
}

pub fn mix_seed(a: u32, b: u32) -> u32 {
    hash3(a as i32, b as i32, 0x51ed_270b, 0x2545_f491) & 0x00ff_ffff
}

#[inline]
fn fade(t: f32) -> f32 {
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

#[inline]
fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

#[inline]
fn grad3(hash: u32, x: f32, y: f32, z: f32) -> f32 {
    match hash & 15 {
        0 | 12 => x + y,
        1 | 13 => -x + y,
        2 => x - y,
        3 => -x - y,
        4 => x + z,
        5 => -x + z,
        6 => x - z,
        7 => -x - z,
        8 => y + z,
        9 | 14 => -y + z,
        10 => y - z,
        _ => -y - z,
    }
}

#[inline]
fn grad2(hash: u32, x: f32, y: f32) -> f32 {
    match hash & 7 {
        0 => x + y,
        1 => -x + y,
        2 => x - y,
        3 => -x - y,
        4 => x * 1.414_213_5,
        5 => -x * 1.414_213_5,
        6 => y * 1.414_213_5,
        _ => -y * 1.414_213_5,
    }
}

pub fn perlin2(x: f32, y: f32, seed: u32) -> f32 {
    let (fx, fy) = (x.floor(), y.floor());
    let (ix, iy) = (fx as i32, fy as i32);
    let (dx, dy) = (x - fx, y - fy);
    let (u, v) = (fade(dx), fade(dy));
    let a = grad2(hash3(ix, iy, 0, seed), dx, dy);
    let b = grad2(hash3(ix + 1, iy, 0, seed), dx - 1.0, dy);
    let c = grad2(hash3(ix, iy + 1, 0, seed), dx, dy - 1.0);
    let d = grad2(hash3(ix + 1, iy + 1, 0, seed), dx - 1.0, dy - 1.0);
    (lerp(lerp(a, b, u), lerp(c, d, u), v) * 0.95).clamp(-1.0, 1.0)
}

pub fn perlin3(x: f32, y: f32, z: f32, seed: u32) -> f32 {
    let (fx, fy, fz) = (x.floor(), y.floor(), z.floor());
    let (ix, iy, iz) = (fx as i32, fy as i32, fz as i32);
    let (dx, dy, dz) = (x - fx, y - fy, z - fz);
    let (u, v, w) = (fade(dx), fade(dy), fade(dz));
    let corner = |i: i32, j: i32, k: i32| grad3(hash3(ix + i, iy + j, iz + k, seed), dx - i as f32, dy - j as f32, dz - k as f32);
    let x00 = lerp(corner(0, 0, 0), corner(1, 0, 0), u);
    let x10 = lerp(corner(0, 1, 0), corner(1, 1, 0), u);
    let x01 = lerp(corner(0, 0, 1), corner(1, 0, 1), u);
    let x11 = lerp(corner(0, 1, 1), corner(1, 1, 1), u);
    (lerp(lerp(x00, x10, v), lerp(x01, x11, v), w) * 0.95).clamp(-1.0, 1.0)
}

pub fn value2(x: f32, y: f32, seed: u32) -> f32 {
    let (fx, fy) = (x.floor(), y.floor());
    let (ix, iy) = (fx as i32, fy as i32);
    let (u, v) = (fade(x - fx), fade(y - fy));
    let at = |i: i32, j: i32| unit(hash3(ix + i, iy + j, 0, seed)) * 2.0 - 1.0;
    lerp(lerp(at(0, 0), at(1, 0), u), lerp(at(0, 1), at(1, 1), u), v)
}

pub fn value3(x: f32, y: f32, z: f32, seed: u32) -> f32 {
    let (fx, fy, fz) = (x.floor(), y.floor(), z.floor());
    let (ix, iy, iz) = (fx as i32, fy as i32, fz as i32);
    let (u, v, w) = (fade(x - fx), fade(y - fy), fade(z - fz));
    let at = |i: i32, j: i32, k: i32| unit(hash3(ix + i, iy + j, iz + k, seed)) * 2.0 - 1.0;
    let x00 = lerp(at(0, 0, 0), at(1, 0, 0), u);
    let x10 = lerp(at(0, 1, 0), at(1, 1, 0), u);
    let x01 = lerp(at(0, 0, 1), at(1, 0, 1), u);
    let x11 = lerp(at(0, 1, 1), at(1, 1, 1), u);
    lerp(lerp(x00, x10, v), lerp(x01, x11, v), w)
}

const F2: f32 = 0.366_025_42;
const G2: f32 = 0.211_324_87;
const F3: f32 = 1.0 / 3.0;
const G3: f32 = 1.0 / 6.0;

pub fn simplex2(x: f32, y: f32, seed: u32) -> f32 {
    let skew = (x + y) * F2;
    let (i, j) = ((x + skew).floor(), (y + skew).floor());
    let unskew = (i + j) * G2;
    let (x0, y0) = (x - (i - unskew), y - (j - unskew));
    let (i1, j1) = if x0 > y0 { (1, 0) } else { (0, 1) };
    let (x1, y1) = (x0 - i1 as f32 + G2, y0 - j1 as f32 + G2);
    let (x2, y2) = (x0 - 1.0 + 2.0 * G2, y0 - 1.0 + 2.0 * G2);
    let (ii, jj) = (i as i32, j as i32);
    let corner = |dx: f32, dy: f32, hash: u32| {
        let t = 0.5 - dx * dx - dy * dy;
        if t <= 0.0 {
            0.0
        } else {
            let t2 = t * t;
            t2 * t2 * grad2(hash, dx, dy)
        }
    };
    let n = corner(x0, y0, hash3(ii, jj, 0, seed)) + corner(x1, y1, hash3(ii + i1, jj + j1, 0, seed)) + corner(x2, y2, hash3(ii + 1, jj + 1, 0, seed));
    (n * 70.0).clamp(-1.0, 1.0)
}

pub fn simplex3(x: f32, y: f32, z: f32, seed: u32) -> f32 {
    let skew = (x + y + z) * F3;
    let (i, j, k) = ((x + skew).floor(), (y + skew).floor(), (z + skew).floor());
    let unskew = (i + j + k) * G3;
    let (x0, y0, z0) = (x - (i - unskew), y - (j - unskew), z - (k - unskew));
    let (i1, j1, k1, i2, j2, k2) = if x0 >= y0 {
        if y0 >= z0 {
            (1, 0, 0, 1, 1, 0)
        } else if x0 >= z0 {
            (1, 0, 0, 1, 0, 1)
        } else {
            (0, 0, 1, 1, 0, 1)
        }
    } else if y0 < z0 {
        (0, 0, 1, 0, 1, 1)
    } else if x0 < z0 {
        (0, 1, 0, 0, 1, 1)
    } else {
        (0, 1, 0, 1, 1, 0)
    };
    let (ii, jj, kk) = (i as i32, j as i32, k as i32);
    let corner = |dx: f32, dy: f32, dz: f32, hash: u32| {
        let t = 0.6 - dx * dx - dy * dy - dz * dz;
        if t <= 0.0 {
            0.0
        } else {
            let t2 = t * t;
            t2 * t2 * grad3(hash, dx, dy, dz)
        }
    };
    let n = corner(x0, y0, z0, hash3(ii, jj, kk, seed))
        + corner(x0 - i1 as f32 + G3, y0 - j1 as f32 + G3, z0 - k1 as f32 + G3, hash3(ii + i1, jj + j1, kk + k1, seed))
        + corner(x0 - i2 as f32 + 2.0 * G3, y0 - j2 as f32 + 2.0 * G3, z0 - k2 as f32 + 2.0 * G3, hash3(ii + i2, jj + j2, kk + k2, seed))
        + corner(x0 - 1.0 + 3.0 * G3, y0 - 1.0 + 3.0 * G3, z0 - 1.0 + 3.0 * G3, hash3(ii + 1, jj + 1, kk + 1, seed));
    (n * 32.0).clamp(-1.0, 1.0)
}

#[inline]
pub fn base(kind: NoiseKind, dims3: bool, x: f32, y: f32, z: f32, seed: u32) -> f32 {
    match (kind, dims3) {
        (NoiseKind::Perlin, false) => perlin2(x, z, seed),
        (NoiseKind::Perlin, true) => perlin3(x, y, z, seed),
        (NoiseKind::Simplex, false) => simplex2(x, z, seed),
        (NoiseKind::Simplex, true) => simplex3(x, y, z, seed),
        (NoiseKind::Value, false) => value2(x, z, seed),
        (NoiseKind::Value, true) => value3(x, y, z, seed),
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Octaves {
    pub count: u32,
    pub lacunarity: f32,
    pub gain: f32,
    pub sharpness: f32,
}

pub const MAX_OCTAVES: u32 = 12;

pub fn fractal(kind: FractalKind, noise: NoiseKind, dims3: bool, x: f32, y: f32, z: f32, seed: u32, octaves: Octaves) -> f32 {
    let mut total = 0.0;
    let mut amplitude = 1.0;
    let mut norm = 0.0;
    let mut frequency = 1.0;
    let mut weight = 1.0;
    for octave in 0..octaves.count.clamp(1, MAX_OCTAVES) {
        let shift = octave as f32 * 19.19;
        let value = base(noise, dims3, x * frequency + shift, y * frequency + shift * 0.7, z * frequency - shift, seed.wrapping_add(octave * 1013));
        match kind {
            FractalKind::Fbm => total += value * amplitude,
            FractalKind::Billow => total += (value.abs() * 2.0 - 1.0) * amplitude,
            FractalKind::Turbulence => total += value.abs() * amplitude,
            FractalKind::Ridged => {
                let ridge = 1.0 - value.abs();
                let shaped = if octaves.sharpness == 2.0 { ridge * ridge } else { ridge.max(0.0).powf(octaves.sharpness.max(0.1)) };
                let signal = shaped * weight;
                weight = (signal * 2.0).clamp(0.0, 1.0);
                total += signal * amplitude;
            }
        }
        norm += amplitude;
        amplitude *= octaves.gain;
        frequency *= octaves.lacunarity;
    }
    if norm <= 0.0 { 0.0 } else { total / norm }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Cells {
    pub f1: f32,
    pub f2: f32,
    pub nearest: u32,
    pub second: u32,
}

pub fn worley2(x: f32, z: f32, seed: u32, jitter: f32) -> Cells {
    let (fx, fz) = (x.floor(), z.floor());
    let (ix, iz) = (fx as i32, fz as i32);
    let mut cells = Cells { f1: f32::MAX, f2: f32::MAX, nearest: 0, second: 0 };
    for j in -1..=1 {
        for i in -1..=1 {
            let hash = hash3(ix + i, iz + j, 0, seed);
            let px = (ix + i) as f32 + 0.5 + (unit(hash) - 0.5) * jitter;
            let pz = (iz + j) as f32 + 0.5 + (unit(hash.rotate_left(11) ^ 0x68e3_1da4) - 0.5) * jitter;
            let distance = ((px - x) * (px - x) + (pz - z) * (pz - z)).sqrt();
            if distance < cells.f1 {
                cells.f2 = cells.f1;
                cells.second = cells.nearest;
                cells.f1 = distance;
                cells.nearest = hash;
            } else if distance < cells.f2 {
                cells.f2 = distance;
                cells.second = hash;
            }
        }
    }
    cells
}

pub fn worley3(x: f32, y: f32, z: f32, seed: u32, jitter: f32) -> Cells {
    let (fx, fy, fz) = (x.floor(), y.floor(), z.floor());
    let (ix, iy, iz) = (fx as i32, fy as i32, fz as i32);
    let mut cells = Cells { f1: f32::MAX, f2: f32::MAX, nearest: 0, second: 0 };
    for k in -1..=1 {
        for j in -1..=1 {
            for i in -1..=1 {
                let hash = hash3(ix + i, iy + j, iz + k, seed);
                let px = (ix + i) as f32 + 0.5 + (unit(hash) - 0.5) * jitter;
                let py = (iy + j) as f32 + 0.5 + (unit(hash.rotate_left(7) ^ 0x1b87_3593) - 0.5) * jitter;
                let pz = (iz + k) as f32 + 0.5 + (unit(hash.rotate_left(19) ^ 0xcc9e_2d51) - 0.5) * jitter;
                let distance = ((px - x) * (px - x) + (py - y) * (py - y) + (pz - z) * (pz - z)).sqrt();
                if distance < cells.f1 {
                    cells.f2 = cells.f1;
                    cells.second = cells.nearest;
                    cells.f1 = distance;
                    cells.nearest = hash;
                } else if distance < cells.f2 {
                    cells.f2 = distance;
                    cells.second = hash;
                }
            }
        }
    }
    cells
}

pub fn white(x: f32, y: f32, z: f32, seed: u32) -> f32 {
    unit(hash3(x.to_bits() as i32, y.to_bits() as i32, z.to_bits() as i32, seed))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noises_are_bounded_seeded_and_continuous() {
        let mut spread = [(f32::MAX, f32::MIN); 6];
        for index in 0..4000 {
            let (x, y, z) = (index as f32 * 0.137 - 40.0, (index % 97) as f32 * 0.211, index as f32 * -0.071 + 3.0);
            let values = [perlin2(x, z, 3), perlin3(x, y, z, 3), simplex2(x, z, 3), simplex3(x, y, z, 3), value2(x, z, 3), value3(x, y, z, 3)];
            for (slot, value) in values.iter().enumerate() {
                assert!((-1.0..=1.0).contains(value), "noise {slot} out of range: {value}");
                spread[slot] = (spread[slot].0.min(*value), spread[slot].1.max(*value));
            }
            let near = perlin3(x + 0.001, y, z, 3);
            assert!((near - values[1]).abs() < 0.02);
        }
        for (slot, (low, high)) in spread.iter().enumerate() {
            assert!(*low < -0.35 && *high > 0.35, "noise {slot} uses its range: {low}..{high}");
        }
        assert_ne!(perlin3(0.3, 0.6, 0.9, 1), perlin3(0.3, 0.6, 0.9, 2));
        assert_eq!(simplex3(1.3, 2.6, 0.9, 5), simplex3(1.3, 2.6, 0.9, 5));
        let cells = worley2(3.4, 7.7, 9, 1.0);
        assert!(cells.f1 <= cells.f2 && cells.f1 < 1.5);
        let octaves = Octaves { count: 5, lacunarity: 2.0, gain: 0.5, sharpness: 2.0 };
        for kind in [FractalKind::Fbm, FractalKind::Ridged, FractalKind::Billow, FractalKind::Turbulence] {
            let value = fractal(kind, NoiseKind::Perlin, false, 1.7, 0.0, -4.2, 4, octaves);
            assert!((-1.0..=1.0).contains(&value), "{kind:?} {value}");
        }
    }
}
