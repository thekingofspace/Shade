use std::sync::{Arc, Weak};

use mlua::{Function, MultiValue, Thread};
use parking_lot::Mutex;

use crate::instance::Variant;
use crate::scripting::convert::lua_to_variant;
use crate::scripting::scheduler::{ResumeArgs, Scheduler};

pub type NativeHandler = Arc<dyn Fn(&[Variant]) + Send + Sync>;

#[derive(Clone)]
enum Handler {
    Native(NativeHandler),
    Lua { function: Function, scheduler: Scheduler },
    Resume { thread: Thread, scheduler: Scheduler },
}

impl Handler {
    fn live(&self) -> bool {
        match self {
            Self::Native(_) => true,
            Self::Lua { scheduler, .. } | Self::Resume { scheduler, .. } => !scheduler.is_closed(),
        }
    }

    fn state(&self) -> Option<&mlua::WeakLua> {
        match self {
            Self::Native(_) => None,
            Self::Lua { function, .. } => Some(function.weak_lua()),
            Self::Resume { thread, .. } => Some(thread.weak_lua()),
        }
    }

    fn retire(self) {
        match self {
            Self::Native(handler) => drop(handler),
            Self::Lua { function, scheduler } => scheduler.dispose(function),
            Self::Resume { thread, scheduler } => scheduler.dispose(thread),
        }
    }
}

fn retire(slots: Vec<Slot>) {
    for slot in slots {
        slot.handler.retire();
    }
}

const PRUNE_FLOOR: usize = 16;

struct Slot {
    key: u64,
    id: Option<String>,
    handler: Handler,
    once: bool,
}

#[derive(Default)]
struct SignalState {
    next_key: u64,
    slots: Vec<Slot>,
    prune_at: usize,
}

impl SignalState {
    fn take_where(&mut self, mut remove: impl FnMut(&Slot) -> bool) -> Vec<Slot> {
        self.slots.extract_if(.., |slot| remove(slot)).collect()
    }

    fn prune(&mut self) -> Vec<Slot> {
        let dead = self.take_where(|slot| !slot.handler.live());
        self.prune_at = (self.slots.len() * 2).max(PRUNE_FLOOR);
        crate::memory::shrink_vec(&mut self.slots);
        dead
    }
}

impl Drop for SignalState {
    fn drop(&mut self) {
        retire(std::mem::take(&mut self.slots));
    }
}

pub trait BindWatcher: Send + Sync {
    fn bound(&self);
}

struct SignalInner {
    name: &'static str,
    state: Mutex<SignalState>,
    bound: std::sync::atomic::AtomicBool,
    watcher: Option<Weak<dyn BindWatcher>>,
}

pub type ArgsBuilder = Arc<dyn Fn(&mlua::Lua) -> mlua::Result<MultiValue> + Send + Sync>;

#[derive(Clone)]
pub enum SignalArgs {
    Variants(Vec<Variant>),
    Lua(MultiValue),
    Builder(ArgsBuilder),
}

impl SignalArgs {
    fn to_variants(&self) -> Vec<Variant> {
        match self {
            Self::Variants(values) => values.clone(),
            Self::Lua(values) => values.iter().map(lua_to_variant).collect(),
            Self::Builder(_) => Vec::new(),
        }
    }

    fn to_resume_args(&self, as_yield_result: bool) -> ResumeArgs {
        let args = match self {
            Self::Variants(values) => ResumeArgs::Variants(values.clone()),
            Self::Lua(values) => ResumeArgs::Values(values.clone()),
            Self::Builder(builder) => {
                let builder = builder.clone();
                ResumeArgs::Callback(Box::new(move |lua| builder(lua)))
            }
        };
        if as_yield_result { ResumeArgs::success(args) } else { args }
    }
}

#[derive(Clone)]
pub struct GameBindableInput(Arc<SignalInner>);

#[derive(Clone)]
pub struct Binding {
    signal: Weak<SignalInner>,
    key: u64,
}

impl GameBindableInput {
    pub fn new(name: &'static str) -> Self {
        Self(Arc::new(SignalInner { name, state: Mutex::new(SignalState::default()), bound: std::sync::atomic::AtomicBool::new(false), watcher: None }))
    }

