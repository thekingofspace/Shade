use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use mlua::{Error, FromLua, Function, Lua, MultiValue, Thread, Value};
use uuid::Uuid;

use super::scheduler::{Pending, ResumeArgs, Target, error_message};
use super::{Chunk, RuntimeShared, runtime_handle};
use crate::instance::{Instance, ModuleScript, game};

type ThreadKey = usize;

struct Waiter {
    thread: Thread,
    guard: Arc<AtomicBool>,
}

enum ModuleEntry {
    Loading { name: String, loader: Option<ThreadKey>, waiters: Vec<Waiter> },
    Loaded(Value),
    Failed(String),
}

#[derive(Default)]
pub(crate) struct ModuleCache {
    entries: HashMap<Uuid, ModuleEntry>,
    paths: HashMap<Uuid, String>,
    loader_of: HashMap<ThreadKey, Uuid>,
    waiting_on: HashMap<ThreadKey, Uuid>,
    owners: HashMap<Uuid, crate::instance::WeakInstance>,
}

impl ModuleCache {
    pub(crate) fn prune(&mut self) {
        let dead: Vec<Uuid> = self
            .owners
            .iter()
            .filter(|(key, owner)| owner.upgrade().is_none() && !matches!(self.entries.get(*key), Some(ModuleEntry::Loading { .. })))
            .map(|(key, _)| *key)
            .collect();
        for key in dead {
            self.owners.remove(&key);
            self.entries.remove(&key);
            self.paths.remove(&key);
        }
        crate::memory::shrink_map(&mut self.entries);
        crate::memory::shrink_map(&mut self.owners);
    }

    pub(crate) fn path_of_result(&self, value: &Value) -> Option<String> {
        self.entries.iter().find_map(|(key, entry)| match entry {
            ModuleEntry::Loaded(result) if result == value => self.paths.get(key).cloned(),
            _ => None,
        })
    }
}

fn thread_key(thread: &Thread) -> ThreadKey {
    thread.to_pointer() as ThreadKey
}

fn load_failure(message: &str) -> String {
    format!("Requested module experienced an error while loading: {message}")
}

impl ModuleCache {
    fn would_cycle(&self, requester: ThreadKey, target: Uuid) -> bool {
        let Some(&mine) = self.loader_of.get(&requester) else {
            return false;
        };
        let mut seen = HashSet::new();
        let mut current = target;
        loop {
            if current == mine {
                return true;
            }
            if !seen.insert(current) {
                return false;
            }
            let Some(ModuleEntry::Loading { loader: Some(loader), .. }) = self.entries.get(&current) else {
                return false;
            };
            let Some(&next) = self.waiting_on.get(loader) else {
                return false;
            };
            current = next;
        }
    }
}

fn resolve(lua: &Lua, runtime: &RuntimeShared, target: Value) -> mlua::Result<Instance> {
    let module = match &target {
        Value::String(path) => {
            let path = path.to_str()?.to_string();
            let service = game::get_service(&runtime.game, "GameModuleService")
                .ok_or_else(|| Error::runtime("GameModuleService is missing"))?;
            path.split(['/', '.'])
                .filter(|segment| !segment.is_empty())
                .try_fold(service, |parent, segment| parent.find_first_child(segment, false))
                .ok_or_else(|| Error::runtime(format!("Module {path} was not found in GameModuleService")))?
        }
        other => Instance::from_lua(other.clone(), lua)
            .map_err(|_| Error::runtime("Attempted to call require with invalid argument(s)."))?,
    };
    if module.cast::<ModuleScript>().is_none() {
        return Err(Error::runtime(format!(
            "Attempted to call require with a {} ({}); a ModuleScript is required",
            module.class_name(),
            module.full_name()
        )));
    }
    Ok(module)
}

