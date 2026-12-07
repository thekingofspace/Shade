use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use crossbeam_channel::{Receiver, Sender, unbounded};
use mlua::{AnyUserData, Error, Function, IntoLua, Lua, MetaMethod, MultiValue, Table, Thread, UserData, UserDataFields, UserDataMethods, Value};
use parking_lot::Mutex;
use shade_net::{Packet, Table as NetTable, Value as NetValue};

use super::scheduler::ResumeArgs;
use super::signal_api::LuaSignal;
use crate::connection::{self as connection, Channel, ChannelOptions, ClientId, Connection, LinkState, LuaEvent, Side};
use crate::datatypes::{CFrame, Color3, ColorSequence, ColorSequenceKeypoint, NumberSequence, NumberSequenceKeypoint, Rect, UDim, UDim2, Vector2, Vector3};
use crate::enums::{
    CHANNEL_CLOSE_REASON, CHANNEL_DIRECTION, CHANNEL_RELIABILITY, CLOSE_REASON, CONNECTION_STATE, EnumDescriptor, EnumItem, registry,
};
use crate::instance::Instance;
use crate::net::{ConnectionSlot, NetworkHub, NetworkRole};
use crate::signal::{GameBindableInput, SignalArgs};

const OBJECT_CACHE: &str = "shade.connection_objects";
const OPEN_KEY: &str = "shade.connection_open_channel";
const MAX_EVENTS_PER_STEP: usize = 20_000;
const MAX_TIMEOUT: f64 = 600.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Availability {
    Game,
    StudioEdit,
    Elsewhere,
}

pub struct ConnectionRuntime {
    availability: Availability,
    role: NetworkRole,
    slot: Option<ConnectionSlot>,
    game: Instance,
    sender: Sender<(Connection, LuaEvent)>,
    receiver: Receiver<(Connection, LuaEvent)>,
    owned: Mutex<Vec<Connection>>,
    main: Mutex<Option<Connection>>,
    admit: Mutex<Vec<(Connection, ClientId)>>,
    forget: Mutex<Vec<(Connection, ClientId)>>,
}

fn runtime_error(message: impl Into<String>) -> Error {
    Error::runtime(message.into())
}

impl ConnectionRuntime {
    pub fn new(role: NetworkRole, slot: Option<ConnectionSlot>, is_studio: bool, game: Instance) -> Self {
        let availability = match (&slot, is_studio) {
            (Some(_), _) => Availability::Game,
            (None, true) if !crate::extension::is_playing() => Availability::StudioEdit,
            (None, _) => Availability::Elsewhere,
        };
        let (sender, receiver) = unbounded();
        Self {
            availability,
            role,
            slot,
            game,
            sender,
            receiver,
            owned: Mutex::new(Vec::new()),
            main: Mutex::new(None),
            admit: Mutex::new(Vec::new()),
            forget: Mutex::new(Vec::new()),
        }
    }

    pub fn availability(&self) -> Availability {
        self.availability
    }

    pub fn role(&self) -> NetworkRole {
        self.role
    }

    fn require(&self) -> mlua::Result<()> {
        match self.availability {
            Availability::Game => Ok(()),
            Availability::StudioEdit => Err(runtime_error(
                "ConnectionService only connects while the game runs. Press Play in Studio; in edit mode (command bar, plugins) Connect and Host are not available",
            )),
            Availability::Elsewhere => Err(runtime_error(
                "ConnectionService is not available in this runtime; connect from a game script (GameScriptService) or a server script (ServerScriptService)",
            )),
        }
    }

    fn hub(&self) -> Option<NetworkHub> {
        self.slot.as_ref().and_then(|slot| slot.read().clone())
    }

    fn adopt(&self, connection: Connection) {
        let mut owned = self.owned.lock();
        owned.retain(Connection::is_open);
        owned.push(connection);
    }

    pub fn connections(&self) -> Vec<Connection> {
        self.owned.lock().iter().filter(|connection| connection.is_open()).cloned().collect()
    }

    pub fn server_address(&self) -> String {
        if let Some(main) = self.main.lock().as_ref().filter(|main| main.is_open()) {
            return main.address();
        }
        if let Some(hub) = self.hub() {
            if let Some(address) = hub.local_addr() {
                return address.to_string();
            }
            if let Some(address) = hub.address() {
                return address.to_string();
            }
        }
        self.game
            .cast::<crate::instance::DataModel>()
            .and_then(|game| game.networking())
            .map(|networking| networking.server_address())
            .unwrap_or_default()
    }

    fn main_connection(&self, config: shade_net::ServerConfig) -> mlua::Result<Connection> {
        let mut main = self.main.lock();
        if let Some(existing) = main.as_ref().filter(|existing| existing.is_open()) {
            return Ok(existing.clone());
        }
        let hub = self.hub().ok_or_else(|| runtime_error("This server has no network listener; start it with --bind or press Play in Studio"))?;
        let created = connection::attach_main(&hub, config, Some(self.sender.clone()));
        *main = Some(created.clone());
        drop(main);
        self.adopt(created.clone());
        connection::announce_main(&created);
        Ok(created)
    }

    pub fn close_all(&self, reason: &str) {
        let owned: Vec<Connection> = std::mem::take(&mut *self.owned.lock());
        self.main.lock().take();
        for connection in owned {
            connection.close(reason);
        }
    }

    pub fn pump(&self, lua: &Lua) {
        let admit: Vec<(Connection, ClientId)> = std::mem::take(&mut *self.admit.lock());
        for (connection, client) in admit {
            connection.admit(client);
        }
        let forget: Vec<(Connection, ClientId)> = std::mem::take(&mut *self.forget.lock());
        for (connection, client) in forget {
            connection.forget_client(client);
        }
        for (connection, event) in self.receiver.try_iter().take(MAX_EVENTS_PER_STEP) {
            connection.lua_queued().fetch_sub(1, Ordering::Relaxed);
            if let Err(error) = self.apply(lua, &connection, event)
                && let Ok(runtime) = super::runtime_handle(lua)
            {
                runtime.output.warn(format!("ConnectionService: {error}"));
            }
        }
        let owned: Vec<Connection> = self.owned.lock().clone();
        for connection in owned {
            for channel in connection.channels() {
                if !channel.backlog().lock().is_empty() && channel.0.signals.received.has_bindings() {
                    let _ = flush_backlog(lua, &connection, &channel);
                }
            }
        }
        self.owned.lock().retain(|connection| connection.is_open());
    }

