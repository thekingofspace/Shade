use std::sync::Arc;

use bevy::math::{IVec3, Vec2, Vec3};

use super::noise::{self, FractalKind, NoiseKind, Octaves};
use super::plan::{CompareOp, Domain, FAR, MaskMode, NONE_ID, Op, ParamKind, REG_X, REG_Y, REG_Z, Scalar, TerrainPlan};
use super::region::RegionCache;
use crate::voxel::field::{BLOCK, BLOCK_VOLUME, Block, LIMIT};

pub const COLUMNS: usize = (BLOCK * BLOCK) as usize;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Space {
    pub origin: Vec3,
    pub cos: f32,
    pub sin: f32,
}

impl Default for Space {
    fn default() -> Self {
        Self { origin: Vec3::ZERO, cos: 1.0, sin: 0.0 }
    }
}

impl Space {
    pub fn new(origin: Vec3, right: Vec3) -> Self {
        let flat = Vec2::new(right.x, right.z).try_normalize().unwrap_or(Vec2::X);
        Self { origin, cos: flat.x, sin: -flat.y }
    }

    pub fn local(&self, world: Vec3) -> Vec3 {
        let d = world - self.origin;
        Vec3::new(self.cos * d.x - self.sin * d.z, d.y, self.sin * d.x + self.cos * d.z)
    }

    pub fn world(&self, local: Vec3) -> Vec3 {
        Vec3::new(self.cos * local.x + self.sin * local.z, local.y, -self.sin * local.x + self.cos * local.z) + self.origin
    }
}

#[derive(Clone, Debug)]
pub struct HeightImage {
    pub width: usize,
    pub height: usize,
    pub values: Vec<f32>,
}

impl HeightImage {
    pub fn decode(bytes: &[u8], channel: u8) -> Result<Self, String> {
        let image = image::load_from_memory(bytes).map_err(|error| error.to_string())?.to_rgba32f();
        let (width, height) = (image.width() as usize, image.height() as usize);
        let values = image
            .pixels()
            .map(|pixel| {
                let [r, g, b, a] = pixel.0;
                match channel {
                    1 => r,
                    2 => g,
                    3 => b,
                    4 => a,
                    _ => 0.2126 * r + 0.7152 * g + 0.0722 * b,
                }
            })
            .collect();
        Ok(Self { width, height, values })
    }

    fn at(&self, x: i64, y: i64, repeat: bool) -> f32 {
        let (w, h) = (self.width as i64, self.height as i64);
        let (x, y) = if repeat { (x.rem_euclid(w), y.rem_euclid(h)) } else { (x.clamp(0, w - 1), y.clamp(0, h - 1)) };
        self.values[(y * w + x) as usize]
    }