pub(crate) fn require_impl(lua: &Lua, (thread, target): (Thread, Value)) -> mlua::Result<(bool, Value)> {
    let runtime = runtime_handle(lua)?;
    let module = resolve(lua, &runtime, target)?;
    let key = module.uuid();
    let requester = thread_key(&thread);
    let guard = Arc::new(AtomicBool::new(false));
    {
        let mut cache = runtime.modules.lock();
        if let Some(entry) = cache.entries.get(&key) {
            match entry {
                ModuleEntry::Loaded(value) => return Ok((true, value.clone())),
                ModuleEntry::Failed(message) => return Err(Error::runtime(load_failure(message))),
                ModuleEntry::Loading { name, .. } => {
                    if cache.would_cycle(requester, key) {
                        return Err(Error::runtime(format!("Cyclic require detected while loading {name}")));
                    }
                }
            }
            if let Some(ModuleEntry::Loading { waiters, .. }) = cache.entries.get_mut(&key) {
                waiters.push(Waiter { thread, guard });
            }
            cache.waiting_on.insert(requester, key);
            return Ok((false, Value::Nil));
        }
        cache.owners.insert(key, module.downgrade());
        cache.entries.insert(
            key,
            ModuleEntry::Loading {
                name: module.full_name(),
                loader: None,
                waiters: vec![Waiter { thread, guard: guard.clone() }],
            },
        );
        cache.waiting_on.insert(requester, key);
    }

    let path = match runtime.source_path_of(&module) {
        Ok(path) => path,
        Err(message) => {
            settle(lua, &runtime, key, Err(message.clone()));
            guard.store(true, Ordering::SeqCst);
            return Err(Error::runtime(load_failure(&message)));
        }
    };
    runtime.modules.lock().paths.insert(key, path.clone());
    runtime.remember_chunk(&module.full_name(), &path);
    let start = {
        let module = module.clone();
        move |lua: &Lua, chunk: Result<Chunk, String>| start_module(lua, module, chunk)
    };
    match runtime.cached_chunk(&path) {
        Some(chunk) => start(lua, Ok(chunk)),
        None => runtime.load_chunk(path, start),
    }

    let mut cache = runtime.modules.lock();
    let finished = match cache.entries.get(&key) {
        Some(ModuleEntry::Loaded(value)) => Some(Ok(value.clone())),
        Some(ModuleEntry::Failed(message)) => Some(Err(message.clone())),
        _ => None,
    };
    match finished {
        Some(outcome) if !guard.swap(true, Ordering::SeqCst) => {
            cache.waiting_on.remove(&requester);
            drop(cache);
            outcome.map(|value| (true, value)).map_err(|message| Error::runtime(load_failure(&message)))
        }
        _ => Ok((false, Value::Nil)),
    }
}

fn start_module(lua: &Lua, module: Instance, chunk: Result<Chunk, String>) {
    let Ok(runtime) = runtime_handle(lua) else {
        return;
    };
    let key = module.uuid();
    let launched = chunk
        .and_then(|chunk| {
            super::instantiate_chunk(lua, Some(&module), &module.full_name(), &chunk)
                .map_err(|error| error_message(&error))
        })
        .and_then(|loader| {
            let thread = lua.create_thread(runtime.module_runner.clone()).map_err(|error| error_message(&error))?;
            Ok((thread, loader))
        });
    match launched {
        Ok((thread, loader)) => {
            {
                let mut cache = runtime.modules.lock();
                cache.loader_of.insert(thread_key(&thread), key);
                if let Some(ModuleEntry::Loading { loader: slot, .. }) = cache.entries.get_mut(&key) {
                    *slot = Some(thread_key(&thread));
                }
            }
            let args = MultiValue::from_vec(vec![
                Value::Function(runtime.module_settle.clone()),
                Value::Function(loader),
                match mlua::IntoLua::into_lua(module, lua) {
                    Ok(value) => value,
                    Err(error) => return settle(lua, &runtime, key, Err(error_message(&error))),
                },
            ]);
            if let Err(error) = runtime.scheduler.spawn(lua, Target::Thread(thread), ResumeArgs::Values(args)) {
                settle(lua, &runtime, key, Err(error_message(&error)));
            }
        }
        Err(message) => settle(lua, &runtime, key, Err(message)),
    }
}

pub(crate) fn settle_impl(lua: &Lua, (module, ok, results): (Instance, bool, MultiValue)) -> mlua::Result<()> {
    let runtime = runtime_handle(lua)?;
    let outcome = if !ok {
        let message = results.front().map(|value| value.to_string().unwrap_or_default()).unwrap_or_default();
        Err(message)
    } else if results.len() != 1 {
        Err("Module code did not return exactly one value".to_string())
    } else {
        Ok(results.into_iter().next().unwrap_or(Value::Nil))
    };
    settle(lua, &runtime, module.uuid(), outcome);
    Ok(())
}

fn settle(lua: &Lua, runtime: &RuntimeShared, key: Uuid, outcome: Result<Value, String>) {
    let waiters = {
        let mut cache = runtime.modules.lock();
        let previous = cache.entries.insert(
            key,
            match &outcome {
                Ok(value) => ModuleEntry::Loaded(value.clone()),
                Err(message) => ModuleEntry::Failed(message.clone()),
            },
        );
        let Some(ModuleEntry::Loading { loader, waiters, .. }) = previous else {
            return;
        };
        if let Some(loader) = loader {
            cache.loader_of.remove(&loader);
        }
        for waiter in &waiters {
            cache.waiting_on.remove(&thread_key(&waiter.thread));
        }
        waiters
    };
    let _ = lua;
    for waiter in waiters {
        let args = match &outcome {
            Ok(value) => ResumeArgs::success(ResumeArgs::Values(MultiValue::from_vec(vec![value.clone()]))),
            Err(message) => ResumeArgs::Failure(load_failure(message)),
        };
        runtime.scheduler.queue(Pending::resume(waiter.thread, args).guarded(waiter.guard));
    }
}

pub(crate) fn create_functions(lua: &Lua, wrap_yielding: &Function) -> mlua::Result<(Function, Function)> {
    let require = wrap_yielding.call::<Function>(lua.create_function(require_impl)?)?;
    let settle = lua.create_function(settle_impl)?;
    Ok((require, settle))
}
