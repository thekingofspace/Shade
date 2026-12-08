use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use shade_core::connection::{ClientId, Connection};
use shade_core::enums::{EnumDescriptor, EnumItem, ShadeEnum};
use shade_core::instance::Instance;
use shade_core::mlua::{
    self, AnyUserData, Error, FromLua, FromLuaMulti, Function, IntoLua, Lua, MetaMethod, MultiValue, Table, UserData, UserDataFields, UserDataMethods, Value,
};
use shade_core::net::NetworkRole;
use shade_core::scripting::connection_api::{LuaClientConnection, LuaRemoteClient, LuaServerConnection, connection_value, remote_client};
use shade_core::scripting::signal_api::LuaSignal;
use shade_core::scripting::{async_function, runtime_handle};

use crate::capture::{Source, hub};
use crate::client::VoiceClient;
use crate::playback::{Playback, Target};
use crate::recording::{DEFAULT_MAX_DURATION, Recorder, Recording, check_id};
use crate::server::VoiceServer;
use crate::speaker::{ParameterSource, Speaker};
use crate::{VOICE_ROUTING, VoiceRouting, storage};

const OBJECT_CACHE: &str = "shade_voice_chat.objects";
const SEND_RECORDING_KEY: &str = "shade_voice_chat.send_recording";
const SAVE_KEY: &str = "shade_voice_chat.save_recording";
const DEFAULT_NAME: &str = "Voice";
const DEFAULT_TIMEOUT: f64 = 10.0;
const MAX_TIMEOUT: f64 = 600.0;

