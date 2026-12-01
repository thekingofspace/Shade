use std::collections::{HashMap, VecDeque};
use std::num::NonZero;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use parking_lot::Mutex;

use super::dsp::{Effect, EffectKind, Occluder, Occlusion};
use super::graph::{CompiledGraph, GraphPlayer, SoundGraph, compile};
use super::{ENGINE, Engine, Pcm, audio_failure, child_chain, occlusion, occlusion_targets, request_pcm, spatial_gains_of, with_runtime};
use crate::datatypes::CFrame;
use crate::instance::Instance;
use crate::instance::sound::{ModifierState, WiredSoundState};
use crate::instance::Variant;
use crate::signal::GameBindableInput;

const PARAMETER_BLOCK: u32 = 64;
const GAIN_SMOOTHING: f32 = 0.002;
const SCOPE_LENGTH: usize = 2048;
const PREVIEW_LOG: usize = 64;

enum GraphSlot {
    Loading,
    Ready(Arc<CompiledGraph>),
    Failed(String),
}

static GRAPHS: LazyLock<Mutex<HashMap<PathBuf, GraphSlot>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

pub fn load_graph(path: &Path) -> Result<CompiledGraph, String> {
    let bytes = crate::pack::read(path).map_err(|error| format!("{}: {error}", path.display()))?;
    let graph = SoundGraph::parse(&bytes)?;
    compile(&graph).map_err(|error| format!("{}: {error}", path.display()))
}

pub fn request_graph(path: &Path) -> Option<Arc<CompiledGraph>> {
    let mut graphs = GRAPHS.lock();
    match graphs.get(path) {
        Some(GraphSlot::Ready(graph)) => return Some(graph.clone()),
        Some(GraphSlot::Loading | GraphSlot::Failed(_)) => return None,
        None => {}
    }
    graphs.insert(path.to_path_buf(), GraphSlot::Loading);
    let path = path.to_path_buf();
    crate::tasks::spawn_blocking(move || {
        let slot = match load_graph(&path) {
            Ok(graph) => GraphSlot::Ready(Arc::new(graph)),
            Err(message) => {
                bevy::log::warn!("{message}");
                GraphSlot::Failed(message)
            }
        };
        GRAPHS.lock().insert(path, slot);
    });
    None
}

pub fn graph_failure(path: &Path) -> Option<String> {
    match GRAPHS.lock().get(path) {
        Some(GraphSlot::Failed(message)) => Some(message.clone()),
        _ => None,
    }
}

pub fn reload_graphs() {
    GRAPHS.lock().retain(|_, slot| matches!(slot, GraphSlot::Loading));
}

#[derive(Clone, Default)]
struct GraphParams {
    gains: [f32; 2],
    paused: bool,
    effects: Vec<(EffectKind, ModifierState)>,
    parameters: Vec<f32>,
    occlusion: Option<Occlusion>,
}

struct GraphControl {
    params: Mutex<GraphParams>,
    version: AtomicU64,
    position: AtomicU64,
    finished: AtomicBool,
    alive: AtomicBool,
    events: Mutex<Vec<(usize, f32)>>,
    scope: Option<Mutex<VecDeque<f32>>>,
}

impl GraphControl {
    fn new(params: GraphParams, scope: bool) -> Self {
        Self {
            params: Mutex::new(params),
            version: AtomicU64::new(1),
            position: AtomicU64::new(0f64.to_bits()),
            finished: AtomicBool::new(false),
            alive: AtomicBool::new(true),
            events: Mutex::new(Vec::new()),
            scope: scope.then(|| Mutex::new(VecDeque::with_capacity(SCOPE_LENGTH))),
        }
    }

    fn set(&self, params: GraphParams) {
        *self.params.lock() = params;
        self.version.fetch_add(1, Ordering::Release);
    }

    fn position(&self) -> f64 {
        f64::from_bits(self.position.load(Ordering::Acquire))
    }

    fn take_events(&self) -> Vec<(usize, f32)> {
        std::mem::take(&mut *self.events.lock())
    }

    fn kill(&self) {
        self.alive.store(false, Ordering::Release);
    }
}

struct GraphVoice {
    player: GraphPlayer,
    control: Arc<GraphControl>,
    params: GraphParams,
    version: u64,
    chain: Vec<(EffectKind, Effect)>,
    occluder: Occluder,
    gains: [f32; 2],
    frame: [f32; 2],
    channel: usize,
    counter: u32,
    pending: Vec<(usize, f32)>,
    scope: Vec<f32>,
}

