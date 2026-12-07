pub mod protocol;
pub mod transport;

use std::collections::HashMap;
use std::io;
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use crossbeam_channel::{Receiver, Sender, unbounded};
use parking_lot::{Mutex, RwLock};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::{mpsc, oneshot, watch};

use crate::tasks::spawn;
use protocol::{Frame, MAX_FRAME_BYTES, PROTOCOL_VERSION};
pub use transport::{ConnectFuture, ConnectionAcceptor, NetworkTransport, TransportReader, TransportStream, TransportWriter, register_transport};

pub type PeerId = u64;
pub const SERVER_PEER: PeerId = 0;
pub const DEFAULT_PORT: u16 = 7777;

const INITIAL_BACKOFF: Duration = Duration::from_millis(250);
const MAX_BACKOFF: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NetworkRole {
    Client,
    Server,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Destination {
    Server,
    Broadcast,
    Peer(PeerId),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DisconnectKind {
    Denied,
    Kicked,
    Lost,
    Closed,
}

impl DisconnectKind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Denied => "Denied",
            Self::Kicked => "Kicked",
            Self::Lost => "Lost",
            Self::Closed => "Closed",
        }
    }
}

#[derive(Debug)]
pub enum NetEvent {
    Request { peer: PeerId, payload: Vec<u8> },
    Connected(PeerId),
    Disconnected { peer: PeerId, was_active: bool, kind: DisconnectKind, reason: String },
    Stream { peer: PeerId, name: String, count: u32, payload: Vec<u8> },
    StreamClosed { peer: PeerId, name: String, reason: String },
}

pub type RawHandler = Arc<dyn Fn(PeerId, &[u8]) + Send + Sync>;
pub type ConnectionSlot = Arc<RwLock<Option<NetworkHub>>>;

pub fn connection_slot(hub: Option<NetworkHub>) -> ConnectionSlot {
    Arc::new(RwLock::new(hub))
}

enum Outgoing {
    Frame(Arc<Vec<u8>>),
    Close,
}

struct Peer {
    sender: mpsc::UnboundedSender<Outgoing>,
    active: bool,
    closing: Option<(DisconnectKind, String)>,
}

struct HubInner {
    role: NetworkRole,
    address: Option<String>,
    events_tx: Sender<NetEvent>,
    events_rx: Receiver<NetEvent>,
    client_tx: Option<mpsc::UnboundedSender<Outgoing>>,
    peers: Mutex<HashMap<PeerId, Peer>>,
    connected: AtomicBool,
    raw_handlers: RwLock<HashMap<String, RawHandler>>,
    shutdown: watch::Sender<bool>,
    local_addr: Mutex<Option<SocketAddr>>,
    next_peer: AtomicU64,
    acceptor: RwLock<Option<ConnectionAcceptor>>,
}

#[derive(Clone)]
pub struct NetworkHub(Arc<HubInner>);

impl NetworkHub {
    fn with_role(role: NetworkRole, address: Option<String>, client_tx: Option<mpsc::UnboundedSender<Outgoing>>) -> Self {
        let (events_tx, events_rx) = unbounded();
        let (shutdown, _) = watch::channel(false);
        Self(Arc::new(HubInner {
            role,
            address,
            events_tx,
            events_rx,
            client_tx,
            peers: Mutex::new(HashMap::new()),
            connected: AtomicBool::new(false),
            raw_handlers: RwLock::new(HashMap::new()),
            shutdown,
            local_addr: Mutex::new(None),
            next_peer: AtomicU64::new(1),
            acceptor: RwLock::new(None),
        }))
    }

    pub fn host(bind: &str) -> io::Result<Self> {
        let address = match transport::route(bind)? {
            transport::Route::Tcp(address) => address,
            transport::Route::Custom(transport, rest) => {
                let hub = Self::with_role(NetworkRole::Server, Some(bind.to_string()), None);
                hub.0.connected.store(true, Ordering::SeqCst);
                transport.listen(&rest, hub.clone())?;
                return Ok(hub);
            }
        };
        let listener = std::net::TcpListener::bind(&address)?;
        listener.set_nonblocking(true)?;
        let hub = Self::with_role(NetworkRole::Server, Some(bind.to_string()), None);
        *hub.0.local_addr.lock() = Some(listener.local_addr()?);
        hub.0.connected.store(true, Ordering::SeqCst);
        let inner = hub.0.clone();
        spawn(async move {
            let mut shutdown = inner.shutdown.subscribe();
            let listener = match TcpListener::from_std(listener) {
                Ok(listener) => listener,
                Err(error) => {
                    bevy::log::error!("network listener failed: {error}");
                    return;
                }
            };
            loop {
                tokio::select! {
                    accepted = listener.accept() => {
                        if let Ok((stream, _)) = accepted {
                            route_stream(inner.clone(), TransportStream::tcp(stream));
                        }
                    }
                    _ = shutdown.changed() => return,
                }
            }
        });
        Ok(hub)
    }

