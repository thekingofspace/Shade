use std::collections::{HashMap, HashSet, VecDeque};
use std::fmt;
use std::io;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock, Weak};
use std::time::Duration;

use crossbeam_channel::Sender;
use parking_lot::{Mutex, RwLock};
use tokio::sync::watch;

pub use shade_net::{
    ChannelCode, ChannelDirection, ChannelId, ChannelInfo, ClientConfig, ClientId, CloseCode, ConnectError, Packet, Reliability, SendError, ServerConfig,
    Table, Target, Value, ValueError, decode_tuple, decode_value, encode_tuple, encode_value,
};

use crate::net::transport::{self, Route};
use crate::net::{ConnectionAcceptor, NetworkHub};
use crate::signal::GameBindableInput;

pub const DEFAULT_MAX_MESSAGE: usize = shade_net::server::DEFAULT_CHANNEL_MESSAGE;
pub const BACKLOG_LIMIT: usize = 256;
pub const LUA_QUEUE_LIMIT: usize = 65_536;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Server,
    Client,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkState {
    Connecting,
    Connected,
    Disconnected,
}

#[derive(Clone, Debug)]
pub enum ConnectionEvent {
    Joining { client: ClientId, address: Option<String>, data: Arc<[u8]> },
    Joined { client: ClientId },
    Left { client: ClientId, admitted: bool, code: CloseCode, reason: String },
    ChannelJoined { channel: ChannelId, client: ClientId },
    ChannelLeft { channel: ChannelId, client: Option<ClientId>, code: ChannelCode, reason: String },
    Connected,
    Disconnected { code: CloseCode, reason: String },
    Closed { reason: String },
}

pub(crate) enum LuaEvent {
    Joining { client: ClientId, data: Arc<[u8]> },
    Joined { client: ClientId },
    Left { client: ClientId, admitted: bool, code: CloseCode, reason: String },
    ChannelJoined { channel: Channel, client: ClientId },
    ChannelShutdown { channel: Channel, client: Option<ClientId>, code: ChannelCode, reason: String },
    ChannelEnded { channel: Channel, code: ChannelCode, reason: String },
    Message { channel: Channel, client: Option<ClientId>, payload: Vec<u8> },
    Connected,
    Disconnected { code: CloseCode, reason: String },
    Closed { reason: String },
}

pub(crate) type LuaSink = Sender<(Connection, LuaEvent)>;

pub struct Message<'a> {
    pub channel: &'a Channel,
    pub client: Option<ClientId>,
    pub payload: &'a [u8],
}

impl Message<'_> {
    pub fn values(&self) -> Result<Vec<Value>, ValueError> {
        decode_tuple(self.payload)
    }

    pub fn bytes(&self) -> Option<Vec<u8>> {
        let mut values = self.values().ok()?;
        match values.first_mut()? {
            Value::Buffer(bytes) | Value::String(bytes) => Some(std::mem::take(bytes)),
            _ => None,
        }
    }
}

pub type Observer = Arc<dyn Fn(&Connection, &ConnectionEvent) + Send + Sync>;
pub type Receiver = Arc<dyn Fn(&Message) + Send + Sync>;
type Opened = Arc<dyn Fn(&Connection) + Send + Sync>;

pub struct ConnectionSignals {
    pub player_joining: GameBindableInput,
    pub player_joined: GameBindableInput,
    pub player_leaving: GameBindableInput,
    pub closed: GameBindableInput,
    pub connected: GameBindableInput,
    pub disconnected: GameBindableInput,
    pub state_changed: GameBindableInput,
}

impl Default for ConnectionSignals {
    fn default() -> Self {
        Self {
            player_joining: GameBindableInput::new("PlayerJoining"),
            player_joined: GameBindableInput::new("PlayerJoined"),
            player_leaving: GameBindableInput::new("PlayerLeaving"),
            closed: GameBindableInput::new("Closed"),
            connected: GameBindableInput::new("Connected"),
            disconnected: GameBindableInput::new("Disconnected"),
            state_changed: GameBindableInput::new("StateChanged"),
        }
    }
}

pub struct ChannelSignals {
    pub received: GameBindableInput,
    pub shutdown: GameBindableInput,
    pub disconnected: GameBindableInput,
    pub client_joined: GameBindableInput,
}

