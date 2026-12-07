use std::collections::{BTreeSet, HashMap, HashSet};
use std::fmt;
use std::io;
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use tokio::io::{AsyncReadExt, AsyncWriteExt, BufReader, BufWriter};
use tokio::runtime::Handle;
use tokio::sync::{mpsc, watch};

use crate::codes::{ChannelCode, ChannelDirection, CloseCode, Reliability};
use crate::frame::{self, Frame, read_body};
use crate::limits::RateLimit;
use crate::stream::{TransportReader, TransportStream, TransportWriter};
use crate::{ChannelId, ClientId, MAGIC, MIN_PROTOCOL_VERSION, PROTOCOL_VERSION};

pub const DEFAULT_CHANNEL_MESSAGE: usize = 64 * 1024;
pub const MAX_MESSAGE_LIMIT: usize = 16 * 1024 * 1024;
pub const MAX_HELLO_DATA: usize = 64 * 1024;
pub const MAX_PENDING_OPENS: usize = 16;
pub const MAX_OPEN_WAIT: Duration = Duration::from_secs(60);
const FRAME_OVERHEAD: usize = 32;
const WRITE_BATCH: usize = 256;

#[derive(Clone, Debug)]
pub struct ServerConfig {
    pub max_clients: usize,
    pub max_channels: usize,
    pub max_channels_per_client: usize,
    pub max_message: usize,
    pub bytes_per_second: u64,
    pub messages_per_second: u32,
    pub ping_interval: Duration,
    pub timeout: Duration,
    pub hello_timeout: Duration,
    pub join_timeout: Duration,
    pub send_queue_limit: usize,
    pub unreliable_limit: usize,
    pub auto_admit: bool,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            max_clients: 256,
            max_channels: 256,
            max_channels_per_client: 64,
            max_message: 1024 * 1024,
            bytes_per_second: 1024 * 1024,
            messages_per_second: 1000,
            ping_interval: Duration::from_secs(2),
            timeout: Duration::from_secs(15),
            hello_timeout: Duration::from_secs(10),
            join_timeout: Duration::from_secs(30),
            send_queue_limit: 8 * 1024 * 1024,
            unreliable_limit: 256 * 1024,
            auto_admit: false,
        }
    }
}

#[derive(Clone, Debug)]
pub struct JoinInfo {
    pub client: ClientId,
    pub address: Option<String>,
    pub data: Vec<u8>,
    pub version: u32,
}

pub trait ServerHandler: Send + Sync + 'static {
    fn joining(&self, _info: JoinInfo) {}
    fn joined(&self, _client: ClientId) {}
    fn left(&self, _client: ClientId, _admitted: bool, _code: CloseCode, _reason: &str) {}
    fn channel_joined(&self, _channel: ChannelId, _client: ClientId) {}
    fn channel_left(&self, _channel: ChannelId, _client: ClientId, _code: ChannelCode, _reason: &str) {}
    fn message(&self, _channel: ChannelId, _client: ClientId, _payload: Vec<u8>) {}
    fn closed(&self, _reason: &str) {}
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChannelSpec {
    pub name: String,
    pub direction: ChannelDirection,
    pub reliability: Reliability,
    pub max_message: usize,
}

impl ChannelSpec {
    pub fn new(name: impl Into<String>) -> Self {
        Self { name: name.into(), direction: ChannelDirection::Both, reliability: Reliability::Reliable, max_message: DEFAULT_CHANNEL_MESSAGE }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChannelInfo {
    pub id: ChannelId,
    pub name: String,
    pub direction: ChannelDirection,
    pub reliability: Reliability,
    pub max_message: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Client(ClientId),
    All,
    AllExcept(ClientId),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SendError {
    Closed,
    NoChannel,
    WrongDirection(ChannelDirection),
    TooLarge { size: usize, limit: usize },
    NotMember,
    Congested,
}

impl fmt::Display for SendError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Closed => f.write_str("the connection is closed"),
            Self::NoChannel => f.write_str("the channel is closed"),
            Self::WrongDirection(direction) => write!(f, "the channel is {}; this side cannot send on it", direction.name()),
            Self::TooLarge { size, limit } => write!(f, "the message is {size} bytes; the channel allows {limit}"),
            Self::NotMember => f.write_str("that client is not in the channel"),
            Self::Congested => f.write_str("the connection is congested; too much data is waiting to be sent"),
        }
    }
}

