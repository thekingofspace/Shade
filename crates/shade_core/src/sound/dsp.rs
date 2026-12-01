use std::f32::consts::{PI, TAU};

use crate::instance::sound::ModifierState;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EffectKind {
    Equalizer,
    LowPass,
    HighPass,
    Echo,
    Reverb,
    Distortion,
    Gain,
    Tremolo,
    Chorus,
    Pan,
    Compressor,
}

impl EffectKind {
    pub fn from_class(class: &str) -> Option<Self> {
        Some(match class {
            "SoundEqualizer" => Self::Equalizer,
            "SoundLowPass" => Self::LowPass,
            "SoundHighPass" => Self::HighPass,
            "SoundEcho" => Self::Echo,
            "SoundReverb" => Self::Reverb,
            "SoundDistortion" => Self::Distortion,
            "SoundGain" => Self::Gain,
            "SoundTremolo" => Self::Tremolo,
            "SoundChorus" => Self::Chorus,
            "SoundPan" => Self::Pan,
            "SoundCompressor" => Self::Compressor,
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, Default)]
struct Coefficients {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
}

#[derive(Clone, Default)]
pub struct Biquad {
    coefficients: Coefficients,
    z1: [f32; 2],
    z2: [f32; 2],
}

impl Biquad {
    fn process(&mut self, channel: usize, input: f32) -> f32 {
        let c = self.coefficients;
        let output = c.b0 * input + self.z1[channel];
        self.z1[channel] = c.b1 * input - c.a1 * output + self.z2[channel];
        self.z2[channel] = c.b2 * input - c.a2 * output;
        output
    }
}

fn normalize(b0: f32, b1: f32, b2: f32, a0: f32, a1: f32, a2: f32) -> Coefficients {
    Coefficients { b0: b0 / a0, b1: b1 / a0, b2: b2 / a0, a1: a1 / a0, a2: a2 / a0 }
}

fn angular(rate: f32, frequency: f32) -> (f32, f32) {
    let omega = TAU * frequency.clamp(10.0, rate * 0.45) / rate;
    (omega.cos(), omega.sin())
}

fn low_pass(rate: f32, frequency: f32, q: f32) -> Coefficients {
    let (cos, sin) = angular(rate, frequency);
    let alpha = sin / (2.0 * q.max(0.05));
    normalize((1.0 - cos) / 2.0, 1.0 - cos, (1.0 - cos) / 2.0, 1.0 + alpha, -2.0 * cos, 1.0 - alpha)
}

fn high_pass(rate: f32, frequency: f32, q: f32) -> Coefficients {
    let (cos, sin) = angular(rate, frequency);
    let alpha = sin / (2.0 * q.max(0.05));
    normalize((1.0 + cos) / 2.0, -(1.0 + cos), (1.0 + cos) / 2.0, 1.0 + alpha, -2.0 * cos, 1.0 - alpha)
}

fn peaking(rate: f32, frequency: f32, q: f32, gain_db: f32) -> Coefficients {
    let (cos, sin) = angular(rate, frequency);
    let amplitude = 10f32.powf(gain_db / 40.0);
    let alpha = sin / (2.0 * q);
    normalize(1.0 + alpha * amplitude, -2.0 * cos, 1.0 - alpha * amplitude, 1.0 + alpha / amplitude, -2.0 * cos, 1.0 - alpha / amplitude)
}

fn shelf(rate: f32, frequency: f32, gain_db: f32, high: bool) -> Coefficients {
    let (cos, sin) = angular(rate, frequency);
    let amplitude = 10f32.powf(gain_db / 40.0);
    let alpha = sin / 2.0 * std::f32::consts::SQRT_2;
    let root = 2.0 * amplitude.sqrt() * alpha;
    let sign = if high { -1.0 } else { 1.0 };
    let (plus, minus) = (amplitude + 1.0, amplitude - 1.0);
    normalize(
        amplitude * (plus - sign * minus * cos + root),
        sign * 2.0 * amplitude * (minus - sign * plus * cos),
        amplitude * (plus - sign * minus * cos - root),
        plus + sign * minus * cos + root,
        -sign * 2.0 * (minus + sign * plus * cos),
        plus + sign * minus * cos - root,
    )
}

#[derive(Clone)]
pub struct Comb {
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
        self.filtered = output * (1.0 - damping) + self.filtered * damping;
        self.buffer[self.index] = input + self.filtered * feedback;
        self.index = (self.index + 1) % self.buffer.len();
        output
    }
}

#[derive(Clone)]
pub struct Allpass {
    buffer: Vec<f32>,
    index: usize,
}

impl Allpass {
    fn new(length: usize) -> Self {
        Self { buffer: vec![0.0; length.max(1)], index: 0 }
    }