impl Default for ChannelSignals {
    fn default() -> Self {
        Self {
            received: GameBindableInput::new("Received"),
            shutdown: GameBindableInput::new("Shutdown"),
            disconnected: GameBindableInput::new("Disconnected"),
            client_joined: GameBindableInput::new("ClientJoined"),
        }
    }
}

#[derive(Clone, Debug)]
pub struct JoinRecord {
    pub address: Option<String>,
    pub data: Arc<[u8]>,
}

pub(crate) struct ConnectionInner {
    id: u64,
    side: Side,
    main: bool,
    address: RwLock<String>,
    port: Option<u16>,
    endpoint: Option<shade_net::Endpoint>,
    client: OnceLock<shade_net::Client>,
    state: watch::Sender<LinkState>,
    ending: Mutex<Option<(CloseCode, String)>>,
    channels: RwLock<HashMap<ChannelId, Channel>>,
    observers: RwLock<Vec<(u64, Observer)>>,
    lua: Option<LuaSink>,
    lua_queued: Arc<AtomicUsize>,
    joins: Mutex<HashMap<ClientId, JoinRecord>>,
    rust_requests: Mutex<HashSet<String>>,
    hub: Option<NetworkHub>,
    connecting: Mutex<Option<tokio::task::AbortHandle>>,
    pub(crate) signals: ConnectionSignals,
}

#[derive(Clone)]
pub struct Connection(pub(crate) Arc<ConnectionInner>);

impl fmt::Debug for Connection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Connection").field("id", &self.id()).field("side", &self.side()).field("address", &self.address()).finish()
    }
}

impl PartialEq for Connection {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

pub(crate) struct ChannelInner {
    serial: u64,
    connection: Weak<ConnectionInner>,
    info: ChannelInfo,
    open: AtomicBool,
    receivers: RwLock<Vec<(u64, Receiver)>>,
    lua_delivery: AtomicBool,
    backlog: Mutex<VecDeque<(Option<ClientId>, Vec<u8>)>>,
    pub(crate) signals: ChannelSignals,
}

#[derive(Clone)]
pub struct Channel(pub(crate) Arc<ChannelInner>);

impl fmt::Debug for Channel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Channel").field("id", &self.id()).field("name", &self.name()).field("open", &self.is_open()).finish()
    }
}

impl PartialEq for Channel {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

static NEXT_ID: AtomicU64 = AtomicU64::new(1);
static REGISTRY: RwLock<Vec<Weak<ConnectionInner>>> = RwLock::new(Vec::new());
static OPENED_HOOKS: RwLock<Vec<Opened>> = RwLock::new(Vec::new());

fn next_id() -> u64 {
    NEXT_ID.fetch_add(1, Ordering::SeqCst)
}

fn runtime() -> tokio::runtime::Handle {
    crate::tasks::async_runtime().handle().clone()
}

pub fn connections() -> Vec<Connection> {
    let mut registry = REGISTRY.write();
    registry.retain(|weak| weak.strong_count() > 0);
    registry.iter().filter_map(Weak::upgrade).map(Connection).filter(Connection::is_open).collect()
}

pub fn on_connection(hook: impl Fn(&Connection) + Send + Sync + 'static) {
    OPENED_HOOKS.write().push(Arc::new(hook));
}

fn announce(connection: &Connection) {
    {
        let mut registry = REGISTRY.write();
        registry.retain(|weak| weak.strong_count() > 0);
        registry.push(Arc::downgrade(&connection.0));
    }
    let hooks: Vec<Opened> = OPENED_HOOKS.read().clone();
    for hook in hooks {
        hook(connection);
    }
    for extension in crate::extension::extensions() {
        extension.connection_opened(connection);
    }
}

struct Bridge(Weak<ConnectionInner>);

impl Bridge {
    fn connection(&self) -> Option<Arc<ConnectionInner>> {
        self.0.upgrade()
    }
}

impl shade_net::ServerHandler for Bridge {
    fn joining(&self, info: shade_net::JoinInfo) {
        let Some(inner) = self.connection() else {
            return;
        };
        let data: Arc<[u8]> = info.data.into();
        inner.joins.lock().insert(info.client, JoinRecord { address: info.address.clone(), data: data.clone() });
        inner.observe(&ConnectionEvent::Joining { client: info.client, address: info.address, data: data.clone() });
        if inner.lua.is_some() {
            inner.to_lua(LuaEvent::Joining { client: info.client, data });
        } else if let Some(endpoint) = &inner.endpoint {
            endpoint.admit(info.client);
        }
    }

