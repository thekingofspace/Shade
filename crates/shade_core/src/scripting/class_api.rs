use std::collections::{HashMap, HashSet, VecDeque};
use std::ffi::c_void;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use mlua::thread::ThreadStatus;
use mlua::{Function, IntoLua, LightUserData, Lua, MultiValue, Table, Thread, Value};
use parking_lot::Mutex;

use super::scheduler::{Pending, ResumeArgs, Target, error_message};
use super::signal_api::LuaSignal;
use super::{RuntimeShared, custom_globals, load_in, runtime_handle};
use crate::custom::{self, CustomClass, CustomGlobal, Member};
use crate::instance::{Instance, Variant, WeakInstance};
use crate::output::OutputLevel;
use crate::signal::{Binding, GameBindableInput};

const MODULE: &str = include_str!("classes.luau");
const MAX_STACK_WALK: usize = 64;
const UNCHECKED: u64 = u64::MAX;
pub const SETUP_LIMIT: Duration = Duration::from_secs(10);

pub const HOOKS: &[&str] = &["Changing", "Changed", "ChildAdded", "ChildRemoved", "AncestryChanged", "AttributeChanged", "Destroying", "TagAdded", "TagRemoved"];

struct Loaded {
    table: Table,
    unit: Option<usize>,
}

struct Constructed {
    uuid: uuid::Uuid,
    instance: WeakInstance,
    hooked: Option<Binding>,
}

#[derive(Default)]
struct GlobalSlot {
    unit: Option<usize>,
    token: u64,
    defined: bool,
    running: bool,
    via_init: bool,
    failure: Option<String>,
    waiters: Vec<(Thread, Arc<AtomicBool>)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Units,
    Globals,
    Construct,
}

struct Round {
    initial: bool,
    started: Instant,
    warned: bool,
    phase: Phase,
    units: Vec<(String, Thread)>,
    checks: Vec<(Arc<CustomClass>, Option<Thread>)>,
    globals: VecDeque<Arc<CustomGlobal>>,
    running: Option<(Arc<CustomGlobal>, Thread)>,
    added: Vec<&'static str>,
    rebind: bool,
}

impl Round {
    fn patient(&self) -> bool {
        self.started.elapsed() < SETUP_LIMIT
    }
}

enum Frame {
    Unit(*const c_void),
    Global,
}

fn busy(thread: &Thread) -> bool {
    thread.status() == ThreadStatus::Resumable
}

pub(crate) struct ClassRuntime {
    set: Function,
    remove: Function,
    set_trait: Function,
    remove_trait: Function,
    find: Function,
    method: Function,
    construct: Function,
    boot: Function,
    has_hooks: Function,
    hook: Function,
    data: Table,
    constructed: Mutex<HashMap<usize, Constructed>>,
    generation: AtomicU64,
    loaded: Mutex<HashMap<&'static str, Loaded>>,
    traits: Mutex<HashMap<&'static str, Loaded>>,
    dispatchers: Mutex<HashMap<(&'static str, &'static str), Function>>,
    hook_id: String,
    run_global: Function,
    global_envs: Table,
    globals: Mutex<HashMap<&'static str, GlobalSlot>>,
    declared: Mutex<HashSet<String>>,
    declared_signal: GameBindableInput,
    tokens: AtomicU64,
    round: Mutex<Option<Round>>,
    ready: AtomicBool,
}

fn hook_error(error: &mlua::Error) -> String {
    let message = error_message(error);
    let message = message.split("\nstack traceback:").next().unwrap_or(&message);
    message.strip_prefix("runtime error: ").unwrap_or(message).to_string()
}

fn write_global(lua: &Lua, name: &str, value: Value) -> mlua::Result<()> {
    custom_globals(lua)?.raw_set(name, value)
}

fn read_global(lua: &Lua, name: &str) -> mlua::Result<Value> {
    custom_globals(lua)?.raw_get(name)
}

fn key(instance: &Instance) -> LightUserData {
    LightUserData(instance.ptr_id() as *mut c_void)
}

fn instantiate_unit(lua: &Lua, chunk_name: &str, chunk: &[u8], global: &str, class: &Table) -> mlua::Result<Function> {
    let environment = lua.create_table()?;
    environment.raw_set(global, class)?;
    load_in(lua, chunk_name, chunk, environment)
}

fn instantiate_global(lua: &Lua, chunk_name: &str, chunk: &[u8], envs: &Table) -> mlua::Result<Function> {
    let environment = lua.create_table()?;
    envs.raw_set(&environment, true)?;
    load_in(lua, chunk_name, chunk, environment)
}

