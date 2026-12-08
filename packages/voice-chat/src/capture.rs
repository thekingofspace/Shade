use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, OnceLock, Weak};
use std::time::{Duration, Instant};

use parking_lot::{Mutex, RwLock};
use shade_core::crossbeam_channel::{Receiver, RecvTimeoutError, Sender, bounded};
use shade_core::sound::Microphone;

use crate::VoiceTransmitMode;
use crate::client::VoiceClient;
use crate::codec::{DEFAULT_BITRATE, Encoder, FRAME, RATE, Resampler, downmix, level_byte, level_of};
use crate::protocol::{FLAG_END, client_frame};
use crate::speaker::{self, Speaker};

const HANGOVER_FRAMES: u32 = 20;
const RELEASE_DB: f32 = 0.1;
const TONE_ON: f64 = 0.8;
const TONE_PERIOD: f64 = 1.2;
const TONE_AMPLITUDE: f32 = 0.3;
const GENERATOR_STEP: Duration = Duration::from_millis(10);

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    pub mode: VoiceTransmitMode,
    pub threshold: f32,
    pub bitrate: i32,
}

impl Default for Settings {
    fn default() -> Self {
        Self { mode: VoiceTransmitMode::VoiceActivation, threshold: 0.3, bitrate: DEFAULT_BITRATE }
    }
}

#[derive(Clone)]
pub enum Source {
    Device(Option<String>),
    Tone(f32),
    Samples { samples: Arc<Vec<f32>>, rate: u32 },
}

impl Source {
    pub fn describe(&self) -> String {
        match self {
            Self::Device(Some(name)) => name.clone(),
            Self::Device(None) => String::from("Default microphone"),
            Self::Tone(frequency) => format!("Test tone {frequency} Hz"),
            Self::Samples { .. } => String::from("Test file"),
        }
    }
}

struct Pipeline {
    resampler: Resampler,
    pending: Vec<f32>,
    previous: Option<Vec<f32>>,
    encoder: Option<Encoder>,
    open: bool,
    hangover: u32,
}

impl Pipeline {
    fn new(rate: u32) -> Self {
        Self { resampler: Resampler::new(rate), pending: Vec::with_capacity(FRAME * 2), previous: None, encoder: None, open: false, hangover: 0 }
    }
}

struct Running {
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::Thread>,
    generation: u64,
}

pub struct CaptureHub {
    settings: RwLock<Settings>,
    push_to_talk: AtomicBool,
    pipeline: Mutex<Option<Pipeline>>,
    seq: AtomicU32,
    running: Mutex<Option<Running>>,
    generation: std::sync::atomic::AtomicU64,
    device: RwLock<String>,
    open: AtomicBool,
    transmitting: AtomicBool,
    level: AtomicU32,
    targets: RwLock<Vec<Weak<VoiceClient>>>,
    local: OnceLock<Arc<Speaker>>,
    failure: Mutex<Option<String>>,
}

static HUB: OnceLock<Arc<CaptureHub>> = OnceLock::new();

pub fn hub() -> Arc<CaptureHub> {
    HUB.get_or_init(CaptureHub::new).clone()
}

