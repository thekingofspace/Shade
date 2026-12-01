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
    fn prune(&mut self) {
        self.slots.retain(|slot| slot.handler.live());
        self.prune_at = (self.slots.len() * 2).max(PRUNE_FLOOR);
        crate::memory::shrink_vec(&mut self.slots);
    }
}

struct SignalInner {
    name: &'static str,
    state: Mutex<SignalState>,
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
        Self(Arc::new(SignalInner { name, state: Mutex::new(SignalState::default()) }))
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
        let mut state = self.0.state.lock();
        if let Some(id) = &id {
            state.slots.retain(|slot| slot.id.as_ref() != Some(id));
        }
        if state.slots.len() >= state.prune_at {
            state.prune();
        }
        let key = state.next_key;
        state.next_key += 1;
        state.slots.push(Slot { key, id, handler, once });
        Binding { signal: Arc::downgrade(&self.0), key }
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
        let mut state = self.0.state.lock();
        let before = state.slots.len();
        state.slots.retain(|slot| slot.id.as_deref() != Some(id));
        state.slots.len() != before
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
        self.0.state.lock().slots.iter().any(|slot| slot.handler.live())
    }

    pub fn binding_count(&self) -> usize {
        self.0.state.lock().slots.iter().filter(|slot| slot.handler.live()).count()
    }

    pub fn disconnect_all(&self) {
        let slots = std::mem::take(&mut self.0.state.lock().slots);
        drop(slots);
    }

    pub fn disconnect_scripts(&self) {
        let removed: Vec<Slot> = {
            let mut state = self.0.state.lock();
            let (native, scripts) = std::mem::take(&mut state.slots).into_iter().partition(|slot| matches!(slot.handler, Handler::Native(_)));
            state.slots = native;
            scripts
        };
        drop(removed);
    }

    pub fn fire(&self, args: Vec<Variant>) {
        dispatch(&self.0, SignalArgs::Variants(args), None);
    }

    pub fn fire_args(&self, args: SignalArgs) {
        dispatch(&self.0, args, None);
    }
}

fn take_handlers(signal: &SignalInner, only: Option<u64>) -> Vec<Handler> {
    let mut state = signal.state.lock();
    let mut handlers = Vec::new();
    let mut dead = 0;
    state.slots.retain(|slot| {
        if !slot.handler.live() {
            dead += 1;
            return false;
        }
        let selected = only.is_none_or(|key| key == slot.key);
        if selected {
            handlers.push(slot.handler.clone());
        }
        !(selected && slot.once)
    });
    if dead > 0 {
        crate::memory::shrink_vec(&mut state.slots);
    }
    handlers
}

fn dispatch(signal: &SignalInner, args: SignalArgs, only: Option<u64>) {
    for handler in take_handlers(signal, only) {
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
            drop(removed);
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