    fn process(&mut self, input: f32) -> f32 {
        let buffered = self.buffer[self.index];
        let output = buffered - input;
        self.buffer[self.index] = input + buffered * 0.5;
        self.index = (self.index + 1) % self.buffer.len();
        output
    }
}

const COMB_TUNING: [usize; 4] = [1116, 1188, 1277, 1356];
const ALLPASS_TUNING: [usize; 2] = [556, 441];
const STEREO_SPREAD: usize = 23;
const MAX_ECHO_SECONDS: f32 = 2.0;
const MAX_CHORUS_SECONDS: f32 = 0.05;

pub enum Effect {
    Filter { biquad: Biquad, key: (f32, f32) },
    Equalizer { bands: [Biquad; 3], key: (f32, f32, f32) },
    Echo { buffer: Vec<[f32; 2]>, index: usize },
    Reverb { combs: [Vec<Comb>; 2], allpasses: [Vec<Allpass>; 2] },
    Distortion,
    Gain,
    Tremolo { phase: f32 },
    Chorus { buffer: Vec<[f32; 2]>, index: usize, phase: f32 },
    Pan,
    Compressor { envelope: f32 },
}

impl Effect {
    pub fn new(kind: EffectKind, rate: f32) -> Self {
        let scale = rate / 44100.0;
        match kind {
            EffectKind::LowPass | EffectKind::HighPass => Self::Filter { biquad: Biquad::default(), key: (-1.0, -1.0) },
            EffectKind::Equalizer => Self::Equalizer { bands: Default::default(), key: (f32::NAN, f32::NAN, f32::NAN) },
            EffectKind::Echo => Self::Echo { buffer: vec![[0.0; 2]; (rate * MAX_ECHO_SECONDS) as usize + 1], index: 0 },
            EffectKind::Reverb => {
                let combs = |offset: usize| COMB_TUNING.iter().map(|length| Comb::new(((length + offset) as f32 * scale) as usize)).collect();
                let allpasses = |offset: usize| ALLPASS_TUNING.iter().map(|length| Allpass::new(((length + offset) as f32 * scale) as usize)).collect();
                Self::Reverb { combs: [combs(0), combs(STEREO_SPREAD)], allpasses: [allpasses(0), allpasses(STEREO_SPREAD)] }
            }
            EffectKind::Distortion => Self::Distortion,
            EffectKind::Gain => Self::Gain,
            EffectKind::Tremolo => Self::Tremolo { phase: 0.0 },
            EffectKind::Chorus => Self::Chorus { buffer: vec![[0.0; 2]; (rate * MAX_CHORUS_SECONDS) as usize + 2], index: 0, phase: 0.0 },
            EffectKind::Pan => Self::Pan,
            EffectKind::Compressor => Self::Compressor { envelope: 0.0 },
        }
    }

