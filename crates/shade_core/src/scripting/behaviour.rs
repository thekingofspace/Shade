use std::collections::HashMap;
use std::sync::LazyLock;
use std::sync::atomic::{AtomicBool, Ordering};

use parking_lot::Mutex;

use crate::instance::{Instance, WeakInstance};

const QUEUE_LIMIT: usize = 20_000;

static USED: AtomicBool = AtomicBool::new(false);
static QUEUE: LazyLock<Mutex<HashMap<usize, Vec<WeakInstance>>>> = LazyLock::new(Default::default);
static WATCHED: LazyLock<Mutex<HashMap<usize, usize>>> = LazyLock::new(Default::default);

pub fn any_used() -> bool {
    USED.load(Ordering::Acquire)
}

pub fn watch(root: &Instance, watching: bool) {
    let key = root.ptr_id();
    let mut watched = WATCHED.lock();
    if watching {
        *watched.entry(key).or_default() += 1;
        return;
    }
    let remaining = watched.get_mut(&key).map(|count| {
        *count -= 1;
        *count
    });
    if remaining == Some(0) {
        watched.remove(&key);
        drop(watched);
        QUEUE.lock().remove(&key);
    }
}

pub fn touched(instance: &Instance) {
    if instance.behaviour().is_none() && !any_used() {
        return;
    }
    USED.store(true, Ordering::Release);
    let root = instance.root();
    if !root.is_data_model() {
        return;
    }
    let root = root.ptr_id();
    if !WATCHED.lock().contains_key(&root) {
        return;
    }
    let mut queue = QUEUE.lock();
    let list = queue.entry(root).or_default();
    if list.len() >= QUEUE_LIMIT {
        list.retain(|weak| weak.upgrade().is_some());
        if list.len() >= QUEUE_LIMIT {
            list.drain(..QUEUE_LIMIT / 2);
        }
    }
    list.push(instance.downgrade());
}

pub fn take(root: &Instance) -> Vec<Instance> {
    let mut queue = QUEUE.lock();
    queue.retain(|key, list| {
        list.retain(|weak| weak.upgrade().is_some());
        !list.is_empty() && WATCHED.lock().contains_key(key)
    });
    crate::memory::shrink_map(&mut queue);
    queue.remove(&root.ptr_id()).unwrap_or_default().iter().filter_map(WeakInstance::upgrade).collect()
}

pub fn queued() -> usize {
    QUEUE.lock().values().map(Vec::len).sum()
}

pub fn wants(instance: &Instance, root: &Instance) -> Option<Instance> {
    if instance.is_destroyed() || !instance.awake() || instance.is_a("BaseScript") || !crate::custom::behaviour_allowed(instance) || instance.root() != *root {
        return None;
    }
    let behaviour = instance.behaviour()?;
    (!crate::instance::game::in_inert_storage(instance)).then_some(behaviour)
}