fn runtime_error(message: impl Into<String>) -> Error {
    Error::runtime(message.into())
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

fn key_of<T>(prefix: &str, value: &Arc<T>) -> String {
    format!("{prefix}{:x}", Arc::as_ptr(value) as *const () as usize)
}

pub fn speaker_value(lua: &Lua, speaker: &Arc<Speaker>) -> mlua::Result<Value> {
    interned(lua, key_of("s", speaker), || LuaVoiceSpeaker(speaker.clone()))
}

pub fn recording_value(lua: &Lua, recording: &Arc<Recording>) -> mlua::Result<Value> {
    interned(lua, key_of("r", recording), || LuaVoiceRecording(recording.clone()))
}

pub fn recorder_value(lua: &Lua, recorder: &Arc<Recorder>) -> mlua::Result<Value> {
    interned(lua, key_of("o", recorder), || LuaVoiceRecorder(recorder.clone()))
}

pub fn playback_value(lua: &Lua, playback: &Arc<Playback>) -> mlua::Result<Value> {
    interned(lua, key_of("p", playback), || LuaVoicePlayback(playback.clone()))
}

pub fn server_channel_value(lua: &Lua, server: &Arc<VoiceServer>) -> mlua::Result<Value> {
    interned(lua, key_of("v", server), || LuaVoiceServerChannel(server.clone()))
}

pub fn client_channel_value(lua: &Lua, client: &Arc<VoiceClient>) -> mlua::Result<Value> {
    interned(lua, key_of("c", client), || LuaVoiceClientChannel(client.clone()))
}

fn list<T>(lua: &Lua, items: impl IntoIterator<Item = T>, make: impl Fn(&Lua, T) -> mlua::Result<Value>) -> mlua::Result<Table> {
    let table = lua.create_table()?;
    for (index, item) in items.into_iter().enumerate() {
        table.raw_set(index + 1, make(lua, item)?)?;
    }
    Ok(table)
}

fn enum_option<E: ShadeEnum>(lua: &Lua, descriptor: &'static EnumDescriptor, value: Value, field: &str) -> mlua::Result<Option<E>> {
    let item = match value {
        Value::Nil => return Ok(None),
        Value::String(name) => {
            let name = name.to_str()?.to_string();
            descriptor.item_by_name(&name).ok_or_else(|| runtime_error(format!("{field}: {name:?} is not an Enum.{} item", descriptor.name)))?
        }
        other => EnumItem::from_lua(other, lua).map_err(|_| runtime_error(format!("{field} expects an Enum.{} item or its name", descriptor.name)))?,
    };
    E::from_item(item).map(Some).ok_or_else(|| runtime_error(format!("{field} expects an Enum.{} item, got {}", descriptor.name, item.enum_type().name)))
}

fn check_fields(table: &Table, allowed: &[&str], what: &str) -> mlua::Result<()> {
    for pair in table.clone().pairs::<Value, Value>() {
        let (key, _) = pair?;
        let name = match &key {
            Value::String(name) => name.to_str()?.to_string(),
            other => return Err(runtime_error(format!("{what} keys are strings, got a {}", other.type_name()))),
        };
        if !allowed.contains(&name.as_str()) {
            return Err(runtime_error(format!("{what} has no field {name:?}; it takes {}", allowed.join(", "))));
        }
    }
    Ok(())
}

fn number_field(table: &Table, key: &str) -> mlua::Result<Option<f64>> {
    match table.raw_get::<Value>(key)? {
        Value::Nil => Ok(None),
        Value::Integer(value) => Ok(Some(value as f64)),
        Value::Number(value) if value.is_finite() => Ok(Some(value)),
        other => Err(runtime_error(format!("{key} must be a number, got a {}", other.type_name()))),
    }
}

fn string_field(table: &Table, key: &str) -> mlua::Result<Option<String>> {
    match table.raw_get::<Value>(key)? {
        Value::Nil => Ok(None),
        Value::String(text) => Ok(Some(text.to_str()?.to_string())),
        other => Err(runtime_error(format!("{key} must be a string, got a {}", other.type_name()))),
    }
}

fn bool_field(table: &Table, key: &str) -> mlua::Result<Option<bool>> {
    match table.raw_get::<Value>(key)? {
        Value::Nil => Ok(None),
        Value::Boolean(flag) => Ok(Some(flag)),
        other => Err(runtime_error(format!("{key} must be a boolean, got a {}", other.type_name()))),
    }
}

fn options_table(value: Value, what: &str) -> mlua::Result<Option<Table>> {
    match value {
        Value::Nil => Ok(None),
        Value::Table(table) => Ok(Some(table)),
        other => Err(runtime_error(format!("{what} must be a table, got a {}", other.type_name()))),
    }
}

fn storage_root(lua: &Lua) -> mlua::Result<PathBuf> {
    let runtime = runtime_handle(lua)?;
    Ok(storage::root_for(&runtime.project_root, runtime.is_studio))
}

fn is_server(lua: &Lua) -> bool {
    runtime_handle(lua).map(|runtime| runtime.role == NetworkRole::Server).unwrap_or(false)
}

fn client_of(connection: &Connection, value: &Value) -> mlua::Result<ClientId> {
    let Value::UserData(data) = value else {
        return Err(runtime_error(format!("expected a RemoteClient, got a {}", value.type_name())));
    };
    let client = data.borrow::<LuaRemoteClient>().map_err(|_| runtime_error("expected a RemoteClient"))?;
    if &client.connection != connection {
        return Err(runtime_error("that RemoteClient belongs to another connection"));
    }
    Ok(client.id)
}

fn clients_of(connection: &Connection, value: Value) -> mlua::Result<Option<Vec<ClientId>>> {
    match value {
        Value::Nil => Ok(None),
        Value::Table(table) => {
            let mut clients = Vec::new();
            for entry in table.sequence_values::<Value>() {
                clients.push(client_of(connection, &entry?)?);
            }
            Ok(Some(clients))
        }
        single @ Value::UserData(_) => Ok(Some(vec![client_of(connection, &single)?])),
        other => Err(runtime_error(format!("expected a RemoteClient or a list of them, got a {}", other.type_name()))),
    }
}

fn instance_of(lua: &Lua, value: Value, what: &str) -> mlua::Result<Instance> {
    Instance::from_lua(value, lua).map_err(|_| runtime_error(format!("{what} expects an Instance")))
}

struct RecordingOptions {
    id: Option<String>,
    max_duration: f64,
}

fn recording_options(value: Value) -> mlua::Result<RecordingOptions> {
    let Some(table) = options_table(value, "StartRecording options")? else {
        return Ok(RecordingOptions { id: None, max_duration: DEFAULT_MAX_DURATION });
    };
    check_fields(&table, &["Id", "MaxDuration"], "StartRecording options")?;
    let id = string_field(&table, "Id")?;
    if let Some(id) = &id {
        check_id(id).map_err(runtime_error)?;
    }
    Ok(RecordingOptions { id, max_duration: number_field(&table, "MaxDuration")?.unwrap_or(DEFAULT_MAX_DURATION) })
}

enum Reply {
    Server(Arc<VoiceServer>),
    Client(Arc<VoiceClient>),
    Recording(Option<Arc<Recording>>),
    Text(String),
    Texts(Vec<String>),
    Flag(bool),
    Count(usize),
    Nothing,
}

impl IntoLua for Reply {
    fn into_lua(self, lua: &Lua) -> mlua::Result<Value> {
        match self {
            Self::Server(server) => server_channel_value(lua, &server),
            Self::Client(client) => client_channel_value(lua, &client),
            Self::Recording(Some(recording)) => recording_value(lua, &recording),
            Self::Recording(None) | Self::Nothing => Ok(Value::Nil),
            Self::Text(text) => text.into_lua(lua),
            Self::Texts(list) => list.into_lua(lua),
            Self::Flag(flag) => Ok(Value::Boolean(flag)),
            Self::Count(count) => Ok(Value::Integer(count as i64)),
        }
    }
}

enum OpenTarget {
    Server(Connection),
    Client(Connection),
}

struct OpenRequest {
    target: OpenTarget,
    name: String,
    routing: VoiceRouting,
    filter_interval: f64,
    timeout: f64,
    transmit: bool,
    default_playback: bool,
}

impl FromLuaMulti for OpenRequest {
    fn from_lua_multi(values: MultiValue, lua: &Lua) -> mlua::Result<Self> {
        let mut values = values.into_iter();
        let _service = values.next();
        let target = match values.next() {
            Some(Value::UserData(data)) => {
                if let Ok(server) = data.borrow::<LuaServerConnection>() {
                    OpenTarget::Server(server.0.clone())
                } else if let Ok(client) = data.borrow::<LuaClientConnection>() {
                    OpenTarget::Client(client.0.clone())
                } else {
                    return Err(runtime_error("OpenChannel expects a ServerConnection or ClientConnection from ConnectionService:Connect"));
                }
            }
            _ => return Err(runtime_error("OpenChannel expects a ServerConnection or ClientConnection from ConnectionService:Connect")),
        };
        let options = options_table(values.next().unwrap_or(Value::Nil), "OpenChannel options")?;
        let mut request = OpenRequest {
            target,
            name: String::from(DEFAULT_NAME),
            routing: VoiceRouting::Everyone,
            filter_interval: 0.0,
            timeout: DEFAULT_TIMEOUT,
            transmit: true,
            default_playback: true,
        };
        if let Some(options) = options {
            let server = matches!(request.target, OpenTarget::Server(_));
            let allowed: &[&str] = if server { &["Name", "Routing", "FilterInterval"] } else { &["Name", "Timeout", "Transmit", "DefaultPlayback"] };
            check_fields(&options, allowed, if server { "OpenChannel options on the server" } else { "OpenChannel options on a client" })?;
            if let Some(name) = string_field(&options, "Name")? {
                request.name = name;
            }
            if let Some(routing) = enum_option::<VoiceRouting>(lua, &VOICE_ROUTING, options.raw_get("Routing")?, "Routing")? {
                request.routing = routing;
            }
            if let Some(interval) = number_field(&options, "FilterInterval")? {
                request.filter_interval = interval;
            }
            if let Some(timeout) = number_field(&options, "Timeout")? {
                request.timeout = timeout.clamp(0.0, MAX_TIMEOUT);
            }
            if let Some(transmit) = bool_field(&options, "Transmit")? {
                request.transmit = transmit;
            }
            if let Some(default_playback) = bool_field(&options, "DefaultPlayback")? {
                request.default_playback = default_playback;
            }
        }
        crate::protocol::check_name(&request.name).map_err(runtime_error)?;
        Ok(request)
    }
}

fn open_channel(lua: &Lua) -> mlua::Result<Function> {
    async_function(lua, |request: OpenRequest| async move {
        match request.target {
            OpenTarget::Server(connection) => {
                let server = VoiceServer::open(&connection, request.name, request.routing, request.filter_interval).map_err(runtime_error)?;
                Ok(Reply::Server(server))
            }
            OpenTarget::Client(connection) => {
                if let Some(existing) = crate::ticker::client_named(&connection, &request.name) {
                    return Ok(Reply::Client(existing));
                }
                let wait = Duration::from_secs_f64(request.timeout);
                let client = VoiceClient::open(connection, request.name, wait, request.transmit, request.default_playback).await.map_err(runtime_error)?;
                Ok(Reply::Client(client))
            }
        }
    })
}

struct MicrophoneRequest {
    service: Instance,
    device: Option<String>,
    tone: Option<f32>,
    file: Option<PathBuf>,
    output: shade_core::OutputSink,
}

impl FromLuaMulti for MicrophoneRequest {
    fn from_lua_multi(values: MultiValue, lua: &Lua) -> mlua::Result<Self> {
        let mut values = values.into_iter();
        let service = instance_of(lua, values.next().unwrap_or(Value::Nil), "StartMicrophone")?;
        let runtime = runtime_handle(lua)?;
        if runtime.role == NetworkRole::Server {
            return Err(runtime_error("the server has no microphone; StartMicrophone runs on clients"));
        }
        if !shade_core::extension::host().runs_client() {
            return Err(runtime_error("StartMicrophone needs a game client (Studio or the player)"));
        }
        let mut request = MicrophoneRequest { service, device: None, tone: None, file: None, output: runtime.output.clone() };
        if let Some(options) = options_table(values.next().unwrap_or(Value::Nil), "StartMicrophone options")? {
            check_fields(&options, &["Device", "TestTone", "TestFile"], "StartMicrophone options")?;
            request.device = string_field(&options, "Device")?;
            request.tone = number_field(&options, "TestTone")?.map(|frequency| frequency.clamp(20.0, 20_000.0) as f32);
            if let Some(file) = string_field(&options, "TestFile")? {
                let relative = file.trim().trim_start_matches('/').replace('\\', "/");
                if relative.split('/').any(|part| part == "..") {
                    return Err(runtime_error("TestFile is a path inside assets/"));
                }
                request.file = Some(runtime.project_root.join(shade_core::project::ASSETS_DIR).join(relative));
            }
            if [request.device.is_some(), request.tone.is_some(), request.file.is_some()].iter().filter(|set| **set).count() > 1 {
                return Err(runtime_error("StartMicrophone takes one of Device, TestTone or TestFile"));
            }
        }
        Ok(request)
    }
}

fn start_microphone(lua: &Lua) -> mlua::Result<Function> {
    async_function(lua, |request: MicrophoneRequest| async move {
        crate::ticker::use_settings_of(&request.service, Some(request.output.clone()));
        let source = match (request.tone, request.file, request.device) {
            (Some(frequency), _, _) => Source::Tone(frequency),
            (_, Some(path), _) => {
                let decoded = shade_core::tasks::spawn_blocking(move || {
                    let bytes = shade_core::pack::read(&path).map_err(|error| format!("could not read {}: {error}", path.display()))?;
                    let pcm = shade_core::sound::decode(bytes).map_err(|error| format!("could not decode {}: {error}", path.display()))?;
                    let mono: Vec<f32> = pcm.samples.chunks_exact(2).map(|pair| (pair[0] + pair[1]) * 0.5).collect();
                    Ok::<_, String>((mono, pcm.sample_rate))
                })
                .await
                .map_err(|error| runtime_error(error.to_string()))?
                .map_err(runtime_error)?;
                Source::Samples { samples: Arc::new(decoded.0), rate: decoded.1 }
            }
            (_, _, device) => Source::Device(device),
        };
        let capture = hub();
        let name = shade_core::tasks::spawn_blocking(move || capture.start(source)).await.map_err(|error| runtime_error(error.to_string()))?.map_err(runtime_error)?;
        crate::ticker::refresh_status();
        Ok(Reply::Text(name))
    })
}

struct RootRequest<T> {
    root: PathBuf,
    value: T,
}

struct IdArgument(String);

impl FromLuaMulti for RootRequest<IdArgument> {
    fn from_lua_multi(values: MultiValue, lua: &Lua) -> mlua::Result<Self> {
        let mut values = values.into_iter();
        let _service = values.next();
        let id = match values.next() {
            Some(Value::String(id)) => id.to_str()?.to_string(),
            _ => return Err(runtime_error("expected a recording Id string")),
        };
        check_id(&id).map_err(runtime_error)?;
        Ok(RootRequest { root: storage_root(lua)?, value: IdArgument(id) })
    }
}

impl FromLuaMulti for RootRequest<()> {
    fn from_lua_multi(_: MultiValue, lua: &Lua) -> mlua::Result<Self> {
        Ok(RootRequest { root: storage_root(lua)?, value: () })
    }
}

fn blocking<T: Send + 'static>(job: impl FnOnce() -> Result<T, String> + Send + 'static) -> impl Future<Output = mlua::Result<T>> + Send {
    async move { shade_core::tasks::spawn_blocking(job).await.map_err(|error| runtime_error(error.to_string()))?.map_err(runtime_error) }
}

