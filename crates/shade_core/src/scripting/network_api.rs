use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use mlua::{AnyUserData, Error, IntoLua, Lua, MetaMethod, MultiValue, Table, UserData, UserDataFields, UserDataMethods, Value};
use parking_lot::Mutex;

use super::signal_api::LuaSignal;
use crate::datatypes::{CFrame, Color3, Vector3};
use crate::enums::{STREAM_MODE, StreamMode, ShadeEnum, registry};
use crate::extension::attach_network_extensions;
use crate::instance::{Instance, NetworkingService};
use crate::net::protocol::{ByteReader, ByteWriter, ProtocolError, encode_stream, encode_stream_closed};
use crate::net::{ConnectionSlot, Destination, DisconnectKind, NetEvent, NetworkHub, NetworkRole, PeerId};
use crate::signal::{GameBindableInput, SignalArgs};

pub const DEFAULT_BUFFER_SIZE: usize = 4096;
const MAX_DEPTH: usize = 32;
const MAX_UNROUTED_PER_STREAM: usize = 256;
const MAX_OFFLINE_BUFFER: usize = 16 * 1024 * 1024;
const STARTUP_GRACE: Duration = Duration::from_millis(500);
const MAX_MESSAGE_VALUES: u32 = 256;
const APPROVAL_TIMEOUT: Duration = Duration::from_secs(30);

const TAG_NIL: u8 = 0;
const TAG_BOOL: u8 = 1;
const TAG_NUMBER: u8 = 2;
const TAG_STRING: u8 = 3;
const TAG_BUFFER: u8 = 4;
const TAG_VECTOR3: u8 = 5;
const TAG_CFRAME: u8 = 6;
const TAG_TABLE: u8 = 7;
const TAG_ENUM: u8 = 8;
const TAG_ASSET: u8 = 9;
const TAG_COLOR3: u8 = 10;

pub fn encode_value(writer: &mut ByteWriter, value: &Value, depth: usize) -> mlua::Result<()> {
    if depth > MAX_DEPTH {
        return Err(Error::runtime("network value is nested too deeply"));
    }
    match value {
        Value::Nil => writer.u8(TAG_NIL),
        Value::Boolean(value) => {
            writer.u8(TAG_BOOL);
            writer.u8(*value as u8);
        }
        Value::Integer(value) => {
            writer.u8(TAG_NUMBER);
            writer.f64(*value as f64);
        }
        Value::Number(value) => {
            writer.u8(TAG_NUMBER);
            writer.f64(*value);
        }
        Value::String(value) => {
            writer.u8(TAG_STRING);
            writer.bytes(&value.as_bytes());
        }
        Value::Buffer(buffer) => {
            writer.u8(TAG_BUFFER);
            writer.bytes(&buffer.to_vec());
        }
        Value::Table(table) => {
            let pairs: Vec<(Value, Value)> = super::unproxy(table).pairs::<Value, Value>().collect::<mlua::Result<_>>()?;
            writer.u8(TAG_TABLE);
            writer.u32(pairs.len() as u32);
            for (key, value) in &pairs {
                encode_value(writer, key, depth + 1)?;
                encode_value(writer, value, depth + 1)?;
            }
        }
        Value::UserData(userdata) => encode_userdata(writer, userdata)?,
        other => return Err(Error::runtime(format!("cannot send a {} over the network", other.type_name()))),
    }
    Ok(())
}

