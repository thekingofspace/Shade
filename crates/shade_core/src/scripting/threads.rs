use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, LazyLock, OnceLock, Weak};
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, bounded};
use mlua::{AnyUserData, Error, Function, IntoLua, Lua, MetaMethod, MultiValue, Thread, UserData, UserDataFields, UserDataMethods, Value};
use parking_lot::Mutex;

use super::message::{self, Message, Mode};
use super::run_api::FrameEvent;
use super::scheduler::{ResumeArgs, Scheduler, Target, error_message};
use super::signal_api::LuaSignal;
use super::{RuntimeConfig, ScriptRuntime, runtime_handle};
use crate::environment::Environment;
use crate::instance::classes::{DEFAULT_MAX_SPAWNABLES, DEFAULT_MAX_THREADS, DEFAULT_THREAD_TIMEOUT, HARD_MAX_THREADS, ScriptServiceState, ScriptState};
use crate::instance::{Instance, WeakInstance, game};
use crate::net::NetworkRole;
use crate::output::{OutputLevel, OutputSink};
use crate::scene::SceneDirector;
use crate::signal::{GameBindableInput, SignalArgs};

const TICK: Duration = Duration::from_micros(16_667);
const IDLE: Duration = Duration::from_millis(250);
const JOIN_TIMEOUT: Duration = Duration::from_secs(3);
const STACK_SIZE: usize = 8 << 20;
const UNLIMITED: Duration = Duration::from_secs(u32::MAX as u64);
const WAIT_KEY: &str = "shade.spawnedWait";
const SPAWN_WRAPPER: &str = r#"
local chunk, finish = ...
local traceback = debug.traceback
local function handler(message)
	return traceback(tostring(message), 2)
end
return function(...)
	finish(xpcall(chunk, handler, ...))
end
"#;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ThreadKind {
    Script,
    Spawned,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[repr(u8)]
enum Order {
    Run = 0,
    Close = 1,
    Kill = 2,
}

#[derive(Clone)]
struct Outcome {
    ok: bool,
    values: Arc<[Message]>,
}

pub struct ThreadControl {
    pub id: u64,
    pub kind: ThreadKind,
    pub name: String,
    pub signal_name: String,
    order: AtomicU8,
    close_timeout: Mutex<Duration>,
    scheduler: OnceLock<Scheduler>,
    running: AtomicBool,
    memory: AtomicUsize,
    close_handlers: AtomicBool,
    finished: GameBindableInput,
    outcome: Mutex<Option<Outcome>>,
    result: Mutex<Option<Outcome>>,
}

impl ThreadControl {
    fn new(id: u64, kind: ThreadKind, name: String, signal_name: String) -> Self {
        Self {
            id,
            kind,
            name,
            signal_name,
            order: AtomicU8::new(Order::Run as u8),
            close_timeout: Mutex::new(Duration::ZERO),
            scheduler: OnceLock::new(),
            running: AtomicBool::new(true),
            memory: AtomicUsize::new(0),
            close_handlers: AtomicBool::new(false),
            finished: GameBindableInput::new("Finished"),
            outcome: Mutex::new(None),
            result: Mutex::new(None),
        }
    }

    fn order(&self) -> Order {
        match self.order.load(Ordering::Acquire) {
            0 => Order::Run,
            1 => Order::Close,
            _ => Order::Kill,
        }
    }

    fn request(&self, order: Order) {
        self.order.fetch_max(order as u8, Ordering::AcqRel);
        if let Some(scheduler) = self.scheduler.get() {
            if order == Order::Kill {
                scheduler.halt();
            } else {
                scheduler.wake();
            }
        }
    }

    pub fn stop(&self) {
        self.request(Order::Kill);
    }

    pub fn is_running(&self) -> bool {
        self.running.load(Ordering::Acquire)
    }

    pub fn memory(&self) -> usize {
        self.memory.load(Ordering::Relaxed)
    }

    fn stopping(&self) -> bool {
        self.order() != Order::Run
    }

