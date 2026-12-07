use std::collections::HashMap;
use std::fmt;
use std::io;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use tokio::io::{AsyncWriteExt, BufReader, BufWriter};
use tokio::runtime::Handle;
use tokio::sync::{mpsc, oneshot, watch};

use crate::codes::{ChannelCode, ChannelDirection, CloseCode, Reliability};
use crate::frame::{self, Frame, read_body};
use crate::server::{ChannelInfo, SendError};
use crate::stream::{TransportReader, TransportStream, TransportWriter};
use crate::{ChannelId, ClientId, MAGIC, MIN_PROTOCOL_VERSION, PROTOCOL_VERSION};

const WRITE_BATCH: usize = 256;
const ANSWER_GRACE: Duration = Duration::from_secs(10);

#[derive(Clone, Debug)]
pub struct ClientConfig {
    pub data: Vec<u8>,
    pub connect_timeout: Duration,
    pub send_queue_limit: usize,
    pub unreliable_limit: usize,
    pub max_frame: usize,
}

impl Default for ClientConfig {
    fn default() -> Self {
        Self {
            data: Vec::new(),
            connect_timeout: Duration::from_secs(10),
            send_queue_limit: 8 * 1024 * 1024,
            unreliable_limit: 256 * 1024,
            max_frame: 16 * 1024 * 1024 + 64,
        }
    }
}

pub trait ClientHandler: Send + Sync + 'static {
    fn channel_opened(&self, _info: &ChannelInfo) {}
    fn message(&self, _channel: ChannelId, _payload: Vec<u8>) {}
    fn channel_closed(&self, _channel: ChannelId, _code: ChannelCode, _reason: &str) {}
    fn disconnected(&self, _code: CloseCode, _reason: &str) {}
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConnectError {
    pub code: CloseCode,
    pub reason: String,
}

impl fmt::Display for ConnectError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} ({})", self.reason, self.code.name())
    }
}

impl std::error::Error for ConnectError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChannelError {
    pub code: ChannelCode,
    pub reason: String,
}

impl fmt::Display for ChannelError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} ({})", self.reason, self.code.name())
    }
}

impl std::error::Error for ChannelError {}

#[derive(Clone, Debug)]
pub struct ChannelRequest {
    pub name: String,
    pub direction: Option<ChannelDirection>,
    pub reliability: Option<Reliability>,
    pub max_message: usize,
    pub wait: Duration,
}

impl ChannelRequest {
    pub fn new(name: impl Into<String>) -> Self {
        Self { name: name.into(), direction: None, reliability: None, max_message: 0, wait: Duration::from_secs(10) }
    }
}

enum Out {
    Frame(Arc<[u8]>),
    Close,
    ReaderEnded,
}

#[derive(Debug, Clone, Copy)]
pub struct Welcome {
    pub version: u32,
    pub client_id: ClientId,
    pub max_frame: usize,
    pub max_channels: usize,
    pub ping_interval: Duration,
    pub timeout: Duration,
}

type Answer = (String, oneshot::Sender<Result<ChannelInfo, ChannelError>>);

#[derive(Default)]
struct ClientState {
    connected: bool,
    channels: HashMap<ChannelId, ChannelInfo>,
    pending: HashMap<u64, Answer>,
    next_request: u64,
    closing: Option<(CloseCode, String)>,
    ended: Option<(CloseCode, String)>,
}

struct ClientInner {
    handler: Arc<dyn ClientHandler>,
    config: ClientConfig,
    welcome: Welcome,
    tx: mpsc::UnboundedSender<Out>,
    queued: AtomicUsize,
    state: Mutex<ClientState>,
    rtt_micros: AtomicU64,
    started: Instant,
    last_received: AtomicU64,
    done: watch::Sender<bool>,
}

#[derive(Clone)]
pub struct Client(Arc<ClientInner>);

impl fmt::Debug for Client {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Client").field("id", &self.id()).field("connected", &self.is_connected()).finish()
    }
}

fn lost(error: io::Error) -> ConnectError {
    ConnectError { code: CloseCode::Lost, reason: error.to_string() }
}

impl ClientInner {
    fn enqueue(&self, frame: Vec<u8>) {
        let frame: Arc<[u8]> = frame.into();
        self.queued.fetch_add(frame.len(), Ordering::Relaxed);
        let _ = self.tx.send(Out::Frame(frame));
    }