    fn joined(&self, client: ClientId) {
        if let Some(inner) = self.connection() {
            inner.observe(&ConnectionEvent::Joined { client });
            inner.to_lua(LuaEvent::Joined { client });
        }
    }

    fn left(&self, client: ClientId, admitted: bool, code: CloseCode, reason: &str) {
        if let Some(inner) = self.connection() {
            inner.observe(&ConnectionEvent::Left { client, admitted, code, reason: reason.to_string() });
            if inner.lua.is_some() {
                inner.to_lua(LuaEvent::Left { client, admitted, code, reason: reason.to_string() });
            } else {
                inner.joins.lock().remove(&client);
            }
        }
    }

    fn channel_joined(&self, channel: ChannelId, client: ClientId) {
        let Some(inner) = self.connection() else {
            return;
        };
        inner.observe(&ConnectionEvent::ChannelJoined { channel, client });
        if let Some(handle) = inner.channel(channel) {
            inner.to_lua(LuaEvent::ChannelJoined { channel: handle, client });
        }
    }

    fn channel_left(&self, channel: ChannelId, client: ClientId, code: ChannelCode, reason: &str) {
        let Some(inner) = self.connection() else {
            return;
        };
        inner.observe(&ConnectionEvent::ChannelLeft { channel, client: Some(client), code, reason: reason.to_string() });
        if let Some(handle) = inner.channel(channel) {
            inner.to_lua(LuaEvent::ChannelShutdown { channel: handle, client: Some(client), code, reason: reason.to_string() });
        }
    }

    fn message(&self, channel: ChannelId, client: ClientId, payload: Vec<u8>) {
        if let Some(inner) = self.connection()
            && let Some(handle) = inner.channel(channel)
        {
            inner.deliver(handle, Some(client), payload);
        }
    }

    fn closed(&self, reason: &str) {
        let Some(inner) = self.connection() else {
            return;
        };
        *inner.ending.lock() = Some((CloseCode::ServerShutdown, reason.to_string()));
        inner.state.send_replace(LinkState::Disconnected);
        let channels: Vec<Channel> = inner.channels.write().drain().map(|(_, channel)| channel).collect();
        for channel in channels {
            if channel.mark_closed() {
                inner.to_lua(LuaEvent::ChannelEnded { channel, code: ChannelCode::ConnectionClosed, reason: reason.to_string() });
            }
        }
        if let (Some(hub), Some(endpoint)) = (&inner.hub, &inner.endpoint) {
            hub.detach_connection_endpoint(endpoint);
        }
        inner.observe(&ConnectionEvent::Closed { reason: reason.to_string() });
        inner.to_lua(LuaEvent::Closed { reason: reason.to_string() });
    }
}

impl shade_net::ClientHandler for Bridge {
    fn channel_opened(&self, info: &ChannelInfo) {
        let Some(inner) = self.connection() else {
            return;
        };
        let from_rust = inner.rust_requests.lock().contains(&info.name);
        let channel = Channel::new(&inner, info.clone(), inner.lua.is_some() && !from_rust);
        inner.channels.write().insert(info.id, channel);
    }

    fn message(&self, channel: ChannelId, payload: Vec<u8>) {
        if let Some(inner) = self.connection()
            && let Some(handle) = inner.channel(channel)
        {
            inner.deliver(handle, None, payload);
        }
    }

    fn channel_closed(&self, channel: ChannelId, code: ChannelCode, reason: &str) {
        let Some(inner) = self.connection() else {
            return;
        };
        let Some(handle) = inner.channels.write().remove(&channel) else {
            return;
        };
        if !handle.mark_closed() {
            return;
        }
        inner.observe(&ConnectionEvent::ChannelLeft { channel, client: None, code, reason: reason.to_string() });
        if matches!(code, ChannelCode::Closed | ChannelCode::Removed) {
            inner.to_lua(LuaEvent::ChannelShutdown { channel: handle.clone(), client: None, code, reason: reason.to_string() });
        }
        inner.to_lua(LuaEvent::ChannelEnded { channel: handle, code, reason: reason.to_string() });
    }

