use std::collections::{HashMap, VecDeque};
use std::ffi::{CStr, CString, c_char, c_void};
use std::sync::LazyLock;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use parking_lot::Mutex;

use crate::signal::{GameBindableInput, SignalArgs};

pub const MESSAGE: i32 = 0;
pub const INVOKE: i32 = 1;
pub const API_VERSION: &CStr = c"shade-host 1";
const BACKLOG: usize = 256;

pub type Callback = unsafe extern "C" fn(kind: i32, id: u64, topic: *const c_char, json: *const c_char, user: *mut c_void);

#[derive(Clone, Copy)]
struct Link {
    callback: Callback,
    user: usize,
}

type Reply = Box<dyn FnOnce(Result<String, String>) + Send>;

static LINK: Mutex<Option<Link>> = Mutex::new(None);
static HOSTED: AtomicBool = AtomicBool::new(false);
static STOP: AtomicBool = AtomicBool::new(false);
static NEXT: AtomicU64 = AtomicU64::new(1);
static PENDING: LazyLock<Mutex<HashMap<u64, Reply>>> = LazyLock::new(Default::default);
static TOPICS: LazyLock<Mutex<HashMap<String, GameBindableInput>>> = LazyLock::new(Default::default);
static WAITING: LazyLock<Mutex<HashMap<String, VecDeque<String>>>> = LazyLock::new(Default::default);

pub fn mark_hosted() {
    HOSTED.store(true, Ordering::Release);
}

pub fn is_hosted() -> bool {
    HOSTED.load(Ordering::Acquire)
}

pub fn stop_requested() -> bool {
    STOP.load(Ordering::Acquire)
}

fn call(kind: i32, id: u64, topic: &str, json: &str) -> bool {
    let link = *LINK.lock();
    let Some(link) = link else {
        return false;
    };
    let (Ok(topic), Ok(json)) = (CString::new(topic), CString::new(json)) else {
        return false;
    };
    unsafe { (link.callback)(kind, id, topic.as_ptr(), json.as_ptr(), link.user as *mut c_void) };
    true
}

pub fn post(topic: &str, json: &str) -> bool {
    call(MESSAGE, 0, topic, json)
}

pub fn invoke(topic: &str, json: &str, reply: Reply) {
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    PENDING.lock().insert(id, reply);
    if !call(INVOKE, id, topic, json)
        && let Some(reply) = PENDING.lock().remove(&id)
    {
        reply(Err(String::from("no host program is connected; BuildService:InvokeAsync only works when the game runs as a shared library")));
    }
}

pub fn cancel(id: u64) {
    PENDING.lock().remove(&id);
}

pub fn next_id() -> u64 {
    NEXT.load(Ordering::Relaxed)
}

pub fn topic_signal(topic: &str) -> GameBindableInput {
    let mut topics = TOPICS.lock();
    if topics.len() >= 64 && !topics.contains_key(topic) {
        topics.retain(|_, signal| signal.has_bindings());
    }
    topics.entry(topic.to_string()).or_insert_with(|| GameBindableInput::new("HostMessage")).clone()
}

fn fire(signal: &GameBindableInput, json: String) {
    signal.fire_args(SignalArgs::Builder(std::sync::Arc::new(move |lua| {
        let value: serde_json::Value = serde_json::from_str(&json).unwrap_or(serde_json::Value::Null);
        Ok(mlua::MultiValue::from_vec(vec![crate::scripting::datastore_api::json_to_lua(lua, &value)?]))
    })));
}

pub fn deliver(topic: &str, json: String) {
    let signal = TOPICS.lock().get(topic).cloned().filter(GameBindableInput::has_bindings);
    match signal {
        Some(signal) => fire(&signal, json),
        None => {
            let mut waiting = WAITING.lock();
            let queue = waiting.entry(topic.to_string()).or_default();
            if queue.len() == BACKLOG {
                queue.pop_front();
            }
            queue.push_back(json);
        }
    }
}

pub fn flush_waiting(topic: &str) {
    let queued = WAITING.lock().remove(topic).unwrap_or_default();
    if queued.is_empty() {
        return;
    }
    let signal = topic_signal(topic);
    for json in queued {
        fire(&signal, json);
    }
}