impl ClassRuntime {
    pub(crate) fn new(lua: &Lua) -> mlua::Result<Self> {
        let module: Table = lua.load(MODULE).set_name("=ShadeClasses").call(())?;
        let global_envs = lua.create_table()?;
        let weak_keys = lua.create_table()?;
        weak_keys.raw_set("__mode", "k")?;
        global_envs.set_metatable(Some(weak_keys))?;
        Ok(Self {
            set: module.get("set")?,
            remove: module.get("remove")?,
            set_trait: module.get("setTrait")?,
            remove_trait: module.get("removeTrait")?,
            find: module.get("find")?,
            method: module.get("method")?,
            construct: module.get("construct")?,
            boot: module.get("boot")?,
            has_hooks: module.get("hasHooks")?,
            hook: module.get("hook")?,
            data: lua.create_table()?,
            constructed: Mutex::new(HashMap::new()),
            generation: AtomicU64::new(UNCHECKED),
            loaded: Mutex::new(HashMap::new()),
            traits: Mutex::new(HashMap::new()),
            dispatchers: Mutex::new(HashMap::new()),
            hook_id: format!("\u{1}class-hooks-{}", uuid::Uuid::new_v4()),
            run_global: module.get("runGlobal")?,
            global_envs,
            globals: Mutex::new(HashMap::new()),
            declared: Mutex::new(HashSet::new()),
            declared_signal: GameBindableInput::new("Declared"),
            tokens: AtomicU64::new(0),
            round: Mutex::new(None),
            ready: AtomicBool::new(false),
        })
    }

    pub(crate) fn ready(&self) -> bool {
        self.ready.load(Ordering::Acquire)
    }

    fn registered(&self, class_name: &str) -> bool {
        let set = custom::current();
        let loaded = self.loaded.lock();
        set.chain(class_name).iter().any(|class| loaded.contains_key(class.name))
    }

    pub(crate) fn sync(&self, lua: &Lua, runtime: &RuntimeShared) {
        let set = custom::current();
        if self.generation.swap(set.generation, Ordering::AcqRel) != set.generation {
            self.begin(lua, runtime, &set);
        }
        self.advance(lua, runtime);
    }

    fn begin(&self, lua: &Lua, runtime: &RuntimeShared, set: &custom::ClassSet) {
        self.dispatchers.lock().clear();
        let live: HashSet<&str> = set.classes.iter().map(|class| class.name).collect();
        let stale: Vec<&'static str> = self.loaded.lock().keys().copied().filter(|name| !live.contains(name)).collect();
        for name in stale {
            self.loaded.lock().remove(name);
            if let Err(error) = self.remove.call::<()>(name) {
                runtime.output.error(error_message(&error));
            }
        }
        let live_traits: HashSet<&str> = set.traits.iter().map(|trait_| trait_.name).collect();
        let stale_traits: Vec<&'static str> = self.traits.lock().keys().copied().filter(|name| !live_traits.contains(name)).collect();
        for name in stale_traits {
            self.traits.lock().remove(name);
            if let Err(error) = self.remove_trait.call::<()>(name) {
                runtime.output.error(error_message(&error));
            }
        }
        let mut units: Vec<(String, Thread)> = Vec::new();
        let mut traits_changed = false;
        for trait_ in &set.traits {
            match self.register_trait(lua, runtime, trait_) {
                Ok(Some(thread)) => {
                    traits_changed = true;
                    units.extend(thread.map(|thread| (trait_.unit_path.clone(), thread)));
                }
                Ok(None) => {}
                Err(error) => runtime.output.error(format!("{}: {}", trait_.unit_path, error_message(&error))),
            }
        }
        let mut added = Vec::new();
        let mut checks = Vec::new();
        let mut changed = false;
        for class in &set.classes {
            match self.register(lua, runtime, class) {
                Ok(Some((fresh, thread))) => {
                    if fresh {
                        added.push(class.name);
                    }
                    changed = true;
                    if class.unit.is_some() {
                        checks.push((class.clone(), thread.clone()));
                    }
                    units.extend(thread.map(|thread| (class.unit_path.clone(), thread)));
                }
                Ok(None) => {}
                Err(error) => runtime.output.error(format!("{}: {}", class.unit_path, error_message(&error))),
            }
        }
        let globals = self.plan_globals(lua, runtime, set);
        let previous = self.round.lock().take();
        let mut round = Round {
            initial: !self.ready(),
            started: Instant::now(),
            warned: false,
            phase: Phase::Units,
            units,
            checks,
            globals,
            running: None,
            added,
            rebind: changed || traits_changed,
        };
        if let Some(previous) = previous {
            if round.initial {
                round.started = previous.started;
                round.warned = previous.warned;
            }
            round.units.extend(previous.units);
            round.checks.extend(previous.checks);
            round.running = previous.running;
            round.added.extend(previous.added);
            round.rebind |= previous.rebind;
        }
        *self.round.lock() = Some(round);
    }