    pub(crate) fn watched(name: &'static str, watcher: Weak<dyn BindWatcher>) -> Self {
        Self(Arc::new(SignalInner { name, state: Mutex::new(SignalState::default()), bound: std::sync::atomic::AtomicBool::new(false), watcher: Some(watcher) }))
    }

    pub fn name(&self) -> &'static str {
        self.0.name
    }

    pub fn handle_count(&self) -> usize {
        Arc::strong_count(&self.0)
    }

    pub fn same_as(&self, other: &GameBindableInput) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }

    fn insert(&self, id: Option<String>, handler: Handler, once: bool) -> Binding {
        if let Some(watcher) = self.0.watcher.as_ref().and_then(Weak::upgrade) {
            watcher.bound();
        }
        let mut removed = Vec::new();
        let binding = {
            let mut state = self.0.state.lock();
            if let Some(id) = &id {
                let owner = handler.state();
                removed = state.take_where(|slot| slot.id.as_ref() == Some(id) && (owner.is_none() || slot.handler.state().is_none_or(|state| Some(state) == owner)));
            }
            if state.slots.len() >= state.prune_at {
                removed.extend(state.prune());
            }
            let key = state.next_key;
            state.next_key += 1;
            state.slots.push(Slot { key, id, handler, once });
            self.0.bound.store(true, std::sync::atomic::Ordering::Release);
            Binding { signal: Arc::downgrade(&self.0), key }
        };
        retire(removed);
        binding
    }

    pub fn bind_native(&self, id: Option<String>, handler: impl Fn(&[Variant]) + Send + Sync + 'static) -> Binding {
        self.insert(id, Handler::Native(Arc::new(handler)), false)
    }

    pub fn bind_native_once(&self, handler: impl Fn(&[Variant]) + Send + Sync + 'static) -> Binding {
        self.insert(None, Handler::Native(Arc::new(handler)), true)
    }

    pub fn bind_lua(&self, id: String, function: Function, scheduler: Scheduler) -> Binding {
        self.insert(Some(id), Handler::Lua { function, scheduler }, false)
    }

    pub fn bind_lua_once(&self, id: String, function: Function, scheduler: Scheduler) -> Binding {
        self.insert(Some(id), Handler::Lua { function, scheduler }, true)
    }

    pub fn resume_on_fire(&self, thread: Thread, scheduler: Scheduler) -> Binding {
        self.insert(None, Handler::Resume { thread, scheduler }, true)
    }

    pub fn unbind(&self, id: &str) -> bool {
        let removed = self.0.state.lock().take_where(|slot| slot.id.as_deref() == Some(id));
        let found = !removed.is_empty();
        retire(removed);
        found
    }

    pub fn unbind_in(&self, id: &str, lua: &mlua::Lua) -> bool {
        let owner = lua.weak();
        let removed = self.0.state.lock().take_where(|slot| slot.id.as_deref() == Some(id) && slot.handler.state().is_none_or(|state| *state == owner));
        let found = !removed.is_empty();
        retire(removed);
        found
    }

    pub fn find_in(&self, id: &str, lua: &mlua::Lua) -> Option<Binding> {
        let owner = lua.weak();
        let state = self.0.state.lock();
        state
            .slots
            .iter()
            .find(|slot| slot.id.as_deref() == Some(id) && slot.handler.state().is_none_or(|state| *state == owner))
            .map(|slot| Binding { signal: Arc::downgrade(&self.0), key: slot.key })
    }

    pub fn find(&self, id: &str) -> Option<Binding> {
        let state = self.0.state.lock();
        state
            .slots
            .iter()
            .find(|slot| slot.id.as_deref() == Some(id))
            .map(|slot| Binding { signal: Arc::downgrade(&self.0), key: slot.key })
    }

    pub fn has_bindings(&self) -> bool {
        if !self.0.bound.load(std::sync::atomic::Ordering::Acquire) {
            return false;
        }
        self.0.state.lock().slots.iter().any(|slot| slot.handler.live())
    }

    pub fn binding_count(&self) -> usize {
        self.0.state.lock().slots.iter().filter(|slot| slot.handler.live()).count()
    }

    pub fn disconnect_all(&self) {
        let slots = std::mem::take(&mut self.0.state.lock().slots);
        retire(slots);
    }

    pub fn disconnect_scripts(&self) {
        let removed = self.0.state.lock().take_where(|slot| !matches!(slot.handler, Handler::Native(_)));
        retire(removed);
    }

    pub fn fire(&self, args: Vec<Variant>) {
        dispatch(&self.0, SignalArgs::Variants(args), None);
    }

    pub fn fire_args(&self, args: SignalArgs) {
        dispatch(&self.0, args, None);
    }
}