    pub fn connect(address: impl Into<String>) -> Self {
        Self::connect_with(address, Vec::new())
    }

    pub fn connect_with(address: impl Into<String>, hello: Vec<u8>) -> Self {
        let address = address.into();
        let (client_tx, client_rx) = mpsc::unbounded_channel();
        let hub = Self::with_role(NetworkRole::Client, Some(address.clone()), Some(client_tx));
        spawn(client_loop(hub.0.clone(), address, hello, client_rx));
        hub
    }

    pub fn accept_stream(&self, stream: TransportStream) -> Result<(), String> {
        if self.0.role != NetworkRole::Server {
            return Err(String::from("only a server can accept connections"));
        }
        if *self.0.shutdown.borrow() {
            return Err(String::from("the server is shut down"));
        }
        route_stream(self.0.clone(), stream);
        Ok(())
    }

    pub fn set_connection_acceptor(&self, acceptor: Option<ConnectionAcceptor>) {
        *self.0.acceptor.write() = acceptor;
    }

    pub fn detach_connection_endpoint(&self, endpoint: &shade_net::Endpoint) {
        let mut acceptor = self.0.acceptor.write();
        if acceptor.as_ref().is_some_and(|existing| existing.endpoint().same(endpoint)) {
            *acceptor = None;
        }
    }

    pub fn connection_acceptor(&self) -> Option<ConnectionAcceptor> {
        self.0.acceptor.read().clone().filter(ConnectionAcceptor::is_open)
    }

    pub fn same(&self, other: &NetworkHub) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }

    pub fn role(&self) -> NetworkRole {
        self.0.role
    }

    pub fn address(&self) -> Option<&str> {
        self.0.address.as_deref()
    }

    pub fn is_connected(&self) -> bool {
        self.0.connected.load(Ordering::SeqCst)
    }

    pub fn local_addr(&self) -> Option<SocketAddr> {
        *self.0.local_addr.lock()
    }

    pub fn peers(&self) -> Vec<PeerId> {
        let mut peers: Vec<PeerId> =
            self.0.peers.lock().iter().filter(|(_, peer)| peer.active).map(|(id, _)| *id).collect();
        peers.sort_unstable();
        peers
    }

    pub fn is_active(&self, peer: PeerId) -> bool {
        self.0.peers.lock().get(&peer).is_some_and(|peer| peer.active)
    }

    pub fn is_pending(&self, peer: PeerId) -> bool {
        self.0.peers.lock().get(&peer).is_some_and(|peer| !peer.active && peer.closing.is_none())
    }

    pub fn accept(&self, peer: PeerId) -> bool {
        let mut peers = self.0.peers.lock();
        let Some(entry) = peers.get_mut(&peer).filter(|entry| !entry.active && entry.closing.is_none()) else {
            return false;
        };
        entry.active = true;
        entry.sender.send(Outgoing::Frame(Arc::new(protocol::encode_welcome(peer)))).is_ok()
    }

    pub fn deny(&self, peer: PeerId, reason: &str) -> bool {
        self.close_peer(peer, DisconnectKind::Denied, reason, |entry| !entry.active, protocol::encode_denied(reason))
    }

    pub fn kick(&self, peer: PeerId, reason: &str) -> bool {
        self.close_peer(peer, DisconnectKind::Kicked, reason, |entry| entry.active, protocol::encode_kicked(reason))
    }

    fn close_peer(&self, peer: PeerId, kind: DisconnectKind, reason: &str, allowed: impl Fn(&Peer) -> bool, frame: Vec<u8>) -> bool {
        let mut peers = self.0.peers.lock();
        let Some(entry) = peers.get_mut(&peer).filter(|entry| entry.closing.is_none() && allowed(entry)) else {
            return false;
        };
        entry.closing = Some((kind, reason.to_string()));
        let _ = entry.sender.send(Outgoing::Frame(Arc::new(frame)));
        let _ = entry.sender.send(Outgoing::Close);
        true
    }

    pub fn send_bytes(&self, destination: Destination, frame: Arc<Vec<u8>>) -> Result<(), String> {
        match (self.0.role, destination) {
            (NetworkRole::Client, Destination::Server) => self
                .0
                .client_tx
                .as_ref()
                .ok_or_else(|| "client has no connection".to_string())?
                .send(Outgoing::Frame(frame))
                .map_err(|_| "connection closed".to_string()),
            (NetworkRole::Server, Destination::Broadcast) => {
                for peer in self.0.peers.lock().values().filter(|peer| peer.active && peer.closing.is_none()) {
                    let _ = peer.sender.send(Outgoing::Frame(frame.clone()));
                }
                Ok(())
            }
            (NetworkRole::Server, Destination::Peer(id)) => {
                let peers = self.0.peers.lock();
                let peer = peers
                    .get(&id)
                    .filter(|peer| peer.active && peer.closing.is_none())
                    .ok_or_else(|| format!("client {id} is not connected"))?;
                peer.sender.send(Outgoing::Frame(frame)).map_err(|_| format!("client {id} is not connected"))
            }
            (role, destination) => Err(format!("a {role:?} cannot send to {destination:?}")),
        }
    }

    pub fn send_raw(&self, channel: &str, payload: &[u8], destination: Destination) -> Result<(), String> {
        self.send_bytes(destination, Arc::new(protocol::encode_raw(channel, payload)))
    }

    pub fn on_raw(&self, channel: impl Into<String>, handler: impl Fn(PeerId, &[u8]) + Send + Sync + 'static) {
        self.0.raw_handlers.write().insert(channel.into(), Arc::new(handler));
    }

    pub fn remove_raw(&self, channel: &str) {
        self.0.raw_handlers.write().remove(channel);
    }

    pub fn drain_events(&self) -> Vec<NetEvent> {
        self.0.events_rx.try_iter().collect()
    }

    pub fn shutdown(&self) {
        let _ = self.0.shutdown.send(true);
        self.0.connected.store(false, Ordering::SeqCst);
    }
}

