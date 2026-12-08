use std::collections::VecDeque;
use std::f32::consts::{FRAC_PI_2, PI, TAU};
use std::sync::Arc;

use super::Pcm;
use super::kit::{
    DelayLine, Edge, FilterType, Reverb, Rng, StereoBiquad, advance, db_to_gain, equal_power_pan, flush, gain_to_db, saw, seed, smoothing, square, triangle,
};

#[derive(Clone, Default)]
pub struct NodeSetup {
    pub choice: usize,
    pub toggle: bool,
    pub steps: Vec<f32>,
    pub pcm: Option<Arc<Pcm>>,
    pub slot: usize,
}

#[derive(Clone, Copy, Default)]
pub struct InputFrame {
    pub frame: [f32; 2],
    pub active: bool,
}

pub struct Context<'a> {
    pub rate: f32,
    pub dt: f32,
    pub time: f64,
    pub parameters: &'a [f32],
    pub inputs: &'a [InputFrame],
    pub events: &'a mut Vec<(usize, f32)>,
    pub output: [f32; 2],
    pub finished: bool,
}

#[derive(Clone, Copy)]
pub enum Pure {
    Constant,
    Time,
    NoteToFrequency,
    Quantize(usize),
    StereoWidth,
    Pan,
    Mixer,
    Gain,
    Multiply,
    Add,
    Math(usize),
    Function(usize),
    Crossfade,
    MapRange(bool),
    Clamp,
    Compare(usize),
    Switch,
    StereoSplit,
    StereoJoin,
    Join,
    Mono,
    Merge,
    Splitter,
    Output,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    Idle,
    Attack,
    Decay,
    Sustain,
    Release,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DrumKind {
    Kick,
    Snare,
    HiHat,
}

pub enum Processor {
    Pure(Pure),
    Oscillator { waveform: usize, phase: f32, sync: Edge },
    Noise { color: usize, rng: [Rng; 2], pink: [[f32; 3]; 2], brown: [f32; 2] },
    Sample { pcm: Option<Arc<Pcm>>, looped: bool, cursor: f64, playing: bool, trigger: Edge, stop: Edge, pending: VecDeque<f64> },
    Fm { carrier: f32, modulator: f32, previous: f32 },
    Supersaw { phases: [f32; 7], gains: [[f32; 2]; 7], spread: f32 },
    Pluck { buffer: Vec<f32>, length: usize, index: usize, trigger: Edge, rng: Rng },
    Drum { kind: DrumKind, age: f32, phase: f32, active: bool, trigger: Edge, rng: Rng, filter: StereoBiquad },
    Parameter { slot: usize, value: f32, ready: bool },
    StreamInput { slot: usize },
    Random { trigger: Edge, rng: Rng, unit: f32 },
    Lfo { waveform: usize, phase: f32, held: f32, rng: Rng },
    Adsr { stage: Stage, level: f32, from: f32, gate: bool },
    Envelope { trigger: Edge, age: f32, active: bool },
    Clock { position: f64 },
    Sequencer { steps: Vec<f32>, mode: usize, index: usize, started: bool, forward: bool, clock: Edge, reset: Edge, rng: Rng },
    Slew { value: [f32; 2], ready: bool },
    SampleAndHold { trigger: Edge, held: [f32; 2] },
    Follower { level: f32 },
    Counter { trigger: Edge, reset: Edge, count: f32 },
    Start { fired: bool },
    DelayTrigger { trigger: Edge, pending: VecDeque<f64> },
    Repeat { trigger: Edge, remaining: u32, next: f64 },
    Chance { trigger: Edge, open: bool, rng: Rng },
    Filter { kind: FilterType, biquad: StereoBiquad },
    Equalizer { bands: [StereoBiquad; 3] },
    Vowel { bands: [StereoBiquad; 3] },
    Comb { line: DelayLine },
    Delay { line: DelayLine, tone: [f32; 2], ping_pong: bool },
    Reverb { reverb: Box<Reverb> },
    Chorus { line: DelayLine, phase: f32 },
    Flanger { line: DelayLine, phase: f32 },
    Phaser { stages: [[[f32; 2]; 4]; 2], phase: f32, last: [f32; 2] },
    Distortion { shape: usize },
    Bitcrusher { held: [f32; 2], counter: f32 },
    RingModulator { phase: f32 },
    Tremolo { phase: f32 },
    AutoPan { phase: f32 },
    Compressor { envelope: f32 },
    Limiter { envelope: f32 },
    Gate { envelope: f32, gain: f32 },
    PitchShift { line: DelayLine, phase: f32 },
    Event { slot: usize, trigger: Edge },
    Marker { slot: usize, repeat: bool, next: f64 },
    End { trigger: Edge },
}

const SUPERSAW_OFFSETS: [f32; 7] = [-0.110_023_13, -0.062_884_39, -0.019_523_56, 0.0, 0.019_912_21, 0.062_165_38, 0.107_452_42];
const SUPERSAW_PANS: [f32; 7] = [-1.0, -0.66, -0.33, 0.0, 0.33, 0.66, 1.0];
const SUPERSAW_LEVEL: f32 = 0.378;
const FORMANTS: [[f32; 3]; 5] = [[800.0, 1150.0, 2900.0], [350.0, 2000.0, 2800.0], [300.0, 2300.0, 3000.0], [450.0, 800.0, 2830.0], [325.0, 700.0, 2530.0]];
const FORMANT_GAINS: [f32; 3] = [2.0, 1.4, 0.8];
const SCALE_DEGREES: [&[f32]; 7] = [
    &[0.0, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0, 10.0, 11.0],
    &[0.0, 2.0, 4.0, 5.0, 7.0, 9.0, 11.0],
    &[0.0, 2.0, 3.0, 5.0, 7.0, 8.0, 10.0],
    &[0.0, 2.0, 4.0, 7.0, 9.0],
    &[0.0, 3.0, 5.0, 6.0, 7.0, 10.0],
    &[0.0, 2.0, 3.0, 5.0, 7.0, 9.0, 10.0],
    &[0.0, 2.0, 3.0, 5.0, 7.0, 8.0, 11.0],
];
const MAX_DELAY: f32 = 4.1;
const MAX_COMB: f32 = 0.06;
const MAX_CHORUS: f32 = 0.06;
const MAX_FLANGER: f32 = 0.02;
const MAX_PITCH_WINDOW: f32 = 0.35;
const MAX_PENDING_TRIGGERS: usize = 256;
const DECAY_SCALE: f32 = 6.9;

fn mono(value: f32) -> [f32; 2] {
    [value, value]
}

fn mix(dry: [f32; 2], wet: [f32; 2], amount: f32) -> [f32; 2] {
    [dry[0] * (1.0 - amount) + wet[0] * amount, dry[1] * (1.0 - amount) + wet[1] * amount]
}

fn quantize(note: f32, root: f32, scale: usize) -> f32 {
    let degrees = SCALE_DEGREES[scale.min(SCALE_DEGREES.len() - 1)];
    let relative = note - root;
    let octave = (relative / 12.0).floor();
    let within = relative - octave * 12.0;
    let mut best = 0.0;
    let mut distance = f32::MAX;
    for degree in degrees.iter().copied().chain(std::iter::once(12.0)) {
        if (degree - within).abs() < distance {
            distance = (degree - within).abs();
            best = degree;
        }
    }
    root + octave * 12.0 + best
}

fn math(operation: usize, a: f32, b: f32) -> f32 {
    match operation {
        0 => a + b,
        1 => a - b,
        2 => a * b,
        3 => {
            if b.abs() < 1e-9 {
                0.0
            } else {
                a / b
            }
        }
        4 => a.min(b),
        5 => a.max(b),
        6 => a.abs().powf(b) * a.signum(),
        _ => {
            if b.abs() < 1e-9 {
                0.0
            } else {
                a.rem_euclid(b)
            }
        }
    }
}

fn function(kind: usize, x: f32) -> f32 {
    match kind {
        0 => x.abs(),
        1 => -x,
        2 => (x * TAU).sin(),
        3 => (x * TAU).cos(),
        4 => x.tanh(),
        5 => x.floor(),
        6 => x.round(),
        7 => x.max(0.0).sqrt(),
        8 => x.min(40.0).exp(),
        9 => db_to_gain(x),
        10 => gain_to_db(x),
        _ => {
            if x > 0.0 {
                1.0
            } else if x < 0.0 {
                -1.0
            } else {
                0.0
            }
        }
    }
}

fn compare(kind: usize, a: f32, b: f32) -> bool {
    match kind {
        0 => a > b,
        1 => a < b,
        2 => a >= b,
        3 => a <= b,
        4 => (a - b).abs() < 1e-4,
        _ => (a - b).abs() >= 1e-4,
    }
}

fn shape(kind: usize, sample: f32) -> f32 {
    match kind {
        0 => sample.tanh(),
        1 => sample.clamp(-1.0, 1.0),
        2 => {
            let wrapped = (sample + 1.0) * 0.25;
            1.0 - 4.0 * ((wrapped - wrapped.floor()) - 0.5).abs()
        }
        3 => {
            if sample >= 0.0 {
                1.0 - (-sample).exp()
            } else {
                -(1.0 - sample.exp()) * 0.8
            }
        }
        _ => {
            let clipped = sample.clamp(-1.0, 1.0);
            clipped.signum() * clipped.abs().powf(0.25)
        }
    }
}

fn drum(kind: DrumKind) -> Processor {
    Processor::Drum { kind, age: 0.0, phase: 0.0, active: false, trigger: Edge::default(), rng: Rng::new(seed()), filter: StereoBiquad::default() }
}

pub fn build(name: &str, setup: &NodeSetup, rate: f32) -> Processor {
    match name {
        "Oscillator" => Processor::Oscillator { waveform: setup.choice, phase: 0.0, sync: Edge::default() },
        "Noise" => Processor::Noise { color: setup.choice, rng: [Rng::new(seed()), Rng::new(seed())], pink: [[0.0; 3]; 2], brown: [0.0; 2] },
        "Sample" => Processor::Sample { pcm: setup.pcm.clone(), looped: setup.toggle, cursor: 0.0, playing: false, trigger: Edge::default(), stop: Edge::default(), pending: VecDeque::new() },
        "FMOscillator" => Processor::Fm { carrier: 0.0, modulator: 0.0, previous: 0.0 },
        "Supersaw" => {
            let mut rng = Rng::new(seed());
            Processor::Supersaw { phases: std::array::from_fn(|_| rng.unit()), gains: [[1.0; 2]; 7], spread: f32::NAN }
        }
        "Pluck" => Processor::Pluck { buffer: vec![0.0; (rate / 20.0) as usize + 2], length: 0, index: 0, trigger: Edge::default(), rng: Rng::new(seed()) },
        "Kick" => drum(DrumKind::Kick),
        "Snare" => drum(DrumKind::Snare),
        "HiHat" => drum(DrumKind::HiHat),
        "Constant" => Processor::Pure(Pure::Constant),
        "Parameter" => Processor::Parameter { slot: setup.slot, value: 0.0, ready: false },
        super::nodes::STREAM_INPUT => Processor::StreamInput { slot: setup.slot },
        "Time" => Processor::Pure(Pure::Time),
        "Random" => Processor::Random { trigger: Edge::default(), rng: Rng::new(seed()), unit: 0.0 },
        "LFO" => {
            let mut rng = Rng::new(seed());
            let held = rng.signed();
            Processor::Lfo { waveform: setup.choice, phase: 0.0, held, rng }
        }
        "ADSR" => Processor::Adsr { stage: Stage::Idle, level: 0.0, from: 0.0, gate: false },
        "Envelope" => Processor::Envelope { trigger: Edge::default(), age: 0.0, active: false },
        "Clock" => Processor::Clock { position: 0.0 },
        "Sequencer" => Processor::Sequencer {
            steps: setup.steps.clone(),
            mode: setup.choice,
            index: 0,
            started: false,
            forward: true,
            clock: Edge::default(),
            reset: Edge::default(),
            rng: Rng::new(seed()),
        },
        "NoteToFrequency" => Processor::Pure(Pure::NoteToFrequency),
        "Quantize" => Processor::Pure(Pure::Quantize(setup.choice)),
        "Slew" => Processor::Slew { value: [0.0; 2], ready: false },
        "SampleAndHold" => Processor::SampleAndHold { trigger: Edge::default(), held: [0.0; 2] },
        "EnvelopeFollower" => Processor::Follower { level: 0.0 },
        "Counter" => Processor::Counter { trigger: Edge::default(), reset: Edge::default(), count: 0.0 },
        "Start" => Processor::Start { fired: false },
        "Wait" => Processor::DelayTrigger { trigger: Edge::default(), pending: VecDeque::new() },
        "Merge" => Processor::Pure(Pure::Merge),
        "Repeat" => Processor::Repeat { trigger: Edge::default(), remaining: 0, next: 0.0 },
        "Chance" => Processor::Chance { trigger: Edge::default(), open: false, rng: Rng::new(seed()) },
        "Filter" => Processor::Filter { kind: FilterType::from_index(setup.choice), biquad: StereoBiquad::default() },
        "Equalizer" => Processor::Equalizer { bands: Default::default() },
        "VowelFilter" => Processor::Vowel { bands: Default::default() },
        "CombFilter" => Processor::Comb { line: DelayLine::new(MAX_COMB, rate) },
        "Delay" => Processor::Delay { line: DelayLine::new(MAX_DELAY, rate), tone: [0.0; 2], ping_pong: setup.toggle },
        "Reverb" => Processor::Reverb { reverb: Box::new(Reverb::new(rate)) },
        "Chorus" => Processor::Chorus { line: DelayLine::new(MAX_CHORUS, rate), phase: 0.0 },
        "Flanger" => Processor::Flanger { line: DelayLine::new(MAX_FLANGER, rate), phase: 0.0 },
        "Phaser" => Processor::Phaser { stages: [[[0.0; 2]; 4]; 2], phase: 0.0, last: [0.0; 2] },
        "Distortion" => Processor::Distortion { shape: setup.choice },
        "Bitcrusher" => Processor::Bitcrusher { held: [0.0; 2], counter: f32::MAX },
        "RingModulator" => Processor::RingModulator { phase: 0.0 },
        "Tremolo" => Processor::Tremolo { phase: 0.0 },
        "AutoPan" => Processor::AutoPan { phase: 0.0 },
        "Compressor" => Processor::Compressor { envelope: 0.0 },
        "Limiter" => Processor::Limiter { envelope: 0.0 },
        "Gate" => Processor::Gate { envelope: 0.0, gain: 0.0 },
        "PitchShift" => Processor::PitchShift { line: DelayLine::new(MAX_PITCH_WINDOW, rate), phase: 0.0 },
        "StereoWidth" => Processor::Pure(Pure::StereoWidth),
        "Pan" => Processor::Pure(Pure::Pan),
        "Mixer" => Processor::Pure(Pure::Mixer),
        "Gain" => Processor::Pure(Pure::Gain),
        "Multiply" => Processor::Pure(Pure::Multiply),
        "Add" => Processor::Pure(Pure::Add),
        "Math" => Processor::Pure(Pure::Math(setup.choice)),
        "Function" => Processor::Pure(Pure::Function(setup.choice)),
        "Crossfade" => Processor::Pure(Pure::Crossfade),
        "MapRange" => Processor::Pure(Pure::MapRange(setup.toggle)),
        "Clamp" => Processor::Pure(Pure::Clamp),
        "Compare" => Processor::Pure(Pure::Compare(setup.choice)),
        "Switch" => Processor::Pure(Pure::Switch),
        "StereoSplit" => Processor::Pure(Pure::StereoSplit),
        "StereoJoin" => Processor::Pure(Pure::StereoJoin),
        "Join" => Processor::Pure(Pure::Join),
        "Splitter" => Processor::Pure(Pure::Splitter),
        "Mono" => Processor::Pure(Pure::Mono),
        "Event" => Processor::Event { slot: setup.slot, trigger: Edge::default() },
        "Marker" => Processor::Marker { slot: setup.slot, repeat: setup.toggle, next: f64::NAN },
        "End" => Processor::End { trigger: Edge::default() },
        _ => Processor::Pure(Pure::Output),
    }
}

fn pure(kind: Pure, i: &[[f32; 2]], o: &mut [[f32; 2]], ctx: &mut Context) {
    let v = |index: usize| i[index][0];
    match kind {
        Pure::Constant => o[0] = i[0],
        Pure::Time => o[0] = mono(ctx.time as f32),
        Pure::NoteToFrequency => o[0] = mono(440.0 * 2f32.powf((v(0) + v(1) - 69.0) / 12.0)),
        Pure::Quantize(scale) => o[0] = mono(quantize(v(0), v(1).round(), scale)),
        Pure::StereoWidth => {
            let (mid, side) = ((i[0][0] + i[0][1]) * 0.5, (i[0][0] - i[0][1]) * 0.5 * v(1).max(0.0));
            o[0] = [mid + side, mid - side];
        }
        Pure::Pan => {
            let gains = equal_power_pan(v(1));
            o[0] = [i[0][0] * gains[0], i[0][1] * gains[1]];
        }
        Pure::Mixer => {
            let mut sum = [0.0; 2];
            for input in 0..4 {
                let gain = v(4 + input);
                sum[0] += i[input][0] * gain;
                sum[1] += i[input][1] * gain;
            }
            o[0] = sum;
        }
        Pure::Gain => {
            let gain = db_to_gain(v(1));
            o[0] = [i[0][0] * gain, i[0][1] * gain];
        }
        Pure::Multiply => o[0] = [i[0][0] * i[1][0], i[0][1] * i[1][1]],
        Pure::Add => o[0] = [i[0][0] + i[1][0], i[0][1] + i[1][1]],
        Pure::Math(operation) => o[0] = [math(operation, i[0][0], i[1][0]), math(operation, i[0][1], i[1][1])],
        Pure::Function(kind) => o[0] = [function(kind, i[0][0]), function(kind, i[0][1])],
        Pure::Crossfade => {
            let angle = v(2).clamp(0.0, 1.0) * FRAC_PI_2;
            let (a, b) = (angle.cos(), angle.sin());
            o[0] = [i[0][0] * a + i[1][0] * b, i[0][1] * a + i[1][1] * b];
        }
        Pure::MapRange(clamped) => {
            let span = v(2) - v(1);
            let map = |value: f32| {
                let t = if span.abs() < 1e-9 { 0.0 } else { (value - v(1)) / span };
                let t = if clamped { t.clamp(0.0, 1.0) } else { t };
                v(3) + t * (v(4) - v(3))
            };
            o[0] = [map(i[0][0]), map(i[0][1])];
        }
        Pure::Clamp => {
            let (low, high) = (v(1).min(v(2)), v(1).max(v(2)));
            o[0] = [i[0][0].clamp(low, high), i[0][1].clamp(low, high)];
        }
        Pure::Compare(kind) => o[0] = mono(if compare(kind, v(0), v(1)) { 1.0 } else { 0.0 }),
        Pure::Switch => o[0] = if v(0) > 0.5 { i[2] } else { i[1] },
        Pure::StereoSplit => {
            o[0] = mono(i[0][0]);
            o[1] = mono(i[0][1]);
        }
        Pure::StereoJoin => o[0] = [i[0][0], i[1][0]],
        Pure::Join => o[0] = i.iter().fold([0.0; 2], |sum, input| [sum[0] + input[0], sum[1] + input[1]]),
        Pure::Mono => o[0] = mono((i[0][0] + i[0][1]) * 0.5),
        Pure::Splitter => o.fill(i[0]),
        Pure::Merge => o[0] = mono(if i.iter().any(|input| input[0] > 0.5) { 1.0 } else { 0.0 }),
        Pure::Output => {
            let volume = v(1);
            ctx.output[0] += i[0][0] * volume;
            ctx.output[1] += i[0][1] * volume;
        }
    }
}

impl Processor {
    pub fn process(&mut self, i: &[[f32; 2]], o: &mut [[f32; 2]], ctx: &mut Context) {
        let v = |index: usize| i[index][0];
        let rate = ctx.rate;
        let dt = ctx.dt;
        match self {
            Processor::Pure(kind) => pure(*kind, i, o, ctx),
            Processor::Oscillator { waveform, phase, sync } => {
                if sync.rising(v(4)) {
                    *phase = 0.0;
                }
                let frequency = v(0) * 2f32.powf(v(3) / 12.0);
                let step = (frequency / rate).clamp(-0.5, 0.5);
                let sample = match waveform {
                    0 => (*phase * TAU).sin(),
                    1 => square(*phase, step.abs(), v(2)),
                    2 => saw(*phase, step.abs()),
                    _ => triangle(*phase),
                };
                advance(phase, step);
                o[0] = mono(sample * v(1));
            }
            Processor::Noise { color, rng, pink, brown } => {
                let amplitude = v(0);
                let mut frame = [0.0; 2];
                for channel in 0..2 {
                    let white = rng[channel].signed();
                    frame[channel] = match color {
                        1 => {
                            let state = &mut pink[channel];
                            state[0] = 0.99765 * state[0] + white * 0.099_046;
                            state[1] = 0.963 * state[1] + white * 0.296_516_4;
                            state[2] = 0.57 * state[2] + white * 1.052_691_3;
                            (state[0] + state[1] + state[2] + white * 0.1848) * 0.25
                        }
                        2 => {
                            brown[channel] = flush((brown[channel] + white * 0.02) / 1.02);
                            brown[channel] * 3.5
                        }
                        _ => white,
                    } * amplitude;
                }
                o[0] = frame;
            }
            Processor::Sample { pcm, looped, cursor, playing, trigger, stop, pending } => {
                o[1] = [0.0; 2];
                let speed = v(1);
                if stop.rising(v(4)) {
                    *playing = false;
                    pending.clear();
                }
                let mut rising = false;
                if trigger.rising(v(0)) {
                    let delay = v(5).max(0.0) as f64;
                    if delay <= 0.0 {
                        rising = true;
                    } else if pending.len() < MAX_PENDING_TRIGGERS {
                        pending.push_back(ctx.time + delay);
                    }
                }
                while pending.front().is_some_and(|due| *due <= ctx.time) {
                    pending.pop_front();
                    rising = true;
                }
                let Some(pcm) = pcm.as_ref().filter(|pcm| pcm.frames > 0) else {
                    o[0] = [0.0; 2];
                    o[2] = [0.0; 2];
                    o[3] = mono(if rising { 1.0 } else { 0.0 });
                    return;
                };
                let frames = pcm.frames as f64;
                o[3] = [0.0; 2];
                if rising {
                    o[3] = mono(1.0);
                    *playing = true;
                    let start = (v(2).max(0.0) as f64 * pcm.sample_rate as f64).min(frames - 1.0);
                    *cursor = if speed < 0.0 && start <= 0.0 { frames - 1.0 } else { start };
                }
                let mut frame = [0.0; 2];
                if *playing {
                    let index = cursor.floor() as usize;
                    let fraction = (*cursor - cursor.floor()) as f32;
                    let next = if index + 1 >= pcm.frames && *looped { 0 } else { index + 1 };
                    let (a, b) = (pcm.frame(index), pcm.frame(next));
                    let volume = v(3);
                    frame = [(a[0] + (b[0] - a[0]) * fraction) * volume, (a[1] + (b[1] - a[1]) * fraction) * volume];
                    *cursor += speed as f64 * pcm.sample_rate as f64 / rate as f64;
                    if *cursor >= frames || *cursor < 0.0 {
                        if *looped && speed != 0.0 {
                            *cursor = cursor.rem_euclid(frames);
                        } else {
                            *playing = false;
                            o[1] = mono(1.0);
                        }
                    }
                }
                o[0] = frame;
                o[2] = mono((*cursor / pcm.sample_rate.max(1) as f64) as f32);
            }
            Processor::Fm { carrier, modulator, previous } => {
                let frequency = v(0);
                let modulation = (*modulator * TAU + v(3) * *previous).sin();
                let sample = (*carrier * TAU + v(2) * modulation).sin();
                *previous = modulation;
                advance(carrier, (frequency / rate).clamp(-0.5, 0.5));
                advance(modulator, (frequency * v(1) / rate).clamp(-0.5, 0.5));
                o[0] = mono(sample * v(4));
            }
            Processor::Supersaw { phases, gains, spread } => {
                let width = v(2).clamp(0.0, 1.0);
                if *spread != width {
                    *spread = width;
                    for (gain, pan) in gains.iter_mut().zip(SUPERSAW_PANS) {
                        *gain = equal_power_pan(pan * width);
                    }
                }
                let (frequency, detune) = (v(0), v(1).clamp(0.0, 1.0));
                let mut frame = [0.0; 2];
                for voice in 0..7 {
                    let step = (frequency * (1.0 + SUPERSAW_OFFSETS[voice] * detune) / rate).clamp(0.0, 0.5);
                    let sample = saw(phases[voice], step);
                    advance(&mut phases[voice], step);
                    frame[0] += sample * gains[voice][0];
                    frame[1] += sample * gains[voice][1];
                }
                let level = SUPERSAW_LEVEL * v(3);
                o[0] = [frame[0] * level, frame[1] * level];
            }
            Processor::Pluck { buffer, length, index, trigger, rng } => {
                let brightness = v(3).clamp(0.0, 1.0);
                if trigger.rising(v(0)) {
                    *length = ((rate / v(1).max(20.0)) as usize).clamp(2, buffer.len());
                    *index = 0;
                    let mut filtered = 0.0;
                    for slot in buffer.iter_mut().take(*length) {
                        filtered += (rng.signed() - filtered) * (0.1 + 0.9 * brightness);
                        *slot = filtered;
                    }
                }
                if *length == 0 {
                    o[0] = [0.0; 2];
                    return;
                }
                let current = buffer[*index];
                let next = buffer[(*index + 1) % *length];
                let blend = 0.5 - 0.45 * brightness;
                buffer[*index] = flush(v(2).clamp(0.5, 0.99999) * (current * (1.0 - blend) + next * blend));
                *index = (*index + 1) % *length;
                o[0] = mono(current * v(4));
            }
            Processor::Drum { kind, age, phase, active, trigger, rng, filter } => {
                if trigger.rising(v(0)) {
                    *age = 0.0;
                    *phase = 0.0;
                    *active = true;
                }
                if !*active {
                    o[0] = [0.0; 2];
                    return;
                }
                let sample = match kind {
                    DrumKind::Kick => {
                        let (pitch, punch, decay, click, amplitude) = (v(1), v(2), v(3).max(0.01), v(4), v(5));
                        let frequency = pitch * (1.0 + punch * (-*age * 35.0).exp());
                        let envelope = (-DECAY_SCALE * *age / decay).exp();
                        let body = (*phase * TAU).sin() * envelope;
                        let transient = rng.signed() * (-*age * 400.0).exp() * click;
                        advance(phase, (frequency / rate).min(0.5));
                        if envelope < 1e-4 {
                            *active = false;
                        }
                        (body + transient) * amplitude
                    }
                    DrumKind::Snare => {
                        let (tone, snappy, decay, amplitude) = (v(1), v(2).clamp(0.0, 1.0), v(3).max(0.01), v(4));
                        let frequency = tone * (1.0 + 0.5 * (-*age * 60.0).exp());
                        let body = (*phase * TAU).sin() * (-DECAY_SCALE * *age / (decay * 0.6)).exp();
                        advance(phase, (frequency / rate).min(0.5));
                        filter.set(FilterType::HighPass, rate, 1500.0, 0.7, 0.0);
                        let envelope = (-DECAY_SCALE * *age / decay).exp();
                        let wires = filter.channel(0, rng.signed()) * envelope;
                        if envelope < 1e-4 {
                            *active = false;
                        }
                        (body * (1.0 - snappy) + wires * snappy) * amplitude
                    }
                    DrumKind::HiHat => {
                        let (decay, tone, amplitude) = (v(1).max(0.005), v(2), v(3));
                        filter.set(FilterType::HighPass, rate, tone, 1.2, 0.0);
                        let envelope = (-DECAY_SCALE * *age / decay).exp();
                        if envelope < 1e-4 {
                            *active = false;
                        }
                        filter.channel(0, rng.signed()) * envelope * amplitude
                    }
                };
                *age += dt;
                o[0] = mono(sample);
            }
            Processor::Parameter { slot, value, ready } => {
                let target = ctx.parameters.get(*slot).copied().filter(|value| value.is_finite()).unwrap_or(v(0));
                if *ready {
                    *value += (target - *value) * smoothing(v(1), rate);
                } else {
                    *value = target;
                    *ready = true;
                }
                o[0] = mono(*value);
            }
            Processor::StreamInput { slot } => {
                let input = ctx.inputs.get(*slot).copied().unwrap_or_default();
                o[0] = [input.frame[0] * v(0), input.frame[1] * v(0)];
                o[1] = mono(if input.active { 1.0 } else { 0.0 });
            }
            Processor::Random { trigger, rng, unit } => {
                if trigger.rising(v(0)) {
                    *unit = rng.unit();
                }
                o[0] = mono(v(1) + (v(2) - v(1)) * *unit);
            }
            Processor::Lfo { waveform, phase, held, rng } => {
                let wave = match waveform {
                    0 => (*phase * TAU).sin(),
                    1 => triangle(*phase),
                    2 => {
                        if *phase < 0.5 {
                            1.0
                        } else {
                            -1.0
                        }
                    }
                    3 => 2.0 * *phase - 1.0,
                    _ => *held,
                };
                let before = *phase;
                advance(phase, (v(0) / rate).clamp(0.0, 0.5));
                if *phase < before {
                    *held = rng.signed();
                }
                o[0] = mono(v(2) + v(1) * wave);
            }
            Processor::Adsr { stage, level, from, gate } => {
                let high = v(0) > 0.5;
                if high && !*gate {
                    *stage = Stage::Attack;
                }
                if !high && *gate && *stage != Stage::Idle {
                    *stage = Stage::Release;
                    *from = *level;
                }
                *gate = high;
                let (attack, decay, sustain, release) = (v(1), v(2), v(3).clamp(0.0, 1.0), v(4));
                match stage {
                    Stage::Attack => {
                        *level += dt / attack.max(1e-4);
                        if *level >= 1.0 {
                            *level = 1.0;
                            *stage = Stage::Decay;
                        }
                    }
                    Stage::Decay => {
                        *level -= dt / decay.max(1e-4) * (1.0 - sustain);
                        if *level <= sustain {
                            *level = sustain;
                            *stage = Stage::Sustain;
                        }
                    }
                    Stage::Sustain => *level = sustain,
                    Stage::Release => {
                        *level -= dt / release.max(1e-4) * from.max(1e-3);
                        if *level <= 0.0 {
                            *level = 0.0;
                            *stage = Stage::Idle;
                        }
                    }
                    Stage::Idle => *level = 0.0,
                }
                o[0] = mono(*level);
            }
            Processor::Envelope { trigger, age, active } => {
                if trigger.rising(v(0)) {
                    *age = 0.0;
                    *active = true;
                }
                let (attack, decay, curve) = (v(1).max(0.0), v(2).max(1e-4), v(3).clamp(0.1, 8.0));
                let value = if !*active {
                    0.0
                } else if *age < attack {
                    (*age / attack.max(1e-6)).powf(1.0 / curve)
                } else if *age < attack + decay {
                    (1.0 - (*age - attack) / decay).powf(curve)
                } else {
                    *active = false;
                    0.0
                };
                *age += dt;
                o[0] = mono(value);
            }
            Processor::Clock { position } => {
                let tick = 60.0 / v(0).max(1.0) * v(1).max(1.0 / 64.0);
                let swing = v(2).clamp(0.0, 0.5) as f64;
                let count = position.floor();
                let fraction = *position - count;
                let local = if count as i64 % 2 == 1 && swing > 0.0 { (fraction - swing) / (1.0 - swing) } else { fraction };
                o[0] = mono(if (0.0..0.5).contains(&local) { 1.0 } else { 0.0 });
                o[1] = mono(count as f32);
                *position += dt as f64 / tick as f64;
            }
            Processor::Sequencer { steps, mode, index, started, forward, clock, reset, rng } => {
                if reset.rising(v(1)) {
                    *started = false;
                    *index = 0;
                    *forward = true;
                }
                let tick = clock.rising(v(0));
                let length = steps.len();
                if tick && length > 0 {
                    if *started {
                        *index = match mode {
                            0 => (*index + 1) % length,
                            1 => (*index + length - 1) % length,
                            2 if length > 1 => {
                                if *forward && *index + 1 >= length {
                                    *forward = false;
                                } else if !*forward && *index == 0 {
                                    *forward = true;
                                }
                                if *forward { *index + 1 } else { *index - 1 }
                            }
                            2 => 0,
                            _ => rng.next_u32() as usize % length,
                        };
                    } else {
                        *started = true;
                        *index = if *mode == 1 { length - 1 } else { 0 };
                    }
                }
                o[0] = mono(steps.get(*index).copied().unwrap_or(0.0));
                o[1] = mono(if v(0) > 0.5 { 1.0 } else { 0.0 });
                o[2] = mono(*index as f32);
            }
            Processor::Slew { value, ready } => {
                if !*ready {
                    *value = i[0];
                    *ready = true;
                }
                for channel in 0..2 {
                    let time = if i[0][channel] > value[channel] { v(1) } else { v(2) };
                    value[channel] += (i[0][channel] - value[channel]) * smoothing(time, rate);
                }
                o[0] = *value;
            }
            Processor::SampleAndHold { trigger, held } => {
                if trigger.rising(v(1)) {
                    *held = i[0];
                }
                o[0] = *held;
            }
            Processor::Follower { level } => {
                let peak = i[0][0].abs().max(i[0][1].abs());
                let time = if peak > *level { v(1) } else { v(2) };
                *level = flush(*level + (peak - *level) * smoothing(time, rate));
                o[0] = mono(*level);
            }
            Processor::Counter { trigger, reset, count } => {
                o[1] = [0.0; 2];
                if reset.rising(v(1)) {
                    *count = 0.0;
                }
                if trigger.rising(v(0)) {
                    *count += 1.0;
                    if *count >= v(2).round().max(1.0) {
                        *count = 0.0;
                        o[1] = mono(1.0);
                    }
                }
                o[0] = mono(*count);
            }
            Processor::DelayTrigger { trigger, pending } => {
                if trigger.rising(v(0)) && pending.len() < MAX_PENDING_TRIGGERS {
                    pending.push_back(ctx.time + v(1).max(0.0) as f64);
                }
                let mut fire = false;
                while pending.front().is_some_and(|due| *due <= ctx.time) {
                    pending.pop_front();
                    fire = true;
                }
                o[0] = mono(if fire { 1.0 } else { 0.0 });
            }
            Processor::Start { fired } => {
                o[0] = mono(if *fired { 0.0 } else { 1.0 });
                *fired = true;
            }
            Processor::Repeat { trigger, remaining, next } => {
                if trigger.rising(v(0)) {
                    *remaining = v(1).round().clamp(1.0, 1000.0) as u32;
                    *next = ctx.time;
                }
                o[0] = [0.0; 2];
                if *remaining > 0 && ctx.time >= *next {
                    *remaining -= 1;
                    *next += v(2).max(dt) as f64;
                    o[0] = mono(1.0);
                }
            }
            Processor::Chance { trigger, open, rng } => {
                if trigger.rising(v(0)) {
                    *open = rng.unit() < v(1);
                }
                o[0] = mono(if *open && v(0) > 0.5 { 1.0 } else { 0.0 });
            }
            Processor::Filter { kind, biquad } => {
                biquad.set(*kind, rate, v(1), v(2), v(3));
                o[0] = biquad.process(i[0]);
            }
            Processor::Equalizer { bands } => {
                let (low, high) = (v(4).max(20.0), v(5).max(v(4) + 1.0));
                bands[0].set(FilterType::LowShelf, rate, low, 0.707, v(1));
                bands[1].set(FilterType::Peak, rate, (low * high).sqrt(), 0.8, v(2));
                bands[2].set(FilterType::HighShelf, rate, high, 0.707, v(3));
                let mut frame = i[0];
                for band in bands.iter_mut() {
                    frame = band.process(frame);
                }
                o[0] = frame;
            }
            Processor::Vowel { bands } => {
                let vowel = v(1).clamp(0.0, 4.0);
                let lower = vowel.floor() as usize;
                let upper = (lower + 1).min(4);
                let fraction = vowel - lower as f32;
                let mut wet = [0.0; 2];
                for (band, filter) in bands.iter_mut().enumerate() {
                    let frequency = FORMANTS[lower][band] + (FORMANTS[upper][band] - FORMANTS[lower][band]) * fraction;
                    filter.set(FilterType::BandPass, rate, frequency, v(2), 0.0);
                    let filtered = filter.process(i[0]);
                    wet[0] += filtered[0] * FORMANT_GAINS[band];
                    wet[1] += filtered[1] * FORMANT_GAINS[band];
                }
                o[0] = mix(i[0], wet, v(3).clamp(0.0, 1.0));
            }
            Processor::Comb { line } => {
                let feedback = v(2).clamp(-0.99, 0.99);
                let delayed = line.read(rate / v(1).max(20.0));
                let looped = [i[0][0] + delayed[0] * feedback, i[0][1] + delayed[1] * feedback];
                line.push(looped);
                let level = 1.0 - 0.5 * feedback.abs();
                o[0] = mix(i[0], [looped[0] * level, looped[1] * level], v(3).clamp(0.0, 1.0));
            }
            Processor::Delay { line, tone, ping_pong } => {
                let feedback = v(2).clamp(0.0, 0.98);
                let echoed = line.read(v(1).max(0.001) * rate);
                let coefficient = 0.05 + 0.95 * v(3).clamp(0.0, 1.0);
                for channel in 0..2 {
                    tone[channel] = flush(tone[channel] + (echoed[channel] - tone[channel]) * coefficient);
                }
                let input = i[0];
                if *ping_pong {
                    line.push([(input[0] + input[1]) * 0.5 + tone[1] * feedback, tone[0] * feedback]);
                } else {
                    line.push([input[0] + tone[0] * feedback, input[1] + tone[1] * feedback]);
                }
                let amount = v(4).clamp(0.0, 1.0);
                o[0] = [input[0] + tone[0] * amount, input[1] + tone[1] * amount];
            }
            Processor::Reverb { reverb } => {
                let wet = reverb.process(i[0], v(1), v(2), v(3), v(4), rate);
                o[0] = mix(i[0], wet, v(5).clamp(0.0, 1.0));
            }
            Processor::Chorus { line, phase } => {
                advance(phase, (v(1) / rate).clamp(0.0, 0.5));
                let base = 0.012 * rate;
                let sweep = v(2).clamp(0.0, 1.0) * 0.008 * rate;
                let mut wet = [0.0; 2];
                for (channel, offset) in [0.0f32, 0.25].into_iter().enumerate() {
                    let delay = base + sweep * (0.5 + 0.5 * ((*phase + offset) * TAU).sin());
                    wet[channel] = line.read(delay)[channel];
                }
                line.push(i[0]);
                let amount = v(3).clamp(0.0, 1.0);
                o[0] = [i[0][0] * (1.0 - amount * 0.5) + wet[0] * amount, i[0][1] * (1.0 - amount * 0.5) + wet[1] * amount];
            }
            Processor::Flanger { line, phase } => {
                advance(phase, (v(1) / rate).clamp(0.0, 0.5));
                let delay = (0.0005 + v(2).clamp(0.0, 1.0) * 0.0075 * (0.5 + 0.5 * (*phase * TAU).sin())) * rate;
                let delayed = line.read(delay);
                let feedback = v(3).clamp(-0.95, 0.95);
                line.push([i[0][0] + delayed[0] * feedback, i[0][1] + delayed[1] * feedback]);
                let amount = v(4).clamp(0.0, 1.0);
                o[0] = [i[0][0] * (1.0 - amount * 0.5) + delayed[0] * amount, i[0][1] * (1.0 - amount * 0.5) + delayed[1] * amount];
            }
            Processor::Phaser { stages, phase, last } => {
                advance(phase, (v(1) / rate).clamp(0.0, 0.5));
                let sweep = 0.5 + 0.5 * (*phase * TAU).sin();
                let frequency = 200.0 * 10f32.powf(sweep * v(2).clamp(0.0, 1.0));
                let t = (PI * frequency.min(rate * 0.45) / rate).tan();
                let coefficient = (t - 1.0) / (t + 1.0);
                let feedback = v(3).clamp(0.0, 0.95);
                let mut wet = [0.0; 2];
                for channel in 0..2 {
                    let mut signal = i[0][channel] + last[channel] * feedback;
                    for stage in stages[channel].iter_mut() {
                        let output = coefficient * signal + stage[0] - coefficient * stage[1];
                        stage[0] = signal;
                        stage[1] = flush(output);
                        signal = output;
                    }
                    last[channel] = flush(signal);
                    wet[channel] = signal;
                }
                o[0] = mix(i[0], wet, v(4).clamp(0.0, 1.0) * 0.5);
            }
            Processor::Distortion { shape: kind } => {
                let (drive, output) = (v(1).max(1.0), v(3));
                let wet = [shape(*kind, i[0][0] * drive) * output, shape(*kind, i[0][1] * drive) * output];
                o[0] = mix(i[0], wet, v(2).clamp(0.0, 1.0));
            }
            Processor::Bitcrusher { held, counter } => {
                *counter += 1.0;
                if *counter >= v(2).max(1.0) {
                    *counter = 0.0;
                    let levels = 2f32.powf(v(1).clamp(1.0, 16.0) - 1.0);
                    *held = [(i[0][0] * levels).round() / levels, (i[0][1] * levels).round() / levels];
                }
                o[0] = mix(i[0], *held, v(3).clamp(0.0, 1.0));
            }
            Processor::RingModulator { phase } => {
                let carrier = (*phase * TAU).sin();
                advance(phase, (v(1) / rate).clamp(0.0, 0.5));
                o[0] = mix(i[0], [i[0][0] * carrier, i[0][1] * carrier], v(2).clamp(0.0, 1.0));
            }
            Processor::Tremolo { phase } => {
                advance(phase, (v(1) / rate).clamp(0.0, 0.5));
                let amount = 1.0 - v(2).clamp(0.0, 1.0) * (0.5 + 0.5 * (*phase * TAU).sin());
                o[0] = [i[0][0] * amount, i[0][1] * amount];
            }
            Processor::AutoPan { phase } => {
                advance(phase, (v(1) / rate).clamp(0.0, 0.5));
                let gains = equal_power_pan(v(2).clamp(0.0, 1.0) * (*phase * TAU).sin());
                o[0] = [i[0][0] * gains[0], i[0][1] * gains[1]];
            }
            Processor::Compressor { envelope } => {
                let level = i[0][0].abs().max(i[0][1].abs());
                let time = if level > *envelope { v(3) } else { v(4) };
                *envelope = flush(*envelope + (level - *envelope) * smoothing(time, rate));
                let over = (gain_to_db(*envelope) - v(1)).max(0.0);
                let reduction = over - over / v(2).max(1.0);
                let gain = db_to_gain(v(5) - reduction);
                o[0] = [i[0][0] * gain, i[0][1] * gain];
            }
            Processor::Limiter { envelope } => {
                let peak = i[0][0].abs().max(i[0][1].abs());
                if peak > *envelope {
                    *envelope = peak;
                } else {
                    *envelope = flush(*envelope + (peak - *envelope) * smoothing(v(2), rate));
                }
                let ceiling = db_to_gain(v(1));
                let gain = if *envelope > ceiling { ceiling / *envelope } else { 1.0 };
                o[0] = [i[0][0] * gain, i[0][1] * gain];
            }
            Processor::Gate { envelope, gain } => {
                let peak = i[0][0].abs().max(i[0][1].abs());
                *envelope = flush(*envelope + (peak - *envelope) * smoothing(0.005, rate));
                let target = if gain_to_db(*envelope) > v(1) { 1.0 } else { 0.0 };
                let time = if target > *gain { v(2) } else { v(3) };
                *gain += (target - *gain) * smoothing(time, rate);
                o[0] = [i[0][0] * *gain, i[0][1] * *gain];
            }
            Processor::PitchShift { line, phase } => {
                let ratio = 2f32.powf(v(1).clamp(-24.0, 24.0) / 12.0);
                let window = (v(2) * rate).clamp(32.0, line.capacity() - 2.0);
                *phase = (*phase + (1.0 - ratio) / window).rem_euclid(1.0);
                let other = (*phase + 0.5) % 1.0;
                let a = line.read(*phase * window + 1.0);
                let b = line.read(other * window + 1.0);
                line.push(i[0]);
                let (ga, gb) = ((PI * *phase).sin(), (PI * other).sin());
                o[0] = mix(i[0], [a[0] * ga + b[0] * gb, a[1] * ga + b[1] * gb], v(3).clamp(0.0, 1.0));
            }
            Processor::Event { slot, trigger } => {
                if trigger.rising(v(0)) {
                    ctx.events.push((*slot, v(1)));
                }
            }
            Processor::Marker { slot, repeat, next } => {
                let time = v(0).max(0.0) as f64;
                if next.is_nan() {
                    *next = time;
                }
                o[0] = [0.0; 2];
                if ctx.time >= *next {
                    ctx.events.push((*slot, ctx.time as f32));
                    o[0] = mono(1.0);
                    *next = if *repeat && time > 0.0 { *next + time } else { f64::INFINITY };
                }
            }
            Processor::End { trigger } => {
                if trigger.rising(v(0)) {
                    ctx.finished = true;
                }
            }
        }
    }
}