    fn plan_globals(&self, lua: &Lua, runtime: &RuntimeShared, set: &custom::ClassSet) -> VecDeque<Arc<CustomGlobal>> {
        let live: HashSet<&str> = set.globals.iter().map(|global| global.name).collect();
        let stale: Vec<(&'static str, GlobalSlot)> = {
            let mut slots = self.globals.lock();
            let names: Vec<&'static str> = slots.keys().copied().filter(|name| !live.contains(name)).collect();
            names.into_iter().filter_map(|name| slots.remove(name).map(|slot| (name, slot))).collect()
        };
        for (name, slot) in stale {
            if slot.defined {
                self.clear_global(lua, runtime, name);
            }
            self.fail_waiters(runtime, slot.waiters, &format!("global {name} was removed while it was being set up"));
        }
        let mut queue = VecDeque::new();
        for global in &set.globals {
            let unit = global.unit.as_ref().map(|chunk| Arc::as_ptr(chunk) as *const u8 as usize);
            let reset = {
                let mut slots = self.globals.lock();
                let slot = slots.entry(global.name).or_default();
                if slot.unit.is_some() && slot.unit == unit {
                    continue;
                }
                if global.deferred || unit.is_none() {
                    slot.unit = None;
                    slot.token = self.tokens.fetch_add(1, Ordering::AcqRel) + 1;
                    slot.running = false;
                    Some(std::mem::take(&mut slot.waiters))
                } else {
                    None
                }
            };
            match reset {
                Some(waiters) => {
                    self.undefine(lua, runtime, global.name);
                    self.fail_waiters(runtime, waiters, &format!("global {} changed while it was being set up; call Globals.Init again", global.name));
                }
                None => queue.push_back(global.clone()),
            }
        }
        queue
    }

    fn advance(&self, lua: &Lua, runtime: &RuntimeShared) {
        loop {
            let (phase, patient, units, running) = {
                let guard = self.round.lock();
                let Some(round) = guard.as_ref() else {
                    return;
                };
                (round.phase, round.patient(), round.units.iter().map(|(_, thread)| thread.clone()).collect::<Vec<_>>(), round.running.as_ref().map(|(_, thread)| thread.clone()))
            };
            match phase {
                Phase::Units => {
                    let waiting = units.iter().any(busy);
                    if patient && waiting {
                        return;
                    }
                    if waiting {
                        self.report_slow(runtime);
                    }
                    let checks = {
                        let mut guard = self.round.lock();
                        let Some(round) = guard.as_mut() else {
                            return;
                        };
                        round.units.retain(|(_, thread)| busy(thread));
                        round.phase = Phase::Globals;
                        std::mem::take(&mut round.checks)
                    };
                    for (class, thread) in checks {
                        if thread.as_ref().is_none_or(|thread| !busy(thread)) {
                            let table = self.loaded.lock().get(class.name).map(|loaded| loaded.table.clone());
                            if let Some(table) = table {
                                self.check_unit(&class, &table);
                            }
                        }
                    }
                }
                Phase::Globals => {
                    let waiting = running.as_ref().is_some_and(busy);
                    if patient && waiting {
                        return;
                    }
                    if waiting {
                        self.report_slow(runtime);
                    }
                    let next = {
                        let mut guard = self.round.lock();
                        let Some(round) = guard.as_mut() else {
                            return;
                        };
                        round.running = None;
                        let next = round.globals.pop_front();
                        if next.is_none() {
                            round.phase = Phase::Construct;
                        }
                        next
                    };
                    if let Some(global) = next
                        && let Some(thread) = self.start_global(lua, runtime, &global, false)
                        && let Some(round) = self.round.lock().as_mut()
                    {
                        round.running = Some((global, thread));
                    }
                }
                Phase::Construct => {
                    let Some(round) = self.round.lock().take() else {
                        return;
                    };
                    self.construct_added(lua, runtime, &round.added);
                    if round.rebind {
                        self.rebind(lua, runtime);
                    }
                    if round.initial {
                        self.ready.store(true, Ordering::Release);
                    }
                    return;
                }
            }
        }
    }

    fn report_slow(&self, runtime: &RuntimeShared) {
        let (initial, pending) = {
            let mut guard = self.round.lock();
            let Some(round) = guard.as_mut() else {
                return;
            };
            if round.warned {
                return;
            }
            let mut pending: Vec<(String, Thread)> = round.units.clone();
            if let Some((global, thread)) = &round.running {
                pending.push((format!("global {} ({})", global.name, global.unit_path), thread.clone()));
            }
            (round.initial, pending)
        };
        let pending: Vec<String> = pending.into_iter().filter(|(_, thread)| busy(thread)).map(|(label, _)| label).collect();
        if pending.is_empty() {
            return;
        }
        if let Some(round) = self.round.lock().as_mut() {
            round.warned = true;
        }
        let start = if initial { "scripts start now" } else { "the reload goes on" };
        runtime.output.warn(format!(
            "Shade Script setup is still running after {} s, so {start} without waiting for {}; start endless loops with task.spawn",
            SETUP_LIMIT.as_secs(),
            pending.join(", ")
        ));
    }

