use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use shade_core::connection::ClientId;
use shade_core::instance::{Instance, WeakInstance};
use shade_core::sound::{self, AudioStream};
use shade_core::{GameBindableInput, Variant};

use crate::client::VoiceClient;
use crate::codec::{Decoder, FRAME, MAX_CONCEALED, RATE, level_from_byte, level_of};
use crate::protocol::{Frame, seq_distance};
use crate::recording::{Recorder, Recording};

pub const PREFILL: usize = FRAME * 3;
pub const MAX_QUEUE: i64 = (RATE / 4) as i64;
pub const SPEAKING_TIMEOUT: Duration = Duration::from_millis(300);
const LEVEL_DECAY: f32 = 0.85;
const LEVEL_HOLD: Duration = Duration::from_millis(60);
const PARAMETER_PERIOD: Duration = Duration::from_millis(33);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParameterSource {
    Level,
    Speaking,
}

impl ParameterSource {
    pub fn parse(name: Option<&str>) -> Result<Self, String> {
        match name.unwrap_or("Level") {
            "Level" => Ok(Self::Level),
            "Speaking" => Ok(Self::Speaking),
            other => Err(format!("BindParameter reads \"Level\" or \"Speaking\", not {other:?}")),
        }
    }
}

pub enum Event {
    Speaking(Arc<Speaker>, bool),
    MutedByServer(Arc<Speaker>, bool),
    Recorded(Arc<Recorder>, Arc<Recording>),
}

pub fn fire(events: Vec<Event>) {
    for event in events {
        match event {
            Event::Speaking(speaker, speaking) => speaker.speaking_changed.fire(vec![Variant::Bool(speaking)]),
            Event::MutedByServer(speaker, muted) => speaker.muted_changed.fire(vec![Variant::Bool(muted)]),
            Event::Recorded(recorder, recording) => crate::recording::announce_stop(&recorder, recording),
        }
    }
}

struct Output {
    instance: WeakInstance,
    stream: AudioStream,
}

struct GraphInput {
    instance: WeakInstance,
    name: String,
    stream: AudioStream,
}

impl GraphInput {
    fn is(&self, instance: &Instance, name: &str) -> bool {
        self.name == name && self.instance.upgrade().as_ref() == Some(instance)
    }

    fn release(&self) {
        if let Some(instance) = self.instance.upgrade()
            && sound::graph_input_stream(&instance, &self.name).as_ref() == Some(&self.stream)
        {
            let _ = sound::bind_graph_input(&instance, &self.name, None);
        }
    }
}

struct ParameterBinding {
    instance: WeakInstance,
    name: String,
    source: ParameterSource,
    last: f32,
}

#[derive(Default)]
struct Pacer {
    start: Option<Instant>,
    pushed: i64,
}

impl Pacer {
    fn admit(&mut self, now: Instant, samples: usize) -> Option<usize> {
        let mut prefill = 0;
        match self.start {
            None => {
                self.start = Some(now);
                self.pushed = 0;
                prefill = PREFILL;
            }
            Some(start) => {
                let consumed = (now.saturating_duration_since(start).as_secs_f64() * RATE as f64) as i64;
                let queued = PREFILL as i64 + self.pushed - consumed;
                if queued < 0 {
                    self.start = Some(now);
                    self.pushed = 0;
                    prefill = PREFILL;
                } else if queued > MAX_QUEUE {
                    return None;
                }
            }
        }
        self.pushed += samples as i64;
        Some(prefill)
    }

    fn reset(&mut self) {
        self.start = None;
        self.pushed = 0;
    }
}

struct SpeakerState {
    decoder: Option<Decoder>,
    last_seq: Option<u16>,
    ended: bool,
    last_frame: Option<Instant>,
    speaking: bool,
    level: f32,
    volume: f32,
    muted: bool,
    muted_by_server: bool,
    outputs: Vec<Output>,
    inputs: Vec<GraphInput>,
    default_stream: Option<AudioStream>,
    default_playback: bool,
    parameters: Vec<ParameterBinding>,
    parameters_at: Option<Instant>,
    recorders: Vec<Arc<Recorder>>,
    pacer: Pacer,
    closed: bool,
}

