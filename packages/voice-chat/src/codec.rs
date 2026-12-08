use std::sync::OnceLock;

use opus_pure::{Application, MAX_PACKET_BYTES, MAX_PACKET_SAMPLES, OpusDecoder, OpusEncoder};

pub const RATE: u32 = 48_000;
pub const FRAME: usize = 960;
pub const FRAME_SECONDS: f64 = FRAME as f64 / RATE as f64;
pub const DEFAULT_BITRATE: i32 = 32_000;
pub const MIN_BITRATE: i32 = 8_000;
pub const MAX_BITRATE: i32 = 64_000;
pub const MAX_CONCEALED: usize = 3;
const LEVEL_FLOOR_DB: f32 = -60.0;

pub fn clamp_bitrate(bitrate: f64) -> i32 {
    if bitrate.is_finite() { (bitrate.round() as i64).clamp(MIN_BITRATE as i64, MAX_BITRATE as i64) as i32 } else { DEFAULT_BITRATE }
}

pub fn level_of(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    let energy = samples.iter().map(|sample| sample * sample).sum::<f32>() / samples.len() as f32;
    let decibels = 10.0 * energy.max(1e-12).log10();
    ((decibels - LEVEL_FLOOR_DB) / -LEVEL_FLOOR_DB).clamp(0.0, 1.0)
}

pub fn level_byte(level: f32) -> u8 {
    (level.clamp(0.0, 1.0) * 255.0).round() as u8
}

pub fn level_from_byte(byte: u8) -> f32 {
    byte as f32 / 255.0
}

pub struct Encoder {
    inner: OpusEncoder,
    output: Vec<u8>,
}

impl Encoder {
    pub fn new(bitrate: i32) -> Result<Self, String> {
        let mut inner = OpusEncoder::new(RATE as i32, 1, Application::Voip).map_err(|error| format!("could not start the Opus encoder: {error}"))?;
        inner.bitrate_bps = bitrate.clamp(MIN_BITRATE, MAX_BITRATE);
        inner.complexity = 8;
        inner.use_inband_fec = true;
        inner.packet_loss_perc = 10;
        Ok(Self { inner, output: vec![0; MAX_PACKET_BYTES] })
    }

    pub fn bitrate(&self) -> i32 {
        self.inner.bitrate_bps
    }

    pub fn set_bitrate(&mut self, bitrate: i32) {
        self.inner.bitrate_bps = bitrate.clamp(MIN_BITRATE, MAX_BITRATE);
    }

    pub fn pre_skip(&self) -> u16 {
        opus_pure::OpusHead::for_encoder(&self.inner, RATE).pre_skip
    }

    pub fn encode(&mut self, frame: &[f32]) -> Result<Vec<u8>, String> {
        if frame.len() != FRAME {
            return Err(format!("a voice frame has {FRAME} samples, got {}", frame.len()));
        }
        let size = self.inner.encode(frame, FRAME, &mut self.output).map_err(|error| format!("Opus encoding failed: {error}"))?;
        Ok(self.output[..size].to_vec())
    }
}

pub fn silence_packet() -> &'static [u8] {
    static SILENCE: OnceLock<Vec<u8>> = OnceLock::new();
    SILENCE.get_or_init(|| Encoder::new(DEFAULT_BITRATE).and_then(|mut encoder| encoder.encode(&[0.0; FRAME])).unwrap_or_default())
}

pub fn default_pre_skip() -> u16 {
    static PRE_SKIP: OnceLock<u16> = OnceLock::new();
    *PRE_SKIP.get_or_init(|| Encoder::new(DEFAULT_BITRATE).map(|encoder| encoder.pre_skip()).unwrap_or(312))
}

pub struct Decoder {
    inner: OpusDecoder,
    output: Vec<f32>,
}

impl Decoder {
    pub fn new() -> Result<Self, String> {
        let inner = OpusDecoder::new(RATE as i32, 1).map_err(|error| format!("could not start the Opus decoder: {error}"))?;
        Ok(Self { inner, output: vec![0.0; MAX_PACKET_SAMPLES] })
    }

    fn run(&mut self, packet: Option<&[u8]>, fec: bool) -> Vec<f32> {
        let frame = if packet.is_none() || fec { FRAME } else { MAX_PACKET_SAMPLES };
        let result = match packet {
            Some(packet) if fec => self.inner.decode_fec(packet, frame, &mut self.output[..frame]),
            Some(packet) => self.inner.decode(packet, frame, &mut self.output[..frame]),
            None => self.inner.decode(&[], frame, &mut self.output[..frame]),
        };
        match result {
            Ok(count) => self.output[..count.min(self.output.len())].iter().map(|sample| if sample.is_finite() { sample.clamp(-1.5, 1.5) } else { 0.0 }).collect(),
            Err(_) => vec![0.0; FRAME],
        }
    }

    pub fn decode(&mut self, packet: &[u8]) -> Vec<f32> {
        if packet.is_empty() {
            return Vec::new();
        }
        self.run(Some(packet), false)
    }

    pub fn conceal(&mut self) -> Vec<f32> {
        self.run(None, false)
    }

    pub fn recover(&mut self, next: &[u8]) -> Vec<f32> {
        if next.is_empty() {
            return self.conceal();
        }
        self.run(Some(next), true)
    }

    pub fn reset(&mut self) {
        let _ = self.inner.reset_state();
    }
}

pub fn packet_samples(packet: &[u8]) -> usize {
    opus_pure::packet::samples_48k(packet).unwrap_or(FRAME)
}

pub struct Resampler {
    rate: u32,
    position: f64,
    previous: f32,
    started: bool,
}

impl Resampler {
    pub fn new(rate: u32) -> Self {
        Self { rate: rate.max(1), position: 0.0, previous: 0.0, started: false }
    }

    pub fn rate(&self) -> u32 {
        self.rate
    }

    pub fn process(&mut self, input: &[f32], output: &mut Vec<f32>) {
        if self.rate == RATE {
            output.extend_from_slice(input);
            return;
        }
        let step = self.rate as f64 / RATE as f64;
        for &sample in input {
            if !self.started {
                self.previous = sample;
                self.started = true;
            }
            while self.position < 1.0 {
                let fraction = self.position as f32;
                output.push(self.previous + (sample - self.previous) * fraction);
                self.position += step;
            }
            self.position -= 1.0;
            self.previous = sample;
        }
    }
}

pub fn downmix(samples: &[f32], channels: usize) -> Vec<f32> {
    let channels = channels.max(1);
    if channels == 1 {
        return samples.to_vec();
    }
    samples.chunks_exact(channels).map(|frame| frame.iter().sum::<f32>() / channels as f32).collect()
}