impl std::error::Error for SendError {}

#[derive(Clone, Debug)]
pub struct ClientInfo {
    pub id: ClientId,
    pub address: Option<String>,
    pub admitted: bool,
    pub rtt: Option<Duration>,
    pub queued: usize,
}

enum Out {
    Frame(Arc<[u8]>),
    Close,
    ReaderEnded,
}

struct ClientSlot {
    tx: mpsc::UnboundedSender<Out>,
    queued: Arc<AtomicUsize>,
    admitted: bool,
    closing: Option<(CloseCode, String)>,
    remote_close: Option<(CloseCode, String)>,
    channels: HashSet<ChannelId>,
    pending_opens: usize,
    address: Option<String>,
    rtt_micros: Arc<AtomicU64>,
}

impl ClientSlot {
    fn control(&self, frame: Vec<u8>) {
        let frame: Arc<[u8]> = frame.into();
        self.queued.fetch_add(frame.len(), Ordering::Relaxed);
        let _ = self.tx.send(Out::Frame(frame));
    }

    fn live(&self) -> bool {
        self.closing.is_none() && self.remote_close.is_none()
    }
}

struct ChannelSlot {
    info: ChannelInfo,
    members: BTreeSet<ClientId>,
}

struct PendingOpen {
    key: u64,
    client: ClientId,
    request: u64,
    name: String,
    direction: Option<ChannelDirection>,
    reliability: Option<Reliability>,
    max_message: u32,
}

#[derive(Default)]
struct State {
    clients: HashMap<ClientId, ClientSlot>,
    channels: HashMap<ChannelId, ChannelSlot>,
    names: HashMap<String, ChannelId>,
    pending: Vec<PendingOpen>,
}

struct EndpointInner {
    config: ServerConfig,
    handler: Arc<dyn ServerHandler>,
    runtime: Handle,
    state: Mutex<State>,
    shutdown: watch::Sender<bool>,
    open: AtomicBool,
    next_client: AtomicU64,
    next_channel: AtomicU64,
    next_pending: AtomicU64,
    addresses: Mutex<Vec<SocketAddr>>,
}

#[derive(Clone)]
pub struct Endpoint(Arc<EndpointInner>);

impl fmt::Debug for Endpoint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Endpoint").field("open", &self.is_open()).field("addresses", &self.local_addresses()).finish()
    }
}

fn mismatch(info: &ChannelInfo, direction: Option<ChannelDirection>, reliability: Option<Reliability>, max_message: u32) -> Option<String> {
    if let Some(direction) = direction
        && direction != info.direction
    {
        return Some(format!("channel {} is {}, but {} was asked for", info.name, info.direction.name(), direction.name()));
    }
    if let Some(reliability) = reliability
        && reliability != info.reliability
    {
        return Some(format!("channel {} is {}, but {} was asked for", info.name, info.reliability.name(), reliability.name()));
    }
    if max_message as usize > info.max_message {
        return Some(format!("channel {} allows {} bytes per message, but {} were asked for", info.name, info.max_message, max_message));
    }
    None
}

fn opened(request: u64, info: &ChannelInfo) -> Vec<u8> {
    frame::encode(&Frame::Opened {
        request,
        channel: info.id,
        direction: info.direction,
        reliability: info.reliability,
        max_message: info.max_message as u32,
    })
}

fn reject(request: u64, code: ChannelCode, reason: impl Into<String>) -> Vec<u8> {
    frame::encode(&Frame::Reject { request, code: code.code(), reason: reason.into() })
}

async fn refuse(writer: &mut BufWriter<TransportWriter>, code: CloseCode, reason: &str) {
    let _ = writer.write_all(&frame::encode(&Frame::Close { code: code.code(), reason: reason.to_string() })).await;
    let _ = writer.flush().await;
    let _ = writer.shutdown().await;
}

impl Endpoint {
    pub fn new(config: ServerConfig, handler: Arc<dyn ServerHandler>, runtime: Handle) -> Self {
        let (shutdown, _) = watch::channel(false);
        Self(Arc::new(EndpointInner {
            config,
            handler,
            runtime,
            state: Mutex::new(State::default()),
            shutdown,
            open: AtomicBool::new(true),
            next_client: AtomicU64::new(1),
            next_channel: AtomicU64::new(1),
            next_pending: AtomicU64::new(1),
            addresses: Mutex::new(Vec::new()),
        }))
    }

