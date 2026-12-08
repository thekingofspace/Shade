use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use parking_lot::{Mutex, RwLock};
use shade_core::connection::{Channel, ChannelDirection, ChannelOptions, ClientId, Connection, ConnectionEvent, Reliability, Side, Target};
use shade_core::mlua::{Function, Lua, MultiValue, Value};
use shade_core::scripting::connection_api::remote_client;
use shade_core::scripting::scheduler::{Owned, Scheduler, SchedulerRemote};
use shade_core::signal::SignalArgs;
use shade_core::{GameBindableInput, Variant};

use crate::VoiceRouting;
use crate::announce::Announcer;
use crate::codec::level_from_byte;
use crate::protocol::{self, CONTROL_MESSAGE_LIMIT, Control, Frame, VOICE_MESSAGE_LIMIT, control_name, parse_client_frame, server_frame};
use crate::recording::{Recorder, Recording, announce_stop};
use crate::routing::{Router, Targets};
use crate::speaker::SPEAKING_TIMEOUT;

pub struct ServerSignals {
    pub speaker_joined: Announcer,
    pub speaker_left: Announcer,
    pub speaking_changed: GameBindableInput,
    pub closed: GameBindableInput,
}

#[derive(Default)]
struct ServerSpeaker {
    speaking: bool,
    level: f32,
    last: Option<Instant>,
    recorders: Vec<Arc<Recorder>>,
}

struct Filter {
    function: Owned<Function>,
    remote: SchedulerRemote,
}

enum ServerEvent {
    Joined(ClientId),
    Left(ClientId, String),
    Speaking(ClientId, bool),
    Recorded(Arc<Recorder>, Arc<Recording>),
}

pub struct VoiceServer {
    pub connection: Connection,
    pub name: String,
    voice: Channel,
    control: Channel,
    router: RwLock<Router>,
    speakers: Mutex<HashMap<ClientId, ServerSpeaker>>,
    filter: Mutex<Option<Filter>>,
    filter_interval: AtomicU64,
    filter_due: Mutex<Option<Instant>>,
    refreshing: AtomicBool,
    refresh_again: AtomicBool,
    open: AtomicBool,
    observer: Mutex<Option<u64>>,
    next_transfer: AtomicU32,
    pub signals: ServerSignals,
}

impl VoiceServer {
    pub fn open(connection: &Connection, name: String, routing: VoiceRouting, filter_interval: f64) -> Result<Arc<Self>, String> {
        protocol::check_name(&name)?;
        if connection.side() != Side::Server {
            return Err(String::from("only a server connection can open a voice channel; clients join it with the same name"));
        }
        if crate::ticker::server_named(connection, &name).is_some() {
            return Err(format!("voice channel {name} is already open on this connection"));
        }
        let voice = connection.open_server_channel(
            ChannelOptions::new(name.clone()).direction(ChannelDirection::Both).reliability(Reliability::Unreliable).max_message(VOICE_MESSAGE_LIMIT),
        )?;
        let control = match connection.open_server_channel(
            ChannelOptions::new(control_name(&name)).direction(ChannelDirection::Both).reliability(Reliability::Reliable).max_message(CONTROL_MESSAGE_LIMIT),
        ) {
            Ok(control) => control,
            Err(error) => {
                voice.close("Could not open the voice control channel");
                return Err(error);
            }
        };
        let server = Arc::new(Self {
            connection: connection.clone(),
            name,
            voice: voice.clone(),
            control: control.clone(),
            router: RwLock::new(Router::new(routing)),
            speakers: Mutex::new(HashMap::new()),
            filter: Mutex::new(None),
            filter_interval: AtomicU64::new(clamp_interval(filter_interval).to_bits()),
            filter_due: Mutex::new(None),
            refreshing: AtomicBool::new(false),
            refresh_again: AtomicBool::new(false),
            open: AtomicBool::new(true),
            observer: Mutex::new(None),
            next_transfer: AtomicU32::new(1),
            signals: ServerSignals {
                speaker_joined: Announcer::new("SpeakerJoined"),
                speaker_left: Announcer::new("SpeakerLeft"),
                speaking_changed: GameBindableInput::new("SpeakingChanged"),
                closed: GameBindableInput::new("Closed"),
            },
        });
        let weak = Arc::downgrade(&server);
        voice.on_message(move |message| {
            if let (Some(server), Some(client), Some(bytes)) = (weak.upgrade(), message.client, message.bytes()) {
                server.on_voice(client, &bytes, Instant::now());
            }
        });
        let weak = Arc::downgrade(&server);
        control.on_message(move |message| {
            if let (Some(server), Some(client)) = (weak.upgrade(), message.client) {
                server.on_control(client, message.payload);
            }
        });
        let weak: Weak<VoiceServer> = Arc::downgrade(&server);
        let voice_id = voice.id();
        let control_id = control.id();
        let observer = connection.observe(move |_, event| {
            let Some(server) = weak.upgrade() else {
                return;
            };
            match event {
                ConnectionEvent::ChannelLeft { channel, client: Some(client), reason, .. } if *channel == voice_id || *channel == control_id => {
                    server.leave(*client, reason);
                }
                ConnectionEvent::Left { client, reason, .. } => server.leave(*client, reason),
                ConnectionEvent::Closed { reason } => server.close(reason),
                _ => {}
            }
        });
        *server.observer.lock() = Some(observer);
        crate::ticker::track_server(&server);
        Ok(server)
    }

