pub mod alloc_api;
mod alloc_raw;
pub mod animation_api;
pub mod asset_api;
pub mod connection_api;
pub mod convert;
pub mod datatypes_api;
pub mod enum_api;
pub mod environment_api;
mod globals_api;
pub mod input_api;
pub mod instance_api;
pub mod network_api;
pub mod ray_api;
mod require;
pub mod run_api;
pub mod scheduler;
pub mod sar_api;
pub mod signal_api;
pub mod datastore_api;
pub mod datasection_api;
pub mod build_api;
pub(crate) mod class_api;
pub mod behaviour;
pub mod expose;
pub mod expose_source;
pub mod random_api;
pub mod debris_api;
pub mod physics_api;
pub mod popup_api;
pub mod preload_api;
pub mod nanite_api;
pub mod overlap_api;
pub mod print_api;
pub mod messaging_api;
pub mod message;
pub mod parallel;
pub mod threads;
pub mod shader_api;
pub mod sound_api;
pub mod video_api;
pub mod udim_api;
pub mod sequence_api;
pub mod task_api;
pub mod trail_api;
pub mod vector2_api;
pub mod world_api;
pub mod light_effects_api;
pub mod terrain_api;
pub mod voxel_api;
pub mod editable_api;
pub mod heap_api;
pub mod http_api;

use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::path::PathBuf;
use std::sync::Arc;

use bevy::prelude::{Res, Resource};
use mlua::chunk::{ChunkMode, Compiler};
use mlua::{Error, FromLuaMulti, Function, IntoLuaMulti, Lua, MultiValue, Table, Thread, Value};
use parking_lot::Mutex;

use crate::extension::extensions;
use crate::instance::{BaseScript, ClassHandle, DataModel, Instance, MethodTable, ModuleScript, Script, game};
use crate::environment::Environment;
use crate::net::{ConnectionSlot, NetworkHub, NetworkRole};
use crate::output::{OutputLevel, OutputLocation, OutputSink};
use crate::scene::SceneDirector;
use crate::tasks::{async_runtime, spawn_blocking};
use require::ModuleCache;
use scheduler::{ResumeArgs, Scheduler, Target, error_message};

const PRELUDE: &str = include_str!("prelude.luau");

pub type RuntimeHandle = Arc<RuntimeShared>;

pub(crate) struct Attached {
    container: crate::instance::WeakInstance,
    behaviour: crate::instance::WeakInstance,
    pub(crate) copy: Instance,
}

pub(crate) struct PendingStart {
    script: crate::instance::WeakInstance,
    since: std::time::Instant,
    warned: bool,
}

const YIELD_WARNING: std::time::Duration = std::time::Duration::from_secs(5);

pub(crate) enum Deferred {
    Script(Instance),
    Thread(Thread),
    Job(Box<dyn FnOnce(&ScriptRuntime) + Send>),
}
pub type Chunk = Arc<[u8]>;

pub struct RuntimeShared {
    pub scheduler: Scheduler,
    pub game: Instance,
    pub output: OutputSink,
    pub project_root: PathBuf,
    pub scenes: SceneDirector,
    pub role: NetworkRole,
    pub network: Option<Arc<network_api::NetworkState>>,
    pub connections: Option<Arc<connection_api::ConnectionRuntime>>,
    pub environment: Option<Environment>,
    pub is_studio: bool,
    pub loading: bool,
    pub run_events: run_api::RunEvents,
    pub input: input_api::InputSignals,
    pub(crate) owned_bindings: Arc<Mutex<HashMap<uuid::Uuid, OwnedBindings>>>,
    pub(crate) close_handlers: Mutex<Vec<Function>>,
    pub(crate) exit_requested: std::sync::atomic::AtomicBool,
    persistent: Option<PersistentGlobals>,
    memory_root: Table,
    instance_cache: Table,
    wrap_yielding: Function,
    pub(crate) methods: MethodTable<Function>,
    pub(crate) signal_wait: Function,
    pub(crate) module_runner: Function,
    pub(crate) module_settle: Function,
    pub(crate) modules: Mutex<ModuleCache>,
    pub(crate) sources: Mutex<HashMap<String, Arc<str>>>,
    pub(crate) chunk_paths: Mutex<HashMap<String, String>>,
    script_paths: Mutex<HashMap<String, Arc<str>>>,
    pub(crate) behaviours: bool,
    pub(crate) behaviour_scan: std::sync::atomic::AtomicBool,
    behaviour_settled: Mutex<Option<(u64, u64)>>,
    gc_completed: std::sync::atomic::AtomicU64,
    gc_round: std::sync::atomic::AtomicU64,
    gc_cycles: std::sync::atomic::AtomicU32,
    script_owners: Mutex<Vec<(usize, crate::instance::WeakInstance)>>,
    pub(crate) attached: Mutex<HashMap<usize, Attached>>,
    pub(crate) script_data: Table,
    pub(crate) update_signals: Mutex<Vec<(crate::instance::WeakInstance, crate::signal::GameBindableInput)>>,
    pub(crate) pending_starts: Mutex<Vec<PendingStart>>,
    pub(crate) setup_waiting: Mutex<Vec<Deferred>>,
    pub(crate) asset_added: crate::signal::GameBindableInput,
    asset_events: crossbeam_channel::Receiver<crate::assets::Asset>,
    pub(crate) resume_ok: Table,
    pub(crate) resume_fail: Table,
    chunks: Mutex<HashMap<String, Chunk>>,
    asset_folder: std::sync::OnceLock<crate::vfs::Vfs>,
    pub(crate) classes: class_api::ClassRuntime,
    pub(crate) threads: Option<Arc<threads::ThreadHost>>,
    pub(crate) worker: Option<Arc<threads::WorkerLink>>,
    dead_scripts: Arc<Mutex<Vec<usize>>>,
    pub(crate) members: Mutex<instance_api::MemberCache>,
}

#[derive(Default)]
pub(crate) struct OwnedBindings {
    bindings: Vec<crate::signal::Binding>,
    prune_at: usize,
}

const OWNED_PRUNE_FLOOR: usize = 16;

#[derive(Clone, Default)]
pub struct PersistentGlobals(Arc<Mutex<Vec<u8>>>, crate::sar::KeptSars);

impl PersistentGlobals {
    pub fn clear(&self) {
        self.0.lock().clear();
        self.1.clear();
    }

    pub fn kept_sars(&self) -> &crate::sar::KeptSars {
        &self.1
    }

    pub fn is_empty(&self) -> bool {
        self.0.lock().is_empty()
    }
}