    fn disconnected(&self, code: CloseCode, reason: &str) {
        let Some(inner) = self.connection() else {
            return;
        };
        inner.ending.lock().get_or_insert((code, reason.to_string()));
        inner.state.send_replace(LinkState::Disconnected);
        inner.observe(&ConnectionEvent::Disconnected { code, reason: reason.to_string() });
        inner.to_lua(LuaEvent::Disconnected { code, reason: reason.to_string() });
    }
}

impl ConnectionInner {
    fn new(side: Side, main: bool, address: String, port: Option<u16>, lua: Option<LuaSink>, hub: Option<NetworkHub>, config: Option<ServerConfig>) -> Arc<Self> {
        Arc::new_cyclic(|weak| {
            let endpoint = config.map(|config| shade_net::Endpoint::new(config, Arc::new(Bridge(weak.clone())), runtime()));
            let state = if side == Side::Server { LinkState::Connected } else { LinkState::Connecting };
            ConnectionInner {
                id: next_id(),
                side,
                main,
                address: RwLock::new(address),
                port,
                endpoint,
                client: OnceLock::new(),
                state: watch::channel(state).0,
                ending: Mutex::new(None),
                channels: RwLock::new(HashMap::new()),
                observers: RwLock::new(Vec::new()),
                lua,
                lua_queued: Arc::new(AtomicUsize::new(0)),
                joins: Mutex::new(HashMap::new()),
                rust_requests: Mutex::new(HashSet::new()),
                hub,
                connecting: Mutex::new(None),
                signals: ConnectionSignals::default(),
            }
        })
    }

    fn channel(&self, channel: ChannelId) -> Option<Channel> {
        self.channels.read().get(&channel).cloned()
    }

    fn observe(self: &Arc<Self>, event: &ConnectionEvent) {
        let observers: Vec<Observer> = self.observers.read().iter().map(|(_, observer)| observer.clone()).collect();
        if observers.is_empty() {
            return;
        }
        let connection = Connection(self.clone());
        for observer in observers {
            observer(&connection, event);
        }
    }

    fn to_lua(self: &Arc<Self>, event: LuaEvent) {
        if let Some(sink) = &self.lua {
            self.lua_queued.fetch_add(1, Ordering::Relaxed);
            let _ = sink.send((Connection(self.clone()), event));
        }
    }

    fn deliver(self: &Arc<Self>, channel: Channel, client: Option<ClientId>, payload: Vec<u8>) {
        let receivers: Vec<Receiver> = channel.0.receivers.read().iter().map(|(_, receiver)| receiver.clone()).collect();
        if !receivers.is_empty() {
            let message = Message { channel: &channel, client, payload: &payload };
            for receiver in receivers {
                receiver(&message);
            }
        }
        if self.lua.is_none() || !channel.0.lua_delivery.load(Ordering::Relaxed) {
            return;
        }
        if self.lua_queued.load(Ordering::Relaxed) >= LUA_QUEUE_LIMIT {
            if let (Some(client), Some(endpoint)) = (client, &self.endpoint) {
                endpoint.kick(client, CloseCode::Flooded, "The server could not keep up with this client's messages");
            }
            return;
        }
        self.to_lua(LuaEvent::Message { channel, client, payload });
    }
}

impl Drop for ConnectionInner {
    fn drop(&mut self) {
        if let Some(endpoint) = &self.endpoint {
            endpoint.close("The connection was dropped");
        }
        if let Some(client) = self.client.get() {
            client.close("The connection was dropped");
        }
        if let Some(task) = self.connecting.lock().take() {
            task.abort();
        }
    }
}

impl Channel {
    fn new(connection: &Arc<ConnectionInner>, info: ChannelInfo, lua_delivery: bool) -> Self {
        Self(Arc::new(ChannelInner {
            serial: next_id(),
            connection: Arc::downgrade(connection),
            info,
            open: AtomicBool::new(true),
            receivers: RwLock::new(Vec::new()),
            lua_delivery: AtomicBool::new(lua_delivery),
            backlog: Mutex::new(VecDeque::new()),
            signals: ChannelSignals::default(),
        }))
    }

    fn mark_closed(&self) -> bool {
        self.0.open.swap(false, Ordering::SeqCst)
    }

    pub fn id(&self) -> ChannelId {
        self.0.info.id
    }

    pub fn serial(&self) -> u64 {
        self.0.serial
    }

    pub fn name(&self) -> &str {
        &self.0.info.name
    }

    pub fn info(&self) -> &ChannelInfo {
        &self.0.info
    }

    pub fn direction(&self) -> ChannelDirection {
        self.0.info.direction
    }

    pub fn reliability(&self) -> Reliability {
        self.0.info.reliability
    }

    pub fn max_message(&self) -> usize {
        self.0.info.max_message
    }

