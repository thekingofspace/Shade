use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use mlua::{Error, Function, Lua, MultiValue, Thread, Value};

use super::datastore_api::{json_to_lua, lua_to_json};
use super::runtime_handle;
use super::scheduler::ResumeArgs;
use super::signal_api::LuaBinding;
use crate::host;
use crate::instance::Instance;

const DEFAULT_TIMEOUT: f64 = 30.0;
const MAX_TIMEOUT: f64 = 3600.0;

static NEXT: AtomicU64 = AtomicU64::new(1);

fn encode(value: &Value) -> mlua::Result<String> {
    let json = lua_to_json(value, 0).map_err(Error::runtime)?;
    serde_json::to_string(&json).map_err(|error| Error::runtime(error.to_string()))
}

fn topic_name(topic: String) -> mlua::Result<String> {
    if topic.is_empty() || topic.len() > 200 {
        return Err(Error::runtime("BuildService topics must be 1 to 200 characters"));
    }
    Ok(topic)
}

pub fn build_methods(lua: &Lua, wrap_yielding: &Function) -> mlua::Result<Vec<(&'static str, Function)>> {
    let invoke = lua.create_function(|lua, (thread, args): (Thread, MultiValue)| {
        let mut args = args.into_iter().skip(1);
        let topic = match args.next() {
            Some(Value::String(topic)) => topic_name(topic.to_str()?.to_string())?,
            _ => return Err(Error::runtime("BuildService:InvokeAsync needs a topic")),
        };
        let message = encode(&args.next().unwrap_or(Value::Nil))?;
        let timeout = match args.next() {
            Some(Value::Integer(seconds)) => seconds as f64,
            Some(Value::Number(seconds)) => seconds,
            _ => DEFAULT_TIMEOUT,
        };
        if !(timeout > 0.0) {
            return Err(Error::runtime("the timeout must be greater than 0"));
        }
        let remote = runtime_handle(lua)?.scheduler.remote();
        let done = Arc::new(AtomicBool::new(false));
        let id = host::next_id();
        let (reply_remote, reply_thread, reply_done) = (remote.clone(), thread.clone(), done.clone());
        host::invoke(
            &topic,
            &message,
            Box::new(move |result| {
                if reply_done.swap(true, Ordering::AcqRel) {
                    return;
                }
                let args = match result {
                    Ok(json) => ResumeArgs::success(ResumeArgs::Callback(Box::new(move |lua| {
                        let value: serde_json::Value = serde_json::from_str(&json).unwrap_or(serde_json::Value::Null);
                        Ok(MultiValue::from_vec(vec![json_to_lua(lua, &value)?]))
                    }))),
                    Err(message) => ResumeArgs::Failure(format!("the host program failed: {message}")),
                };
                reply_remote.resume(reply_thread, args);
            }),
        );
        let duration = Duration::from_secs_f64(timeout.min(MAX_TIMEOUT));
        crate::tasks::spawn(async move {
            tokio::time::sleep(duration).await;
            if !done.swap(true, Ordering::AcqRel) {
                host::cancel(id);
                remote.resume(thread, ResumeArgs::Failure(format!("the host program did not answer \"{topic}\" in time")));
            }
        });
        Ok(false)
    })?;
    Ok(vec![
        ("IsHosted", lua.create_function(|_, _: Instance| Ok(host::is_hosted()))?),
        (
            "PostAsync",
            lua.create_function(|_, (_, topic, message): (Instance, String, Value)| {
                let topic = topic_name(topic)?;
                Ok(host::post(&topic, &encode(&message)?))
            })?,
        ),
        ("InvokeAsync", wrap_yielding.call::<Function>(invoke)?),
        (
            "Subscribe",
            lua.create_function(|lua, (_, topic, callback): (Instance, String, Function)| {
                let topic = topic_name(topic)?;
                let runtime = runtime_handle(lua)?;
                let signal = host::topic_signal(&topic);
                let binding = signal.bind_lua(format!("host_{}", NEXT.fetch_add(1, Ordering::Relaxed)), callback.clone(), runtime.scheduler.clone());
                runtime.track_binding(&callback, &binding);
                host::flush_waiting(&topic);
                Ok(LuaBinding(binding))
            })?,
        ),
    ])
}

crate::luau_types!(crate::typedefs::TypeSection::ClassMembers("BuildService"), 0, r#"
function IsHosted(self): boolean
function PostAsync(self, topic: string, message: any): boolean
function InvokeAsync(self, topic: string, message: any, timeout: number?): any
function Subscribe(self, topic: string, callback: (message: any) -> ()): GameBinding
"#);