impl RuntimeShared {
    pub(crate) fn track_binding(&self, callback: &Function, binding: &crate::signal::Binding) {
        let Some(owner) = callback.environment().and_then(|environment| environment.raw_get::<Option<Instance>>("script").ok().flatten()) else {
            return;
        };
        self.own_binding(&owner, binding);
    }

    pub(crate) fn script_key(script: &Instance) -> mlua::LightUserData {
        mlua::LightUserData(script.ptr_id() as *mut std::ffi::c_void)
    }

    pub(crate) fn script_value(&self, script: &Instance, field: &str) -> mlua::Result<Value> {
        match self.script_data.raw_get::<Value>(Self::script_key(script))? {
            Value::Table(data) => data.raw_get(field),
            _ => Ok(Value::Nil),
        }
    }

    pub(crate) fn set_script_value(&self, lua: &Lua, script: &Instance, field: &str, value: Value) -> mlua::Result<()> {
        let key = Self::script_key(script);
        let data = match self.script_data.raw_get::<Value>(key)? {
            Value::Table(data) => data,
            _ => {
                let data = lua.create_table()?;
                self.script_data.raw_set(key, &data)?;
                self.script_owners.lock().push((script.ptr_id(), script.downgrade()));
                let dead = self.dead_scripts.clone();
                let id = script.ptr_id();
                script.signals().destroying.bind_native_once(move |_| dead.lock().push(id));
                data
            }
        };
        data.raw_set(field, value)
    }

    pub(crate) fn update_signal(&self, script: &Instance) -> crate::signal::GameBindableInput {
        let signal = script.signals().named("Update");
        let mut list = self.update_signals.lock();
        if !list.iter().any(|(owner, _)| owner.upgrade().as_ref() == Some(script)) {
            list.push((script.downgrade(), signal.clone()));
        }
        signal
    }

    pub(crate) fn fire_updates(&self, delta: f64) -> bool {
        let live: Vec<crate::signal::GameBindableInput> = {
            let mut list = self.update_signals.lock();
            list.retain(|(owner, _)| owner.upgrade().is_some_and(|owner| !owner.is_destroyed()));
            list.iter().filter(|(_, signal)| signal.has_bindings()).map(|(_, signal)| signal.clone()).collect()
        };
        for signal in &live {
            signal.fire(vec![crate::instance::Variant::Number(delta)]);
        }
        !live.is_empty()
    }

    pub(crate) fn own_binding(&self, owner: &Instance, binding: &crate::signal::Binding) {
        let first = {
            let mut owned = self.owned_bindings.lock();
            let first = !owned.contains_key(&owner.uuid());
            let entry = owned.entry(owner.uuid()).or_default();
            if entry.bindings.len() >= entry.prune_at {
                entry.bindings.retain(crate::signal::Binding::is_connected);
                entry.prune_at = (entry.bindings.len() * 2).max(OWNED_PRUNE_FLOOR);
                crate::memory::shrink_vec(&mut entry.bindings);
            }
            entry.bindings.push(binding.clone());
            first
        };
        if first {
            let owned = self.owned_bindings.clone();
            let uuid = owner.uuid();
            owner.signals().destroying.bind_native_once(move |_| {
                let removed = owned.lock().remove(&uuid);
                if let Some(entry) = removed {
                    crate::gc::note_debt(entry.bindings.len());
                    for binding in entry.bindings {
                        binding.destroy();
                    }
                }
            });
        }
    }

    fn clear_dead_scripts(&self) {
        let dead: Vec<usize> = std::mem::take(&mut *self.dead_scripts.lock());
        for key in dead {
            let _ = self.script_data.raw_set(mlua::LightUserData(key as *mut std::ffi::c_void), Value::Nil);
        }
    }

    pub fn is_server_thread(&self) -> bool {
        self.worker.is_some()
    }

    pub fn thread_host(&self) -> Option<&Arc<threads::ThreadHost>> {
        self.threads.as_ref()
    }

    fn owns_threads(&self) -> Option<&Arc<threads::ThreadHost>> {
        self.threads.as_ref().filter(|_| self.worker.is_none())
    }

    fn prune_script_data(&self) {
        let dead: Vec<usize> = {
            let mut owners = self.script_owners.lock();
            let dead = owners.iter().filter(|(_, owner)| owner.upgrade().is_none()).map(|(key, _)| *key).collect();
            owners.retain(|(_, owner)| owner.upgrade().is_some());
            crate::memory::shrink_vec(&mut owners);
            dead
        };
        for key in dead {
            let _ = self.script_data.raw_set(mlua::LightUserData(key as *mut std::ffi::c_void), Value::Nil);
        }
        self.modules.lock().prune();
        self.classes.prune();
    }
}

pub struct RuntimeConfig {
    pub project_root: PathBuf,
    pub is_studio: bool,
    pub persistent: Option<PersistentGlobals>,
    pub output: OutputSink,
    pub scenes: SceneDirector,
    pub role: NetworkRole,
    pub connection: Option<ConnectionSlot>,
    pub environment: Option<Environment>,
    pub loading: bool,
    pub behaviours: bool,
    pub threads: bool,
    pub(crate) worker: Option<(Arc<threads::ThreadHost>, Arc<threads::WorkerLink>)>,
}

impl RuntimeConfig {
    pub fn new(project_root: impl Into<PathBuf>, output: OutputSink, scenes: SceneDirector) -> Self {
        Self {
            project_root: project_root.into(),
            is_studio: false,
            persistent: None,
            output,
            scenes,
            role: NetworkRole::Client,
            connection: None,
            environment: None,
            loading: false,
            behaviours: true,
            threads: false,
            worker: None,
        }
    }

    pub fn with_threads(mut self, threads: bool) -> Self {
        self.threads = threads;
        self
    }

    pub fn without_behaviours(mut self) -> Self {
        self.behaviours = false;
        self
    }

    pub fn for_loading(mut self) -> Self {
        self.loading = true;
        self
    }

    pub fn in_studio(mut self, is_studio: bool) -> Self {
        self.is_studio = is_studio;
        self
    }

    pub fn with_persistent(mut self, persistent: Option<PersistentGlobals>) -> Self {
        self.persistent = persistent;
        self
    }

    pub fn with_connection(mut self, connection: Option<ConnectionSlot>) -> Self {
        self.connection = connection;
        self
    }

    pub fn with_environment(mut self, environment: Option<Environment>) -> Self {
        self.environment = environment;
        self
    }

    pub fn with_role(mut self, role: NetworkRole) -> Self {
        self.role = role;
        self
    }