fn load_recording(lua: &Lua) -> mlua::Result<Function> {
    async_function(lua, |request: RootRequest<IdArgument>| async move {
        let loaded = blocking(move || storage::load(&request.root, &request.value.0)).await?;
        Ok(Reply::Recording(loaded.map(Arc::new)))
    })
}

fn delete_recording(lua: &Lua) -> mlua::Result<Function> {
    async_function(lua, |request: RootRequest<IdArgument>| async move { Ok(Reply::Flag(blocking(move || storage::delete(&request.root, &request.value.0)).await?)) })
}

fn list_recordings(lua: &Lua) -> mlua::Result<Function> {
    async_function(lua, |request: RootRequest<()>| async move { Ok(Reply::Texts(blocking(move || Ok(storage::list(&request.root))).await?)) })
}

fn input_devices(lua: &Lua) -> mlua::Result<Function> {
    async_function(lua, |_: MultiValue| async move { Ok(Reply::Texts(blocking(|| Ok(shade_core::sound::input_devices())).await?)) })
}

struct SaveRequest {
    root: PathBuf,
    recording: Arc<Recording>,
    id: String,
}

impl FromLuaMulti for SaveRequest {
    fn from_lua_multi(values: MultiValue, lua: &Lua) -> mlua::Result<Self> {
        let mut values = values.into_iter();
        let recording = match values.next() {
            Some(Value::UserData(data)) => data.borrow::<LuaVoiceRecording>().map_err(|_| runtime_error("Save is called on a VoiceRecording"))?.0.clone(),
            _ => return Err(runtime_error("Save is called on a VoiceRecording; use recording:Save()")),
        };
        let id = match values.next() {
            Some(Value::String(id)) => id.to_str()?.to_string(),
            None | Some(Value::Nil) => recording.id(),
            Some(other) => return Err(runtime_error(format!("Save takes an Id string, got a {}", other.type_name()))),
        };
        check_id(&id).map_err(runtime_error)?;
        Ok(SaveRequest { root: storage_root(lua)?, recording, id })
    }
}

