use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Weak};
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use shade_core::OutputSink;
use shade_core::connection::Connection;
use shade_core::instance::{Instance, WeakInstance};

use crate::VoiceChatState;
use crate::capture::{Settings, hub};
use crate::client::VoiceClient;
use crate::playback::Playback;
use crate::server::VoiceServer;
use crate::speaker::{self, Speaker};

const STEP: Duration = Duration::from_millis(10);

#[derive(Default)]
struct Registry {
    speakers: Mutex<Vec<Weak<Speaker>>>,
    clients: Mutex<Vec<Arc<VoiceClient>>>,
    servers: Mutex<Vec<Arc<VoiceServer>>>,
    playbacks: Mutex<Vec<Arc<Playback>>>,
    services: Mutex<Vec<WeakInstance>>,
    source: Mutex<Option<WeakInstance>>,
    output: Mutex<Option<OutputSink>>,
    published: Mutex<Option<(bool, bool, String)>>,
}

static REGISTRY: LazyLock<Registry> = LazyLock::new(Registry::default);
static STARTED: AtomicBool = AtomicBool::new(false);

fn ensure_thread() {
    if STARTED.swap(true, Ordering::AcqRel) {
        return;
    }
    let spawned = std::thread::Builder::new().name(String::from("shade-voice")).spawn(|| {
        loop {
            std::thread::sleep(STEP);
            step(Instant::now());
        }
    });
    if spawned.is_err() {
        STARTED.store(false, Ordering::Release);
    }
}

pub fn track_speaker(speaker: &Arc<Speaker>) {
    let mut speakers = REGISTRY.speakers.lock();
    speakers.retain(|weak| weak.strong_count() > 0);
    speakers.push(Arc::downgrade(speaker));
    drop(speakers);
    ensure_thread();
}

pub fn track_client(client: &Arc<VoiceClient>) {
    REGISTRY.clients.lock().push(client.clone());
    ensure_thread();
}

pub fn track_server(server: &Arc<VoiceServer>) {
    REGISTRY.servers.lock().push(server.clone());
    ensure_thread();
}

pub fn track_playback(playback: &Arc<Playback>) {
    REGISTRY.playbacks.lock().push(playback.clone());
    ensure_thread();
}

pub fn remember_service(service: &Instance) {
    let mut services = REGISTRY.services.lock();
    services.retain(|weak| weak.upgrade().is_some_and(|instance| !instance.is_destroyed()));
    if !services.iter().any(|weak| weak.upgrade().as_ref() == Some(service)) {
        services.push(service.downgrade());
    }
    drop(services);
    *REGISTRY.published.lock() = None;
    ensure_thread();
}

pub fn use_settings_of(service: &Instance, output: Option<OutputSink>) {
    remember_service(service);
    *REGISTRY.source.lock() = Some(service.downgrade());
    if output.is_some() {
        *REGISTRY.output.lock() = output;
    }
    sync_settings();
}

pub fn servers() -> Vec<Arc<VoiceServer>> {
    REGISTRY.servers.lock().iter().filter(|server| server.is_open()).cloned().collect()
}

pub fn clients() -> Vec<Arc<VoiceClient>> {
    REGISTRY.clients.lock().iter().filter(|client| client.is_open()).cloned().collect()
}

pub fn server_named(connection: &Connection, name: &str) -> Option<Arc<VoiceServer>> {
    servers().into_iter().find(|server| &server.connection == connection && server.name == name)
}

pub fn client_named(connection: &Connection, name: &str) -> Option<Arc<VoiceClient>> {
    clients().into_iter().find(|client| &client.connection == connection && client.name == name)
}

pub fn stop_playbacks() {
    let playbacks: Vec<Arc<Playback>> = std::mem::take(&mut *REGISTRY.playbacks.lock());
    for playback in playbacks {
        playback.stop();
    }
}

fn settings_of(service: &Instance) -> Option<Settings> {
    service.with_state(|state: &VoiceChatState| Settings {
        mode: state.transmit_mode,
        threshold: state.activation_threshold,
        bitrate: crate::codec::clamp_bitrate(state.bitrate as f64),
    })
}

pub fn sync_settings() {
    let source = REGISTRY.source.lock().as_ref().and_then(WeakInstance::upgrade);
    if let Some(settings) = source.as_ref().and_then(settings_of) {
        hub().set_settings(settings);
    }
}

fn publish() {
    let capture = hub();
    let current = (capture.is_open(), capture.is_transmitting(), capture.device());
    {
        let mut published = REGISTRY.published.lock();
        if published.as_ref() == Some(&current) {
            return;
        }
        *published = Some(current.clone());
    }
    let services: Vec<Instance> = REGISTRY.services.lock().iter().filter_map(WeakInstance::upgrade).filter(|service| !service.is_destroyed()).collect();
    for service in services {
        let differs = service
            .with_state(|state: &VoiceChatState| (state.microphone_open, state.transmitting, state.microphone_name.clone()) != current)
            .unwrap_or(false);
        if differs {
            let (open, transmitting, name) = current.clone();
            service.update_state(|state: &mut VoiceChatState| {
                state.microphone_open = open;
                state.transmitting = transmitting;
                state.microphone_name = name;
            });
        }
    }
}

pub fn refresh_status() {
    sync_settings();
    publish();
}

pub fn step(now: Instant) {
    let speakers: Vec<Arc<Speaker>> = {
        let mut speakers = REGISTRY.speakers.lock();
        speakers.retain(|weak| weak.upgrade().is_some_and(|speaker| !speaker.is_closed()));
        speakers.iter().filter_map(Weak::upgrade).collect()
    };
    let mut events = Vec::new();
    for speaker in &speakers {
        events.extend(speaker.tick(now));
    }
    speaker::fire(events);
    let servers: Vec<Arc<VoiceServer>> = {
        let mut servers = REGISTRY.servers.lock();
        servers.retain(|server| server.is_open());
        servers.clone()
    };
    for server in servers {
        server.tick(now);
        server.flush();
    }
    let clients: Vec<Arc<VoiceClient>> = {
        let mut clients = REGISTRY.clients.lock();
        clients.retain(|client| client.is_open());
        clients.clone()
    };
    for client in clients {
        if client.connection.is_open() {
            client.flush();
        } else {
            client.shutdown("The connection closed");
        }
    }
    let playbacks: Vec<Arc<Playback>> = REGISTRY.playbacks.lock().clone();
    let finished: Vec<Arc<Playback>> = playbacks.into_iter().filter(|playback| !playback.tick(now)).collect();
    if !finished.is_empty() {
        REGISTRY.playbacks.lock().retain(|playback| !finished.iter().any(|done| Arc::ptr_eq(done, playback)));
    }
    sync_settings();
    publish();
    if let Some(failure) = hub().take_failure() {
        let output = REGISTRY.output.lock().clone();
        match output {
            Some(output) => output.with_source("Voice").warn(failure),
            None => shade_core::bevy::log::warn!("{failure}"),
        }
    }
}
