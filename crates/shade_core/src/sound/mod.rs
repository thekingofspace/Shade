pub mod dsp;
pub mod environment;
pub mod graph;
pub mod hooks;
pub mod kit;
pub mod nodes;
pub mod occlusion;
pub mod processors;
pub mod wired;

pub use hooks::{AudioBlock, AudioStream, Microphone, OutputTap, bind_graph_input, bound_graph_inputs, graph_input_names, graph_input_stream, input_devices, output_sample_rate, tap_output};

use std::collections::{HashMap, HashSet};
use std::num::NonZero;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, OnceLock, Weak};
use std::time::{Duration, Instant};

use bevy::math::Vec3;
use parking_lot::Mutex;
use uuid::Uuid;

use crate::datatypes::CFrame;
use crate::enums::SoundDampeningMode;
use crate::instance::sound::{ModifierState, SoundOutputState, SoundServiceState, SoundState, WireState, WiredSoundState};
use crate::instance::{BasePart, Instance, WeakInstance};
use crate::signal::GameBindableInput;
use dsp::{Effect, EffectKind, Occluder, Occlusion};

const PARAMETER_BLOCK: u32 = 64;
const GAIN_SMOOTHING: f32 = 0.002;
const KEEP_ALIVE: Duration = Duration::from_secs(20);
const MAX_PATH_DEPTH: usize = 32;
const MAX_PATHS: usize = 64;

pub struct Pcm {
    pub samples: Vec<f32>,
    pub frames: usize,
    pub sample_rate: u32,
}

impl Pcm {
    pub fn length(&self) -> f32 {
        self.frames as f32 / self.sample_rate.max(1) as f32
    }

    pub(crate) fn frame(&self, index: usize) -> [f32; 2] {
        let base = index.min(self.frames.saturating_sub(1)) * 2;
        [self.samples.get(base).copied().unwrap_or(0.0), self.samples.get(base + 1).copied().unwrap_or(0.0)]
    }
}

enum PcmSlot {
    Loading,
    Ready { pcm: Weak<Pcm>, keep: Option<(Arc<Pcm>, Instant)> },
    Failed(String, Instant),
}

static PCM: LazyLock<Mutex<HashMap<PathBuf, PcmSlot>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

pub fn decode(bytes: Vec<u8>) -> Result<Pcm, String> {
    let decoder = rodio::Decoder::new(std::io::Cursor::new(bytes)).map_err(|error| error.to_string())?;
    let channels = rodio::Source::channels(&decoder).get() as usize;
    let sample_rate = rodio::Source::sample_rate(&decoder).get();
    let raw: Vec<f32> = decoder.map(|sample| sample as f32).collect();
    let frames = raw.len() / channels.max(1);
    let mut samples = Vec::with_capacity(frames * 2);
    for frame in raw.chunks(channels.max(1)) {
        let left = frame[0];
        let right = if channels > 1 { frame[1] } else { left };
        samples.push(left);
        samples.push(right);
    }
    Ok(Pcm { samples, frames, sample_rate })
}

const FAILED_RETRY: Duration = Duration::from_secs(30);

fn expire_slots(slots: &mut HashMap<PathBuf, PcmSlot>) {
    let now = Instant::now();
    let mut expired = Vec::new();
    for slot in slots.values_mut() {
        if let PcmSlot::Ready { keep, .. } = slot
            && keep.as_ref().is_some_and(|(_, touched)| now.duration_since(*touched) > KEEP_ALIVE)
        {
            expired.extend(keep.take());
        }
    }
    drop(expired);
    slots.retain(|_, slot| match slot {
        PcmSlot::Ready { pcm, keep: None } => pcm.strong_count() > 0,
        PcmSlot::Failed(_, at) => now.duration_since(*at) < FAILED_RETRY,
        _ => true,
    });
    crate::memory::shrink_map(slots);
}

pub fn expire_pcm() {
    let mut slots = PCM.lock();
    expire_slots(&mut slots);
}

pub fn decoded_sounds() -> (usize, usize) {
    let slots = PCM.lock();
    slots
        .values()
        .filter_map(|slot| match slot {
            PcmSlot::Ready { pcm, keep } => keep.as_ref().map(|(pcm, _)| pcm.clone()).or_else(|| pcm.upgrade()),
            _ => None,
        })
        .fold((0, 0), |(count, bytes), pcm| (count + 1, bytes + pcm.samples.capacity() * std::mem::size_of::<f32>()))
}

pub fn request_pcm(path: &Path) -> Option<Arc<Pcm>> {
    let mut slots = PCM.lock();
    let now = Instant::now();
    expire_slots(&mut slots);
    match slots.get_mut(path) {
        Some(PcmSlot::Loading | PcmSlot::Failed(..)) => return None,
        Some(PcmSlot::Ready { pcm, keep }) => {
            if let Some(strong) = keep.as_ref().map(|(pcm, _)| pcm.clone()).or_else(|| pcm.upgrade()) {
                *keep = Some((strong.clone(), now));
                return Some(strong);
            }
        }
        None => {}
    }
    slots.insert(path.to_path_buf(), PcmSlot::Loading);
    let path = path.to_path_buf();
    crate::tasks::spawn_blocking(move || {
        let result = crate::pack::read(&path).map_err(|error| error.to_string()).and_then(decode);
        let slot = match result {
            Ok(pcm) => {
                let pcm = Arc::new(pcm);
                PcmSlot::Ready { pcm: Arc::downgrade(&pcm), keep: Some((pcm, Instant::now())) }
            }
            Err(message) => {
                bevy::log::warn!("could not decode {}: {message}", path.display());
                PcmSlot::Failed(message, Instant::now())
            }
        };
        PCM.lock().insert(path, slot);
    });
    None
}

