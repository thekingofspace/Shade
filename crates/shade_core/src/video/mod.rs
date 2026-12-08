pub mod av1;
pub mod media;
pub mod worker;

#[cfg(test)]
mod tests;

use std::collections::HashSet;
use std::path::Path;
use std::sync::LazyLock;
use std::time::{Duration, Instant};

use parking_lot::Mutex;

use crate::datatypes::Vector2;
use crate::instance::gui::GuiObjectState;
use crate::instance::{BasePart, ClassHandle, Instance, WeakInstance};
use crate::signal::GameBindableInput;
pub use worker::Frame;
use worker::{Event, Info, Options, Session};

const IDLE_KEEP: f32 = 2.0;
const FAILED_RETRY: Duration = Duration::from_secs(30);
const SHOW_EARLY: f64 = 0.004;
const RESYNC: f64 = 0.3;
const DRIFT_PULL: f64 = 0.05;
const AUDIO_HOLD: f64 = 0.25;
const END_GRACE: f64 = 0.25;
const ROLL_OFF: (f32, f32) = (10.0, 100.0);

#[derive(Clone)]
pub struct VideoSignals {
    pub played: GameBindableInput,
    pub paused: GameBindableInput,
    pub resumed: GameBindableInput,
    pub stopped: GameBindableInput,
    pub ended: GameBindableInput,
    pub did_loop: GameBindableInput,
    pub loaded: GameBindableInput,
}

impl Default for VideoSignals {
    fn default() -> Self {
        Self {
            played: GameBindableInput::new("Played"),
            paused: GameBindableInput::new("Paused"),
            resumed: GameBindableInput::new("Resumed"),
            stopped: GameBindableInput::new("Stopped"),
            ended: GameBindableInput::new("Ended"),
            did_loop: GameBindableInput::new("DidLoop"),
            loaded: GameBindableInput::new("Loaded"),
        }
    }
}

impl VideoSignals {
    pub fn by_name(&self, name: &str) -> Option<GameBindableInput> {
        Some(match name {
            "Played" => self.played.clone(),
            "Paused" => self.paused.clone(),
            "Resumed" => self.resumed.clone(),
            "Stopped" => self.stopped.clone(),
            "Ended" => self.ended.clone(),
            "DidLoop" => self.did_loop.clone(),
            "Loaded" => self.loaded.clone(),
            _ => return None,
        })
    }

    fn disconnect_all(&self) {
        for signal in [&self.played, &self.paused, &self.resumed, &self.stopped, &self.ended, &self.did_loop, &self.loaded] {
            signal.disconnect_all();
        }
    }
}

struct VideoRuntime {
    signals: VideoSignals,
    session: Option<Session>,
    source: String,
    info: Option<Info>,
    failed: Option<(String, Instant)>,
    clock: f64,
    base: f64,
    serial: u64,
    seek: Option<f64>,
    running: bool,
    started: bool,
    next: Option<Frame>,
    shown: Option<u64>,
    idle: f32,
    ended: Option<u64>,
    speed: f32,
    audio_mark: Option<(f64, Instant)>,
}

impl Default for VideoRuntime {
    fn default() -> Self {
        Self {
            signals: VideoSignals::default(),
            session: None,
            source: String::new(),
            info: None,
            failed: None,
            clock: 0.0,
            base: 0.0,
            serial: 0,
            seek: None,
            running: false,
            started: false,
            next: None,
            shown: None,
            idle: 0.0,
            ended: None,
            speed: 1.0,
            audio_mark: None,
        }
    }
}

impl VideoRuntime {
    fn close(&mut self) {
        self.session = None;
        self.next = None;
        self.audio_mark = None;
    }


    fn position(&self) -> f64 {
        (self.clock - self.base).max(0.0)
    }

    fn jump(&mut self, time: f64) {
        self.serial += 1;
        self.clock = time.max(0.0);
        self.base = 0.0;
        self.started = false;
        self.next = None;
        self.ended = None;
        self.idle = 0.0;
        self.audio_mark = None;
        if let Some(session) = &self.session {
            session.seek(self.clock, self.serial);
        }
    }
}

pub(crate) fn audio_estimate(mark: &mut Option<(f64, Instant)>, raw: Option<f64>, speed: f32) -> Option<f64> {
    let raw = raw?;
    let now = Instant::now();
    match *mark {
        Some((last, at)) if last == raw => Some(last + now.duration_since(at).as_secs_f64().min(AUDIO_HOLD) * speed as f64),
        _ => {
            *mark = Some((raw, now));
            Some(raw)
        }
    }
}

