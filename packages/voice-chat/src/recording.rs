use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use opus_pure::{OggOpusReader, OggOpusWriter, OpusHead, OpusTags};
use parking_lot::{Mutex, RwLock};
use shade_core::GameBindableInput;

use crate::codec::{FRAME_SECONDS, RATE, default_pre_skip, packet_samples, silence_packet};
use crate::protocol::seq_distance;

pub const DEFAULT_MAX_DURATION: f64 = 60.0;
pub const LIMIT_MAX_DURATION: f64 = 600.0;
pub const MAX_ID: usize = 100;
const MAX_GAP: u16 = 30_000;
const TAG_ID: &str = "SHADE_ID";
const TAG_SPEAKER: &str = "SHADE_SPEAKER";
const TAG_CREATED: &str = "SHADE_CREATED";
const VENDOR: &str = "Shade voice chat";

pub fn unix_now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|time| time.as_secs()).unwrap_or(0)
}

pub fn new_id() -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map(|time| time.as_nanos()).unwrap_or(0);
    let count = COUNTER.fetch_add(1, Ordering::Relaxed);
    let mixed = (nanos as u64) ^ (std::process::id() as u64).rotate_left(32) ^ count.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    format!("{:016x}{:08x}", mixed, count as u32)
}

pub fn check_id(id: &str) -> Result<(), String> {
    if id.is_empty() || id.len() > MAX_ID {
        return Err(format!("a recording Id has 1 to {MAX_ID} bytes"));
    }
    if id.chars().any(char::is_control) {
        return Err(String::from("a recording Id can't contain control characters"));
    }
    Ok(())
}

#[derive(Debug)]
pub struct Recording {
    id: RwLock<String>,
    pub speaker: u64,
    pub created: u64,
    pub packets: Vec<Vec<u8>>,
    pub samples: u64,
    pub pre_skip: u16,
}

impl Recording {
    pub fn new(id: String, speaker: u64, packets: Vec<Vec<u8>>) -> Self {
        let pre_skip = default_pre_skip();
        let samples = packets.iter().map(|packet| packet_samples(packet) as u64).sum::<u64>().saturating_sub(pre_skip as u64);
        Self { id: RwLock::new(id), speaker, created: unix_now(), packets, samples, pre_skip }
    }

    pub fn id(&self) -> String {
        self.id.read().clone()
    }

    pub fn set_id(&self, id: String) {
        *self.id.write() = id;
    }

    pub fn duration(&self) -> f64 {
        self.samples as f64 / RATE as f64
    }

    pub fn encoded_size(&self) -> usize {
        self.packets.iter().map(Vec::len).sum()
    }

    pub fn to_ogg(&self) -> Result<Vec<u8>, String> {
        let mut head = OpusHead::new(1, RATE).map_err(|error| error.to_string())?;
        head.pre_skip = self.pre_skip;
        let mut tags = OpusTags::new();
        tags.vendor = VENDOR.to_string();
        tags.push(TAG_ID, &self.id()).map_err(|error| error.to_string())?;
        tags.push(TAG_SPEAKER, &self.speaker.to_string()).map_err(|error| error.to_string())?;
        tags.push(TAG_CREATED, &self.created.to_string()).map_err(|error| error.to_string())?;
        let mut writer = OggOpusWriter::with_tags(Vec::new(), head, tags).map_err(|error| error.to_string())?;
        for packet in &self.packets {
            writer.write_packet(packet).map_err(|error| error.to_string())?;
        }
        writer.finish().map_err(|error| error.to_string())
    }

