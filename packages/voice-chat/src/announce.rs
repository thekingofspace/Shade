use std::sync::Arc;

use parking_lot::Mutex;
use shade_core::GameBindableInput;
use shade_core::mlua::{Lua, MultiValue};
use shade_core::signal::SignalArgs;

const BACKLOG: usize = 256;

pub type Build = Arc<dyn Fn(&Lua) -> shade_core::mlua::Result<MultiValue> + Send + Sync>;

struct Pending {
    key: u64,
    build: Build,
}

pub struct Announcer {
    pub signal: GameBindableInput,
    pending: Mutex<Vec<Pending>>,
}

impl Announcer {
    pub fn new(name: &'static str) -> Self {
        Self { signal: GameBindableInput::new(name), pending: Mutex::new(Vec::new()) }
    }

    pub fn announce(&self, key: u64, build: Build) {
        {
            let mut pending = self.pending.lock();
            if !pending.is_empty() || !self.signal.has_bindings() {
                if pending.len() >= BACKLOG {
                    pending.remove(0);
                }
                pending.push(Pending { key, build });
                return;
            }
        }
        self.signal.fire_args(SignalArgs::Builder(build));
    }

    pub fn withdraw(&self, key: u64) -> bool {
        let mut pending = self.pending.lock();
        let before = pending.len();
        pending.retain(|entry| entry.key != key);
        pending.len() != before
    }

    pub fn flush(&self) {
        if !self.signal.has_bindings() {
            return;
        }
        let pending: Vec<Pending> = std::mem::take(&mut *self.pending.lock());
        for entry in pending {
            self.signal.fire_args(SignalArgs::Builder(entry.build));
        }
    }

    pub fn clear(&self) {
        self.pending.lock().clear();
    }
}