impl GraphVoice {
    fn new(player: GraphPlayer, control: Arc<GraphControl>, params: GraphParams) -> Self {
        let mut voice = Self {
            player,
            control,
            params: GraphParams::default(),
            version: 0,
            chain: Vec::new(),
            occluder: Occluder::new(params.occlusion),
            gains: [0.0; 2],
            frame: [0.0; 2],
            channel: 0,
            counter: 0,
            pending: Vec::new(),
            scope: Vec::new(),
        };
        voice.apply(params);
        voice
    }

    fn apply(&mut self, params: GraphParams) {
        let kinds: Vec<EffectKind> = params.effects.iter().map(|(kind, _)| *kind).collect();
        if kinds != self.chain.iter().map(|(kind, _)| *kind).collect::<Vec<_>>() {
            self.chain = kinds.into_iter().map(|kind| (kind, Effect::new(kind, self.player.rate))).collect();
        }
        self.player.set_parameters(&params.parameters);
        self.params = params;
    }

    fn refresh(&mut self) {
        let version = self.control.version.load(Ordering::Acquire);
        if version != self.version
            && let Some(params) = self.control.params.try_lock().map(|params| params.clone())
        {
            self.version = version;
            self.apply(params);
        }
        self.control.position.store(self.player.time.to_bits(), Ordering::Release);
        if !self.pending.is_empty()
            && let Some(mut events) = self.control.events.try_lock()
        {
            events.append(&mut self.pending);
        }
        if let Some(scope) = &self.control.scope
            && !self.scope.is_empty()
            && let Some(mut buffer) = scope.try_lock()
        {
            buffer.extend(self.scope.drain(..));
            while buffer.len() > SCOPE_LENGTH {
                buffer.pop_front();
            }
        }
    }

    fn next_frame(&mut self) -> [f32; 2] {
        if self.counter % PARAMETER_BLOCK == 0 {
            self.refresh();
        }
        self.counter = self.counter.wrapping_add(1);
        let finished = self.player.finished;
        let mut frame = if self.params.paused || finished { [0.0; 2] } else { self.player.next_frame() };
        if !self.player.events.is_empty() {
            self.pending.append(&mut self.player.events);
        }
        if self.player.finished && !finished {
            self.control.finished.store(true, Ordering::Release);
        }
        for (index, (kind, effect)) in self.chain.iter_mut().enumerate() {
            if let Some((_, settings)) = self.params.effects.get(index) {
                frame = effect.process(*kind, frame, settings, self.player.rate);
            }
        }
        frame = self.occluder.process(frame, self.params.occlusion, self.player.rate);
        for channel in 0..2 {
            self.gains[channel] += (self.params.gains[channel] - self.gains[channel]) * GAIN_SMOOTHING;
            frame[channel] *= self.gains[channel];
        }
        if self.control.scope.is_some() {
            self.scope.push((frame[0] + frame[1]) * 0.5);
        }
        frame
    }
}

impl Iterator for GraphVoice {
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
        Some(sample)
    }
}

impl rodio::Source for GraphVoice {
    fn current_span_len(&self) -> Option<usize> {
        None
    }

    fn channels(&self) -> rodio::ChannelCount {
        NonZero::new(2).expect("two channels")
    }

    fn sample_rate(&self) -> rodio::SampleRate {
        NonZero::new(self.player.rate as u32).unwrap_or(NonZero::new(48000).expect("non-zero rate"))
    }

    fn total_duration(&self) -> Option<Duration> {
        None
    }
}

pub(super) struct WiredRuntime {
    voice: Option<Arc<GraphControl>>,
    graph: Option<Arc<CompiledGraph>>,
    loaded: Option<Arc<CompiledGraph>>,
    pub parameters: HashMap<String, f32>,
    pub sound_event: GameBindableInput,
    named: HashMap<String, GameBindableInput>,
}

impl Default for WiredRuntime {
    fn default() -> Self {
        Self { voice: None, graph: None, loaded: None, parameters: HashMap::new(), sound_event: GameBindableInput::new("SoundEvent"), named: HashMap::new() }
    }
}

impl WiredRuntime {
    pub(super) fn kill(&mut self) {
        if let Some(voice) = self.voice.take() {
            voice.kill();
        }
    }

    pub(super) fn has_voice(&self) -> bool {
        self.voice.is_some()
    }

    pub(super) fn disconnect_all(&self) {
        self.sound_event.disconnect_all();
        for signal in self.named.values() {
            signal.disconnect_all();
        }
    }

    pub(super) fn event_signal(&mut self, name: &str) -> GameBindableInput {
        self.named.entry(name.to_string()).or_insert_with(|| GameBindableInput::new("SoundEvent")).clone()
    }

    pub(super) fn parameter(&self, name: &str) -> Option<f32> {
        self.parameters.get(name).copied().or_else(|| {
            let graph = self.graph.as_ref().or(self.loaded.as_ref())?;
            graph.parameters.iter().find(|(parameter, _)| parameter == name).map(|(_, default)| *default)
        })
    }
}