    pub fn config(&self) -> &ServerConfig {
        &self.0.config
    }

    pub fn is_open(&self) -> bool {
        self.0.open.load(Ordering::SeqCst)
    }

    pub fn same(&self, other: &Endpoint) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }

    pub fn local_addresses(&self) -> Vec<SocketAddr> {
        self.0.addresses.lock().clone()
    }

    pub fn bind(&self, address: &str) -> io::Result<SocketAddr> {
        self.listen(std::net::TcpListener::bind(address)?)
    }

    pub fn listen(&self, listener: std::net::TcpListener) -> io::Result<SocketAddr> {
        if !self.is_open() {
            return Err(io::Error::new(io::ErrorKind::NotConnected, "the endpoint is closed"));
        }
        listener.set_nonblocking(true)?;
        let address = listener.local_addr()?;
        let listener = {
            let _context = self.0.runtime.enter();
            tokio::net::TcpListener::from_std(listener)?
        };
        let inner = self.0.clone();
        let mut shutdown = inner.shutdown.subscribe();
        self.0.runtime.spawn(async move {
            loop {
                tokio::select! {
                    accepted = listener.accept() => {
                        if let Ok((stream, _)) = accepted {
                            spawn_client(inner.clone(), TransportStream::tcp(stream));
                        }
                    }
                    _ = shutdown.wait_for(|closed| *closed) => return,
                }
            }
        });
        self.0.addresses.lock().push(address);
        Ok(address)
    }

    pub fn accept(&self, stream: TransportStream) {
        spawn_client(self.0.clone(), stream);
    }

    pub fn closed_signal(&self) -> watch::Receiver<bool> {
        self.0.shutdown.subscribe()
    }

    pub fn admit(&self, client: ClientId) -> bool {
        let admitted = {
            let mut state = self.0.state.lock();
            let Some(slot) = state.clients.get_mut(&client).filter(|slot| !slot.admitted && slot.live()) else {
                return false;
            };
            slot.admitted = true;
            slot.control(frame::encode(&Frame::Welcome {
                version: PROTOCOL_VERSION,
                client_id: client,
                max_frame: (self.0.config.max_message + FRAME_OVERHEAD) as u32,
                max_channels: self.0.config.max_channels_per_client as u32,
                ping_interval_ms: self.0.config.ping_interval.as_millis() as u32,
                timeout_ms: self.0.config.timeout.as_millis() as u32,
            }));
            true
        };
        if admitted {
            self.0.handler.joined(client);
        }
        admitted
    }

    pub fn reject(&self, client: ClientId, reason: &str) -> bool {
        let mut state = self.0.state.lock();
        match state.clients.get_mut(&client) {
            Some(slot) if !slot.admitted && slot.live() => {
                close_slot(slot, CloseCode::Rejected, reason);
                true
            }
            _ => false,
        }
    }

    pub fn kick(&self, client: ClientId, code: CloseCode, reason: &str) -> bool {
        self.0.kick(client, code, reason)
    }

    pub fn is_admitted(&self, client: ClientId) -> bool {
        self.0.state.lock().clients.get(&client).is_some_and(|slot| slot.admitted && slot.live())
    }

    pub fn is_connected(&self, client: ClientId) -> bool {
        self.0.state.lock().clients.get(&client).is_some_and(|slot| slot.live())
    }

    pub fn clients(&self) -> Vec<ClientId> {
        let mut clients: Vec<ClientId> =
            self.0.state.lock().clients.iter().filter(|(_, slot)| slot.admitted && slot.live()).map(|(id, _)| *id).collect();
        clients.sort_unstable();
        clients
    }

    pub fn client_info(&self, client: ClientId) -> Option<ClientInfo> {
        let state = self.0.state.lock();
        let slot = state.clients.get(&client)?;
        let micros = slot.rtt_micros.load(Ordering::Relaxed);
        Some(ClientInfo {
            id: client,
            address: slot.address.clone(),
            admitted: slot.admitted,
            rtt: (micros > 0).then(|| Duration::from_micros(micros)),
            queued: slot.queued.load(Ordering::Relaxed),
        })
    }

    pub fn open_channel(&self, spec: ChannelSpec) -> Result<ChannelInfo, String> {
        self.open_channel_with(spec, |_| {})
    }

    pub fn open_channel_with(&self, spec: ChannelSpec, prepare: impl FnOnce(&ChannelInfo)) -> Result<ChannelInfo, String> {
        if spec.name.is_empty() || spec.name.len() > frame::MAX_NAME {
            return Err(String::from("channel names must be 1 to 128 bytes long"));
        }
        if spec.max_message == 0 || spec.max_message > self.0.config.max_message {
            return Err(format!("MaxMessageSize must be between 1 and {} bytes", self.0.config.max_message));
        }
        let mut joined = Vec::new();
        let info = {
            let mut state = self.0.state.lock();
            if !self.is_open() {
                return Err(String::from("the connection is closed"));
            }
            if state.names.contains_key(&spec.name) {
                return Err(format!("a channel named {} is already open", spec.name));
            }
            if state.channels.len() >= self.0.config.max_channels {
                return Err(format!("this connection already has {} channels open, the most it allows", self.0.config.max_channels));
            }
            let id = self.0.next_channel.fetch_add(1, Ordering::SeqCst);
            let info = ChannelInfo { id, name: spec.name.clone(), direction: spec.direction, reliability: spec.reliability, max_message: spec.max_message };
            prepare(&info);
            let mut slot = ChannelSlot { info: info.clone(), members: BTreeSet::new() };
            let waiting: Vec<PendingOpen> = {
                let (matching, rest) = std::mem::take(&mut state.pending).into_iter().partition(|pending| pending.name == spec.name);
                state.pending = rest;
                matching
            };
            for pending in waiting {
                let Some(client) = state.clients.get_mut(&pending.client) else {
                    continue;
                };
                client.pending_opens = client.pending_opens.saturating_sub(1);
                if let Some(reason) = mismatch(&info, pending.direction, pending.reliability, pending.max_message) {
                    client.control(reject(pending.request, ChannelCode::Mismatch, reason));
                } else if client.channels.len() >= self.0.config.max_channels_per_client {
                    client.control(reject(pending.request, ChannelCode::Limit, "this client has too many channels open"));
                } else {
                    client.channels.insert(id);
                    slot.members.insert(pending.client);
                    client.control(opened(pending.request, &info));
                    joined.push(pending.client);
                }
            }
            state.names.insert(spec.name, id);
            state.channels.insert(id, slot);
            info
        };
        for client in joined {
            self.0.handler.channel_joined(info.id, client);
        }
        Ok(info)
    }

    pub fn channel(&self, channel: ChannelId) -> Option<ChannelInfo> {
        self.0.state.lock().channels.get(&channel).map(|slot| slot.info.clone())
    }

    pub fn channel_named(&self, name: &str) -> Option<ChannelInfo> {
        let state = self.0.state.lock();
        state.names.get(name).and_then(|id| state.channels.get(id)).map(|slot| slot.info.clone())
    }

    pub fn channels(&self) -> Vec<ChannelInfo> {
        let mut channels: Vec<ChannelInfo> = self.0.state.lock().channels.values().map(|slot| slot.info.clone()).collect();
        channels.sort_by_key(|info| info.id);
        channels
    }

    pub fn members(&self, channel: ChannelId) -> Vec<ClientId> {
        self.0.state.lock().channels.get(&channel).map(|slot| slot.members.iter().copied().collect()).unwrap_or_default()
    }

    pub fn is_member(&self, channel: ChannelId, client: ClientId) -> bool {
        self.0.state.lock().channels.get(&channel).is_some_and(|slot| slot.members.contains(&client))
    }

    pub fn client_channels(&self, client: ClientId) -> Vec<ChannelId> {
        let state = self.0.state.lock();
        let mut channels: Vec<ChannelId> = state
            .clients
            .get(&client)
            .map(|slot| slot.channels.iter().copied().filter(|channel| state.channels.contains_key(channel)).collect())
            .unwrap_or_default();
        channels.sort_unstable();
        channels
    }

    pub fn close_channel(&self, channel: ChannelId, reason: &str) -> bool {
        let mut state = self.0.state.lock();
        let Some(slot) = state.channels.remove(&channel) else {
            return false;
        };
        state.names.remove(&slot.info.name);
        let shut = frame::encode(&Frame::Shut { channel, code: ChannelCode::Closed.code(), reason: reason.to_string() });
        for member in slot.members {
            if let Some(client) = state.clients.get_mut(&member) {
                client.channels.remove(&channel);
                client.control(shut.clone());
            }
        }
        true
    }

    pub fn remove_member(&self, channel: ChannelId, client: ClientId, reason: &str) -> bool {
        let mut state = self.0.state.lock();
        let removed = state.channels.get_mut(&channel).is_some_and(|slot| slot.members.remove(&client));
        if !removed {
            return false;
        }
        if let Some(slot) = state.clients.get_mut(&client) {
            slot.channels.remove(&channel);
            slot.control(frame::encode(&Frame::Shut { channel, code: ChannelCode::Removed.code(), reason: reason.to_string() }));
        }
        true
    }

    pub fn send(&self, channel: ChannelId, target: Target, payload: &[u8]) -> Result<usize, SendError> {
        let mut congested = Vec::new();
        let delivered = {
            let state = self.0.state.lock();
            if !self.is_open() {
                return Err(SendError::Closed);
            }
            let slot = state.channels.get(&channel).ok_or(SendError::NoChannel)?;
            if !slot.info.direction.server_sends() {
                return Err(SendError::WrongDirection(slot.info.direction));
            }
            if payload.len() > slot.info.max_message {
                return Err(SendError::TooLarge { size: payload.len(), limit: slot.info.max_message });
            }
            if let Target::Client(client) = target
                && !slot.members.contains(&client)
            {
                return Err(SendError::NotMember);
            }
            let frame: Arc<[u8]> = frame::encode_data(channel, payload).into();
            let unreliable = slot.info.reliability == Reliability::Unreliable;
            let mut delivered = 0;
            for member in &slot.members {
                let selected = match target {
                    Target::Client(client) => client == *member,
                    Target::All => true,
                    Target::AllExcept(client) => client != *member,
                };
                if !selected {
                    continue;
                }
                let Some(client) = state.clients.get(member).filter(|client| client.admitted && client.live()) else {
                    continue;
                };
                let queued = client.queued.load(Ordering::Relaxed);
                if unreliable && queued > self.0.config.unreliable_limit {
                    continue;
                }
                if queued + frame.len() > self.0.config.send_queue_limit {
                    congested.push(*member);
                    continue;
                }
                client.queued.fetch_add(frame.len(), Ordering::Relaxed);
                if client.tx.send(Out::Frame(frame.clone())).is_ok() {
                    delivered += 1;
                }
            }
            delivered
        };
        for client in congested {
            self.0.kick(client, CloseCode::Congested, "The client is not reading its data fast enough");
        }
        Ok(delivered)
    }

    pub fn close(&self, reason: &str) {
        if !self.0.open.swap(false, Ordering::SeqCst) {
            return;
        }
        let _ = self.0.shutdown.send(true);
        {
            let mut state = self.0.state.lock();
            state.channels.clear();
            state.names.clear();
            state.pending.clear();
            for slot in state.clients.values_mut() {
                if slot.live() {
                    close_slot(slot, CloseCode::ServerShutdown, reason);
                }
            }
        }
        self.0.handler.closed(reason);
    }
}