    pub fn sample(&self, u: f32, v: f32, repeat: bool) -> f32 {
        if self.width == 0 || self.height == 0 || !u.is_finite() || !v.is_finite() {
            return 0.0;
        }
        let x = u * self.width as f32 - 0.5;
        let y = v * self.height as f32 - 0.5;
        let (fx, fy) = (x.floor(), y.floor());
        let (tx, ty) = (x - fx, y - fy);
        let (ix, iy) = (fx as i64, fy as i64);
        let a = self.at(ix, iy, repeat) * (1.0 - tx) + self.at(ix + 1, iy, repeat) * tx;
        let b = self.at(ix, iy + 1, repeat) * (1.0 - tx) + self.at(ix + 1, iy + 1, repeat) * tx;
        a * (1.0 - ty) + b * ty
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum ParamValue {
    #[default]
    Unset,
    Values([f32; 3]),
    Material(String),
}

pub struct PlanInstance {
    pub plan: Arc<TerrainPlan>,
    pub uniforms: Vec<f32>,
    pub params: Vec<Option<[f32; 3]>>,
    pub extra_materials: Vec<String>,
    pub seed: u32,
    pub space: Space,
    pub images: Vec<Option<Arc<HeightImage>>>,
    pub regions: Vec<RegionCache>,
}

pub fn seed_value(seed: i32) -> u32 {
    noise::mix_seed(seed as u32, 0x5eed)
}

impl PlanInstance {
    pub fn new(plan: Arc<TerrainPlan>, seed: i32, overrides: &[(String, ParamValue)], space: Space, load_image: impl Fn(&str) -> Option<Arc<HeightImage>>) -> Self {
        let mut extra_materials = Vec::new();
        let params = plan
            .parameters
            .iter()
            .map(|parameter| {
                let value = overrides.iter().rev().find(|(name, _)| *name == parameter.name).map(|(_, value)| value)?;
                match (parameter.kind, value) {
                    (ParamKind::Material, ParamValue::Material(name)) => {
                        let index = match plan.materials.iter().position(|material| material.name == *name && !name.is_empty()) {
                            Some(index) => index,
                            None => {
                                extra_materials.push(name.clone());
                                plan.materials.len() + extra_materials.len() - 1
                            }
                        };
                        Some([index as f32, 0.0, 0.0])
                    }
                    (ParamKind::Material, _) => None,
                    (_, ParamValue::Values(values)) => Some(*values),
                    _ => None,
                }
            })
            .collect();
        let images = plan.images.iter().map(|image| if image.path.is_empty() { None } else { load_image(&image.path) }).collect();
        let regions = plan.regions.iter().map(|_| RegionCache::default()).collect();
        let mut instance = Self { uniforms: vec![0.0; plan.register_count()], params, extra_materials, seed: seed_value(seed), space, images, regions, plan };
        instance.run_uniforms();
        instance
    }

    fn run_uniforms(&mut self) {
        let plan = self.plan.clone();
        let mut values: Vec<f32> = Vec::with_capacity(16);
        let mut out = [0.0f32];
        for index in &plan.uniform_program {
            let inst = &plan.instructions[*index as usize];
            values.clear();
            values.extend(inst.args.iter().map(|arg| self.scalar(*arg)));
            let slices: Vec<&[f32]> = values.iter().map(std::slice::from_ref).collect();
            kernel(inst.op, &slices, &mut out, self);
            self.uniforms[inst.out as usize] = out[0];
        }
    }

    pub fn scalar(&self, scalar: Scalar) -> f32 {
        match scalar {
            Scalar::Const(value) => value,
            Scalar::Reg(reg) => self.uniforms[reg as usize],
        }
    }

    pub fn vector(&self, values: [Scalar; 3]) -> [f32; 3] {
        values.map(|value| self.scalar(value))
    }

    pub fn material_count(&self) -> usize {
        self.plan.materials.len() + self.extra_materials.len()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout {
    Block,
    Points,
}

#[derive(Clone, Copy, Debug)]
pub struct Batch {
    pub n_col: usize,
    pub n_vox: usize,
    pub layout: Layout,
}

impl Batch {
    pub fn block() -> Self {
        Self { n_col: COLUMNS, n_vox: BLOCK_VOLUME, layout: Layout::Block }
    }

    pub fn points(count: usize) -> Self {
        Self { n_col: count, n_vox: count, layout: Layout::Points }
    }

    #[inline]
    pub fn column_of(&self, index: usize) -> usize {
        match self.layout {
            Layout::Block => index & (COLUMNS - 1),
            Layout::Points => index,
        }
    }

    fn size(&self, domain: Domain) -> usize {
        match domain {
            Domain::Uniform => 1,
            Domain::Column => self.n_col,
            Domain::Voxel => self.n_vox,
        }
    }
}

#[derive(Default)]
pub struct Scratch {
    pub regs: Vec<Vec<f32>>,
    tmps: Vec<Vec<f32>>,
}

impl Scratch {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn prepare(&mut self, registers: usize) {
        if self.regs.len() < registers {
            self.regs.resize_with(registers, Vec::new);
        }
    }

    pub fn set(&mut self, reg: u32, values: impl Iterator<Item = f32>) {
        let target = &mut self.regs[reg as usize];
        target.clear();
        target.extend(values);
    }

    pub fn read(&self, instance: &PlanInstance, batch: &Batch, scalar: Scalar, index: usize) -> f32 {
        match scalar {
            Scalar::Const(value) => value,
            Scalar::Reg(reg) => match instance.plan.domains[reg as usize] {
                Domain::Uniform => instance.uniforms[reg as usize],
                Domain::Column => self.regs[reg as usize][batch.column_of(index)],
                Domain::Voxel => self.regs[reg as usize][index],
            },
        }
    }
}

pub fn run_program(instance: &PlanInstance, program: &[u32], batch: &Batch, scratch: &mut Scratch) {
    let plan = &instance.plan;
    scratch.prepare(plan.register_count());
    for index in program {
        let inst = &plan.instructions[*index as usize];
        let n = batch.size(inst.domain);
        let mut out = std::mem::take(&mut scratch.regs[inst.out as usize]);
        out.clear();
        out.resize(n, 0.0);
        if scratch.tmps.len() < inst.args.len() {
            scratch.tmps.resize_with(inst.args.len(), Vec::new);
        }
        for (slot, arg) in inst.args.iter().enumerate() {
            let fill = match *arg {
                Scalar::Const(value) => Some(Fill::Value(value)),
                Scalar::Reg(reg) => match plan.domains[reg as usize] {
                    Domain::Uniform => Some(Fill::Value(instance.uniforms[reg as usize])),
                    Domain::Column if inst.domain == Domain::Voxel && batch.layout == Layout::Block => Some(Fill::Broadcast(reg)),
                    _ => None,
                },
            };
            match fill {
                Some(Fill::Value(value)) => {
                    let tmp = &mut scratch.tmps[slot];
                    tmp.clear();
                    tmp.resize(n, value);
                }
                Some(Fill::Broadcast(reg)) => {
                    let source = std::mem::take(&mut scratch.regs[reg as usize]);
                    let tmp = &mut scratch.tmps[slot];
                    tmp.clear();
                    tmp.extend((0..n).map(|i| source[i & (COLUMNS - 1)]));
                    scratch.regs[reg as usize] = source;
                }
                None => {}
            }
        }
        {
            let mut slices: Vec<&[f32]> = Vec::with_capacity(inst.args.len());
            for (slot, arg) in inst.args.iter().enumerate() {
                let direct = match *arg {
                    Scalar::Reg(reg) => {
                        let domain = plan.domains[reg as usize];
                        domain != Domain::Uniform && !(domain == Domain::Column && inst.domain == Domain::Voxel && batch.layout == Layout::Block)
                    }
                    Scalar::Const(_) => false,
                };
                let slice = match (*arg, direct) {
                    (Scalar::Reg(reg), true) => &scratch.regs[reg as usize][..n],
                    _ => &scratch.tmps[slot][..n],
                };
                slices.push(slice);
            }
            kernel(inst.op, &slices, &mut out, instance);
        }
        scratch.regs[inst.out as usize] = out;
    }
}

enum Fill {
    Value(f32),
    Broadcast(u32),
}

#[inline]
fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    if e1 == e0 {
        return if x < e0 { 0.0 } else { 1.0 };
    }
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[inline]
pub fn smin(a: f32, b: f32, k: f32) -> f32 {
    if k <= 0.0 {
        return a.min(b);
    }
    let h = (0.5 + 0.5 * (b - a) / k).clamp(0.0, 1.0);
    b + (a - b) * h - k * h * (1.0 - h)
}

#[inline]
fn seed_of(value: f32) -> u32 {
    value as i64 as u32
}

pub fn terrace(value: f32, step: f32, sharpness: f32, offset: f32) -> f32 {
    let step = step.max(1e-3);
    let u = (value - offset) / step;
    let k = u.floor();
    let f = u - k;
    let w = (1.0 - sharpness).clamp(0.0, 1.0);
    let g = if w <= 1e-3 { 0.0 } else { ((f - (1.0 - w)) / w).clamp(0.0, 1.0) };
    offset + (k + g * g * (3.0 - 2.0 * g)) * step
}

fn range_mask(value: f32, min: f32, max: f32, falloff: f32) -> f32 {
    if falloff <= 0.0 {
        return if value >= min && value <= max { 1.0 } else { 0.0 };
    }
    smoothstep(min - falloff, min, value) * (1.0 - smoothstep(max, max + falloff, value))
}

fn box_distance(q: Vec3, half: Vec3, round: f32) -> f32 {
    let round = round.clamp(0.0, half.min_element().max(0.0));
    let d = q.abs() - (half - Vec3::splat(round));
    d.max(Vec3::ZERO).length() + d.max_element().min(0.0) - round
}

fn segment_distance(p: Vec2, a: Vec2, b: Vec2) -> (f32, f32) {
    let ab = b - a;
    let t = if ab.length_squared() > 1e-9 { ((p - a).dot(ab) / ab.length_squared()).clamp(0.0, 1.0) } else { 0.0 };
    ((p - (a + ab * t)).length(), t)
}

fn cone_distance(q: Vec3, radius: f32, height: f32) -> f32 {
    let rho = Vec2::new(q.x, q.z).length();
    let y = q.y;
    let point = Vec2::new(rho, y);
    let (edge, _) = segment_distance(point, Vec2::new(radius, 0.0), Vec2::new(0.0, height));
    let (base, _) = segment_distance(point, Vec2::ZERO, Vec2::new(radius, 0.0));
    let distance = edge.min(base);
    let inside = y >= 0.0 && y <= height && height > 0.0 && rho <= radius * (1.0 - y / height);
    if inside { -distance } else { distance }
}

fn arch_distance(q: Vec3, span: f32, height: f32, thickness: f32, depth: f32, yaw: f32) -> f32 {
    let (sin, cos) = (-yaw.to_radians()).sin_cos();
    let local = Vec3::new(cos * q.x - sin * q.z, q.y, sin * q.x + cos * q.z);
    let a = (span * 0.5).max(0.1);
    let b = height.max(0.1);
    let ellipse = ((local.x / a).powi(2) + (local.y / b).powi(2)).sqrt() - 1.0;
    let scale = (a + b) * 0.5;
    let ring = (ellipse * scale).abs() - thickness * 0.5;
    let profile = ring.max(-local.y);
    let w = Vec2::new(profile, local.z.abs() - depth * 0.5);
    w.max_element().min(0.0) + w.max(Vec2::ZERO).length()
}

fn waterfall_distance(q: Vec3, drop: f32, width: f32, thickness: f32, yaw: f32, curve: f32) -> f32 {
    let (sin, cos) = (-yaw.to_radians()).sin_cos();
    let local = Vec3::new(cos * q.x - sin * q.z, q.y, sin * q.x + cos * q.z);
    let drop = drop.max(0.1);
    let t = (-local.y / drop).clamp(0.0, 1.0);
    let dz = (local.z - curve * t * t).abs() - thickness * 0.5;
    let dx = local.x.abs() - width * 0.5;
    let dy = local.y.max(-local.y - drop);
    let d = Vec3::new(dx, dy, dz);
    d.max(Vec3::ZERO).length() + d.max_element().min(0.0)
}

fn pick(ids: &[f32], index: usize) -> f32 {
    ids.get(index).copied().filter(|id| *id >= 0.0).unwrap_or(NONE_ID)
}

#[allow(clippy::needless_range_loop)]
pub fn kernel(op: Op, a: &[&[f32]], out: &mut [f32], instance: &PlanInstance) {
    let n = out.len();
    macro_rules! map1 {
        ($f:expr) => {{
            let x = a[0];
            for i in 0..n {
                out[i] = $f(x[i]);
            }
        }};
    }
    macro_rules! map2 {
        ($f:expr) => {{
            let (x, y) = (a[0], a[1]);
            for i in 0..n {
                out[i] = $f(x[i], y[i]);
            }
        }};
    }
    macro_rules! map3 {
        ($f:expr) => {{
            let (x, y, z) = (a[0], a[1], a[2]);
            for i in 0..n {
                out[i] = $f(x[i], y[i], z[i]);
            }
        }};
    }
    match op {
        Op::Add => map2!(|x: f32, y: f32| x + y),
        Op::Sub => map2!(|x: f32, y: f32| x - y),
        Op::Mul => map2!(|x: f32, y: f32| x * y),
        Op::Div => map2!(|x: f32, y: f32| if y == 0.0 { 0.0 } else { x / y }),
        Op::Min => map2!(f32::min),
        Op::Max => map2!(f32::max),
        Op::Pow => map2!(|x: f32, y: f32| {
            let value = x.abs().powf(y) * x.signum();
            if value.is_finite() { value } else { 0.0 }
        }),
        Op::Mod => map2!(|x: f32, y: f32| if y == 0.0 { 0.0 } else { x - y * (x / y).floor() }),
        Op::Neg => map1!(|x: f32| -x),
        Op::Abs => map1!(f32::abs),
        Op::Sqrt => map1!(|x: f32| x.max(0.0).sqrt()),
        Op::Exp => map1!(|x: f32| x.min(80.0).exp()),
        Op::Sin => map1!(f32::sin),
        Op::Cos => map1!(f32::cos),
        Op::Floor => map1!(f32::floor),
        Op::Fract => map1!(|x: f32| x - x.floor()),
        Op::Round => map1!(f32::round),
        Op::Sign => map1!(|x: f32| if x > 0.0 {
            1.0
        } else if x < 0.0 {
            -1.0
        } else {
            0.0
        }),
        Op::OneMinus => map1!(|x: f32| 1.0 - x),
        Op::Saturate => map1!(|x: f32| x.clamp(0.0, 1.0)),
        Op::Clamp => map3!(|x: f32, lo: f32, hi: f32| x.max(lo).min(hi)),
        Op::Lerp => map3!(|x: f32, y: f32, t: f32| x + (y - x) * t),
        Op::Smoothstep => map3!(smoothstep),
        Op::Step => map2!(|edge: f32, x: f32| if x >= edge { 1.0 } else { 0.0 }),
        Op::Select => map3!(|c: f32, x: f32, y: f32| if c > 0.5 { x } else { y }),
        Op::Compare(compare) => map3!(|x: f32, y: f32, tolerance: f32| {
            let truth = match compare {
                CompareOp::Greater => x > y,
                CompareOp::Less => x < y,
                CompareOp::GreaterOrEqual => x >= y,
                CompareOp::LessOrEqual => x <= y,
                CompareOp::Equal => (x - y).abs() <= tolerance,
                CompareOp::NotEqual => (x - y).abs() > tolerance,
            };
            if truth { 1.0 } else { 0.0 }
        }),
        Op::SmoothMin => map3!(smin),
        Op::SmoothMax => map3!(|x: f32, y: f32, k: f32| -smin(-x, -y, k)),
        Op::Remap(clamp) => {
            for i in 0..n {
                let (v, a0, a1, b0, b1) = (a[0][i], a[1][i], a[2][i], a[3][i], a[4][i]);
                let t = if a1 == a0 { 0.0 } else { (v - a0) / (a1 - a0) };
                let mut value = b0 + (b1 - b0) * t;
                if clamp {
                    value = value.clamp(b0.min(b1), b0.max(b1));
                }
                out[i] = value;
            }
        }
        Op::Terrace => {
            for i in 0..n {
                out[i] = terrace(a[0][i], a[1][i], a[2][i], a[3][i]);
            }
        }
        Op::Quantize => map2!(|x: f32, step: f32| {
            let step = step.max(1e-4);
            (x / step).floor() * step
        }),
        Op::RangeMask => {
            for i in 0..n {
                out[i] = range_mask(a[0][i], a[1][i], a[2][i], a[3][i]);
            }
        }
        Op::Noise(kind, dims3) => {
            let seed = seed_of(a[4][0]);
            for i in 0..n {
                let inverse = 1.0 / a[3][i].max(1e-3);
                out[i] = noise::base(kind, dims3, a[0][i] * inverse, a[1][i] * inverse, a[2][i] * inverse, seed);
            }
        }
        Op::White => {
            let seed = seed_of(a[3][0]);
            for i in 0..n {
                out[i] = noise::white(a[0][i], a[1][i], a[2][i], seed);
            }
        }
        Op::Fractal(kind, base, dims3) => {
            let seed = seed_of(a[4][0]);
            let octaves = Octaves { count: a[5][0].round().clamp(1.0, noise::MAX_OCTAVES as f32) as u32, lacunarity: a[6][0], gain: a[7][0], sharpness: a[8][0] };
            for i in 0..n {
                let inverse = 1.0 / a[3][i].max(1e-3);
                out[i] = noise::fractal(kind, base, dims3, a[0][i] * inverse, a[1][i] * inverse, a[2][i] * inverse, seed, octaves);
            }
        }
        Op::Worley(channel, dims3) => {
            let seed = seed_of(a[4][0]);
            let jitter = a[5][0].clamp(0.0, 1.0);
            for i in 0..n {
                let inverse = 1.0 / a[3][i].max(1e-3);
                let cells = if dims3 { noise::worley3(a[0][i] * inverse, a[1][i] * inverse, a[2][i] * inverse, seed, jitter) } else { noise::worley2(a[0][i] * inverse, a[2][i] * inverse, seed, jitter) };
                out[i] = match channel {
                    0 => cells.f1,
                    1 => cells.f2,
                    2 => cells.f2 - cells.f1,
                    _ => noise::unit(cells.nearest),
                };
            }
        }
        Op::Voronoi(channel) => {
            let seed = seed_of(a[6][0]);
            let jitter = a[5][0].clamp(0.0, 1.0);
            let count = a[3][0].round().max(1.0);
            for i in 0..n {
                let scale = a[2][i].max(1e-3);
                let cells = noise::worley2(a[0][i] / scale, a[1][i] / scale, seed, jitter);
                let edge = (cells.f2 - cells.f1) * scale * 0.5;
                out[i] = match channel {
                    0 => (noise::unit(cells.nearest) * count).floor().min(count - 1.0),
                    1 => (noise::unit(cells.second) * count).floor().min(count - 1.0),
                    2 => edge,
                    3 => 1.0 - smoothstep(0.0, a[4][i].max(1e-3), edge),
                    _ => noise::unit(cells.nearest),
                };
            }
        }
        Op::Warp(component, dims3) => {
            let seed = seed_of(a[4][0]).wrapping_add(component as u32 * 7919);
            let octaves = Octaves { count: a[5][0].round().clamp(1.0, noise::MAX_OCTAVES as f32) as u32, lacunarity: 2.0, gain: 0.5, sharpness: 2.0 };
            let coordinate = a[component as usize];
            if !dims3 && component == 1 {
                out.copy_from_slice(&coordinate[..n]);
                return;
            }
            for i in 0..n {
                let inverse = 1.0 / a[3][i].max(1e-3);
                let offset = noise::fractal(FractalKind::Fbm, NoiseKind::Perlin, dims3, a[0][i] * inverse + 31.7, a[1][i] * inverse, a[2][i] * inverse - 11.3, seed, octaves);
                out[i] = coordinate[i] + offset * a[6][i];
            }
        }
        Op::Curve(index) => {
            let curve = &instance.plan.curves[index as usize];
            for i in 0..n {
                let span = a[2][i] - a[1][i];
                let t = if span == 0.0 { 0.0 } else { (a[0][i] - a[1][i]) / span };
                out[i] = curve.sample(t);
            }
        }
        Op::Image(index, output) => {
            let definition = &instance.plan.images[index as usize];
            let image = instance.images.get(index as usize).and_then(Option::as_ref);
            for i in 0..n {
                let scale = a[2][i].max(1e-3);
                let value = image.map(|image| image.sample((a[0][i] - a[3][i]) / scale + 0.5, (a[1][i] - a[4][i]) / scale + 0.5, definition.repeat)).unwrap_or(0.0);
                out[i] = if output == 0 { a[6][i] + a[5][i] * value } else { value };
            }
        }
        Op::Region(index, channel) => instance.region_samples(index as usize, channel as usize, a[0], a[1], out),
        Op::Param(slot, component) => {
            let value = instance.params.get(slot as usize).copied().flatten().map(|values| values[component as usize]);
            match value {
                Some(value) => out.fill(value),
                None => out.copy_from_slice(&a[0][..n]),
            }
        }
        Op::Seed => out.fill(instance.seed as f32),
        Op::MixSeed => map2!(|x: f32, y: f32| noise::mix_seed(seed_of(x), seed_of(y)) as f32),
        Op::Sphere => {
            for i in 0..n {
                out[i] = Vec3::new(a[0][i] - a[3][i], a[1][i] - a[4][i], a[2][i] - a[5][i]).length() - a[6][i];
            }
        }
        Op::Box => {
            for i in 0..n {
                let q = Vec3::new(a[0][i] - a[3][i], a[1][i] - a[4][i], a[2][i] - a[5][i]);
                out[i] = box_distance(q, Vec3::new(a[6][i], a[7][i], a[8][i]).abs() * 0.5, a[9][i]);
            }
        }
        Op::Cylinder => {
            for i in 0..n {
                let q = Vec3::new(a[0][i] - a[3][i], a[1][i] - a[4][i], a[2][i] - a[5][i]);
                let (radius, half, round) = (a[6][i].max(0.0), a[7][i].abs() * 0.5, a[8][i].max(0.0));
                let round = round.min(radius).min(half);
                let d = Vec2::new(Vec2::new(q.x, q.z).length() - (radius - round), q.y.abs() - (half - round));
                out[i] = d.max(Vec2::ZERO).length() + d.max_element().min(0.0) - round;
            }
        }
        Op::Capsule => {
            for i in 0..n {
                let p = Vec3::new(a[0][i], a[1][i], a[2][i]);
                let start = Vec3::new(a[3][i], a[4][i], a[5][i]);
                let end = Vec3::new(a[6][i], a[7][i], a[8][i]);
                let (pa, ba) = (p - start, end - start);
                let h = if ba.length_squared() > 1e-9 { (pa.dot(ba) / ba.length_squared()).clamp(0.0, 1.0) } else { 0.0 };
                out[i] = (pa - ba * h).length() - a[9][i];
            }
        }
        Op::Torus => {
            for i in 0..n {
                let q = Vec3::new(a[0][i] - a[3][i], a[1][i] - a[4][i], a[2][i] - a[5][i]);
                out[i] = Vec2::new(Vec2::new(q.x, q.z).length() - a[6][i], q.y).length() - a[7][i];
            }
        }
        Op::Cone => {
            for i in 0..n {
                let q = Vec3::new(a[0][i] - a[3][i], a[1][i] - a[4][i], a[2][i] - a[5][i]);
                out[i] = cone_distance(q, a[6][i].max(0.0), a[7][i].max(0.0));
            }
        }
        Op::Arch => {
            for i in 0..n {
                let q = Vec3::new(a[0][i] - a[3][i], a[1][i] - a[4][i], a[2][i] - a[5][i]);
                out[i] = arch_distance(q, a[6][i], a[7][i], a[8][i], a[9][i], a[10][i]);
            }
        }
        Op::Mountain => {
            let seed = seed_of(a[9][0]);
            for i in 0..n {
                let (h, px, pz, cx, cz, radius, peak, sharp, rough) = (a[0][i], a[1][i], a[2][i], a[3][i], a[4][i], a[5][i].max(0.1), a[6][i], a[7][i].max(0.1), a[8][i]);
                let warp = 1.0 + rough * 0.45 * noise::perlin2(px / (radius * 0.35) + 3.1, pz / (radius * 0.35) - 7.7, seed);
                let r = ((px - cx).powi(2) + (pz - cz).powi(2)).sqrt() * warp;
                let t = (1.0 - r / radius).clamp(0.0, 1.0);
                let shape = (t * t * (3.0 - 2.0 * t)).powf(sharp);
                let detail = if rough > 0.0 { rough * 0.18 * noise::fractal(FractalKind::Ridged, NoiseKind::Perlin, false, px / (radius * 0.18), 0.0, pz / (radius * 0.18), seed ^ 0x55, Octaves { count: 4, lacunarity: 2.0, gain: 0.5, sharpness: 2.0 }) } else { 0.0 };
                out[i] = h + peak * shape * (1.0 + detail - rough * 0.09);
            }
        }
        Op::Ridge => {
            for i in 0..n {
                let (h, px, pz) = (a[0][i], a[1][i], a[2][i]);
                let (distance, _) = segment_distance(Vec2::new(px, pz), Vec2::new(a[3][i], a[4][i]), Vec2::new(a[5][i], a[6][i]));
                let t = (1.0 - distance / (a[7][i].max(0.1) * 0.5)).clamp(0.0, 1.0);
                out[i] = h + a[8][i] * (t * t * (3.0 - 2.0 * t)).powf(a[9][i].max(0.1));
            }
        }
        Op::Crater => {
            for i in 0..n {
                let (h, px, pz, cx, cz) = (a[0][i], a[1][i], a[2][i], a[3][i], a[4][i]);
                let (radius, depth, rim, width) = (a[5][i].max(0.1), a[6][i], a[7][i], a[8][i].max(0.01));
                let x = ((px - cx).powi(2) + (pz - cz).powi(2)).sqrt() / radius;
                let bowl = -depth * (1.0 - x * x).max(0.0);
                let lip = rim * (-((x - 1.0) / width).powi(2)).exp();
                out[i] = h + bowl + lip;
            }
        }
        Op::Mesa => {
            let seed = seed_of(a[9][0]);
            for i in 0..n {
                let (h, px, pz, cx, cz, radius, top, steep, rough) = (a[0][i], a[1][i], a[2][i], a[3][i], a[4][i], a[5][i].max(0.1), a[6][i], a[7][i].clamp(0.0, 1.0), a[8][i]);
                let warp = 1.0 + rough * 0.4 * noise::fractal(FractalKind::Fbm, NoiseKind::Perlin, false, px / (radius * 0.4), 0.0, pz / (radius * 0.4), seed, Octaves { count: 3, lacunarity: 2.0, gain: 0.5, sharpness: 2.0 });
                let r = ((px - cx).powi(2) + (pz - cz).powi(2)).sqrt() * warp;
                let width = 0.04 + (1.0 - steep) * 0.6;
                let m = 1.0 - smoothstep(radius * (1.0 - width), radius, r);
                out[i] = h + (h.max(top) - h) * m;
            }
        }
        Op::SlopeDegrees => {
            for i in 0..n {
                let gradient = Vec3::new(a[0][i], a[1][i], a[2][i]);
                let length = gradient.length();
                out[i] = if length < 1e-6 { 0.0 } else { (gradient.y / length).clamp(-1.0, 1.0).acos().to_degrees() };
            }
        }
        Op::PathDistance => {
            for i in 0..n {
                let e = a[3][i].max(1e-4);
                let gx = (a[1][i] - a[0][i]) / e;
                let gz = (a[2][i] - a[0][i]) / e;
                out[i] = a[0][i].abs() / (gx * gx + gz * gz).sqrt().max(1e-4);
            }
        }
        Op::BiomeMask => {
            for i in 0..n {
                let (index, neighbor, edge, biome, blend) = (a[0][i], a[1][i], a[2][i], a[3][i], a[4][i]);
                let here = (index - biome).abs() < 0.5;
                let next = (neighbor - biome).abs() < 0.5;
                let inner = if blend > 0.0 { smoothstep(0.0, blend, edge) } else { 1.0 };
                out[i] = match (here, next) {
                    (true, true) => 1.0,
                    (true, false) => 0.5 + 0.5 * inner,
                    (false, true) => 0.5 - 0.5 * inner,
                    _ => 0.0,
                };
            }
        }
        Op::MaskCombine(mode) => map2!(|x: f32, y: f32| {
            let value = match mode {
                MaskMode::Multiply => x * y,
                MaskMode::Min => x.min(y),
                MaskMode::Max => x.max(y),
                MaskMode::Add => x + y,
                MaskMode::Subtract => x - y,
                MaskMode::Screen => 1.0 - (1.0 - x) * (1.0 - y),
                MaskMode::Difference => (x - y).abs(),
            };
            value.clamp(0.0, 1.0)
        }),
        Op::MaterialLayer => {
            let seed = seed_of(a[8][0]);
            for i in 0..n {
                let (base, layer, mask, threshold, blend) = (a[0][i], a[1][i], a[2][i], a[3][i], a[4][i]);
                let jitter = if blend > 0.0 { noise::perlin3(a[5][i] / blend, a[6][i] / blend, a[7][i] / blend, seed) * 0.35 } else { 0.0 };
                out[i] = if layer >= 0.0 && mask + jitter > threshold { layer } else { base };
            }
        }
        Op::LayerRules => {
            let seed = seed_of(a[14][0]);
            for i in 0..n {
                let (base, layer, height, slope, depth) = (a[0][i], a[1][i], a[2][i], a[3][i], a[4][i]);
                let (min_height, max_height, min_slope, max_slope, depth_rule, blend) = (a[5][i], a[6][i], a[7][i], a[8][i], a[9][i], a[10][i]);
                let jitter = if blend > 0.0 { (crate::voxel::noise::value3(Vec3::new(a[11][i], a[12][i], a[13][i]) / blend.max(0.5), seed) - 0.5) * blend } else { 0.0 };
                let height = height + jitter;
                let slope = slope + jitter * 4.0;
                let fits = layer >= 0.0
                    && height >= min_height
                    && height <= max_height
                    && slope >= min_slope
                    && slope <= max_slope
                    && !(depth_rule > 0.0 && depth > depth_rule + jitter * 0.5);
                out[i] = if fits { layer } else { base };
            }
        }
        Op::BiomeBlend => {
            let seed = seed_of(a[12][0]);
            for i in 0..n {
                let blend = a[8][i];
                let mut best = (NONE_ID, f32::NEG_INFINITY);
                for slot in 0..4u32 {
                    let id = a[slot as usize * 2][i];
                    if id < 0.0 {
                        continue;
                    }
                    let jitter = if blend > 0.0 { noise::perlin3(a[9][i] / blend, a[10][i] / blend, a[11][i] / blend, seed.wrapping_add(slot * 977)) * 0.25 } else { 0.0 };
                    let score = a[slot as usize * 2 + 1][i] + jitter;
                    if score > best.1 {
                        best = (id, score);
                    }
                }
                out[i] = best.0;
            }
        }
        Op::MaterialByNoise(count) => {
            let seed = seed_of(a[9][0]);
            let count = count.clamp(1, 4) as f32;
            for i in 0..n {
                let blend = a[5][i];
                let jitter = if blend > 0.0 { noise::perlin3(a[6][i] * 0.5, a[7][i] * 0.5, a[8][i] * 0.5, seed) * blend } else { 0.0 };
                let t = ((a[0][i] + jitter + 1.0) * 0.5).clamp(0.0, 0.9999);
                let band = (t * count).floor() as usize;
                let ids = [a[1][i], a[2][i], a[3][i], a[4][i]];
                let chosen = pick(&ids, band);
                out[i] = if chosen < 0.0 { pick(&ids, 0) } else { chosen };
            }
        }
        Op::MaskedWater => map2!(|sdf: f32, mask: f32| if mask > 0.5 { sdf } else { FAR }),
        Op::RiverProfile => map3!(|d: f32, width: f32, bank: f32| 1.0 - smoothstep(width * 0.5, width * 0.5 + bank.max(0.0), d)),
        Op::Waterfall => {
            for i in 0..n {
                let q = Vec3::new(a[0][i] - a[3][i], a[1][i] - a[4][i], a[2][i] - a[5][i]);
                out[i] = waterfall_distance(q, a[6][i], a[7][i], a[8][i], a[9][i], a[10][i]);
            }
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct PaletteMap {
    pub materials: Vec<u8>,
    pub water: Vec<u8>,
}

impl PaletteMap {
    fn material(&self, id: f32) -> u8 {
        if id.is_finite() && id >= 0.0 {
            self.materials.get(id.round() as usize).copied().unwrap_or_else(|| self.materials.first().copied().unwrap_or(0))
        } else {
            self.materials.first().copied().unwrap_or(0)
        }
    }

    fn water(&self, id: f32) -> u8 {
        if id.is_finite() && id >= 0.0 { self.water.get(id.round() as usize).copied().unwrap_or(0) } else { 0 }
    }
}

pub struct Sample {
    pub density: f32,
    pub material: u8,
}

#[inline]
pub fn compose(density: f32, material: u8, water: f32, body: u8) -> Sample {
    let density = if density.is_nan() { FAR } else { density };
    let water = if water.is_nan() { FAR } else { water };
    if density < 0.0 || density <= water { Sample { density: density.min(water), material } } else { Sample { density: water, material: body } }
}

pub fn fill_block_coordinates(instance: &PlanInstance, coord: IVec3, voxel_size: f32, scratch: &mut Scratch) {
    scratch.prepare(instance.plan.register_count());
    let space = instance.space;
    let base = coord * BLOCK;
    let mut xs = Vec::with_capacity(COLUMNS);
    let mut zs = Vec::with_capacity(COLUMNS);
    for z in 0..BLOCK {
        for x in 0..BLOCK {
            let world = Vec3::new((base.x + x) as f32 * voxel_size, 0.0, (base.z + z) as f32 * voxel_size);
            let local = space.local(world);
            xs.push(local.x);
            zs.push(local.z);
        }
    }
    scratch.regs[REG_X as usize] = xs;
    scratch.regs[REG_Z as usize] = zs;
    let mut ys = Vec::with_capacity(BLOCK_VOLUME);
    for y in 0..BLOCK {
        let local = (base.y + y) as f32 * voxel_size - space.origin.y;
        ys.extend(std::iter::repeat_n(local, COLUMNS));
    }
    scratch.regs[REG_Y as usize] = ys;
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Clip {
    pub space: Space,
    pub half: Vec3,
}

impl Clip {
    pub fn none() -> Self {
        Self { space: Space::default(), half: Vec3::INFINITY }
    }

    #[inline]
    pub fn distance(&self, world: Vec3) -> f32 {
        if self.half.x.is_infinite() && self.half.y.is_infinite() && self.half.z.is_infinite() {
            return f32::NEG_INFINITY;
        }
        let q = self.space.local(world).abs() - self.half;
        q.max(Vec3::ZERO).length() + q.max_element().min(0.0)
    }
}

pub fn evaluate_block(instance: &PlanInstance, coord: IVec3, voxel_size: f32, palette: &PaletteMap, clip: &Clip, scratch: &mut Scratch) -> Option<Block> {
    let plan = &instance.plan;
    fill_block_coordinates(instance, coord, voxel_size, scratch);
    let batch = Batch::block();
    run_program(instance, &plan.shape_program, &batch, scratch);
    let density = plan.density.unwrap_or(Scalar::Const(FAR));
    let material = plan.material.unwrap_or(Scalar::Const(0.0));
    let (water, body) = plan.water.unwrap_or((Scalar::Const(FAR), Scalar::Const(NONE_ID)));
    let reach = LIMIT * voxel_size;
    let near = (0..BLOCK_VOLUME).any(|i| {
        let d = scratch.read(instance, &batch, density, i);
        let w = scratch.read(instance, &batch, water, i);
        d.min(w) < reach || d.is_nan()
    });
    if !near {
        return None;
    }
    run_program(instance, &plan.paint_program, &batch, scratch);
    let mut block = Block::empty();
    let mut solid = false;
    let inverse = 1.0 / voxel_size;
    for i in 0..BLOCK_VOLUME {
        let x = i & 15;
        let z = (i >> 4) & 15;
        let y = i >> 8;
        let world = (coord * BLOCK + IVec3::new(x as i32, y as i32, z as i32)).as_vec3() * voxel_size;
        let outside = clip.distance(world);
        let d = scratch.read(instance, &batch, density, i).max(outside);
        let w = scratch.read(instance, &batch, water, i).max(outside);
        let sample = compose(d, palette.material(scratch.read(instance, &batch, material, i)), w, palette.water(scratch.read(instance, &batch, body, i)));
        let value = (sample.density * inverse).clamp(-LIMIT, LIMIT);
        let index = x + y * BLOCK as usize + z * COLUMNS;
        block.density[index] = value;
        block.material[index] = sample.material;
        solid |= value < LIMIT;
    }
    if !solid {
        return None;
    }
    Some(block.compact())
}

pub struct PointResults {
    pub batch: Batch,
    pub scratch: Scratch,
}

impl PointResults {
    pub fn get(&self, instance: &PlanInstance, scalar: Scalar, index: usize) -> f32 {
        self.scratch.read(instance, &self.batch, scalar, index)
    }
}

pub fn evaluate_points(instance: &PlanInstance, program: &[u32], points: &[Vec3]) -> PointResults {
    let mut scratch = Scratch::new();
    scratch.prepare(instance.plan.register_count());
    let local: Vec<Vec3> = points.iter().map(|point| instance.space.local(*point)).collect();
    scratch.set(REG_X, local.iter().map(|point| point.x));
    scratch.set(REG_Y, local.iter().map(|point| point.y));
    scratch.set(REG_Z, local.iter().map(|point| point.z));
    let batch = Batch::points(points.len());
    run_program(instance, program, &batch, &mut scratch);
    PointResults { batch, scratch }
}

pub fn evaluate_local_points(instance: &PlanInstance, program: &[u32], xs: Vec<f32>, ys: Vec<f32>, zs: Vec<f32>) -> PointResults {
    let mut scratch = Scratch::new();
    scratch.prepare(instance.plan.register_count());
    let count = xs.len();
    scratch.regs[REG_X as usize] = xs;
    scratch.regs[REG_Y as usize] = ys;
    scratch.regs[REG_Z as usize] = zs;
    let batch = Batch::points(count);
    run_program(instance, program, &batch, &mut scratch);
    PointResults { batch, scratch }
}