    pub fn with_network(mut self, network: Option<NetworkHub>) -> Self {
        self.connection = network.map(|hub| crate::net::connection_slot(Some(hub)));
        self
    }
}

const WRAP_YIELDING_KEY: &str = "shade.wrapYielding";
const PROXY_BACKING_FIELD: &str = "__shadebacking";

pub fn unproxy(table: &Table) -> Table {
    table
        .metatable()
        .and_then(|meta| meta.raw_get::<Option<Table>>(PROXY_BACKING_FIELD).ok().flatten())
        .and_then(|backing| backing.raw_get::<Option<Table>>(table.clone()).ok().flatten())
        .unwrap_or_else(|| table.clone())
}

pub fn async_function<A, R, F, Fut>(lua: &Lua, function: F) -> mlua::Result<Function>
where
    A: FromLuaMulti + 'static,
    R: IntoLuaMulti + Send + 'static,
    F: Fn(A) -> Fut + Send + 'static,
    Fut: Future<Output = mlua::Result<R>> + Send + 'static,
{
    let implementation = lua.create_function(move |lua, (thread, args): (Thread, MultiValue)| {
        let args = A::from_lua_multi(args, lua)?;
        let future = function(args);
        let remote = runtime_handle(lua)?.scheduler.remote();
        async_runtime().spawn(async move {
            let args = match future.await {
                Ok(values) => ResumeArgs::success(ResumeArgs::Callback(Box::new(move |lua| values.into_lua_multi(lua)))),
                Err(error) => ResumeArgs::Failure(error_message(&error)),
            };
            remote.resume(thread, args);
        });
        Ok(false)
    })?;
    let wrap: Function = lua.named_registry_value(WRAP_YIELDING_KEY)?;
    wrap.call(implementation)
}

pub fn runtime_handle(lua: &Lua) -> mlua::Result<RuntimeHandle> {
    lua.app_data_ref::<RuntimeHandle>()
        .map(|handle| handle.clone())
        .ok_or_else(|| Error::runtime("this Lua state is not attached to a Shade runtime"))
}

impl RuntimeShared {
    pub fn asset_folder(&self) -> crate::vfs::Vfs {
        self.asset_folder.get_or_init(|| crate::vfs::Vfs::new(self.project_root.join(crate::project::ASSETS_DIR))).clone()
    }

    pub fn instance_cache(&self) -> Option<Table> {
        Some(self.instance_cache.clone())
    }

    pub fn wrap_yielding(&self, implementation: Function) -> mlua::Result<Function> {
        self.wrap_yielding.call(implementation)
    }

    pub fn create_async_function<A, R, F, Fut>(&self, lua: &Lua, function: F) -> mlua::Result<Function>
    where
        A: FromLuaMulti + 'static,
        R: IntoLuaMulti + Send + 'static,
        F: Fn(A) -> Fut + Send + 'static,
        Fut: Future<Output = mlua::Result<R>> + Send + 'static,
    {
        async_function(lua, function)
    }

    pub fn source_path_of(&self, instance: &Instance) -> Result<String, String> {
        let script = instance
            .cast::<BaseScript>()
            .ok_or_else(|| format!("{} is not a script", instance.full_name()))?;
        let path = script.source_path();
        if path.trim().is_empty() {
            return Err(format!("{} has no SourcePath", instance.full_name()));
        }
        Ok(path)
    }

    pub fn locate(&self, chunk: &str, line: u32) -> OutputLocation {
        let path = self.script_paths.lock().get(chunk).cloned();
        OutputLocation { chunk: chunk.into(), line, path }
    }

    pub fn cached_chunk(&self, path: &str) -> Option<Chunk> {
        self.chunks.lock().get(path).cloned()
    }

    pub(crate) fn seed_chunk(&self, path: String, chunk: Chunk) {
        self.chunks.lock().entry(path).or_insert(chunk);
    }

    pub fn persistent(&self) -> Option<&PersistentGlobals> {
        self.persistent.as_ref()
    }

    pub(crate) fn remember_chunk(&self, chunk_name: &str, path: &str) {
        self.script_paths.lock().insert(chunk_name.to_string(), path.into());
        if self.loading {
            self.chunk_paths.lock().insert(chunk_name.to_string(), path.to_string());
        }
    }

    pub fn load_chunk(self: &Arc<Self>, path: String, done: impl FnOnce(&Lua, Result<Chunk, String>) + Send + 'static) {
        let absolute = self.project_root.join(&path);
        let remote = self.scheduler.remote();
        let shared = Arc::downgrade(self);
        let loading = self.loading;
        spawn_blocking(move || {
            let mut text: Option<Arc<str>> = None;
            let result = crate::pack::read(&absolute)
                .map_err(|error| format!("Unable to read {}: {error}", absolute.display()))
                .and_then(|source| match source.strip_prefix(BYTECODE_MAGIC) {
                    Some(bytecode) => {
                        if loading {
                            let mut original = absolute.clone().into_os_string();
                            original.push(SOURCE_SUFFIX);
                            text = crate::pack::read(std::path::Path::new(&original)).ok().and_then(|bytes| String::from_utf8(bytes).ok()).map(Arc::from);
                        }
                        match &text {
                            Some(source) => luau_compiler()
                                .set_optimization_level(0)
                                .set_debug_level(2)
                                .compile(source.as_bytes())
                                .map(Chunk::from)
                                .map_err(|error| format!("{path}: {}", error_message(&error))),
                            None => Ok(Chunk::from(bytecode.to_vec())),
                        }
                    }
                    None => {
                        if loading {
                            text = String::from_utf8(source.clone()).ok().map(Arc::from);
                        }
                        let compiler = if loading { luau_compiler().set_optimization_level(0).set_debug_level(2) } else { luau_compiler() };
                        compiler.compile(source).map(Chunk::from).map_err(|error| format!("{path}: {}", error_message(&error)))
                    }
                });
            if let Some(shared) = shared.upgrade() {
                if let Some(text) = text {
                    shared.sources.lock().insert(path.clone(), text);
                }
                if let Ok(chunk) = &result {
                    shared.chunks.lock().insert(path, chunk.clone());
                }
            }
            remote.run(move |lua| done(lua, result));
        });
    }
}

pub fn instantiate_chunk(lua: &Lua, script: Option<&Instance>, chunk_name: &str, chunk: &[u8]) -> mlua::Result<Function> {
    let environment = lua.create_table()?;
    if let Some(script) = script {
        environment.raw_set("script", script.clone())?;
    }
    load_in(lua, chunk_name, chunk, environment)
}

const CUSTOM_GLOBALS_KEY: &str = "shade.customGlobals";