pub struct Speaker {
    pub id: ClientId,
    pub local: bool,
    channel: Option<Weak<VoiceClient>>,
    state: Mutex<SpeakerState>,
    speaking: AtomicBool,
    level: AtomicU32,
    pub speaking_changed: GameBindableInput,
    pub muted_changed: GameBindableInput,
}

impl Speaker {
    pub fn new(id: ClientId, local: bool, channel: Option<Weak<VoiceClient>>, default_playback: bool) -> Arc<Self> {
        let speaker = Arc::new(Self {
            id,
            local,
            channel,
            state: Mutex::new(SpeakerState {
                decoder: None,
                last_seq: None,
                ended: true,
                last_frame: None,
                speaking: false,
                level: 0.0,
                volume: 1.0,
                muted: false,
                muted_by_server: false,
                outputs: Vec::new(),
                inputs: Vec::new(),
                default_stream: None,
                default_playback: default_playback && !local,
                parameters: Vec::new(),
                parameters_at: None,
                recorders: Vec::new(),
                pacer: Pacer::default(),
                closed: false,
            }),
            speaking: AtomicBool::new(false),
            level: AtomicU32::new(0f32.to_bits()),
            speaking_changed: GameBindableInput::new("SpeakingChanged"),
            muted_changed: GameBindableInput::new("MutedChanged"),
        });
        crate::ticker::track_speaker(&speaker);
        speaker
    }

    pub fn channel(&self) -> Option<Arc<VoiceClient>> {
        self.channel.as_ref().and_then(Weak::upgrade)
    }

    pub fn is_speaking(&self) -> bool {
        self.speaking.load(Ordering::Acquire)
    }

    pub fn level(&self) -> f32 {
        f32::from_bits(self.level.load(Ordering::Acquire))
    }

    pub fn volume(&self) -> f32 {
        self.state.lock().volume
    }

    pub fn set_volume(&self, volume: f32) {
        let volume = if volume.is_finite() { volume.clamp(0.0, 10.0) } else { 1.0 };
        let mut state = self.state.lock();
        state.volume = volume;
    }

    pub fn is_muted(&self) -> bool {
        self.state.lock().muted
    }

    pub fn set_muted(&self, muted: bool) {
        self.state.lock().muted = muted;
    }

    pub fn is_muted_by_server(&self) -> bool {
        self.state.lock().muted_by_server
    }

    pub fn set_default_playback(&self, enabled: bool) {
        let mut state = self.state.lock();
        state.default_playback = enabled && !self.local;
        if !state.default_playback {
            state.default_stream = None;
        }
    }

    pub fn set_muted_by_server(self: &Arc<Self>, muted: bool) -> Option<Event> {
        let mut state = self.state.lock();
        if state.muted_by_server == muted {
            return None;
        }
        state.muted_by_server = muted;
        Some(Event::MutedByServer(self.clone(), muted))
    }

    fn publish(&self, state: &SpeakerState) {
        self.speaking.store(state.speaking, Ordering::Release);
        self.level.store(state.level.to_bits(), Ordering::Release);
    }

    fn wants_audio(state: &SpeakerState) -> bool {
        !state.closed && !state.muted && (!state.outputs.is_empty() || !state.inputs.is_empty() || state.default_playback)
    }

