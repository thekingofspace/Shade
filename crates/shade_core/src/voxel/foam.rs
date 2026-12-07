use std::sync::Arc;
use std::sync::LazyLock;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use bevy::math::{IVec2, Vec2, Vec3};
use parking_lot::{Mutex, RwLock};
use rayon::prelude::*;

pub const FOAM_SIZE: i32 = 384;
pub const FOAM_TEXEL: f32 = 0.5;
pub const FOAM_SPAN: f32 = FOAM_SIZE as f32 * FOAM_TEXEL;
pub const FOAM_FADE: f32 = FOAM_SPAN * 0.42;

pub const DECAY_SECONDS: f32 = 4.0;
const LINE_SECONDS: f32 = 0.18;
pub const SPREAD_RATE: f32 = 3.0;

static DECAY: AtomicU32 = AtomicU32::new(DECAY_SECONDS.to_bits());
static SPREAD: AtomicU32 = AtomicU32::new(SPREAD_RATE.to_bits());

pub fn set_tuning(decay: f32, spread: f32) {
    let decay = if decay.is_finite() { decay.clamp(0.1, 60.0) } else { DECAY_SECONDS };
    let spread = if spread.is_finite() { spread.clamp(0.0, 20.0) } else { SPREAD_RATE };
    DECAY.store(decay.to_bits(), Ordering::Relaxed);
    SPREAD.store(spread.to_bits(), Ordering::Relaxed);
}

pub fn tuning() -> (f32, f32) {
    (f32::from_bits(DECAY.load(Ordering::Relaxed)), f32::from_bits(SPREAD.load(Ordering::Relaxed)))
}
const KELVIN: f32 = 0.354;
const PARTICLE_LIFE: f32 = 4.5;
const MAX_PARTICLES: usize = 6000;

#[derive(Clone, Copy, Debug)]
pub struct FoamStamp {
    pub center: Vec3,
    pub axis: Vec2,
    pub half: Vec2,
    pub velocity: Vec2,
    pub amount: f32,
    pub round: bool,
    pub wake: bool,
}

impl FoamStamp {
    pub fn circle(center: Vec3, radius: f32, amount: f32) -> Self {
        Self { center, axis: Vec2::X, half: Vec2::splat(radius.max(0.1)), velocity: Vec2::ZERO, amount, round: true, wake: false }
    }
}

#[derive(Clone, Copy)]
struct WakeParticle {
    position: Vec2,
    velocity: Vec2,
    age: f32,
    strength: f32,
}

pub struct FoamField {
    values: Vec<f32>,
    lines: Vec<f32>,
    scratch: Vec<f32>,
    origin: Option<IVec2>,
    particles: Vec<WakeParticle>,
    active: bool,
}

impl Default for FoamField {
    fn default() -> Self {
        let count = (FOAM_SIZE * FOAM_SIZE) as usize;
        Self { values: vec![0.0; count], lines: vec![0.0; count], scratch: vec![0.0; count], origin: None, particles: Vec::new(), active: false }
    }
}

#[derive(Clone, Default)]
struct Snapshot {
    origin: Option<IVec2>,
    bytes: Arc<Vec<u8>>,
}

static QUEUE: LazyLock<Mutex<Vec<FoamStamp>>> = LazyLock::new(|| Mutex::new(Vec::new()));
static SNAPSHOT: LazyLock<RwLock<Snapshot>> = LazyLock::new(|| RwLock::new(Snapshot::default()));
static CLEAR: AtomicBool = AtomicBool::new(false);

const WORLD_LIMIT: f32 = 1.0e6;

impl FoamStamp {
    fn valid(&self) -> bool {
        self.center.is_finite() && self.center.abs().max_element() < WORLD_LIMIT && self.axis.is_finite() && self.half.is_finite() && self.half.max_element() <= 256.0 && self.velocity.is_finite() && self.amount.is_finite()
    }
}

pub fn queue(stamp: FoamStamp) {
    if !stamp.valid() {
        return;
    }
    let mut queue = QUEUE.lock();
    if queue.len() < 4096 {
        queue.push(stamp);
    }
}

pub fn pending() -> usize {
    QUEUE.lock().len()
}