pub fn audio_failure(path: &Path) -> Option<String> {
    match PCM.lock().get(path) {
        Some(PcmSlot::Failed(message, _)) => Some(message.clone()),
        _ => None,
    }
}

struct Engine {
    mixer: rodio::mixer::Mixer,
    device: rodio::mixer::Mixer,
    sample_rate: u32,
}

static AUDIO_UNAVAILABLE: AtomicBool = AtomicBool::new(false);

pub fn audio_unavailable() -> bool {
    AUDIO_UNAVAILABLE.load(Ordering::Acquire)
}

static ENGINE: OnceLock<Engine> = OnceLock::new();
static ENGINE_STARTED: AtomicBool = AtomicBool::new(false);

static OUTPUT_ERRORS: AtomicU64 = AtomicU64::new(0);

pub(crate) fn report_stream_error(kind: &str, counter: &AtomicU64, error: &dyn std::fmt::Display) {
    if counter.fetch_add(1, Ordering::Relaxed) == 0 {
        bevy::log::warn!("{kind} error: {error} (repeats of this error are not logged)");
    }
}

fn output_error(error: rodio::cpal::StreamError) {
    report_stream_error("audio stream", &OUTPUT_ERRORS, &error);
}

fn open_output() -> Result<rodio::MixerDeviceSink, rodio::DeviceSinkError> {
    use rodio::cpal::traits::{DeviceTrait, HostTrait};
    let open = |builder: rodio::DeviceSinkBuilder| builder.with_error_callback(output_error as fn(rodio::cpal::StreamError)).open_sink_or_fallback();
    rodio::DeviceSinkBuilder::from_default_device().and_then(open).or_else(|original| {
        let Ok(devices) = rodio::cpal::default_host().output_devices() else {
            return Err(original);
        };
        devices
            .filter(|device| device.description().map(|description| description.driver().is_some_and(|driver| driver != "null")).unwrap_or(false))
            .find_map(|device| rodio::DeviceSinkBuilder::from_device(device).and_then(open).ok())
            .ok_or(original)
    })
}

pub fn start_engine() {
    if ENGINE_STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    let spawned = std::thread::Builder::new().name(String::from("shade-audio")).spawn(|| match open_output() {
        Ok(mut sink) => {
            sink.log_on_drop(false);
            let rate = sink.config().sample_rate();
            let sample_rate = rate.get();
            let device = sink.mixer().clone();
            let (bus, source) = rodio::mixer::mixer(NonZero::new(2).expect("two channels"), rate);
            device.add(environment::MasterBus::new(source, sample_rate));
            let _ = ENGINE.set(Engine { mixer: bus, device, sample_rate });
            loop {
                std::thread::park();
            }
        }
        Err(error) => {
            AUDIO_UNAVAILABLE.store(true, Ordering::Release);
            bevy::log::warn!("audio output is unavailable: {error}");
        }
    });
    if let Err(error) = spawned {
        bevy::log::warn!("could not start the audio thread: {error}");
    }
}

#[derive(Clone)]
struct VoiceParams {
    gains: [f32; 2],
    speed: f32,
    looped: bool,
    paused: bool,
    seek: Option<(u64, f64)>,
    effects: Vec<(EffectKind, ModifierState)>,
    occlusion: Option<Occlusion>,
}

struct VoiceControl {
    params: Mutex<VoiceParams>,
    version: AtomicU64,
    position: AtomicU64,
    finished: AtomicBool,
    loops: AtomicU32,
    alive: AtomicBool,
}

impl VoiceControl {
    fn set(&self, params: VoiceParams) {
        *self.params.lock() = params;
        self.version.fetch_add(1, Ordering::Release);
    }

    fn position(&self) -> f64 {
        f64::from_bits(self.position.load(Ordering::Acquire))
    }
}

enum VoiceInput {
    Pcm(Arc<Pcm>),
    Live(hooks::LiveReader),
}

struct Voice {
    input: VoiceInput,
    control: Arc<VoiceControl>,
    rate: f32,
    cursor: f64,
    params: VoiceParams,
    version: u64,
    seek_serial: u64,
    chain: Vec<(EffectKind, Effect)>,
    occluder: Occluder,
    frame: [f32; 2],
    channel: usize,
    gains: [f32; 2],
    counter: u32,
    finished: bool,
}