    pub fn is_open(&self) -> bool {
        self.0.open.load(Ordering::SeqCst)
    }

    pub fn connection(&self) -> Option<Connection> {
        self.0.connection.upgrade().map(Connection)
    }

    pub fn side(&self) -> Option<Side> {
        self.0.connection.upgrade().map(|inner| inner.side)
    }

    pub fn on_message(&self, receiver: impl Fn(&Message) + Send + Sync + 'static) -> u64 {
        let id = next_id();
        self.0.receivers.write().push((id, Arc::new(receiver)));
        id
    }

    pub fn remove_receiver(&self, id: u64) -> bool {
        let mut receivers = self.0.receivers.write();
        let before = receivers.len();
        receivers.retain(|(existing, _)| *existing != id);
        receivers.len() != before
    }

    pub fn set_lua_delivery(&self, enabled: bool) {
        self.0.lua_delivery.store(enabled, Ordering::Relaxed);
    }

    pub(crate) fn backlog(&self) -> &Mutex<VecDeque<(Option<ClientId>, Vec<u8>)>> {
        &self.0.backlog
    }

    pub fn send_raw(&self, target: Option<Target>, payload: &[u8]) -> Result<usize, String> {
        if !self.is_open() {
            return Err(format!("channel {} is closed", self.name()));
        }
        let inner = self.0.connection.upgrade().ok_or_else(|| String::from("the connection is gone"))?;
        match (inner.side, target) {
            (Side::Client, None) => {
                let client = inner.client.get().ok_or_else(|| String::from("the connection is not connected"))?;
                client.send(self.id(), payload).map(usize::from).map_err(|error| format!("channel {}: {error}", self.name()))
            }
            (Side::Server, Some(target)) => {
                let endpoint = inner.endpoint.as_ref().ok_or_else(|| String::from("the connection is not hosting"))?;
                endpoint.send(self.id(), target, payload).map_err(|error| format!("channel {}: {error}", self.name()))
            }
            (Side::Client, Some(_)) => Err(String::from("clients send with Send; SendTo and Broadcast are for the server")),
            (Side::Server, None) => Err(String::from("the server sends with SendTo, Broadcast or BroadcastExcept")),
        }
    }

    pub fn send(&self, values: &[Value]) -> Result<(), String> {
        let payload = encode_tuple(values).map_err(|error| error.0)?;
        self.send_raw(None, &payload).map(|_| ())
    }

    pub fn send_to(&self, client: ClientId, values: &[Value]) -> Result<(), String> {
        let payload = encode_tuple(values).map_err(|error| error.0)?;
        self.send_raw(Some(Target::Client(client)), &payload).map(|_| ())
    }

    pub fn broadcast(&self, values: &[Value]) -> Result<usize, String> {
        let payload = encode_tuple(values).map_err(|error| error.0)?;
        self.send_raw(Some(Target::All), &payload)
    }

    pub fn broadcast_except(&self, client: ClientId, values: &[Value]) -> Result<usize, String> {
        let payload = encode_tuple(values).map_err(|error| error.0)?;
        self.send_raw(Some(Target::AllExcept(client)), &payload)
    }

    pub fn members(&self) -> Vec<ClientId> {
        self.0
            .connection
            .upgrade()
            .and_then(|inner| inner.endpoint.as_ref().map(|endpoint| endpoint.members(self.id())))
            .unwrap_or_default()
    }

    pub fn has_member(&self, client: ClientId) -> bool {
        self.0.connection.upgrade().is_some_and(|inner| inner.endpoint.as_ref().is_some_and(|endpoint| endpoint.is_member(self.id(), client)))
    }

    pub fn remove(&self, client: ClientId, reason: &str) -> bool {
        self.0.connection.upgrade().is_some_and(|inner| inner.endpoint.as_ref().is_some_and(|endpoint| endpoint.remove_member(self.id(), client, reason)))
    }

    pub fn close(&self, reason: &str) -> bool {
        if !self.mark_closed() {
            return false;
        }
        let Some(inner) = self.0.connection.upgrade() else {
            return true;
        };
        inner.channels.write().remove(&self.id());
        match inner.side {
            Side::Server => {
                if let Some(endpoint) = &inner.endpoint {
                    endpoint.close_channel(self.id(), reason);
                }
            }
            Side::Client => {
                if let Some(client) = inner.client.get() {
                    client.leave(self.id(), reason);
                }
            }
        }
        true
    }
}

#[derive(Clone, Debug)]
pub struct ChannelOptions {
    pub name: String,
    pub direction: Option<ChannelDirection>,
    pub reliability: Option<Reliability>,
    pub max_message: Option<usize>,
    pub wait: Duration,
}

impl ChannelOptions {
    pub fn new(name: impl Into<String>) -> Self {
        Self { name: name.into(), direction: None, reliability: None, max_message: None, wait: Duration::from_secs(10) }
    }