fn save_function(lua: &Lua) -> mlua::Result<Function> {
    if let Ok(function) = lua.named_registry_value::<Function>(SAVE_KEY) {
        return Ok(function);
    }
    let function = async_function(lua, |request: SaveRequest| async move {
        let recording = request.recording.clone();
        let id = request.id.clone();
        blocking(move || storage::save(&request.root, &request.recording, &request.id)).await?;
        recording.set_id(id);
        Ok(Reply::Nothing)
    })?;
    lua.set_named_registry_value(SAVE_KEY, &function)?;
    Ok(function)
}

enum RecordingSource {
    Ready(Arc<Recording>),
    Stored(PathBuf, String),
}

struct SendRequest {
    server: Arc<VoiceServer>,
    source: RecordingSource,
    targets: Option<Vec<ClientId>>,
}

impl FromLuaMulti for SendRequest {
    fn from_lua_multi(values: MultiValue, lua: &Lua) -> mlua::Result<Self> {
        let mut values = values.into_iter();
        let server = match values.next() {
            Some(Value::UserData(data)) => data.borrow::<LuaVoiceServerChannel>().map_err(|_| runtime_error("SendRecording is called on a VoiceServerChannel"))?.0.clone(),
            _ => return Err(runtime_error("SendRecording is called on a VoiceServerChannel; use channel:SendRecording(recording)")),
        };
        let source = match values.next() {
            Some(Value::String(id)) => {
                let id = id.to_str()?.to_string();
                check_id(&id).map_err(runtime_error)?;
                RecordingSource::Stored(storage_root(lua)?, id)
            }
            Some(Value::UserData(data)) => RecordingSource::Ready(data.borrow::<LuaVoiceRecording>().map_err(|_| runtime_error("SendRecording takes a VoiceRecording or a saved recording's Id"))?.0.clone()),
            _ => return Err(runtime_error("SendRecording takes a VoiceRecording or a saved recording's Id")),
        };
        let targets = clients_of(&server.connection, values.next().unwrap_or(Value::Nil))?;
        Ok(SendRequest { server, source, targets })
    }
}