static ACTIVE: LazyLock<Mutex<Vec<WeakInstance>>> = LazyLock::new(|| Mutex::new(Vec::new()));
static DRAWN: LazyLock<Mutex<HashSet<usize>>> = LazyLock::new(|| Mutex::new(HashSet::new()));

pub fn is_video(instance: &Instance) -> bool {
    instance.is_a("VideoFrame")
}

pub fn mark_drawn(instance: &Instance) {
    DRAWN.lock().insert(instance.ptr_id());
}

pub fn take_drawn() -> HashSet<usize> {
    std::mem::take(&mut *DRAWN.lock())
}

pub fn signal(instance: &Instance, name: &str) -> Option<GameBindableInput> {
    if !is_video(instance) {
        return None;
    }
    instance.with_extra(|runtime: &mut VideoRuntime| runtime.signals.by_name(name))
}

fn set_playing(instance: &Instance, playing: bool) {
    instance.update_state(|state: &mut GuiObjectState| state.video_playing = playing);
}

fn rewind(instance: &Instance) {
    instance.with_state_mut(|state: &mut GuiObjectState| state.video_time = 0.0);
}

pub fn play(instance: &Instance) {
    set_playing(instance, true);
    rewind(instance);
    let signal = instance.with_extra(|runtime: &mut VideoRuntime| {
        runtime.seek = Some(0.0);
        runtime.signals.played.clone()
    });
    signal.fire(Vec::new());
}

pub fn pause(instance: &Instance) {
    set_playing(instance, false);
    let signal = instance.with_extra(|runtime: &mut VideoRuntime| runtime.signals.paused.clone());
    signal.fire(Vec::new());
}

pub fn resume(instance: &Instance) {
    set_playing(instance, true);
    let signal = instance.with_extra(|runtime: &mut VideoRuntime| runtime.signals.resumed.clone());
    signal.fire(Vec::new());
}

pub fn stop(instance: &Instance) {
    set_playing(instance, false);
    rewind(instance);
    let signal = instance.with_extra(|runtime: &mut VideoRuntime| {
        runtime.seek = Some(0.0);
        runtime.signals.stopped.clone()
    });
    signal.fire(Vec::new());
}

pub fn seek(instance: &Instance, time: f32) {
    if is_video(instance) {
        instance.with_extra(|runtime: &mut VideoRuntime| runtime.seek = Some(time.max(0.0) as f64));
    }
}

pub fn failure(instance: &Instance) -> Option<String> {
    instance.existing_extra(|runtime: &mut VideoRuntime| runtime.failed.as_ref().map(|(message, _)| message.clone())).flatten()
}

pub fn has_session(instance: &Instance) -> bool {
    instance.existing_extra(|runtime: &mut VideoRuntime| runtime.session.is_some()).unwrap_or(false)
}

pub fn release(instance: &Instance) {
    if let Some(runtime) = instance.take_extra::<VideoRuntime>() {
        runtime.signals.disconnect_all();
        drop(runtime);
    }
}

pub fn close_unvisited(visited: &HashSet<usize>) {
    let stale: Vec<Instance> = {
        let mut active = ACTIVE.lock();
        active.retain(|weak| weak.upgrade().is_some_and(|instance| has_session(&instance)));
        crate::memory::shrink_vec(&mut active);
        active.iter().filter_map(WeakInstance::upgrade).filter(|instance| !visited.contains(&instance.ptr_id())).collect()
    };
    for instance in stale {
        instance.existing_extra(VideoRuntime::close);
    }
}

pub fn session_count() -> usize {
    ACTIVE.lock().iter().filter(|weak| weak.upgrade().is_some_and(|instance| has_session(&instance))).count()
}

pub fn emitter(instance: &Instance) -> Option<BasePart> {
    let layer = instance.ancestors().into_iter().find(crate::instance::gui::is_layer)?;
    if !matches!(layer.class_name(), "SurfaceGui" | "BillboardGui") {
        return None;
    }
    let adornee = layer.with_state(|state: &crate::instance::gui::LayerState| state.adornee.upgrade()).flatten();
    adornee
        .and_then(|adornee| BasePart::cast(&adornee).or_else(|| crate::sound::occlusion::emitter(&adornee)))
        .or_else(|| crate::sound::occlusion::emitter(&layer))
}