    fn apply(&self, lua: &Lua, connection: &Connection, event: LuaEvent) -> mlua::Result<()> {
        match event {
            LuaEvent::Joining { client, data } => {
                let signal = &connection.signals().player_joining;
                if signal.has_bindings() {
                    let args = vec![remote_client(lua, connection, client)?, join_data(lua, &data)?];
                    signal.fire_args(SignalArgs::Lua(MultiValue::from_vec(args)));
                    self.admit.lock().push((connection.clone(), client));
                } else {
                    connection.admit(client);
                }
            }
            LuaEvent::Joined { client } => {
                let signal = &connection.signals().player_joined;
                if signal.has_bindings() {
                    fire(signal, vec![remote_client(lua, connection, client)?]);
                }
            }
            LuaEvent::Left { client, admitted, code, reason } => {
                self.forget.lock().push((connection.clone(), client));
                let signal = &connection.signals().player_leaving;
                if admitted && signal.has_bindings() {
                    fire(signal, vec![remote_client(lua, connection, client)?, text(lua, &reason)?, item(lua, &CLOSE_REASON, code.code())?]);
                }
            }
            LuaEvent::ChannelJoined { channel, client } => {
                let signal = &channel.0.signals.client_joined;
                if signal.has_bindings() {
                    fire(signal, vec![remote_client(lua, connection, client)?]);
                }
            }
            LuaEvent::ChannelShutdown { channel, client, code, reason } => {
                let signal = &channel.0.signals.shutdown;
                if signal.has_bindings() {
                    let mut args = Vec::new();
                    if let Some(client) = client {
                        args.push(remote_client(lua, connection, client)?);
                    }
                    args.push(text(lua, &reason)?);
                    args.push(item(lua, &CHANNEL_CLOSE_REASON, code.code())?);
                    fire(signal, args);
                }
            }
            LuaEvent::ChannelEnded { channel, code, reason } => {
                let signal = &channel.0.signals.disconnected;
                if signal.has_bindings() {
                    fire(signal, vec![text(lua, &reason)?, item(lua, &CHANNEL_CLOSE_REASON, code.code())?]);
                }
            }
            LuaEvent::Message { channel, client, payload } => {
                if channel.0.signals.received.has_bindings() {
                    flush_backlog(lua, connection, &channel)?;
                    deliver(lua, connection, &channel, client, &payload)?;
                } else {
                    let mut backlog = channel.backlog().lock();
                    if backlog.len() >= connection::BACKLOG_LIMIT {
                        backlog.pop_front();
                    }
                    backlog.push_back((client, payload));
                }
            }
            LuaEvent::Connected => {
                let signals = connection.signals();
                fire(&signals.state_changed, vec![item(lua, &CONNECTION_STATE, 1)?]);
                fire(&signals.connected, Vec::new());
            }
            LuaEvent::Disconnected { code, reason } => {
                let signals = connection.signals();
                fire(&signals.state_changed, vec![item(lua, &CONNECTION_STATE, 2)?]);
                fire(&signals.disconnected, vec![text(lua, &reason)?, item(lua, &CLOSE_REASON, code.code())?]);
            }
            LuaEvent::Closed { reason } => {
                fire(&connection.signals().closed, vec![text(lua, &reason)?]);
            }
        }
        Ok(())
    }
}

fn fire(signal: &GameBindableInput, args: Vec<Value>) {
    signal.fire_args(SignalArgs::Lua(MultiValue::from_vec(args)));
}

fn text(lua: &Lua, value: &str) -> mlua::Result<Value> {
    lua.create_string(value).map(Value::String)
}

fn item(lua: &Lua, descriptor: &'static EnumDescriptor, value: u32) -> mlua::Result<Value> {
    match descriptor.item_by_value(value) {
        Some(item) => item.into_lua(lua),
        None => Ok(Value::Nil),
    }
}

fn join_data(lua: &Lua, data: &[u8]) -> mlua::Result<Value> {
    if data.is_empty() {
        return Ok(Value::Nil);
    }
    let mut values = decode_payload(lua, data)?;
    Ok(values.pop_front().unwrap_or(Value::Nil))
}

fn flush_backlog(lua: &Lua, connection: &Connection, channel: &Channel) -> mlua::Result<()> {
    let backlog: Vec<(Option<ClientId>, Vec<u8>)> = channel.backlog().lock().drain(..).collect();
    for (client, payload) in backlog {
        deliver(lua, connection, channel, client, &payload)?;
    }
    Ok(())
}

fn deliver(lua: &Lua, connection: &Connection, channel: &Channel, client: Option<ClientId>, payload: &[u8]) -> mlua::Result<()> {
    let values = match decode_payload(lua, payload) {
        Ok(values) => values,
        Err(error) => {
            return Err(runtime_error(format!("dropped a message on channel {}: {error}", channel.name())));
        }
    };
    let mut args = Vec::with_capacity(values.len() + 1);
    if let Some(client) = client {
        args.push(remote_client(lua, connection, client)?);
    }
    args.extend(values);
    fire(&channel.0.signals.received, args);
    Ok(())
}

pub fn connections(lua: &Lua) -> mlua::Result<Arc<ConnectionRuntime>> {
    super::runtime_handle(lua)?.connections.clone().ok_or_else(|| runtime_error("ConnectionService is not available in this runtime"))
}

fn object_cache(lua: &Lua) -> mlua::Result<Table> {
    if let Ok(cache) = lua.named_registry_value::<Table>(OBJECT_CACHE) {
        return Ok(cache);
    }
    let cache = lua.create_table()?;
    let meta = lua.create_table()?;
    meta.raw_set("__mode", "v")?;
    cache.set_metatable(Some(meta))?;
    lua.set_named_registry_value(OBJECT_CACHE, &cache)?;
    Ok(cache)
}

fn interned<T: UserData + Send + Sync + 'static>(lua: &Lua, key: String, make: impl FnOnce() -> T) -> mlua::Result<Value> {
    let cache = object_cache(lua)?;
    if let Value::UserData(existing) = cache.raw_get::<Value>(key.as_str())? {
        return Ok(Value::UserData(existing));
    }
    let value = Value::UserData(lua.create_userdata(make())?);
    cache.raw_set(key, &value)?;
    Ok(value)
}

pub fn connection_value(lua: &Lua, connection: &Connection) -> mlua::Result<Value> {
    let key = format!("c{}", connection.id());
    match connection.side() {
        Side::Server => interned(lua, key, || LuaServerConnection(connection.clone())),
        Side::Client => interned(lua, key, || LuaClientConnection(connection.clone())),
    }
}

pub fn channel_value(lua: &Lua, channel: &Channel) -> mlua::Result<Value> {
    let Some(connection) = channel.connection() else {
        return Err(runtime_error("the channel's connection is gone"));
    };
    let key = format!("h{}", channel.serial());
    channel.set_lua_delivery(true);
    match connection.side() {
        Side::Server => interned(lua, key, || LuaServerChannel(channel.clone())),
        Side::Client => interned(lua, key, || LuaClientChannel(channel.clone())),
    }
}

pub fn remote_client(lua: &Lua, connection: &Connection, client: ClientId) -> mlua::Result<Value> {
    interned(lua, format!("r{}:{}", connection.id(), client), || LuaRemoteClient {
        connection: connection.clone(),
        id: client,
        record: connection.join_record(client),
    })
}

pub fn packet_value(lua: &Lua, packet: Packet) -> mlua::Result<Value> {
    lua.create_userdata(LuaPacket(packet)).map(Value::UserData)
}

pub struct LuaPacket(pub Packet);

impl UserData for LuaPacket {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field(MetaMethod::Type, "Packet");
        fields.add_field_method_get("Size", |_, this| Ok(this.0.len()));
        fields.add_field_method_get("Version", |_, this| Ok(this.0.version()));
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("Deserialize", |lua, this, ()| {
            let value = this.0.decode().map_err(|error| runtime_error(format!("Packet:Deserialize failed: {error}")))?;
            net_to_lua(lua, value)
        });
        methods.add_method("ToBuffer", |lua, this, ()| lua.create_buffer(this.0.as_bytes()));
        methods.add_meta_method(MetaMethod::ToString, |_, this, ()| Ok(format!("Packet ({} bytes)", this.0.len())));
        methods.add_meta_method(MetaMethod::Eq, |_, this, other: AnyUserData| {
            Ok(other.borrow::<LuaPacket>().is_ok_and(|other| other.0 == this.0))
        });
        methods.add_meta_method(MetaMethod::Len, |_, this, ()| Ok(this.0.len()));
    }
}

