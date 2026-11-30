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

    pub fn same_as(&self, other: &GameBindableInput) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }

    fn insert(&self, id: Option<String>, handler: Handler, once: bool) -> Binding {
        let mut state = self.0.state.lock();
        if let Some(id) = &id {
            state.slots.retain(|slot| slot.id.as_ref() != Some(id));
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
        !self.0.state.lock().slots.is_empty()
    }

    pub fn binding_count(&self) -> usize {
        self.0.state.lock().slots.len()
    }

    pub fn disconnect_all(&self) {
        self.0.state.lock().slots.clear();
    }

    pub fn disconnect_scripts(&self) {
        self.0.state.lock().slots.retain(|slot| matches!(slot.handler, Handler::Native(_)));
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
    state.slots.retain(|slot| {
        let selected = only.is_none_or(|key| key == slot.key);
        if selected {
            handlers.push(slot.handler.clone());
        }
        !(selected && slot.once)
    });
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
            signal.state.lock().slots.retain(|slot| slot.key != self.key);
        }
    }

    pub fn fire(&self, args: SignalArgs) {
        if let Some(signal) = self.signal.upgrade() {
            dispatch(&signal, args, Some(self.key));
        }
    }
}