    fn push(state: &mut SpeakerState, samples: &[f32], now: Instant) {
        if samples.is_empty() || !Self::wants_audio(state) {
            return;
        }
        let Some(prefill) = state.pacer.admit(now, samples.len()) else {
            return;
        };
        let volume = state.volume;
        let scaled: Vec<f32> = if (volume - 1.0).abs() < f32::EPSILON { samples.to_vec() } else { samples.iter().map(|sample| sample * volume).collect() };
        let silence = vec![0.0f32; prefill];
        if state.outputs.is_empty() && state.inputs.is_empty() {
            let stream = state.default_stream.get_or_insert_with(|| AudioStream::new(RATE));
            if prefill > 0 {
                stream.push(&silence, 1);
            }
            stream.push(&scaled, 1);
            return;
        }
        state.default_stream = None;
        for stream in state.outputs.iter().map(|output| &output.stream).chain(state.inputs.iter().map(|input| &input.stream)) {
            if prefill > 0 {
                stream.push(&silence, 1);
            }
            stream.push(&scaled, 1);
        }
    }

    fn record(self: &Arc<Self>, state: &mut SpeakerState, seq: u16, packet: &[u8], events: &mut Vec<Event>) {
        if state.recorders.is_empty() {
            return;
        }
        state.recorders.retain(|recorder| {
            if let Some(recording) = recorder.push(seq, packet) {
                events.push(Event::Recorded(recorder.clone(), recording));
                return false;
            }
            recorder.is_recording()
        });
    }

    fn start_speaking(self: &Arc<Self>, state: &mut SpeakerState, events: &mut Vec<Event>) {
        if !state.speaking {
            state.speaking = true;
            events.push(Event::Speaking(self.clone(), true));
        }
    }

    fn stop_speaking(self: &Arc<Self>, state: &mut SpeakerState, events: &mut Vec<Event>) {
        state.pacer.reset();
        if state.speaking {
            state.speaking = false;
            events.push(Event::Speaking(self.clone(), false));
        }
    }

    pub fn receive(self: &Arc<Self>, frame: &Frame, now: Instant) -> Vec<Event> {
        let mut events = Vec::new();
        let mut state = self.state.lock();
        if state.closed {
            return events;
        }
        let previous = state.last_seq;
        let after_end = state.ended;
        state.last_seq = Some(frame.seq);
        state.ended = frame.is_end();
        state.last_frame = Some(now);
        if frame.is_end() {
            self.stop_speaking(&mut state, &mut events);
            self.publish(&state);
            return events;
        }
        if frame.packet.is_empty() {
            return events;
        }
        self.record(&mut state, frame.seq, &frame.packet, &mut events);
        self.start_speaking(&mut state, &mut events);
        if Self::wants_audio(&state) {
            if state.decoder.is_none() {
                state.decoder = Decoder::new().ok();
            }
            let distance = previous.map(|previous| seq_distance(previous, frame.seq)).unwrap_or(1);
            let mut decoded = Vec::new();
            if let Some(decoder) = state.decoder.as_mut() {
                if after_end || distance == 0 || distance as usize > MAX_CONCEALED + 1 {
                    decoder.reset();
                } else if distance == 2 {
                    decoded.extend(decoder.recover(&frame.packet));
                } else if distance > 2 {
                    for _ in 1..distance {
                        decoded.extend(decoder.conceal());
                    }
                }
                let current = decoder.decode(&frame.packet);
                state.level = level_of(&current);
                decoded.extend(current);
            }
            Self::push(&mut state, &decoded, now);
        } else {
            state.level = level_from_byte(frame.level);
        }
        self.publish(&state);
        events
    }

    pub fn local_frame(self: &Arc<Self>, seq: u16, pcm: &[f32], packet: Option<&[u8]>, level: f32, now: Instant) -> Vec<Event> {
        let mut events = Vec::new();
        let mut state = self.state.lock();
        if state.closed {
            return events;
        }
        state.level = level;
        match packet {
            Some(packet) => {
                state.last_frame = Some(now);
                state.last_seq = Some(seq);
                self.record(&mut state, seq, packet, &mut events);
                self.start_speaking(&mut state, &mut events);
                Self::push(&mut state, pcm, now);
            }
            None => self.stop_speaking(&mut state, &mut events),
        }
        self.publish(&state);
        events
    }