fn describe_userdata(userdata: &AnyUserData) -> String {
    if let Ok(instance) = userdata.borrow::<super::instance_api::LuaInstance>() {
        return format!("an Instance ({})", instance.0.full_name());
    }
    userdata.type_name().ok().map(|name| format!("a {}", name.to_string_lossy())).unwrap_or_else(|| String::from("a userdata"))
}

fn userdata_to_net(userdata: &AnyUserData) -> mlua::Result<NetValue> {
    if let Ok(packet) = userdata.borrow::<LuaPacket>() {
        return Ok(NetValue::Packet(packet.0.clone()));
    }
    if let Ok(vector) = userdata.borrow::<Vector3>() {
        return Ok(NetValue::Vector3([vector.x, vector.y, vector.z]));
    }
    if let Ok(cframe) = userdata.borrow::<CFrame>() {
        return Ok(NetValue::CFrame(cframe.components()));
    }
    if let Ok(color) = userdata.borrow::<Color3>() {
        return Ok(NetValue::Color3([color.r, color.g, color.b]));
    }
    if let Ok(vector) = userdata.borrow::<Vector2>() {
        return Ok(NetValue::Vector2([vector.x, vector.y]));
    }
    if let Ok(udim) = userdata.borrow::<UDim>() {
        return Ok(NetValue::UDim([udim.scale, udim.offset]));
    }
    if let Ok(udim) = userdata.borrow::<UDim2>() {
        return Ok(NetValue::UDim2([udim.x.scale, udim.x.offset, udim.y.scale, udim.y.offset]));
    }
    if let Ok(rect) = userdata.borrow::<Rect>() {
        return Ok(NetValue::Rect([rect.min.x, rect.min.y, rect.max.x, rect.max.y]));
    }
    if let Ok(ray) = userdata.borrow::<super::ray_api::Ray>() {
        return Ok(NetValue::Ray([ray.origin.x, ray.origin.y, ray.origin.z, ray.direction.x, ray.direction.y, ray.direction.z]));
    }
    if let Ok(sequence) = userdata.borrow::<ColorSequence>() {
        return Ok(NetValue::ColorSequence(
            sequence.keypoints.iter().map(|keypoint| [keypoint.time, keypoint.value.r, keypoint.value.g, keypoint.value.b]).collect(),
        ));
    }
    if let Ok(sequence) = userdata.borrow::<NumberSequence>() {
        return Ok(NetValue::NumberSequence(sequence.keypoints.iter().map(|keypoint| [keypoint.time, keypoint.value, keypoint.envelope]).collect()));
    }
    if let Ok(item) = userdata.borrow::<super::enum_api::LuaEnumItem>().map(|item| item.0) {
        return Ok(NetValue::EnumItem { enum_name: item.enum_type().name.to_string(), value: item.value() });
    }
    if let Ok(asset) = userdata.borrow::<super::asset_api::LuaAsset>() {
        return Ok(NetValue::Asset { id: asset.0.id().to_string(), kind: asset.0.kind().name().to_string(), bytes: asset.0.bytes().to_vec() });
    }
    let what = describe_userdata(userdata);
    if what.starts_with("an Instance") {
        return Err(runtime_error(format!(
            "cannot send {what} over the network; Instances only exist on one side. Send its Name, a path string or an id instead"
        )));
    }
    Err(runtime_error(format!("cannot send {what} over the network; only data types, tables, buffers and Packets can be sent")))
}

pub fn lua_to_net(lua: &Lua, value: &Value) -> mlua::Result<NetValue> {
    let mut seen = HashSet::new();
    convert(lua, value, 0, &mut seen)
}

fn convert(lua: &Lua, value: &Value, depth: usize, seen: &mut HashSet<usize>) -> mlua::Result<NetValue> {
    if matches!(value, Value::UserData(_) | Value::Other(_))
        && let Some(snapshot) = super::alloc_api::net_snapshot(lua, value)
    {
        return snapshot;
    }
    Ok(match value {
        Value::Nil => NetValue::Nil,
        Value::Boolean(value) => NetValue::Bool(*value),
        Value::Integer(value) => NetValue::Number(*value as f64),
        Value::Number(value) => NetValue::Number(*value),
        Value::String(text) => NetValue::String(text.as_bytes().to_vec()),
        Value::Buffer(buffer) => NetValue::Buffer(buffer.to_vec()),
        Value::UserData(userdata) => userdata_to_net(userdata)?,
        Value::Table(table) => {
            if depth >= shade_net::value::MAX_DEPTH {
                return Err(runtime_error(format!("cannot send a table nested more than {} levels deep", shade_net::value::MAX_DEPTH)));
            }
            let table = super::unproxy(table);
            let pointer = table.to_pointer() as usize;
            if !seen.insert(pointer) {
                return Err(runtime_error("cannot send a table that contains itself"));
            }
            let mut array = Vec::new();
            loop {
                let item: Value = table.raw_get(array.len() + 1)?;
                if item.is_nil() {
                    break;
                }
                array.push(convert(lua, &item, depth + 1, seen)?);
            }
            let count = array.len() as i64;
            let mut map = Vec::new();
            for pair in table.pairs::<Value, Value>() {
                let (key, item) = pair?;
                let in_array = match &key {
                    Value::Integer(index) => (1..=count).contains(index),
                    Value::Number(index) => index.fract() == 0.0 && *index >= 1.0 && *index <= count as f64,
                    _ => false,
                };
                if in_array {
                    continue;
                }
                map.push((convert(lua, &key, depth + 1, seen)?, convert(lua, &item, depth + 1, seen)?));
            }
            seen.remove(&pointer);
            NetValue::Table(NetTable { array, map })
        }
        other => {
            return Err(runtime_error(format!(
                "cannot send a {} over the network; only data types, tables, buffers and Packets can be sent",
                other.type_name()
            )));
        }
    })
}

pub fn encode_args(lua: &Lua, values: impl IntoIterator<Item = Value>, first_argument: usize) -> mlua::Result<Vec<u8>> {
    let mut converted = Vec::new();
    for (index, value) in values.into_iter().enumerate() {
        converted.push(convert(lua, &value, 0, &mut HashSet::new()).map_err(|error| runtime_error(format!("argument #{}: {error}", index + first_argument)))?);
    }
    shade_net::encode_tuple(&converted).map_err(|error| runtime_error(error.0))
}

pub fn decode_payload(lua: &Lua, payload: &[u8]) -> mlua::Result<MultiValue> {
    let values = shade_net::decode_tuple(payload).map_err(|error| runtime_error(format!("malformed message: {error}")))?;
    values.into_iter().map(|value| net_to_lua(lua, value)).collect::<mlua::Result<Vec<_>>>().map(MultiValue::from_vec)
}

fn vector2(x: f32, y: f32) -> Vector2 {
    Vector2 { x, y }
}