pub struct StepContext<'a> {
    pub delta: f32,
    pub simulating: bool,
    pub root: Option<&'a Path>,
    pub drawn: bool,
    pub has_texture: bool,
    pub gain: f32,
}

#[derive(Default)]
pub struct StepResult {
    pub frame: Option<Frame>,
    pub clear: bool,
    pub failure: Option<String>,
}

struct Settings {
    video: String,
    playing: bool,
    looped: bool,
    volume: f32,
    speed: f32,
    length: f32,
    resolution: Vector2,
    loaded: bool,
}

#[derive(Default)]
struct Updates {
    info: Option<(bool, f32, Vector2)>,
    stopped: bool,
    position: Option<f32>,
    fire: Vec<GameBindableInput>,
    session: bool,
}

pub fn step(instance: &Instance, context: &StepContext) -> StepResult {
    let Some(settings) = instance.with_state(|state: &GuiObjectState| Settings {
        video: state.video.trim().to_string(),
        playing: state.video_playing,
        looped: state.video_looped,
        volume: state.video_volume,
        speed: state.video_speed.clamp(0.1, 4.0),
        length: state.video_length,
        resolution: state.video_resolution,
        loaded: state.is_loaded,
    }) else {
        return StepResult::default();
    };
    let emitter = if context.simulating { emitter(instance) } else { None };
    let mut updates = Updates::default();
    let result = instance.with_extra(|runtime: &mut VideoRuntime| advance(runtime, &settings, context, emitter.as_ref(), &mut updates));
    if let Some((loaded, length, resolution)) = updates.info
        && (loaded != settings.loaded || length != settings.length || resolution != settings.resolution)
    {
        instance.update_state(|state: &mut GuiObjectState| {
            state.is_loaded = loaded;
            state.video_length = length;
            state.video_resolution = resolution;
        });
    }
    if updates.stopped {
        set_playing(instance, false);
    }
    if let Some(position) = updates.position {
        instance.with_state_mut(|state: &mut GuiObjectState| state.video_time = position);
    }
    if updates.session {
        let mut active = ACTIVE.lock();
        if !active.iter().any(|weak| weak.upgrade().as_ref() == Some(instance)) {
            active.push(instance.downgrade());
        }
    }
    for signal in updates.fire {
        signal.fire(Vec::new());
    }
    result
}