fn encode_userdata(writer: &mut ByteWriter, userdata: &AnyUserData) -> mlua::Result<()> {
    if let Ok(vector) = userdata.borrow::<Vector3>() {
        writer.u8(TAG_VECTOR3);
        for component in [vector.x, vector.y, vector.z] {
            writer.f32(component);
        }
        return Ok(());
    }
    if let Ok(cframe) = userdata.borrow::<CFrame>() {
        writer.u8(TAG_CFRAME);
        for component in cframe.components() {
            writer.f32(component);
        }
        return Ok(());
    }
    if let Ok(color) = userdata.borrow::<Color3>() {
        writer.u8(TAG_COLOR3);
        for component in [color.r, color.g, color.b] {
            writer.f32(component);
        }
        return Ok(());
    }
    if let Ok(asset) = userdata.borrow::<super::asset_api::LuaAsset>() {
        writer.u8(TAG_ASSET);
        writer.string(asset.0.id());
        writer.string(asset.0.kind().name());
        writer.bytes(&asset.0.bytes()[..]);
        return Ok(());
    }
    if let Ok(item) = userdata.borrow::<super::enum_api::LuaEnumItem>().map(|item| item.0) {
        writer.u8(TAG_ENUM);
        writer.string(item.enum_type().name);
        writer.u32(item.value());
        return Ok(());
    }
    let type_name = userdata.type_name().ok().map(|name| name.to_string_lossy()).unwrap_or_else(|| "userdata".into());
    Err(Error::runtime(format!("cannot send a {type_name} over the network; only data types are allowed")))
}

fn protocol_error(error: ProtocolError) -> Error {
    Error::runtime(format!("malformed network data: {error}"))
}

pub fn decode_value(lua: &Lua, reader: &mut ByteReader, depth: usize) -> mlua::Result<Value> {
    if depth > MAX_DEPTH {
        return Err(Error::runtime("network value is nested too deeply"));
    }
    Ok(match reader.u8().map_err(protocol_error)? {
        TAG_NIL => Value::Nil,
        TAG_BOOL => Value::Boolean(reader.u8().map_err(protocol_error)? != 0),
        TAG_NUMBER => Value::Number(reader.f64().map_err(protocol_error)?),
        TAG_STRING => Value::String(lua.create_string(reader.bytes().map_err(protocol_error)?)?),
        TAG_BUFFER => Value::Buffer(lua.create_buffer(reader.bytes().map_err(protocol_error)?)?),
        TAG_VECTOR3 => {
            let mut components = [0.0f32; 3];
            for component in &mut components {
                *component = reader.f32().map_err(protocol_error)?;
            }
            Value::UserData(lua.create_userdata(Vector3::new(components[0], components[1], components[2]))?)
        }
        TAG_CFRAME => {
            let mut components = [0.0f32; 12];
            for component in &mut components {
                *component = reader.f32().map_err(protocol_error)?;
            }
            Value::UserData(lua.create_userdata(CFrame::from_array(components))?)
        }
        TAG_TABLE => {
            let count = reader.u32().map_err(protocol_error)? as usize;
            let table = lua.create_table()?;
            for _ in 0..count {
                let key = decode_value(lua, reader, depth + 1)?;
                let value = decode_value(lua, reader, depth + 1)?;
                if !key.is_nil() {
                    table.raw_set(key, value)?;
                }
            }
            Value::Table(table)
        }
        TAG_ENUM => {
            let enum_name = reader.string().map_err(protocol_error)?;
            let value = reader.u32().map_err(protocol_error)?;
            match registry().get(&enum_name).and_then(|descriptor| descriptor.item_by_value(value)) {
                Some(item) => item.into_lua(lua)?,
                None => Value::Nil,
            }
        }
        TAG_COLOR3 => {
            let (r, g, b) = (
                reader.f32().map_err(protocol_error)?,
                reader.f32().map_err(protocol_error)?,
                reader.f32().map_err(protocol_error)?,
            );
            Value::UserData(lua.create_userdata(Color3::new(r, g, b))?)
        }
        TAG_ASSET => {
            let id = reader.string().map_err(protocol_error)?;
            let kind = reader.string().map_err(protocol_error)?;
            let bytes = reader.bytes().map_err(protocol_error)?.to_vec();
            let kind = crate::assets::AssetKind::from_name(&kind).unwrap_or(crate::assets::AssetKind::Binary);
            let asset = crate::assets::store().insert_bytes(id, kind, bytes, crate::assets::AssetSource::Network);
            Value::UserData(lua.create_userdata(super::asset_api::LuaAsset(asset))?)
        }
        other => return Err(Error::runtime(format!("unknown network value tag {other}"))),
    })
}

#[derive(Default)]
struct Batch {
    count: u32,
    bytes: Vec<u8>,
}

