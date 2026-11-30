pub mod dsp;
pub mod environment;
pub mod graph;
pub mod hooks;
pub mod kit;
pub mod nodes;
pub mod processors;
pub mod wired;

pub use hooks::{AudioBlock, AudioStream, Microphone, OutputTap, input_devices, output_sample_rate, tap_output};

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
use crate::instance::sound::{ModifierState, SoundOutputState, SoundServiceState, SoundState, WireState, WiredSoundState};
use crate::instance::{BasePart, ClassHandle, Instance};
use crate::signal::GameBindableInput;
use dsp::{Effect, EffectKind};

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
    Failed(String),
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

pub fn request_pcm(path: &Path) -> Option<Arc<Pcm>> {
    let mut slots = PCM.lock();
    let now = Instant::now();
    for slot in slots.values_mut() {
        if let PcmSlot::Ready { keep, .. } = slot
            && keep.as_ref().is_some_and(|(_, touched)| now.duration_since(*touched) > KEEP_ALIVE)
        {
            *keep = None;
        }
    }
    slots.retain(|_, slot| !matches!(slot, PcmSlot::Ready { pcm, keep: None } if pcm.strong_count() == 0));
    match slots.get_mut(path) {
        Some(PcmSlot::Loading | PcmSlot::Failed(_)) => return None,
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
                PcmSlot::Failed(message)
            }
        };
        PCM.lock().insert(path, slot);
    });
    None
}

pub fn audio_failure(path: &Path) -> Option<String> {
    match PCM.lock().get(path) {
        Some(PcmSlot::Failed(message)) => Some(message.clone()),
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

pub fn start_engine() {
    if ENGINE_STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    let spawned = std::thread::Builder::new().name(String::from("shade-audio")).spawn(|| match rodio::DeviceSinkBuilder::open_default_sink() {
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
}

impl SourceRuntime {
    fn kill_voices(&mut self) {
        for (_, voice) in self.voices.drain() {
            voice.alive.store(false, Ordering::Release);
        }
        self.live.clear();
        self.wired.kill();
    }
}

static RUNTIME: LazyLock<Mutex<HashMap<Uuid, SourceRuntime>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

fn with_runtime<R>(instance: &Instance, action: impl FnOnce(&mut SourceRuntime) -> R) -> R {
    let mut runtime = RUNTIME.lock();
    action(runtime.entry(instance.uuid()).or_default())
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
    let signal = GameBindableInput::new("OnTick");
    let position = time_position(instance);
    let interval = interval.max(0.001);
    with_runtime(instance, |runtime| {
        runtime.ticks.push(Tick { interval, signal: signal.clone(), last: (position / interval).floor() as i64 });
    });
    signal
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
    let previous = with_runtime(instance, |runtime| {
        runtime.kill_voices();
        std::mem::replace(&mut runtime.stream, stream.cloned())
    });
    if let Some(previous) = previous {
        previous.set_bound(false);
    }
    if let Some(stream) = stream {
        stream.set_bound(true);
    }
}

pub fn bound_stream(instance: &Instance) -> Option<AudioStream> {
    RUNTIME.lock().get(&instance.uuid()).and_then(|runtime| runtime.stream.clone())
}

pub fn release(instance: &Instance) {
    if let Some(mut runtime) = RUNTIME.lock().remove(&instance.uuid()) {
        if let Some(stream) = runtime.stream.take() {
            stream.set_bound(false);
        }
        runtime.kill_voices();
        runtime.signals.disconnect_all();
        runtime.wired.disconnect_all();
        for tick in &runtime.ticks {
            tick.signal.disconnect_all();
        }
    }
}

pub fn silence_all() {
    for runtime in RUNTIME.lock().values_mut() {
        runtime.kill_voices();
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

fn location(instance: &Instance) -> Option<Vec3> {
    std::iter::once(instance.clone()).chain(instance.ancestors()).find_map(|ancestor| BasePart::cast(&ancestor)).map(|part| part.cframe().position)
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
    let descendants = game.map(Instance::descendants).unwrap_or_default();
    let mut edges: HashMap<Uuid, Vec<Instance>> = HashMap::new();
    for wire in descendants.iter().filter(|instance| instance.class_name() == "Wire") {
        if let Some((source, target)) = wire.with_state(|state: &WireState| state.ends()).flatten() {
            edges.entry(source.uuid()).or_default().push(target);
        }
    }
    let engine = ENGINE.get();
    let service = game.and_then(|game| crate::instance::game::get_service(game, "SoundService")).and_then(|service| service.with_state(|state: &SoundServiceState| state.clone()));
    let dampening = service.as_ref().map(|state| state.dampening).unwrap_or_default();
    let muted = service.as_ref().is_some_and(|state| !state.play_when_unfocused) && !crate::input::snapshot().focused;
    environment::set_mode(dampening, engine.map(|engine| engine.sample_rate));
    hooks::update_streams(listener);
    let mut live = HashSet::new();
    let game_gain = if muted { 0.0 } else { 1.0 };
    let popup_sources: Vec<Instance> = popups.iter().flat_map(|popup| popup.descendants()).filter(is_source).collect();
    let sources = descendants.iter().filter(|instance| is_source(instance)).map(|source| (source, game_gain)).chain(popup_sources.iter().map(|source| (source, 1.0)));
    for (source, gain) in sources {
        live.insert(source.uuid());
        if is_wired(source) {
            wired::step_wired(source, root, listener, delta, engine, gain);
        } else {
            step_source(source, &edges, root, listener, delta, engine, gain);
        }
    }
    for (uuid, runtime) in RUNTIME.lock().iter_mut() {
        if !live.contains(uuid) {
            runtime.kill_voices();
        }
    }
}

fn step_source(source: &Instance, edges: &HashMap<Uuid, Vec<Instance>>, root: Option<&Path>, listener: CFrame, delta: f32, engine: Option<&Engine>, gain: f32) {
    let Some(state) = source.with_state(|state: &SoundState| state.clone()) else {
        return;
    };
    let pcm = root.filter(|_| !state.sound_id.is_empty()).and_then(|root| request_pcm(&root.join(&state.sound_id)));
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
        for path in &paths {
            let (output_volume, minimum, maximum) = if path.output.class_name() == "SoundOutput" {
                path.output
                    .with_state(|output: &SoundOutputState| (output.volume, output.roll_off_min, output.roll_off_max))
                    .unwrap_or((1.0, 10.0, 100.0))
            } else {
                (1.0, state.roll_off_min, state.roll_off_max)
            };
            let spatial = spatial_gains(location(&path.output), listener, minimum, maximum);
            let volume = state.volume * output_volume * gain;
            let params = VoiceParams {
                gains: [spatial[0] * volume, spatial[1] * volume],
                speed: state.playback_speed * path.pitch,
                looped: state.looped,
                paused: !state.playing,
                seek: Some((runtime.seek_serial, runtime.clock)),
                effects: path.effects.clone(),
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
