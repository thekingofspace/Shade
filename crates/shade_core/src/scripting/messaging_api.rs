use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, LazyLock};

use mlua::thread::ThreadStatus;
use mlua::{Error, Function, Lua, MetaMethod, MultiValue, Thread, UserData, UserDataFields, UserDataMethods, Value};
use parking_lot::Mutex;

use super::message::{self, Message, Mode};
use super::parallel::{self, Template};
use super::runtime_handle;
use super::scheduler::{Owned, Pending, ResumeArgs, SchedulerRemote, after};
use super::signal_api::LuaBinding;
use crate::instance::Instance;
use crate::net::NetworkRole;
use crate::signal::{GameBindableInput, SignalArgs};

const MAX_DEPTH: usize = 32;
const MAX_ENTRIES: usize = 100_000;
pub const MAX_QUEUED: usize = 10_000;
pub const MAX_QUEUED_BYTES: usize = 64 << 20;

#[derive(Clone, Debug, PartialEq)]
pub enum Plain {
    Nil,
    Bool(bool),
    Number(f64),
    String(String),
    Table(Vec<(Plain, Plain)>),
}

pub fn to_plain(value: &Value, depth: usize, entries: &mut usize) -> mlua::Result<Plain> {
    *entries += 1;
    if depth > MAX_DEPTH || *entries > MAX_ENTRIES {
        return Err(Error::runtime("the message is too large or nested too deeply"));
    }
    Ok(match value {
        Value::Nil => Plain::Nil,
        Value::Boolean(value) => Plain::Bool(*value),
        Value::Integer(value) => Plain::Number(*value as f64),
        Value::Number(value) => Plain::Number(*value),
        Value::String(value) => Plain::String(value.to_str()?.to_string()),
        Value::Table(table) => {
            let mut pairs = Vec::new();
            for pair in super::unproxy(table).pairs::<Value, Value>() {
                let (key, value) = pair?;
                pairs.push((to_plain(&key, depth + 1, entries)?, to_plain(&value, depth + 1, entries)?));
            }
            Plain::Table(pairs)
        }
        other => return Err(Error::runtime(format!("messages can only contain booleans, numbers, strings and tables of those, not {}", other.type_name()))),
    })
}

pub fn to_lua(lua: &Lua, value: &Plain) -> mlua::Result<Value> {
    Ok(match value {
        Plain::Nil => Value::Nil,
        Plain::Bool(value) => Value::Boolean(*value),
        Plain::Number(value) => Value::Number(*value),
        Plain::String(value) => Value::String(lua.create_string(value)?),
        Plain::Table(pairs) => {
            let table = lua.create_table_with_capacity(0, pairs.len())?;
            for (key, value) in pairs {
                table.raw_set(to_lua(lua, key)?, to_lua(lua, value)?)?;
            }
            Value::Table(table)
        }
    })
}

pub fn plain_message(value: &Plain) -> Message {
    match value {
        Plain::Nil => Message::Nil,
        Plain::Bool(value) => Message::Bool(*value),
        Plain::Number(value) => Message::Number(*value),
        Plain::String(value) => Message::String(Arc::from(value.as_bytes())),
        Plain::Table(pairs) => Message::Table(pairs.iter().map(|(key, value)| (plain_message(key), plain_message(value))).collect()),
    }
}

static TOPICS: LazyLock<Mutex<HashMap<String, GameBindableInput>>> = LazyLock::new(Default::default);
static PARALLEL: LazyLock<Mutex<HashMap<String, Vec<Arc<Template>>>>> = LazyLock::new(Default::default);
static NEXT: AtomicU64 = AtomicU64::new(1);
static CLIENT_BUS: LazyLock<Bus> = LazyLock::new(Bus::default);
static SERVER_BUS: LazyLock<Bus> = LazyLock::new(Bus::default);

struct Waiter {
    remote: SchedulerRemote,
    thread: Owned<Thread>,
    guard: Arc<AtomicBool>,
}