pub struct StreamState {
    name: String,
    mode: StreamMode,
    buffer_size: usize,
    on_data: GameBindableInput,
    on_closed: GameBindableInput,
    closed: AtomicBool,
    pending: Mutex<HashMap<Destination, Batch>>,
}

struct PendingRequest {
    peer: PeerId,
    payload: Arc<Vec<u8>>,
    received: Instant,
    dispatched: bool,
    decided: Arc<AtomicBool>,
}

pub struct NetworkState {
    created: Instant,
    role: NetworkRole,
    connection: ConnectionSlot,
    service: Option<NetworkingService>,
    streams: Mutex<HashMap<String, Arc<StreamState>>>,
    unrouted: Mutex<HashMap<String, VecDeque<(PeerId, u32, Vec<u8>)>>>,
    pending: Mutex<Vec<PendingRequest>>,
    pub peer_connected: GameBindableInput,
    pub peer_disconnected: GameBindableInput,
    pub connection_requested: GameBindableInput,
}

impl NetworkState {
    pub fn new(role: NetworkRole, connection: ConnectionSlot, service: Option<NetworkingService>) -> Self {
        Self {
            created: Instant::now(),
            role,
            connection,
            service,
            streams: Mutex::new(HashMap::new()),
            unrouted: Mutex::new(HashMap::new()),
            pending: Mutex::new(Vec::new()),
            peer_connected: GameBindableInput::new("PeerConnected"),
            peer_disconnected: GameBindableInput::new("PeerDisconnected"),
            connection_requested: GameBindableInput::new("ConnectionRequested"),
        }
    }

    fn role(&self) -> NetworkRole {
        self.role
    }

    pub fn hub(&self) -> Option<NetworkHub> {
        self.connection.read().clone()
    }

    fn require_approval(&self) -> bool {
        self.service
            .as_ref()
            .and_then(|service| service.get_property("RequireApproval").ok())
            .is_some_and(|value| value == crate::instance::Variant::Bool(true))
    }

    pub fn connect(&self, address: String, hello: Vec<u8>) -> mlua::Result<()> {
        if self.role != NetworkRole::Client {
            return Err(Error::runtime("only clients can connect to a server"));
        }
        let hub = NetworkHub::connect_with(address, hello);
        attach_network_extensions(&hub);
        if let Some(previous) = self.connection.write().replace(hub) {
            previous.shutdown();
        }
        Ok(())
    }

    pub fn disconnect(&self) {
        if self.role == NetworkRole::Client
            && let Some(hub) = self.connection.write().take()
        {
            hub.shutdown();
        }
    }

    fn can_write(&self, mode: StreamMode) -> bool {
        match (self.role(), mode) {
            (_, StreamMode::Bidirectional) => true,
            (NetworkRole::Client, StreamMode::ClientToServer) => true,
            (NetworkRole::Server, StreamMode::ServerToClient) => true,
            _ => false,
        }
    }

    fn can_receive(&self, mode: StreamMode) -> bool {
        match (self.role(), mode) {
            (_, StreamMode::Bidirectional) => true,
            (NetworkRole::Server, StreamMode::ClientToServer) => true,
            (NetworkRole::Client, StreamMode::ServerToClient) => true,
            _ => false,
        }
    }

    pub fn flush_all(&self) {
        let streams: Vec<Arc<StreamState>> = self.streams.lock().values().cloned().collect();
        for stream in streams {
            self.flush(&stream);
        }
    }

    fn flush(&self, stream: &StreamState) {
        let Some(hub) = self.hub() else {
            return;
        };
        let batches: Vec<(Destination, Batch)> = stream.pending.lock().drain().collect();
        for (destination, batch) in batches {
            if batch.count == 0 {
                continue;
            }
            let frame = Arc::new(encode_stream(&stream.name, batch.count, &batch.bytes));
            let _ = hub.send_bytes(destination, frame);
        }
    }