    pub fn is_open(&self) -> bool {
        self.open.load(Ordering::Acquire) && self.voice.is_open()
    }

    pub fn routing(&self) -> VoiceRouting {
        self.router.read().mode
    }

    pub fn set_routing(self: &Arc<Self>, routing: VoiceRouting) {
        self.router.write().mode = routing;
        if routing == VoiceRouting::Filter {
            self.request_refresh();
        }
    }

    pub fn filter_interval(&self) -> f64 {
        f64::from_bits(self.filter_interval.load(Ordering::Acquire))
    }

    pub fn set_filter_interval(&self, seconds: f64) {
        self.filter_interval.store(clamp_interval(seconds).to_bits(), Ordering::Release);
        *self.filter_due.lock() = None;
    }

    pub fn with_router<R>(&self, read: impl FnOnce(&Router) -> R) -> R {
        read(&self.router.read())
    }

    pub fn members(&self) -> Vec<ClientId> {
        self.router.read().members()
    }

    pub fn is_speaking(&self, client: ClientId) -> bool {
        self.speakers.lock().get(&client).is_some_and(|speaker| speaker.speaking)
    }

    pub fn level(&self, client: ClientId) -> f32 {
        self.speakers.lock().get(&client).map(|speaker| if speaker.speaking { speaker.level } else { 0.0 }).unwrap_or(0.0)
    }

    fn fire(&self, events: Vec<ServerEvent>) {
        for event in events {
            match event {
                ServerEvent::Joined(client) => {
                    let connection = self.connection.clone();
                    self.signals.speaker_joined.announce(client, Arc::new(move |lua| Ok(MultiValue::from_vec(vec![remote_client(lua, &connection, client)?]))));
                }
                ServerEvent::Left(client, reason) => {
                    let connection = self.connection.clone();
                    if self.signals.speaker_joined.withdraw(client) {
                        continue;
                    }
                    self.signals.speaker_left.announce(
                        client,
                        Arc::new(move |lua| Ok(MultiValue::from_vec(vec![remote_client(lua, &connection, client)?, Value::String(lua.create_string(&reason)?)]))),
                    );
                }
                ServerEvent::Speaking(client, speaking) => {
                    let connection = self.connection.clone();
                    self.signals.speaking_changed.fire_args(SignalArgs::Builder(Arc::new(move |lua| {
                        Ok(MultiValue::from_vec(vec![remote_client(lua, &connection, client)?, Value::Boolean(speaking)]))
                    })));
                }
                ServerEvent::Recorded(recorder, recording) => announce_stop(&recorder, recording),
            }
        }
    }

    fn send_control(&self, target: Target, message: &Control) {
        let _ = self.control.send_raw(Some(target), &message.encode());
    }

    fn on_control(self: &Arc<Self>, client: ClientId, payload: &[u8]) {
        if !self.is_open() {
            return;
        }
        if let Some(Control::Hello) = Control::decode(payload) {
            self.join(client);
        }
    }

    fn join(self: &Arc<Self>, client: ClientId) {
        let (added, existing, muted) = {
            let mut router = self.router.write();
            let added = router.add(client);
            let existing: Vec<(ClientId, bool)> = router.members().into_iter().filter(|other| *other != client).map(|other| (other, router.is_muted(other))).collect();
            (added, existing, router.is_muted(client))
        };
        if !added {
            return;
        }
        if muted {
            self.send_control(Target::Client(client), &Control::Muted { speaker: client, muted });
        }
        for (other, other_muted) in existing {
            self.send_control(Target::Client(client), &Control::Join { speaker: other, muted: other_muted });
            self.send_control(Target::Client(other), &Control::Join { speaker: client, muted });
        }
        self.request_refresh();
        self.fire(vec![ServerEvent::Joined(client)]);
    }