#[derive(Default)]
struct Topic {
    queue: VecDeque<Arc<[Message]>>,
    queued_bytes: usize,
    waiters: VecDeque<Waiter>,
    signal: Option<GameBindableInput>,
    warned: bool,
}

impl Topic {
    fn idle(&self) -> bool {
        self.queue.is_empty() && self.waiters.is_empty() && self.signal.as_ref().is_none_or(|signal| !signal.has_bindings())
    }

    fn take_waiter(&mut self, dead: &mut Vec<Waiter>) -> Option<Waiter> {
        while let Some(waiter) = self.waiters.pop_front() {
            if waiter.remote.is_closed() || waiter.guard.swap(true, Ordering::AcqRel) {
                dead.push(waiter);
                continue;
            }
            return Some(waiter);
        }
        None
    }

    fn enqueue(&mut self, messages: Arc<[Message]>, front: bool) -> usize {
        self.queued_bytes += weight(&messages);
        if front {
            self.queue.push_front(messages);
        } else {
            self.queue.push_back(messages);
        }
        let mut dropped = 0;
        while self.queue.len() > MAX_QUEUED || (self.queued_bytes > MAX_QUEUED_BYTES && self.queue.len() > 1) {
            let Some(oldest) = self.queue.pop_front() else {
                break;
            };
            self.queued_bytes = self.queued_bytes.saturating_sub(weight(&oldest));
            dropped += 1;
        }
        if dropped == 0 {
            return 0;
        }
        let first = !self.warned;
        self.warned = true;
        if first { dropped } else { 0 }
    }
}

#[derive(Default)]
struct Bus {
    topics: Mutex<HashMap<String, Topic>>,
}

fn bus(role: NetworkRole) -> &'static Bus {
    match role {
        NetworkRole::Client => &CLIENT_BUS,
        NetworkRole::Server => &SERVER_BUS,
    }
}

fn weight(messages: &[Message]) -> usize {
    messages.iter().map(Message::weight).sum()
}

pub struct Delivery {
    pub delivered: bool,
    pub dropped: usize,
}

fn deliver(role: NetworkRole, topic: String, waiter: Waiter, messages: Arc<[Message]>) {
    let Waiter { remote, thread, .. } = waiter;
    remote.run(move |lua| {
        let thread = thread.get().clone();
        if thread.status() != ThreadStatus::Resumable {
            requeue(role, &topic, messages);
            return;
        }
        let Ok(runtime) = runtime_handle(lua) else {
            return;
        };
        let values = messages.clone();
        let args = ResumeArgs::success(ResumeArgs::Callback(Box::new(move |lua| message::restore_all(lua, &values))));
        runtime.scheduler.run(lua, Pending::resume(thread, args));
    });
}

fn requeue(role: NetworkRole, topic: &str, messages: Arc<[Message]>) {
    let mut dead = Vec::new();
    let waiter = {
        let mut topics = bus(role).topics.lock();
        let entry = topics.entry(topic.to_string()).or_default();
        let waiter = entry.take_waiter(&mut dead);
        if waiter.is_none() {
            entry.enqueue(messages.clone(), true);
        }
        waiter
    };
    drop(dead);
    if let Some(waiter) = waiter {
        deliver(role, topic.to_string(), waiter, messages);
    }
}

pub fn post(role: NetworkRole, topic: &str, messages: Arc<[Message]>) -> Delivery {
    let mut dead = Vec::new();
    let mut dropped = 0;
    let (waiter, signal) = {
        let mut topics = bus(role).topics.lock();
        if topics.len() >= 256 {
            topics.retain(|_, entry| !entry.idle());
        }
        let entry = topics.entry(topic.to_string()).or_default();
        let waiter = entry.take_waiter(&mut dead);
        let signal = entry.signal.clone().filter(GameBindableInput::has_bindings);
        if waiter.is_none() && signal.is_none() {
            dropped = entry.enqueue(messages.clone(), false);
        }
        (waiter, signal)
    };
    drop(dead);
    let delivered = waiter.is_some() || signal.is_some();
    if let Some(signal) = signal {
        signal.fire_args(message::builder(messages.clone()));
    }
    if let Some(waiter) = waiter {
        deliver(role, topic.to_string(), waiter, messages);
    }
    Delivery { delivered, dropped }
}