    fn close_stream(&self, lua: &Lua, stream: &Arc<StreamState>, reason: &str) -> mlua::Result<()> {
        if self.role() != NetworkRole::Server {
            return Err(Error::runtime("Only the server can close a stream; a client stops listening by unbinding OnData"));
        }
        if stream.closed.swap(true, Ordering::SeqCst) {
            return Ok(());
        }
        {
            let mut streams = self.streams.lock();
            if streams.get(&stream.name).is_some_and(|existing| Arc::ptr_eq(existing, stream)) {
                streams.remove(&stream.name);
            }
        }
        stream.pending.lock().clear();
        if let Some(hub) = self.hub() {
            let _ = hub.send_bytes(Destination::Broadcast, Arc::new(encode_stream_closed(&stream.name, reason)));
        }
        stream.on_closed.fire_args(SignalArgs::Lua(MultiValue::from_vec(vec![Value::String(lua.create_string(reason)?)])));
        Ok(())
    }

    fn stream_closed_remotely(&self, lua: &Lua, name: &str, reason: &str) {
        self.unrouted.lock().remove(name);
        let removed = self.streams.lock().remove(name);
        if let Some(stream) = removed
            && !stream.closed.swap(true, Ordering::SeqCst)
            && let Ok(reason) = lua.create_string(reason)
        {
            stream.pending.lock().clear();
            stream.on_closed.fire_args(SignalArgs::Lua(MultiValue::from_vec(vec![Value::String(reason)])));
        }
    }

    fn write(&self, stream: &StreamState, destination: Destination, values: MultiValue) -> mlua::Result<()> {
        if stream.closed.load(Ordering::SeqCst) {
            return Err(Error::runtime(format!("Stream {} was closed by the server; create it again to reopen it", stream.name)));
        }
        if !self.can_write(stream.mode) {
            return Err(Error::runtime(format!(
                "Stream {} is {:?}; it cannot be written from the {:?}",
                stream.name,
                stream.mode,
                self.role()
            )));
        }
        let mut message = ByteWriter::default();
        message.u32(values.len() as u32);
        for value in values.iter() {
            encode_value(&mut message, value, 0)?;
        }
        let encoded = [message.0];
        let should_flush = {
            let mut pending = stream.pending.lock();
            let batch = pending.entry(destination).or_default();
            let incoming: usize = encoded.iter().map(Vec::len).sum();
            if batch.bytes.len() + incoming > MAX_OFFLINE_BUFFER {
                return Err(Error::runtime(format!("Stream {} buffer is full; is the network connected?", stream.name)));
            }
            for bytes in encoded {
                batch.count += 1;
                batch.bytes.extend_from_slice(&bytes);
            }
            batch.bytes.len() >= stream.buffer_size
        };
        if should_flush {
            self.flush(stream);
        }
        Ok(())
    }

    fn create_stream(&self, name: String, mode: StreamMode, buffer_size: usize) -> mlua::Result<Arc<StreamState>> {
        let stream = {
            let mut streams = self.streams.lock();
            if let Some(existing) = streams.get(&name) {
                if existing.mode != mode {
                    return Err(Error::runtime(format!("Stream {name} already exists with mode {:?}", existing.mode)));
                }
                return Ok(existing.clone());
            }
            let stream = Arc::new(StreamState {
                name: name.clone(),
                mode,
                buffer_size: buffer_size.max(1),
                on_data: GameBindableInput::new("OnData"),
                on_closed: GameBindableInput::new("Closed"),
                closed: AtomicBool::new(false),
                pending: Mutex::new(HashMap::new()),
            });
            streams.insert(name.clone(), stream.clone());
            stream
        };
        Ok(stream)
    }