fn load_samples(graph: &CompiledGraph, root: &Path) -> Option<HashMap<String, Arc<Pcm>>> {
    let mut samples = HashMap::new();
    let mut loading = false;
    for relative in &graph.samples {
        let path = root.join(relative);
        match request_pcm(&path) {
            Some(pcm) => {
                samples.insert(relative.clone(), pcm);
            }
            None if audio_failure(&path).is_none() => loading = true,
            None => {}
        }
    }
    (!loading).then_some(samples)
}

pub fn graph_path(instance: &Instance, root: &Path) -> Option<PathBuf> {
    instance.with_state(|state: &WiredSoundState| state.graph.clone()).filter(|graph| !graph.is_empty()).map(|graph| root.join(graph))
}

pub(super) fn step_wired(source: &Instance, root: Option<&Path>, listener: CFrame, delta: f32, engine: Option<&Engine>, gain: f32, pass: Option<&mut occlusion::Pass>) {
    let Some(state) = source.with_state(|state: &WiredSoundState| state.clone()) else {
        return;
    };
    let graph = root.filter(|_| !state.graph.is_empty()).and_then(|root| request_graph(&root.join(&state.graph)));
    let sounding = state.playing || with_runtime(source, |runtime| runtime.wired.has_voice());
    let samples = match (&graph, root) {
        (Some(graph), Some(root)) if sounding => load_samples(graph, root),
        _ => None,
    };
    let (effects, _) = child_chain(source);
    let emitter = occlusion::emitter(source);
    let spatial = spatial_gains_of(emitter.as_ref(), listener, state.roll_off_min, state.roll_off_max);
    let occluded = occlusion_targets(source, pass, state.playing, &[("wired", emitter.as_ref())])[0];
    let mut fire: Vec<(GameBindableInput, Vec<Variant>)> = Vec::new();
    let mut ended = false;
    let clock = with_runtime(source, |runtime| {
        if runtime.seek.take().is_some() {
            runtime.wired.kill();
            runtime.clock = 0.0;
            for tick in runtime.ticks.iter_mut() {
                tick.last = 0;
            }
        }
        if occluded.is_none() {
            runtime.occlusion.reset();
        }
        let wired = &mut runtime.wired;
        wired.loaded = graph.clone();
        if let Some(voice) = wired.voice.clone() {
            for (slot, value) in voice.take_events() {
                let Some(name) = wired.graph.as_ref().and_then(|graph| graph.events.get(slot)).cloned() else {
                    continue;
                };
                fire.push((wired.sound_event.clone(), vec![Variant::String(name.clone()), Variant::Number(value as f64)]));
                if let Some(named) = wired.named.get(&name) {
                    fire.push((named.clone(), vec![Variant::Number(value as f64)]));
                }
            }
            if voice.finished.load(Ordering::Acquire) {
                ended = true;
            }
        }
        let replaced = match (&wired.graph, &graph) {
            (Some(current), Some(latest)) => !Arc::ptr_eq(current, latest),
            (Some(_), None) => true,
            _ => false,
        };
        if replaced || ended {
            wired.kill();
            if replaced {
                wired.graph = None;
            }
        }
        let parameters = |graph: &CompiledGraph, wired: &WiredRuntime| -> Vec<f32> {
            graph.parameters.iter().map(|(name, _)| wired.parameters.get(name).copied().unwrap_or(f32::NAN)).collect()
        };
        let params = |graph: &CompiledGraph, wired: &WiredRuntime| GraphParams {
            gains: [spatial[0] * state.volume * gain, spatial[1] * state.volume * gain],
            paused: !state.playing,
            effects: effects.clone(),
            parameters: parameters(graph, wired),
            occlusion: occluded,
        };
        if let (Some(voice), Some(current)) = (wired.voice.clone(), wired.graph.clone()) {
            voice.set(params(&current, wired));
        } else if state.playing
            && !ended
            && let (Some(engine), Some(graph), Some(samples)) = (engine, &graph, &samples)
        {
            let initial = params(graph, wired);
            let player = GraphPlayer::new(graph.clone(), engine.sample_rate as f32, samples);
            let control = Arc::new(GraphControl::new(initial.clone(), false));
            engine.mixer.add(GraphVoice::new(player, control.clone(), initial));
            wired.voice = Some(control);
            wired.graph = Some(graph.clone());
            runtime.clock = 0.0;
        }
        if let Some(voice) = &runtime.wired.voice {
            runtime.clock = voice.position();
        } else if state.playing && !ended {
            runtime.clock += delta as f64;
        }
        if state.playing {
            for tick in runtime.ticks.iter_mut() {
                let index = (runtime.clock / tick.interval as f64).floor() as i64;
                if index > tick.last {
                    tick.last = index;
                    fire.push((tick.signal.clone(), Vec::new()));
                }
            }
        }
        if ended {
            fire.push((runtime.signals.ended.clone(), Vec::new()));
            runtime.clock = 0.0;
        }
        runtime.clock
    });
    source.with_state_mut(|state: &mut WiredSoundState| state.time_position = clock as f32);
    if ended {
        source.update_state(|state: &mut WiredSoundState| {
            state.playing = false;
            state.time_position = 0.0;
        });
    }
    for (signal, args) in fire {
        signal.fire(args);
    }
}