fn advance(runtime: &mut VideoRuntime, settings: &Settings, context: &StepContext, emitter: Option<&BasePart>, updates: &mut Updates) -> StepResult {
    let mut result = StepResult::default();
    if runtime.source != settings.video {
        let first = runtime.source.is_empty() && runtime.info.is_none();
        runtime.close();
        runtime.source = settings.video.clone();
        runtime.info = None;
        runtime.failed = None;
        runtime.shown = None;
        if !first {
            runtime.jump(0.0);
            updates.position = Some(0.0);
        }
        updates.info = Some((false, 0.0, Vector2::ZERO));
        result.clear = true;
    }
    if runtime.failed.as_ref().is_some_and(|(_, at)| at.elapsed() > FAILED_RETRY) {
        runtime.failed = None;
    }
    if let Some(time) = runtime.seek.take() {
        let time = match runtime.info {
            Some(info) if info.length > 0.0 => time.min(info.length),
            _ => time,
        };
        runtime.jump(time);
    }
    let running = context.simulating && settings.playing && !settings.video.is_empty();
    if running && !runtime.running
        && let Some(info) = runtime.info
        && info.length > 0.0
        && runtime.position() >= info.length - 1.0e-3
    {
        runtime.jump(0.0);
    }
    runtime.running = running;
    if (settings.speed - runtime.speed).abs() > 1.0e-4 {
        runtime.speed = settings.speed;
        if let Some(session) = &runtime.session {
            runtime.serial += 1;
            runtime.clock = runtime.position();
            runtime.base = 0.0;
            runtime.started = false;
            runtime.next = None;
            runtime.ended = None;
            session.set_speed(settings.speed, runtime.clock, runtime.serial);
        }
    }
    let stale = runtime.shown != Some(runtime.serial);
    let needs_frame = context.drawn && (!context.has_texture || stale);
    let available = !settings.video.is_empty() && context.root.is_some() && runtime.failed.is_none();
    let keep = runtime.session.is_some() && (context.drawn || running) && runtime.idle < IDLE_KEEP;
    if !(available && (running || needs_frame || keep)) {
        runtime.close();
        runtime.idle = 0.0;
        return result;
    }
    if runtime.session.is_none() {
        let Some(root) = context.root else {
            return result;
        };
        runtime.clock = runtime.position();
        runtime.base = 0.0;
        runtime.serial += 1;
        runtime.started = false;
        runtime.ended = None;
        runtime.next = None;
        runtime.idle = 0.0;
        runtime.session = Some(Session::start(
            root.join(&settings.video),
            Options {
                start: runtime.clock,
                serial: runtime.serial,
                audio: context.simulating,
                speed: settings.speed,
                looped: settings.looped,
                display: context.drawn,
                paused: !running,
                volume: settings.volume * context.gain,
                threads: worker::decoder_threads(running),
            },
        ));
    }
    updates.session = true;
    let Some(session) = runtime.session.as_ref() else {
        return result;
    };
    for event in session.events() {
        match event {
            Event::Info(info) => {
                if runtime.info.is_none() {
                    updates.fire.push(runtime.signals.loaded.clone());
                }
                runtime.info = Some(info);
                updates.info = Some((true, info.length as f32, Vector2::new(info.width as f32, info.height as f32)));
            }
            Event::Ended { serial } => {
                if serial == runtime.serial {
                    runtime.ended = Some(serial);
                }
            }
            Event::Failed(message) => {
                result.failure = Some(format!("Could not play video {}: {message}", settings.video));
                runtime.failed = Some((message, Instant::now()));
            }
        }
    }
    if runtime.failed.is_some() {
        runtime.close();
        if runtime.info.is_none() {
            updates.info = Some((false, 0.0, Vector2::ZERO));
        }
        return result;
    }
    let Some(session) = runtime.session.as_ref() else {
        return result;
    };
    session.set_display(context.drawn);
    session.set_looped(settings.looped);
    session.set_paused(!running);
    session.set_volume(settings.volume * context.gain);
    if let Some(stream) = session.audio() {
        stream.set_emitter(emitter.map(|part| part.instance()));
        stream.set_range(ROLL_OFF.0, ROLL_OFF.1);
    }
    if !context.drawn {
        runtime.started = true;
    }
    if running && runtime.started {
        runtime.clock += (context.delta * settings.speed) as f64;
        let raw = if crate::clock::is_manual() { None } else { session.audio_clock(runtime.serial) };
        if let Some(audio) = audio_estimate(&mut runtime.audio_mark, raw, settings.speed) {
            let drift = audio - runtime.clock;
            if drift.abs() > RESYNC {
                runtime.clock = audio;
            } else {
                runtime.clock += drift * DRIFT_PULL;
            }
        }
    } else {
        runtime.audio_mark = None;
    }
    if running
        && let Some(info) = runtime.info
        && info.length > 0.0
        && runtime.clock - runtime.base >= info.length
    {
        if settings.looped {
            runtime.base += info.length;
            updates.fire.push(runtime.signals.did_loop.clone());
            if runtime.ended == Some(runtime.serial) {
                runtime.jump(runtime.clock - runtime.base);
            }
        } else if runtime.ended == Some(runtime.serial) || runtime.clock - runtime.base >= info.length + END_GRACE {
            runtime.clock = runtime.base + info.length;
            runtime.running = false;
            updates.stopped = true;
            updates.fire.push(runtime.signals.ended.clone());
        }
    }
    let Some(session) = runtime.session.as_ref() else {
        return result;
    };
    session.set_clock(runtime.clock);
    let mut latest = None;
    loop {
        if runtime.next.is_none() {
            runtime.next = session.try_frame();
        }
        let Some(frame) = runtime.next.as_ref() else {
            break;
        };
        if frame.serial != runtime.serial {
            runtime.next = None;
            continue;
        }
        if frame.time <= runtime.clock + SHOW_EARLY || !runtime.started {
            latest = runtime.next.take();
            runtime.started = true;
            continue;
        }
        break;
    }
    if latest.is_some() {
        runtime.shown = Some(runtime.serial);
    }
    let settled = !running && runtime.shown == Some(runtime.serial);
    runtime.idle = if settled || (!running && !context.drawn) { runtime.idle + context.delta } else { 0.0 };
    updates.position = Some(match runtime.info {
        Some(info) if info.length > 0.0 => runtime.position().min(info.length) as f32,
        _ => runtime.position() as f32,
    });
    result.frame = latest;
    result
}