    pub fn pump(&self, lua: &Lua) {
        let mut ready: Vec<(PeerId, String, u32, Vec<u8>)> = Vec::new();
        let created: Vec<String> = self.streams.lock().keys().cloned().collect();
        {
            let mut unrouted = self.unrouted.lock();
            for name in created {
                if let Some(queue) = unrouted.remove(&name) {
                    ready.extend(queue.into_iter().map(|(peer, count, payload)| (peer, name.clone(), count, payload)));
                }
            }
        }
        let Some(hub) = self.hub() else {
            return;
        };
        for event in hub.drain_events() {
            match event {
                NetEvent::Request { peer, payload } => self.pending.lock().push(PendingRequest {
                    peer,
                    payload: Arc::new(payload),
                    received: Instant::now(),
                    dispatched: false,
                    decided: Arc::new(AtomicBool::new(false)),
                }),
                NetEvent::Connected(_) => self.peer_connected.fire_args(SignalArgs::Lua(MultiValue::new())),
                NetEvent::Disconnected { peer, was_active, kind, reason } => {
                    for stream in self.streams.lock().values() {
                        stream.pending.lock().remove(&Destination::Peer(peer));
                    }
                    self.pending.lock().retain(|request| request.peer != peer);
                    self.fire_disconnected(lua, peer, was_active, kind, &reason);
                }
                NetEvent::Stream { peer, name, count, payload } => ready.push((peer, name, count, payload)),
                NetEvent::StreamClosed { name, reason, .. } => {
                    ready.retain(|(_, pending, _, _)| *pending != name);
                    self.stream_closed_remotely(lua, &name, &reason);
                }
            }
        }
        self.process_requests(lua);
        for (peer, name, count, payload) in ready {
            let stream = self.streams.lock().get(&name).cloned();
            match stream {
                Some(stream) => self.deliver(lua, &stream, peer, count, &payload),
                None => {
                    let mut unrouted = self.unrouted.lock();
                    let queue = unrouted.entry(name).or_default();
                    if queue.len() < MAX_UNROUTED_PER_STREAM {
                        queue.push_back((peer, count, payload));
                    }
                }
            }
        }
    }

    fn fire_disconnected(&self, lua: &Lua, peer: PeerId, was_active: bool, kind: DisconnectKind, reason: &str) {
        let mut args = Vec::new();
        if self.role() == NetworkRole::Server {
            if !was_active {
                return;
            }
            match client_value(lua, peer) {
                Ok(client) => args.push(client),
                Err(_) => return,
            }
        }
        let (Ok(reason), Ok(kind)) = (lua.create_string(reason), lua.create_string(kind.name())) else {
            return;
        };
        args.push(Value::String(reason));
        args.push(Value::String(kind));
        self.peer_disconnected.fire_args(SignalArgs::Lua(MultiValue::from_vec(args)));
    }

    fn accept(&self, lua: &Lua, peer: PeerId) -> bool {
        let Some(hub) = self.hub() else {
            return false;
        };
        if !hub.accept(peer) {
            return false;
        }
        if let Ok(client) = client_value(lua, peer) {
            self.peer_connected.fire_args(SignalArgs::Lua(MultiValue::from_vec(vec![client])));
        }
        true
    }

    fn deny(&self, peer: PeerId, reason: &str) -> bool {
        self.hub().is_some_and(|hub| hub.deny(peer, reason))
    }

    fn process_requests(&self, lua: &Lua) {
        if self.role != NetworkRole::Server {
            return;
        }
        let has_handler = self.connection_requested.has_bindings();
        let require_approval = self.require_approval();
        let mut dispatch = Vec::new();
        let mut accept = Vec::new();
        let mut deny = Vec::new();
        {
            let mut pending = self.pending.lock();
            for request in pending.iter_mut() {
                if request.decided.load(Ordering::SeqCst) {
                    continue;
                }
                let age = request.received.elapsed();
                if request.dispatched {
                    if age > APPROVAL_TIMEOUT && !request.decided.swap(true, Ordering::SeqCst) {
                        deny.push((request.peer, "Connection request timed out"));
                    }
                } else if has_handler {
                    request.dispatched = true;
                    dispatch.push(LuaConnectionRequest {
                        peer: request.peer,
                        payload: request.payload.clone(),
                        decided: request.decided.clone(),
                    });
                } else if self.created.elapsed() > STARTUP_GRACE && !request.decided.swap(true, Ordering::SeqCst) {
                    if require_approval {
                        deny.push((request.peer, "The server is not accepting connections"));
                    } else {
                        accept.push(request.peer);
                    }
                }
            }
            pending.retain(|request| !request.decided.load(Ordering::SeqCst));
        }
        for peer in accept {
            self.accept(lua, peer);
        }
        for (peer, reason) in deny {
            self.deny(peer, reason);
        }
        for request in dispatch {
            if let Ok(userdata) = lua.create_userdata(request) {
                self.connection_requested.fire_args(SignalArgs::Lua(MultiValue::from_vec(vec![Value::UserData(userdata)])));
            }
        }
    }