fn send_recording_function(lua: &Lua) -> mlua::Result<Function> {
    if let Ok(function) = lua.named_registry_value::<Function>(SEND_RECORDING_KEY) {
        return Ok(function);
    }
    let function = async_function(lua, |request: SendRequest| async move {
        let recording = match request.source {
            RecordingSource::Ready(recording) => recording,
            RecordingSource::Stored(root, id) => {
                let wanted = id.clone();
                let loaded = blocking(move || storage::load(&root, &wanted)).await?;
                Arc::new(loaded.ok_or_else(|| runtime_error(format!("there is no saved recording {id:?}")))?)
            }
        };
        let server = request.server.clone();
        let targets = request.targets.clone();
        let sent = blocking(move || server.send_recording(&recording, targets)).await?;
        Ok(Reply::Count(sent))
    })?;
    lua.set_named_registry_value(SEND_RECORDING_KEY, &function)?;
    Ok(function)
}

pub fn service_methods(lua: &Lua) -> mlua::Result<Vec<(&'static str, Function)>> {
    Ok(vec![
        ("OpenChannel", open_channel(lua)?),
        (
            "GetChannels",
            lua.create_function(|lua, _: Instance| {
                let owned: Vec<Connection> = shade_core::scripting::connection_api::connections(lua).map(|runtime| runtime.connections()).unwrap_or_default();
                let mut values = Vec::new();
                for server in crate::ticker::servers().into_iter().filter(|server| owned.contains(&server.connection)) {
                    values.push(server_channel_value(lua, &server)?);
                }
                for client in crate::ticker::clients().into_iter().filter(|client| owned.contains(&client.connection)) {
                    values.push(client_channel_value(lua, &client)?);
                }
                list(lua, values, |_, value| Ok(value))
            })?,
        ),
        ("StartMicrophone", start_microphone(lua)?),
        (
            "StopMicrophone",
            lua.create_function(|_, _: Instance| {
                hub().stop();
                crate::ticker::refresh_status();
                Ok(())
            })?,
        ),
        (
            "SetPushToTalk",
            lua.create_function(|_, (service, talking): (Instance, bool)| {
                crate::ticker::use_settings_of(&service, None);
                hub().set_push_to_talk(talking);
                Ok(())
            })?,
        ),
        ("GetInputDevices", input_devices(lua)?),
        ("LoadRecording", load_recording(lua)?),
        ("DeleteRecording", delete_recording(lua)?),
        ("ListRecordings", list_recordings(lua)?),
        (
            "LoadRecordingFromBuffer",
            lua.create_function(|lua, (_, data): (Instance, Value)| {
                let bytes = match data {
                    Value::Buffer(buffer) => buffer.to_vec(),
                    Value::String(text) => text.as_bytes().to_vec(),
                    other => return Err(runtime_error(format!("LoadRecordingFromBuffer expects a buffer, got a {}", other.type_name()))),
                };
                let recording = Recording::from_ogg(&bytes, None).map_err(runtime_error)?;
                recording_value(lua, &Arc::new(recording))
            })?,
        ),
    ])
}

pub fn index_member(lua: &Lua, key: &str) -> mlua::Result<Option<Value>> {
    match key {
        "LocalSpeaker" => {
            if is_server(lua) {
                return Ok(Some(Value::Nil));
            }
            Ok(Some(speaker_value(lua, &hub().local())?))
        }
        "MicrophoneLevel" => Ok(Some(Value::Number(hub().level() as f64))),
        "PushToTalk" => Ok(Some(Value::Boolean(hub().push_to_talk()))),
        _ => Ok(None),
    }
}

pub struct LuaVoiceSpeaker(pub Arc<Speaker>);