pub fn clear_topics() {
    let topics: Vec<GameBindableInput> = TOPICS.lock().drain().map(|(_, signal)| signal).collect();
    for signal in topics {
        signal.disconnect_all();
    }
    WAITING.lock().clear();
}

unsafe fn text(pointer: *const c_char) -> Option<String> {
    if pointer.is_null() {
        return None;
    }
    unsafe { CStr::from_ptr(pointer) }.to_str().ok().map(str::to_string)
}

pub fn version() -> *const c_char {
    API_VERSION.as_ptr()
}

pub unsafe fn set_callback(callback: Option<Callback>, user: *mut c_void) {
    *LINK.lock() = callback.map(|callback| Link { callback, user: user as usize });
}

pub unsafe fn send(topic: *const c_char, json: *const c_char) -> i32 {
    let Some(topic) = (unsafe { text(topic) }) else {
        return -1;
    };
    let json = unsafe { text(json) }.unwrap_or_else(|| String::from("null"));
    if serde_json::from_str::<serde_json::Value>(&json).is_err() {
        return -2;
    }
    deliver(&topic, json);
    0
}

pub unsafe fn reply(id: u64, json: *const c_char, failed: i32) -> i32 {
    let Some(reply) = PENDING.lock().remove(&id) else {
        return -1;
    };
    let json = unsafe { text(json) }.unwrap_or_else(|| String::from("null"));
    if failed != 0 {
        reply(Err(json));
    } else if serde_json::from_str::<serde_json::Value>(&json).is_err() {
        reply(Err(String::from("the host replied with text that is not valid JSON")));
        return -2;
    } else {
        reply(Ok(json));
    }
    0
}

pub fn stop() {
    STOP.store(true, Ordering::Release);
}

pub unsafe fn arguments(argc: i32, argv: *const *const c_char) -> Vec<String> {
    if argv.is_null() || argc <= 0 {
        return Vec::new();
    }
    (0..argc as usize).filter_map(|index| unsafe { text(*argv.add(index)) }).collect()
}

pub unsafe fn folder(pointer: *const c_char) -> Option<std::path::PathBuf> {
    unsafe { text(pointer) }.filter(|path| !path.is_empty()).map(std::path::PathBuf::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    static SEEN: Mutex<Vec<(i32, u64, String, String)>> = Mutex::new(Vec::new());

    unsafe extern "C" fn record(kind: i32, id: u64, topic: *const c_char, json: *const c_char, _: *mut c_void) {
        let (topic, json) = unsafe { (text(topic).unwrap_or_default(), text(json).unwrap_or_default()) };
        SEEN.lock().push((kind, id, topic, json));
    }

    #[test]
    fn host_link_posts_invokes_and_replies() {
        unsafe { set_callback(Some(record), std::ptr::null_mut()) };
        assert!(post("score", "{\"points\":3}"));
        let answer: std::sync::Arc<Mutex<Option<Result<String, String>>>> = Default::default();
        let slot = answer.clone();
        invoke("lookup", "42", Box::new(move |result| *slot.lock() = Some(result)));
        let (kind, id, topic, _) = SEEN.lock().last().cloned().unwrap();
        assert_eq!((kind, topic.as_str()), (INVOKE, "lookup"));
        let reply_text = CString::new("{\"name\":\"Ann\"}").unwrap();
        assert_eq!(unsafe { reply(id, reply_text.as_ptr(), 0) }, 0);
        assert_eq!(*answer.lock(), Some(Ok(String::from("{\"name\":\"Ann\"}"))));
        assert_eq!(unsafe { reply(id, reply_text.as_ptr(), 0) }, -1);
        let bad = CString::new("{nope").unwrap();
        let topic = CString::new("t").unwrap();
        assert_eq!(unsafe { send(topic.as_ptr(), bad.as_ptr()) }, -2);
        unsafe { set_callback(None, std::ptr::null_mut()) };
        assert!(!post("score", "1"));
        assert_eq!(SEEN.lock()[0], (MESSAGE, 0, String::from("score"), String::from("{\"points\":3}")));
    }
}