    pub fn process(&mut self, kind: EffectKind, frame: [f32; 2], settings: &ModifierState, rate: f32) -> [f32; 2] {
        if !settings.enabled {
            return frame;
        }
        match self {
            Self::Filter { biquad, key } => {
                let wanted = (settings.cutoff, settings.resonance);
                if *key != wanted {
                    biquad.coefficients = if kind == EffectKind::LowPass {
                        low_pass(rate, settings.cutoff, settings.resonance)
                    } else {
                        high_pass(rate, settings.cutoff, settings.resonance)
                    };
                    *key = wanted;
                }
                [biquad.process(0, frame[0]), biquad.process(1, frame[1])]
            }
            Self::Equalizer { bands, key } => {
                let wanted = (settings.low_gain, settings.mid_gain, settings.high_gain);
                if *key != wanted {
                    bands[0].coefficients = shelf(rate, 250.0, settings.low_gain, false);
                    bands[1].coefficients = peaking(rate, 1000.0, 0.8, settings.mid_gain);
                    bands[2].coefficients = shelf(rate, 4000.0, settings.high_gain, true);
                    *key = wanted;
                }
                let mut output = frame;
                for band in bands.iter_mut() {
                    output = [band.process(0, output[0]), band.process(1, output[1])];
                }
                output
            }
            Self::Echo { buffer, index } => {
                let delay = ((settings.delay_time * rate) as usize).clamp(1, buffer.len() - 1);
                let read = (*index + buffer.len() - delay) % buffer.len();
                let echoed = buffer[read];
                buffer[*index] = [frame[0] + echoed[0] * settings.feedback, frame[1] + echoed[1] * settings.feedback];
                *index = (*index + 1) % buffer.len();
                [frame[0] + echoed[0] * settings.mix, frame[1] + echoed[1] * settings.mix]
            }
            Self::Reverb { combs, allpasses } => {
                let feedback = 0.7 + settings.room_size * 0.28;
                let damping = settings.damping * 0.4;
                let input = (frame[0] + frame[1]) * 0.015;
                let mut wet = [0.0; 2];
                for channel in 0..2 {
                    let mut sum = 0.0;
                    for comb in combs[channel].iter_mut() {
                        sum += comb.process(input, feedback, damping);
                    }
                    for allpass in allpasses[channel].iter_mut() {
                        sum = allpass.process(sum);
                    }
                    wet[channel] = sum;
                }
                [frame[0] * (1.0 - settings.mix) + wet[0] * settings.mix * 3.0, frame[1] * (1.0 - settings.mix) + wet[1] * settings.mix * 3.0]
            }
            Self::Distortion => {
                let shape = |sample: f32| (sample * settings.drive).tanh() / settings.drive.tanh().max(1e-3);
                [frame[0] + (shape(frame[0]) - frame[0]) * settings.mix, frame[1] + (shape(frame[1]) - frame[1]) * settings.mix]
            }
            Self::Gain => [frame[0] * settings.volume, frame[1] * settings.volume],
            Self::Tremolo { phase } => {
                *phase = (*phase + settings.rate / rate) % 1.0;
                let amount = 1.0 - settings.depth * (0.5 + 0.5 * (*phase * TAU).sin());
                [frame[0] * amount, frame[1] * amount]
            }
            Self::Chorus { buffer, index, phase } => {
                *phase = (*phase + settings.rate / rate) % 1.0;
                buffer[*index] = frame;
                let length = buffer.len();
                let base = 0.012 * rate;
                let sweep = settings.depth * 0.008 * rate;
                let mut wet = [0.0; 2];
                for (channel, offset) in [0.0f32, 0.25].into_iter().enumerate() {
                    let delay = (base + sweep * (0.5 + 0.5 * ((*phase + offset) * TAU).sin())).clamp(1.0, (length - 2) as f32);
                    let position = (*index as f32 - delay).rem_euclid(length as f32);
                    let lower = position.floor() as usize % length;
                    let upper = (lower + 1) % length;
                    let fraction = position.fract();
                    wet[channel] = buffer[lower][channel] * (1.0 - fraction) + buffer[upper][channel] * fraction;
                }
                *index = (*index + 1) % length;
                [frame[0] * (1.0 - settings.mix * 0.5) + wet[0] * settings.mix, frame[1] * (1.0 - settings.mix * 0.5) + wet[1] * settings.mix]
            }
            Self::Pan => {
                let angle = (settings.pan.clamp(-1.0, 1.0) + 1.0) * PI / 4.0;
                let (left, right) = (angle.cos() * std::f32::consts::SQRT_2, angle.sin() * std::f32::consts::SQRT_2);
                [frame[0] * left, frame[1] * right]
            }
            Self::Compressor { envelope } => {
                let level = frame[0].abs().max(frame[1].abs());
                let time = if level > *envelope { settings.attack } else { settings.release };
                let coefficient = (-1.0 / (time.max(1e-4) * rate)).exp();
                *envelope = level + coefficient * (*envelope - level);
                let level_db = 20.0 * envelope.max(1e-6).log10();
                let over = (level_db - settings.threshold).max(0.0);
                let reduction = over - over / settings.ratio.max(1.0);
                let gain = 10f32.powf(-reduction / 20.0);
                [frame[0] * gain, frame[1] * gain]
            }
        }
    }
}

pub const OPEN_CUTOFF: f32 = 20000.0;
const OCCLUSION_RELEASE: f32 = 0.25;
const OCCLUSION_BLOCK: u32 = 32;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Occlusion {
    pub gain: f32,
    pub cutoff: f32,
    pub smoothing: f32,
}

impl Occlusion {
    pub const OPEN: Self = Self { gain: 1.0, cutoff: OPEN_CUTOFF, smoothing: OCCLUSION_RELEASE };