pub fn sample(position: Vec3) -> f32 {
    let snapshot = SNAPSHOT.read().clone();
    let Some(origin) = snapshot.origin else {
        return 0.0;
    };
    if snapshot.bytes.is_empty() {
        return 0.0;
    }
    bilinear(Vec2::new(position.x, position.z), |texel| {
        let inside = texel.x >= origin.x && texel.y >= origin.y && texel.x < origin.x + FOAM_SIZE && texel.y < origin.y + FOAM_SIZE;
        if inside {
            let index = storage(texel) * 2;
            ((snapshot.bytes[index] as f32 + snapshot.bytes[index + 1] as f32) / 255.0).min(1.0)
        } else {
            0.0
        }
    })
}

pub fn clear() {
    QUEUE.lock().clear();
    CLEAR.store(true, Ordering::Release);
}

fn bilinear(position: Vec2, value: impl Fn(IVec2) -> f32) -> f32 {
    let scaled = position / FOAM_TEXEL - Vec2::splat(0.5);
    let base = scaled.floor();
    let local = scaled - base;
    let base = base.as_ivec2();
    [(IVec2::ZERO, (1.0 - local.x) * (1.0 - local.y)), (IVec2::X, local.x * (1.0 - local.y)), (IVec2::Y, (1.0 - local.x) * local.y), (IVec2::ONE, local.x * local.y)]
        .into_iter()
        .map(|(offset, weight)| value(base + offset) * weight)
        .sum()
}

fn storage(texel: IVec2) -> usize {
    (texel.y.rem_euclid(FOAM_SIZE) * FOAM_SIZE + texel.x.rem_euclid(FOAM_SIZE)) as usize
}

fn texel_of(position: Vec2) -> IVec2 {
    (position / FOAM_TEXEL).floor().as_ivec2()
}

impl FoamField {
    fn inside(&self, texel: IVec2) -> bool {
        match self.origin {
            Some(origin) => texel.x >= origin.x && texel.y >= origin.y && texel.x < origin.x + FOAM_SIZE && texel.y < origin.y + FOAM_SIZE,
            None => false,
        }
    }

    pub fn sample(&self, position: Vec2) -> f32 {
        bilinear(position, |texel| if self.inside(texel) { (self.values[storage(texel)].min(1.0) + self.lines[storage(texel)].min(1.0)).min(1.0) } else { 0.0 })
    }

