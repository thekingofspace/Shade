use std::num::NonZero;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::LazyLock;
use std::time::Duration;

use parking_lot::Mutex;

use super::kit::{DelayLine, FilterType, Reverb, StereoBiquad, advance};
use crate::enums::{ShadeEnum, SoundDampeningMode};

const CHECK_INTERVAL: u32 = 256;
const CROSSFADE_SECONDS: f32 = 0.35;
const MAX_ECHO: f32 = 1.0;
const MAX_RESONATOR: f32 = 0.05;
const WOBBLE_RATE: f32 = 0.35;
const OUTPUT_LIMIT: f32 = 4.0;

#[derive(Clone, Copy, Debug)]
pub struct Preset {
    pub low_pass: f32,
    pub high_pass: f32,
    pub resonators: &'static [f32],
    pub resonance: f32,
    pub drive: f32,
    pub echo_time: f32,
    pub echo_feedback: f32,
    pub echo_mix: f32,
    pub size: f32,
    pub damping: f32,
    pub pre_delay: f32,
    pub reverb_mix: f32,
    pub wobble: f32,
    pub gain: f32,
}

const DRY: Preset = Preset {
    low_pass: 0.0,
    high_pass: 0.0,
    resonators: &[],
    resonance: 0.0,
    drive: 0.0,
    echo_time: 0.0,
    echo_feedback: 0.0,
    echo_mix: 0.0,
    size: 0.0,
    damping: 0.5,
    pre_delay: 0.0,
    reverb_mix: 0.0,
    wobble: 0.0,
    gain: 1.0,
};

const fn room(size: f32, damping: f32, pre_delay: f32, mix: f32) -> Preset {
    Preset { size, damping, pre_delay, reverb_mix: mix, ..DRY }
}

pub fn preset(mode: SoundDampeningMode) -> Preset {
    use SoundDampeningMode as Mode;
    match mode {
        Mode::None => DRY,
        Mode::Room => room(0.45, 0.5, 0.005, 0.18),
        Mode::Bathroom => room(0.55, 0.1, 0.002, 0.35),
        Mode::Hallway => Preset { echo_time: 0.06, echo_feedback: 0.2, echo_mix: 0.12, ..room(0.7, 0.4, 0.015, 0.3) },
        Mode::StoneCorridor => Preset { echo_time: 0.09, echo_feedback: 0.3, echo_mix: 0.15, ..room(0.78, 0.25, 0.02, 0.35) },
        Mode::Cave => Preset { low_pass: 6000.0, echo_time: 0.35, echo_feedback: 0.35, echo_mix: 0.2, ..room(0.92, 0.3, 0.04, 0.45) },
        Mode::Tunnel => Preset { echo_time: 0.12, echo_feedback: 0.55, echo_mix: 0.22, ..room(0.88, 0.35, 0.03, 0.4) },
        Mode::SewerPipe => Preset {
            low_pass: 5000.0,
            high_pass: 120.0,
            resonators: &[180.0, 270.0, 410.0],
            resonance: 0.85,
            echo_time: 0.045,
            echo_feedback: 0.5,
            echo_mix: 0.25,
            ..room(0.85, 0.2, 0.01, 0.45)
        },
        Mode::Hangar => Preset { echo_time: 0.4, echo_feedback: 0.3, echo_mix: 0.15, ..room(0.96, 0.25, 0.05, 0.4) },
        Mode::Arena => Preset { echo_time: 0.25, echo_feedback: 0.25, echo_mix: 0.12, ..room(0.9, 0.45, 0.06, 0.35) },
        Mode::ConcertHall => room(0.9, 0.5, 0.03, 0.35),
        Mode::Cathedral => room(1.0, 0.35, 0.06, 0.5),
        Mode::Forest => Preset { low_pass: 9000.0, ..room(0.5, 0.85, 0.01, 0.15) },
        Mode::Canyon => Preset { echo_time: 0.6, echo_feedback: 0.45, echo_mix: 0.35, ..room(0.6, 0.5, 0.0, 0.15) },
        Mode::City => Preset { echo_time: 0.18, echo_feedback: 0.2, echo_mix: 0.1, ..room(0.6, 0.6, 0.02, 0.18) },
        Mode::Underwater => Preset { low_pass: 450.0, wobble: 0.6, gain: 1.4, ..room(0.7, 0.8, 0.0, 0.3) },
        Mode::Muffled => Preset { low_pass: 700.0, gain: 1.2, ..room(0.35, 0.7, 0.0, 0.1) },
        Mode::Radio => Preset { high_pass: 400.0, low_pass: 3500.0, drive: 2.5, gain: 0.9, ..DRY },
        Mode::Telephone => Preset { high_pass: 500.0, low_pass: 3000.0, drive: 4.0, gain: 1.1, ..DRY },
        Mode::Megaphone => Preset { high_pass: 700.0, low_pass: 4500.0, drive: 6.0, resonators: &[900.0], resonance: 0.3, ..DRY },
    }
}