    fn deliver(&self, lua: &Lua, stream: &StreamState, peer: PeerId, count: u32, payload: &[u8]) {
        if !self.can_receive(stream.mode) {
            return;
        }
        let mut reader = ByteReader::new(payload);
        for _ in 0..count {
            let decoded = reader.u32().map_err(|error| error.to_string()).and_then(|values| {
                (0..values.min(MAX_MESSAGE_VALUES))
                    .map(|_| decode_value(lua, &mut reader, 0).map_err(|error| error.to_string()))
                    .collect::<Result<Vec<Value>, String>>()
            });
            let mut args = match decoded {
                Ok(values) => values,
                Err(error) => {
                    bevy::log::warn!("dropping data on stream {}: {error}", stream.name);
                    return;
                }
            };
            if self.role() == NetworkRole::Server
                && let Ok(client) = client_value(lua, peer)
            {
                args.push(client);
            }
            stream.on_data.fire_args(SignalArgs::Lua(MultiValue::from_vec(args)));
        }
    }
}

pub struct LuaConnectionRequest {
    peer: PeerId,
    payload: Arc<Vec<u8>>,
    decided: Arc<AtomicBool>,
}

impl UserData for LuaConnectionRequest {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field(MetaMethod::Type, "ConnectionRequest");
        fields.add_field_method_get("Client", |lua, this| client_value(lua, this.peer));
        fields.add_field_method_get("Decided", |_, this| Ok(this.decided.load(Ordering::SeqCst)));
        fields.add_field_method_get("Data", |lua, this| {
            if this.payload.is_empty() {
                return Ok(Value::Nil);
            }
            decode_value(lua, &mut ByteReader::new(&this.payload), 0)
        });
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("Accept", |lua, this, ()| {
            if this.decided.swap(true, Ordering::SeqCst) {
                return Err(Error::runtime("this connection request was already answered"));
            }
            Ok(network(lua)?.accept(lua, this.peer))
        });
        methods.add_method("Deny", |lua, this, reason: Option<String>| {
            if this.decided.swap(true, Ordering::SeqCst) {
                return Err(Error::runtime("this connection request was already answered"));
            }
            Ok(network(lua)?.deny(this.peer, reason.as_deref().unwrap_or("Connection denied")))
        });
        methods.add_meta_method(MetaMethod::ToString, |_, this, ()| Ok(format!("ConnectionRequest {}", this.peer)));
    }
}

pub struct LuaNetworkClient(pub PeerId);

const CLIENT_CACHE: &str = "shade.network_clients";

pub fn client_value(lua: &Lua, peer: PeerId) -> mlua::Result<Value> {
    let clients = match lua.named_registry_value::<Table>(CLIENT_CACHE) {
        Ok(clients) => clients,
        Err(_) => {
            let clients = lua.create_table()?;
            let weak = lua.create_table()?;
            weak.raw_set("__mode", "v")?;
            clients.set_metatable(Some(weak))?;
            lua.set_named_registry_value(CLIENT_CACHE, &clients)?;
            clients
        }
    };
    if let Value::UserData(existing) = clients.raw_get::<Value>(peer)? {
        return Ok(Value::UserData(existing));
    }
    let value = Value::UserData(lua.create_userdata(LuaNetworkClient(peer))?);
    clients.raw_set(peer, &value)?;
    Ok(value)
}

impl UserData for LuaNetworkClient {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field(MetaMethod::Type, "NetworkClient");
        fields.add_field_method_get("Id", |_, this| Ok(this.0));
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("Kick", |lua, this, reason: Option<String>| {
            let network = network(lua)?;
            if network.role() != NetworkRole::Server {
                return Err(Error::runtime("only the server can kick clients"));
            }
            Ok(network.hub().is_some_and(|hub| hub.kick(this.0, reason.as_deref().unwrap_or("Kicked by the server"))))
        });
        methods.add_meta_method(MetaMethod::ToString, |_, this, ()| Ok(format!("NetworkClient {}", this.0)));
        methods.add_meta_method(MetaMethod::Eq, |_, this, other: AnyUserData| {
            Ok(other.borrow::<LuaNetworkClient>().is_ok_and(|other| other.0 == this.0))
        });
    }
}