pub fn net_to_lua(lua: &Lua, value: NetValue) -> mlua::Result<Value> {
    Ok(match value {
        NetValue::Nil => Value::Nil,
        NetValue::Bool(value) => Value::Boolean(value),
        NetValue::Number(value) => Value::Number(value),
        NetValue::String(text) => Value::String(lua.create_string(text)?),
        NetValue::Buffer(bytes) => Value::Buffer(lua.create_buffer(bytes)?),
        NetValue::Vector2([x, y]) => Value::UserData(lua.create_userdata(vector2(x, y))?),
        NetValue::Vector3([x, y, z]) => Value::UserData(lua.create_userdata(Vector3::new(x, y, z))?),
        NetValue::CFrame(components) => Value::UserData(lua.create_userdata(CFrame::from_array(components))?),
        NetValue::Color3([r, g, b]) => Value::UserData(lua.create_userdata(Color3::new(r, g, b))?),
        NetValue::UDim([scale, offset]) => Value::UserData(lua.create_userdata(UDim { scale, offset })?),
        NetValue::UDim2([xs, xo, ys, yo]) => {
            Value::UserData(lua.create_userdata(UDim2 { x: UDim { scale: xs, offset: xo }, y: UDim { scale: ys, offset: yo } })?)
        }
        NetValue::Rect([x0, y0, x1, y1]) => Value::UserData(lua.create_userdata(Rect { min: vector2(x0, y0), max: vector2(x1, y1) })?),
        NetValue::Ray([ox, oy, oz, dx, dy, dz]) => {
            Value::UserData(lua.create_userdata(super::ray_api::Ray::new(Vector3::new(ox, oy, oz), Vector3::new(dx, dy, dz)))?)
        }
        NetValue::ColorSequence(keypoints) => Value::UserData(lua.create_userdata(ColorSequence {
            keypoints: keypoints
                .into_iter()
                .take(crate::datatypes::sequence_limit())
                .map(|[time, r, g, b]| ColorSequenceKeypoint { time, value: Color3::new(r, g, b) })
                .collect(),
        })?),
        NetValue::NumberSequence(keypoints) => Value::UserData(lua.create_userdata(NumberSequence {
            keypoints: keypoints
                .into_iter()
                .take(crate::datatypes::sequence_limit())
                .map(|[time, value, envelope]| NumberSequenceKeypoint { time, value, envelope })
                .collect(),
        })?),
        NetValue::EnumItem { enum_name, value } => match registry().get(&enum_name).and_then(|descriptor| descriptor.item_by_value(value)) {
            Some(item) => item.into_lua(lua)?,
            None => Value::Nil,
        },
        NetValue::Packet(packet) => packet_value(lua, packet)?,
        NetValue::Asset { id, kind, bytes } => {
            let kind = crate::assets::AssetKind::from_name(&kind).unwrap_or(crate::assets::AssetKind::Binary);
            let asset = crate::assets::store().insert_bytes(id, kind, bytes, crate::assets::AssetSource::Network);
            Value::UserData(lua.create_userdata(super::asset_api::LuaAsset(asset))?)
        }
        NetValue::Alloc { schema, count, bytes } => {
            let schema = net_to_lua(lua, *schema)?;
            Value::UserData(super::alloc_api::net_restore(lua, schema, count, &bytes)?)
        }
        NetValue::Table(table) => {
            let result = lua.create_table_with_capacity(table.array.len(), table.map.len())?;
            for (index, item) in table.array.into_iter().enumerate() {
                let item = net_to_lua(lua, item)?;
                if !item.is_nil() {
                    result.raw_set(index + 1, item)?;
                }
            }
            for (key, item) in table.map {
                let key = net_to_lua(lua, key)?;
                if key.is_nil() || matches!(key, Value::Number(number) if number.is_nan()) {
                    continue;
                }
                result.raw_set(key, net_to_lua(lua, item)?)?;
            }
            Value::Table(result)
        }
    })
}

fn enum_option<T>(value: Value, descriptor: &'static EnumDescriptor, option: &str, from: impl Fn(u32) -> Option<T>) -> mlua::Result<Option<T>> {
    let item: Option<EnumItem> = match &value {
        Value::Nil => return Ok(None),
        Value::String(name) => descriptor.item_by_name(&name.to_str()?),
        Value::UserData(userdata) => {
            userdata.borrow::<super::enum_api::LuaEnumItem>().ok().map(|item| item.0).filter(|item| std::ptr::eq(item.enum_type(), descriptor))
        }
        _ => None,
    };
    let names: Vec<&str> = descriptor.items.iter().map(|item| item.name).collect();
    item.and_then(|item| from(item.value()))
        .map(Some)
        .ok_or_else(|| runtime_error(format!("{option} must be Enum.{} ({})", descriptor.name, names.join(", "))))
}

fn seconds(value: Value, option: &str) -> mlua::Result<Option<Duration>> {
    match value {
        Value::Nil => Ok(None),
        Value::Integer(number) => seconds(Value::Number(number as f64), option),
        Value::Number(number) if number.is_finite() && number >= 0.0 => Ok(Some(Duration::from_secs_f64(number.min(MAX_TIMEOUT)))),
        _ => Err(runtime_error(format!("{option} must be a number of seconds, 0 or more"))),
    }
}

fn whole(value: Value, option: &str, minimum: u64, maximum: u64) -> mlua::Result<Option<u64>> {
    let number = match value {
        Value::Nil => return Ok(None),
        Value::Integer(number) => number as f64,
        Value::Number(number) => number,
        _ => return Err(runtime_error(format!("{option} must be a number"))),
    };
    if number.fract() != 0.0 || number < minimum as f64 || number > maximum as f64 {
        return Err(runtime_error(format!("{option} must be a whole number from {minimum} to {maximum}")));
    }
    Ok(Some(number as u64))
}

fn check_keys(options: &Table, allowed: &[&str], call: &str) -> mlua::Result<()> {
    for pair in options.pairs::<Value, Value>() {
        let (key, _) = pair?;
        let name = match &key {
            Value::String(name) => name.to_str()?.to_string(),
            other => return Err(runtime_error(format!("{call}: option keys must be strings, got a {}", other.type_name()))),
        };
        if !allowed.contains(&name.as_str()) {
            return Err(runtime_error(format!("{call}: unknown option {name} (expected {})", allowed.join(", "))));
        }
    }
    Ok(())
}

fn channel_options(options: &Table, side: Side) -> mlua::Result<ChannelOptions> {
    check_keys(options, &["Name", "Direction", "Reliability", "MaxMessageSize", "Timeout"], "OpenChannel")?;
    let name = match options.raw_get::<Value>("Name")? {
        Value::String(name) => name.to_str()?.to_string(),
        _ => return Err(runtime_error("OpenChannel needs a Name string")),
    };
    if name.is_empty() || name.len() > 128 {
        return Err(runtime_error("OpenChannel: Name must be 1 to 128 bytes long"));
    }
    let mut result = ChannelOptions::new(name);
    result.direction = enum_option(options.raw_get("Direction")?, &CHANNEL_DIRECTION, "Direction", |value| shade_net::ChannelDirection::from_u8(value as u8))?;
    result.reliability = enum_option(options.raw_get("Reliability")?, &CHANNEL_RELIABILITY, "Reliability", |value| shade_net::Reliability::from_u8(value as u8))?;
    result.max_message = whole(options.raw_get("MaxMessageSize")?, "MaxMessageSize", 1, shade_net::server::MAX_MESSAGE_LIMIT as u64)?.map(|size| size as usize);
    if let Some(wait) = seconds(options.raw_get("Timeout")?, "Timeout")? {
        if side == Side::Server {
            return Err(runtime_error("OpenChannel: Timeout is a client option (how long to wait for the server to open the channel)"));
        }
        result.wait = wait;
    }
    Ok(result)
}