pub(crate) fn custom_globals(lua: &Lua) -> mlua::Result<Table> {
    Ok(lua.named_registry_value::<Option<Table>>(CUSTOM_GLOBALS_KEY)?.unwrap_or_else(|| lua.globals()))
}

pub(crate) fn load_in(lua: &Lua, chunk_name: &str, chunk: &[u8], environment: Table) -> mlua::Result<Function> {
    let metatable = lua.create_table()?;
    metatable.raw_set("__index", custom_globals(lua)?)?;
    environment.set_metatable(Some(metatable))?;
    environment.set_safeenv(true);
    lua.load(chunk).set_name(format!("={chunk_name}")).set_mode(ChunkMode::Binary).set_environment(environment).into_function()
}

pub const BYTECODE_MAGIC: &[u8] = b"\0SHADEBC1";
pub const MUTABLE_GLOBALS: &[&str] = &["game", "workspace", "script", "plugin", "shared", "_G"];

pub fn luau_compiler() -> Compiler {
    Compiler::new().set_mutable_globals(MUTABLE_GLOBALS.iter().copied())
}
pub const SOURCE_SUFFIX: &str = ".src";

pub fn compile_bytecode(source: &[u8]) -> Result<Vec<u8>, String> {
    compile_bytecode_with(source, false)
}

pub fn compile_bytecode_with(source: &[u8], loading: bool) -> Result<Vec<u8>, String> {
    let compiler = if loading { luau_compiler().set_optimization_level(0).set_debug_level(2) } else { luau_compiler().set_optimization_level(2).set_debug_level(1) };
    let bytecode = compiler.compile(source).map_err(|error| error_message(&error))?;
    let mut out = Vec::with_capacity(BYTECODE_MAGIC.len() + bytecode.len());
    out.extend_from_slice(BYTECODE_MAGIC);
    out.extend_from_slice(&bytecode);
    Ok(out)
}

pub fn compile_source(lua: &Lua, script: Option<&Instance>, chunk_name: &str, source: &str) -> mlua::Result<Function> {
    let chunk = luau_compiler().compile(source)?;
    instantiate_chunk(lua, script, chunk_name, &chunk)
}



pub(crate) fn run_script_in(lua: &Lua, shared: &RuntimeHandle, script: &Instance) {
    if !shared.classes.ready() {
        shared.setup_waiting.lock().push(Deferred::Script(script.clone()));
        return;
    }
    if script.with_state(|state: &crate::instance::classes::ScriptState| state.yield_for_instance).unwrap_or(false)
        && !expose::missing_references(&shared.game, script).is_empty()
    {
        shared.pending_starts.lock().push(PendingStart { script: script.downgrade(), since: std::time::Instant::now(), warned: false });
        return;
    }
    launch_script(lua, shared, script);
}

pub(crate) fn launch_script(lua: &Lua, shared: &RuntimeHandle, script: &Instance) {
    let path = match shared.source_path_of(script) {
        Ok(path) => path,
        Err(message) => return shared.output.error(message),
    };
    shared.remember_chunk(&script.full_name(), &path);
    let script = script.clone();
    let launch = move |lua: &Lua, chunk: Result<Chunk, String>| {
        let Ok(runtime) = runtime_handle(lua) else {
            return;
        };
        let compiled = chunk.and_then(|chunk| {
            instantiate_chunk(lua, Some(&script), &script.full_name(), &chunk).map_err(|error| error_message(&error))
        });
        match compiled {
            Ok(function) => {
                if let Err(error) = runtime.scheduler.spawn(lua, Target::Function(function), ResumeArgs::None) {
                    runtime.output.error(error_message(&error));
                }
            }
            Err(message) => runtime.output.error(message),
        }
    };
    match shared.cached_chunk(&path) {
        Some(chunk) => launch(lua, Ok(chunk)),
        None => shared.load_chunk(path, launch),
    }
}

pub struct ScriptRuntime {
    lua: Lua,
    shared: RuntimeHandle,
}