pub struct LuaStream {
    stream: Arc<StreamState>,
    network: Arc<NetworkState>,
}

impl UserData for LuaStream {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field(MetaMethod::Type, "NetworkStream");
        fields.add_field_method_get("Name", |_, this| Ok(this.stream.name.clone()));
        fields.add_field_method_get("Mode", |_, this| Ok(this.stream.mode.to_item()));
        fields.add_field_method_get("BufferSize", |_, this| Ok(this.stream.buffer_size));
        fields.add_field_method_get("OnData", |_, this| Ok(LuaSignal(this.stream.on_data.clone())));
        fields.add_field_method_get("Closed", |_, this| Ok(LuaSignal(this.stream.on_closed.clone())));
        fields.add_field_method_get("IsClosed", |_, this| Ok(this.stream.closed.load(Ordering::SeqCst)));
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("Write", |_, this, values: MultiValue| {
            let destination = match this.network.role() {
                NetworkRole::Client => Destination::Server,
                NetworkRole::Server => Destination::Broadcast,
            };
            this.network.write(&this.stream, destination, values)
        });
        methods.add_method("WriteTo", |_, this, (client, values): (AnyUserData, MultiValue)| {
            if this.network.role() != NetworkRole::Server {
                return Err(Error::runtime("WriteTo can only be used on the server"));
            }
            let peer = client.borrow::<LuaNetworkClient>()?.0;
            this.network.write(&this.stream, Destination::Peer(peer), values)
        });
        methods.add_method("Flush", |_, this, ()| {
            this.network.flush(&this.stream);
            Ok(())
        });
        methods.add_method("Close", |lua, this, reason: Option<String>| {
            this.network.close_stream(lua, &this.stream, reason.as_deref().unwrap_or("The server closed the stream"))
        });
        methods.add_meta_method(MetaMethod::ToString, |_, this, ()| Ok(format!("NetworkStream {}", this.stream.name)));
    }
}

fn network(lua: &Lua) -> mlua::Result<Arc<NetworkState>> {
    super::runtime_handle(lua)?
        .network
        .clone()
        .ok_or_else(|| Error::runtime("networking is not available in this session"))
}

fn stream_mode(value: Value) -> mlua::Result<StreamMode> {
    let item = match value {
        Value::Nil => return Ok(StreamMode::Bidirectional),
        Value::String(name) => STREAM_MODE.item_by_name(&name.to_str()?),
        Value::UserData(userdata) => userdata.borrow::<super::enum_api::LuaEnumItem>().ok().map(|item| item.0),
        _ => None,
    };
    item.and_then(StreamMode::from_item)
        .ok_or_else(|| Error::runtime("Mode must be Bidirectional, ClientToServer or ServerToClient"))
}