fn take_handlers(signal: &SignalInner, only: Option<u64>) -> (Vec<Handler>, Vec<Slot>) {
    let mut handlers = Vec::new();
    let mut state = signal.state.lock();
    let mut dead = false;
    let removed: Vec<Slot> = state
        .slots
        .extract_if(.., |slot| {
            if !slot.handler.live() {
                dead = true;
                return true;
            }
            let selected = only.is_none_or(|key| key == slot.key);
            if selected {
                handlers.push(slot.handler.clone());
            }
            selected && slot.once
        })
        .collect();
    if dead {
        crate::memory::shrink_vec(&mut state.slots);
    }
    drop(state);
    (handlers, removed)
}

fn dispatch(signal: &SignalInner, args: SignalArgs, only: Option<u64>) {
    let (handlers, dead) = take_handlers(signal, only);
    retire(dead);
    let origin = match &args {
        SignalArgs::Lua(values) => values.iter().find_map(mlua::Value::weak_lua).cloned(),
        _ => None,
    };
    let mut foreign: Option<SignalArgs> = None;
    for handler in handlers {
        let args = match (&origin, handler.state()) {
            (Some(origin), Some(state)) if origin != state => &*foreign.get_or_insert_with(|| crate::scripting::message::portable_args(origin, &args)),
            _ => &args,
        };
        match handler {
            Handler::Native(handler) => handler(&args.to_variants()),
            Handler::Lua { function, scheduler } => scheduler.queue_function(function, args.to_resume_args(false)),
            Handler::Resume { thread, scheduler } => scheduler.queue_thread(thread, args.to_resume_args(true)),
        }
    }
}

impl Binding {
    pub fn is_connected(&self) -> bool {
        self.signal
            .upgrade()
            .is_some_and(|signal| signal.state.lock().slots.iter().any(|slot| slot.key == self.key))
    }

    pub fn id(&self) -> Option<String> {
        let signal = self.signal.upgrade()?;
        let state = signal.state.lock();
        state.slots.iter().find(|slot| slot.key == self.key)?.id.clone()
    }

    pub fn destroy(&self) {
        if let Some(signal) = self.signal.upgrade() {
            let removed = {
                let mut state = signal.state.lock();
                state.slots.iter().position(|slot| slot.key == self.key).map(|index| state.slots.remove(index))
            };
            if let Some(slot) = removed {
                slot.handler.retire();
            }
        }
    }

    pub fn fire(&self, args: SignalArgs) {
        if let Some(signal) = self.signal.upgrade() {
            dispatch(&signal, args, Some(self.key));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::output::OutputSink;

    #[test]
    fn handlers_of_closed_runtimes_are_dropped() {
        let lua = mlua::Lua::new();
        let scheduler = Scheduler::new(OutputSink::new());
        let signal = GameBindableInput::new("Test");
        for index in 0..100 {
            signal.bind_lua(format!("handler{index}"), lua.create_function(|_, ()| Ok(())).unwrap(), scheduler.clone());
        }
        let native = signal.bind_native(None, |_| {});
        assert_eq!(signal.binding_count(), 101);
        scheduler.close();
        assert_eq!(signal.binding_count(), 1);
        signal.fire(Vec::new());
        assert_eq!(scheduler.pending_work(), 0, "a closed scheduler takes no work");
        assert_eq!(signal.0.state.lock().slots.len(), 1, "dead handlers are removed when the signal fires");
        assert!(native.is_connected());
        for round in 0..30 {
            let runtime = Scheduler::new(OutputSink::new());
            for index in 0..10 {
                signal.bind_lua(format!("round{round}_{index}"), lua.create_function(|_, ()| Ok(())).unwrap(), runtime.clone());
            }
            runtime.close();
        }
        assert!(signal.0.state.lock().slots.len() < 140, "binding prunes dead handlers as the list grows");
        assert_eq!(signal.binding_count(), 1);
    }
}
