use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use parking_lot::{Mutex, RwLock};
use shade_core::connection::{Channel, ChannelOptions, ClientId, Connection, ConnectionEvent, Reliability, Side};
use crate::announce::{Announcer, Build};
use shade_core::{GameBindableInput, Variant};

use crate::protocol::{self, Control, Frame, MAX_TRANSFER, control_name, parse_server_frame};
use crate::recording::Recording;
use crate::speaker::{self, Speaker};

const MAX_TRANSFERS: usize = 8;

struct Transfer {
    count: u32,
    parts: Vec<Option<Vec<u8>>>,
    received: usize,
    bytes: usize,
}

pub struct ClientSignals {
    pub speaker_added: Announcer,
    pub speaker_removed: Announcer,
    pub recording_received: Announcer,
    pub muted_changed: GameBindableInput,
    pub disconnected: GameBindableInput,
}

pub struct VoiceClient {
    pub connection: Connection,
    pub name: String,
    voice: Channel,
    control: Channel,
    open: AtomicBool,
    transmit: AtomicBool,
    muted: AtomicBool,
    default_playback: AtomicBool,
    speakers: RwLock<HashMap<ClientId, Arc<Speaker>>>,
    transfers: Mutex<HashMap<u32, Transfer>>,
    observer: Mutex<Option<u64>>,
    pub signals: ClientSignals,
}

impl VoiceClient {
    pub async fn open(connection: Connection, name: String, wait: Duration, transmit: bool, default_playback: bool) -> Result<Arc<Self>, String> {
        protocol::check_name(&name)?;
        if connection.side() != Side::Client {
            return Err(String::from("only a client connection can join a voice channel; the server opens it"));
        }
        let voice = connection.open_client_channel(ChannelOptions::new(name.clone()).reliability(Reliability::Unreliable).wait(wait)).await?;
        let control = match connection.open_client_channel(ChannelOptions::new(control_name(&name)).reliability(Reliability::Reliable).wait(wait)).await {
            Ok(control) => control,
            Err(error) => {
                voice.close("Could not open the voice control channel");
                return Err(error);
            }
        };
        voice.set_lua_delivery(false);
        control.set_lua_delivery(false);
        let client = Arc::new(Self {
            connection: connection.clone(),
            name,
            voice: voice.clone(),
            control: control.clone(),
            open: AtomicBool::new(true),
            transmit: AtomicBool::new(transmit),
            muted: AtomicBool::new(false),
            default_playback: AtomicBool::new(default_playback),
            speakers: RwLock::new(HashMap::new()),
            transfers: Mutex::new(HashMap::new()),
            observer: Mutex::new(None),
            signals: ClientSignals {
                speaker_added: Announcer::new("SpeakerAdded"),
                speaker_removed: Announcer::new("SpeakerRemoved"),
                recording_received: Announcer::new("RecordingReceived"),
                muted_changed: GameBindableInput::new("MutedChanged"),
                disconnected: GameBindableInput::new("Disconnected"),
            },
        });
        let weak = Arc::downgrade(&client);
        voice.on_message(move |message| {
            if let (Some(client), Some(bytes)) = (weak.upgrade(), message.bytes()) {
                client.on_voice(&bytes);
            }
        });
        let weak = Arc::downgrade(&client);
        control.on_message(move |message| {
            if let Some(client) = weak.upgrade() {
                client.on_control(message.payload);
            }
        });
        let weak = Arc::downgrade(&client);
        let voice_id = voice.id();
        let control_id = control.id();
        let observer = connection.observe(move |_, event| {
            let Some(client) = weak.upgrade() else {
                return;
            };
            match event {
                ConnectionEvent::ChannelLeft { channel, reason, .. } if *channel == voice_id || *channel == control_id => client.shutdown(reason),
                ConnectionEvent::Disconnected { reason, .. } => client.shutdown(reason),
                ConnectionEvent::Closed { reason } => client.shutdown(reason),
                _ => {}
            }
        });
        *client.observer.lock() = Some(observer);
        if !voice.is_open() || !control.is_open() || !connection.is_open() {
            client.shutdown("The voice channel closed while it was opening");
            return Err(String::from("the voice channel closed while it was opening"));
        }
        crate::capture::hub().attach(&client);
        crate::ticker::track_client(&client);
        control.send_raw(None, &Control::Hello.encode())?;
        Ok(client)
    }

    pub fn is_open(&self) -> bool {
        self.open.load(Ordering::Acquire)
    }

    pub fn transmit(&self) -> bool {
        self.transmit.load(Ordering::Acquire)
    }

    pub fn set_transmit(&self, transmit: bool) {
        self.transmit.store(transmit, Ordering::Release);
    }

    pub fn is_muted(&self) -> bool {
        self.muted.load(Ordering::Acquire)
    }

    pub fn default_playback(&self) -> bool {
        self.default_playback.load(Ordering::Acquire)
    }

    pub fn set_default_playback(&self, enabled: bool) {
        self.default_playback.store(enabled, Ordering::Release);
        for speaker in self.speakers() {
            speaker.set_default_playback(enabled);
        }
    }

    pub fn client_id(&self) -> Option<ClientId> {
        self.connection.client_id()
    }

    pub fn speakers(&self) -> Vec<Arc<Speaker>> {
        let mut list: Vec<Arc<Speaker>> = self.speakers.read().values().cloned().collect();
        list.sort_by_key(|speaker| speaker.id);
        list
    }

    pub fn speaker(&self, id: ClientId) -> Option<Arc<Speaker>> {
        self.speakers.read().get(&id).cloned()
    }