pub struct Environment {
    preset: Preset,
    rate: f32,
    low: StereoBiquad,
    high: StereoBiquad,
    resonators: Vec<DelayLine>,
    echo: DelayLine,
    reverb: Reverb,
    wobble: DelayLine,
    phase: f32,
}

impl Environment {
    pub fn new(mode: SoundDampeningMode, rate: f32) -> Self {
        let preset = preset(mode);
        Self {
            rate,
            low: StereoBiquad::default(),
            high: StereoBiquad::default(),
            resonators: preset.resonators.iter().map(|_| DelayLine::new(MAX_RESONATOR, rate)).collect(),
            echo: DelayLine::new(if preset.echo_mix > 0.0 { MAX_ECHO } else { 0.0 }, rate),
            reverb: Reverb::new(rate),
            wobble: DelayLine::new(if preset.wobble > 0.0 { 0.03 } else { 0.0 }, rate),
            phase: 0.0,
            preset,
        }
    }

    pub fn process(&mut self, frame: [f32; 2]) -> [f32; 2] {
        let preset = self.preset;
        let rate = self.rate;
        let mut signal = frame;
        if preset.high_pass > 0.0 {
            self.high.set(FilterType::HighPass, rate, preset.high_pass, 0.707, 0.0);
            signal = self.high.process(signal);
        }
        if preset.low_pass > 0.0 {
            self.low.set(FilterType::LowPass, rate, preset.low_pass, 0.707, 0.0);
            signal = self.low.process(signal);
        }
        if preset.drive > 0.0 {
            let normal = preset.drive.tanh();
            signal = [(signal[0] * preset.drive).tanh() / normal, (signal[1] * preset.drive).tanh() / normal];
        }
        if !self.resonators.is_empty() {
            let mut ringing = [0.0; 2];
            for (line, frequency) in self.resonators.iter_mut().zip(preset.resonators) {
                let delayed = line.read(rate / frequency);
                let looped = [signal[0] + delayed[0] * preset.resonance, signal[1] + delayed[1] * preset.resonance];
                line.push(looped);
                ringing[0] += looped[0];
                ringing[1] += looped[1];
            }
            let scale = (1.0 - preset.resonance) / self.resonators.len() as f32;
            signal = [signal[0] * 0.5 + ringing[0] * scale, signal[1] * 0.5 + ringing[1] * scale];
        }
        if preset.wobble > 0.0 {
            advance(&mut self.phase, WOBBLE_RATE / rate);
            let delay = (0.004 + 0.006 * preset.wobble * (0.5 + 0.5 * (self.phase * std::f32::consts::TAU).sin())) * rate;
            let wobbled = self.wobble.read(delay);
            self.wobble.push(signal);
            signal = wobbled;
        }
        let mut output = [signal[0] * (1.0 - preset.reverb_mix * 0.5), signal[1] * (1.0 - preset.reverb_mix * 0.5)];
        if preset.echo_mix > 0.0 {
            let echoed = self.echo.read(preset.echo_time * rate);
            self.echo.push([signal[0] + echoed[0] * preset.echo_feedback, signal[1] + echoed[1] * preset.echo_feedback]);
            output[0] += echoed[0] * preset.echo_mix;
            output[1] += echoed[1] * preset.echo_mix;
        }
        if preset.reverb_mix > 0.0 {
            let wet = self.reverb.process(signal, preset.size, preset.damping, 1.0, preset.pre_delay, rate);
            output[0] += wet[0] * preset.reverb_mix;
            output[1] += wet[1] * preset.reverb_mix;
        }
        [output[0] * preset.gain, output[1] * preset.gain]
    }
}