pub fn queued(role: NetworkRole, topic: &str) -> usize {
    bus(role).topics.lock().get(topic).map_or(0, |entry| entry.queue.len())
}

#[cfg(test)]
fn take_queued(role: NetworkRole, topic: &str) -> Option<Arc<[Message]>> {
    let mut topics = bus(role).topics.lock();
    let entry = topics.get_mut(topic)?;
    let messages = entry.queue.pop_front()?;
    entry.queued_bytes = entry.queued_bytes.saturating_sub(weight(&messages));
    if entry.queue.is_empty() {
        entry.warned = false;
    }
    Some(messages)
}

fn topic_signal(role: NetworkRole, topic: &str) -> GameBindableInput {
    let mut topics = bus(role).topics.lock();
    topics.entry(topic.to_string()).or_default().signal.get_or_insert_with(|| GameBindableInput::new("Message")).clone()
}

pub fn clear() {
    let topics: Vec<GameBindableInput> = TOPICS.lock().drain().map(|(_, signal)| signal).collect();
    for signal in topics {
        signal.disconnect_all();
    }
    for role in [NetworkRole::Client, NetworkRole::Server] {
        let drained: Vec<Topic> = bus(role).topics.lock().drain().map(|(_, topic)| topic).collect();
        for topic in &drained {
            if let Some(signal) = &topic.signal {
                signal.disconnect_all();
            }
        }
        drop(drained);
    }
    PARALLEL.lock().clear();
    parallel::reset();
}

pub fn post_async(topic: &str, message: Plain) -> bool {
    let templates = PARALLEL.lock().get(topic).cloned().unwrap_or_default();
    let delivered = !templates.is_empty();
    for template in templates {
        parallel::submit(template, message.clone());
    }
    let posted = post(NetworkRole::Client, topic, Arc::from(vec![plain_message(&message)]));
    delivered || posted.delivered
}

pub fn post_serial(topic: &str, message: Plain) -> bool {
    let Some(signal) = TOPICS.lock().get(topic).cloned().filter(GameBindableInput::has_bindings) else {
        return false;
    };
    let message = Arc::new(message);
    signal.fire_args(SignalArgs::Builder(Arc::new(move |lua| Ok(MultiValue::from_vec(vec![to_lua(lua, &message)?])))));
    true
}

fn unsubscribe(topic: &str, id: u64) -> bool {
    let mut parallel = PARALLEL.lock();
    let Some(list) = parallel.get_mut(topic) else {
        return false;
    };
    let before = list.len();
    list.retain(|template| template.id != id);
    let removed = list.len() != before;
    if list.is_empty() {
        parallel.remove(topic);
    }
    removed
}

fn subscribed(topic: &str, id: u64) -> bool {
    PARALLEL.lock().get(topic).is_some_and(|list| list.iter().any(|template| template.id == id))
}

pub struct LuaSubscription {
    topic: String,
    id: u64,
}

impl UserData for LuaSubscription {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field(MetaMethod::Type, "MessagingSubscription");
        fields.add_field_method_get("Topic", |_, this| Ok(this.topic.clone()));
        fields.add_field_method_get("Connected", |_, this| Ok(subscribed(&this.topic, this.id)));
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("Destroy", |_, this, ()| Ok(unsubscribe(&this.topic, this.id)));
        methods.add_meta_method(MetaMethod::ToString, |_, this, ()| Ok(format!("MessagingSubscription({})", this.topic)));
    }
}

fn loading_only(lua: &Lua) -> mlua::Result<Arc<super::RuntimeShared>> {
    let runtime = runtime_handle(lua)?;
    if !runtime.loading {
        return Err(Error::runtime("only LoadingService scripts can use SubscribeAsync"));
    }
    Ok(runtime)
}