impl UserData for LuaVoiceSpeaker {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field(MetaMethod::Type, "VoiceSpeaker");
        fields.add_field_method_get("Id", |_, this| Ok(this.0.id));
        fields.add_field_method_get("IsLocal", |_, this| Ok(this.0.local));
        fields.add_field_method_get("IsSpeaking", |_, this| Ok(this.0.is_speaking()));
        fields.add_field_method_get("Level", |_, this| Ok(this.0.level() as f64));
        fields.add_field_method_get("Volume", |_, this| Ok(this.0.volume() as f64));
        fields.add_field_method_set("Volume", |_, this, volume: f64| {
            this.0.set_volume(volume as f32);
            Ok(())
        });
        fields.add_field_method_get("Muted", |_, this| Ok(this.0.is_muted()));
        fields.add_field_method_set("Muted", |_, this, muted: bool| {
            this.0.set_muted(muted);
            Ok(())
        });
        fields.add_field_method_get("MutedByServer", |_, this| Ok(this.0.is_muted_by_server()));
        fields.add_field_method_get("Channel", |lua, this| match this.0.channel() {
            Some(channel) => client_channel_value(lua, &channel),
            None => Ok(Value::Nil),
        });
        fields.add_field_method_get("SpeakingChanged", |_, this| Ok(LuaSignal(this.0.speaking_changed.clone())));
        fields.add_field_method_get("MutedChanged", |_, this| Ok(LuaSignal(this.0.muted_changed.clone())));
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("BindSound", |lua, this, sound: Value| {
            let sound = instance_of(lua, sound, "BindSound")?;
            this.0.bind_sound(&sound).map_err(runtime_error)?;
            if !matches!(sound.get_property("Playing"), Ok(shade_core::Variant::Bool(true))) {
                shade_core::sound::play(&sound);
            }
            Ok(())
        });
        methods.add_method("UnbindSound", |lua, this, sound: Value| {
            let sound = instance_of(lua, sound, "UnbindSound")?;
            Ok(this.0.unbind_sound(&sound))
        });
        methods.add_method("GetSounds", |_, this, ()| Ok(this.0.sounds()));
        methods.add_method("BindGraphInput", |lua, this, (sound, name): (Value, String)| {
            let sound = instance_of(lua, sound, "BindGraphInput")?;
            this.0.bind_graph_input(&sound, &name).map_err(runtime_error)?;
            if !matches!(sound.get_property("Playing"), Ok(shade_core::Variant::Bool(true))) {
                shade_core::sound::play(&sound);
            }
            Ok(())
        });
        methods.add_method("UnbindGraphInput", |lua, this, (sound, name): (Value, String)| {
            let sound = instance_of(lua, sound, "UnbindGraphInput")?;
            Ok(this.0.unbind_graph_input(&sound, &name))
        });
        methods.add_method("BindParameter", |lua, this, (sound, name, source): (Value, String, Option<String>)| {
            let sound = instance_of(lua, sound, "BindParameter")?;
            let source = ParameterSource::parse(source.as_deref()).map_err(runtime_error)?;
            this.0.bind_parameter(&sound, &name, source).map_err(runtime_error)
        });
        methods.add_method("UnbindParameter", |lua, this, (sound, name): (Value, String)| {
            let sound = instance_of(lua, sound, "UnbindParameter")?;
            Ok(this.0.unbind_parameter(&sound, &name))
        });
        methods.add_method("StartRecording", |lua, this, options: Value| {
            let options = recording_options(options)?;
            let recorder = this.0.start_recording(options.id, options.max_duration).map_err(runtime_error)?;
            recorder_value(lua, &recorder)
        });
        methods.add_meta_method(MetaMethod::ToString, |_, this, ()| Ok(if this.0.local { String::from("VoiceSpeaker Local") } else { format!("VoiceSpeaker {}", this.0.id) }));
        methods.add_meta_method(MetaMethod::Eq, |_, this, other: AnyUserData| Ok(other.borrow::<LuaVoiceSpeaker>().is_ok_and(|other| Arc::ptr_eq(&other.0, &this.0))));
    }
}

pub struct LuaVoiceClientChannel(pub Arc<VoiceClient>);

impl UserData for LuaVoiceClientChannel {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field(MetaMethod::Type, "VoiceClientChannel");
        fields.add_field_method_get("Name", |_, this| Ok(this.0.name.clone()));
        fields.add_field_method_get("IsOpen", |_, this| Ok(this.0.is_open()));
        fields.add_field_method_get("Connection", |lua, this| connection_value(lua, &this.0.connection));
        fields.add_field_method_get("Transmit", |_, this| Ok(this.0.transmit()));
        fields.add_field_method_set("Transmit", |_, this, transmit: bool| {
            this.0.set_transmit(transmit);
            Ok(())
        });
        fields.add_field_method_get("DefaultPlayback", |_, this| Ok(this.0.default_playback()));
        fields.add_field_method_set("DefaultPlayback", |_, this, enabled: bool| {
            this.0.set_default_playback(enabled);
            Ok(())
        });
        fields.add_field_method_get("IsMuted", |_, this| Ok(this.0.is_muted()));
        fields.add_field_method_get("SpeakerAdded", |_, this| Ok(LuaSignal(this.0.signals.speaker_added.signal.clone())));
        fields.add_field_method_get("SpeakerRemoved", |_, this| Ok(LuaSignal(this.0.signals.speaker_removed.signal.clone())));
        fields.add_field_method_get("RecordingReceived", |_, this| Ok(LuaSignal(this.0.signals.recording_received.signal.clone())));
        fields.add_field_method_get("MutedChanged", |_, this| Ok(LuaSignal(this.0.signals.muted_changed.clone())));
        fields.add_field_method_get("Disconnected", |_, this| Ok(LuaSignal(this.0.signals.disconnected.clone())));
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("GetSpeakers", |lua, this, ()| list(lua, this.0.speakers(), |lua, speaker| speaker_value(lua, &speaker)));
        methods.add_method("GetSpeaker", |lua, this, id: f64| match this.0.speaker(id as ClientId) {
            Some(speaker) => speaker_value(lua, &speaker),
            None => Ok(Value::Nil),
        });
        methods.add_method("Disconnect", |_, this, reason: Option<String>| {
            this.0.shutdown(reason.as_deref().unwrap_or("Left the voice channel"));
            Ok(())
        });
        methods.add_meta_method(MetaMethod::ToString, |_, this, ()| Ok(format!("VoiceClientChannel {}", this.0.name)));
    }
}