impl ScriptRuntime {
    pub fn new(game: Instance, mut config: RuntimeConfig) -> mlua::Result<Self> {
        let lua = Lua::new();
        config.output = config.output.with_default_source(match config.role {
            NetworkRole::Client => "Client",
            NetworkRole::Server => "Server",
        });
        let scheduler = Scheduler::new(config.output.clone());
        {
            let scheduler = scheduler.clone();
            lua.set_interrupt(move |_| scheduler.interrupt());
        }

        let memory_root = lua.create_table()?;
        if let Some(persistent) = &config.persistent {
            restore_memory(&lua, &memory_root, &persistent.0.lock(), &config.output);
        }
        let instance_cache = lua.create_table()?;
        let weak_values = lua.create_table()?;
        weak_values.raw_set("__mode", "v")?;
        instance_cache.set_metatable(Some(weak_values))?;

        let prelude: Table = lua.load(PRELUDE).set_name("=ShadePrelude").call(())?;
        let wrap_yielding: Function = prelude.get("wrapYielding")?;
        lua.set_named_registry_value(WRAP_YIELDING_KEY, wrap_yielding.clone())?;
        let module_runner: Function = prelude.get("runModule")?;
        let resume_ok: Table = prelude.get("resumeOk")?;
        let resume_fail: Table = prelude.get("resumeFail")?;
        let memory: Table = prelude.get("memory")?;
        expose::install(&lua, prelude.get("expose")?)?;
        memory.get::<Function>("attach")?.call::<()>(memory_root.clone())?;
        let memory_methods: Table = memory.get("methods")?;
        let overrides: Table = prelude.get("globals")?;
        let (require, module_settle) = require::create_functions(&lua, &wrap_yielding)?;
        let signal_wait = wrap_yielding.call::<Function>(signal_api::create_wait_impl(&lua)?)?;
        let methods = instance_api::build_method_table(&lua, &wrap_yielding, &memory_methods)?;
        let classes = class_api::ClassRuntime::new(&lua)?;

        let networking = game.cast::<DataModel>().and_then(|game| game.networking());
        if let Some(networking) = &networking
            && config.worker.is_none()
        {
            networking.attach_connection(config.connection.clone());
        }
        let (threads, worker) = match config.worker.take() {
            Some((host, link)) => (Some(host), Some(link)),
            None if config.threads && config.role == NetworkRole::Server && !config.loading => (Some(threads::ThreadHost::new(game.clone(), &config, config.output.clone())), None),
            None => (None, None),
        };
        let shared = Arc::new(RuntimeShared {
            scheduler,
            game: game.clone(),
            output: config.output,
            project_root: config.project_root,
            scenes: config.scenes,
            role: config.role,
            network: config
                .connection
                .clone()
                .map(|connection| Arc::new(network_api::NetworkState::new(config.role, connection, networking.clone()))),
            connections: Some(Arc::new(connection_api::ConnectionRuntime::new(
                config.role,
                config.connection.clone(),
                config.is_studio,
                game.clone(),
            ))),
            environment: config.environment.clone(),
            is_studio: config.is_studio,
            loading: config.loading,
            run_events: run_api::RunEvents::default(),
            input: input_api::InputSignals::default(),
            owned_bindings: Arc::new(Mutex::new(HashMap::new())),
            close_handlers: Mutex::new(Vec::new()),
            exit_requested: std::sync::atomic::AtomicBool::new(false),
            persistent: config.persistent.clone(),
            memory_root: memory_root.clone(),
            instance_cache,
            wrap_yielding: wrap_yielding.clone(),
            methods,
            signal_wait,
            module_runner,
            module_settle,
            modules: Mutex::new(ModuleCache::default()),
            sources: Mutex::new(HashMap::new()),
            chunk_paths: Mutex::new(HashMap::new()),
            script_paths: Mutex::new(HashMap::new()),
            behaviours: config.behaviours,
            behaviour_scan: std::sync::atomic::AtomicBool::new(true),
            behaviour_settled: Mutex::new(None),
            gc_completed: std::sync::atomic::AtomicU64::new(0),
            gc_round: std::sync::atomic::AtomicU64::new(0),
            gc_cycles: std::sync::atomic::AtomicU32::new(0),
            script_owners: Mutex::new(Vec::new()),
            attached: Mutex::new(HashMap::new()),
            script_data: lua.create_table()?,
            update_signals: Mutex::new(Vec::new()),
            pending_starts: Mutex::new(Vec::new()),
            setup_waiting: Mutex::new(Vec::new()),
            asset_added: crate::signal::GameBindableInput::new("AssetAdded"),
            asset_events: crate::assets::store().subscribe(),
            resume_ok,
            resume_fail,
            chunks: Mutex::new(HashMap::new()),
            asset_folder: std::sync::OnceLock::new(),
            classes,
            threads,
            worker,
            dead_scripts: Arc::new(Mutex::new(Vec::new())),
            members: Mutex::new(instance_api::MemberCache::default()),
        });
        lua.set_app_data(shared.clone());

        let globals = lua.globals();
        datatypes_api::register(&lua)?;
        vector2_api::register(&lua)?;
        udim_api::register(&lua)?;
        sequence_api::register(&lua)?;
        ray_api::register(&lua)?;
        globals.set("Enum", enum_api::create_enum_keyword(&lua)?)?;
        globals.set("task", task_api::create(&lua, &wrap_yielding)?)?;
        globals.set("DataQuery", datasection_api::create_library(&lua)?)?;
        globals.set("Random", random_api::create_library(&lua)?)?;
        let instance_library = instance_api::create_instance_library(&lua)?;
        lua.set_named_registry_value(expose::LIBRARY_KEY, &instance_library)?;
        globals.set("Instance", instance_library)?;
        globals.set("Globals", globals_api::create(&lua, &wrap_yielding, shared.classes.declared_signal().clone())?)?;
        globals.set("heap", heap_api::create(&lua)?)?;
        alloc_api::install(&lua)?;
        globals.set("RaycastParams", world_api::create_raycast_params(&lua)?)?;
        globals.set("OverlapParams", world_api::create_overlap_params(&lua)?)?;
        globals.set("game", game.clone())?;
        if let Some(workspace) = game::get_service(&game, "Workspace") {
            globals.set("workspace", workspace)?;
        }
        globals.set("require", require)?;
        globals.set(
            "print",
            lua.create_function(|lua, values: MultiValue| print_api::script_output(lua, OutputLevel::Info, values))?,
        )?;
        globals.set(
            "loadstring",
            lua.create_function(|lua, (source, chunk_name): (String, Option<String>)| {
                let runtime = runtime_handle(lua)?;
                let service = match runtime.role {
                    NetworkRole::Client => "GameScriptService",
                    NetworkRole::Server => "ServerScriptService",
                };
                let allowed = game::get_service(&runtime.game, service)
                    .and_then(|service| service.get_property("AllowLoadString").ok())
                    == Some(crate::instance::Variant::Bool(true));
                if !allowed {
                    return Err(environment_api::not_available(service));
                }
                match compile_source(lua, None, chunk_name.as_deref().unwrap_or("loadstring"), &source) {
                    Ok(function) => Ok((Some(function), None)),
                    Err(error) => Ok((None, Some(error_message(&error)))),
                }
            })?,
        )?;
        globals.set(
            "warn",
            lua.create_function(|lua, values: MultiValue| print_api::script_output(lua, OutputLevel::Warning, values))?,
        )?;
        for extension in extensions() {
            extension.setup_runtime(&lua, &shared)?;
        }
        for pair in overrides.pairs::<String, Value>() {
            let (name, value) = pair?;
            globals.set(name, value)?;
        }
        globals.set("_G", Value::Nil)?;
        lua.sandbox(true)?;
        let custom = lua.create_table()?;
        let custom_meta = lua.create_table()?;
        custom_meta.raw_set("__index", lua.globals())?;
        custom.set_metatable(Some(custom_meta))?;
        lua.set_named_registry_value(CUSTOM_GLOBALS_KEY, custom)?;
        shared.memory_root.set_readonly(false);
        crate::memory::runtime_started();
        crate::memory::track_game(&shared.game);
        if shared.behaviours {
            behaviour::watch(&shared.game, true);
        }
        shared.classes.sync(&lua, &shared);
        Ok(Self { lua, shared })
    }

    pub fn lua(&self) -> &Lua {
        &self.lua
    }

    pub fn define_global(&self, name: &str, value: impl mlua::IntoLua) -> mlua::Result<()> {
        custom_globals(&self.lua)?.raw_set(name, value)
    }

    pub fn shared(&self) -> &RuntimeHandle {
        &self.shared
    }

    pub fn game(&self) -> &Instance {
        &self.shared.game
    }

    pub fn scheduler(&self) -> &Scheduler {
        &self.shared.scheduler
    }

    pub fn start(&self) {
        let service_name = match self.shared.role {
            NetworkRole::Client => "GameScriptService",
            NetworkRole::Server => "ServerScriptService",
        };
        self.start_in(service_name);
        if let Some(host) = self.shared.owns_threads() {
            host.maintain();
        }
    }