fn client_only(lua: &Lua) -> mlua::Result<Arc<super::RuntimeShared>> {
    let runtime = runtime_handle(lua)?;
    if runtime.role != NetworkRole::Client {
        return Err(Error::runtime("MessagingService:SubscribeSerial is only available on the client for now"));
    }
    Ok(runtime)
}

fn receive(lua: &Lua, (thread, _, topic, timeout): (Thread, Instance, String, Option<f64>)) -> mlua::Result<MultiValue> {
    let runtime = runtime_handle(lua)?;
    let role = runtime.role;
    let immediate = timeout.is_some_and(|seconds| seconds <= 0.0);
    let guard = Arc::new(AtomicBool::new(false));
    let queued = {
        let mut topics = bus(role).topics.lock();
        let entry = topics.entry(topic.clone()).or_default();
        match entry.queue.pop_front() {
            Some(messages) => {
                entry.queued_bytes = entry.queued_bytes.saturating_sub(weight(&messages));
                if entry.queue.is_empty() {
                    entry.warned = false;
                }
                Some(messages)
            }
            None if immediate => return Ok(MultiValue::from_vec(vec![Value::Boolean(true)])),
            None => {
                entry.waiters.push_back(Waiter {
                    remote: runtime.scheduler.remote(),
                    thread: Owned::new(thread.clone(), runtime.scheduler.clone()),
                    guard: guard.clone(),
                });
                None
            }
        }
    };
    if let Some(messages) = queued {
        let mut values = message::restore_all(lua, &messages)?;
        values.push_front(Value::Boolean(true));
        return Ok(values);
    }
    if let Some(seconds) = timeout {
        runtime.scheduler.schedule(after(seconds), Pending::resume(thread, ResumeArgs::success(ResumeArgs::None)).guarded(guard));
    }
    Ok(MultiValue::from_vec(vec![Value::Boolean(false)]))
}

pub fn messaging_methods(lua: &Lua, wrap_yielding: &Function) -> mlua::Result<Vec<(&'static str, Function)>> {
    let receive: Function = wrap_yielding.call(lua.create_function(receive)?)?;
    Ok(vec![
        ("ReceiveAsync", receive),
        (
            "PostAsync",
            lua.create_function(|lua, (_, topic, values): (Instance, String, MultiValue)| {
                let runtime = runtime_handle(lua)?;
                let mut delivered = false;
                if runtime.role == NetworkRole::Client {
                    let templates = PARALLEL.lock().get(&topic).cloned().unwrap_or_default();
                    if !templates.is_empty() {
                        let plain = to_plain(values.front().unwrap_or(&Value::Nil), 0, &mut 0)?;
                        for template in templates {
                            parallel::submit(template, plain.clone());
                        }
                        delivered = true;
                    }
                }
                let messages = message::capture_all(lua, values.iter(), Mode::Strict)?;
                let posted = post(runtime.role, &topic, Arc::from(messages));
                if posted.dropped > 0 {
                    runtime.output.warn(format!("MessagingService topic \"{topic}\" has more than {MAX_QUEUED} unreceived messages; the oldest were dropped"));
                }
                Ok(delivered || posted.delivered)
            })?,
        ),
        (
            "Subscribe",
            lua.create_function(|lua, (_, topic, callback): (Instance, String, Function)| {
                let runtime = runtime_handle(lua)?;
                let signal = topic_signal(runtime.role, &topic);
                let id = format!("subscription_{}", NEXT.fetch_add(1, Ordering::Relaxed));
                let binding = signal.bind_lua(id, callback.clone(), runtime.scheduler.clone());
                runtime.track_binding(&callback, &binding);
                Ok(LuaBinding(binding))
            })?,
        ),
        (
            "GetQueuedCount",
            lua.create_function(|lua, (_, topic): (Instance, String)| Ok(queued(runtime_handle(lua)?.role, &topic)))?,
        ),
        (
            "PostSerial",
            lua.create_function(|lua, (_, topic, message): (Instance, String, Value)| {
                if runtime_handle(lua)?.role != NetworkRole::Client {
                    return Err(Error::runtime("MessagingService:PostSerial is only available on the client for now"));
                }
                let plain = to_plain(&message, 0, &mut 0)?;
                Ok(post_serial(&topic, plain))
            })?,
        ),
        (
            "SubscribeAsync",
            lua.create_function(|lua, (_, topic, callback): (Instance, String, Function)| {
                let runtime = loading_only(lua)?;
                let template = Arc::new(parallel::build_template(lua, &runtime, &callback, &topic)?);
                let id = template.id;
                PARALLEL.lock().entry(topic.clone()).or_default().push(template);
                Ok(LuaSubscription { topic, id })
            })?,
        ),
        (
            "SubscribeSerial",
            lua.create_function(|lua, (_, topic, callback): (Instance, String, Function)| {
                let runtime = client_only(lua)?;
                let signal = {
                    let mut topics = TOPICS.lock();
                    if topics.len() >= 64 {
                        topics.retain(|_, signal| signal.has_bindings());
                    }
                    topics.entry(topic).or_insert_with(|| GameBindableInput::new("Message")).clone()
                };
                let id = format!("subscription_{}", NEXT.fetch_add(1, Ordering::Relaxed));
                let binding = signal.bind_lua(id, callback.clone(), runtime.scheduler.clone());
                runtime.track_binding(&callback, &binding);
                Ok(LuaBinding(binding))
            })?,
        ),
    ])
}