    fn close(&self, code: CloseCode, reason: &str) -> bool {
        {
            let mut state = self.state.lock();
            if !state.connected || state.closing.is_some() {
                return false;
            }
            state.closing = Some((code, reason.to_string()));
        }
        self.enqueue(frame::encode(&Frame::Close { code: code.code(), reason: reason.to_string() }));
        let _ = self.tx.send(Out::Close);
        true
    }

    fn finish(&self) {
        let (code, reason, pending, channels) = {
            let mut state = self.state.lock();
            if !state.connected {
                return;
            }
            state.connected = false;
            let (code, reason) = state
                .closing
                .clone()
                .or_else(|| state.ended.clone())
                .unwrap_or((CloseCode::Lost, String::from("Connection lost")));
            let pending: Vec<Answer> = state.pending.drain().map(|(_, answer)| answer).collect();
            let mut channels: Vec<ChannelId> = state.channels.drain().map(|(id, _)| id).collect();
            channels.sort_unstable();
            (code, reason, pending, channels)
        };
        for (_, answer) in pending {
            let _ = answer.send(Err(ChannelError { code: ChannelCode::ConnectionClosed, reason: reason.clone() }));
        }
        for channel in channels {
            self.handler.channel_closed(channel, ChannelCode::ConnectionClosed, &reason);
        }
        self.handler.disconnected(code, &reason);
        let _ = self.done.send(true);
    }
}

impl Client {
    pub async fn connect(runtime: Handle, stream: TransportStream, config: ClientConfig, handler: Arc<dyn ClientHandler>) -> Result<Client, ConnectError> {
        let TransportStream { reader, writer, .. } = stream;
        let mut reader = BufReader::new(reader);
        let mut writer = BufWriter::new(writer);
        let max_frame = config.max_frame;
        let hello = frame::encode(&Frame::Hello { max_version: PROTOCOL_VERSION, min_version: MIN_PROTOCOL_VERSION, data: config.data.clone() });
        let handshake = async {
            writer.write_all(&MAGIC).await.map_err(lost)?;
            writer.write_all(&hello).await.map_err(lost)?;
            writer.flush().await.map_err(lost)?;
            loop {
                let body = read_body(&mut reader, max_frame).await.map_err(lost)?;
                let frame = frame::decode(body).map_err(|error| ConnectError { code: CloseCode::ProtocolError, reason: error.0 })?;
                match frame {
                    Frame::Welcome { version, client_id, max_frame, max_channels, ping_interval_ms, timeout_ms } => {
                        if !(MIN_PROTOCOL_VERSION..=PROTOCOL_VERSION).contains(&version) {
                            return Err(ConnectError { code: CloseCode::VersionMismatch, reason: format!("the server chose protocol version {version}") });
                        }
                        return Ok(Welcome {
                            version,
                            client_id,
                            max_frame: max_frame as usize,
                            max_channels: max_channels as usize,
                            ping_interval: Duration::from_millis(ping_interval_ms.max(100) as u64),
                            timeout: Duration::from_millis(timeout_ms.max(1000) as u64),
                        });
                    }
                    Frame::Close { code, reason } => return Err(ConnectError { code: CloseCode::from_u32(code), reason }),
                    Frame::Ping { .. } | Frame::Pong { .. } | Frame::Unknown { .. } => {}
                    _ => return Err(ConnectError { code: CloseCode::ProtocolError, reason: String::from("the server sent a frame before WELCOME") }),
                }
            }
        };
        let welcome = match tokio::time::timeout(config.connect_timeout, handshake).await {
            Ok(result) => result?,
            Err(_) => return Err(ConnectError { code: CloseCode::Timeout, reason: String::from("The server did not answer in time") }),
        };
        let (tx, rx) = mpsc::unbounded_channel();
        let (done, _) = watch::channel(false);
        let inner = Arc::new(ClientInner {
            handler,
            config,
            welcome,
            tx: tx.clone(),
            queued: AtomicUsize::new(0),
            state: Mutex::new(ClientState { connected: true, next_request: 1, ..ClientState::default() }),
            rtt_micros: AtomicU64::new(0),
            started: Instant::now(),
            last_received: AtomicU64::new(0),
            done,
        });
        let reading = runtime.spawn(read_loop(inner.clone(), reader, tx));
        let writing = inner.clone();
        runtime.spawn(async move {
            write_loop(&writing, writer, rx).await;
            reading.abort();
            writing.finish();
        });
        Ok(Client(inner))
    }

    pub fn welcome(&self) -> Welcome {
        self.0.welcome
    }

    pub fn id(&self) -> ClientId {
        self.0.welcome.client_id
    }