fn close_slot(slot: &mut ClientSlot, code: CloseCode, reason: &str) {
    slot.closing = Some((code, reason.to_string()));
    slot.control(frame::encode(&Frame::Close { code: code.code(), reason: reason.to_string() }));
    let _ = slot.tx.send(Out::Close);
}

impl EndpointInner {
    fn kick(&self, client: ClientId, code: CloseCode, reason: &str) -> bool {
        let mut state = self.state.lock();
        match state.clients.get_mut(&client) {
            Some(slot) if slot.live() => {
                close_slot(slot, code, reason);
                true
            }
            _ => false,
        }
    }

    fn handle_open(
        self: &Arc<Self>,
        client: ClientId,
        request: u64,
        name: String,
        direction: Option<ChannelDirection>,
        reliability: Option<Reliability>,
        max_message: u32,
        wait_ms: u32,
    ) {
        let mut joined = None;
        let mut expire = None;
        {
            let mut state = self.state.lock();
            let existing = state.names.get(&name).copied();
            let channel_info = existing.and_then(|id| state.channels.get(&id)).map(|slot| slot.info.clone());
            let limit = self.config.max_channels_per_client;
            let Some(slot) = state.clients.get_mut(&client).filter(|slot| slot.admitted && slot.live()) else {
                return;
            };
            match channel_info {
                Some(info) => {
                    if let Some(reason) = mismatch(&info, direction, reliability, max_message) {
                        slot.control(reject(request, ChannelCode::Mismatch, reason));
                    } else if slot.channels.contains(&info.id) {
                        slot.control(opened(request, &info));
                    } else if slot.channels.len() >= limit {
                        slot.control(reject(request, ChannelCode::Limit, format!("a client can have at most {limit} channels open")));
                    } else {
                        slot.channels.insert(info.id);
                        slot.control(opened(request, &info));
                        if let Some(channel) = state.channels.get_mut(&info.id) {
                            channel.members.insert(client);
                        }
                        joined = Some(info.id);
                    }
                }
                None if wait_ms == 0 => slot.control(reject(request, ChannelCode::NotFound, format!("no channel named {name} is open"))),
                None if slot.pending_opens >= MAX_PENDING_OPENS => {
                    slot.control(reject(request, ChannelCode::Limit, "too many channel requests are waiting"))
                }
                None => {
                    slot.pending_opens += 1;
                    let key = self.next_pending.fetch_add(1, Ordering::SeqCst);
                    state.pending.push(PendingOpen { key, client, request, name, direction, reliability, max_message });
                    expire = Some((key, Duration::from_millis(wait_ms as u64).min(MAX_OPEN_WAIT)));
                }
            }
        }
        if let Some(channel) = joined {
            self.handler.channel_joined(channel, client);
        }
        if let Some((key, wait)) = expire {
            let inner = self.clone();
            self.runtime.spawn(async move {
                tokio::time::sleep(wait).await;
                let mut state = inner.state.lock();
                let Some(index) = state.pending.iter().position(|pending| pending.key == key) else {
                    return;
                };
                let pending = state.pending.remove(index);
                if let Some(slot) = state.clients.get_mut(&pending.client) {
                    slot.pending_opens = slot.pending_opens.saturating_sub(1);
                    slot.control(reject(pending.request, ChannelCode::NotFound, format!("no channel named {} was opened in time", pending.name)));
                }
            });
        }
    }

