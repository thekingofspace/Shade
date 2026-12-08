use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use shade_core::GameBindableInput;
use shade_core::instance::{Instance, WeakInstance};
use shade_core::sound::{self, AudioStream};

use crate::codec::{Decoder, RATE};
use crate::recording::Recording;

const AHEAD: Duration = Duration::from_millis(200);
const LEAD: Duration = Duration::from_millis(40);

pub enum Target<'a> {
    Flat,
    Sound(&'a Instance),
    Input(&'a Instance, &'a str),
}

enum Bound {
    Sound(WeakInstance),
    Input(WeakInstance, String),
}

impl Bound {
    fn alive(&self, stream: &AudioStream) -> bool {
        match self {
            Bound::Sound(sound) => {
                let bound = sound.upgrade().is_some_and(|instance| !instance.is_destroyed() && sound::bound_stream(&instance).is_some());
                bound && stream.consumed_frames() == 0
            }
            Bound::Input(wired, name) => wired.upgrade().is_some_and(|instance| !instance.is_destroyed() && sound::graph_input_stream(&instance, name).as_ref() == Some(stream)),
        }
    }

    fn release(&self, stream: &AudioStream) {
        match self {
            Bound::Sound(sound) => {
                if let Some(instance) = sound.upgrade()
                    && stream.consumed_frames() == 0
                    && sound::bound_stream(&instance).is_some()
                {
                    sound::bind_stream(&instance, None);
                }
            }
            Bound::Input(wired, name) => {
                if let Some(instance) = wired.upgrade()
                    && sound::graph_input_stream(&instance, name).as_ref() == Some(stream)
                {
                    let _ = sound::bind_graph_input(&instance, name, None);
                }
            }
        }
    }
}

struct PlaybackState {
    decoder: Option<Decoder>,
    index: usize,
    skip: usize,
    pushed: u64,
    started: Option<Instant>,
    stream: Option<AudioStream>,
    target: Option<Bound>,
    volume: f32,
}

pub struct Playback {
    pub recording: Arc<Recording>,
    state: Mutex<PlaybackState>,
    playing: AtomicBool,
    position: AtomicU64,
    pub ended: GameBindableInput,
}

impl Playback {
    pub fn start(recording: Arc<Recording>, target: Target, volume: f32) -> Result<Arc<Self>, String> {
        let volume = if volume.is_finite() { volume.clamp(0.0, 10.0) } else { 1.0 };
        let stream = AudioStream::new(RATE);
        let bound = match target {
            Target::Flat => {
                stream.set_volume(volume);
                None
            }
            Target::Sound(sound) => {
                if !crate::speaker::plays_streams(sound) {
                    return Err(format!("{} is a {}; Play takes a Sound or SoundEmitter (use PlayInto for a WiredSound)", sound.name(), sound.class_name()));
                }
                stream.set_volume(0.0);
                stream.bind(sound);
                if !sound_playing(sound) {
                    sound::play(sound);
                }
                Some(Bound::Sound(sound.downgrade()))
            }
            Target::Input(wired, name) => {
                if !wired.is_a("WiredSound") {
                    return Err(format!("{} is a {}; PlayInto takes a WiredSound", wired.name(), wired.class_name()));
                }
                stream.set_volume(0.0);
                sound::bind_graph_input(wired, name, Some(&stream))?;
                if !sound_playing(wired) {
                    sound::play(wired);
                }
                Some(Bound::Input(wired.downgrade(), name.trim().to_string()))
            }
        };
        let scaled = bound.is_some();
        let playback = Arc::new(Self {
            state: Mutex::new(PlaybackState {
                decoder: Decoder::new().ok(),
                index: 0,
                skip: recording.pre_skip as usize,
                pushed: 0,
                started: None,
                stream: Some(stream),
                target: bound,
                volume: if scaled { volume } else { 1.0 },
            }),
            recording,
            playing: AtomicBool::new(true),
            position: AtomicU64::new(0f64.to_bits()),
            ended: GameBindableInput::new("Ended"),
        });
        crate::ticker::track_playback(&playback);
        playback.tick(Instant::now());
        Ok(playback)
    }

    pub fn is_playing(&self) -> bool {
        self.playing.load(Ordering::Acquire)
    }

    pub fn time_position(&self) -> f64 {
        f64::from_bits(self.position.load(Ordering::Acquire))
    }

    pub fn tick(&self, now: Instant) -> bool {
        if !self.is_playing() {
            return false;
        }
        let total = self.recording.samples;
        let finished = {
            let mut state = self.state.lock();
            if let (Some(target), Some(stream)) = (&state.target, &state.stream)
                && !target.alive(stream)
            {
                drop(state);
                return self.finish(false);
            }
            let started = *state.started.get_or_insert(now);
            let elapsed = now.saturating_duration_since(started).saturating_sub(LEAD);
            let played = ((elapsed.as_secs_f64() * RATE as f64) as u64).min(total);
            self.position.store((played as f64 / RATE as f64).to_bits(), Ordering::Release);
            let wanted = ((elapsed + AHEAD).as_secs_f64() * RATE as f64) as u64;
            while state.pushed < wanted.min(total) && state.index < self.recording.packets.len() {
                let packet = &self.recording.packets[state.index];
                state.index += 1;
                let Some(decoder) = state.decoder.as_mut() else {
                    break;
                };
                let mut samples = decoder.decode(packet);
                let skip = state.skip.min(samples.len());
                state.skip -= skip;
                samples.drain(..skip);
                let room = total.saturating_sub(state.pushed) as usize;
                samples.truncate(room);
                if (state.volume - 1.0).abs() > f32::EPSILON && state.target.is_some() {
                    let volume = state.volume;
                    samples.iter_mut().for_each(|sample| *sample *= volume);
                }
                state.pushed += samples.len() as u64;
                if let Some(stream) = &state.stream {
                    stream.push(&samples, 1);
                }
            }
            played >= total && (state.index >= self.recording.packets.len() || state.decoder.is_none())
        };
        if finished {
            return self.finish(true);
        }
        true
    }

    fn finish(&self, completed: bool) -> bool {
        if !self.playing.swap(false, Ordering::AcqRel) {
            return false;
        }
        let (stream, target) = {
            let mut state = self.state.lock();
            (state.stream.take(), state.target.take())
        };
        if let (Some(stream), Some(target)) = (&stream, &target) {
            target.release(stream);
        }
        drop(stream);
        if completed {
            self.position.store(self.recording.duration().to_bits(), Ordering::Release);
        }
        self.ended.fire(Vec::new());
        false
    }

    pub fn stop(&self) {
        self.finish(false);
    }
}

fn sound_playing(instance: &Instance) -> bool {
    matches!(instance.get_property("Playing"), Ok(shade_core::Variant::Bool(true)))
}