    pub fn from_ogg(bytes: &[u8], fallback_id: Option<&str>) -> Result<Self, String> {
        let mut reader = OggOpusReader::new(std::io::Cursor::new(bytes)).map_err(|error| format!("not an Ogg Opus recording: {error}"))?;
        let head = reader.head().clone();
        if head.channel_count > 2 || head.mapping_family != 0 {
            return Err(String::from("only mono and stereo Opus recordings can be loaded"));
        }
        let tags = reader.tags().clone();
        let mut packets = Vec::new();
        let mut last_granule = None;
        for packet in reader.packets() {
            let packet = packet.map_err(|error| format!("damaged recording: {error}"))?;
            if packet.page_granule >= 0 {
                last_granule = Some(packet.page_granule);
            }
            if !packet.data.is_empty() {
                packets.push(packet.data);
            }
        }
        let id = tags.get(TAG_ID).map(str::to_string).or_else(|| fallback_id.map(str::to_string)).unwrap_or_else(new_id);
        let speaker = tags.get(TAG_SPEAKER).and_then(|value| value.parse().ok()).unwrap_or(0);
        let created = tags.get(TAG_CREATED).and_then(|value| value.parse().ok()).unwrap_or_else(unix_now);
        let counted: u64 = packets.iter().map(|packet| packet_samples(packet) as u64).sum::<u64>().saturating_sub(head.pre_skip as u64);
        let samples = match last_granule {
            Some(granule) if granule > head.pre_skip as i64 => ((granule - head.pre_skip as i64) as u64).min(counted),
            _ => counted,
        };
        Ok(Self { id: RwLock::new(id), speaker, created, packets, samples, pre_skip: head.pre_skip })
    }
}

struct RecorderState {
    packets: Vec<Vec<u8>>,
    last_seq: Option<u16>,
    finished: Option<Arc<Recording>>,
}

pub struct Recorder {
    pub speaker: u64,
    id: String,
    max_slots: usize,
    state: Mutex<RecorderState>,
    pub stopped: GameBindableInput,
}

impl Recorder {
    pub fn new(speaker: u64, id: Option<String>, max_duration: f64) -> Arc<Self> {
        let max_duration = if max_duration.is_finite() { max_duration.clamp(FRAME_SECONDS, LIMIT_MAX_DURATION) } else { DEFAULT_MAX_DURATION };
        Arc::new(Self {
            speaker,
            id: id.unwrap_or_else(new_id),
            max_slots: (max_duration / FRAME_SECONDS).round().max(1.0) as usize,
            state: Mutex::new(RecorderState { packets: Vec::new(), last_seq: None, finished: None }),
            stopped: GameBindableInput::new("Stopped"),
        })
    }

    pub fn is_recording(&self) -> bool {
        self.state.lock().finished.is_none()
    }

    pub fn duration(&self) -> f64 {
        let state = self.state.lock();
        match &state.finished {
            Some(recording) => recording.duration(),
            None => state.packets.len() as f64 * FRAME_SECONDS,
        }
    }

    pub fn push(&self, seq: u16, packet: &[u8]) -> Option<Arc<Recording>> {
        if packet.is_empty() {
            return None;
        }
        let mut state = self.state.lock();
        if state.finished.is_some() {
            return None;
        }
        let gap = match state.last_seq {
            Some(previous) => match seq_distance(previous, seq) {
                0 => return None,
                distance if distance > MAX_GAP => 0,
                distance => (distance - 1) as usize,
            },
            None => 0,
        };
        let room = self.max_slots.saturating_sub(state.packets.len());
        let silence = silence_packet();
        for _ in 0..gap.min(room) {
            state.packets.push(silence.to_vec());
        }
        if state.packets.len() < self.max_slots {
            state.packets.push(packet.to_vec());
        }
        state.last_seq = Some(seq);
        if state.packets.len() >= self.max_slots { Some(Self::finish(&mut state, &self.id, self.speaker)) } else { None }
    }

    fn finish(state: &mut RecorderState, id: &str, speaker: u64) -> Arc<Recording> {
        let packets = std::mem::take(&mut state.packets);
        let recording = Arc::new(Recording::new(id.to_string(), speaker, packets));
        state.finished = Some(recording.clone());
        recording
    }

    pub fn stop(&self) -> (Arc<Recording>, bool) {
        let mut state = self.state.lock();
        if let Some(recording) = &state.finished {
            return (recording.clone(), false);
        }
        (Self::finish(&mut state, &self.id, self.speaker), true)
    }

    pub fn finished(&self) -> Option<Arc<Recording>> {
        self.state.lock().finished.clone()
    }
}

pub fn announce_stop(recorder: &Recorder, recording: Arc<Recording>) {
    let signal = recorder.stopped.clone();
    signal.fire_args(shade_core::signal::SignalArgs::Builder(Arc::new(move |lua| {
        Ok(shade_core::mlua::MultiValue::from_vec(vec![crate::lua::recording_value(lua, &recording)?]))
    })));
}