    fn handle_leave(&self, client: ClientId, channel: ChannelId, reason: String) {
        let left = {
            let mut state = self.state.lock();
            let removed = state.channels.get_mut(&channel).is_some_and(|slot| slot.members.remove(&client));
            if let Some(slot) = state.clients.get_mut(&client) {
                slot.channels.remove(&channel);
            }
            removed
        };
        if left {
            self.handler.channel_left(channel, client, ChannelCode::Left, &reason);
        }
    }

    fn handle_data(&self, client: ClientId, channel: ChannelId, payload: Vec<u8>) -> Result<(), String> {
        {
            let state = self.state.lock();
            let Some(slot) = state.channels.get(&channel) else {
                return Ok(());
            };
            if !slot.members.contains(&client) || !slot.info.direction.client_sends() {
                return Ok(());
            }
            if payload.len() > slot.info.max_message {
                return Err(format!(
                    "sent a {} byte message on channel {}, which allows {}",
                    payload.len(),
                    slot.info.name,
                    slot.info.max_message
                ));
            }
        }
        self.handler.message(channel, client, payload);
        Ok(())
    }

    fn finish(&self, client: ClientId) {
        let (slot, mut channels) = {
            let mut state = self.state.lock();
            let Some(slot) = state.clients.remove(&client) else {
                return;
            };
            let mut channels = Vec::new();
            for channel in &slot.channels {
                if let Some(entry) = state.channels.get_mut(channel)
                    && entry.members.remove(&client)
                {
                    channels.push(*channel);
                }
            }
            state.pending.retain(|pending| pending.client != client);
            (slot, channels)
        };
        let (code, reason) = slot
            .closing
            .clone()
            .or_else(|| slot.remote_close.clone())
            .unwrap_or((CloseCode::Lost, String::from("Connection lost")));
        channels.sort_unstable();
        for channel in channels {
            self.handler.channel_left(channel, client, ChannelCode::ConnectionClosed, &reason);
        }
        self.handler.left(client, slot.admitted, code, &reason);
    }
}