    pub fn start_in(&self, service_name: &str) {
        let mut preloaded = HashSet::new();
        for module in self.shared.game.descendants().iter().filter_map(|instance| instance.cast::<ModuleScript>()) {
            if let Ok(path) = self.shared.source_path_of(module.instance())
                && self.shared.cached_chunk(&path).is_none()
                && preloaded.insert(path.clone())
            {
                self.shared.load_chunk(path, |_, _| {});
            }
        }
        let Some(service) = game::get_service(&self.shared.game, service_name) else {
            return;
        };
        for script in service.descendants().iter().filter_map(|instance| instance.cast::<Script>()) {
            if script.enabled() {
                self.run_script(script.instance());
            }
        }
    }

    pub fn setup_finished(&self) -> bool {
        self.shared.classes.ready()
    }

    pub(crate) fn after_setup(&self, job: impl FnOnce(&ScriptRuntime) + Send + 'static) {
        if self.shared.classes.ready() {
            job(self);
        } else {
            self.shared.setup_waiting.lock().push(Deferred::Job(Box::new(job)));
        }
    }

    fn release_setup_waiters(&self) {
        if !self.shared.classes.ready() {
            return;
        }
        let waiting: Vec<Deferred> = std::mem::take(&mut *self.shared.setup_waiting.lock());
        for deferred in waiting {
            match deferred {
                Deferred::Script(script) => {
                    if !script.is_destroyed() {
                        self.run_script(&script);
                    }
                }
                Deferred::Thread(thread) => {
                    if let Err(error) = self.shared.scheduler.spawn(&self.lua, Target::Thread(thread), ResumeArgs::None) {
                        self.shared.output.error(error_message(&error));
                    }
                }
                Deferred::Job(job) => job(self),
            }
        }
    }

    pub fn run_script(&self, script: &Instance) {
        run_script_in(&self.lua, &self.shared, script);
    }

    fn process_pending_starts(&self) {
        if !self.shared.classes.ready() {
            return;
        }
        let pending: Vec<PendingStart> = std::mem::take(&mut *self.shared.pending_starts.lock());
        if pending.is_empty() {
            return;
        }
        let mut waiting = Vec::new();
        for mut entry in pending {
            let Some(script) = entry.script.upgrade().filter(|script| !script.is_destroyed()) else {
                continue;
            };
            let missing = expose::missing_references(&self.shared.game, &script);
            if missing.is_empty() {
                self.start_now(&script);
                continue;
            }
            if !entry.warned && entry.since.elapsed() >= YIELD_WARNING {
                entry.warned = true;
                self.shared.output.warn(format!("Infinite yield possible: {} is waiting for {}", script.full_name(), missing.join(", ")));
            }
            waiting.push(entry);
        }
        self.shared.pending_starts.lock().extend(waiting);
    }

    fn process_behaviours(&self) {
        if !self.shared.behaviours {
            return;
        }
        let game = &self.shared.game;
        let mut candidates = behaviour::take(game);
        if self.shared.behaviour_scan.swap(false, std::sync::atomic::Ordering::AcqRel) {
            candidates.push(game.clone());
        }
        let state = (game.subtree_revision(), crate::custom::generation());
        let settled = candidates.is_empty() && *self.shared.behaviour_settled.lock() == Some(state);
        let stale: Vec<Attached> = {
            let mut attached = self.shared.attached.lock();
            let keys: Vec<usize> = attached
                .iter()
                .filter(|(_, entry)| {
                    if settled {
                        return entry.copy.is_destroyed() || entry.behaviour.upgrade().is_none_or(|behaviour| behaviour.is_destroyed());
                    }
                    let wanted = entry.container.upgrade().and_then(|container| behaviour::wants(&container, game));
                    wanted.is_none() || wanted.map(|script| script.downgrade()) != Some(entry.behaviour.clone()) || entry.copy.is_destroyed()
                })
                .map(|(key, _)| *key)
                .collect();
            keys.into_iter().filter_map(|key| attached.remove(&key)).collect()
        };
        *self.shared.behaviour_settled.lock() = Some(state);
        for entry in stale {
            let destroyed = entry.copy.is_destroyed()
                || entry.container.upgrade().is_none_or(|container| container.is_destroyed())
                || entry.behaviour.upgrade().is_none_or(|behaviour| behaviour.is_destroyed());
            if !destroyed {
                if let Some(closed) = entry.copy.signals().existing("Closed") {
                    closed.fire(Vec::new());
                }
                entry.copy.signals().destroying.disconnect_scripts();
            }
            let _ = entry.copy.destroy();
            if let Some(container) = entry.container.upgrade() {
                candidates.push(container);
            }
        }
        if !behaviour::any_used() || candidates.is_empty() {
            return;
        }
        let mut seen = HashSet::new();
        for candidate in candidates {
            for instance in std::iter::once(candidate.clone()).chain(candidate.descendants()) {
                if !seen.insert(instance.ptr_id()) || self.shared.attached.lock().contains_key(&instance.ptr_id()) {
                    continue;
                }
                if let Some(script) = behaviour::wants(&instance, game) {
                    self.attach(&instance, &script);
                }
            }
        }
    }

    fn attach(&self, container: &Instance, script: &Instance) {
        let copy = match script.clone_instance() {
            Ok(copy) => copy,
            Err(error) => return self.shared.output.error(format!("Could not start behaviour {} on {}: {error}", script.name(), container.full_name())),
        };
        copy.set_archivable_raw(false);
        copy.update_state(|state: &mut crate::instance::classes::ScriptState| state.container = container.downgrade());
        self.shared.attached.lock().insert(container.ptr_id(), Attached { container: container.downgrade(), behaviour: script.downgrade(), copy: copy.clone() });
        self.run_script(&copy);
    }

    fn exposed_scripts(&self, source_path: &str) -> Vec<Instance> {
        let matches = |script: &Instance| script.is_a("BaseScript") && script.get_property("SourcePath").ok().and_then(|value| value.string_value().ok()).is_some_and(|path| path == source_path);
        let mut scripts: Vec<Instance> = self.shared.game.descendants().into_iter().filter(|instance| matches(instance)).collect();
        scripts.extend(self.shared.attached.lock().values().map(|entry| entry.copy.clone()).filter(|copy| matches(copy)));
        scripts
    }

    fn push_exposed(&self, script: &Instance, key: &str, literal: &str) -> mlua::Result<()> {
        let target = self.shared.script_value(script, "Expose")?;
        if !matches!(target, Value::Table(_)) {
            return Ok(());
        }
        let value = expose::evaluate(&self.lua, &self.shared.game, literal)?;
        expose::set_live(&self.lua, &target, key, value)?;
        self.shared.scheduler.flush_deferred(&self.lua);
        Ok(())
    }