    pub fn leave(self: &Arc<Self>, client: ClientId, reason: &str) {
        let removed = self.router.write().remove(client);
        if !removed {
            return;
        }
        let mut events = Vec::new();
        if let Some(speaker) = self.speakers.lock().remove(&client) {
            if speaker.speaking {
                events.push(ServerEvent::Speaking(client, false));
            }
            for recorder in speaker.recorders {
                let (recording, stopped) = recorder.stop();
                if stopped {
                    events.push(ServerEvent::Recorded(recorder, recording));
                }
            }
        }
        for other in self.members() {
            self.send_control(Target::Client(other), &Control::Leave { speaker: client });
        }
        self.request_refresh();
        events.push(ServerEvent::Left(client, reason.to_string()));
        self.fire(events);
    }

    pub fn on_voice(self: &Arc<Self>, client: ClientId, bytes: &[u8], now: Instant) {
        if !self.is_open() {
            return;
        }
        let Some(frame) = parse_client_frame(client, bytes) else {
            return;
        };
        let targets = {
            let router = self.router.read();
            if !router.is_member(client) {
                return;
            }
            router.targets(client)
        };
        let mut events = Vec::new();
        {
            let mut speakers = self.speakers.lock();
            let speaker = speakers.entry(client).or_default();
            if frame.is_end() {
                if speaker.speaking {
                    speaker.speaking = false;
                    events.push(ServerEvent::Speaking(client, false));
                }
            } else if !frame.packet.is_empty() {
                speaker.last = Some(now);
                speaker.level = level_from_byte(frame.level);
                if !speaker.speaking {
                    speaker.speaking = true;
                    events.push(ServerEvent::Speaking(client, true));
                }
                speaker.recorders.retain(|recorder| {
                    if let Some(recording) = recorder.push(frame.seq, &frame.packet) {
                        events.push(ServerEvent::Recorded(recorder.clone(), recording));
                        return false;
                    }
                    recorder.is_recording()
                });
            }
        }
        self.relay(&frame, targets);
        self.fire(events);
    }

    fn relay(&self, frame: &Frame, targets: Targets) {
        let target = match targets {
            Targets::Nobody => return,
            Targets::AllExcept(speaker) => vec![Target::AllExcept(speaker)],
            Targets::Some(list) => list.into_iter().map(Target::Client).collect(),
        };
        let payload = server_frame(frame);
        for target in target {
            let _ = self.voice.send_raw(Some(target), &payload);
        }
    }

    pub fn set_muted(&self, client: ClientId, muted: bool) {
        let changed = self.router.write().set_muted(client, muted);
        if changed && self.router.read().is_member(client) {
            for other in self.members() {
                self.send_control(Target::Client(other), &Control::Muted { speaker: client, muted });
            }
        }
    }

    pub fn set_deafened(&self, client: ClientId, deafened: bool) {
        self.router.write().set_deafened(client, deafened);
    }

    pub fn set_group(&self, client: ClientId, group: Option<String>) {
        self.router.write().set_group(client, group);
    }

    pub fn set_listeners(&self, speaker: ClientId, listeners: Option<Vec<ClientId>>) {
        self.router.write().set_listeners(speaker, listeners);
    }

    pub fn remove(self: &Arc<Self>, client: ClientId, reason: &str) -> bool {
        let voice = self.voice.remove(client, reason);
        let control = self.control.remove(client, reason);
        self.leave(client, reason);
        voice || control
    }

    pub fn flush(&self) {
        self.signals.speaker_joined.flush();
        self.signals.speaker_left.flush();
    }

    pub fn start_recording(&self, client: ClientId, id: Option<String>, max_duration: f64) -> Result<Arc<Recorder>, String> {
        if !self.router.read().is_member(client) {
            return Err(String::from("that client hasn't joined this voice channel"));
        }
        let recorder = Recorder::new(client, id, max_duration);
        self.speakers.lock().entry(client).or_default().recorders.push(recorder.clone());
        Ok(recorder)
    }

    pub fn send_recording(&self, recording: &Recording, targets: Option<Vec<ClientId>>) -> Result<usize, String> {
        let file = recording.to_ogg()?;
        if file.len() > protocol::MAX_TRANSFER {
            return Err(format!("recording {} is larger than {} bytes", recording.id(), protocol::MAX_TRANSFER));
        }
        let transfer = self.next_transfer.fetch_add(1, Ordering::Relaxed);
        let pieces = protocol::chunks(transfer, &file);
        let members = self.members();
        let targets: Vec<ClientId> = match targets {
            Some(list) => list.into_iter().filter(|client| members.contains(client)).collect(),
            None => members,
        };
        for client in &targets {
            for piece in &pieces {
                self.control.send_raw(Some(Target::Client(*client)), piece)?;
            }
        }
        Ok(targets.len())
    }