fn spawn_client(inner: Arc<EndpointInner>, stream: TransportStream) {
    let runtime = inner.runtime.clone();
    runtime.spawn(run_client(inner, stream));
}

async fn run_client(inner: Arc<EndpointInner>, stream: TransportStream) {
    let TransportStream { reader, writer, peer_address } = stream;
    let mut reader = BufReader::new(reader);
    let mut writer = BufWriter::new(writer);
    let hello = tokio::time::timeout(inner.config.hello_timeout, async {
        let mut magic = [0u8; 4];
        reader.read_exact(&mut magic).await?;
        if magic != MAGIC {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "not a Shade connection"));
        }
        let body = read_body(&mut reader, MAX_HELLO_DATA + FRAME_OVERHEAD).await?;
        frame::decode(body).map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error.0))
    })
    .await;
    let (max_version, min_version, data) = match hello {
        Ok(Ok(Frame::Hello { max_version, min_version, data })) => (max_version, min_version, data),
        Ok(Ok(_)) => {
            refuse(&mut writer, CloseCode::ProtocolError, "The first frame must be HELLO").await;
            return;
        }
        Ok(Err(error)) if error.kind() == io::ErrorKind::InvalidData => {
            refuse(&mut writer, CloseCode::ProtocolError, &error.to_string()).await;
            return;
        }
        _ => return,
    };
    if max_version < MIN_PROTOCOL_VERSION || min_version > PROTOCOL_VERSION {
        let reason = format!("This server speaks protocol versions {MIN_PROTOCOL_VERSION} to {PROTOCOL_VERSION}; the client speaks {min_version} to {max_version}");
        refuse(&mut writer, CloseCode::VersionMismatch, &reason).await;
        return;
    }
    if !inner.open.load(Ordering::SeqCst) {
        refuse(&mut writer, CloseCode::NotHosting, "This endpoint is not accepting connections").await;
        return;
    }
    let version = max_version.min(PROTOCOL_VERSION);
    let (tx, rx) = mpsc::unbounded_channel();
    let queued = Arc::new(AtomicUsize::new(0));
    let rtt_micros = Arc::new(AtomicU64::new(0));
    let client = inner.next_client.fetch_add(1, Ordering::SeqCst);
    let full = {
        let mut state = inner.state.lock();
        let full = state.clients.len() >= inner.config.max_clients;
        if !full {
            state.clients.insert(client, ClientSlot {
            tx: tx.clone(),
            queued: queued.clone(),
            admitted: false,
            closing: None,
            remote_close: None,
            channels: HashSet::new(),
            pending_opens: 0,
            address: peer_address.clone(),
            rtt_micros: rtt_micros.clone(),
            });
        }
        full
    };
    if full {
        refuse(&mut writer, CloseCode::ServerFull, "The server is full").await;
        return;
    }
    let started = Instant::now();
    let last_received = Arc::new(AtomicU64::new(0));
    let reading = inner.runtime.spawn(read_loop(inner.clone(), client, reader, tx.clone(), started, last_received.clone(), rtt_micros));
    if inner.config.auto_admit {
        Endpoint(inner.clone()).admit(client);
    } else {
        inner.handler.joining(JoinInfo { client, address: peer_address, data, version });
    }
    write_loop(&inner, client, writer, rx, queued, started, last_received).await;
    reading.abort();
    inner.finish(client);
}