    pub fn send_frame(&self, payload: &[u8]) -> bool {
        if !self.is_open() || !self.transmit() || self.is_muted() {
            return false;
        }
        self.voice.send_raw(None, payload).is_ok()
    }

    fn ensure_speaker(self: &Arc<Self>, id: ClientId) -> (Arc<Speaker>, bool) {
        if let Some(existing) = self.speakers.read().get(&id) {
            return (existing.clone(), false);
        }
        let mut speakers = self.speakers.write();
        if let Some(existing) = speakers.get(&id) {
            return (existing.clone(), false);
        }
        let speaker = Speaker::new(id, false, Some(Arc::downgrade(self)), self.default_playback());
        speakers.insert(id, speaker.clone());
        (speaker, true)
    }

    fn speaker_args(speaker: &Arc<Speaker>) -> Build {
        let speaker = speaker.clone();
        Arc::new(move |lua| Ok(shade_core::mlua::MultiValue::from_vec(vec![crate::lua::speaker_value(lua, &speaker)?])))
    }

    fn announce_added(&self, speaker: &Arc<Speaker>) {
        self.signals.speaker_added.announce(speaker.id, Self::speaker_args(speaker));
    }

    fn announce_removed(&self, speaker: &Arc<Speaker>) {
        if self.signals.speaker_added.withdraw(speaker.id) {
            return;
        }
        self.signals.speaker_removed.announce(speaker.id, Self::speaker_args(speaker));
    }

    pub fn flush(&self) {
        self.signals.speaker_added.flush();
        self.signals.speaker_removed.flush();
        self.signals.recording_received.flush();
    }

    fn on_voice(self: &Arc<Self>, bytes: &[u8]) {
        if !self.is_open() {
            return;
        }
        let Some(frame) = parse_server_frame(bytes) else {
            return;
        };
        self.deliver(&frame, Instant::now());
    }

    pub fn deliver(self: &Arc<Self>, frame: &Frame, now: Instant) {
        let (speaker, added) = self.ensure_speaker(frame.speaker);
        if added {
            self.announce_added(&speaker);
        }
        speaker::fire(speaker.receive(frame, now));
    }

    fn on_control(self: &Arc<Self>, payload: &[u8]) {
        let Some(message) = Control::decode(payload) else {
            return;
        };
        match message {
            Control::Hello => {}
            Control::Join { speaker, muted } => {
                if Some(speaker) == self.client_id() {
                    self.set_self_muted(muted);
                    return;
                }
                let (handle, added) = self.ensure_speaker(speaker);
                let event = handle.set_muted_by_server(muted);
                if added {
                    self.announce_added(&handle);
                }
                speaker::fire(event.into_iter().collect());
            }
            Control::Leave { speaker } => {
                let removed = self.speakers.write().remove(&speaker);
                if let Some(handle) = removed {
                    speaker::fire(handle.close());
                    self.announce_removed(&handle);
                }
            }
            Control::Muted { speaker, muted } => {
                if Some(speaker) == self.client_id() {
                    self.set_self_muted(muted);
                }
                if let Some(handle) = self.speaker(speaker) {
                    speaker::fire(handle.set_muted_by_server(muted).into_iter().collect());
                }
            }
            Control::Chunk { transfer, index, count, bytes } => self.on_chunk(transfer, index, count, bytes),
        }
    }

    fn set_self_muted(&self, muted: bool) {
        if self.muted.swap(muted, Ordering::AcqRel) != muted {
            self.signals.muted_changed.fire(vec![Variant::Bool(muted)]);
        }
    }

    fn on_chunk(&self, transfer: u32, index: u32, count: u32, bytes: Vec<u8>) {
        let complete = {
            let mut transfers = self.transfers.lock();
            if count == 0 || index >= count || count as usize > MAX_TRANSFER / protocol::CHUNK_SIZE + 1 {
                return;
            }
            if !transfers.contains_key(&transfer) && transfers.len() >= MAX_TRANSFERS {
                return;
            }
            let entry = transfers.entry(transfer).or_insert_with(|| Transfer { count, parts: vec![None; count as usize], received: 0, bytes: 0 });
            if entry.count != count || entry.bytes + bytes.len() > MAX_TRANSFER {
                transfers.remove(&transfer);
                return;
            }
            let slot = &mut entry.parts[index as usize];
            if slot.is_none() {
                entry.bytes += bytes.len();
                *slot = Some(bytes);
                entry.received += 1;
            }
            if entry.received < entry.count as usize {
                return;
            }
            transfers.remove(&transfer).map(|entry| entry.parts.into_iter().flatten().flatten().collect::<Vec<u8>>())
        };
        let Some(file) = complete else {
            return;
        };
        let Ok(recording) = Recording::from_ogg(&file, None) else {
            return;
        };
        let recording = Arc::new(recording);
        self.signals.recording_received.announce(
            transfer as u64,
            Arc::new(move |lua| Ok(shade_core::mlua::MultiValue::from_vec(vec![crate::lua::recording_value(lua, &recording)?]))),
        );
    }

    pub fn shutdown(&self, reason: &str) {
        if !self.open.swap(false, Ordering::AcqRel) {
            return;
        }
        if let Some(observer) = self.observer.lock().take() {
            self.connection.unobserve(observer);
        }
        self.voice.close(reason);
        self.control.close(reason);
        let speakers: Vec<Arc<Speaker>> = self.speakers.write().drain().map(|(_, speaker)| speaker).collect();
        for speaker in &speakers {
            speaker::fire(speaker.close());
        }
        self.transfers.lock().clear();
        self.signals.speaker_added.clear();
        self.signals.speaker_removed.clear();
        self.signals.recording_received.clear();
        self.signals.disconnected.fire(vec![Variant::String(reason.to_string())]);
    }
}