impl Voice {
    fn refresh(&mut self) {
        let version = self.control.version.load(Ordering::Acquire);
        if version == self.version {
            return;
        }
        let Some(params) = self.control.params.try_lock().map(|params| params.clone()) else {
            return;
        };
        self.version = version;
        let kinds: Vec<EffectKind> = params.effects.iter().map(|(kind, _)| *kind).collect();
        if kinds != self.chain.iter().map(|(kind, _)| *kind).collect::<Vec<_>>() {
            self.chain = kinds.into_iter().map(|kind| (kind, Effect::new(kind, self.rate))).collect();
        }
        if let Some((serial, seconds)) = params.seek
            && serial != self.seek_serial
        {
            self.seek_serial = serial;
            if let VoiceInput::Pcm(pcm) = &self.input {
                self.cursor = (seconds * pcm.sample_rate as f64).clamp(0.0, pcm.frames as f64);
            }
            self.finished = false;
            self.control.finished.store(false, Ordering::Release);
        }
        self.params = params;
    }

    fn next_frame(&mut self) -> [f32; 2] {
        if self.counter % PARAMETER_BLOCK == 0 {
            self.refresh();
            if let VoiceInput::Pcm(pcm) = &self.input {
                self.control.position.store((self.cursor / pcm.sample_rate.max(1) as f64).to_bits(), Ordering::Release);
            }
        }
        self.counter = self.counter.wrapping_add(1);
        let mut frame = [0.0; 2];
        match &mut self.input {
            VoiceInput::Pcm(pcm) => {
                if !self.params.paused && !self.finished && pcm.frames > 0 {
                    let index = self.cursor.floor() as usize;
                    let fraction = (self.cursor - index as f64) as f32;
                    let next = if index + 1 >= pcm.frames && self.params.looped { 0 } else { index + 1 };
                    let (a, b) = (pcm.frame(index), pcm.frame(next));
                    frame = [a[0] + (b[0] - a[0]) * fraction, a[1] + (b[1] - a[1]) * fraction];
                    self.cursor += self.params.speed as f64 * pcm.sample_rate as f64 / self.rate as f64;
                    if self.cursor >= pcm.frames as f64 {
                        if self.params.looped {
                            self.cursor -= pcm.frames as f64;
                            self.control.loops.fetch_add(1, Ordering::AcqRel);
                        } else {
                            self.finished = true;
                            self.control.finished.store(true, Ordering::Release);
                        }
                    }
                }
            }
            VoiceInput::Live(reader) => {
                let sample = reader.next_frame(self.params.speed, self.rate);
                if !self.params.paused {
                    frame = sample;
                }
            }
        }
        for (index, (kind, effect)) in self.chain.iter_mut().enumerate() {
            if let Some((_, settings)) = self.params.effects.get(index) {
                frame = effect.process(*kind, frame, settings, self.rate);
            }
        }
        frame = self.occluder.process(frame, self.params.occlusion, self.rate);
        for channel in 0..2 {
            self.gains[channel] += (self.params.gains[channel] - self.gains[channel]) * GAIN_SMOOTHING;
            frame[channel] *= self.gains[channel];
        }
        frame
    }
}

impl Iterator for Voice {
    type Item = rodio::Sample;

    fn next(&mut self) -> Option<Self::Item> {
        if !self.control.alive.load(Ordering::Acquire) {
            return None;
        }
        if self.channel == 0 {
            self.frame = self.next_frame();
        }
        let sample = self.frame[self.channel];
        self.channel ^= 1;
        Some(sample as rodio::Sample)
    }
}

impl rodio::Source for Voice {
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

#[derive(Clone)]
pub struct SoundSignals {
    pub played: GameBindableInput,
    pub paused: GameBindableInput,
    pub resumed: GameBindableInput,
    pub stopped: GameBindableInput,
    pub ended: GameBindableInput,
    pub did_loop: GameBindableInput,
}

impl Default for SoundSignals {
    fn default() -> Self {
        Self {
            played: GameBindableInput::new("Played"),
            paused: GameBindableInput::new("Paused"),
            resumed: GameBindableInput::new("Resumed"),
            stopped: GameBindableInput::new("Stopped"),
            ended: GameBindableInput::new("Ended"),
            did_loop: GameBindableInput::new("DidLoop"),
        }
    }
}

impl SoundSignals {
    pub fn by_name(&self, name: &str) -> Option<GameBindableInput> {
        Some(match name {
            "Played" => self.played.clone(),
            "Paused" => self.paused.clone(),
            "Resumed" => self.resumed.clone(),
            "Stopped" => self.stopped.clone(),
            "Ended" => self.ended.clone(),
            "DidLoop" => self.did_loop.clone(),
            _ => return None,
        })
    }

    fn disconnect_all(&self) {
        for signal in [&self.played, &self.paused, &self.resumed, &self.stopped, &self.ended, &self.did_loop] {
            signal.disconnect_all();
        }
    }
}

struct Tick {
    interval: f32,
    signal: GameBindableInput,
    last: i64,
}

#[derive(Default)]
struct SourceRuntime {
    signals: SoundSignals,
    ticks: Vec<Tick>,
    voices: HashMap<String, Arc<VoiceControl>>,
    clock: f64,
    loops_seen: u32,
    seek: Option<f64>,
    seek_serial: u64,
    wired: wired::WiredRuntime,
    stream: Option<AudioStream>,
    live: HashMap<String, hooks::LiveQueue>,
    occlusion: occlusion::SourceCache,
    measured: String,
}

impl SourceRuntime {
    fn kill_voices(&mut self) {
        for (_, voice) in self.voices.drain() {
            voice.alive.store(false, Ordering::Release);
        }
        self.live.clear();
        self.wired.kill();
    }