async fn write_loop(
    inner: &Arc<EndpointInner>,
    client: ClientId,
    mut writer: BufWriter<TransportWriter>,
    mut rx: mpsc::UnboundedReceiver<Out>,
    queued: Arc<AtomicUsize>,
    started: Instant,
    last_received: Arc<AtomicU64>,
) {
    let mut ticker = tokio::time::interval(inner.config.ping_interval.min(Duration::from_secs(1)).max(Duration::from_millis(50)));
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut last_ping = Instant::now();
    let mut welcomed = false;
    loop {
        tokio::select! {
            message = rx.recv() => {
                let mut next = message;
                let mut batch = 0;
                loop {
                    match next {
                        Some(Out::Frame(frame)) => {
                            queued.fetch_sub(frame.len(), Ordering::Relaxed);
                            if writer.write_all(&frame).await.is_err() {
                                return;
                            }
                        }
                        Some(Out::Close) | None => {
                            let _ = writer.flush().await;
                            let _ = writer.shutdown().await;
                            return;
                        }
                        Some(Out::ReaderEnded) => {
                            let _ = writer.flush().await;
                            return;
                        }
                    }
                    batch += 1;
                    if batch >= WRITE_BATCH {
                        break;
                    }
                    match rx.try_recv() {
                        Ok(message) => next = Some(message),
                        Err(_) => break,
                    }
                }
                if writer.flush().await.is_err() {
                    return;
                }
            }
            _ = ticker.tick() => {
                let now_ms = started.elapsed().as_millis() as u64;
                let admitted = inner.state.lock().clients.get(&client).map(|slot| slot.admitted);
                match admitted {
                    Some(false) if started.elapsed() > inner.config.join_timeout => {
                        Endpoint(inner.clone()).reject(client, "Joining took too long");
                    }
                    Some(true) => {
                        if !welcomed {
                            welcomed = true;
                            last_received.fetch_max(now_ms, Ordering::Relaxed);
                        }
                        let silent = now_ms.saturating_sub(last_received.load(Ordering::Relaxed));
                        if silent > inner.config.timeout.as_millis() as u64 {
                            inner.kick(client, CloseCode::Timeout, "The client stopped responding");
                            continue;
                        }
                        if last_ping.elapsed() >= inner.config.ping_interval {
                            last_ping = Instant::now();
                            let ping = frame::encode(&Frame::Ping { nonce: now_ms });
                            if writer.write_all(&ping).await.is_err() || writer.flush().await.is_err() {
                                return;
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    }
}

async fn read_loop(
    inner: Arc<EndpointInner>,
    client: ClientId,
    mut reader: BufReader<TransportReader>,
    tx: mpsc::UnboundedSender<Out>,
    started: Instant,
    last_received: Arc<AtomicU64>,
    rtt_micros: Arc<AtomicU64>,
) {
    let mut limit = RateLimit::new(inner.config.bytes_per_second, inner.config.messages_per_second);
    let max_frame = inner.config.max_message + FRAME_OVERHEAD;
    loop {
        let body = match read_body(&mut reader, max_frame).await {
            Ok(body) => body,
            Err(error) => {
                if error.kind() == io::ErrorKind::InvalidData {
                    inner.kick(client, CloseCode::ProtocolError, &error.to_string());
                }
                break;
            }
        };
        last_received.store(started.elapsed().as_millis() as u64, Ordering::Relaxed);
        let wait = limit.charge(body.len());
        let frame = match frame::decode(body) {
            Ok(frame) => frame,
            Err(error) => {
                inner.kick(client, CloseCode::ProtocolError, &error.0);
                break;
            }
        };
        match frame {
            Frame::Close { code, reason } => {
                if let Some(slot) = inner.state.lock().clients.get_mut(&client) {
                    slot.remote_close = Some((CloseCode::from_u32(code), reason));
                }
                break;
            }
            Frame::Ping { nonce } => {
                if let Some(slot) = inner.state.lock().clients.get(&client) {
                    slot.control(frame::encode(&Frame::Pong { nonce }));
                }
            }
            Frame::Pong { nonce } => {
                let now = started.elapsed().as_micros() as u64;
                rtt_micros.store(now.saturating_sub(nonce.saturating_mul(1000)).max(1), Ordering::Relaxed);
            }
            Frame::Open { request, name, direction, reliability, max_message, wait_ms } => {
                inner.handle_open(client, request, name, direction, reliability, max_message, wait_ms);
            }
            Frame::Leave { channel, reason } => inner.handle_leave(client, channel, reason),
            Frame::Data { channel, payload } => {
                if let Err(reason) = inner.handle_data(client, channel, payload) {
                    inner.kick(client, CloseCode::ProtocolError, &reason);
                    break;
                }
            }
            Frame::Unknown { .. } => {}
            _ => {
                inner.kick(client, CloseCode::ProtocolError, "The client sent a frame only servers send");
                break;
            }
        }
        if !wait.is_zero() {
            tokio::time::sleep(wait).await;
        }
    }
    let _ = tx.send(Out::ReaderEnded);
}

pub async fn refuse_stream(stream: TransportStream, code: CloseCode, reason: &str) {
    let mut writer = BufWriter::new(stream.writer);
    refuse(&mut writer, code, reason).await;
}
