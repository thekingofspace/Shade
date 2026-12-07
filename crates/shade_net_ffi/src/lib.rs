mod json;

use std::ffi::{CStr, CString, c_char, c_void};
use std::ptr;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use parking_lot::Mutex;
use shade_net::{
    ChannelCode, ChannelDirection, ChannelInfo, ChannelRequest, ChannelSpec, Client, ClientConfig, ClientHandler, ClientId, CloseCode, Encoder, Endpoint,
    JoinInfo, Packet, Reliability, ServerConfig, ServerHandler, Target, Value, decode_tuple, encode_tuple,
};
use tokio::runtime::Runtime;

pub const EVENT_JOINING: u32 = 1;
pub const EVENT_JOINED: u32 = 2;
pub const EVENT_LEFT: u32 = 3;
pub const EVENT_CHANNEL_JOINED: u32 = 4;
pub const EVENT_CHANNEL_CLOSED: u32 = 5;
pub const EVENT_MESSAGE: u32 = 6;
pub const EVENT_DISCONNECTED: u32 = 7;
pub const EVENT_CLOSED: u32 = 8;

fn runtime() -> &'static Runtime {
    static RUNTIME: OnceLock<Runtime> = OnceLock::new();
    RUNTIME.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread().worker_threads(2).thread_name("shade-net").enable_all().build().expect("failed to start the shade_net runtime")
    })
}

struct Event {
    kind: u32,
    channel: u64,
    client: u64,
    code: u32,
    data: Vec<u8>,
    text: CString,
}

impl Event {
    fn new(kind: u32) -> Self {
        Self { kind, channel: 0, client: 0, code: 0, data: Vec::new(), text: CString::default() }
    }

    fn text(mut self, text: &str) -> Self {
        self.text = CString::new(text.replace('\0', " ")).unwrap_or_default();
        self
    }
}

#[repr(C)]
pub struct ShadeNetEvent {
    pub kind: u32,
    pub code: u32,
    pub channel: u64,
    pub client: u64,
    pub data: *const u8,
    pub data_len: usize,
    pub text: *const c_char,
    pub internal: *mut c_void,
}

struct Queue(Mutex<Sender<Event>>);

impl Queue {
    fn push(&self, event: Event) {
        let _ = self.0.lock().send(event);
    }
}

impl ClientHandler for Queue {
    fn message(&self, channel: u64, payload: Vec<u8>) {
        self.push(Event { channel, data: payload, ..Event::new(EVENT_MESSAGE) });
    }

    fn channel_closed(&self, channel: u64, code: ChannelCode, reason: &str) {
        self.push(Event { channel, code: code.code(), ..Event::new(EVENT_CHANNEL_CLOSED) }.text(reason));
    }

    fn disconnected(&self, code: CloseCode, reason: &str) {
        self.push(Event { code: code.code(), ..Event::new(EVENT_DISCONNECTED) }.text(reason));
    }
}

impl ServerHandler for Queue {
    fn joining(&self, info: JoinInfo) {
        let address = info.address.clone().unwrap_or_default();
        self.push(Event { client: info.client, data: info.data, ..Event::new(EVENT_JOINING) }.text(&address));
    }

    fn joined(&self, client: ClientId) {
        self.push(Event { client, ..Event::new(EVENT_JOINED) });
    }

    fn left(&self, client: ClientId, _admitted: bool, code: CloseCode, reason: &str) {
        self.push(Event { client, code: code.code(), ..Event::new(EVENT_LEFT) }.text(reason));
    }

    fn channel_joined(&self, channel: u64, client: ClientId) {
        self.push(Event { channel, client, ..Event::new(EVENT_CHANNEL_JOINED) });
    }

    fn channel_left(&self, channel: u64, client: ClientId, code: ChannelCode, reason: &str) {
        self.push(Event { channel, client, code: code.code(), ..Event::new(EVENT_CHANNEL_CLOSED) }.text(reason));
    }

    fn message(&self, channel: u64, client: ClientId, payload: Vec<u8>) {
        self.push(Event { channel, client, data: payload, ..Event::new(EVENT_MESSAGE) });
    }

    fn closed(&self, reason: &str) {
        self.push(Event::new(EVENT_CLOSED).text(reason));
    }
}

pub struct ShadeNetClient {
    client: Client,
    events: Mutex<Receiver<Event>>,
}