    pub fn set_filter(self: &Arc<Self>, function: Option<(Function, Scheduler)>) {
        *self.filter.lock() = function.map(|(function, scheduler)| Filter { remote: scheduler.remote(), function: Owned::new(function, scheduler) });
        self.request_refresh();
    }

    pub fn request_refresh(self: &Arc<Self>) {
        if self.router.read().mode != VoiceRouting::Filter {
            return;
        }
        if self.refreshing.swap(true, Ordering::AcqRel) {
            self.refresh_again.store(true, Ordering::Release);
            return;
        }
        let remote = self.filter.lock().as_ref().map(|filter| filter.remote.clone());
        let Some(remote) = remote else {
            self.router.write().set_filter_results(HashSet::new());
            self.refreshing.store(false, Ordering::Release);
            return;
        };
        if remote.is_closed() {
            self.refreshing.store(false, Ordering::Release);
            return;
        }
        let server = self.clone();
        remote.run(move |lua| server.evaluate(lua));
    }

    fn evaluate(self: &Arc<Self>, lua: &Lua) {
        let function = self.filter.lock().as_ref().map(|filter| filter.function.get().clone());
        let pairs = self.router.read().pairs();
        let mut allowed = HashSet::new();
        let mut failure = None;
        if let Some(function) = function {
            for (speaker, listener) in pairs {
                let arguments = (remote_client(lua, &self.connection, speaker), remote_client(lua, &self.connection, listener));
                let (Ok(speaker_value), Ok(listener_value)) = arguments else {
                    continue;
                };
                match function.call::<Value>((speaker_value, listener_value)) {
                    Ok(Value::Boolean(true)) => {
                        allowed.insert((speaker, listener));
                    }
                    Ok(_) => {}
                    Err(error) => {
                        failure.get_or_insert(error.to_string());
                    }
                }
            }
        }
        self.router.write().set_filter_results(allowed);
        if let Some(error) = failure
            && let Ok(runtime) = shade_core::scripting::runtime_handle(lua)
        {
            runtime.output.warn(format!("VoiceChatService filter for {}: {error}", self.name));
        }
        self.refreshing.store(false, Ordering::Release);
        if self.refresh_again.swap(false, Ordering::AcqRel) {
            self.request_refresh();
        }
    }

    pub fn tick(self: &Arc<Self>, now: Instant) {
        if !self.connection.is_open() {
            self.close("The connection closed");
            return;
        }
        let mut events = Vec::new();
        {
            let mut speakers = self.speakers.lock();
            for (client, speaker) in speakers.iter_mut() {
                if speaker.speaking && speaker.last.is_some_and(|last| now.saturating_duration_since(last) > SPEAKING_TIMEOUT) {
                    speaker.speaking = false;
                    events.push(ServerEvent::Speaking(*client, false));
                }
                speaker.recorders.retain(|recorder| recorder.is_recording());
            }
        }
        self.fire(events);
        let interval = self.filter_interval();
        if interval > 0.0 && self.router.read().mode == VoiceRouting::Filter {
            let due = {
                let mut due = self.filter_due.lock();
                let ready = due.is_none_or(|at| now >= at);
                if ready {
                    *due = Some(now + Duration::from_secs_f64(interval));
                }
                ready
            };
            if due {
                self.request_refresh();
            }
        }
    }

    pub fn close(&self, reason: &str) {
        if !self.open.swap(false, Ordering::AcqRel) {
            return;
        }
        if let Some(observer) = self.observer.lock().take() {
            self.connection.unobserve(observer);
        }
        self.voice.close(reason);
        self.control.close(reason);
        let mut events = Vec::new();
        let speakers: Vec<(ClientId, ServerSpeaker)> = self.speakers.lock().drain().collect();
        for (_, speaker) in speakers {
            for recorder in speaker.recorders {
                let (recording, stopped) = recorder.stop();
                if stopped {
                    events.push(ServerEvent::Recorded(recorder, recording));
                }
            }
        }
        self.filter.lock().take();
        self.fire(events);
        self.signals.closed.fire(vec![Variant::String(reason.to_string())]);
    }
}

fn clamp_interval(seconds: f64) -> f64 {
    if seconds.is_finite() && seconds > 0.0 { seconds.clamp(0.05, 3600.0) } else { 0.0 }
}