pub struct LuaVoiceServerChannel(pub Arc<VoiceServer>);

impl UserData for LuaVoiceServerChannel {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field(MetaMethod::Type, "VoiceServerChannel");
        fields.add_field_method_get("Name", |_, this| Ok(this.0.name.clone()));
        fields.add_field_method_get("IsOpen", |_, this| Ok(this.0.is_open()));
        fields.add_field_method_get("Connection", |lua, this| connection_value(lua, &this.0.connection));
        fields.add_field_method_get("Routing", |lua, this| this.0.routing().to_item().into_lua(lua));
        fields.add_field_method_set("Routing", |lua, this, value: Value| {
            let routing = enum_option::<VoiceRouting>(lua, &VOICE_ROUTING, value, "Routing")?.ok_or_else(|| runtime_error("Routing can't be nil"))?;
            this.0.set_routing(routing);
            Ok(())
        });
        fields.add_field_method_get("FilterInterval", |_, this| Ok(this.0.filter_interval()));
        fields.add_field_method_set("FilterInterval", |_, this, seconds: f64| {
            this.0.set_filter_interval(seconds);
            Ok(())
        });
        fields.add_field_method_get("SpeakerJoined", |_, this| Ok(LuaSignal(this.0.signals.speaker_joined.signal.clone())));
        fields.add_field_method_get("SpeakerLeft", |_, this| Ok(LuaSignal(this.0.signals.speaker_left.signal.clone())));
        fields.add_field_method_get("SpeakingChanged", |_, this| Ok(LuaSignal(this.0.signals.speaking_changed.clone())));
        fields.add_field_method_get("Closed", |_, this| Ok(LuaSignal(this.0.signals.closed.clone())));
        fields.add_field_function_get("SendRecording", |lua, _| send_recording_function(lua));
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("GetSpeakers", |lua, this, ()| list(lua, this.0.members(), |lua, client| remote_client(lua, &this.0.connection, client)));
        methods.add_method("IsSpeaking", |_, this, client: Value| Ok(this.0.is_speaking(client_of(&this.0.connection, &client)?)));
        methods.add_method("GetLevel", |_, this, client: Value| Ok(this.0.level(client_of(&this.0.connection, &client)?) as f64));
        methods.add_method("SetMuted", |_, this, (client, muted): (Value, bool)| {
            this.0.set_muted(client_of(&this.0.connection, &client)?, muted);
            Ok(())
        });
        methods.add_method("IsMuted", |_, this, client: Value| {
            let id = client_of(&this.0.connection, &client)?;
            Ok(this.0.with_router(|router| router.is_muted(id)))
        });
        methods.add_method("SetDeafened", |_, this, (client, deafened): (Value, bool)| {
            this.0.set_deafened(client_of(&this.0.connection, &client)?, deafened);
            Ok(())
        });
        methods.add_method("IsDeafened", |_, this, client: Value| {
            let id = client_of(&this.0.connection, &client)?;
            Ok(this.0.with_router(|router| router.is_deafened(id)))
        });
        methods.add_method("SetGroup", |_, this, (client, group): (Value, Option<String>)| {
            this.0.set_group(client_of(&this.0.connection, &client)?, group);
            Ok(())
        });
        methods.add_method("GetGroup", |_, this, client: Value| {
            let id = client_of(&this.0.connection, &client)?;
            Ok(this.0.with_router(|router| router.group(id).map(str::to_string)))
        });
        methods.add_method("SetListeners", |_, this, (speaker, listeners): (Value, Value)| {
            let speaker = client_of(&this.0.connection, &speaker)?;
            let listeners = clients_of(&this.0.connection, listeners)?;
            this.0.set_listeners(speaker, listeners);
            Ok(())
        });
        methods.add_method("GetListeners", |lua, this, speaker: Value| {
            let id = client_of(&this.0.connection, &speaker)?;
            match this.0.with_router(|router| router.listeners_of(id)) {
                Some(listeners) => Ok(Value::Table(list(lua, listeners, |lua, client| remote_client(lua, &this.0.connection, client))?)),
                None => Ok(Value::Nil),
            }
        });
        methods.add_method("SetFilter", |lua, this, filter: Option<Function>| {
            let scheduler = runtime_handle(lua)?.scheduler.clone();
            this.0.set_filter(filter.map(|function| (function, scheduler)));
            Ok(())
        });
        methods.add_method("Refresh", |_, this, ()| {
            this.0.request_refresh();
            Ok(())
        });
        methods.add_method("CanHear", |_, this, (listener, speaker): (Value, Value)| {
            let listener = client_of(&this.0.connection, &listener)?;
            let speaker = client_of(&this.0.connection, &speaker)?;
            Ok(this.0.with_router(|router| router.can_hear(listener, speaker)))
        });
        methods.add_method("Remove", |_, this, (client, reason): (Value, Option<String>)| {
            let id = client_of(&this.0.connection, &client)?;
            Ok(this.0.remove(id, reason.as_deref().unwrap_or("Removed from the voice channel")))
        });
        methods.add_method("StartRecording", |lua, this, (client, options): (Value, Value)| {
            let id = client_of(&this.0.connection, &client)?;
            let options = recording_options(options)?;
            let recorder = this.0.start_recording(id, options.id, options.max_duration).map_err(runtime_error)?;
            recorder_value(lua, &recorder)
        });
        methods.add_method("Disconnect", |_, this, reason: Option<String>| {
            this.0.close(reason.as_deref().unwrap_or("The server closed the voice channel"));
            Ok(())
        });
        methods.add_meta_method(MetaMethod::ToString, |_, this, ()| Ok(format!("VoiceServerChannel {}", this.0.name)));
    }
}