    pub fn is_connected(&self) -> bool {
        let state = self.0.state.lock();
        state.connected && state.closing.is_none()
    }

    pub fn rtt(&self) -> Option<Duration> {
        let micros = self.0.rtt_micros.load(Ordering::Relaxed);
        (micros > 0).then(|| Duration::from_micros(micros))
    }

    pub fn queued(&self) -> usize {
        self.0.queued.load(Ordering::Relaxed)
    }

    pub fn same(&self, other: &Client) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }

    pub fn closed_signal(&self) -> watch::Receiver<bool> {
        self.0.done.subscribe()
    }

    pub async fn wait_closed(&self) {
        let mut done = self.0.done.subscribe();
        let _ = done.wait_for(|done| *done).await;
    }

    pub fn channel(&self, channel: ChannelId) -> Option<ChannelInfo> {
        self.0.state.lock().channels.get(&channel).cloned()
    }

    pub fn channel_named(&self, name: &str) -> Option<ChannelInfo> {
        self.0.state.lock().channels.values().find(|info| info.name == name).cloned()
    }

    pub fn channels(&self) -> Vec<ChannelInfo> {
        let mut channels: Vec<ChannelInfo> = self.0.state.lock().channels.values().cloned().collect();
        channels.sort_by_key(|info| info.id);
        channels
    }

    pub async fn open_channel(&self, request: ChannelRequest) -> Result<ChannelInfo, ChannelError> {
        if request.name.is_empty() || request.name.len() > frame::MAX_NAME {
            return Err(ChannelError { code: ChannelCode::NotFound, reason: String::from("channel names must be 1 to 128 bytes long") });
        }
        let (answer, answered) = oneshot::channel();
        let wait = request.wait.min(crate::server::MAX_OPEN_WAIT);
        let id = {
            let mut state = self.0.state.lock();
            if !state.connected || state.closing.is_some() {
                return Err(ChannelError { code: ChannelCode::ConnectionClosed, reason: String::from("the connection is closed") });
            }
            let id = state.next_request;
            state.next_request += 1;
            state.pending.insert(id, (request.name.clone(), answer));
            id
        };
        self.0.enqueue(frame::encode(&Frame::Open {
            request: id,
            name: request.name.clone(),
            direction: request.direction,
            reliability: request.reliability,
            max_message: request.max_message.min(u32::MAX as usize) as u32,
            wait_ms: wait.as_millis() as u32,
        }));
        match tokio::time::timeout(wait + ANSWER_GRACE, answered).await {
            Ok(Ok(result)) => result,
            Ok(Err(_)) => Err(ChannelError { code: ChannelCode::ConnectionClosed, reason: String::from("the connection closed") }),
            Err(_) => {
                self.0.state.lock().pending.remove(&id);
                Err(ChannelError { code: ChannelCode::NotFound, reason: format!("the server did not answer the request for channel {}", request.name) })
            }
        }
    }

    pub fn send(&self, channel: ChannelId, payload: &[u8]) -> Result<bool, SendError> {
        let frame: Arc<[u8]> = {
            let state = self.0.state.lock();
            if !state.connected || state.closing.is_some() {
                return Err(SendError::Closed);
            }
            let info = state.channels.get(&channel).ok_or(SendError::NoChannel)?;
            if !info.direction.client_sends() {
                return Err(SendError::WrongDirection(info.direction));
            }
            if payload.len() > info.max_message {
                return Err(SendError::TooLarge { size: payload.len(), limit: info.max_message });
            }
            let queued = self.0.queued.load(Ordering::Relaxed);
            if info.reliability == Reliability::Unreliable && queued > self.0.config.unreliable_limit {
                return Ok(false);
            }
            let frame = frame::encode_data(channel, payload);
            if queued + frame.len() > self.0.config.send_queue_limit {
                return Err(SendError::Congested);
            }
            frame.into()
        };
        self.0.queued.fetch_add(frame.len(), Ordering::Relaxed);
        self.0.tx.send(Out::Frame(frame)).map(|_| true).map_err(|_| SendError::Closed)
    }

    pub fn leave(&self, channel: ChannelId, reason: &str) -> bool {
        let removed = {
            let mut state = self.0.state.lock();
            state.connected && state.channels.remove(&channel).is_some()
        };
        if removed {
            self.0.enqueue(frame::encode(&Frame::Leave { channel, reason: reason.to_string() }));
        }
        removed
    }

    pub fn close(&self, reason: &str) -> bool {
        self.0.close(CloseCode::Closed, reason)
    }
}