fn emit(inner: &HubInner, event: NetEvent) {
    let _ = inner.events_tx.send(event);
}

async fn read_body(reader: &mut (impl AsyncRead + Unpin)) -> Option<Frame> {
    let mut header = [0u8; 4];
    reader.read_exact(&mut header).await.ok()?;
    let length = u32::from_le_bytes(header) as usize;
    if length > MAX_FRAME_BYTES {
        return None;
    }
    let mut body = vec![0u8; length];
    reader.read_exact(&mut body).await.ok()?;
    protocol::decode(&body).ok()
}

fn dispatch_shared(inner: &HubInner, peer: PeerId, frame: Frame) {
    match frame {
        Frame::Stream { name, count, payload } => emit(inner, NetEvent::Stream { peer, name, count, payload }),
        Frame::StreamClosed { name, reason } if inner.role == NetworkRole::Client => emit(inner, NetEvent::StreamClosed { peer, name, reason }),
        Frame::Raw { channel, payload } => {
            let handler = inner.raw_handlers.read().get(&channel).cloned();
            if let Some(handler) = handler {
                handler(peer, &payload);
            }
        }
        _ => {}
    }
}

async fn read_from_client(inner: Arc<HubInner>, mut reader: TransportReader, peer: PeerId) {
    match read_body(&mut reader).await {
        Some(Frame::Hello { version, payload }) if version == PROTOCOL_VERSION => {
            emit(&inner, NetEvent::Request { peer, payload });
        }
        _ => return,
    }
    while let Some(frame) = read_body(&mut reader).await {
        let active = inner.peers.lock().get(&peer).is_some_and(|entry| entry.active && entry.closing.is_none());
        if active {
            dispatch_shared(&inner, peer, frame);
        }
    }
}

const SNIFF_TIMEOUT: Duration = Duration::from_secs(10);

fn route_stream(inner: Arc<HubInner>, stream: TransportStream) {
    spawn(async move {
        match shade_net::sniff(stream, SNIFF_TIMEOUT).await {
            Ok(shade_net::Sniffed::Connection(stream)) => {
                let acceptor = inner.acceptor.read().clone().filter(ConnectionAcceptor::is_open);
                match acceptor {
                    Some(acceptor) => {
                        let _ = acceptor.accept(stream);
                    }
                    None => {
                        shade_net::refuse_stream(
                            stream,
                            shade_net::CloseCode::NotHosting,
                            "The server has not called ConnectionService:Connect() yet",
                        )
                        .await
                    }
                }
            }
            Ok(shade_net::Sniffed::Other(stream)) => accept_peer(inner, stream),
            Err(_) => {}
        }
    });
}