    pub fn direction(mut self, direction: ChannelDirection) -> Self {
        self.direction = Some(direction);
        self
    }

    pub fn reliability(mut self, reliability: Reliability) -> Self {
        self.reliability = Some(reliability);
        self
    }

    pub fn max_message(mut self, max_message: usize) -> Self {
        self.max_message = Some(max_message);
        self
    }

    pub fn wait(mut self, wait: Duration) -> Self {
        self.wait = wait;
        self
    }
}

impl Connection {
    pub fn id(&self) -> u64 {
        self.0.id
    }

    pub fn side(&self) -> Side {
        self.0.side
    }

    pub fn is_main(&self) -> bool {
        self.0.main
    }

    pub fn address(&self) -> String {
        self.0.address.read().clone()
    }

    pub fn port(&self) -> Option<u16> {
        self.0.port
    }

    pub fn state(&self) -> LinkState {
        *self.0.state.borrow()
    }

    pub fn is_open(&self) -> bool {
        match self.0.side {
            Side::Server => self.0.endpoint.as_ref().is_some_and(shade_net::Endpoint::is_open),
            Side::Client => self.state() != LinkState::Disconnected,
        }
    }

    pub fn ending(&self) -> Option<(CloseCode, String)> {
        self.0.ending.lock().clone()
    }

    pub fn endpoint(&self) -> Option<&shade_net::Endpoint> {
        self.0.endpoint.as_ref()
    }

    pub fn client(&self) -> Option<&shade_net::Client> {
        self.0.client.get()
    }

    pub fn client_id(&self) -> Option<ClientId> {
        self.0.client.get().map(shade_net::Client::id)
    }

    pub fn ping(&self) -> Option<Duration> {
        self.0.client.get().and_then(shade_net::Client::rtt)
    }

    pub(crate) fn signals(&self) -> &ConnectionSignals {
        &self.0.signals
    }

    pub(crate) fn lua_queued(&self) -> &AtomicUsize {
        &self.0.lua_queued
    }

    pub fn observe(&self, observer: impl Fn(&Connection, &ConnectionEvent) + Send + Sync + 'static) -> u64 {
        let id = next_id();
        self.0.observers.write().push((id, Arc::new(observer)));
        id
    }

    pub fn unobserve(&self, id: u64) -> bool {
        let mut observers = self.0.observers.write();
        let before = observers.len();
        observers.retain(|(existing, _)| *existing != id);
        observers.len() != before
    }

    pub fn channel(&self, id: ChannelId) -> Option<Channel> {
        self.0.channel(id)
    }

    pub fn channel_named(&self, name: &str) -> Option<Channel> {
        self.0.channels.read().values().find(|channel| channel.name() == name).cloned()
    }

    pub fn channels(&self) -> Vec<Channel> {
        let mut channels: Vec<Channel> = self.0.channels.read().values().cloned().collect();
        channels.sort_by_key(Channel::id);
        channels
    }

    pub fn clients(&self) -> Vec<ClientId> {
        self.0.endpoint.as_ref().map(shade_net::Endpoint::clients).unwrap_or_default()
    }

    pub fn join_record(&self, client: ClientId) -> Option<JoinRecord> {
        self.0.joins.lock().get(&client).cloned()
    }

    pub(crate) fn forget_client(&self, client: ClientId) {
        self.0.joins.lock().remove(&client);
    }

    pub fn client_ping(&self, client: ClientId) -> Option<Duration> {
        self.0.endpoint.as_ref().and_then(|endpoint| endpoint.client_info(client)).and_then(|info| info.rtt)
    }

    pub fn is_client_connected(&self, client: ClientId) -> bool {
        self.0.endpoint.as_ref().is_some_and(|endpoint| endpoint.is_connected(client))
    }

    pub fn admit(&self, client: ClientId) -> bool {
        self.0.endpoint.as_ref().is_some_and(|endpoint| endpoint.admit(client))
    }