    pub fn is_open(&self) -> bool {
        self.gain >= 0.9999 && self.cutoff >= OPEN_CUTOFF * 0.999
    }

    fn sanitized(self) -> Self {
        let finite = |value: f32, fallback: f32| if value.is_finite() { value } else { fallback };
        Self {
            gain: finite(self.gain, 1.0).clamp(0.0, 1.0),
            cutoff: finite(self.cutoff, OPEN_CUTOFF).clamp(20.0, OPEN_CUTOFF),
            smoothing: finite(self.smoothing, OCCLUSION_RELEASE).max(0.0),
        }
    }
}

pub struct Occluder {
    gain: f64,
    log_cutoff: f64,
    cutoff: f32,
    filter: Biquad,
    filtered: f32,
    counter: u32,
    steps: (f32, f32, f64, f64),
}

impl Occluder {
    pub fn new(start: Option<Occlusion>) -> Self {
        let start = start.unwrap_or(Occlusion::OPEN).sanitized();
        Self {
            gain: start.gain as f64,
            log_cutoff: (start.cutoff as f64).ln(),
            cutoff: start.cutoff,
            filter: Biquad::default(),
            filtered: -1.0,
            counter: 0,
            steps: (f32::NAN, 0.0, 1.0, 1.0),
        }
    }

    pub fn gain(&self) -> f32 {
        self.gain as f32
    }

    pub fn cutoff(&self) -> f32 {
        self.cutoff
    }

    fn steps(&mut self, smoothing: f32, rate: f32) -> (f64, f64) {
        if self.steps.0 != smoothing || self.steps.1 != rate {
            let samples = smoothing as f64 / 3.0 * rate as f64;
            let step = |count: f64| if samples <= 1.0 { 1.0 } else { 1.0 - (-count / samples).exp() };
            self.steps = (smoothing, rate, step(1.0), step(OCCLUSION_BLOCK as f64));
        }
        (self.steps.2, self.steps.3)
    }