async fn write_loop(inner: &Arc<ClientInner>, mut writer: BufWriter<TransportWriter>, mut rx: mpsc::UnboundedReceiver<Out>) {
    let mut ticker = tokio::time::interval(inner.welcome.ping_interval.min(Duration::from_secs(1)).max(Duration::from_millis(50)));
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut last_ping = Instant::now();
    loop {
        tokio::select! {
            message = rx.recv() => {
                let mut next = message;
                let mut batch = 0;
                loop {
                    match next {
                        Some(Out::Frame(frame)) => {
                            inner.queued.fetch_sub(frame.len(), Ordering::Relaxed);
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
                let now_ms = inner.started.elapsed().as_millis() as u64;
                let silent = now_ms.saturating_sub(inner.last_received.load(Ordering::Relaxed));
                if silent > inner.welcome.timeout.as_millis() as u64 {
                    inner.close(CloseCode::Timeout, "The server stopped responding");
                    continue;
                }
                if last_ping.elapsed() >= inner.welcome.ping_interval {
                    last_ping = Instant::now();
                    let ping = frame::encode(&Frame::Ping { nonce: now_ms });
                    if writer.write_all(&ping).await.is_err() || writer.flush().await.is_err() {
                        return;
                    }
                }
            }
        }
    }
}

async fn read_loop(inner: Arc<ClientInner>, mut reader: BufReader<TransportReader>, tx: mpsc::UnboundedSender<Out>) {
    let max_frame = inner.welcome.max_frame.max(1024).min(inner.config.max_frame);
    loop {
        let body = match read_body(&mut reader, max_frame).await {
            Ok(body) => body,
            Err(error) => {
                if error.kind() == io::ErrorKind::InvalidData {
                    inner.close(CloseCode::ProtocolError, &error.to_string());
                }
                break;
            }
        };
        inner.last_received.store(inner.started.elapsed().as_millis() as u64, Ordering::Relaxed);
        let frame = match frame::decode(body) {
            Ok(frame) => frame,
            Err(error) => {
                inner.close(CloseCode::ProtocolError, &error.0);
                break;
            }
        };
        match frame {
            Frame::Close { code, reason } => {
                inner.state.lock().ended = Some((CloseCode::from_u32(code), reason));
                break;
            }
            Frame::Ping { nonce } => inner.enqueue(frame::encode(&Frame::Pong { nonce })),
            Frame::Pong { nonce } => {
                let now = inner.started.elapsed().as_micros() as u64;
                inner.rtt_micros.store(now.saturating_sub(nonce.saturating_mul(1000)).max(1), Ordering::Relaxed);
            }
            Frame::Opened { request, channel, direction, reliability, max_message } => {
                let opened = {
                    let mut state = inner.state.lock();
                    state.pending.remove(&request).map(|(name, answer)| {
                        let info = ChannelInfo { id: channel, name, direction, reliability, max_message: max_message as usize };
                        state.channels.insert(channel, info.clone());
                        (info, answer)
                    })
                };
                let Some((info, answer)) = opened else {
                    inner.enqueue(frame::encode(&Frame::Leave { channel, reason: String::from("No longer wanted") }));
                    continue;
                };
                if answer.is_closed() {
                    inner.state.lock().channels.remove(&channel);
                    inner.enqueue(frame::encode(&Frame::Leave { channel, reason: String::from("No longer wanted") }));
                    continue;
                }
                inner.handler.channel_opened(&info);
                let _ = answer.send(Ok(info));
            }
            Frame::Reject { request, code, reason } => {
                let answer = inner.state.lock().pending.remove(&request);
                if let Some((_, answer)) = answer {
                    let _ = answer.send(Err(ChannelError { code: ChannelCode::from_u32(code), reason }));
                }
            }
            Frame::Shut { channel, code, reason } => {
                let removed = inner.state.lock().channels.remove(&channel).is_some();
                if removed {
                    inner.handler.channel_closed(channel, ChannelCode::from_u32(code), &reason);
                }
            }
            Frame::Data { channel, payload } => {
                let deliver = inner.state.lock().channels.get(&channel).is_some_and(|info| info.direction.server_sends());
                if deliver {
                    inner.handler.message(channel, payload);
                }
            }
            Frame::Unknown { .. } => {}
            _ => {
                inner.close(CloseCode::ProtocolError, "The server sent a frame only clients send");
                break;
            }
        }
    }
    let _ = tx.send(Out::ReaderEnded);
}