static MODE: AtomicU32 = AtomicU32::new(0);
static PENDING: LazyLock<Mutex<Option<(u32, Environment)>>> = LazyLock::new(|| Mutex::new(None));

pub fn current_mode() -> SoundDampeningMode {
    SoundDampeningMode::from_value(MODE.load(Ordering::Acquire)).unwrap_or_default()
}

pub fn set_mode(mode: SoundDampeningMode, rate: Option<u32>) {
    let value = mode.value();
    if MODE.swap(value, Ordering::AcqRel) == value {
        return;
    }
    let Some(rate) = rate else {
        return;
    };
    let environment = Environment::new(mode, rate as f32);
    *PENDING.lock() = Some((value, environment));
}

pub struct MasterBus {
    input: rodio::mixer::MixerSource,
    rate: f32,
    current: Environment,
    previous: Option<(Environment, f32)>,
    frame: [f32; 2],
    channel: usize,
    counter: u32,
    tap: super::hooks::TapBuffer,
}

impl MasterBus {
    pub fn new(input: rodio::mixer::MixerSource, rate: u32) -> Self {
        Self {
            input,
            rate: rate as f32,
            current: Environment::new(current_mode(), rate as f32),
            previous: None,
            frame: [0.0; 2],
            channel: 0,
            counter: 0,
            tap: super::hooks::TapBuffer::new(rate),
        }
    }

    fn next_frame(&mut self) -> [f32; 2] {
        if self.counter % CHECK_INTERVAL == 0
            && let Some(mut pending) = PENDING.try_lock()
            && let Some((_, environment)) = pending.take()
        {
            let old = std::mem::replace(&mut self.current, environment);
            self.previous = Some((old, 1.0));
        }
        self.counter = self.counter.wrapping_add(1);
        let left = self.input.next().unwrap_or(0.0);
        let right = self.input.next().unwrap_or(0.0);
        let input = [left, right];
        let mut output = self.current.process(input);
        if let Some((previous, fade)) = &mut self.previous {
            let faded = previous.process(input);
            let amount = *fade;
            output = [output[0] * (1.0 - amount) + faded[0] * amount, output[1] * (1.0 - amount) + faded[1] * amount];
            *fade -= 1.0 / (CROSSFADE_SECONDS * self.rate);
            if *fade <= 0.0 {
                self.previous = None;
            }
        }
        let clean = |sample: f32| if sample.is_finite() { sample.clamp(-OUTPUT_LIMIT, OUTPUT_LIMIT) } else { 0.0 };
        let frame = [clean(output[0]), clean(output[1])];
        self.tap.push(frame);
        frame
    }
}

impl Iterator for MasterBus {
    type Item = rodio::Sample;

    fn next(&mut self) -> Option<Self::Item> {
        if self.channel == 0 {
            self.frame = self.next_frame();
        }
        let sample = self.frame[self.channel];
        self.channel ^= 1;
        Some(sample)
    }
}

impl rodio::Source for MasterBus {
    fn current_span_len(&self) -> Option<usize> {
        None
    }

    fn channels(&self) -> rodio::ChannelCount {
        NonZero::new(2).expect("two channels")
    }

    fn sample_rate(&self) -> rodio::SampleRate {
        NonZero::new(self.rate as u32).unwrap_or(NonZero::new(48000).expect("non-zero rate"))
    }

    fn total_duration(&self) -> Option<Duration> {
        None
    }
}