    pub fn kick(&self, client: ClientId, reason: &str) -> bool {
        let Some(endpoint) = &self.0.endpoint else {
            return false;
        };
        if endpoint.is_admitted(client) {
            endpoint.kick(client, CloseCode::Kicked, reason)
        } else {
            endpoint.reject(client, reason)
        }
    }

    pub fn open_server_channel(&self, options: ChannelOptions) -> Result<Channel, String> {
        self.open_server_channel_for(options, false)
    }

    pub(crate) fn open_server_channel_for(&self, options: ChannelOptions, lua: bool) -> Result<Channel, String> {
        let endpoint = self.0.endpoint.as_ref().ok_or_else(|| String::from("only a server connection can host channels"))?;
        let spec = shade_net::ChannelSpec {
            name: options.name,
            direction: options.direction.unwrap_or_default(),
            reliability: options.reliability.unwrap_or_default(),
            max_message: options.max_message.unwrap_or(DEFAULT_MAX_MESSAGE),
        };
        let lua_delivery = lua && self.0.lua.is_some();
        let mut created = None;
        endpoint.open_channel_with(spec, |info| {
            let channel = Channel::new(&self.0, info.clone(), lua_delivery);
            self.0.channels.write().insert(info.id, channel.clone());
            created = Some(channel);
        })?;
        created.ok_or_else(|| String::from("the channel could not be opened"))
    }

    pub async fn open_client_channel(&self, options: ChannelOptions) -> Result<Channel, String> {
        self.open_client_channel_for(options, false).await
    }

    pub(crate) async fn open_client_channel_for(&self, options: ChannelOptions, lua: bool) -> Result<Channel, String> {
        if self.0.side != Side::Client {
            return Err(String::from("only a client connection can join channels; the server opens them"));
        }
        let mut state = self.0.state.subscribe();
        let _ = state.wait_for(|state| *state != LinkState::Connecting).await;
        let client = self.0.client.get().cloned().ok_or_else(|| {
            self.ending().map(|(_, reason)| format!("the connection is closed: {reason}")).unwrap_or_else(|| String::from("the connection is closed"))
        })?;
        if !lua {
            self.0.rust_requests.lock().insert(options.name.clone());
        }
        let request = shade_net::ChannelRequest {
            name: options.name.clone(),
            direction: options.direction,
            reliability: options.reliability,
            max_message: options.max_message.unwrap_or(0),
            wait: options.wait,
        };
        let result = client.open_channel(request).await;
        if !lua {
            self.0.rust_requests.lock().remove(&options.name);
        }
        let info = result.map_err(|error| format!("could not open channel {}: {}", options.name, error.reason))?;
        self.0.channel(info.id).ok_or_else(|| format!("channel {} closed while it was opening", options.name))
    }

    pub fn close(&self, reason: &str) {
        match self.0.side {
            Side::Server => {
                if let Some(endpoint) = &self.0.endpoint {
                    endpoint.close(reason);
                }
            }
            Side::Client => {
                if let Some(client) = self.0.client.get() {
                    client.close(reason);
                } else if self.state() == LinkState::Connecting {
                    if let Some(task) = self.0.connecting.lock().take() {
                        task.abort();
                    }
                    let bridge = Bridge(Arc::downgrade(&self.0));
                    shade_net::ClientHandler::disconnected(&bridge, CloseCode::Closed, reason);
                }
            }
        }
    }