fn host_config(options: Option<Table>) -> mlua::Result<shade_net::ServerConfig> {
    let mut config = shade_net::ServerConfig::default();
    let Some(options) = options else {
        return Ok(config);
    };
    check_keys(
        &options,
        &["MaxClients", "MaxChannels", "MaxChannelsPerClient", "MaxMessageSize", "MaxBytesPerSecond", "MaxMessagesPerSecond", "JoinTimeout", "Timeout"],
        "ConnectionService",
    )?;
    if let Some(value) = whole(options.raw_get("MaxClients")?, "MaxClients", 1, 100_000)? {
        config.max_clients = value as usize;
    }
    if let Some(value) = whole(options.raw_get("MaxChannels")?, "MaxChannels", 1, 4096)? {
        config.max_channels = value as usize;
    }
    if let Some(value) = whole(options.raw_get("MaxChannelsPerClient")?, "MaxChannelsPerClient", 1, 4096)? {
        config.max_channels_per_client = value as usize;
    }
    if let Some(value) = whole(options.raw_get("MaxMessageSize")?, "MaxMessageSize", 1, shade_net::server::MAX_MESSAGE_LIMIT as u64)? {
        config.max_message = value as usize;
    }
    if let Some(value) = whole(options.raw_get("MaxBytesPerSecond")?, "MaxBytesPerSecond", 1024, 1 << 34)? {
        config.bytes_per_second = value;
    }
    if let Some(value) = whole(options.raw_get("MaxMessagesPerSecond")?, "MaxMessagesPerSecond", 1, 10_000_000)? {
        config.messages_per_second = value as u32;
    }
    if let Some(value) = seconds(options.raw_get("JoinTimeout")?, "JoinTimeout")? {
        config.join_timeout = value.max(Duration::from_secs(1));
    }
    if let Some(value) = seconds(options.raw_get("Timeout")?, "Timeout")? {
        config.timeout = value.max(Duration::from_secs(2));
    }
    Ok(config)
}

struct ClientOptions {
    config: shade_net::ClientConfig,
    wait: bool,
}

fn client_options(lua: &Lua, value: Value) -> mlua::Result<ClientOptions> {
    let mut options = ClientOptions { config: shade_net::ClientConfig::default(), wait: true };
    let table = match value {
        Value::Nil => return Ok(options),
        Value::Table(table) => table,
        other => return Err(runtime_error(format!("Connect options must be a table, got a {}", other.type_name()))),
    };
    check_keys(&table, &["Data", "Timeout", "Wait"], "Connect")?;
    let data: Value = table.raw_get("Data")?;
    if !data.is_nil() {
        let bytes = encode_args(lua, [data], 1).map_err(|error| runtime_error(format!("Connect Data: {error}")))?;
        if bytes.len() > shade_net::server::MAX_HELLO_DATA {
            return Err(runtime_error(format!("Connect Data is {} bytes; the limit is {}", bytes.len(), shade_net::server::MAX_HELLO_DATA)));
        }
        options.config.data = bytes;
    }
    if let Some(timeout) = seconds(table.raw_get("Timeout")?, "Timeout")? {
        options.config.connect_timeout = timeout.max(Duration::from_millis(100));
    }
    match table.raw_get::<Value>("Wait")? {
        Value::Nil => {}
        Value::Boolean(wait) => options.wait = wait,
        _ => return Err(runtime_error("Connect option Wait must be a boolean")),
    }
    Ok(options)
}

fn resume_with(thread: Thread, lua: &Lua, result: impl std::future::Future<Output = Result<ResumeArgs, String>> + Send + 'static) -> mlua::Result<()> {
    let remote = super::runtime_handle(lua)?.scheduler.remote();
    crate::tasks::spawn(async move {
        let args = match result.await {
            Ok(args) => ResumeArgs::success(args),
            Err(message) => ResumeArgs::Failure(message),
        };
        remote.resume(thread, args);
    });
    Ok(())
}

fn connect_implementation(lua: &Lua) -> mlua::Result<Function> {
    lua.create_function(|lua, (thread, args): (Thread, MultiValue)| {
        let runtime = connections(lua)?;
        runtime.require()?;
        let mut args = args.into_iter();
        let _service = args.next();
        let first = args.next().unwrap_or(Value::Nil);
        let second = args.next().unwrap_or(Value::Nil);
        match runtime.role() {
            NetworkRole::Server => {
                let options = match first {
                    Value::Nil => None,
                    Value::Table(table) => Some(table),
                    Value::String(_) => {
                        return Err(runtime_error(
                            "On the server, Connect takes no address: it starts the main endpoint on the server's own port. Use ConnectionService:Host(port) to listen on another port",
                        ));
                    }
                    other => return Err(runtime_error(format!("Connect options must be a table, got a {}", other.type_name()))),
                };
                let connection = runtime.main_connection(host_config(options)?)?;
                Ok(MultiValue::from_vec(vec![Value::Boolean(true), connection_value(lua, &connection)?]))
            }
            NetworkRole::Client => {
                let address = match first {
                    Value::String(address) => address.to_str()?.trim().to_string(),
                    Value::Nil => {
                        return Err(runtime_error(
                            "Connect needs the server's address on a client, for example ConnectionService:Connect(ConnectionService:GetServerAddress())",
                        ));
                    }
                    other => return Err(runtime_error(format!("Connect expects an address string, got a {}", other.type_name()))),
                };
                if address.is_empty() {
                    return Err(runtime_error("Connect was given an empty address. In Studio Play and in a game with a server, ConnectionService:GetServerAddress() returns it"));
                }
                let options = client_options(lua, second)?;
                let connection = connection::start_client(&address, options.config, Some(runtime.sender.clone()));
                runtime.adopt(connection.clone());
                if !options.wait {
                    return Ok(MultiValue::from_vec(vec![Value::Boolean(true), connection_value(lua, &connection)?]));
                }
                resume_with(thread, lua, async move {
                    connection.wait_connected().await.map_err(|error| format!("Could not connect to {address}: {error}"))?;
                    Ok(ResumeArgs::Callback(Box::new(move |lua| connection_value(lua, &connection).map(|value| MultiValue::from_vec(vec![value])))))
                })?;
                Ok(MultiValue::from_vec(vec![Value::Boolean(false)]))
            }
        }
    })
}