impl CaptureHub {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            settings: RwLock::new(Settings::default()),
            push_to_talk: AtomicBool::new(false),
            pipeline: Mutex::new(None),
            seq: AtomicU32::new(0),
            running: Mutex::new(None),
            generation: std::sync::atomic::AtomicU64::new(0),
            device: RwLock::new(String::new()),
            open: AtomicBool::new(false),
            transmitting: AtomicBool::new(false),
            level: AtomicU32::new(0f32.to_bits()),
            targets: RwLock::new(Vec::new()),
            local: OnceLock::new(),
            failure: Mutex::new(None),
        })
    }

    pub fn local(&self) -> Arc<Speaker> {
        self.local.get_or_init(|| Speaker::new(0, true, None, false)).clone()
    }

    pub fn settings(&self) -> Settings {
        *self.settings.read()
    }

    pub fn set_settings(&self, settings: Settings) {
        let mut current = self.settings.write();
        if *current != settings {
            *current = settings;
        }
    }

    pub fn set_push_to_talk(&self, talking: bool) {
        self.push_to_talk.store(talking, Ordering::Release);
    }

    pub fn push_to_talk(&self) -> bool {
        self.push_to_talk.load(Ordering::Acquire)
    }

    pub fn is_open(&self) -> bool {
        self.open.load(Ordering::Acquire)
    }

    pub fn is_transmitting(&self) -> bool {
        self.transmitting.load(Ordering::Acquire)
    }

    pub fn level(&self) -> f32 {
        f32::from_bits(self.level.load(Ordering::Acquire))
    }

    pub fn device(&self) -> String {
        self.device.read().clone()
    }

    pub fn take_failure(&self) -> Option<String> {
        self.failure.lock().take()
    }

    pub fn attach(&self, client: &Arc<VoiceClient>) {
        let mut targets = self.targets.write();
        targets.retain(|target| target.upgrade().is_some_and(|target| target.is_open()));
        targets.push(Arc::downgrade(client));
    }

    fn targets(&self) -> Vec<Arc<VoiceClient>> {
        self.targets.read().iter().filter_map(Weak::upgrade).filter(|target| target.is_open()).collect()
    }

    pub fn begin(&self, rate: u32, device: String) {
        *self.pipeline.lock() = Some(Pipeline::new(rate));
        *self.device.write() = device;
        self.open.store(true, Ordering::Release);
    }

    pub fn feed(&self, samples: &[f32], channels: usize) {
        let mono = downmix(samples, channels);
        let mut frames = Vec::new();
        {
            let mut guard = self.pipeline.lock();
            let Some(pipeline) = guard.as_mut() else {
                return;
            };
            let mut resampled = Vec::with_capacity(mono.len() * 2);
            pipeline.resampler.process(&mono, &mut resampled);
            pipeline.pending.extend_from_slice(&resampled);
            while pipeline.pending.len() >= FRAME {
                frames.push(pipeline.pending.drain(..FRAME).collect::<Vec<f32>>());
            }
        }
        for frame in frames {
            self.process_frame(frame);
        }
    }

    fn gate(&self, pipeline: &mut Pipeline, level: f32) -> bool {
        let settings = self.settings();
        let local = self.local();
        if local.is_muted() {
            pipeline.hangover = 0;
            return false;
        }
        match settings.mode {
            VoiceTransmitMode::Open => true,
            VoiceTransmitMode::PushToTalk => self.push_to_talk(),
            VoiceTransmitMode::VoiceActivation => {
                if level >= settings.threshold {
                    pipeline.hangover = HANGOVER_FRAMES;
                    true
                } else if pipeline.open && level >= settings.threshold - RELEASE_DB && pipeline.hangover > 0 {
                    pipeline.hangover = HANGOVER_FRAMES;
                    true
                } else if pipeline.hangover > 0 {
                    pipeline.hangover -= 1;
                    true
                } else {
                    false
                }
            }
        }
    }

    fn process_frame(&self, frame: Vec<f32>) {
        let now = Instant::now();
        let level = level_of(&frame);
        self.level.store(level.to_bits(), Ordering::Release);
        let seq = self.seq.fetch_add(1, Ordering::AcqRel).wrapping_add(1) as u16;
        let bitrate = self.settings().bitrate;
        let mut outgoing: Vec<(u16, u8, Vec<u8>, Vec<f32>)> = Vec::new();
        let mut ended = false;
        {
            let mut guard = self.pipeline.lock();
            let Some(pipeline) = guard.as_mut() else {
                return;
            };
            let wanted = self.gate(pipeline, level);
            if wanted {
                if pipeline.encoder.is_none() {
                    pipeline.encoder = Encoder::new(bitrate).ok();
                }
                if let Some(encoder) = pipeline.encoder.as_mut() {
                    if encoder.bitrate() != bitrate {
                        encoder.set_bitrate(bitrate);
                    }
                    if !pipeline.open
                        && let Some(previous) = pipeline.previous.take()
                        && let Ok(packet) = encoder.encode(&previous)
                    {
                        outgoing.push((seq.wrapping_sub(1), level_byte(level_of(&previous)), packet, previous));
                    }
                    if let Ok(packet) = encoder.encode(&frame) {
                        outgoing.push((seq, level_byte(level), packet, frame.clone()));
                    }
                }
            } else if pipeline.open {
                ended = true;
            }
            pipeline.open = wanted;
            pipeline.previous = Some(frame);
        }
        self.transmitting.store(!outgoing.is_empty(), Ordering::Release);
        let targets = self.targets();
        let local = self.local();
        let mut events = Vec::new();
        for (frame_seq, level_value, packet, pcm) in &outgoing {
            let payload = client_frame(*frame_seq, 0, *level_value, packet);
            for target in &targets {
                target.send_frame(&payload);
            }
            events.extend(local.local_frame(*frame_seq, pcm, Some(packet), level, now));
        }
        if ended {
            let payload = client_frame(seq, FLAG_END, 0, &[]);
            for target in &targets {
                target.send_frame(&payload);
            }
        }
        if outgoing.is_empty() {
            events.extend(local.local_frame(seq, &[], None, level, now));
        }
        speaker::fire(events);
    }

    fn close_pipeline(&self) {
        let was_open = {
            let mut guard = self.pipeline.lock();
            let was_open = guard.as_ref().is_some_and(|pipeline| pipeline.open);
            *guard = None;
            was_open
        };
        if was_open {
            let seq = self.seq.fetch_add(1, Ordering::AcqRel).wrapping_add(1) as u16;
            let payload = client_frame(seq, FLAG_END, 0, &[]);
            for target in self.targets() {
                target.send_frame(&payload);
            }
        }
        self.transmitting.store(false, Ordering::Release);
        self.level.store(0f32.to_bits(), Ordering::Release);
        let local = self.local();
        speaker::fire(local.local_frame(0, &[], None, 0.0, Instant::now()));
    }

    pub fn start(self: &Arc<Self>, source: Source) -> Result<String, String> {
        self.stop();
        let stop = Arc::new(AtomicBool::new(false));
        let (ready_tx, ready_rx) = bounded::<Result<String, String>>(1);
        let hub = Arc::downgrade(self);
        let stopping = stop.clone();
        let generation = self.generation.fetch_add(1, Ordering::AcqRel) + 1;
        let handle = std::thread::Builder::new()
            .name(String::from("shade-voice-capture"))
            .spawn(move || run_source(hub, source, stopping, ready_tx, generation))
            .map_err(|error| format!("could not start the microphone thread: {error}"))?;
        *self.running.lock() = Some(Running { stop: stop.clone(), thread: Some(handle.thread().clone()), generation });
        match ready_rx.recv_timeout(Duration::from_secs(8)) {
            Ok(Ok(name)) => Ok(name),
            Ok(Err(error)) => {
                self.stop();
                Err(error)
            }
            Err(_) => {
                self.stop();
                Err(String::from("the microphone did not start in time"))
            }
        }
    }

    pub fn stop(&self) {
        let running = self.running.lock().take();
        if let Some(running) = running {
            running.stop.store(true, Ordering::Release);
            if let Some(thread) = running.thread {
                thread.unpark();
            }
        }
        if self.open.swap(false, Ordering::AcqRel) || self.pipeline.lock().is_some() {
            self.close_pipeline();
        }
        self.device.write().clear();
    }

    fn finished(&self, generation: u64, error: Option<String>) {
        let current = self.running.lock().as_ref().map(|running| running.generation);
        if current != Some(generation) {
            return;
        }
        self.running.lock().take();
        self.open.store(false, Ordering::Release);
        self.close_pipeline();
        self.device.write().clear();
        if let Some(error) = error {
            *self.failure.lock() = Some(error);
        }
    }
}