    pub async fn wait_connected(&self) -> Result<(), String> {
        let mut state = self.0.state.subscribe();
        let _ = state.wait_for(|state| *state != LinkState::Connecting).await;
        match self.state() {
            LinkState::Connected => Ok(()),
            _ => Err(self.ending().map(|(code, reason)| format!("{reason} ({})", code.name())).unwrap_or_else(|| String::from("the connection closed"))),
        }
    }
}

pub fn listen_address(port_or_address: &str, hub: Option<&NetworkHub>) -> String {
    if let Ok(port) = port_or_address.parse::<u16>() {
        let ip = hub.and_then(NetworkHub::local_addr).map(|address| address.ip().to_string()).unwrap_or_else(|| String::from("0.0.0.0"));
        return format!("{ip}:{port}");
    }
    port_or_address.to_string()
}

pub(crate) fn host_with(address: &str, config: ServerConfig, lua: Option<LuaSink>, hub: Option<NetworkHub>) -> io::Result<Connection> {
    match transport::route(address)? {
        Route::Tcp(bind) => {
            let listener = std::net::TcpListener::bind(&bind)?;
            let local = listener.local_addr()?;
            let inner = ConnectionInner::new(Side::Server, false, local.to_string(), Some(local.port()), lua, hub, Some(config));
            let connection = Connection(inner);
            if let Some(endpoint) = connection.endpoint() {
                endpoint.listen(listener)?;
            }
            announce(&connection);
            Ok(connection)
        }
        Route::Custom(transport, rest) => {
            let inner = ConnectionInner::new(Side::Server, false, address.to_string(), None, lua, hub, Some(config));
            let connection = Connection(inner);
            let endpoint = connection.endpoint().cloned().ok_or_else(|| io::Error::other("no endpoint"))?;
            if let Err(error) = transport.listen_connections(&rest, ConnectionAcceptor::new(endpoint.clone())) {
                endpoint.close("Could not listen");
                return Err(error);
            }
            announce(&connection);
            Ok(connection)
        }
    }
}

pub fn host(address: &str, config: ServerConfig) -> io::Result<Connection> {
    host_with(address, config, None, None)
}

pub(crate) fn attach_main(hub: &NetworkHub, config: ServerConfig, lua: Option<LuaSink>) -> Connection {
    let address = hub
        .local_addr()
        .map(|address| address.to_string())
        .or_else(|| hub.address().map(str::to_string))
        .unwrap_or_default();
    let port = hub.local_addr().map(|address| address.port());
    let inner = ConnectionInner::new(Side::Server, true, address, port, lua, Some(hub.clone()), Some(config));
    let connection = Connection(inner);
    if let Some(endpoint) = connection.endpoint() {
        hub.set_connection_acceptor(Some(ConnectionAcceptor::new(endpoint.clone())));
    }
    connection
}

pub(crate) fn announce_main(connection: &Connection) {
    announce(connection);
}

pub fn host_on_hub(hub: &NetworkHub, config: ServerConfig) -> Connection {
    let connection = attach_main(hub, config, None);
    announce(&connection);
    connection
}

pub(crate) fn start_client(address: &str, config: ClientConfig, lua: Option<LuaSink>) -> Connection {
    let inner = ConnectionInner::new(Side::Client, false, address.to_string(), None, lua, None, None);
    let connection = Connection(inner.clone());
    let target = address.to_string();
    let weak = Arc::downgrade(&inner);
    let task = crate::tasks::spawn(async move {
        let timeout = config.connect_timeout;
        let opened = tokio::time::timeout(timeout, transport::open(&target)).await;
        let Some(inner) = weak.upgrade() else {
            return;
        };
        let bridge = Bridge(Arc::downgrade(&inner));
        let stream = match opened {
            Ok(Ok(stream)) => stream,
            Ok(Err(error)) => {
                shade_net::ClientHandler::disconnected(&bridge, CloseCode::Lost, &format!("Could not reach {target}: {error}"));
                return;
            }
            Err(_) => {
                shade_net::ClientHandler::disconnected(&bridge, CloseCode::Timeout, &format!("Could not reach {target} in time"));
                return;
            }
        };
        drop(inner);
        match shade_net::Client::connect(runtime(), stream, config, Arc::new(bridge)).await {
            Ok(client) => {
                let Some(inner) = weak.upgrade() else {
                    client.close("The connection was dropped");
                    return;
                };
                let _ = inner.client.set(client);
                let connected = inner.state.send_if_modified(|state| {
                    if *state == LinkState::Connecting {
                        *state = LinkState::Connected;
                        true
                    } else {
                        false
                    }
                });
                if connected {
                    let connection = Connection(inner.clone());
                    announce(&connection);
                    inner.observe(&ConnectionEvent::Connected);
                    inner.to_lua(LuaEvent::Connected);
                }
            }
            Err(error) => {
                if let Some(inner) = weak.upgrade() {
                    let bridge = Bridge(Arc::downgrade(&inner));
                    shade_net::ClientHandler::disconnected(&bridge, error.code, &error.reason);
                }
            }
        }
    });
    *inner.connecting.lock() = Some(task.abort_handle());
    connection
}

pub async fn connect(address: &str, config: ClientConfig) -> Result<Connection, String> {
    let connection = start_client(address, config, None);
    connection.wait_connected().await?;
    Ok(connection)
}

pub fn shutdown_all(reason: &str, wait: Duration) {
    let open = connections();
    if open.is_empty() {
        return;
    }
    for connection in &open {
        connection.close(reason);
    }
    std::thread::sleep(wait);
}