    pub fn process(&mut self, frame: [f32; 2], target: Option<Occlusion>, rate: f32) -> [f32; 2] {
        let target = target.unwrap_or(Occlusion::OPEN).sanitized();
        let goal = (target.cutoff as f64).ln();
        let goal_gain = target.gain as f64;
        if target.is_open() && self.gain == goal_gain && self.log_cutoff == goal {
            return frame;
        }
        let (sample_step, block_step) = self.steps(target.smoothing, rate);
        self.gain += (goal_gain - self.gain) * sample_step;
        if (self.gain - goal_gain).abs() < 1e-5 {
            self.gain = goal_gain;
        }
        if self.counter % OCCLUSION_BLOCK == 0 {
            self.log_cutoff += (goal - self.log_cutoff) * block_step;
            if (self.log_cutoff - goal).abs() < 1e-4 {
                self.log_cutoff = goal;
            }
            self.cutoff = self.log_cutoff.exp() as f32;
        }
        self.counter = self.counter.wrapping_add(1);
        let cutoff = self.cutoff;
        let gain = self.gain as f32;
        let mut output = [frame[0] * gain, frame[1] * gain];
        if cutoff >= OPEN_CUTOFF * 0.999 {
            self.filter = Biquad::default();
            self.filtered = -1.0;
            return output;
        }
        if (cutoff - self.filtered).abs() > self.filtered.abs() * 0.002 {
            self.filter.coefficients = low_pass(rate, cutoff, std::f32::consts::FRAC_1_SQRT_2);
            self.filtered = cutoff;
        }
        output = [self.filter.process(0, output[0]), self.filter.process(1, output[1])];
        output
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(frequency: f32, rate: f32, length: usize) -> Vec<[f32; 2]> {
        (0..length).map(|index| (index as f32 / rate * TAU * frequency).sin()).map(|sample| [sample, sample]).collect()
    }

    fn energy(frames: &[[f32; 2]]) -> f32 {
        frames.iter().map(|frame| frame[0] * frame[0]).sum::<f32>() / frames.len() as f32
    }

    fn run(kind: EffectKind, settings: &ModifierState, input: &[[f32; 2]], rate: f32) -> Vec<[f32; 2]> {
        let mut effect = Effect::new(kind, rate);
        input.iter().map(|frame| effect.process(kind, *frame, settings, rate)).collect()
    }

    #[test]
    fn filters_shape_frequencies() {
        let rate = 48000.0;
        let high = tone(8000.0, rate, 4800);
        let low = tone(100.0, rate, 4800);
        let muffle = ModifierState { cutoff: 500.0, ..ModifierState::default() };
        assert!(energy(&run(EffectKind::LowPass, &muffle, &high, rate)[480..]) < energy(&high) * 0.05);
        assert!(energy(&run(EffectKind::LowPass, &muffle, &low, rate)[480..]) > energy(&low) * 0.8);
        let thin = ModifierState { cutoff: 2000.0, ..ModifierState::default() };
        assert!(energy(&run(EffectKind::HighPass, &thin, &low, rate)[480..]) < energy(&low) * 0.05);
        let disabled = ModifierState { enabled: false, ..muffle };
        assert_eq!(run(EffectKind::LowPass, &disabled, &high, rate), high);
    }

    #[test]
    fn occluder_muffles_quiets_and_glides() {
        let rate = 48000.0;
        let high = tone(6000.0, rate, 9600);
        let low = tone(120.0, rate, 9600);
        let blocked = Occlusion { gain: 0.5, cutoff: 500.0, smoothing: 0.0 };
        let run_occluder = |input: &[[f32; 2]], target: Option<Occlusion>, start: Option<Occlusion>| {
            let mut occluder = Occluder::new(start);
            input.iter().map(|frame| occluder.process(*frame, target, rate)).collect::<Vec<_>>()
        };
        assert_eq!(run_occluder(&high, None, None), high, "an open occluder passes sound through untouched");
        let muffled = run_occluder(&high, Some(blocked), Some(blocked));
        assert!(energy(&muffled[960..]) < energy(&high) * 0.01, "high frequencies are cut");
        let quieter = run_occluder(&low, Some(blocked), Some(blocked));
        let ratio = energy(&quieter[960..]) / energy(&low[960..]);
        assert!((ratio - 0.25).abs() < 0.05, "the gain halves the amplitude: {ratio}");
        let mut occluder = Occluder::new(None);
        let gliding = Occlusion { smoothing: 0.3, ..blocked };
        for frame in &high[..4800] {
            occluder.process(*frame, Some(gliding), rate);
        }
        assert!(occluder.gain() < 0.9 && occluder.gain() > 0.5, "halfway through the glide: {}", occluder.gain());
        assert!(occluder.cutoff() < OPEN_CUTOFF && occluder.cutoff() > 500.0);
        for _ in 0..3 {
            for frame in &high {
                occluder.process(*frame, Some(gliding), rate);
            }
        }
        assert!((occluder.gain() - 0.5).abs() < 0.01 && (occluder.cutoff() - 500.0).abs() < 5.0, "the glide settles on the target");
        for _ in 0..8 {
            for frame in &high {
                occluder.process(*frame, None, rate);
            }
        }
        assert_eq!(occluder.gain(), 1.0);
        assert!(occluder.cutoff() >= OPEN_CUTOFF * 0.999, "clearing the target opens the occluder again");
    }

    #[test]
    fn time_effects_stay_bounded_and_audible() {
        let rate = 48000.0;
        let mut input = vec![[0.0; 2]; 24000];
        input[0] = [1.0, 1.0];
        let echo = run(EffectKind::Echo, &ModifierState { delay_time: 0.1, ..ModifierState::default() }, &input, rate);
        assert!(echo[4800][0].abs() > 0.1, "an echo arrives after the delay time");
        for kind in [EffectKind::Reverb, EffectKind::Chorus, EffectKind::Tremolo, EffectKind::Compressor, EffectKind::Distortion, EffectKind::Equalizer] {
            let output = run(kind, &ModifierState { high_gain: 6.0, ..ModifierState::default() }, &tone(440.0, rate, 24000), rate);
            assert!(output.iter().all(|frame| frame[0].is_finite() && frame[0].abs() < 4.0), "{kind:?} stays bounded");
        }
    }
}