pub fn networking_methods(lua: &Lua) -> mlua::Result<Vec<(&'static str, mlua::Function)>> {
    Ok(vec![
        (
            "CreateStream",
            lua.create_function(|lua, (_, options): (Instance, Table)| {
                let network = network(lua)?;
                let name: String = options
                    .get::<Option<String>>("Name")?
                    .ok_or_else(|| Error::runtime("CreateStream requires a Name"))?;
                let mode = stream_mode(options.get("Mode")?)?;
                let buffer_size = options.get::<Option<usize>>("BufferSize")?.unwrap_or(DEFAULT_BUFFER_SIZE);
                let stream = network.create_stream(name, mode, buffer_size)?;
                Ok(LuaStream { stream, network })
            })?,
        ),
        (
            "GetStream",
            lua.create_function(|lua, (_, name): (Instance, String)| {
                let network = network(lua)?;
                let stream = network.streams.lock().get(&name).cloned();
                Ok(stream.map(|stream| LuaStream { stream, network }))
            })?,
        ),
        (
            "Serialize",
            lua.create_function(|lua, (_, value): (Instance, Value)| {
                let mut writer = ByteWriter::default();
                encode_value(&mut writer, &value, 0)?;
                lua.create_buffer(&writer.0)
            })?,
        ),
        (
            "Deserialize",
            lua.create_function(|lua, (_, data): (Instance, mlua::Buffer)| {
                decode_value(lua, &mut ByteReader::new(&data.to_vec()), 0)
            })?,
        ),
        (
            "GetClients",
            lua.create_function(|lua, _: Instance| {
                let network = network(lua)?;
                let peers = network.hub().map(|hub| hub.peers()).unwrap_or_default();
                peers.into_iter().map(|peer| client_value(lua, peer)).collect::<mlua::Result<Vec<_>>>()
            })?,
        ),
        (
            "Connect",
            lua.create_function(|lua, (_, address, data): (Instance, String, Value)| {
                let mut writer = ByteWriter::default();
                if !data.is_nil() {
                    encode_value(&mut writer, &data, 0)?;
                }
                network(lua)?.connect(address, writer.0)
            })?,
        ),
        (
            "Disconnect",
            lua.create_function(|lua, _: Instance| {
                network(lua)?.disconnect();
                Ok(())
            })?,
        ),
        (
            "GetAddress",
            lua.create_function(|lua, _: Instance| {
                Ok(network(lua)?.hub().and_then(|hub| hub.address().map(str::to_string)))
            })?,
        ),
    ])
}

pub fn index_member(lua: &Lua, key: &str) -> mlua::Result<Option<Value>> {
    let Some(network) = super::runtime_handle(lua)?.network.clone() else {
        return Ok(None);
    };
    let signal = match key {
        "ClientConnected" | "Connected" => &network.peer_connected,
        "ClientDisconnected" | "Disconnected" => &network.peer_disconnected,
        "ConnectionRequested" => &network.connection_requested,
        _ => return Ok(None),
    };
    lua.create_userdata(LuaSignal(signal.clone())).map(|userdata| Some(Value::UserData(userdata)))
}

crate::luau_types!(crate::typedefs::TypeSection::Declarations, 20, r#"
export type StreamModeName = "Bidirectional" | "ClientToServer" | "ServerToClient"
export type DisconnectKind = "Denied" | "Kicked" | "Lost" | "Closed"

declare extern type NetworkClient with
	Id: number
	function Kick(self, reason: string?): ()
end

declare extern type ConnectionRequest with
	Client: NetworkClient
	Data: any
	Decided: boolean
	function Accept(self): ()
	function Deny(self, reason: string?): ()
end

export type StreamOptions = {
	Name: string,
	Mode: (StreamModeName | EnumStreamMode)?,
	BufferSize: number?,
}

declare extern type NetworkStream with
	Name: string
	Mode: EnumStreamMode
	BufferSize: number
	IsClosed: boolean
	OnData: GameBindableInput<...any>
	Closed: GameBindableInput<string>
	@deprecated function Write(self, ...: any): ()
	@deprecated function WriteTo(self, client: NetworkClient, ...: any): ()
	@deprecated function Flush(self): ()
	@deprecated function Close(self, reason: string?): ()
end
"#);

crate::luau_types!(crate::typedefs::TypeSection::ClassMembers("NetworkingService"), 0, r#"
ClientConnected: GameBindableInput<NetworkClient>
ClientDisconnected: GameBindableInput<NetworkClient, string, DisconnectKind>
ConnectionRequested: GameBindableInput<ConnectionRequest>
Connected: GameBindableInput<()>
Disconnected: GameBindableInput<string, DisconnectKind>
@deprecated function CreateStream(self, options: StreamOptions): NetworkStream
@deprecated function GetStream(self, name: string): NetworkStream?
@deprecated function GetClients(self): { NetworkClient }
@deprecated function Connect(self, address: string, data: any?): ()
@deprecated function Disconnect(self): ()
@deprecated function GetAddress(self): string?
@deprecated function Serialize(self, value: any): buffer
@deprecated function Deserialize(self, data: buffer): any
"#);