    fn record(&self, ok: bool, values: Vec<Message>) {
        let mut result = self.result.lock();
        if result.is_none() {
            *result = Some(Outcome { ok, values: Arc::from(values) });
        }
    }

    fn complete(&self) {
        let outcome = self.result.lock().take().unwrap_or_else(|| Outcome { ok: false, values: Arc::from(vec![Message::String(Arc::from(&b"the thread was stopped"[..]))]) });
        {
            let mut slot = self.outcome.lock();
            self.running.store(false, Ordering::Release);
            *slot = Some(outcome.clone());
        }
        self.memory.store(0, Ordering::Relaxed);
        self.finished.fire_args(outcome_args(&outcome));
    }
}

fn outcome_args(outcome: &Outcome) -> SignalArgs {
    let mut values = Vec::with_capacity(outcome.values.len() + 1);
    values.push(Message::Bool(outcome.ok));
    values.extend(outcome.values.iter().cloned());
    message::builder(Arc::from(values))
}

pub struct WorkerLink {
    pub(crate) control: Arc<ThreadControl>,
    pub(crate) arguments: Arc<[Message]>,
}

struct Worker {
    control: Arc<ThreadControl>,
    script: WeakInstance,
    join: Option<std::thread::JoinHandle<()>>,
    exited: Receiver<()>,
}

impl Worker {
    fn exited(&self) -> bool {
        !self.exited.is_empty() || self.join.as_ref().is_none_or(std::thread::JoinHandle::is_finished)
    }