fn accept_peer(inner: Arc<HubInner>, stream: TransportStream) {
    let peer = inner.next_peer.fetch_add(1, Ordering::SeqCst);
    let (sender, mut receiver) = mpsc::unbounded_channel::<Outgoing>();
    inner.peers.lock().insert(peer, Peer { sender, active: false, closing: None });
    spawn(async move {
        let TransportStream { reader, mut writer, .. } = stream;
        let mut shutdown = inner.shutdown.subscribe();
        let mut reading = spawn(read_from_client(inner.clone(), reader, peer));
        loop {
            tokio::select! {
                message = receiver.recv() => match message {
                    Some(Outgoing::Frame(bytes)) => if writer.write_all(&bytes).await.is_err() { break },
                    Some(Outgoing::Close) | None => {
                        let _ = writer.flush().await;
                        let _ = writer.shutdown().await;
                        break;
                    }
                },
                _ = &mut reading => break,
                _ = shutdown.changed() => break,
            }
        }
        reading.abort();
        let removed = inner.peers.lock().remove(&peer);
        let (was_active, kind, reason) = match removed {
            Some(Peer { active, closing: Some((kind, reason)), .. }) => (active, kind, reason),
            Some(Peer { active, .. }) => (active, DisconnectKind::Lost, String::from("Connection lost")),
            None => (false, DisconnectKind::Lost, String::from("Connection lost")),
        };
        emit(&inner, NetEvent::Disconnected { peer, was_active, kind, reason });
    });
}

async fn read_from_server(
    inner: Arc<HubInner>,
    mut reader: TransportReader,
    welcomed: oneshot::Sender<()>,
    ended: Arc<Mutex<Option<(DisconnectKind, String)>>>,
) {
    let mut welcomed = Some(welcomed);
    while let Some(frame) = read_body(&mut reader).await {
        match frame {
            Frame::Welcome { .. } => {
                if let Some(welcomed) = welcomed.take() {
                    inner.connected.store(true, Ordering::SeqCst);
                    emit(&inner, NetEvent::Connected(SERVER_PEER));
                    let _ = welcomed.send(());
                }
            }
            Frame::Denied { reason } => {
                *ended.lock() = Some((DisconnectKind::Denied, reason));
                return;
            }
            Frame::Kicked { reason } => {
                *ended.lock() = Some((DisconnectKind::Kicked, reason));
                return;
            }
            other if welcomed.is_none() => dispatch_shared(&inner, SERVER_PEER, other),
            _ => {}
        }
    }
}

async fn client_loop(
    inner: Arc<HubInner>,
    address: String,
    hello: Vec<u8>,
    mut outgoing: mpsc::UnboundedReceiver<Outgoing>,
) {
    let mut shutdown = inner.shutdown.subscribe();
    let mut backoff = INITIAL_BACKOFF;
    loop {
        if *shutdown.borrow() {
            return;
        }
        let attempt = tokio::select! {
            result = transport::open(&address) => result,
            _ = shutdown.changed() => return,
        };
        if let Ok(stream) = attempt {
            backoff = INITIAL_BACKOFF;
            let TransportStream { reader, mut writer, .. } = stream;
            if writer.write_all(&protocol::encode_hello(&hello)).await.is_err() {
                continue;
            }
            let (welcomed_tx, mut welcomed_rx) = oneshot::channel();
            let ended = Arc::new(Mutex::new(None));
            let mut reading = spawn(read_from_server(inner.clone(), reader, welcomed_tx, ended.clone()));
            let mut welcomed = false;
            let closed_by_owner = loop {
                tokio::select! {
                    result = &mut welcomed_rx, if !welcomed => {
                        if result.is_err() { break false }
                        welcomed = true;
                    }
                    message = outgoing.recv(), if welcomed => match message {
                        Some(Outgoing::Frame(bytes)) => if writer.write_all(&bytes).await.is_err() { break false },
                        Some(Outgoing::Close) | None => break true,
                    },
                    _ = &mut reading => break false,
                    _ = shutdown.changed() => break true,
                }
            };
            reading.abort();
            let was_active = inner.connected.swap(false, Ordering::SeqCst);
            let ending = ended.lock().take();
            let (kind, reason) = match (&ending, closed_by_owner) {
                (Some((kind, reason)), _) => (*kind, reason.clone()),
                (None, true) => (DisconnectKind::Closed, String::from("Disconnected")),
                (None, false) => (DisconnectKind::Lost, String::from("Connection lost")),
            };
            emit(&inner, NetEvent::Disconnected { peer: SERVER_PEER, was_active, kind, reason });
            if closed_by_owner || ending.is_some() {
                return;
            }
        }
        tokio::select! {
            _ = tokio::time::sleep(backoff) => {}
            _ = shutdown.changed() => return,
        }
        backoff = (backoff * 2).min(MAX_BACKOFF);
    }
}