fn open_implementation(lua: &Lua) -> mlua::Result<Function> {
    lua.create_function(|lua, (thread, target, options): (Thread, AnyUserData, Value)| {
        let connection = target
            .borrow::<LuaClientConnection>()
            .map(|this| this.0.clone())
            .map_err(|_| runtime_error("OpenChannel must be called with a colon: connection:OpenChannel({ Name = ... })"))?;
        let Value::Table(options) = options else {
            return Err(runtime_error("OpenChannel expects an options table, for example { Name = \"Chat\" }"));
        };
        let options = channel_options(&options, Side::Client)?;
        resume_with(thread, lua, async move {
            let channel = connection.open_client_channel_for(options, true).await?;
            Ok(ResumeArgs::Callback(Box::new(move |lua| channel_value(lua, &channel).map(|value| MultiValue::from_vec(vec![value])))))
        })?;
        Ok(MultiValue::from_vec(vec![Value::Boolean(false)]))
    })
}

fn open_function(lua: &Lua) -> mlua::Result<Function> {
    if let Ok(function) = lua.named_registry_value::<Function>(OPEN_KEY) {
        return Ok(function);
    }
    let function = super::runtime_handle(lua)?.wrap_yielding(open_implementation(lua)?)?;
    lua.set_named_registry_value(OPEN_KEY, &function)?;
    Ok(function)
}

fn remote_of(connection: &Connection, value: &AnyUserData) -> mlua::Result<ClientId> {
    let client = value.borrow::<LuaRemoteClient>().map_err(|_| runtime_error("expected a RemoteClient"))?;
    if client.connection != *connection {
        return Err(runtime_error(format!("RemoteClient {} belongs to a different connection", client.id)));
    }
    Ok(client.id)
}

fn list<T>(lua: &Lua, items: impl IntoIterator<Item = T>, make: impl Fn(&Lua, T) -> mlua::Result<Value>) -> mlua::Result<Table> {
    let table = lua.create_table()?;
    for (index, item) in items.into_iter().enumerate() {
        table.raw_set(index + 1, make(lua, item)?)?;
    }
    Ok(table)
}

fn send_error(error: String) -> Error {
    runtime_error(error)
}

pub struct LuaServerConnection(pub Connection);

impl UserData for LuaServerConnection {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field(MetaMethod::Type, "ServerConnection");
        fields.add_field_method_get("Address", |_, this| Ok(this.0.address()));
        fields.add_field_method_get("Port", |_, this| Ok(this.0.port()));
        fields.add_field_method_get("IsOpen", |_, this| Ok(this.0.is_open()));
        fields.add_field_method_get("IsMain", |_, this| Ok(this.0.is_main()));
        fields.add_field_method_get("PlayerJoining", |_, this| Ok(LuaSignal(this.0.signals().player_joining.clone())));
        fields.add_field_method_get("PlayerJoined", |_, this| Ok(LuaSignal(this.0.signals().player_joined.clone())));
        fields.add_field_method_get("PlayerLeaving", |_, this| Ok(LuaSignal(this.0.signals().player_leaving.clone())));
        fields.add_field_method_get("Closed", |_, this| Ok(LuaSignal(this.0.signals().closed.clone())));
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("OpenChannel", |lua, this, options: Value| {
            let Value::Table(options) = options else {
                return Err(runtime_error("OpenChannel expects an options table, for example { Name = \"Chat\" }"));
            };
            let options = channel_options(&options, Side::Server)?;
            let channel = this.0.open_server_channel_for(options, true).map_err(runtime_error)?;
            channel_value(lua, &channel)
        });
        methods.add_method("GetChannel", |lua, this, name: String| match this.0.channel_named(&name) {
            Some(channel) => channel_value(lua, &channel),
            None => Ok(Value::Nil),
        });
        methods.add_method("GetChannels", |lua, this, ()| list(lua, this.0.channels(), |lua, channel| channel_value(lua, &channel)));
        methods.add_method("GetClients", |lua, this, ()| list(lua, this.0.clients(), |lua, client| remote_client(lua, &this.0, client)));
        methods.add_method("GetClient", |lua, this, id: f64| {
            let id = id as ClientId;
            if this.0.endpoint().is_some_and(|endpoint| endpoint.is_admitted(id)) { remote_client(lua, &this.0, id) } else { Ok(Value::Nil) }
        });
        methods.add_method("Kick", |_, this, (client, reason): (AnyUserData, Option<String>)| {
            let id = remote_of(&this.0, &client)?;
            Ok(this.0.kick(id, reason.as_deref().unwrap_or("Kicked by the server")))
        });
        methods.add_method("Close", |_, this, reason: Option<String>| {
            this.0.close(reason.as_deref().unwrap_or("The server closed the connection"));
            Ok(())
        });
        methods.add_meta_method(MetaMethod::ToString, |_, this, ()| Ok(format!("ServerConnection {}", this.0.address())));
    }
}

pub struct LuaClientConnection(pub Connection);

impl UserData for LuaClientConnection {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field(MetaMethod::Type, "ClientConnection");
        fields.add_field_method_get("Address", |_, this| Ok(this.0.address()));
        fields.add_field_method_get("ClientId", |_, this| Ok(this.0.client_id()));
        fields.add_field_method_get("State", |lua, this| {
            let value = match this.0.state() {
                LinkState::Connecting => 0,
                LinkState::Connected => 1,
                LinkState::Disconnected => 2,
            };
            item(lua, &CONNECTION_STATE, value)
        });
        fields.add_field_method_get("IsConnected", |_, this| Ok(this.0.state() == LinkState::Connected));
        fields.add_field_method_get("Ping", |_, this| Ok(this.0.ping().map(|ping| ping.as_secs_f64()).unwrap_or(0.0)));
        fields.add_field_method_get("Connected", |_, this| Ok(LuaSignal(this.0.signals().connected.clone())));
        fields.add_field_method_get("Disconnected", |_, this| Ok(LuaSignal(this.0.signals().disconnected.clone())));
        fields.add_field_method_get("StateChanged", |_, this| Ok(LuaSignal(this.0.signals().state_changed.clone())));
        fields.add_field_function_get("OpenChannel", |lua, _| open_function(lua));
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("GetChannel", |lua, this, name: String| match this.0.channel_named(&name) {
            Some(channel) => channel_value(lua, &channel),
            None => Ok(Value::Nil),
        });
        methods.add_method("GetChannels", |lua, this, ()| list(lua, this.0.channels(), |lua, channel| channel_value(lua, &channel)));
        methods.add_method("Disconnect", |_, this, reason: Option<String>| {
            this.0.close(reason.as_deref().unwrap_or("Disconnected"));
            Ok(())
        });
        methods.add_meta_method(MetaMethod::ToString, |_, this, ()| Ok(format!("ClientConnection {}", this.0.address())));
    }
}

fn channel_fields<T: 'static, F: UserDataFields<T>>(fields: &mut F, channel: fn(&T) -> &Channel) {
    fields.add_field_method_get("Name", move |_, this| Ok(channel(this).name().to_string()));
    fields.add_field_method_get("Id", move |_, this| Ok(channel(this).id()));
    fields.add_field_method_get("Direction", move |lua, this| item(lua, &CHANNEL_DIRECTION, channel(this).direction() as u32));
    fields.add_field_method_get("Reliability", move |lua, this| item(lua, &CHANNEL_RELIABILITY, channel(this).reliability() as u32));
    fields.add_field_method_get("MaxMessageSize", move |_, this| Ok(channel(this).max_message()));
    fields.add_field_method_get("IsOpen", move |_, this| Ok(channel(this).is_open()));
    fields.add_field_method_get("Connection", move |lua, this| match channel(this).connection() {
        Some(connection) => connection_value(lua, &connection),
        None => Ok(Value::Nil),
    });
    fields.add_field_method_get("Received", move |_, this| Ok(LuaSignal(channel(this).0.signals.received.clone())));
    fields.add_field_method_get("Shutdown", move |_, this| Ok(LuaSignal(channel(this).0.signals.shutdown.clone())));
    fields.add_field_method_get("Disconnected", move |_, this| Ok(LuaSignal(channel(this).0.signals.disconnected.clone())));
}