    pub fn set_exposed(&self, source_path: &str, key: &str, literal: &str) {
        for script in self.exposed_scripts(source_path) {
            let container = script.with_state(|state: &crate::instance::classes::ScriptState| state.container.upgrade()).flatten();
            if container.is_some_and(|container| expose::overrides(&container).contains_key(key)) {
                continue;
            }
            if let Err(error) = self.push_exposed(&script, key, literal) {
                self.shared.output.warn(format!("{}: could not update Expose {key}: {}", script.full_name(), scheduler::error_message(&error)));
            }
        }
    }

    pub fn refresh_container(&self, container: &Instance, key: &str, default: Option<&str>) {
        let copy = self.shared.attached.lock().get(&container.ptr_id()).map(|entry| entry.copy.clone());
        let Some(copy) = copy else {
            return;
        };
        let literal = expose::overrides(container).get(key).cloned().or_else(|| default.map(str::to_string));
        if let Some(literal) = literal
            && let Err(error) = self.push_exposed(&copy, key, &literal)
        {
            self.shared.output.warn(format!("{}: could not update Expose {key}: {}", container.full_name(), scheduler::error_message(&error)));
        }
    }

    fn start_now(&self, script: &Instance) {
        launch_script(&self.lua, &self.shared, script);
    }

    pub fn execute(&self, chunk_name: &str, source: &str) -> mlua::Result<Thread> {
        let function = compile_source(&self.lua, None, chunk_name, source)?;
        if !self.shared.classes.ready() {
            let thread = self.lua.create_thread(function)?;
            self.shared.setup_waiting.lock().push(Deferred::Thread(thread.clone()));
            return Ok(thread);
        }
        self.shared.scheduler.spawn(&self.lua, Target::Function(function), ResumeArgs::None)
    }

    fn advance_setup(&self) {
        self.shared.classes.sync(&self.lua, &self.shared);
        self.release_setup_waiters();
    }

    pub fn step(&self) {
        self.shared.clear_dead_scripts();
        self.advance_setup();
        crate::memory::maintain();
        if let Some(host) = self.shared.owns_threads() {
            host.maintain();
        }
        self.collect_garbage();
        if let Some(network) = &self.shared.network {
            network.pump(&self.lua);
        }
        if let Some(connections) = &self.shared.connections {
            connections.pump(&self.lua);
        }
        for asset in self.shared.asset_events.try_iter() {
            if self.shared.asset_added.has_bindings()
                && let Ok(userdata) = self.lua.create_userdata(asset_api::LuaAsset(asset))
            {
                self.shared
                    .asset_added
                    .fire_args(crate::signal::SignalArgs::Lua(MultiValue::from_vec(vec![Value::UserData(userdata)])));
            }
        }
        self.process_pending_starts();
        self.process_behaviours();
        self.shared.scheduler.step(&self.lua);
        if !self.shared.classes.ready() {
            self.advance_setup();
        }
        if let Some(network) = &self.shared.network {
            network.flush_all();
        }
    }

    fn collect_garbage(&self) {
        use std::sync::atomic::Ordering;
        let completed = self.shared.gc_completed.load(Ordering::Acquire);
        let Some(work) = crate::gc::work(completed) else {
            return;
        };
        let round = match work {
            crate::gc::Work::Full { round } => {
                let _ = self.lua.gc_collect();
                round
            }
            crate::gc::Work::Step { round, budget } => {
                if self.shared.gc_round.swap(round, Ordering::AcqRel) != round {
                    self.shared.gc_cycles.store(0, Ordering::Release);
                }
                let started = std::time::Instant::now();
                let mut cycles = self.shared.gc_cycles.load(Ordering::Acquire);
                while cycles < 2 && started.elapsed() < budget {
                    match self.lua.gc_step() {
                        Ok(true) => cycles += 1,
                        Ok(false) => {}
                        Err(_) => break,
                    }
                }
                self.shared.gc_cycles.store(cycles, Ordering::Release);
                if cycles < 2 {
                    return;
                }
                round
            }
        };
        self.shared.gc_completed.store(round, Ordering::Release);
        self.shared.prune_script_data();
        crate::gc::completed(round);
    }

    pub fn role(&self) -> NetworkRole {
        self.shared.role
    }

    pub fn exit_requested(&self) -> bool {
        self.shared.exit_requested.load(std::sync::atomic::Ordering::SeqCst)
    }

    pub fn dispatch_input(&self, messages: Vec<crate::input::InputMessage>) {
        if messages.is_empty() {
            return;
        }
        if !self.shared.input.has_listeners() && !messages.iter().any(|message| matches!(message, crate::input::InputMessage::Gui(_) | crate::input::InputMessage::Detector(_))) {
            return;
        }
        if let Err(error) = input_api::dispatch(&self.lua, &self.shared.input, messages) {
            self.shared.output.error(format!("Input dispatch failed: {error}"));
        }
        self.shared.scheduler.flush_deferred(&self.lua);
    }

    pub fn fire_frame_event(&self, event: run_api::FrameEvent, delta: f64) {
        let signal = self.shared.run_events.signal(event);
        let fired = signal.has_bindings();
        if fired {
            signal.fire(vec![crate::instance::Variant::Number(delta)]);
        }
        let updated = matches!(event, run_api::FrameEvent::Heartbeat) && self.shared.fire_updates(delta);
        if fired || updated {
            self.shared.scheduler.flush_deferred(&self.lua);
        }
    }

    pub fn has_close_handlers(&self) -> bool {
        !self.shared.close_handlers.lock().is_empty() || self.shared.owns_threads().is_some_and(|host| host.has_close_handlers())
    }

    pub fn close(&self, timeout: std::time::Duration) {
        let deadline = std::time::Instant::now() + timeout;
        let host = self.shared.owns_threads().cloned();
        if let Some(host) = &host {
            host.request_close(timeout);
        }
        self.run_close_handlers(deadline);
        if let Some(host) = &host {
            host.wait_closed(deadline);
        }
    }