    pub fn tick(self: &Arc<Self>, now: Instant) -> Vec<Event> {
        let mut events = Vec::new();
        let mut parameters = Vec::new();
        {
            let mut state = self.state.lock();
            if state.closed {
                return events;
            }
            let quiet = state.last_frame.is_none_or(|last| now.saturating_duration_since(last) > LEVEL_HOLD);
            if !self.local && quiet && state.level > 0.0 {
                state.level *= LEVEL_DECAY;
                if state.level < 0.01 {
                    state.level = 0.0;
                }
            }
            if !self.local && state.speaking && state.last_frame.is_some_and(|last| now.saturating_duration_since(last) > SPEAKING_TIMEOUT) {
                self.stop_speaking(&mut state, &mut events);
            }
            state.outputs.retain(|output| output_alive(output));
            state.inputs.retain(input_alive);
            state.parameters.retain(|binding| binding.instance.upgrade().is_some_and(|instance| !instance.is_destroyed()));
            let due = state.parameters_at.is_none_or(|at| now.saturating_duration_since(at) >= PARAMETER_PERIOD);
            if due && !state.parameters.is_empty() {
                state.parameters_at = Some(now);
                let level = state.level;
                let speaking = if state.speaking { 1.0 } else { 0.0 };
                for binding in state.parameters.iter_mut() {
                    let value = match binding.source {
                        ParameterSource::Level => level,
                        ParameterSource::Speaking => speaking,
                    };
                    if (value - binding.last).abs() > 1e-4
                        && let Some(instance) = binding.instance.upgrade()
                    {
                        binding.last = value;
                        parameters.push((instance, binding.name.clone(), value));
                    }
                }
            }
            self.publish(&state);
        }
        for (instance, name, value) in parameters {
            sound::wired::set_parameter(&instance, &name, value);
        }
        events
    }

    pub fn bind_sound(&self, instance: &Instance) -> Result<(), String> {
        if !plays_streams(instance) {
            return Err(format!("{} is a {}; BindSound takes a Sound or SoundEmitter (drive a WiredSound's graph with BindParameter)", instance.name(), instance.class_name()));
        }
        let mut state = self.state.lock();
        if state.closed {
            return Err(String::from("this speaker has left the channel"));
        }
        if state.outputs.iter().any(|output| output.instance.upgrade().as_ref() == Some(instance)) {
            return Ok(());
        }
        let stream = AudioStream::new(RATE);
        stream.set_volume(0.0);
        stream.bind(instance);
        state.outputs.push(Output { instance: instance.downgrade(), stream });
        state.default_stream = None;
        Ok(())
    }

    pub fn unbind_sound(&self, instance: &Instance) -> bool {
        let removed = {
            let mut state = self.state.lock();
            let before = state.outputs.len();
            let mut removed = Vec::new();
            state.outputs.retain(|output| {
                let matches = output.instance.upgrade().as_ref() == Some(instance);
                if matches {
                    removed.push(output.stream.clone());
                }
                !matches
            });
            if state.outputs.len() != before { Some(removed) } else { None }
        };
        match removed {
            Some(_) => {
                sound::bind_stream(instance, None);
                true
            }
            None => false,
        }
    }

    pub fn sounds(&self) -> Vec<Instance> {
        self.state.lock().outputs.iter().filter_map(|output| output.instance.upgrade()).collect()
    }

    pub fn bind_graph_input(&self, instance: &Instance, name: &str) -> Result<(), String> {
        if !instance.is_a("WiredSound") {
            return Err(format!("{} is a {}; BindGraphInput takes a WiredSound (play a Sound or SoundEmitter with BindSound)", instance.name(), instance.class_name()));
        }
        let name = name.trim();
        if name.is_empty() {
            return Err(String::from("BindGraphInput needs the Name of a StreamInput node"));
        }
        let mut state = self.state.lock();
        if state.closed {
            return Err(String::from("this speaker has left the channel"));
        }
        if state.inputs.iter().any(|input| input.is(instance, name) && input_alive(input)) {
            return Ok(());
        }
        state.inputs.retain(|input| !input.is(instance, name));
        let stream = AudioStream::new(RATE);
        stream.set_volume(0.0);
        sound::bind_graph_input(instance, name, Some(&stream))?;
        state.inputs.push(GraphInput { instance: instance.downgrade(), name: name.to_string(), stream });
        state.default_stream = None;
        Ok(())
    }