fn disconnect_channel(lua: &Lua, channel: &Channel, reason: Option<String>, code: u32) -> mlua::Result<()> {
    let reason = reason.unwrap_or_else(|| String::from(if code == 0 { "The server closed the channel" } else { "Left the channel" }));
    if channel.close(&reason) {
        let signal = &channel.0.signals.disconnected;
        if signal.has_bindings() {
            fire(signal, vec![text(lua, &reason)?, item(lua, &CHANNEL_CLOSE_REASON, code)?]);
        }
    }
    Ok(())
}

pub struct LuaServerChannel(pub Channel);

impl UserData for LuaServerChannel {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field(MetaMethod::Type, "ServerChannel");
        channel_fields(fields, |this: &LuaServerChannel| &this.0);
        fields.add_field_method_get("ClientJoined", |_, this| Ok(LuaSignal(this.0.0.signals.client_joined.clone())));
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("SendTo", |lua, this, (client, values): (AnyUserData, MultiValue)| {
            let connection = this.0.connection().ok_or_else(|| runtime_error("the channel's connection is gone"))?;
            let id = remote_of(&connection, &client)?;
            let payload = encode_args(lua, values, 2)?;
            this.0.send_raw(Some(shade_net::Target::Client(id)), &payload).map_err(send_error)?;
            Ok(())
        });
        methods.add_method("Broadcast", |lua, this, values: MultiValue| {
            let payload = encode_args(lua, values, 1)?;
            this.0.send_raw(Some(shade_net::Target::All), &payload).map_err(send_error)
        });
        methods.add_method("BroadcastExcept", |lua, this, (client, values): (AnyUserData, MultiValue)| {
            let connection = this.0.connection().ok_or_else(|| runtime_error("the channel's connection is gone"))?;
            let id = remote_of(&connection, &client)?;
            let payload = encode_args(lua, values, 2)?;
            this.0.send_raw(Some(shade_net::Target::AllExcept(id)), &payload).map_err(send_error)
        });
        methods.add_method("Send", |_, _, _: MultiValue| -> mlua::Result<()> {
            Err(runtime_error("On the server, use channel:SendTo(client, ...), channel:Broadcast(...) or channel:BroadcastExcept(client, ...)"))
        });
        methods.add_method("GetMembers", |lua, this, ()| {
            let connection = this.0.connection().ok_or_else(|| runtime_error("the channel's connection is gone"))?;
            list(lua, this.0.members(), |lua, client| remote_client(lua, &connection, client))
        });
        methods.add_method("HasMember", |_, this, client: AnyUserData| {
            let connection = this.0.connection().ok_or_else(|| runtime_error("the channel's connection is gone"))?;
            Ok(this.0.has_member(remote_of(&connection, &client)?))
        });
        methods.add_method("Remove", |_, this, (client, reason): (AnyUserData, Option<String>)| {
            let connection = this.0.connection().ok_or_else(|| runtime_error("the channel's connection is gone"))?;
            let id = remote_of(&connection, &client)?;
            Ok(this.0.remove(id, reason.as_deref().unwrap_or("Removed from the channel")))
        });
        methods.add_method("Disconnect", |lua, this, reason: Option<String>| disconnect_channel(lua, &this.0, reason, 0));
        methods.add_meta_method(MetaMethod::ToString, |_, this, ()| Ok(format!("ServerChannel {}", this.0.name())));
    }
}

pub struct LuaClientChannel(pub Channel);

impl UserData for LuaClientChannel {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field(MetaMethod::Type, "ClientChannel");
        channel_fields(fields, |this: &LuaClientChannel| &this.0);
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("Send", |lua, this, values: MultiValue| {
            let payload = encode_args(lua, values, 1)?;
            this.0.send_raw(None, &payload).map_err(send_error).map(|sent| sent > 0)
        });
        methods.add_method("Disconnect", |lua, this, reason: Option<String>| disconnect_channel(lua, &this.0, reason, 2));
        methods.add_meta_method(MetaMethod::ToString, |_, this, ()| Ok(format!("ClientChannel {}", this.0.name())));
    }
}

pub struct LuaRemoteClient {
    pub connection: Connection,
    pub id: ClientId,
    record: Option<connection::JoinRecord>,
}

impl LuaRemoteClient {
    fn record(&self) -> Option<connection::JoinRecord> {
        self.record.clone().or_else(|| self.connection.join_record(self.id))
    }
}

impl UserData for LuaRemoteClient {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field(MetaMethod::Type, "RemoteClient");
        fields.add_field_method_get("Id", |_, this| Ok(this.id));
        fields.add_field_method_get("Address", |_, this| Ok(this.record().and_then(|record| record.address).unwrap_or_default()));
        fields.add_field_method_get("Data", |lua, this| match this.record() {
            Some(record) => join_data(lua, &record.data),
            None => Ok(Value::Nil),
        });
        fields.add_field_method_get("IsConnected", |_, this| Ok(this.connection.is_client_connected(this.id)));
        fields.add_field_method_get("Ping", |_, this| Ok(this.connection.client_ping(this.id).map(|ping| ping.as_secs_f64()).unwrap_or(0.0)));
        fields.add_field_method_get("Connection", |lua, this| connection_value(lua, &this.connection));
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("Kick", |_, this, reason: Option<String>| Ok(this.connection.kick(this.id, reason.as_deref().unwrap_or("Kicked by the server"))));
        methods.add_method("GetChannels", |lua, this, ()| {
            let channels: Vec<Channel> = this
                .connection
                .endpoint()
                .map(|endpoint| endpoint.client_channels(this.id))
                .unwrap_or_default()
                .into_iter()
                .filter_map(|id| this.connection.channel(id))
                .collect();
            list(lua, channels, |lua, channel| channel_value(lua, &channel))
        });
        methods.add_meta_method(MetaMethod::ToString, |_, this, ()| Ok(format!("RemoteClient {}", this.id)));
        methods.add_meta_method(MetaMethod::Eq, |_, this, other: AnyUserData| {
            Ok(other.borrow::<LuaRemoteClient>().is_ok_and(|other| other.id == this.id && other.connection == this.connection))
        });
    }
}