    fn sounding(&self) -> bool {
        !self.voices.is_empty() || self.wired.has_voice() || self.stream.is_some()
    }

    fn prune_ticks(&mut self) {
        self.ticks.retain(|tick| tick.signal.has_bindings() || tick.signal.handle_count() > 1);
    }
}

impl Drop for SourceRuntime {
    fn drop(&mut self) {
        if let Some(stream) = self.stream.take() {
            stream.set_bound(false);
        }
        self.kill_voices();
    }
}

static SOUNDING: LazyLock<Mutex<Vec<WeakInstance>>> = LazyLock::new(|| Mutex::new(Vec::new()));

fn with_runtime<R>(instance: &Instance, action: impl FnOnce(&mut SourceRuntime) -> R) -> R {
    let (result, sounding) = instance.with_extra(|runtime: &mut SourceRuntime| {
        let was = runtime.sounding();
        let result = action(runtime);
        (result, !was && runtime.sounding())
    });
    if sounding {
        let mut list = SOUNDING.lock();
        if !list.iter().any(|weak| weak.upgrade().as_ref() == Some(instance)) {
            list.push(instance.downgrade());
        }
    }
    result
}

fn existing_runtime<R>(instance: &Instance, action: impl FnOnce(&mut SourceRuntime) -> R) -> Option<R> {
    instance.existing_extra(action)
}

pub fn is_source(instance: &Instance) -> bool {
    matches!(instance.class_name(), "Sound" | "SoundEmitter" | "WiredSound") || instance.is_a("Sound") || instance.is_a("SoundEmitter") || instance.is_a("WiredSound")
}

fn is_wired(instance: &Instance) -> bool {
    instance.is_a("WiredSound")
}

pub fn signal(instance: &Instance, name: &str) -> Option<GameBindableInput> {
    if !is_source(instance) {
        return None;
    }
    let wired = is_wired(instance);
    with_runtime(instance, |runtime| match name {
        "SoundEvent" if wired => Some(runtime.wired.sound_event.clone()),
        "DidLoop" if wired => None,
        _ => runtime.signals.by_name(name),
    })
}

fn time_position(instance: &Instance) -> f32 {
    instance
        .with_state(|state: &SoundState| state.time_position)
        .or_else(|| instance.with_state(|state: &WiredSoundState| state.time_position))
        .unwrap_or(0.0)
}

fn set_playback(instance: &Instance, playing: bool, rewind: bool) {
    if is_wired(instance) {
        instance.update_state(|state: &mut WiredSoundState| {
            state.playing = playing;
            if rewind {
                state.time_position = 0.0;
            }
        });
    } else {
        instance.update_state(|state: &mut SoundState| {
            state.playing = playing;
            if rewind {
                state.time_position = 0.0;
            }
        });
    }
}

pub fn on_tick(instance: &Instance, interval: f32) -> GameBindableInput {
    let position = time_position(instance);
    let interval = interval.max(0.001);
    with_runtime(instance, |runtime| {
        runtime.prune_ticks();
        if let Some(tick) = runtime.ticks.iter().find(|tick| tick.interval == interval) {
            return tick.signal.clone();
        }
        let signal = GameBindableInput::new("OnTick");
        runtime.ticks.push(Tick { interval, signal: signal.clone(), last: (position / interval).floor() as i64 });
        signal
    })
}

pub fn tick_count(instance: &Instance) -> usize {
    existing_runtime(instance, |runtime| runtime.ticks.len()).unwrap_or(0)
}

pub fn seek(instance: &Instance, time: f32) {
    if is_source(instance) {
        with_runtime(instance, |runtime| runtime.seek = Some(time as f64));
    }
}

pub fn play(instance: &Instance) {
    set_playback(instance, true, true);
    let signal = with_runtime(instance, |runtime| {
        runtime.seek = Some(0.0);
        runtime.signals.played.clone()
    });
    signal.fire(Vec::new());
}

pub fn stop(instance: &Instance) {
    set_playback(instance, false, true);
    let signal = with_runtime(instance, |runtime| {
        runtime.kill_voices();
        runtime.clock = 0.0;
        runtime.seek = Some(0.0);
        runtime.signals.stopped.clone()
    });
    signal.fire(Vec::new());
}

pub fn pause(instance: &Instance) {
    set_playback(instance, false, false);
    let signal = with_runtime(instance, |runtime| runtime.signals.paused.clone());
    signal.fire(Vec::new());
}

pub fn resume(instance: &Instance) {
    set_playback(instance, true, false);
    let signal = with_runtime(instance, |runtime| runtime.signals.resumed.clone());
    signal.fire(Vec::new());
}

pub fn bind_stream(instance: &Instance, stream: Option<&AudioStream>) {
    if let Some(stream) = stream {
        stream.set_bound(true);
    }
    let previous = with_runtime(instance, |runtime| {
        runtime.kill_voices();
        std::mem::replace(&mut runtime.stream, stream.cloned())
    });
    if let Some(previous) = previous {
        previous.set_bound(false);
    }
}

pub fn occlusion_of(instance: &Instance) -> Option<Occlusion> {
    existing_runtime(instance, |runtime| runtime.occlusion.strongest()).flatten()
}

pub fn bound_stream(instance: &Instance) -> Option<AudioStream> {
    existing_runtime(instance, |runtime| runtime.stream.clone()).flatten()
}

pub fn release(instance: &Instance) {
    if let Some(runtime) = instance.take_extra::<SourceRuntime>() {
        runtime.signals.disconnect_all();
        runtime.wired.disconnect_all();
        for tick in &runtime.ticks {
            tick.signal.disconnect_all();
        }
        drop(runtime);
    }
}

fn sounding_sources() -> Vec<Instance> {
    let mut list = SOUNDING.lock();
    list.retain(|weak| weak.upgrade().is_some_and(|instance| instance.existing_extra(|runtime: &mut SourceRuntime| runtime.sounding()).unwrap_or(false)));
    crate::memory::shrink_vec(&mut list);
    list.iter().filter_map(WeakInstance::upgrade).collect()
}

pub fn sounding_count() -> usize {
    SOUNDING.lock().len()
}

pub fn silence_all() {
    for source in sounding_sources() {
        existing_runtime(&source, SourceRuntime::kill_voices);
    }
}

struct VoicePath {
    key: String,
    effects: Vec<(EffectKind, ModifierState)>,
    pitch: f32,
    output: Instance,
}

fn modifier(instance: &Instance) -> Option<(EffectKind, ModifierState)> {
    let state = instance.with_state(|state: &ModifierState| state.clone())?;
    if instance.class_name() == "SoundPitch" {
        return None;
    }
    EffectKind::from_class(instance.class_name()).map(|kind| (kind, state))
}

fn pitch_of(instance: &Instance) -> f32 {
    if instance.class_name() != "SoundPitch" {
        return 1.0;
    }
    instance.with_state(|state: &ModifierState| if state.enabled { state.pitch } else { 1.0 }).unwrap_or(1.0)
}

fn child_chain(sound: &Instance) -> (Vec<(EffectKind, ModifierState)>, f32) {
    let mut effects = Vec::new();
    let mut pitch = 1.0;
    for child in sound.children() {
        if child.is_a("SoundModifier") {
            pitch *= pitch_of(&child);
            effects.extend(modifier(&child));
        }
    }
    (effects, pitch)
}

fn wired_paths(emitter: &Instance, edges: &HashMap<Uuid, Vec<Instance>>) -> Vec<VoicePath> {
    let mut paths = Vec::new();
    let mut stack: Vec<(Instance, Vec<Instance>)> = vec![(emitter.clone(), Vec::new())];
    while let Some((node, trail)) = stack.pop() {
        if paths.len() >= MAX_PATHS {
            break;
        }
        for next in edges.get(&node.uuid()).into_iter().flatten() {
            if trail.contains(next) || trail.len() >= MAX_PATH_DEPTH {
                continue;
            }
            if next.class_name() == "SoundOutput" {
                let mut effects = Vec::new();
                let mut pitch = 1.0;
                for step in &trail {
                    pitch *= pitch_of(step);
                    effects.extend(modifier(step));
                }
                let key = trail.iter().chain(std::iter::once(next)).map(|step| step.uuid().to_string()).collect::<Vec<_>>().join(">");
                paths.push(VoicePath { key, effects, pitch, output: next.clone() });
            } else if next.is_a("SoundModifier") {
                let mut extended = trail.clone();
                extended.push(next.clone());
                stack.push((next.clone(), extended));
            }
        }
    }
    paths
}

pub fn wired_outputs(emitter: &Instance, game: &Instance) -> Vec<(Vec<&'static str>, Instance)> {
    let mut edges: HashMap<Uuid, Vec<Instance>> = HashMap::new();
    for wire in game.descendants().iter().filter(|instance| instance.class_name() == "Wire") {
        if let Some((source, target)) = wire.with_state(|state: &WireState| state.ends()).flatten() {
            edges.entry(source.uuid()).or_default().push(target);
        }
    }
    let mut found = Vec::new();
    let mut stack: Vec<(Instance, Vec<Instance>)> = vec![(emitter.clone(), Vec::new())];
    while let Some((node, trail)) = stack.pop() {
        for next in edges.get(&node.uuid()).into_iter().flatten() {
            if trail.contains(next) || trail.len() >= MAX_PATH_DEPTH {
                continue;
            }
            if next.class_name() == "SoundOutput" {
                found.push((trail.iter().map(|step| step.class_name()).collect(), next.clone()));
            } else if next.is_a("SoundModifier") {
                let mut extended = trail.clone();
                extended.push(next.clone());
                stack.push((next.clone(), extended));
            }
        }
    }
    found
}

fn spatial_gains_of(part: Option<&BasePart>, listener: CFrame, minimum: f32, maximum: f32) -> [f32; 2] {
    spatial_gains(part.map(|part| part.cframe().position), listener, minimum, maximum)
}

fn spatial_gains(position: Option<Vec3>, listener: CFrame, minimum: f32, maximum: f32) -> [f32; 2] {
    let Some(position) = position else {
        return [1.0, 1.0];
    };
    let offset = position - listener.position;
    let distance = offset.length();
    let minimum = minimum.max(0.01);
    let maximum = maximum.max(minimum + 0.01);
    let fade = 1.0 - ((distance - minimum).max(0.0) / (maximum - minimum)).clamp(0.0, 1.0);
    let attenuation = (minimum / distance.max(minimum)) * fade;
    let right = listener.rotation.col(0);
    let pan = if distance > 1e-3 { (offset / distance).dot(right).clamp(-1.0, 1.0) } else { 0.0 };
    let angle = (pan + 1.0) * std::f32::consts::FRAC_PI_4;
    [angle.cos() * std::f32::consts::SQRT_2 * attenuation, angle.sin() * std::f32::consts::SQRT_2 * attenuation]
}

pub fn step(game: Option<&Instance>, popups: &[Instance], root: Option<&Path>, listener: CFrame, delta: f32) {
    let wires = game.map(|game| crate::instance::game::live_class_matching(game, "sound-wires", &["Wire"], |instance| instance.class_name() == "Wire")).unwrap_or_default();
    let game_sources = game.map(|game| crate::instance::game::live_class_matching(game, "sound-sources", &["Sound", "SoundEmitter", "WiredSound"], is_source)).unwrap_or_default();
    let mut edges: HashMap<Uuid, Vec<Instance>> = HashMap::new();
    for wire in wires.iter() {
        if let Some((source, target)) = wire.with_state(|state: &WireState| state.ends()).flatten() {
            edges.entry(source.uuid()).or_default().push(target);
        }
    }
    let engine = ENGINE.get();
    let service = game.and_then(|game| crate::instance::game::get_service(game, "SoundService"));
    let (dampening, play_when_unfocused, settings) = service
        .as_ref()
        .and_then(|service| service.with_state(|state: &SoundServiceState| (state.dampening, state.play_when_unfocused, state.occlusion_settings())))
        .unwrap_or((SoundDampeningMode::default(), true, None));
    let muted = !play_when_unfocused && !crate::input::snapshot().focused;
    environment::set_mode(dampening, engine.map(|engine| engine.sample_rate));
    let mut occlusion = match (game, service.as_ref(), settings) {
        (Some(game), Some(service), Some(settings)) => Some(occlusion::Pass::new(game, service, settings, listener.position, delta)),
        _ => None,
    };
    hooks::update_streams(listener, occlusion.as_mut());
    let mut live: HashSet<usize> = HashSet::new();
    let game_gain = if muted { 0.0 } else { 1.0 };
    let popup_sources: Vec<Instance> = popups.iter().flat_map(|popup| popup.descendants()).filter(is_source).collect();
    let sources = game_sources.iter().map(|source| (source, game_gain, true)).chain(popup_sources.iter().map(|source| (source, 1.0, false)));
    for (source, gain, in_game) in sources {
        live.insert(source.ptr_id());
        let pass = if in_game { occlusion.as_mut() } else { None };
        if is_wired(source) {
            wired::step_wired(source, root, listener, delta, engine, gain, pass);
        } else {
            step_source(source, &edges, root, listener, delta, engine, gain, pass);
        }
    }
    for source in sounding_sources() {
        if !live.contains(&source.ptr_id()) {
            existing_runtime(&source, SourceRuntime::kill_voices);
        }
    }
}

pub(super) fn occlusion_targets(source: &Instance, occlusion: Option<&mut occlusion::Pass>, playing: bool, emitters: &[(&str, Option<&BasePart>)]) -> Vec<Option<Occlusion>> {
    let Some(pass) = occlusion.filter(|_| playing) else {
        return vec![None; emitters.len()];
    };
    let mut cache = with_runtime(source, |runtime| std::mem::take(&mut runtime.occlusion));
    let targets = pass.targets(&mut cache, source.uuid().as_u128(), emitters);
    with_runtime(source, |runtime| runtime.occlusion = cache);
    targets
}

#[allow(clippy::too_many_arguments)]
fn step_source(source: &Instance, edges: &HashMap<Uuid, Vec<Instance>>, root: Option<&Path>, listener: CFrame, delta: f32, engine: Option<&Engine>, gain: f32, occlusion: Option<&mut occlusion::Pass>) {
    let Some(state) = source.with_state(|state: &SoundState| state.clone()) else {
        return;
    };
    let wanted = state.playing || existing_runtime(source, |runtime| !runtime.voices.is_empty() || runtime.measured != state.sound_id).unwrap_or(true);
    let pcm = root.filter(|_| wanted && !state.sound_id.is_empty()).and_then(|root| request_pcm(&root.join(&state.sound_id)));
    if pcm.is_some() {
        with_runtime(source, |runtime| {
            if runtime.measured != state.sound_id {
                runtime.measured = state.sound_id.clone();
            }
        });
    }
    if let Some(pcm) = &pcm
        && (state.time_length - pcm.length()).abs() > 1e-4
    {
        source.update_state(|state: &mut SoundState| state.time_length = pcm.length());
    }
    let paths: Vec<VoicePath> = if source.is_a("Sound") {
        let (effects, pitch) = child_chain(source);
        vec![VoicePath { key: String::from("direct"), effects, pitch, output: source.clone() }]
    } else {
        wired_paths(source, edges)
    };
    let length = pcm.as_ref().map(|pcm| pcm.length() as f64).unwrap_or(0.0);
    let emitters: Vec<Option<BasePart>> = paths.iter().map(|path| occlusion::emitter(&path.output)).collect();
    let keyed: Vec<(&str, Option<&BasePart>)> = paths.iter().zip(&emitters).map(|(path, emitter)| (path.key.as_str(), emitter.as_ref())).collect();
    let occluded = occlusion_targets(source, occlusion, state.playing, &keyed);
    let mut fire = Vec::new();
    let mut ended = false;
    with_runtime(source, |runtime| {
        if let Some(time) = runtime.seek.take() {
            runtime.clock = time;
            runtime.seek_serial += 1;
            for tick in runtime.ticks.iter_mut() {
                tick.last = (time / tick.interval as f64).floor() as i64;
            }
        }
        let lead_pitch = paths.first().map(|path| path.pitch).unwrap_or(1.0);
        if state.playing {
            match runtime.voices.values().next() {
                Some(voice) => {
                    let loops = voice.loops.load(Ordering::Acquire);
                    if loops > runtime.loops_seen {
                        for _ in runtime.loops_seen..loops {
                            fire.push(runtime.signals.did_loop.clone());
                        }
                        runtime.loops_seen = loops;
                        for tick in runtime.ticks.iter_mut() {
                            tick.last = -1;
                        }
                    }
                    runtime.clock = voice.position();
                    if voice.finished.load(Ordering::Acquire) {
                        ended = true;
                    }
                }
                None => {
                    runtime.clock += (delta * state.playback_speed * lead_pitch) as f64;
                    if length > 0.0 && runtime.clock >= length {
                        if state.looped {
                            runtime.clock %= length;
                            fire.push(runtime.signals.did_loop.clone());
                            for tick in runtime.ticks.iter_mut() {
                                tick.last = -1;
                            }
                        } else {
                            runtime.clock = length;
                            ended = true;
                        }
                    }
                }
            }
            for tick in runtime.ticks.iter_mut() {
                let index = (runtime.clock / tick.interval as f64).floor() as i64;
                if index > tick.last {
                    tick.last = index;
                    fire.push(tick.signal.clone());
                }
            }
        }
        if ended {
            fire.push(runtime.signals.ended.clone());
            runtime.kill_voices();
            runtime.clock = 0.0;
            runtime.seek = Some(0.0);
        }
        if occluded.iter().all(Option::is_none) {
            runtime.occlusion.reset();
        }
        let desired: HashSet<&str> = paths.iter().map(|path| path.key.as_str()).collect();
        runtime.voices.retain(|key, voice| {
            let keep = desired.contains(key.as_str()) && voice.alive.load(Ordering::Acquire);
            if !keep {
                voice.alive.store(false, Ordering::Release);
            }
            keep
        });
        let live = runtime.stream.clone();
        if let Some(stream) = &live {
            let frames = stream.take_frames();
            let keys: HashSet<&str> = paths.iter().map(|path| path.key.as_str()).collect();
            runtime.live.retain(|key, _| keys.contains(key.as_str()));
            for path in &paths {
                let queue = runtime.live.entry(path.key.clone()).or_insert_with(|| hooks::LiveQueue::new(stream.sample_rate()));
                if state.playing {
                    queue.push(&frames);
                } else {
                    queue.clear();
                }
            }
        }
        let Some(engine) = engine else {
            return;
        };
        if live.is_none() && pcm.is_none() {
            return;
        }
        if ended {
            return;
        }
        for ((path, emitter), occlusion) in paths.iter().zip(&emitters).zip(&occluded) {
            let (output_volume, minimum, maximum) = if path.output.class_name() == "SoundOutput" {
                path.output
                    .with_state(|output: &SoundOutputState| (output.volume, output.roll_off_min, output.roll_off_max))
                    .unwrap_or((1.0, 10.0, 100.0))
            } else {
                (1.0, state.roll_off_min, state.roll_off_max)
            };
            let spatial = spatial_gains_of(emitter.as_ref(), listener, minimum, maximum);
            let volume = state.volume * output_volume * gain;
            let params = VoiceParams {
                gains: [spatial[0] * volume, spatial[1] * volume],
                speed: state.playback_speed * path.pitch,
                looped: state.looped,
                paused: !state.playing,
                seek: Some((runtime.seek_serial, runtime.clock)),
                effects: path.effects.clone(),
                occlusion: *occlusion,
            };
            match runtime.voices.get(&path.key) {
                Some(voice) => voice.set(params),
                None if state.playing => {
                    let control = Arc::new(VoiceControl {
                        params: Mutex::new(params.clone()),
                        version: AtomicU64::new(1),
                        position: AtomicU64::new(runtime.clock.to_bits()),
                        finished: AtomicBool::new(false),
                        loops: AtomicU32::new(runtime.loops_seen),
                        alive: AtomicBool::new(true),
                    });
                    let (input, cursor) = match (&pcm, runtime.live.get(&path.key)) {
                        (_, Some(queue)) if live.is_some() => (VoiceInput::Live(queue.reader()), 0.0),
                        (Some(pcm), _) => (VoiceInput::Pcm(pcm.clone()), runtime.clock * pcm.sample_rate as f64),
                        _ => continue,
                    };
                    let voice = Voice {
                        input,
                        control: control.clone(),
                        rate: engine.sample_rate as f32,
                        cursor,
                        params,
                        version: 0,
                        seek_serial: runtime.seek_serial,
                        chain: Vec::new(),
                        occluder: Occluder::new(*occlusion),
                        frame: [0.0; 2],
                        channel: 0,
                        gains: [0.0; 2],
                        counter: 0,
                        finished: false,
                    };
                    engine.mixer.add(voice);
                    runtime.voices.insert(path.key.clone(), control);
                }
                None => {}
            }
        }
    });
    let clock = with_runtime(source, |runtime| runtime.clock) as f32;
    source.with_state_mut(|state: &mut SoundState| state.time_position = clock);
    if ended {
        source.update_state(|state: &mut SoundState| {
            state.playing = false;
            state.time_position = 0.0;
        });
    }
    for signal in fire {
        signal.fire(Vec::new());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone_voice(frequency: f32, occlusion: Option<Occlusion>) -> Voice {
        let rate = 48000u32;
        let frames = 9600usize;
        let samples = (0..frames).flat_map(|index| [(index as f32 / rate as f32 * std::f32::consts::TAU * frequency).sin(); 2]).collect();
        let pcm = Arc::new(Pcm { samples, frames, sample_rate: rate });
        let params = VoiceParams { gains: [1.0, 1.0], speed: 1.0, looped: true, paused: false, seek: None, effects: Vec::new(), occlusion };
        let control = Arc::new(VoiceControl {
            params: Mutex::new(params.clone()),
            version: AtomicU64::new(1),
            position: AtomicU64::new(0),
            finished: AtomicBool::new(false),
            loops: AtomicU32::new(0),
            alive: AtomicBool::new(true),
        });
        Voice {
            input: VoiceInput::Pcm(pcm),
            control,
            rate: rate as f32,
            cursor: 0.0,
            params,
            version: 0,
            seek_serial: 0,
            chain: Vec::new(),
            occluder: Occluder::new(occlusion),
            frame: [0.0; 2],
            channel: 0,
            gains: [1.0; 2],
            counter: 0,
            finished: false,
        }
    }

    fn loudness(voice: &mut Voice) -> f32 {
        let samples: Vec<f32> = voice.take(38400).collect();
        samples[9600..].iter().map(|sample| sample * sample).sum::<f32>() / (samples.len() - 9600) as f32
    }

    #[test]
    fn on_tick_reuses_signals_and_drops_unused_ones() {
        let sound = Instance::new("Sound").unwrap();
        let first = on_tick(&sound, 0.5);
        let again = on_tick(&sound, 0.5);
        assert!(first.same_as(&again), "the same interval shares one signal");
        drop(again);
        let other = on_tick(&sound, 1.0);
        assert_eq!(tick_count(&sound), 2);
        let _binding = other.bind_native(None, |_| {});
        drop(other);
        drop(first);
        for _ in 0..1000 {
            drop(on_tick(&sound, 0.25));
        }
        assert_eq!(tick_count(&sound), 2, "unbound ticks nobody holds are pruned");
    }

    #[test]
    fn dropping_a_sound_kills_its_voices() {
        let sound = Instance::new("Sound").unwrap();
        let control = Arc::new(VoiceControl {
            params: Mutex::new(VoiceParams { gains: [1.0; 2], speed: 1.0, looped: false, paused: false, seek: None, effects: Vec::new(), occlusion: None }),
            version: AtomicU64::new(1),
            position: AtomicU64::new(0),
            finished: AtomicBool::new(false),
            loops: AtomicU32::new(0),
            alive: AtomicBool::new(true),
        });
        with_runtime(&sound, |runtime| {
            runtime.voices.insert(String::from("direct"), control.clone());
        });
        assert!(sounding_count() >= 1);
        drop(sound);
        assert!(!control.alive.load(Ordering::Acquire), "the voice stops when its sound is freed");
        silence_all();
    }

    #[test]
    fn occlusion_lowers_and_muffles_a_playing_voice() {
        let wall = occlusion::combine(&[occlusion::Blocker::uniform(0.5)], &occlusion::OcclusionSettings {
            volume_reduction: 0.7,
            muffling: 1.0,
            cutoff: 400.0,
            default_dampening: 0.5,
            smoothing: 0.25,
        });
        let low_open = loudness(&mut tone_voice(100.0, None));
        let low_blocked = loudness(&mut tone_voice(100.0, Some(wall)));
        let ratio = low_blocked / low_open;
        assert!((ratio - wall.gain * wall.gain).abs() < 0.02, "a low hum only gets quieter: {ratio} vs {}", wall.gain * wall.gain);
        let high_open = loudness(&mut tone_voice(8000.0, None));
        let high_blocked = loudness(&mut tone_voice(8000.0, Some(wall)));
        assert!(high_blocked < high_open * wall.gain * wall.gain * 0.25, "a high tone is muffled as well: {high_blocked} vs {high_open}");
        let mut voice = tone_voice(100.0, None);
        voice.control.set(VoiceParams { occlusion: Some(wall), ..voice.params.clone() });
        let early: Vec<f32> = (&mut voice).take(960).collect();
        assert!(early.iter().any(|sample| sample.abs() > 0.9), "a newly occluded voice fades instead of cutting");
        (&mut voice).take(96000).for_each(drop);
        assert!((loudness(&mut voice) / low_open - wall.gain * wall.gain).abs() < 0.02, "and settles on the occluded level");
    }
}