pub struct LuaVoiceRecording(pub Arc<Recording>);

impl UserData for LuaVoiceRecording {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field(MetaMethod::Type, "VoiceRecording");
        fields.add_field_method_get("Id", |_, this| Ok(this.0.id()));
        fields.add_field_method_get("SpeakerId", |_, this| Ok(this.0.speaker));
        fields.add_field_method_get("Duration", |_, this| Ok(this.0.duration()));
        fields.add_field_method_get("CreatedAt", |_, this| Ok(this.0.created));
        fields.add_field_method_get("Size", |_, this| Ok(this.0.encoded_size()));
        fields.add_field_function_get("Save", |lua, _| save_function(lua));
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("Play", |lua, this, (target, volume): (Value, Option<f64>)| {
            if is_server(lua) {
                return Err(runtime_error("recordings play on clients; send one with VoiceServerChannel:SendRecording"));
            }
            let target = match target {
                Value::Nil => None,
                other => Some(instance_of(lua, other, "Play")?),
            };
            let target = target.as_ref().map(Target::Sound).unwrap_or(Target::Flat);
            let playback = Playback::start(this.0.clone(), target, volume.unwrap_or(1.0) as f32).map_err(runtime_error)?;
            playback_value(lua, &playback)
        });
        methods.add_method("PlayInto", |lua, this, (target, input, volume): (Value, String, Option<f64>)| {
            if is_server(lua) {
                return Err(runtime_error("recordings play on clients; send one with VoiceServerChannel:SendRecording"));
            }
            let target = instance_of(lua, target, "PlayInto")?;
            let playback = Playback::start(this.0.clone(), Target::Input(&target, &input), volume.unwrap_or(1.0) as f32).map_err(runtime_error)?;
            playback_value(lua, &playback)
        });
        methods.add_method("ToBuffer", |lua, this, ()| {
            let bytes = this.0.to_ogg().map_err(runtime_error)?;
            lua.create_buffer(bytes)
        });
        methods.add_meta_method(MetaMethod::ToString, |_, this, ()| Ok(format!("VoiceRecording {}", this.0.id())));
        methods.add_meta_method(MetaMethod::Eq, |_, this, other: AnyUserData| Ok(other.borrow::<LuaVoiceRecording>().is_ok_and(|other| Arc::ptr_eq(&other.0, &this.0))));
    }
}

pub struct LuaVoiceRecorder(pub Arc<Recorder>);

impl UserData for LuaVoiceRecorder {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field(MetaMethod::Type, "VoiceRecorder");
        fields.add_field_method_get("IsRecording", |_, this| Ok(this.0.is_recording()));
        fields.add_field_method_get("Duration", |_, this| Ok(this.0.duration()));
        fields.add_field_method_get("SpeakerId", |_, this| Ok(this.0.speaker));
        fields.add_field_method_get("Stopped", |_, this| Ok(LuaSignal(this.0.stopped.clone())));
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("Stop", |lua, this, ()| {
            let (recording, stopped) = this.0.stop();
            if stopped {
                crate::recording::announce_stop(&this.0, recording.clone());
            }
            recording_value(lua, &recording)
        });
        methods.add_meta_method(MetaMethod::ToString, |_, this, ()| Ok(format!("VoiceRecorder {}", this.0.speaker)));
    }
}

pub struct LuaVoicePlayback(pub Arc<Playback>);

impl UserData for LuaVoicePlayback {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field(MetaMethod::Type, "VoicePlayback");
        fields.add_field_method_get("IsPlaying", |_, this| Ok(this.0.is_playing()));
        fields.add_field_method_get("TimePosition", |_, this| Ok(this.0.time_position()));
        fields.add_field_method_get("Recording", |lua, this| recording_value(lua, &this.0.recording));
        fields.add_field_method_get("Ended", |_, this| Ok(LuaSignal(this.0.ended.clone())));
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("Stop", |_, this, ()| {
            this.0.stop();
            Ok(())
        });
        methods.add_meta_method(MetaMethod::ToString, |_, this, ()| Ok(format!("VoicePlayback {}", this.0.recording.id())));
    }
}