    fn construct_added(&self, lua: &Lua, runtime: &RuntimeShared, added: &[&'static str]) {
        if added.is_empty() {
            return;
        }
        let set = custom::current();
        let instances: Vec<Instance> = std::iter::once(runtime.game.clone()).chain(runtime.game.descendants()).filter(|instance| instance.class().meta.custom.is_some()).collect();
        for instance in instances {
            let chain: Vec<&'static str> = set.chain(instance.class_name()).iter().map(|class| class.name).collect();
            if chain.iter().any(|name| added.contains(name)) && !self.is_constructed(&instance) {
                if let Err(error) = self.ensure(lua, runtime, &instance) {
                    runtime.output.error(error_message(&error));
                }
            }
        }
    }

    fn start_global(&self, lua: &Lua, runtime: &RuntimeShared, global: &Arc<CustomGlobal>, via_init: bool) -> Option<Thread> {
        let chunk = global.unit.as_ref()?;
        let unit = Arc::as_ptr(chunk) as *const u8 as usize;
        let token = self.tokens.fetch_add(1, Ordering::AcqRel) + 1;
        {
            let mut slots = self.globals.lock();
            let slot = slots.entry(global.name).or_default();
            slot.unit = Some(unit);
            slot.token = token;
            slot.running = true;
            slot.via_init = via_init;
            slot.failure = None;
        }
        runtime.remember_chunk(&global.unit_path, &global.unit_path);
        let name = global.name;
        let unit_path = global.unit_path.clone();
        let started = instantiate_global(lua, &global.unit_path, chunk, &self.global_envs).and_then(|function| {
            let finish = lua.create_function(move |lua, (ok, values): (bool, MultiValue)| {
                let runtime = runtime_handle(lua)?;
                runtime.classes.finish_global(lua, &runtime, name, &unit_path, token, ok, values);
                Ok(())
            })?;
            runtime.scheduler.spawn(lua, Target::Function(self.run_global.clone()), ResumeArgs::Values(MultiValue::from_vec(vec![Value::Function(function), Value::Function(finish)])))
        });
        match started {
            Ok(thread) => Some(thread),
            Err(error) => {
                let message = format!("Global {} could not start: {}: {}", global.name, global.unit_path, error_message(&error));
                let waiters = {
                    let mut slots = self.globals.lock();
                    slots.get_mut(name).filter(|slot| slot.token == token).map(|slot| {
                        slot.running = false;
                        if via_init {
                            slot.failure = Some(message.clone());
                        }
                        std::mem::take(&mut slot.waiters)
                    })
                };
                self.fail_waiters(runtime, waiters.unwrap_or_default(), &message);
                if !via_init {
                    runtime.output.error(message);
                }
                None
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn finish_global(&self, lua: &Lua, runtime: &RuntimeShared, name: &'static str, unit_path: &str, token: u64, ok: bool, values: MultiValue) {
        let (waiters, via_init) = {
            let mut slots = self.globals.lock();
            let Some(slot) = slots.get_mut(name).filter(|slot| slot.token == token) else {
                return;
            };
            slot.running = false;
            (std::mem::take(&mut slot.waiters), std::mem::replace(&mut slot.via_init, false))
        };
        let outcome = if !ok {
            Err(values.front().map(|value| value.to_string().unwrap_or_else(|_| format!("{value:?}"))).unwrap_or_default())
        } else if values.len() != 1 {
            Err(format!("{unit_path}: a global's unit must return exactly one value, but it returned {}", values.len()))
        } else {
            Ok(values.into_iter().next().unwrap_or(Value::Nil))
        };
        let outcome = outcome.and_then(|value| self.define(lua, name, value.clone()).map(|()| value));
        match outcome {
            Ok(value) => {
                for (thread, guard) in waiters {
                    runtime.scheduler.queue(Pending::resume(thread, ResumeArgs::success(ResumeArgs::Values(MultiValue::from_vec(vec![value.clone()])))).guarded(guard));
                }
            }
            Err(reason) => {
                self.undefine(lua, runtime, name);
                let message = format!("Global {name} failed to set up, so it is nil: {reason}");
                if via_init && waiters.is_empty() {
                    if let Some(slot) = self.globals.lock().get_mut(name) {
                        slot.failure = Some(message.clone());
                    }
                }
                if !via_init {
                    let location = crate::output::parse_location(&reason).map(|(chunk, line)| runtime.locate(chunk, line)).unwrap_or_else(|| runtime.locate(unit_path, 1));
                    runtime.output.write(OutputLevel::Error, message.clone(), false, Some(location));
                }
                self.fail_waiters(runtime, waiters, &message);
            }
        }
    }

    fn fail_waiters(&self, runtime: &RuntimeShared, waiters: Vec<(Thread, Arc<AtomicBool>)>, message: &str) {
        for (thread, guard) in waiters {
            runtime.scheduler.queue(Pending::resume(thread, ResumeArgs::Failure(message.to_string())).guarded(guard));
        }
    }

    fn define(&self, lua: &Lua, name: &'static str, value: Value) -> Result<(), String> {
        let globals = custom_globals(lua).map_err(|error| error_message(&error))?;
        let defined = self.globals.lock().get(name).is_some_and(|slot| slot.defined);
        let declared = self.declared.lock().remove(name);
        if !defined && !declared && !matches!(globals.get::<Value>(name), Ok(Value::Nil)) {
            return Err(format!("{name} is already a global in this runtime (from the engine or an extension)"));
        }
        write_global(lua, name, value).map_err(|error| error_message(&error))?;
        if let Some(slot) = self.globals.lock().get_mut(name) {
            slot.defined = true;
        }
        self.announce(name);
        Ok(())
    }

    fn announce(&self, name: &str) {
        if self.declared_signal.has_bindings() {
            self.declared_signal.fire(vec![Variant::String(name.to_string())]);
        }
    }

    fn undefine(&self, lua: &Lua, runtime: &RuntimeShared, name: &'static str) {
        let defined = self.globals.lock().get_mut(name).is_some_and(|slot| std::mem::replace(&mut slot.defined, false));
        if defined {
            self.clear_global(lua, runtime, name);
        }
    }

    fn clear_global(&self, lua: &Lua, runtime: &RuntimeShared, name: &str) {
        if let Err(error) = write_global(lua, name, Value::Nil) {
            runtime.output.error(format!("Global {name} could not be cleared: {}", error_message(&error)));
        }
    }

    pub(crate) fn declared_signal(&self) -> &GameBindableInput {
        &self.declared_signal
    }

    pub(crate) fn has_global(&self, name: &str) -> bool {
        self.globals.lock().get(name).is_some_and(|slot| slot.defined) || self.declared.lock().contains(name)
    }

    pub(crate) fn global_value(&self, lua: &Lua, name: &str) -> mlua::Result<Value> {
        if self.has_global(name) { read_global(lua, name) } else { Ok(Value::Nil) }
    }

    pub(crate) fn init_global(&self, lua: &Lua, runtime: &RuntimeShared, thread: Thread, name: &str) -> mlua::Result<(bool, Value)> {
        let set = custom::current();
        let Some(global) = set.get_global(name).cloned() else {
            if self.declared.lock().contains(name) {
                return Ok((true, read_global(lua, name)?));
            }
            return Err(mlua::Error::runtime(format!("Globals.Init: there is no {name}.{} in classes/", custom::GLOBAL_EXTENSION)));
        };
        if global.unit.is_none() {
            return Err(mlua::Error::runtime(format!("Globals.Init: {name} has no {}", global.unit_path)));
        }
        let guard = Arc::new(AtomicBool::new(false));
        let (defined, running) = {
            let mut slots = self.globals.lock();
            let slot = slots.entry(global.name).or_default();
            if slot.running {
                slot.waiters.push((thread.clone(), guard.clone()));
            }
            (slot.defined, slot.running)
        };
        if defined {
            return Ok((true, read_global(lua, global.name)?));
        }
        if running {
            return Ok((false, Value::Nil));
        }
        self.start_global(lua, runtime, &global, true);
        let (defined, failure) = {
            let mut slots = self.globals.lock();
            let Some(slot) = slots.get_mut(global.name) else {
                return Err(mlua::Error::runtime(format!("Globals.Init: {name} was removed while it was being set up")));
            };
            if slot.running {
                slot.waiters.push((thread, guard));
                return Ok((false, Value::Nil));
            }
            (slot.defined, slot.failure.take())
        };
        match (defined, failure) {
            (true, _) => Ok((true, read_global(lua, global.name)?)),
            (false, Some(failure)) => Err(mlua::Error::runtime(failure)),
            (false, None) => Err(mlua::Error::runtime(format!("Globals.Init: {name} could not be set up"))),
        }
    }

    pub(crate) fn declare_global(&self, lua: &Lua, name: &str, value: Value) -> mlua::Result<()> {
        let fail = |message: String| Err(mlua::Error::runtime(format!("Globals.Declare: {message}")));
        if !custom::parse::is_identifier(name) {
            return fail(format!("\"{name}\" is not a valid global name; use letters, digits and _, starting with a letter"));
        }
        if custom::ENGINE_GLOBALS.contains(&name) {
            return fail(format!("{name} is an engine global"));
        }
        if let Some(global) = custom::current().get_global(name) {
            let hint = if global.deferred { "; set it up with Globals.Init" } else { "" };
            return fail(format!("{name} is declared by {}{hint}", global.path));
        }
        if value.is_nil() {
            return fail(format!("{name} needs a value; remove a global with Globals.Remove"));
        }
        if !self.declared.lock().contains(name) && !matches!(custom_globals(lua)?.get::<Value>(name)?, Value::Nil) {
            return fail(format!("{name} is already a global"));
        }
        write_global(lua, name, value)?;
        self.declared.lock().insert(name.to_string());
        self.announce(name);
        Ok(())
    }

    pub(crate) fn remove_global(&self, lua: &Lua, name: &str) -> mlua::Result<bool> {
        if let Some(global) = custom::current().get_global(name) {
            return Err(mlua::Error::runtime(format!("Globals.Remove: {name} comes from {}; only globals made with Globals.Declare can be removed", global.path)));
        }
        if !self.declared.lock().remove(name) {
            return Ok(false);
        }
        write_global(lua, name, Value::Nil)?;
        Ok(true)
    }

    pub(crate) fn global_names(&self) -> Vec<String> {
        let mut names: Vec<String> = self.globals.lock().iter().filter(|(_, slot)| slot.defined).map(|(name, _)| name.to_string()).collect();
        names.extend(self.declared.lock().iter().cloned());
        names.sort();
        names
    }

    fn register(&self, lua: &Lua, runtime: &RuntimeShared, class: &Arc<CustomClass>) -> mlua::Result<Option<(bool, Option<Thread>)>> {
        let unit = class.unit.as_ref().map(|chunk| Arc::as_ptr(chunk) as *const u8 as usize);
        let parent_table = class.parent.and_then(|parent| self.loaded.lock().get(parent).map(|loaded| loaded.table.clone()));
        let (table, fresh) = {
            let mut loaded = self.loaded.lock();
            match loaded.get_mut(class.name) {
                Some(existing) if existing.unit == unit => {
                    let table = existing.table.clone();
                    drop(loaded);
                    table.raw_set("Super", parent_table.clone())?;
                    self.set.call::<()>((class.name, class.parent, table, class.traits.clone()))?;
                    return Ok(None);
                }
                Some(existing) => {
                    existing.unit = unit;
                    (existing.table.clone(), false)
                }
                None => {
                    let table = lua.create_table()?;
                    table.raw_set("Data", lua.create_table()?)?;
                    loaded.insert(class.name, Loaded { table: table.clone(), unit });
                    (table, true)
                }
            }
        };
        if !fresh {
            let functions: Vec<Value> = table.clone().pairs::<Value, Value>().filter_map(Result::ok).filter(|(_, value)| matches!(value, Value::Function(_))).map(|(key, _)| key).collect();
            for key in functions {
                table.raw_set(key, Value::Nil)?;
            }
        }
        table.raw_set("Name", class.name)?;
        table.raw_set("Super", parent_table)?;
        self.set.call::<()>((class.name, class.parent, table.clone(), class.traits.clone()))?;
        let thread = match &class.unit {
            Some(chunk) => {
                runtime.remember_chunk(&class.unit_path, &class.unit_path);
                let function = instantiate_unit(lua, &class.unit_path, chunk, "class", &table)?;
                Some(runtime.scheduler.spawn(lua, Target::Function(self.boot.clone()), ResumeArgs::Values(MultiValue::from_vec(vec![Value::Function(function), Value::Table(table.clone())])))?)
            }
            None => None,
        };
        Ok(Some((fresh, thread)))
    }

    fn register_trait(&self, lua: &Lua, runtime: &RuntimeShared, trait_: &Arc<custom::CustomTrait>) -> mlua::Result<Option<Option<Thread>>> {
        let unit = trait_.unit.as_ref().map(|chunk| Arc::as_ptr(chunk) as *const u8 as usize);
        let table = {
            let mut traits = self.traits.lock();
            match traits.get_mut(trait_.name) {
                Some(existing) if existing.unit == unit => return Ok(None),
                Some(existing) => {
                    existing.unit = unit;
                    existing.table.clone()
                }
                None => {
                    let table = lua.create_table()?;
                    table.raw_set("Data", lua.create_table()?)?;
                    traits.insert(trait_.name, Loaded { table: table.clone(), unit });
                    table
                }
            }
        };
        let functions: Vec<Value> = table.clone().pairs::<Value, Value>().filter_map(Result::ok).filter(|(_, value)| matches!(value, Value::Function(_))).map(|(key, _)| key).collect();
        for key in functions {
            table.raw_set(key, Value::Nil)?;
        }
        table.raw_set("Name", trait_.name)?;
        self.set_trait.call::<()>((trait_.name, table.clone()))?;
        let thread = match &trait_.unit {
            Some(chunk) => {
                runtime.remember_chunk(&trait_.unit_path, &trait_.unit_path);
                let function = instantiate_unit(lua, &trait_.unit_path, chunk, "trait", &table)?;
                Some(runtime.scheduler.spawn(lua, Target::Function(self.boot.clone()), ResumeArgs::Values(MultiValue::from_vec(vec![Value::Function(function), Value::Table(table)])))?)
            }
            None => None,
        };
        Ok(Some(thread))
    }

    fn check_unit(&self, class: &Arc<CustomClass>, table: &Table) {
        let set = custom::current();
        let chain = set.chain(class.name);
        for method in &class.methods {
            let implemented = self.find.call::<Option<Function>>((class.name, method.name)).ok().flatten().is_some();
            if !implemented {
                let diagnostic = match method.origin.and_then(|origin| set.get_trait(origin)) {
                    Some(origin) => custom::Diagnostic::warning(
                        &class.class_path,
                        class.line,
                        format!("{} gets {} from trait {}, but neither {} nor {} defines it", class.name, method.name, origin.name, class.unit_path, origin.unit_path),
                    ),
                    None => custom::Diagnostic::warning(&class.class_path, method.line, format!("{} declares {}, but {} doesn't define function class.{}(self, ...)", class.name, method.name, class.unit_path, method.name)),
                };
                custom::report_once(format!("missing:{}:{}:{}", class.name, method.name, set.generation), diagnostic);
            }
        }
        let declared: HashSet<&str> = chain.iter().flat_map(|ancestor| ancestor.methods.iter().map(|method| method.name)).collect();
        let extra: Vec<String> = table
            .clone()
            .pairs::<Value, Value>()
            .filter_map(Result::ok)
            .filter(|(_, value)| matches!(value, Value::Function(_)))
            .filter_map(|(key, _)| key.as_string().map(|key| key.to_string_lossy()))
            .filter(|name| !declared.contains(name.as_str()) && !HOOKS.contains(&name.as_str()) && !custom::CLASS_FIELDS.contains(&name.as_str()))
            .collect();
        for name in extra {
            custom::report_once(
                format!("extra:{}:{name}:{}", class.name, set.generation),
                custom::Diagnostic::warning(&class.unit_path, 1, format!("class.{name} isn't declared; add `method {name}(...)` to {} to call it on instances", class.class_path)),
            );
        }
    }

    fn is_constructed(&self, instance: &Instance) -> bool {
        self.constructed.lock().get(&instance.ptr_id()).is_some_and(|entry| entry.uuid == instance.uuid())
    }

    pub(crate) fn ensure(&self, lua: &Lua, runtime: &RuntimeShared, instance: &Instance) -> mlua::Result<Table> {
        let slot = key(instance);
        if self.is_constructed(instance)
            && let Value::Table(existing) = self.data.raw_get(slot)?
        {
            return Ok(existing);
        }
        let data = lua.create_table()?;
        self.data.raw_set(slot, &data)?;
        self.constructed.lock().insert(instance.ptr_id(), Constructed { uuid: instance.uuid(), instance: instance.downgrade(), hooked: None });
        if self.registered(instance.class_name()) {
            self.bind_hooks(lua, runtime, instance);
            runtime.scheduler.spawn(lua, Target::Function(self.construct.clone()), ResumeArgs::Values(MultiValue::from_vec(vec![
                instance.class_name().into_lua(lua)?,
                instance.clone().into_lua(lua)?,
            ])))?;
        }
        Ok(data)
    }

    pub(crate) fn ensure_tree(&self, lua: &Lua, runtime: &RuntimeShared, root: &Instance) -> mlua::Result<()> {
        for instance in std::iter::once(root.clone()).chain(root.descendants()) {
            if instance.class().meta.custom.is_some() && !self.is_constructed(&instance) {
                self.ensure(lua, runtime, &instance)?;
            }
        }
        Ok(())
    }

    fn bind_hooks(&self, _lua: &Lua, runtime: &RuntimeShared, instance: &Instance) {
        let wanted = self.has_hooks.call::<bool>(instance.class_name()).unwrap_or(false);
        let mut constructed = self.constructed.lock();
        let Some(entry) = constructed.get_mut(&instance.ptr_id()) else {
            return;
        };
        match (&entry.hooked, wanted) {
            (Some(binding), false) => {
                binding.destroy();
                entry.hooked = None;
            }
            (None, true) => {
                custom::note_hooks();
                entry.hooked = Some(instance.signals().class_hook().bind_lua(self.hook_id.clone(), self.hook.clone(), runtime.scheduler.clone()));
            }
            _ => {}
        }
    }

    fn rebind(&self, lua: &Lua, runtime: &RuntimeShared) {
        let instances: Vec<Instance> = self.constructed.lock().values().filter_map(|entry| entry.instance.upgrade()).collect();
        for instance in instances {
            if self.registered(instance.class_name()) {
                self.bind_hooks(lua, runtime, &instance);
            }
        }
    }

    pub(crate) fn prune(&self) {
        let dead: Vec<usize> = {
            let mut constructed = self.constructed.lock();
            let dead: Vec<usize> = constructed.iter().filter(|(_, entry)| !entry.instance.is_alive()).map(|(key, _)| *key).collect();
            for key in &dead {
                if let Some(entry) = constructed.remove(key)
                    && let Some(binding) = entry.hooked
                {
                    binding.destroy();
                }
            }
            crate::memory::shrink_map(&mut constructed);
            dead
        };
        for key in dead {
            let _ = self.data.raw_set(LightUserData(key as *mut c_void), Value::Nil);
        }
    }

    pub(crate) fn release(&self) {
        for (_, entry) in self.constructed.lock().drain() {
            if let Some(binding) = entry.hooked {
                binding.destroy();
            }
        }
    }

    pub(crate) fn member(&self, lua: &Lua, runtime: &RuntimeShared, instance: &Instance, key: &str) -> mlua::Result<Option<Value>> {
        let data = self.ensure(lua, runtime, instance)?;
        if key == "Data" {
            return Ok(Some(Value::Table(data)));
        }
        if instance.class().find_property(key).is_some() {
            return Ok(None);
        }
        match custom::member(instance.class_name(), key) {
            Some(Member::Event(name)) => Ok(Some(lua.create_userdata(LuaSignal(instance.signals().event(name))).map(Value::UserData)?)),
            Some(Member::Method(name)) => {
                let class_name = instance.class_name();
                if let Some(cached) = self.dispatchers.lock().get(&(class_name, name)) {
                    return Ok(Some(Value::Function(cached.clone())));
                }
                let set = custom::current();
                let missing = match custom::method_declaration(class_name, name) {
                    Some((declaring, line)) => match declaring.method(name).and_then(|method| method.origin).and_then(|origin| set.get_trait(origin)) {
                        Some(origin) => format!(
                            "{class_name}:{name}() comes from trait {} ({}), but neither {} nor {} defines function {name}(self, ...)",
                            origin.name, origin.path, declaring.unit_path, origin.unit_path
                        ),
                        None => format!(
                            "{class_name}:{name}() is declared in {} (line {line}), but {} doesn't define function class.{name}(self, ...)",
                            declaring.class_path, declaring.unit_path
                        ),
                    },
                    None => format!("{class_name}:{name}() has no implementation"),
                };
                let dispatcher = self.method.call::<Function>((class_name, name, missing))?;
                self.dispatchers.lock().insert((class_name, name), dispatcher.clone());
                Ok(Some(Value::Function(dispatcher)))
            }
            None => Ok(None),
        }
    }

    fn unit_frame(&self, lua: &Lua) -> Option<Frame> {
        for level in 1..MAX_STACK_WALK {
            let function = lua.inspect_stack(level, |debug| debug.function())?;
            let Some(environment) = function.environment() else {
                continue;
            };
            if matches!(environment.raw_get::<Value>("script"), Ok(Value::UserData(_))) {
                return None;
            }
            for global in ["class", "trait"] {
                if let Ok(Value::Table(table)) = environment.raw_get::<Value>(global) {
                    return Some(Frame::Unit(table.to_pointer()));
                }
            }
            if matches!(self.global_envs.raw_get::<Value>(&environment), Ok(Value::Boolean(true))) {
                return Some(Frame::Global);
            }
        }
        None
    }

    pub(crate) fn inside_class(&self, lua: &Lua, instance: &Instance) -> bool {
        let Some(Frame::Unit(frame)) = self.unit_frame(lua) else {
            return false;
        };
        let set = custom::current();
        let loaded = self.loaded.lock();
        if set.chain(instance.class_name()).iter().any(|class| loaded.get(class.name).is_some_and(|loaded| loaded.table.to_pointer() == frame)) {
            return true;
        }
        drop(loaded);
        let traits = self.traits.lock();
        instance.class().meta.custom.is_some_and(|shape| shape.traits.iter().any(|name| traits.get(name).is_some_and(|loaded| loaded.table.to_pointer() == frame)))
    }

    pub(crate) fn inside_unit(&self, lua: &Lua) -> bool {
        let frame = match self.unit_frame(lua) {
            Some(Frame::Global) => return true,
            Some(Frame::Unit(frame)) => frame,
            None => return false,
        };
        self.loaded.lock().values().any(|loaded| loaded.table.to_pointer() == frame) || self.traits.lock().values().any(|loaded| loaded.table.to_pointer() == frame)
    }

    pub(crate) fn changing(&self, instance: &Instance, property: &str, value: Value) -> mlua::Result<Value> {
        let Some(hook) = self.find.call::<Option<Function>>((instance.class_name(), "Changing"))? else {
            return Ok(value);
        };
        let result: Value = hook.call((instance.clone(), property, value.clone())).map_err(|error| mlua::Error::runtime(hook_error(&error)))?;
        Ok(if result.is_nil() { value } else { result })
    }
}