crate::luau_types!(crate::typedefs::TypeSection::ClassMembers("MessagingService"), 0, r#"
function PostAsync(self, topic: string, ...: any): boolean
function ReceiveAsync(self, topic: string, timeout: number?): ...any
function Subscribe(self, topic: string, callback: (...any) -> ()): GameBinding
function GetQueuedCount(self, topic: string): number
function PostSerial(self, topic: string, message: any): boolean
function SubscribeAsync(self, topic: string, callback: (message: any) -> ()): MessagingSubscription
function SubscribeSerial(self, topic: string, callback: (message: any) -> ()): GameBinding
"#);

crate::luau_types!(crate::typedefs::TypeSection::Declarations, 61, r#"
declare extern type MessagingSubscription with
	Topic: string
	Connected: boolean
	function Destroy(self): boolean
end
"#);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_copy_plain_data_only() {
        let lua = Lua::new();
        let table = lua.create_table().unwrap();
        table.set("title", "Game started").unwrap();
        table.set("seconds", 5).unwrap();
        let nested = lua.create_table().unwrap();
        nested.push(true).unwrap();
        table.set("flags", nested).unwrap();
        let plain = to_plain(&Value::Table(table), 0, &mut 0).unwrap();
        let back = to_lua(&lua, &plain).unwrap();
        let Value::Table(back) = back else {
            panic!("expected a table");
        };
        assert_eq!(back.get::<String>("title").unwrap(), "Game started");
        assert_eq!(back.get::<f64>("seconds").unwrap(), 5.0);
        assert!(back.get::<mlua::Table>("flags").unwrap().get::<bool>(1).unwrap());
        let function = lua.create_function(|_, ()| Ok(())).unwrap();
        assert!(to_plain(&Value::Function(function), 0, &mut 0).is_err());
    }

    #[test]
    fn queued_messages_wait_for_a_receiver() {
        let topic = format!("queue-{}", NEXT.fetch_add(1, Ordering::Relaxed));
        let first = post(NetworkRole::Server, &topic, Arc::from(vec![Message::Number(1.0)]));
        let second = post(NetworkRole::Server, &topic, Arc::from(vec![Message::Number(2.0)]));
        assert!(!first.delivered && !second.delivered);
        assert_eq!(queued(NetworkRole::Server, &topic), 2);
        assert_eq!(queued(NetworkRole::Client, &topic), 0);
        let taken = take_queued(NetworkRole::Server, &topic).unwrap();
        assert!(matches!(taken[0], Message::Number(value) if value == 1.0));
        assert_eq!(queued(NetworkRole::Server, &topic), 1);
    }
}