pub fn set_parameter(instance: &Instance, name: &str, value: f32) {
    with_runtime(instance, |runtime| {
        runtime.wired.parameters.insert(name.to_string(), value);
    });
}

pub fn get_parameter(instance: &Instance, name: &str) -> Option<f32> {
    with_runtime(instance, |runtime| runtime.wired.parameter(name))
}

pub fn event_signal(instance: &Instance, name: &str) -> GameBindableInput {
    with_runtime(instance, |runtime| runtime.wired.event_signal(name))
}

pub struct PreviewEvent {
    pub name: String,
    pub value: f32,
    pub time: f64,
}

pub struct Preview {
    control: Option<Arc<GraphControl>>,
    graph: Option<Arc<CompiledGraph>>,
    pending: Option<(Arc<CompiledGraph>, PathBuf)>,
    pub log: VecDeque<PreviewEvent>,
    pub parameters: HashMap<String, f32>,
    pub volume: f32,
}

impl Preview {
    pub fn new() -> Self {
        Self { control: None, graph: None, pending: None, log: VecDeque::new(), parameters: HashMap::new(), volume: 0.8 }
    }

    pub fn start(&mut self, graph: &SoundGraph, root: &Path) -> Result<Vec<String>, String> {
        self.stop();
        let compiled = Arc::new(compile(graph)?);
        let warnings = compiled.warnings.clone();
        super::start_engine();
        self.log.clear();
        self.pending = Some((compiled, root.to_path_buf()));
        self.poll();
        Ok(warnings)
    }

    pub fn stop(&mut self) {
        self.pending = None;
        if let Some(control) = self.control.take() {
            control.kill();
        }
    }

    pub fn is_active(&self) -> bool {
        self.control.is_some() || self.pending.is_some()
    }

    pub fn is_waiting(&self) -> bool {
        self.pending.is_some()
    }

    pub fn time(&self) -> f64 {
        self.control.as_ref().map(|control| control.position()).unwrap_or(0.0)
    }

    pub fn graph(&self) -> Option<&Arc<CompiledGraph>> {
        self.graph.as_ref().or(self.pending.as_ref().map(|(graph, _)| graph))
    }

    pub fn scope(&self) -> Vec<f32> {
        self.control
            .as_ref()
            .and_then(|control| control.scope.as_ref())
            .map(|scope| scope.lock().iter().copied().collect())
            .unwrap_or_default()
    }

    fn params(&self, graph: &CompiledGraph) -> GraphParams {
        GraphParams {
            gains: [self.volume; 2],
            paused: false,
            effects: Vec::new(),
            parameters: graph.parameters.iter().map(|(name, _)| self.parameters.get(name).copied().unwrap_or(f32::NAN)).collect(),
            occlusion: None,
        }
    }

    pub fn poll(&mut self) -> bool {
        if let Some((graph, root)) = &self.pending {
            let Some(engine) = ENGINE.get() else {
                return true;
            };
            let Some(samples) = load_samples(graph, root) else {
                return true;
            };
            let graph = graph.clone();
            let params = self.params(&graph);
            let player = GraphPlayer::new(graph.clone(), engine.sample_rate as f32, &samples);
            let control = Arc::new(GraphControl::new(params.clone(), true));
            engine.device.add(GraphVoice::new(player, control.clone(), params));
            self.control = Some(control);
            self.graph = Some(graph);
            self.pending = None;
        }
        let (Some(control), Some(graph)) = (self.control.clone(), self.graph.clone()) else {
            return false;
        };
        let time = control.position();
        for (slot, value) in control.take_events() {
            if let Some(name) = graph.events.get(slot) {
                self.log.push_back(PreviewEvent { name: name.clone(), value, time });
                while self.log.len() > PREVIEW_LOG {
                    self.log.pop_front();
                }
            }
        }
        if control.finished.load(Ordering::Acquire) {
            self.stop();
            return false;
        }
        control.set(self.params(&graph));
        true
    }
}

impl Default for Preview {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for Preview {
    fn drop(&mut self) {
        self.stop();
    }
}
