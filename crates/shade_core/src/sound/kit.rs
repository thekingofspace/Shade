use std::f32::consts::TAU;

pub const SILENCE: f32 = 1e-15;

pub fn flush(value: f32) -> f32 {
    if value.abs() < SILENCE || !value.is_finite() { 0.0 } else { value }
}

pub fn db_to_gain(decibels: f32) -> f32 {
    10f32.powf(decibels / 20.0)
}

pub fn gain_to_db(gain: f32) -> f32 {
    20.0 * gain.abs().max(1e-6).log10()
}

pub fn smoothing(seconds: f32, rate: f32) -> f32 {
    if seconds <= 0.0 { 1.0 } else { 1.0 - (-1.0 / (seconds * rate)).exp() }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FilterType {
    LowPass,
    HighPass,
    BandPass,
    Notch,
    Peak,
    LowShelf,
    HighShelf,
    AllPass,
}

impl FilterType {
    pub const NAMES: &'static [&'static str] = &["LowPass", "HighPass", "BandPass", "Notch", "Peak", "LowShelf", "HighShelf", "AllPass"];

    pub fn from_index(index: usize) -> Self {
        match index {
            1 => Self::HighPass,
            2 => Self::BandPass,
            3 => Self::Notch,
            4 => Self::Peak,
            5 => Self::LowShelf,
            6 => Self::HighShelf,
            7 => Self::AllPass,
            _ => Self::LowPass,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Coefficients {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
}

impl Coefficients {
    pub fn design(kind: FilterType, rate: f32, frequency: f32, q: f32, gain_db: f32) -> Self {
        let omega = TAU * frequency.clamp(10.0, rate * 0.45) / rate;
        let (sin, cos) = omega.sin_cos();
        let alpha = sin / (2.0 * q.max(0.05));
        let amplitude = 10f32.powf(gain_db / 40.0);
        let shelf = 2.0 * amplitude.sqrt() * alpha;
        let (plus, minus) = (amplitude + 1.0, amplitude - 1.0);
        let (b0, b1, b2, a0, a1, a2) = match kind {
            FilterType::LowPass => ((1.0 - cos) / 2.0, 1.0 - cos, (1.0 - cos) / 2.0, 1.0 + alpha, -2.0 * cos, 1.0 - alpha),
            FilterType::HighPass => ((1.0 + cos) / 2.0, -(1.0 + cos), (1.0 + cos) / 2.0, 1.0 + alpha, -2.0 * cos, 1.0 - alpha),
            FilterType::BandPass => (alpha, 0.0, -alpha, 1.0 + alpha, -2.0 * cos, 1.0 - alpha),
            FilterType::Notch => (1.0, -2.0 * cos, 1.0, 1.0 + alpha, -2.0 * cos, 1.0 - alpha),
            FilterType::Peak => (
                1.0 + alpha * amplitude,
                -2.0 * cos,
                1.0 - alpha * amplitude,
                1.0 + alpha / amplitude,
                -2.0 * cos,
                1.0 - alpha / amplitude,
            ),
            FilterType::LowShelf => (
                amplitude * (plus - minus * cos + shelf),
                2.0 * amplitude * (minus - plus * cos),
                amplitude * (plus - minus * cos - shelf),
                plus + minus * cos + shelf,
                -2.0 * (minus + plus * cos),
                plus + minus * cos - shelf,
            ),
            FilterType::HighShelf => (
                amplitude * (plus + minus * cos + shelf),
                -2.0 * amplitude * (minus + plus * cos),
                amplitude * (plus + minus * cos - shelf),
                plus - minus * cos + shelf,
                2.0 * (minus - plus * cos),
                plus - minus * cos - shelf,
            ),
            FilterType::AllPass => (1.0 - alpha, -2.0 * cos, 1.0 + alpha, 1.0 + alpha, -2.0 * cos, 1.0 - alpha),
        };
        Self { b0: b0 / a0, b1: b1 / a0, b2: b2 / a0, a1: a1 / a0, a2: a2 / a0 }
    }
}

#[derive(Clone, Default)]
pub struct StereoBiquad {
    coefficients: Coefficients,
    key: [f32; 4],
    z1: [f32; 2],
    z2: [f32; 2],
}

impl StereoBiquad {
    pub fn set(&mut self, kind: FilterType, rate: f32, frequency: f32, q: f32, gain_db: f32) {
        let key = [kind as u8 as f32 + 1.0, frequency, q, gain_db];
        if key != self.key {
            self.coefficients = Coefficients::design(kind, rate, frequency, q, gain_db);
            self.key = key;
        }
    }

    pub fn channel(&mut self, channel: usize, input: f32) -> f32 {
        let c = self.coefficients;
        let output = c.b0 * input + self.z1[channel];
        self.z1[channel] = flush(c.b1 * input - c.a1 * output + self.z2[channel]);
        self.z2[channel] = flush(c.b2 * input - c.a2 * output);
        output
    }

    pub fn process(&mut self, frame: [f32; 2]) -> [f32; 2] {
        [self.channel(0, frame[0]), self.channel(1, frame[1])]
    }
}

#[derive(Clone)]
pub struct DelayLine {
    buffer: Vec<[f32; 2]>,
    index: usize,
}

impl DelayLine {
    pub fn new(seconds: f32, rate: f32) -> Self {
        Self { buffer: vec![[0.0; 2]; (seconds.max(0.0) * rate) as usize + 4], index: 0 }
    }

    pub fn capacity(&self) -> f32 {
        (self.buffer.len() - 2) as f32
    }

    pub fn read(&self, delay: f32) -> [f32; 2] {
        let length = self.buffer.len();
        let delay = delay.clamp(1.0, (length - 2) as f32);
        let position = (self.index as f32 - delay).rem_euclid(length as f32);
        let lower = position.floor() as usize % length;
        let upper = (lower + 1) % length;
        let fraction = position - position.floor();
        let (a, b) = (self.buffer[lower], self.buffer[upper]);
        [a[0] + (b[0] - a[0]) * fraction, a[1] + (b[1] - a[1]) * fraction]
    }

    pub fn push(&mut self, frame: [f32; 2]) {
        self.buffer[self.index] = [flush(frame[0]), flush(frame[1])];
        self.index = (self.index + 1) % self.buffer.len();
    }
}

#[derive(Clone)]
struct Comb {
    buffer: Vec<f32>,
    index: usize,
    filtered: f32,
}

impl Comb {
    fn new(length: usize) -> Self {
        Self { buffer: vec![0.0; length.max(1)], index: 0, filtered: 0.0 }
    }

    fn process(&mut self, input: f32, feedback: f32, damping: f32) -> f32 {
        let output = self.buffer[self.index];
        self.filtered = flush(output * (1.0 - damping) + self.filtered * damping);
        self.buffer[self.index] = flush(input + self.filtered * feedback);
        self.index = (self.index + 1) % self.buffer.len();
        output
    }
}

#[derive(Clone)]
struct Allpass {
    buffer: Vec<f32>,
    index: usize,
}

impl Allpass {
    fn new(length: usize) -> Self {
        Self { buffer: vec![0.0; length.max(1)], index: 0 }
    }

    fn process(&mut self, input: f32) -> f32 {
        let buffered = self.buffer[self.index];
        self.buffer[self.index] = flush(input + buffered * 0.5);
        self.index = (self.index + 1) % self.buffer.len();
        buffered - input
    }
}

const COMB_TUNING: [usize; 8] = [1116, 1188, 1277, 1356, 1422, 1491, 1557, 1617];
const ALLPASS_TUNING: [usize; 4] = [556, 441, 341, 225];
const STEREO_SPREAD: usize = 23;
const REVERB_INPUT: f32 = 0.015;
const REVERB_WET: f32 = 3.0;
const MAX_PRE_DELAY: f32 = 0.5;

#[derive(Clone)]
pub struct Reverb {
    combs: [Vec<Comb>; 2],
    allpasses: [Vec<Allpass>; 2],
    pre_delay: DelayLine,
}

impl Reverb {
    pub fn new(rate: f32) -> Self {
        let scale = rate / 44100.0;
        let combs = |offset: usize| COMB_TUNING.iter().map(|length| Comb::new(((length + offset) as f32 * scale) as usize)).collect();
        let allpasses = |offset: usize| ALLPASS_TUNING.iter().map(|length| Allpass::new(((length + offset) as f32 * scale) as usize)).collect();
        Self { combs: [combs(0), combs(STEREO_SPREAD)], allpasses: [allpasses(0), allpasses(STEREO_SPREAD)], pre_delay: DelayLine::new(MAX_PRE_DELAY, rate) }
    }

    pub fn process(&mut self, frame: [f32; 2], size: f32, damping: f32, width: f32, pre_delay: f32, rate: f32) -> [f32; 2] {
        let delayed = if pre_delay > 0.0 { self.pre_delay.read(pre_delay * rate) } else { frame };
        self.pre_delay.push(frame);
        let input = (delayed[0] + delayed[1]) * REVERB_INPUT;
        let feedback = 0.7 + size.clamp(0.0, 1.0) * 0.28;
        let damping = damping.clamp(0.0, 1.0) * 0.4;
        let mut out = [0.0; 2];
        for channel in 0..2 {
            let mut sum = 0.0;
            for comb in self.combs[channel].iter_mut() {
                sum += comb.process(input, feedback, damping);
            }
            for allpass in self.allpasses[channel].iter_mut() {
                sum = allpass.process(sum);
            }
            out[channel] = sum * REVERB_WET;
        }
        let width = width.clamp(0.0, 1.0);
        let (direct, cross) = (width * 0.5 + 0.5, (1.0 - width) * 0.5);
        [out[0] * direct + out[1] * cross, out[1] * direct + out[0] * cross]
    }
}

#[derive(Clone)]
pub struct Rng(u32);

impl Rng {
    pub fn new(seed: u32) -> Self {
        Self(seed.max(1))
    }

    pub fn next_u32(&mut self) -> u32 {
        let mut value = self.0;
        value ^= value << 13;
        value ^= value >> 17;
        value ^= value << 5;
        self.0 = value;
        value
    }

    pub fn unit(&mut self) -> f32 {
        (self.next_u32() >> 8) as f32 / (1u32 << 24) as f32
    }

    pub fn signed(&mut self) -> f32 {
        self.unit() * 2.0 - 1.0
    }
}

pub fn seed() -> u32 {
    use std::sync::atomic::{AtomicU32, Ordering};
    static SEED: AtomicU32 = AtomicU32::new(0x9E37_79B9);
    SEED.fetch_add(0x6D2B_79F5, Ordering::Relaxed)
}

pub fn poly_blep(phase: f32, step: f32) -> f32 {
    if step <= 0.0 {
        return 0.0;
    }
    if phase < step {
        let t = phase / step;
        t + t - t * t - 1.0
    } else if phase > 1.0 - step {
        let t = (phase - 1.0) / step;
        t * t + t + t + 1.0
    } else {
        0.0
    }
}

pub fn saw(phase: f32, step: f32) -> f32 {
    2.0 * phase - 1.0 - poly_blep(phase, step)
}

pub fn square(phase: f32, step: f32, width: f32) -> f32 {
    let width = width.clamp(0.01, 0.99);
    let naive = if phase < width { 1.0 } else { -1.0 };
    naive + poly_blep(phase, step) - poly_blep((phase + 1.0 - width) % 1.0, step)
}

pub fn triangle(phase: f32) -> f32 {
    1.0 - 4.0 * (phase - 0.5).abs()
}

pub fn advance(phase: &mut f32, step: f32) {
    *phase += step;
    if *phase >= 1.0 || *phase < 0.0 {
        *phase = phase.rem_euclid(1.0);
    }
}

pub fn equal_power_pan(pan: f32) -> [f32; 2] {
    let angle = (pan.clamp(-1.0, 1.0) + 1.0) * std::f32::consts::FRAC_PI_4;
    [angle.cos() * std::f32::consts::SQRT_2, angle.sin() * std::f32::consts::SQRT_2]
}

#[derive(Clone, Copy, Default)]
pub struct Edge(bool);

impl Edge {
    pub fn rising(&mut self, value: f32) -> bool {
        let high = value > 0.5;
        let rose = high && !self.0;
        self.0 = high;
        rose
    }

    pub fn falling(&mut self, value: f32) -> bool {
        let high = value > 0.5;
        let fell = !high && self.0;
        self.0 = high;
        fell
    }
}