    fn join(&mut self) {
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Disposition {
    Disabled,
    Ended,
    Refused,
}

struct Record {
    script: WeakInstance,
    disposition: Disposition,
}

pub struct ThreadHost {
    game: Instance,
    root: PathBuf,
    output: OutputSink,
    scenes: SceneDirector,
    environment: Option<Environment>,
    is_studio: bool,
    workers: Mutex<Vec<Worker>>,
    records: Mutex<Vec<Record>>,
    closed: AtomicBool,
}

static NEXT_ID: AtomicU64 = AtomicU64::new(1);
static CONTROLS: LazyLock<Mutex<Vec<Weak<ThreadControl>>>> = LazyLock::new(Default::default);

pub fn live_threads() -> usize {
    let mut controls = CONTROLS.lock();
    controls.retain(|control| control.upgrade().is_some_and(|control| control.is_running()));
    controls.len()
}

pub fn thread_memory() -> usize {
    CONTROLS.lock().iter().filter_map(Weak::upgrade).map(|control| control.memory()).sum()
}

pub struct Limits {
    pub max_threads: usize,
    pub max_spawnables: usize,
    pub timeout: Duration,
}

impl ThreadHost {
    pub fn new(game: Instance, config: &RuntimeConfig, output: OutputSink) -> Arc<Self> {
        Arc::new(Self {
            game,
            root: config.project_root.clone(),
            output,
            scenes: config.scenes.clone(),
            environment: config.environment.clone(),
            is_studio: config.is_studio,
            workers: Mutex::new(Vec::new()),
            records: Mutex::new(Vec::new()),
            closed: AtomicBool::new(false),
        })
    }

    pub fn game(&self) -> &Instance {
        &self.game
    }

    fn service(&self) -> Option<Instance> {
        game::get_service(&self.game, "ServerScriptService")
    }

    pub fn limits(&self) -> Limits {
        let state = self.service().and_then(|service| service.with_state(|state: &ScriptServiceState| (state.max_threads, state.max_spawnables, state.thread_timeout)));
        let (max_threads, max_spawnables, timeout) = state.unwrap_or((DEFAULT_MAX_THREADS, DEFAULT_MAX_SPAWNABLES, DEFAULT_THREAD_TIMEOUT));
        Limits {
            max_threads: max_threads.min(HARD_MAX_THREADS) as usize,
            max_spawnables: max_spawnables.min(HARD_MAX_THREADS) as usize,
            timeout: if timeout > 0.0 { Duration::from_secs_f64(timeout) } else { UNLIMITED },
        }
    }

    pub fn running(&self) -> Vec<Arc<ThreadControl>> {
        self.workers.lock().iter().filter(|worker| worker.control.is_running()).map(|worker| worker.control.clone()).collect()
    }

    fn counts(workers: &[Worker]) -> (usize, usize) {
        let live: Vec<&Worker> = workers.iter().filter(|worker| !worker.exited()).collect();
        (live.len(), live.iter().filter(|worker| worker.control.kind == ThreadKind::Spawned).count())
    }

    fn server_scripts(&self) -> Vec<Instance> {
        let Some(service) = self.service() else {
            return Vec::new();
        };
        service.cached_matching("server_threads", |instance| instance.class_name() == "ServerScript").iter().cloned().collect()
    }

    pub fn spawnables(&self, signal_name: &str) -> Vec<Instance> {
        self.game
            .cached_matching("spawnable_scripts", |instance| instance.class_name() == "SpawnableScript")
            .iter()
            .filter(|script| script.with_state(|state: &ScriptState| state.enabled && state.spawn_signal_name == signal_name).unwrap_or(false))
            .cloned()
            .collect()
    }

    fn wanted(&self, script: &Instance) -> bool {
        !script.is_destroyed()
            && script.with_state(|state: &ScriptState| state.enabled).unwrap_or(false)
            && self.service().is_some_and(|service| script.is_descendant_of(&service))
    }

    fn reap(&self) {
        let finished: Vec<Worker> = {
            let mut workers = self.workers.lock();
            workers.extract_if(.., |worker| worker.exited()).collect()
        };
        let mut records = self.records.lock();
        for mut worker in finished {
            worker.join();
            if worker.control.kind == ThreadKind::Script
                && let Some(script) = worker.script.upgrade()
                && !records.iter().any(|record| record.script.upgrade().as_ref() == Some(&script))
            {
                records.push(Record { script: script.downgrade(), disposition: Disposition::Ended });
            }
        }
    }

    pub fn maintain(self: &Arc<Self>) {
        if self.closed.load(Ordering::Acquire) {
            return;
        }
        self.reap();
        {
            let workers = self.workers.lock();
            let mut records = self.records.lock();
            for worker in workers.iter().filter(|worker| !worker.control.stopping()) {
                let script = worker.script.upgrade();
                match worker.control.kind {
                    ThreadKind::Script => {
                        let Some(script) = script else {
                            worker.control.stop();
                            continue;
                        };
                        if !self.wanted(&script) {
                            worker.control.stop();
                            records.retain(|record| record.script.upgrade().as_ref() != Some(&script));
                            if !script.is_destroyed() {
                                records.push(Record { script: script.downgrade(), disposition: Disposition::Disabled });
                            }
                        }
                    }
                    ThreadKind::Spawned => {
                        if script.is_none_or(|script| script.is_destroyed()) {
                            worker.control.stop();
                        }
                    }
                }
            }
            records.retain(|record| record.script.upgrade().is_some_and(|script| !script.is_destroyed()));
        }
        for script in self.server_scripts() {
            if !self.wanted(&script) {
                continue;
            }
            let disposition = self.records.lock().iter().find(|record| record.script.upgrade().as_ref() == Some(&script)).map(|record| record.disposition);
            if disposition == Some(Disposition::Ended) {
                continue;
            }
            if self.workers.lock().iter().any(|worker| worker.script.upgrade().as_ref() == Some(&script)) {
                continue;
            }
            match self.launch(&script, ThreadKind::Script, Arc::from(Vec::new())) {
                Ok(_) => self.records.lock().retain(|record| record.script.upgrade().as_ref() != Some(&script)),
                Err(message) => {
                    let mut records = self.records.lock();
                    if disposition != Some(Disposition::Refused) {
                        self.output.warn(format!("{} could not start: {message}", script.full_name()));
                        records.retain(|record| record.script.upgrade().as_ref() != Some(&script));
                        records.push(Record { script: script.downgrade(), disposition: Disposition::Refused });
                    }
                }
            }
        }
    }

    pub fn spawn_all(self: &Arc<Self>, scripts: &[Instance], arguments: Arc<[Message]>) -> Result<Vec<Arc<ThreadControl>>, String> {
        {
            let limits = self.limits();
            let workers = self.workers.lock();
            let (live, spawned) = Self::counts(&workers);
            if live + scripts.len() > limits.max_threads {
                return Err(format!("too many server threads are running ({live} of MaxThreads {})", limits.max_threads));
            }
            if spawned + scripts.len() > limits.max_spawnables {
                return Err(format!("too many spawned threads are running ({spawned} of MaxSpawnables {})", limits.max_spawnables));
            }
        }
        scripts.iter().map(|script| self.launch(script, ThreadKind::Spawned, arguments.clone())).collect()
    }

    fn launch(self: &Arc<Self>, script: &Instance, kind: ThreadKind, arguments: Arc<[Message]>) -> Result<Arc<ThreadControl>, String> {
        if self.closed.load(Ordering::Acquire) {
            return Err(String::from("the server is shutting down"));
        }
        let limits = self.limits();
        let mut workers = self.workers.lock();
        let (live, spawned) = Self::counts(&workers);
        if live >= limits.max_threads {
            return Err(format!("too many server threads are running ({live} of MaxThreads {})", limits.max_threads));
        }
        if kind == ThreadKind::Spawned && spawned >= limits.max_spawnables {
            return Err(format!("too many spawned threads are running ({spawned} of MaxSpawnables {})", limits.max_spawnables));
        }
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let signal_name = script.with_state(|state: &ScriptState| state.spawn_signal_name.clone()).unwrap_or_default();
        let control = Arc::new(ThreadControl::new(id, kind, script.name(), signal_name));
        let (sender, exited) = bounded(1);
        let host = self.clone();
        let worker_control = control.clone();
        let worker_script = script.clone();
        let timeout = limits.timeout;
        let join = std::thread::Builder::new()
            .name(match kind {
                ThreadKind::Script => format!("shade-thread-{id}"),
                ThreadKind::Spawned => format!("shade-spawn-{id}"),
            })
            .stack_size(STACK_SIZE)
            .spawn(move || {
                run_worker(&host, &worker_control, &worker_script, arguments, timeout);
                drop(host);
                worker_control.complete();
                let _ = sender.send(());
            })
            .map_err(|error| format!("the operating system refused a new thread: {error}"))?;
        CONTROLS.lock().push(Arc::downgrade(&control));
        workers.push(Worker { control: control.clone(), script: script.downgrade(), join: Some(join), exited });
        Ok(control)
    }

    pub fn has_close_handlers(&self) -> bool {
        self.workers.lock().iter().any(|worker| worker.control.close_handlers.load(Ordering::Acquire) && worker.control.is_running())
    }

    pub fn request_close(&self, timeout: Duration) {
        self.closed.store(true, Ordering::Release);
        for worker in self.workers.lock().iter() {
            *worker.control.close_timeout.lock() = timeout;
            worker.control.request(Order::Close);
        }
    }

    pub fn wait_closed(&self, deadline: Instant) {
        let receivers: Vec<Receiver<()>> = self.workers.lock().iter().map(|worker| worker.exited.clone()).collect();
        for receiver in receivers {
            let _ = receiver.recv_deadline(deadline);
        }
    }

    pub fn shutdown(&self) {
        self.closed.store(true, Ordering::Release);
        let mut workers = std::mem::take(&mut *self.workers.lock());
        for worker in &workers {
            worker.control.request(Order::Kill);
        }
        let deadline = Instant::now() + JOIN_TIMEOUT;
        for worker in &mut workers {
            if worker.exited.recv_deadline(deadline).is_ok() || worker.join.as_ref().is_some_and(std::thread::JoinHandle::is_finished) {
                worker.join();
            } else {
                self.output.warn(format!("Server thread {} did not stop within {} s and was left behind", worker.control.name, JOIN_TIMEOUT.as_secs()));
                worker.join.take();
            }
        }
        self.records.lock().clear();
    }
}

fn source_label(control: &ThreadControl) -> String {
    match control.kind {
        ThreadKind::Script => format!("Server:Thread {}", control.name),
        ThreadKind::Spawned => format!("Server:Spawn {}", control.name),
    }
}

fn run_worker(host: &Arc<ThreadHost>, control: &Arc<ThreadControl>, script: &Instance, arguments: Arc<[Message]>, timeout: Duration) {
    if control.stopping() {
        return;
    }
    let output = host.output.with_source(&source_label(control));
    let mut config = RuntimeConfig::new(host.root.clone(), output.clone(), host.scenes.clone())
        .with_role(NetworkRole::Server)
        .with_environment(host.environment.clone())
        .in_studio(host.is_studio)
        .without_behaviours();
    config.worker = Some((host.clone(), Arc::new(WorkerLink { control: control.clone(), arguments: arguments.clone() })));
    let runtime = match ScriptRuntime::new(host.game.clone(), config) {
        Ok(runtime) => runtime,
        Err(error) => {
            output.error(format!("{} could not start its thread: {}", script.full_name(), error_message(&error)));
            control.record(false, vec![Message::String(Arc::from(error_message(&error).as_bytes()))]);
            return;
        }
    };
    runtime.scheduler().set_execution_budget(timeout);
    let _ = control.scheduler.set(runtime.scheduler().clone());
    if control.order() == Order::Kill {
        runtime.scheduler().halt();
    }
    let main_done = Arc::new(AtomicBool::new(false));
    match control.kind {
        ThreadKind::Script => runtime.run_script(script),
        ThreadKind::Spawned => {
            let (script, control, done) = (script.clone(), control.clone(), main_done.clone());
            runtime.after_setup(move |runtime| launch_spawned(runtime, &script, &control, arguments, done));
        }
    }
    let mut next_frame = Instant::now();
    let mut last_frame = Instant::now();
    loop {
        match control.order() {
            Order::Kill => break,
            Order::Close => {
                let timeout = *control.close_timeout.lock();
                runtime.close(timeout);
                break;
            }
            Order::Run => {}
        }
        let now = Instant::now();
        let frame = now >= next_frame;
        let delta = now.duration_since(last_frame).as_secs_f64();
        if frame {
            runtime.fire_frame_event(FrameEvent::PreSimulation, delta);
        }
        runtime.step();
        if frame {
            runtime.fire_frame_event(FrameEvent::Heartbeat, delta);
            last_frame = now;
            next_frame = (next_frame + TICK).max(now);
        }
        control.memory.store(runtime.lua().used_memory(), Ordering::Relaxed);
        control.close_handlers.store(runtime.has_close_handlers(), Ordering::Release);
        if main_done.load(Ordering::Acquire) {
            break;
        }
        let ticking = runtime.shared().run_events.heartbeat.has_bindings()
            || runtime.shared().run_events.pre_simulation.has_bindings()
            || !runtime.shared().update_signals.lock().is_empty();
        let deadline = if ticking { next_frame } else { Instant::now() + IDLE };
        runtime.scheduler().park(runtime.lua(), deadline);
    }
    runtime.scheduler().halt();
    drop(runtime);
}

fn launch_spawned(runtime: &ScriptRuntime, script: &Instance, control: &Arc<ThreadControl>, arguments: Arc<[Message]>, done: Arc<AtomicBool>) {
    let shared = runtime.shared().clone();
    let path = match shared.source_path_of(script) {
        Ok(path) => path,
        Err(message) => {
            shared.output.error(message.clone());
            control.record(false, vec![Message::String(Arc::from(message.as_bytes()))]);
            done.store(true, Ordering::Release);
            return;
        }
    };
    shared.remember_chunk(&script.full_name(), &path);
    let script = script.clone();
    let control = control.clone();
    let launch = move |lua: &Lua, chunk: Result<super::Chunk, String>| {
        let Ok(runtime) = runtime_handle(lua) else {
            return;
        };
        let started = chunk.and_then(|chunk| {
            let function = super::instantiate_chunk(lua, Some(&script), &script.full_name(), &chunk).map_err(|error| error_message(&error))?;
            let wrapped = wrap_main(lua, function, control.clone(), done.clone()).map_err(|error| error_message(&error))?;
            let messages = arguments.clone();
            runtime
                .scheduler
                .spawn(lua, Target::Function(wrapped), ResumeArgs::Callback(Box::new(move |lua| message::restore_all(lua, &messages))))
                .map_err(|error| error_message(&error))
        });
        if let Err(message) = started {
            runtime.output.error(message.clone());
            control.record(false, vec![Message::String(Arc::from(message.as_bytes()))]);
            done.store(true, Ordering::Release);
        }
    };
    match shared.cached_chunk(&path) {
        Some(chunk) => launch(runtime.lua(), Ok(chunk)),
        None => shared.load_chunk(path, launch),
    }
}

fn wrap_main(lua: &Lua, chunk: Function, control: Arc<ThreadControl>, done: Arc<AtomicBool>) -> mlua::Result<Function> {
    let finish = lua.create_function(move |lua, values: MultiValue| {
        let mut values = values.into_iter();
        let ok = matches!(values.next(), Some(Value::Boolean(true)));
        let rest: Vec<Value> = values.collect();
        if ok {
            let captured = message::capture_all(lua, rest.iter(), Mode::Lossy).unwrap_or_default();
            control.record(true, captured);
        } else {
            let text = rest.first().map(|value| value.to_string().unwrap_or_default()).unwrap_or_default();
            if !control.stopping() {
                let runtime = runtime_handle(lua)?;
                let location = crate::output::parse_location(&text).map(|(chunk, line)| runtime.locate(chunk, line));
                runtime.output.write(OutputLevel::Error, text.clone(), false, location);
            }
            let first = text.lines().next().unwrap_or_default().to_string();
            control.record(false, vec![Message::String(Arc::from(first.as_bytes()))]);
        }
        done.store(true, Ordering::Release);
        Ok(())
    })?;
    lua.load(SPAWN_WRAPPER).set_name("=ShadeSpawn").call((chunk, finish))
}

pub struct LuaSpawnedThread(pub Arc<ThreadControl>);

impl UserData for LuaSpawnedThread {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field(MetaMethod::Type, "SpawnedThread");
        fields.add_field_method_get("Id", |_, this| Ok(this.0.id));
        fields.add_field_method_get("Name", |_, this| Ok(this.0.name.clone()));
        fields.add_field_method_get("SignalName", |_, this| Ok(this.0.signal_name.clone()));
        fields.add_field_method_get("Running", |_, this| Ok(this.0.is_running()));
        fields.add_field_method_get("Finished", |_, this| Ok(LuaSignal(this.0.finished.clone())));
        fields.add_field_method_get("Memory", |_, this| Ok(this.0.memory() as f64 / 1024.0));
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("Stop", |_, this, ()| {
            let running = this.0.is_running();
            this.0.stop();
            Ok(running)
        });
        methods.add_meta_method(MetaMethod::Index, |lua, _, key: String| match key.as_str() {
            "Wait" => wait_function(lua).map(Value::Function),
            _ => Err(Error::runtime(format!("{key} is not a valid member of SpawnedThread"))),
        });
        methods.add_meta_method(MetaMethod::ToString, |_, this, ()| Ok(format!("SpawnedThread {} #{}", this.0.name, this.0.id)));
        methods.add_meta_method(MetaMethod::Eq, |_, this, other: AnyUserData| Ok(other.borrow::<LuaSpawnedThread>().is_ok_and(|other| other.0.id == this.0.id)));
    }
}

fn wait_function(lua: &Lua) -> mlua::Result<Function> {
    if let Some(function) = lua.named_registry_value::<Option<Function>>(WAIT_KEY)? {
        return Ok(function);
    }
    let implementation = lua.create_function(|lua, (thread, this): (Thread, AnyUserData)| {
        let control = this.borrow::<LuaSpawnedThread>()?.0.clone();
        let outcome = control.outcome.lock();
        if let Some(outcome) = outcome.as_ref() {
            let mut values = vec![Value::Boolean(outcome.ok)];
            values.extend(message::restore_all(lua, &outcome.values)?);
            values.insert(0, Value::Boolean(true));
            return Ok(MultiValue::from_vec(values));
        }
        control.finished.resume_on_fire(thread, runtime_handle(lua)?.scheduler.clone());
        drop(outcome);
        Ok(MultiValue::from_vec(vec![Value::Boolean(false)]))
    })?;
    let function = runtime_handle(lua)?.wrap_yielding(implementation)?;
    lua.set_named_registry_value(WAIT_KEY, &function)?;
    Ok(function)
}

fn host_of(lua: &Lua) -> mlua::Result<Arc<ThreadHost>> {
    let runtime = runtime_handle(lua)?;
    if runtime.role != NetworkRole::Server {
        return Err(Error::runtime("LaunchSpawnable is only available on the server"));
    }
    runtime.threads.clone().ok_or_else(|| Error::runtime("this server runtime can't launch threads"))
}

pub fn data_model_methods(lua: &Lua) -> mlua::Result<Vec<(&'static str, Function)>> {
    Ok(vec![
        (
            "LaunchSpawnable",
            lua.create_function(|lua, (_, name, arguments): (Instance, String, MultiValue)| {
                let host = host_of(lua)?;
                let messages: Arc<[Message]> = Arc::from(message::capture_all(lua, arguments.iter(), Mode::Strict)?);
                let scripts = host.spawnables(&name);
                if scripts.is_empty() {
                    return Err(Error::runtime(format!("no enabled SpawnableScript has SpawnSignalName \"{name}\"")));
                }
                let controls = host.spawn_all(&scripts, messages).map_err(Error::runtime)?;
                controls.into_iter().map(|control| LuaSpawnedThread(control).into_lua(lua)).collect::<mlua::Result<Vec<_>>>().map(MultiValue::from_vec)
            })?,
        ),
        (
            "GetLaunchArguments",
            lua.create_function(|lua, _: Instance| {
                let runtime = runtime_handle(lua)?;
                match &runtime.worker {
                    Some(link) => message::restore_all(lua, &link.arguments),
                    None => Ok(MultiValue::new()),
                }
            })?,
        ),
        (
            "GetSpawnedThreads",
            lua.create_function(|lua, (_, name): (Instance, Option<String>)| {
                let host = host_of(lua)?;
                host.running()
                    .into_iter()
                    .filter(|control| control.kind == ThreadKind::Spawned && name.as_ref().is_none_or(|name| &control.signal_name == name))
                    .map(|control| LuaSpawnedThread(control).into_lua(lua))
                    .collect::<mlua::Result<Vec<_>>>()
            })?,
        ),
        (
            "IsServerThread",
            lua.create_function(|lua, _: Instance| Ok(runtime_handle(lua)?.worker.is_some()))?,
        ),
        (
            "GetCurrentThread",
            lua.create_function(|lua, _: Instance| Ok(runtime_handle(lua)?.worker.as_ref().map(|link| LuaSpawnedThread(link.control.clone()))))?,
        ),
    ])
}

crate::luau_types!(crate::typedefs::TypeSection::ClassMembers("DataModel"), 20, r#"
function LaunchSpawnable(self, signalName: string, ...: any): ...SpawnedThread
function GetLaunchArguments(self): ...any
function GetSpawnedThreads(self, signalName: string?): { SpawnedThread }
function IsServerThread(self): boolean
function GetCurrentThread(self): SpawnedThread?
"#);

crate::luau_types!(crate::typedefs::TypeSection::Declarations, 62, r#"
declare extern type SpawnedThread with
	Id: number
	Name: string
	SignalName: string
	Running: boolean
	Memory: number
	Finished: GameBindableInput<boolean, ...any>
	function Stop(self): boolean
	function Wait(self): (boolean, ...any)
end
"#);