pub struct ShadeNetServer {
    endpoint: Endpoint,
    events: Mutex<Receiver<Event>>,
    port: u16,
}

unsafe fn text_arg<'a>(value: *const c_char) -> Option<&'a str> {
    if value.is_null() {
        return None;
    }
    unsafe { CStr::from_ptr(value) }.to_str().ok()
}

unsafe fn bytes_arg<'a>(data: *const u8, len: usize) -> &'a [u8] {
    if data.is_null() || len == 0 {
        return &[];
    }
    unsafe { std::slice::from_raw_parts(data, len) }
}

unsafe fn write_error(error: *mut c_char, capacity: usize, message: &str) {
    if error.is_null() || capacity == 0 {
        return;
    }
    let bytes = message.as_bytes();
    let count = bytes.len().min(capacity - 1);
    unsafe {
        ptr::copy_nonoverlapping(bytes.as_ptr(), error.cast::<u8>(), count);
        *error.add(count) = 0;
    }
}

fn poll(events: &Mutex<Receiver<Event>>, out: *mut ShadeNetEvent, timeout_ms: u32) -> i32 {
    if out.is_null() {
        return -1;
    }
    let receiver = events.lock();
    let event = if timeout_ms == 0 {
        receiver.try_recv().map_err(|error| matches!(error, std::sync::mpsc::TryRecvError::Disconnected))
    } else {
        receiver.recv_timeout(Duration::from_millis(timeout_ms as u64)).map_err(|error| matches!(error, RecvTimeoutError::Disconnected))
    };
    match event {
        Ok(event) => {
            let event = Box::new(event);
            unsafe {
                *out = ShadeNetEvent {
                    kind: event.kind,
                    code: event.code,
                    channel: event.channel,
                    client: event.client,
                    data: event.data.as_ptr(),
                    data_len: event.data.len(),
                    text: event.text.as_ptr(),
                    internal: Box::into_raw(event).cast(),
                };
            }
            1
        }
        Err(true) => -1,
        Err(false) => 0,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn shade_net_event_free(event: *mut ShadeNetEvent) {
    if event.is_null() {
        return;
    }
    let event = unsafe { &mut *event };
    if !event.internal.is_null() {
        drop(unsafe { Box::from_raw(event.internal.cast::<Event>()) });
        event.internal = ptr::null_mut();
        event.data = ptr::null();
        event.data_len = 0;
        event.text = ptr::null();
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn shade_net_protocol_version() -> u32 {
    shade_net::PROTOCOL_VERSION
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn shade_net_connect(
    address: *const c_char,
    data: *const u8,
    data_len: usize,
    timeout_ms: u32,
    error: *mut c_char,
    error_len: usize,
) -> *mut ShadeNetClient {
    let Some(address) = (unsafe { text_arg(address) }) else {
        unsafe { write_error(error, error_len, "the address is not valid UTF-8") };
        return ptr::null_mut();
    };
    let address = address.strip_prefix("tcp://").unwrap_or(address).to_string();
    let data = unsafe { bytes_arg(data, data_len) }.to_vec();
    let (sender, receiver) = channel();
    let config = ClientConfig { data, connect_timeout: Duration::from_millis(if timeout_ms == 0 { 10_000 } else { timeout_ms as u64 }), ..ClientConfig::default() };
    let handle = runtime().handle().clone();
    let result = runtime().block_on(shade_net::connect_tcp(handle, &address, config, Arc::new(Queue(Mutex::new(sender)))));
    match result {
        Ok(client) => Box::into_raw(Box::new(ShadeNetClient { client, events: Mutex::new(receiver) })),
        Err(problem) => {
            unsafe { write_error(error, error_len, &problem.to_string()) };
            ptr::null_mut()
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn shade_net_client_id(client: *const ShadeNetClient) -> u64 {
    unsafe { client.as_ref() }.map(|client| client.client.id()).unwrap_or(0)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn shade_net_client_connected(client: *const ShadeNetClient) -> i32 {
    unsafe { client.as_ref() }.is_some_and(|client| client.client.is_connected()) as i32
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn shade_net_client_ping_ms(client: *const ShadeNetClient) -> f64 {
    unsafe { client.as_ref() }.and_then(|client| client.client.rtt()).map(|rtt| rtt.as_secs_f64() * 1000.0).unwrap_or(0.0)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn shade_net_open_channel(client: *mut ShadeNetClient, name: *const c_char, wait_ms: u32, error: *mut c_char, error_len: usize) -> i64 {
    let (Some(client), Some(name)) = (unsafe { client.as_ref() }, unsafe { text_arg(name) }) else {
        unsafe { write_error(error, error_len, "invalid client or channel name") };
        return -1;
    };
    let mut request = ChannelRequest::new(name);
    request.wait = Duration::from_millis(wait_ms as u64);
    match runtime().block_on(client.client.open_channel(request)) {
        Ok(info) => info.id as i64,
        Err(problem) => {
            unsafe { write_error(error, error_len, &problem.to_string()) };
            -1
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn shade_net_leave_channel(client: *mut ShadeNetClient, channel: u64, reason: *const c_char) -> i32 {
    let Some(client) = (unsafe { client.as_ref() }) else {
        return 0;
    };
    client.client.leave(channel, unsafe { text_arg(reason) }.unwrap_or("Left")) as i32
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn shade_net_send(client: *mut ShadeNetClient, channel: u64, payload: *const u8, len: usize) -> i32 {
    let Some(client) = (unsafe { client.as_ref() }) else {
        return -1;
    };
    match client.client.send(channel, unsafe { bytes_arg(payload, len) }) {
        Ok(true) => 1,
        Ok(false) => 0,
        Err(_) => -1,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn shade_net_poll(client: *mut ShadeNetClient, event: *mut ShadeNetEvent, timeout_ms: u32) -> i32 {
    let Some(client) = (unsafe { client.as_ref() }) else {
        return -1;
    };
    poll(&client.events, event, timeout_ms)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn shade_net_close(client: *mut ShadeNetClient, reason: *const c_char) {
    if let Some(client) = unsafe { client.as_ref() } {
        client.client.close(unsafe { text_arg(reason) }.unwrap_or("Disconnected"));
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn shade_net_free(client: *mut ShadeNetClient) {
    if client.is_null() {
        return;
    }
    let client = unsafe { Box::from_raw(client) };
    client.client.close("Disconnected");
}

#[repr(C)]
pub struct ShadeNetServerConfig {
    pub max_clients: u32,
    pub max_channels: u32,
    pub max_message: u32,
    pub bytes_per_second: u64,
    pub messages_per_second: u32,
    pub auto_admit: i32,
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn shade_net_host(bind: *const c_char, config: *const ShadeNetServerConfig, error: *mut c_char, error_len: usize) -> *mut ShadeNetServer {
    let Some(bind) = (unsafe { text_arg(bind) }) else {
        unsafe { write_error(error, error_len, "the bind address is not valid UTF-8") };
        return ptr::null_mut();
    };
    let mut settings = ServerConfig { auto_admit: true, ..ServerConfig::default() };
    if let Some(config) = unsafe { config.as_ref() } {
        if config.max_clients > 0 {
            settings.max_clients = config.max_clients as usize;
        }
        if config.max_channels > 0 {
            settings.max_channels = config.max_channels as usize;
        }
        if config.max_message > 0 {
            settings.max_message = config.max_message as usize;
        }
        if config.bytes_per_second > 0 {
            settings.bytes_per_second = config.bytes_per_second;
        }
        if config.messages_per_second > 0 {
            settings.messages_per_second = config.messages_per_second;
        }
        settings.auto_admit = config.auto_admit != 0;
    }
    let (sender, receiver) = channel();
    let endpoint = Endpoint::new(settings, Arc::new(Queue(Mutex::new(sender))), runtime().handle().clone());
    match endpoint.bind(bind.strip_prefix("tcp://").unwrap_or(bind)) {
        Ok(address) => Box::into_raw(Box::new(ShadeNetServer { endpoint, events: Mutex::new(receiver), port: address.port() })),
        Err(problem) => {
            unsafe { write_error(error, error_len, &problem.to_string()) };
            ptr::null_mut()
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn shade_net_server_port(server: *const ShadeNetServer) -> u16 {
    unsafe { server.as_ref() }.map(|server| server.port).unwrap_or(0)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn shade_net_server_open_channel(
    server: *mut ShadeNetServer,
    name: *const c_char,
    direction: u32,
    reliability: u32,
    max_message: u32,
    error: *mut c_char,
    error_len: usize,
) -> i64 {
    let (Some(server), Some(name)) = (unsafe { server.as_ref() }, unsafe { text_arg(name) }) else {
        unsafe { write_error(error, error_len, "invalid server or channel name") };
        return -1;
    };
    let spec = ChannelSpec {
        name: name.to_string(),
        direction: ChannelDirection::from_u8(direction as u8).unwrap_or_default(),
        reliability: Reliability::from_u8(reliability as u8).unwrap_or_default(),
        max_message: if max_message == 0 { shade_net::server::DEFAULT_CHANNEL_MESSAGE } else { max_message as usize },
    };
    match server.endpoint.open_channel(spec) {
        Ok(ChannelInfo { id, .. }) => id as i64,
        Err(problem) => {
            unsafe { write_error(error, error_len, &problem) };
            -1
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn shade_net_server_close_channel(server: *mut ShadeNetServer, channel: u64, reason: *const c_char) -> i32 {
    unsafe { server.as_ref() }.is_some_and(|server| server.endpoint.close_channel(channel, unsafe { text_arg(reason) }.unwrap_or("Closed"))) as i32
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn shade_net_server_send(server: *mut ShadeNetServer, channel: u64, client: u64, payload: *const u8, len: usize) -> i32 {
    let Some(server) = (unsafe { server.as_ref() }) else {
        return -1;
    };
    let target = if client == 0 { Target::All } else { Target::Client(client) };
    match server.endpoint.send(channel, target, unsafe { bytes_arg(payload, len) }) {
        Ok(count) => count as i32,
        Err(_) => -1,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn shade_net_server_admit(server: *mut ShadeNetServer, client: u64) -> i32 {
    unsafe { server.as_ref() }.is_some_and(|server| server.endpoint.admit(client)) as i32
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn shade_net_server_kick(server: *mut ShadeNetServer, client: u64, reason: *const c_char) -> i32 {
    let Some(server) = (unsafe { server.as_ref() }) else {
        return 0;
    };
    let reason = unsafe { text_arg(reason) }.unwrap_or("Kicked");
    if server.endpoint.is_admitted(client) {
        server.endpoint.kick(client, CloseCode::Kicked, reason) as i32
    } else {
        server.endpoint.reject(client, reason) as i32
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn shade_net_server_poll(server: *mut ShadeNetServer, event: *mut ShadeNetEvent, timeout_ms: u32) -> i32 {
    let Some(server) = (unsafe { server.as_ref() }) else {
        return -1;
    };
    poll(&server.events, event, timeout_ms)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn shade_net_server_free(server: *mut ShadeNetServer) {
    if server.is_null() {
        return;
    }
    let server = unsafe { Box::from_raw(server) };
    server.endpoint.close("The server stopped");
}

pub struct ShadeNetWriter {
    encoder: Encoder,
    count: usize,
    depth: usize,
    out: Vec<u8>,
}

impl ShadeNetWriter {
    fn top(&mut self) {
        if self.depth == 0 {
            self.count += 1;
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn shade_net_writer_new() -> *mut ShadeNetWriter {
    Box::into_raw(Box::new(ShadeNetWriter { encoder: Encoder::new(), count: 0, depth: 0, out: Vec::new() }))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn shade_net_writer_free(writer: *mut ShadeNetWriter) {
    if !writer.is_null() {
        drop(unsafe { Box::from_raw(writer) });
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn shade_net_writer_reset(writer: *mut ShadeNetWriter) {
    if let Some(writer) = unsafe { writer.as_mut() } {
        writer.encoder = Encoder::new();
        writer.count = 0;
        writer.depth = 0;
    }
}

macro_rules! writer_call {
    ($writer:expr, |$this:ident| $body:expr) => {
        if let Some($this) = unsafe { $writer.as_mut() } {
            $this.top();
            $body;
        }
    };
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn shade_net_writer_nil(writer: *mut ShadeNetWriter) {
    writer_call!(writer, |this| this.encoder.nil());
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn shade_net_writer_bool(writer: *mut ShadeNetWriter, value: i32) {
    writer_call!(writer, |this| this.encoder.boolean(value != 0));
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn shade_net_writer_number(writer: *mut ShadeNetWriter, value: f64) {
    writer_call!(writer, |this| this.encoder.number(value));
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn shade_net_writer_string(writer: *mut ShadeNetWriter, text: *const c_char, len: usize) {
    let bytes = unsafe { bytes_arg(text.cast(), len) };
    writer_call!(writer, |this| this.encoder.string(bytes));
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn shade_net_writer_buffer(writer: *mut ShadeNetWriter, data: *const u8, len: usize) {
    let bytes = unsafe { bytes_arg(data, len) };
    writer_call!(writer, |this| this.encoder.buffer(bytes));
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn shade_net_writer_vector2(writer: *mut ShadeNetWriter, x: f32, y: f32) {
    writer_call!(writer, |this| this.encoder.vector2([x, y]));
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn shade_net_writer_vector3(writer: *mut ShadeNetWriter, x: f32, y: f32, z: f32) {
    writer_call!(writer, |this| this.encoder.vector3([x, y, z]));
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn shade_net_writer_color3(writer: *mut ShadeNetWriter, r: f32, g: f32, b: f32) {
    writer_call!(writer, |this| this.encoder.color3([r, g, b]));
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn shade_net_writer_cframe(writer: *mut ShadeNetWriter, components: *const f32) {
    if components.is_null() {
        return;
    }
    let mut values = [0.0f32; 12];
    values.copy_from_slice(unsafe { std::slice::from_raw_parts(components, 12) });
    writer_call!(writer, |this| this.encoder.cframe(values));
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn shade_net_writer_enum_item(writer: *mut ShadeNetWriter, enum_name: *const c_char, value: u32) {
    let name = unsafe { text_arg(enum_name) }.unwrap_or_default().to_string();
    writer_call!(writer, |this| this.encoder.enum_item(&name, value));
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn shade_net_writer_packet(writer: *mut ShadeNetWriter, data: *const u8, len: usize) -> i32 {
    let Ok(packet) = Packet::from_bytes(unsafe { bytes_arg(data, len) }.to_vec()) else {
        return 0;
    };
    writer_call!(writer, |this| this.encoder.packet(&packet));
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn shade_net_writer_table(writer: *mut ShadeNetWriter, array_count: usize) -> i32 {
    let Some(this) = (unsafe { writer.as_mut() }) else {
        return 0;
    };
    this.top();
    if this.encoder.begin_table(array_count).is_err() {
        return 0;
    }
    this.depth += 1;
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn shade_net_writer_map(writer: *mut ShadeNetWriter, map_count: usize) {
    if let Some(this) = unsafe { writer.as_mut() } {
        this.encoder.begin_map(map_count);
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn shade_net_writer_end(writer: *mut ShadeNetWriter) {
    if let Some(this) = unsafe { writer.as_mut() } {
        this.encoder.end_table();
        this.depth = this.depth.saturating_sub(1);
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn shade_net_writer_bytes(writer: *mut ShadeNetWriter, len: *mut usize) -> *const u8 {
    let Some(this) = (unsafe { writer.as_mut() }) else {
        return ptr::null();
    };
    let mut out = Vec::with_capacity(this.encoder.len() + 4);
    shade_net::varint::put(&mut out, this.count as u64);
    out.extend_from_slice(this.encoder.as_bytes());
    this.out = out;
    if !len.is_null() {
        unsafe { *len = this.out.len() };
    }
    this.out.as_ptr()
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn shade_net_writer_packet_bytes(writer: *mut ShadeNetWriter, len: *mut usize) -> *const u8 {
    let mut tuple_len = 0usize;
    let tuple = unsafe { shade_net_writer_bytes(writer, &mut tuple_len) };
    if tuple.is_null() {
        return ptr::null();
    }
    let Ok(values) = decode_tuple(unsafe { std::slice::from_raw_parts(tuple, tuple_len) }) else {
        return ptr::null();
    };
    let [value] = values.as_slice() else {
        return ptr::null();
    };
    let Ok(packet) = Packet::encode(value) else {
        return ptr::null();
    };
    let this = unsafe { &mut *writer };
    this.out = packet.as_bytes().to_vec();
    if !len.is_null() {
        unsafe { *len = this.out.len() };
    }
    this.out.as_ptr()
}

pub struct ShadeNetReader {
    values: Vec<Value>,
}

pub type ShadeNetValue = Value;

pub const TYPE_NIL: u32 = 0;
pub const TYPE_BOOL: u32 = 1;
pub const TYPE_NUMBER: u32 = 2;
pub const TYPE_STRING: u32 = 3;
pub const TYPE_BUFFER: u32 = 4;
pub const TYPE_VECTOR2: u32 = 5;
pub const TYPE_VECTOR3: u32 = 6;
pub const TYPE_CFRAME: u32 = 7;
pub const TYPE_COLOR3: u32 = 8;
pub const TYPE_UDIM: u32 = 9;
pub const TYPE_UDIM2: u32 = 10;
pub const TYPE_RECT: u32 = 11;
pub const TYPE_RAY: u32 = 12;
pub const TYPE_COLOR_SEQUENCE: u32 = 13;
pub const TYPE_NUMBER_SEQUENCE: u32 = 14;
pub const TYPE_ENUM_ITEM: u32 = 15;
pub const TYPE_TABLE: u32 = 16;
pub const TYPE_PACKET: u32 = 17;
pub const TYPE_ALLOC: u32 = 18;
pub const TYPE_ASSET: u32 = 19;

#[unsafe(no_mangle)]
pub unsafe extern "C" fn shade_net_reader_new(data: *const u8, len: usize) -> *mut ShadeNetReader {
    match decode_tuple(unsafe { bytes_arg(data, len) }) {
        Ok(values) => Box::into_raw(Box::new(ShadeNetReader { values })),
        Err(_) => ptr::null_mut(),
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn shade_net_reader_from_packet(data: *const u8, len: usize) -> *mut ShadeNetReader {
    let decoded = Packet::from_bytes(unsafe { bytes_arg(data, len) }.to_vec()).and_then(|packet| packet.decode());
    match decoded {
        Ok(value) => Box::into_raw(Box::new(ShadeNetReader { values: vec![value] })),
        Err(_) => ptr::null_mut(),
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn shade_net_reader_free(reader: *mut ShadeNetReader) {
    if !reader.is_null() {
        drop(unsafe { Box::from_raw(reader) });
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn shade_net_reader_count(reader: *const ShadeNetReader) -> usize {
    unsafe { reader.as_ref() }.map(|reader| reader.values.len()).unwrap_or(0)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn shade_net_reader_get(reader: *const ShadeNetReader, index: usize) -> *const ShadeNetValue {
    unsafe { reader.as_ref() }.and_then(|reader| reader.values.get(index)).map(|value| value as *const Value).unwrap_or(ptr::null())
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn shade_net_value_type(value: *const ShadeNetValue) -> u32 {
    match unsafe { value.as_ref() } {
        None | Some(Value::Nil) => TYPE_NIL,
        Some(Value::Bool(_)) => TYPE_BOOL,
        Some(Value::Number(_)) => TYPE_NUMBER,
        Some(Value::String(_)) => TYPE_STRING,
        Some(Value::Buffer(_)) => TYPE_BUFFER,
        Some(Value::Vector2(_)) => TYPE_VECTOR2,
        Some(Value::Vector3(_)) => TYPE_VECTOR3,
        Some(Value::CFrame(_)) => TYPE_CFRAME,
        Some(Value::Color3(_)) => TYPE_COLOR3,
        Some(Value::UDim(_)) => TYPE_UDIM,
        Some(Value::UDim2(_)) => TYPE_UDIM2,
        Some(Value::Rect(_)) => TYPE_RECT,
        Some(Value::Ray(_)) => TYPE_RAY,
        Some(Value::ColorSequence(_)) => TYPE_COLOR_SEQUENCE,
        Some(Value::NumberSequence(_)) => TYPE_NUMBER_SEQUENCE,
        Some(Value::EnumItem { .. }) => TYPE_ENUM_ITEM,
        Some(Value::Table(_)) => TYPE_TABLE,
        Some(Value::Packet(_)) => TYPE_PACKET,
        Some(Value::Alloc { .. }) => TYPE_ALLOC,
        Some(Value::Asset { .. }) => TYPE_ASSET,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn shade_net_value_bool(value: *const ShadeNetValue) -> i32 {
    matches!(unsafe { value.as_ref() }, Some(Value::Bool(true))) as i32
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn shade_net_value_number(value: *const ShadeNetValue) -> f64 {
    match unsafe { value.as_ref() } {
        Some(Value::Number(number)) => *number,
        Some(Value::EnumItem { value, .. }) => *value as f64,
        _ => 0.0,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn shade_net_value_bytes(value: *const ShadeNetValue, len: *mut usize) -> *const u8 {
    let bytes: &[u8] = match unsafe { value.as_ref() } {
        Some(Value::String(bytes) | Value::Buffer(bytes)) => bytes,
        Some(Value::Packet(packet)) => packet.as_bytes(),
        Some(Value::EnumItem { enum_name, .. }) => enum_name.as_bytes(),
        Some(Value::Asset { bytes, .. }) => bytes,
        _ => &[],
    };
    if !len.is_null() {
        unsafe { *len = bytes.len() };
    }
    bytes.as_ptr()
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn shade_net_value_floats(value: *const ShadeNetValue, count: *mut usize) -> *const f32 {
    let floats: &[f32] = match unsafe { value.as_ref() } {
        Some(Value::Vector2(values)) => values,
        Some(Value::Vector3(values) | Value::Color3(values)) => values,
        Some(Value::CFrame(values)) => values,
        Some(Value::UDim(values)) => values,
        Some(Value::UDim2(values) | Value::Rect(values)) => values,
        Some(Value::Ray(values)) => values,
        Some(Value::ColorSequence(keypoints)) => keypoints.as_flattened(),
        Some(Value::NumberSequence(keypoints)) => keypoints.as_flattened(),
        _ => &[],
    };
    if !count.is_null() {
        unsafe { *count = floats.len() };
    }
    floats.as_ptr()
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn shade_net_value_array_len(value: *const ShadeNetValue) -> usize {
    match unsafe { value.as_ref() } {
        Some(Value::Table(table)) => table.array.len(),
        _ => 0,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn shade_net_value_array_get(value: *const ShadeNetValue, index: usize) -> *const ShadeNetValue {
    match unsafe { value.as_ref() } {
        Some(Value::Table(table)) => table.array.get(index).map(|item| item as *const Value).unwrap_or(ptr::null()),
        _ => ptr::null(),
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn shade_net_value_map_len(value: *const ShadeNetValue) -> usize {
    match unsafe { value.as_ref() } {
        Some(Value::Table(table)) => table.map.len(),
        _ => 0,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn shade_net_value_map_key(value: *const ShadeNetValue, index: usize) -> *const ShadeNetValue {
    match unsafe { value.as_ref() } {
        Some(Value::Table(table)) => table.map.get(index).map(|(key, _)| key as *const Value).unwrap_or(ptr::null()),
        _ => ptr::null(),
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn shade_net_value_map_value(value: *const ShadeNetValue, index: usize) -> *const ShadeNetValue {
    match unsafe { value.as_ref() } {
        Some(Value::Table(table)) => table.map.get(index).map(|(_, item)| item as *const Value).unwrap_or(ptr::null()),
        _ => ptr::null(),
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn shade_net_value_field(value: *const ShadeNetValue, key: *const c_char) -> *const ShadeNetValue {
    let (Some(Value::Table(table)), Some(key)) = (unsafe { value.as_ref() }, unsafe { text_arg(key) }) else {
        return ptr::null();
    };
    table.get(key).map(|item| item as *const Value).unwrap_or(ptr::null())
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn shade_net_tuple_to_json(data: *const u8, len: usize) -> *mut c_char {
    let Ok(values) = decode_tuple(unsafe { bytes_arg(data, len) }) else {
        return ptr::null_mut();
    };
    let json = serde_json::Value::Array(values.iter().map(json::to_json).collect()).to_string();
    CString::new(json).map(CString::into_raw).unwrap_or(ptr::null_mut())
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn shade_net_tuple_from_json(text: *const c_char, len: *mut usize, error: *mut c_char, error_len: usize) -> *mut u8 {
    let result = (|| {
        let text = unsafe { text_arg(text) }.ok_or("the JSON text is not valid UTF-8")?;
        let parsed: serde_json::Value = serde_json::from_str(text).map_err(|error| error.to_string())?;
        let items = parsed.as_array().ok_or("the JSON must be an array of values")?;
        let values: Vec<Value> = items.iter().map(json::from_json).collect::<Result<_, _>>()?;
        encode_tuple(&values).map_err(|error| error.0)
    })();
    match result {
        Ok(bytes) => {
            let boxed = bytes.into_boxed_slice();
            if !len.is_null() {
                unsafe { *len = boxed.len() };
            }
            Box::into_raw(boxed).cast::<u8>()
        }
        Err(problem) => {
            unsafe { write_error(error, error_len, &problem) };
            ptr::null_mut()
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn shade_net_string_free(text: *mut c_char) {
    if !text.is_null() {
        drop(unsafe { CString::from_raw(text) });
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn shade_net_bytes_free(data: *mut u8, len: usize) {
    if !data.is_null() {
        drop(unsafe { Box::from_raw(ptr::slice_from_raw_parts_mut(data, len)) });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn c_client_talks_to_c_server() {
        let mut error = [0 as c_char; 256];
        let bind = CString::new("127.0.0.1:0").unwrap();
        let server = unsafe { shade_net_host(bind.as_ptr(), ptr::null(), error.as_mut_ptr(), error.len()) };
        assert!(!server.is_null());
        let name = CString::new("Echo").unwrap();
        let echo = unsafe { shade_net_server_open_channel(server, name.as_ptr(), 0, 0, 0, error.as_mut_ptr(), error.len()) };
        assert!(echo > 0);
        let address = CString::new(format!("127.0.0.1:{}", unsafe { shade_net_server_port(server) })).unwrap();
        let client = unsafe { shade_net_connect(address.as_ptr(), ptr::null(), 0, 2000, error.as_mut_ptr(), error.len()) };
        assert!(!client.is_null(), "{:?}", unsafe { CStr::from_ptr(error.as_ptr()) });
        let channel = unsafe { shade_net_open_channel(client, name.as_ptr(), 1000, error.as_mut_ptr(), error.len()) };
        assert_eq!(channel, echo);
        let writer = shade_net_writer_new();
        unsafe {
            shade_net_writer_string(writer, c"hello".as_ptr(), 5);
            shade_net_writer_vector3(writer, 1.0, 2.0, 3.0);
            shade_net_writer_table(writer, 1);
            shade_net_writer_number(writer, 7.0);
            shade_net_writer_map(writer, 1);
            shade_net_writer_string(writer, c"Score".as_ptr(), 5);
            shade_net_writer_number(writer, 10.0);
            shade_net_writer_end(writer);
        }
        let mut len = 0usize;
        let bytes = unsafe { shade_net_writer_bytes(writer, &mut len) };
        assert_eq!(unsafe { shade_net_send(client, channel as u64, bytes, len) }, 1);
        let mut event = ShadeNetEvent { kind: 0, code: 0, channel: 0, client: 0, data: ptr::null(), data_len: 0, text: ptr::null(), internal: ptr::null_mut() };
        loop {
            assert_eq!(unsafe { shade_net_server_poll(server, &mut event, 3000) }, 1);
            if event.kind == EVENT_MESSAGE {
                break;
            }
            unsafe { shade_net_event_free(&mut event) };
        }
        let json = unsafe { shade_net_tuple_to_json(event.data, event.data_len) };
        let text = unsafe { CStr::from_ptr(json) }.to_str().unwrap().to_string();
        assert_eq!(text, r#"["hello",{"$Vector3":[1.0,2.0,3.0]},{"$table":{"array":[7.0],"map":[["Score",10.0]]}}]"#);
        assert_eq!(unsafe { shade_net_server_send(server, echo as u64, event.client, event.data, event.data_len) }, 1);
        unsafe {
            shade_net_string_free(json);
            shade_net_event_free(&mut event);
        }
        assert_eq!(unsafe { shade_net_poll(client, &mut event, 3000) }, 1);
        assert_eq!(event.kind, EVENT_MESSAGE);
        let reader = unsafe { shade_net_reader_new(event.data, event.data_len) };
        assert_eq!(unsafe { shade_net_reader_count(reader) }, 3);
        let table = unsafe { shade_net_reader_get(reader, 2) };
        assert_eq!(unsafe { shade_net_value_type(table) }, TYPE_TABLE);
        let score = unsafe { shade_net_value_field(table, c"Score".as_ptr()) };
        assert_eq!(unsafe { shade_net_value_number(score) }, 10.0);
        let mut count = 0usize;
        let floats = unsafe { shade_net_value_floats(shade_net_reader_get(reader, 1), &mut count) };
        assert_eq!(unsafe { std::slice::from_raw_parts(floats, count) }, &[1.0, 2.0, 3.0]);
        unsafe {
            shade_net_reader_free(reader);
            shade_net_event_free(&mut event);
            shade_net_writer_free(writer);
            shade_net_free(client);
            shade_net_server_free(server);
        }
    }
}