pub fn service_methods(lua: &Lua, wrap_yielding: &Function) -> mlua::Result<Vec<(&'static str, Function)>> {
    Ok(vec![
        ("Connect", wrap_yielding.call::<Function>(connect_implementation(lua)?)?),
        (
            "Host",
            lua.create_function(|lua, (_, address, options): (Instance, Value, Option<Table>)| {
                let runtime = connections(lua)?;
                runtime.require()?;
                if runtime.role() != NetworkRole::Server {
                    return Err(runtime_error("Only the server can Host; clients use ConnectionService:Connect(address)"));
                }
                let target = match address {
                    Value::Integer(port) if (0..=65535).contains(&port) => port.to_string(),
                    Value::Number(port) if port.fract() == 0.0 && (0.0..=65535.0).contains(&port) => (port as u16).to_string(),
                    Value::String(address) => address.to_str()?.trim().to_string(),
                    _ => return Err(runtime_error("Host expects a port number (0 to 65535) or an address string such as \"0.0.0.0:7800\" or \"steam://lobby\"")),
                };
                let config = host_config(options)?;
                let address = connection::listen_address(&target, runtime.hub().as_ref());
                let created = connection::host_with(&address, config, Some(runtime.sender.clone()), runtime.hub())
                    .map_err(|error| runtime_error(format!("Could not host on {address}: {error}")))?;
                runtime.adopt(created.clone());
                connection_value(lua, &created)
            })?,
        ),
        (
            "CreatePacket",
            lua.create_function(|lua, (_, value): (Instance, Value)| {
                if !matches!(value, Value::Table(_)) {
                    return Err(runtime_error(format!("CreatePacket expects a table, got a {}", value.type_name())));
                }
                let converted = lua_to_net(lua, &value).map_err(|error| runtime_error(format!("CreatePacket: {error}")))?;
                let packet = Packet::encode(&converted).map_err(|error| runtime_error(format!("CreatePacket: {error}")))?;
                packet_value(lua, packet)
            })?,
        ),
        (
            "LoadPacket",
            lua.create_function(|lua, (_, data): (Instance, Value)| {
                let bytes = match data {
                    Value::Buffer(buffer) => buffer.to_vec(),
                    Value::String(text) => text.as_bytes().to_vec(),
                    other => return Err(runtime_error(format!("LoadPacket expects a buffer, got a {}", other.type_name()))),
                };
                let packet = Packet::from_bytes(bytes).map_err(|error| runtime_error(format!("LoadPacket: {error}")))?;
                packet_value(lua, packet)
            })?,
        ),
        (
            "GetConnections",
            lua.create_function(|lua, _: Instance| {
                let runtime = connections(lua)?;
                list(lua, runtime.connections(), |lua, connection| connection_value(lua, &connection))
            })?,
        ),
        ("GetServerAddress", lua.create_function(|lua, _: Instance| Ok(connections(lua)?.server_address()))?),
    ])
}

pub fn index_member(lua: &Lua, key: &str) -> mlua::Result<Option<Value>> {
    match key {
        "IsServer" => {
            let runtime = connections(lua)?;
            Ok(Some(Value::Boolean(runtime.role() == NetworkRole::Server)))
        }
        "IsAvailable" => Ok(Some(Value::Boolean(connections(lua)?.availability() == Availability::Game))),
        _ => Ok(None),
    }
}

crate::luau_types!(crate::typedefs::TypeSection::Declarations, 21, r#"
export type ChannelDirectionName = "Both" | "ClientToServer" | "ServerToClient"
export type ChannelReliabilityName = "Reliable" | "Unreliable"

export type HostOptions = {
	MaxClients: number?,
	MaxChannels: number?,
	MaxChannelsPerClient: number?,
	MaxMessageSize: number?,
	MaxBytesPerSecond: number?,
	MaxMessagesPerSecond: number?,
	JoinTimeout: number?,
	Timeout: number?,
}

export type ConnectOptions = {
	Data: any?,
	Timeout: number?,
	Wait: boolean?,
}

export type ChannelOptions = {
	Name: string,
	Direction: (ChannelDirectionName | EnumChannelDirection)?,
	Reliability: (ChannelReliabilityName | EnumChannelReliability)?,
	MaxMessageSize: number?,
	Timeout: number?,
}

declare extern type Packet with
	Size: number
	Version: number
	function Deserialize(self): any
	function ToBuffer(self): buffer
end

declare extern type RemoteClient with
	Id: number
	Address: string
	Data: any
	IsConnected: boolean
	Ping: number
	Connection: ServerConnection
	function Kick(self, reason: string?): boolean
	function GetChannels(self): { ServerChannel }
end

declare extern type ServerChannel with
	Name: string
	Id: number
	Direction: EnumChannelDirection
	Reliability: EnumChannelReliability
	MaxMessageSize: number
	IsOpen: boolean
	Connection: ServerConnection
	Received: GameBindableInput<(RemoteClient, ...any)>
	ClientJoined: GameBindableInput<RemoteClient>
	Shutdown: GameBindableInput<RemoteClient, string, EnumChannelCloseReason>
	Disconnected: GameBindableInput<string, EnumChannelCloseReason>
	function SendTo(self, client: RemoteClient, ...: any): ()
	function Broadcast(self, ...: any): number
	function BroadcastExcept(self, except: RemoteClient, ...: any): number
	function GetMembers(self): { RemoteClient }
	function HasMember(self, client: RemoteClient): boolean
	function Remove(self, client: RemoteClient, reason: string?): boolean
	function Disconnect(self, reason: string?): ()
end

declare extern type ClientChannel with
	Name: string
	Id: number
	Direction: EnumChannelDirection
	Reliability: EnumChannelReliability
	MaxMessageSize: number
	IsOpen: boolean
	Connection: ClientConnection
	Received: GameBindableInput<...any>
	Shutdown: GameBindableInput<string, EnumChannelCloseReason>
	Disconnected: GameBindableInput<string, EnumChannelCloseReason>
	function Send(self, ...: any): boolean
	function Disconnect(self, reason: string?): ()
end

declare extern type ServerConnection with
	Address: string
	Port: number?
	IsOpen: boolean
	IsMain: boolean
	PlayerJoining: GameBindableInput<RemoteClient, any>
	PlayerJoined: GameBindableInput<RemoteClient>
	PlayerLeaving: GameBindableInput<RemoteClient, string, EnumCloseReason>
	Closed: GameBindableInput<string>
	function OpenChannel(self, options: ChannelOptions): ServerChannel
	function GetChannel(self, name: string): ServerChannel?
	function GetChannels(self): { ServerChannel }
	function GetClients(self): { RemoteClient }
	function GetClient(self, id: number): RemoteClient?
	function Kick(self, client: RemoteClient, reason: string?): boolean
	function Close(self, reason: string?): ()
end

declare extern type ClientConnection with
	Address: string
	ClientId: number?
	State: EnumConnectionState
	IsConnected: boolean
	Ping: number
	Connected: GameBindableInput<()>
	Disconnected: GameBindableInput<string, EnumCloseReason>
	StateChanged: GameBindableInput<EnumConnectionState>
	function OpenChannel(self, options: ChannelOptions): ClientChannel
	function GetChannel(self, name: string): ClientChannel?
	function GetChannels(self): { ClientChannel }
	function Disconnect(self, reason: string?): ()
end
"#);

crate::luau_types!(crate::typedefs::TypeSection::ClassMembers("ConnectionService"), 0, r#"
IsServer: boolean
IsAvailable: boolean
function Connect(self, options: HostOptions?): ServerConnection
function Connect(self, address: string, options: ConnectOptions?): ClientConnection
function Host(self, port: number | string, options: HostOptions?): ServerConnection
function CreatePacket(self, data: { [any]: any }): Packet
function LoadPacket(self, data: buffer): Packet
function GetConnections(self): { ServerConnection | ClientConnection }
function GetServerAddress(self): string
"#);