    pub fn unbind_graph_input(&self, instance: &Instance, name: &str) -> bool {
        let name = name.trim();
        let removed: Vec<GraphInput> = {
            let mut state = self.state.lock();
            let (removed, kept) = std::mem::take(&mut state.inputs).into_iter().partition(|input| input.is(instance, name));
            state.inputs = kept;
            removed
        };
        for input in &removed {
            input.release();
        }
        !removed.is_empty()
    }

    pub fn graph_inputs(&self) -> Vec<(Instance, String)> {
        self.state.lock().inputs.iter().filter_map(|input| input.instance.upgrade().map(|instance| (instance, input.name.clone()))).collect()
    }

    pub fn bind_parameter(&self, instance: &Instance, name: &str, source: ParameterSource) -> Result<(), String> {
        if !instance.is_a("WiredSound") {
            return Err(format!("{} is a {}; BindParameter takes a WiredSound", instance.name(), instance.class_name()));
        }
        if name.is_empty() {
            return Err(String::from("BindParameter needs the name of a Parameter node"));
        }
        let mut state = self.state.lock();
        state.parameters.retain(|binding| !(binding.instance.upgrade().as_ref() == Some(instance) && binding.name == name));
        state.parameters.push(ParameterBinding { instance: instance.downgrade(), name: name.to_string(), source, last: f32::NAN });
        Ok(())
    }

    pub fn unbind_parameter(&self, instance: &Instance, name: &str) -> bool {
        let mut state = self.state.lock();
        let before = state.parameters.len();
        state.parameters.retain(|binding| !(binding.instance.upgrade().as_ref() == Some(instance) && binding.name == name));
        state.parameters.len() != before
    }

    pub fn start_recording(&self, id: Option<String>, max_duration: f64) -> Result<Arc<Recorder>, String> {
        let mut state = self.state.lock();
        if state.closed {
            return Err(String::from("this speaker has left the channel"));
        }
        let recorder = Recorder::new(self.id, id, max_duration);
        state.recorders.push(recorder.clone());
        Ok(recorder)
    }

    pub fn close(self: &Arc<Self>) -> Vec<Event> {
        let mut events = Vec::new();
        let (outputs, inputs, recorders) = {
            let mut state = self.state.lock();
            if state.closed {
                return events;
            }
            state.closed = true;
            state.default_stream = None;
            state.parameters.clear();
            if state.speaking {
                state.speaking = false;
                events.push(Event::Speaking(self.clone(), false));
            }
            state.level = 0.0;
            self.publish(&state);
            (std::mem::take(&mut state.outputs), std::mem::take(&mut state.inputs), std::mem::take(&mut state.recorders))
        };
        for output in outputs {
            if let Some(instance) = output.instance.upgrade() {
                sound::bind_stream(&instance, None);
            }
        }
        for input in inputs {
            input.release();
        }
        for recorder in recorders {
            let (recording, stopped) = recorder.stop();
            if stopped {
                events.push(Event::Recorded(recorder, recording));
            }
        }
        events
    }

    pub fn is_closed(&self) -> bool {
        self.state.lock().closed
    }
}

fn output_alive(output: &Output) -> bool {
    let Some(instance) = output.instance.upgrade() else {
        return false;
    };
    if instance.is_destroyed() || output.stream.consumed_frames() > 0 {
        return false;
    }
    sound::bound_stream(&instance).is_some()
}

fn input_alive(input: &GraphInput) -> bool {
    input.instance.upgrade().is_some_and(|instance| !instance.is_destroyed() && sound::graph_input_stream(&instance, &input.name).as_ref() == Some(&input.stream))
}

pub fn plays_streams(instance: &Instance) -> bool {
    instance.is_a("Sound") || instance.is_a("SoundEmitter")
}