    pub fn publish(&self) -> Arc<Vec<u8>> {
        let quantize = |value: f32| (value.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
        let bytes = Arc::new(self.values.par_iter().zip(self.lines.par_iter()).flat_map_iter(|(value, line)| [quantize(*value), quantize(*line)]).collect::<Vec<u8>>());
        *SNAPSHOT.write() = Snapshot { origin: self.origin, bytes: bytes.clone() };
        bytes
    }

    fn recenter(&mut self, focus: Vec2) {
        if !focus.is_finite() || focus.abs().max_element() >= WORLD_LIMIT {
            return;
        }
        let desired = texel_of(focus) - IVec2::splat(FOAM_SIZE / 2);
        let Some(origin) = self.origin else {
            self.origin = Some(desired);
            return;
        };
        if origin == desired {
            return;
        }
        let shift = desired - origin;
        if shift.x.abs() >= FOAM_SIZE || shift.y.abs() >= FOAM_SIZE {
            self.values.fill(0.0);
            self.lines.fill(0.0);
        } else {
            let columns: Vec<i32> = if shift.x > 0 { (origin.x..origin.x + shift.x).collect() } else { (origin.x + FOAM_SIZE + shift.x..origin.x + FOAM_SIZE).collect() };
            for column in columns {
                let x = column.rem_euclid(FOAM_SIZE) as usize;
                for row in 0..FOAM_SIZE as usize {
                    self.values[row * FOAM_SIZE as usize + x] = 0.0;
                    self.lines[row * FOAM_SIZE as usize + x] = 0.0;
                }
            }
            let rows: Vec<i32> = if shift.y > 0 { (origin.y..origin.y + shift.y).collect() } else { (origin.y + FOAM_SIZE + shift.y..origin.y + FOAM_SIZE).collect() };
            for row in rows {
                let start = row.rem_euclid(FOAM_SIZE) as usize * FOAM_SIZE as usize;
                self.values[start..start + FOAM_SIZE as usize].fill(0.0);
                self.lines[start..start + FOAM_SIZE as usize].fill(0.0);
            }
        }
        self.origin = Some(desired);
    }

    fn deposit(&mut self, stamp: &FoamStamp) {
        self.deposit_into(stamp, false);
    }

    fn deposit_into(&mut self, stamp: &FoamStamp, lines: bool) {
        if !stamp.valid() || self.origin.is_none() {
            return;
        }
        let target = if lines { &mut self.lines } else { &mut self.values };
        let cos = stamp.axis.x;
        let sin = stamp.axis.y;
        let reach = if stamp.round { stamp.half.x } else { stamp.half.length() } + FOAM_TEXEL * 2.0;
        let center = Vec2::new(stamp.center.x, stamp.center.z);
        let origin = self.origin.unwrap_or_default();
        let low = texel_of(center - Vec2::splat(reach)).max(origin);
        let high = texel_of(center + Vec2::splat(reach)).min(origin + IVec2::splat(FOAM_SIZE - 1));
        let soft = (stamp.half.min_element() * 0.35).clamp(FOAM_TEXEL, 2.5);
        for y in low.y..=high.y {
            for x in low.x..=high.x {
                let texel = IVec2::new(x, y);
                let point = (texel.as_vec2() + Vec2::splat(0.5)) * FOAM_TEXEL - center;
                let edge = if stamp.round {
                    stamp.half.x - point.length()
                } else {
                    let local = Vec2::new(point.x * cos + point.y * sin, -point.x * sin + point.y * cos);
                    let outside = local.abs() - stamp.half;
                    -(outside.max(Vec2::ZERO).length() + outside.x.max(outside.y).min(0.0))
                };
                let weight = ((edge + soft) / (soft * 2.0)).clamp(0.0, 1.0);
                if weight <= 0.0 {
                    continue;
                }
                let rim = if stamp.round { 1.0 } else { 0.6 + 1.4 * (1.0 - (edge / soft).clamp(0.0, 1.0)) };
                let index = storage(texel);
                target[index] = (target[index] + stamp.amount * weight * rim).min(1.6);
            }
        }
        self.active = true;
    }

    fn spawn_wake(&mut self, stamp: &FoamStamp) {
        let speed = stamp.velocity.length();
        if speed < 2.0 || self.particles.len() >= MAX_PARTICLES {
            return;
        }
        let forward = stamp.velocity / speed;
        let side = forward.perp();
        let cross = stamp.axis.perp();
        let along = (stamp.axis.dot(forward)).abs() * stamp.half.x + (cross.dot(forward)).abs() * stamp.half.y;
        let width = (stamp.axis.dot(side)).abs() * stamp.half.x + (cross.dot(side)).abs() * stamp.half.y;
        let center = Vec2::new(stamp.center.x, stamp.center.z);
        let strength = ((speed - 2.0) / 10.0).clamp(0.15, 1.0);
        let stern = center - forward * along * 0.9;
        self.deposit(&FoamStamp::circle(Vec3::new(stern.x, stamp.center.y, stern.y), (width * 0.75).max(0.6), stamp.amount * 1.6 * strength));
        for sign in [-1.0, 1.0] {
            let position = center + forward * along * 0.85 + side * sign * width;
            let velocity = side * sign * speed * KELVIN;
            self.particles.push(WakeParticle { position, velocity, age: 0.0, strength });
        }
    }

    pub fn step(&mut self, delta: f32, focus: Vec2) -> bool {
        if CLEAR.swap(false, Ordering::AcqRel) {
            self.values.fill(0.0);
            self.lines.fill(0.0);
            self.particles.clear();
            if self.active {
                self.active = false;
                return true;
            }
        }
        let stamps = std::mem::take(&mut *QUEUE.lock());
        self.advance(delta, focus, stamps)
    }

    fn advance(&mut self, delta: f32, focus: Vec2, stamps: Vec<FoamStamp>) -> bool {
        let delta = delta.clamp(0.0, 0.1);
        self.recenter(focus);
        if !self.active && stamps.is_empty() && self.particles.is_empty() {
            return false;
        }
        let (decay_seconds, spread_rate) = tuning();
        let decay = (-delta / decay_seconds).exp();
        let spread = (spread_rate * delta).min(0.45);
        let size = FOAM_SIZE as usize;
        let values = &self.values;
        self.scratch.par_chunks_mut(size).enumerate().for_each(|(row, out)| {
            let up = ((row + size - 1) % size) * size;
            let down = ((row + 1) % size) * size;
            let here = row * size;
            for column in 0..size {
                let left = (column + size - 1) % size;
                let right = (column + 1) % size;
                let value = values[here + column];
                let around = (values[here + left] + values[here + right] + values[up + column] + values[down + column]) * 0.25;
                let next = (value + (around - value) * spread) * decay;
                out[column] = if next < 0.002 { 0.0 } else { next };
            }
        });
        std::mem::swap(&mut self.values, &mut self.scratch);
        let fade = (-delta / LINE_SECONDS).exp();
        self.lines.par_iter_mut().for_each(|line| {
            *line = if *line * fade < 0.004 { 0.0 } else { *line * fade };
        });
        for stamp in &stamps {
            self.deposit(stamp);
            if stamp.wake {
                self.spawn_wake(stamp);
            }
        }
        let mut particles = std::mem::take(&mut self.particles);
        particles.retain_mut(|particle| {
            particle.age += delta;
            particle.position += particle.velocity * delta;
            particle.age < PARTICLE_LIFE && particle.position.is_finite()
        });
        for particle in &particles {
            let life = 1.0 - particle.age / PARTICLE_LIFE;
            let radius = 0.45 + particle.age * 0.12;
            let stamp = FoamStamp::circle(Vec3::new(particle.position.x, 0.0, particle.position.y), radius, particle.strength * (0.35 + 0.65 * life) * delta * 1.6);
            self.deposit_into(&stamp, true);
        }
        self.particles = particles;
        self.active = self.values.par_iter().chain(self.lines.par_iter()).any(|value| *value > 0.0);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn foam_spreads_fades_and_leaves_a_wake() {
        let mut field = FoamField::default();
        field.recenter(Vec2::ZERO);
        field.deposit(&FoamStamp::circle(Vec3::ZERO, 3.0, 1.0));
        assert!(field.sample(Vec2::ZERO) > 0.9);
        assert!(field.sample(Vec2::new(8.0, 0.0)) < 0.01);
        for _ in 0..120 {
            field.advance(1.0 / 60.0, Vec2::ZERO, Vec::new());
        }
        let center = field.sample(Vec2::ZERO);
        assert!(center > 0.05 && center < 0.9, "foam fades: {center}");
        let mut boat = FoamField::default();
        let mut position = Vec2::ZERO;
        for _ in 0..300 {
            position.x += 12.0 / 60.0;
            let stamp = FoamStamp { center: Vec3::new(position.x, 0.0, position.y), axis: Vec2::X, half: Vec2::new(8.0, 4.0), velocity: Vec2::new(12.0, 0.0), amount: 0.05, round: false, wake: true };
            boat.recenter(position);
            boat.deposit(&stamp);
            boat.spawn_wake(&stamp);
            boat.advance(1.0 / 60.0, position, Vec::new());
        }
        assert!(boat.sample(position - Vec2::new(12.0, 0.0)) > 0.05, "a trail stays behind the boat");
        let behind = position - Vec2::new(30.0, 0.0);
        let expected = 4.0 + (30.0 + 8.0 * 0.85) * KELVIN;
        let arm = (-12..=12).map(|step| boat.sample(behind + Vec2::new(0.0, expected + step as f32 * 0.25))).fold(0.0, f32::max);
        let between = boat.sample(behind + Vec2::new(0.0, (4.0 + expected) * 0.5 + 2.0));
        assert!(arm > 0.2 && arm > between * 2.0, "kelvin arms are lines at the wake angle: {arm} vs {between}");
        assert!(boat.sample(behind + Vec2::new(0.0, 30.0)) < 0.01);
        boat.recenter(Vec2::new(10_000.0, 0.0));
        assert!(boat.sample(position) == 0.0);
    }
}

