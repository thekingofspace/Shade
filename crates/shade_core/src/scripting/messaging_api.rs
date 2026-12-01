use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock};

use mlua::{Error, Function, Lua, MetaMethod, MultiValue, UserData, UserDataFields, UserDataMethods, Value};
use parking_lot::Mutex;

use super::parallel::{self, Template};
use super::runtime_handle;
use super::signal_api::LuaBinding;
use crate::instance::Instance;
use crate::net::NetworkRole;
use crate::signal::{GameBindableInput, SignalArgs};

const MAX_DEPTH: usize = 32;
const MAX_ENTRIES: usize = 100_000;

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

static TOPICS: LazyLock<Mutex<HashMap<String, GameBindableInput>>> = LazyLock::new(Default::default);
static PARALLEL: LazyLock<Mutex<HashMap<String, Vec<Arc<Template>>>>> = LazyLock::new(Default::default);
static NEXT: AtomicU64 = AtomicU64::new(1);

pub fn clear() {
    let topics: Vec<GameBindableInput> = TOPICS.lock().drain().map(|(_, signal)| signal).collect();
    for signal in topics {
        signal.disconnect_all();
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
    delivered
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

pub fn messaging_methods(lua: &Lua) -> mlua::Result<Vec<(&'static str, Function)>> {
    Ok(vec![
        (
            "PostAsync",
            lua.create_function(|lua, (_, topic, message): (Instance, String, Value)| {
                if runtime_handle(lua)?.role != NetworkRole::Client {
                    return Err(Error::runtime("MessagingService:PostAsync is only available on the client for now"));
                }
                let plain = to_plain(&message, 0, &mut 0)?;
                Ok(post_async(&topic, plain))
            })?,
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
function PostAsync(self, topic: string, message: any): boolean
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
}