    fn run_close_handlers(&self, deadline: std::time::Instant) {
        let handlers: Vec<Function> = std::mem::take(&mut *self.shared.close_handlers.lock());
        if handlers.is_empty() {
            return;
        }
        let threads: Vec<Thread> = handlers
            .into_iter()
            .filter_map(|handler| self.shared.scheduler.spawn(&self.lua, Target::Function(handler), ResumeArgs::None).ok())
            .collect();
        while threads.iter().any(Thread::is_resumable) && std::time::Instant::now() < deadline {
            self.step();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        if threads.iter().any(Thread::is_resumable) {
            self.shared.output.warn("BindToClose callbacks did not finish before the time limit");
        }
    }

    fn persist_memory(&self) {
        let Some(persistent) = &self.shared.persistent else {
            return;
        };
        let mut writer = crate::net::protocol::ByteWriter::default();
        match network_api::encode_value(&mut writer, &Value::Table(self.shared.memory_root.clone()), 0) {
            Ok(()) => *persistent.0.lock() = writer.0,
            Err(error) => self.shared.output.warn(format!("MemoryService could not keep its tables: {error}")),
        }
    }
}

impl Drop for ScriptRuntime {
    fn drop(&mut self) {
        if let Some(host) = self.shared.owns_threads() {
            host.shutdown();
        }
        self.persist_memory();
        if let Some(connections) = &self.shared.connections {
            connections.close_all("The script runtime stopped");
        }
        self.shared.scheduler.close();
        if self.shared.behaviours {
            behaviour::watch(&self.shared.game, false);
        }
        self.shared.owned_bindings.lock().clear();
        self.shared.close_handlers.lock().clear();
        self.shared.update_signals.lock().clear();
        self.shared.pending_starts.lock().clear();
        self.shared.classes.release();
        let attached: Vec<Attached> = self.shared.attached.lock().drain().map(|(_, entry)| entry).collect();
        drop(attached);
        crate::memory::runtime_ended();
    }
}

fn restore_memory(lua: &Lua, target: &Table, bytes: &[u8], output: &OutputSink) {
    if bytes.is_empty() {
        return;
    }
    match network_api::decode_value(lua, &mut crate::net::protocol::ByteReader::new(bytes), 0) {
        Ok(Value::Table(saved)) => {
            for (key, value) in saved.pairs::<Value, Value>().flatten() {
                let _ = target.raw_set(key, value);
            }
        }
        Ok(_) => {}
        Err(error) => output.warn(format!("Could not restore MemoryService tables: {error}")),
    }
}

pub const CLOSE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);

#[derive(Resource, Default)]
pub struct BootRuntimeSlot(pub Option<ScriptRuntime>);

fn runtimes<'a>(slot: &'a ScriptRuntimeSlot, boot: Option<&'a BootRuntimeSlot>) -> impl Iterator<Item = &'a ScriptRuntime> {
    boot.and_then(|boot| boot.0.as_ref()).into_iter().chain(slot.0.as_ref())
}

pub fn frame_heartbeat(slot: Res<ScriptRuntimeSlot>, boot: Option<Res<BootRuntimeSlot>>, time: Res<bevy::prelude::Time>) {
    for runtime in runtimes(&slot, boot.as_deref()) {
        runtime.fire_frame_event(run_api::FrameEvent::Heartbeat, time.delta_secs_f64());
    }
}

pub fn frame_pre_simulation(slot: Res<ScriptRuntimeSlot>, boot: Option<Res<BootRuntimeSlot>>, time: Res<bevy::prelude::Time>) {
    for runtime in runtimes(&slot, boot.as_deref()) {
        runtime.fire_frame_event(run_api::FrameEvent::PreSimulation, time.delta_secs_f64());
    }
}

pub fn frame_pre_render(slot: Res<ScriptRuntimeSlot>, boot: Option<Res<BootRuntimeSlot>>, time: Res<bevy::prelude::Time>) {
    for runtime in runtimes(&slot, boot.as_deref()) {
        runtime.fire_frame_event(run_api::FrameEvent::PreRender, time.delta_secs_f64());
    }
}

#[derive(bevy::prelude::Resource, Default)]
pub struct ExitOnShutdown(pub bool);

pub fn exit_when_requested(
    slot: Res<ScriptRuntimeSlot>,
    boot: Option<Res<BootRuntimeSlot>>,
    exit: Option<Res<ExitOnShutdown>>,
    mut commands: bevy::prelude::Commands,
) {
    if exit.is_some_and(|exit| exit.0) && runtimes(&slot, boot.as_deref()).any(ScriptRuntime::exit_requested) {
        commands.write_message(bevy::app::AppExit::Success);
    }
}

pub fn close_on_exit(mut exits: bevy::prelude::MessageReader<bevy::app::AppExit>, slot: Res<ScriptRuntimeSlot>, boot: Option<Res<BootRuntimeSlot>>) {
    if exits.read().next().is_some() {
        for runtime in runtimes(&slot, boot.as_deref()) {
            runtime.close(CLOSE_TIMEOUT);
        }
    }
}

#[derive(Resource, Default)]
pub struct ScriptRuntimeSlot(pub Option<ScriptRuntime>);

pub fn step_animations(game: Res<crate::render::ActiveGame>, time: Res<bevy::prelude::Time>, simulation: Res<crate::physics::SimulationSettings>) {
    if !simulation.enabled {
        return;
    }
    if let Some(game) = &game.0 {
        crate::animation::step_all(game, time.delta_secs());
    }
}

pub fn dispatch_input(slot: Res<ScriptRuntimeSlot>, boot: Option<Res<BootRuntimeSlot>>, mut queue: bevy::prelude::ResMut<crate::input::InputQueue>) {
    let messages = std::mem::take(&mut queue.0);
    if let Some(runtime) = boot.as_ref().and_then(|boot| boot.0.as_ref()) {
        let plain: Vec<crate::input::InputMessage> = messages
            .iter()
            .filter(|message| !matches!(message, crate::input::InputMessage::Gui(_) | crate::input::InputMessage::Detector(_)))
            .cloned()
            .collect();
        runtime.dispatch_input(plain);
    }
    match &slot.0 {
        Some(runtime) => runtime.dispatch_input(messages),
        None => {
            for message in messages {
                match message {
                    crate::input::InputMessage::Gui(event) => input_api::fire_gui(event),
                    crate::input::InputMessage::Detector(event) => input_api::fire_detector(event),
                    _ => {}
                }
            }
        }
    }
}

pub fn step_scripts(slot: Res<ScriptRuntimeSlot>, boot: Option<Res<BootRuntimeSlot>>) {
    crate::memory::maintain();
    for runtime in runtimes(&slot, boot.as_deref()) {
        runtime.step();
    }
}

crate::luau_types!(crate::typedefs::TypeSection::Globals, 30, r#"
declare game: DataModel
declare workspace: Workspace
declare script: BaseScript

declare function warn<T...>(...: T...)
declare function loadstring(source: string, chunkName: string?): (((...any) -> ...any)?, string?)
"#);