fn run_source(hub: Weak<CaptureHub>, source: Source, stop: Arc<AtomicBool>, ready: Sender<Result<String, String>>, generation: u64) {
    let name = source.describe();
    match source {
        Source::Device(device) => {
            let microphone = match Microphone::open(device.as_deref()) {
                Ok(microphone) => microphone,
                Err(error) => {
                    let _ = ready.send(Err(format!("could not open the microphone: {error}")));
                    return;
                }
            };
            let name = if microphone.name().is_empty() { name } else { microphone.name().to_string() };
            let channels = microphone.channels() as usize;
            let Some(owner) = hub.upgrade() else {
                return;
            };
            owner.begin(microphone.sample_rate(), name.clone());
            drop(owner);
            let _ = ready.send(Ok(name));
            let receiver: Receiver<Vec<f32>> = microphone.receiver().clone();
            let mut error = None;
            while !stop.load(Ordering::Acquire) {
                match receiver.recv_timeout(Duration::from_millis(100)) {
                    Ok(block) => match hub.upgrade() {
                        Some(owner) => owner.feed(&block, channels),
                        None => break,
                    },
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => {
                        error = Some(String::from("the microphone stopped sending audio"));
                        break;
                    }
                }
            }
            drop(microphone);
            if let Some(owner) = hub.upgrade() {
                owner.finished(generation, error);
            }
        }
        Source::Tone(frequency) => generate(hub, name, stop, ready, generation, move |time| {
            let on = time.rem_euclid(TONE_PERIOD) < TONE_ON;
            if on { (std::f64::consts::TAU * frequency as f64 * time).sin() as f32 * TONE_AMPLITUDE } else { 0.0 }
        }),
        Source::Samples { samples, rate } => {
            let length = samples.len().max(1);
            generate(hub, name, stop, ready, generation, move |time| {
                let index = (time * rate as f64) as usize % length;
                samples.get(index).copied().unwrap_or(0.0)
            })
        }
    }
}

fn generate(hub: Weak<CaptureHub>, name: String, stop: Arc<AtomicBool>, ready: Sender<Result<String, String>>, generation: u64, sample: impl Fn(f64) -> f32) {
    let Some(owner) = hub.upgrade() else {
        return;
    };
    owner.begin(RATE, name.clone());
    drop(owner);
    let _ = ready.send(Ok(name));
    let started = Instant::now();
    let mut produced: u64 = 0;
    let mut block = Vec::with_capacity(RATE as usize / 50);
    while !stop.load(Ordering::Acquire) {
        std::thread::park_timeout(GENERATOR_STEP);
        let due = (started.elapsed().as_secs_f64() * RATE as f64) as u64;
        block.clear();
        while produced < due {
            block.push(sample(produced as f64 / RATE as f64));
            produced += 1;
        }
        match hub.upgrade() {
            Some(owner) if !block.is_empty() => owner.feed(&block, 1),
            Some(_) => {}
            None => return,
        }
    }
    if let Some(owner) = hub.upgrade() {
        owner.finished(generation, None);
    }
}
