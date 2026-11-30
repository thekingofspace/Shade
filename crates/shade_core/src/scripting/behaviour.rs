use std::collections::HashMap;
use std::sync::LazyLock;
use std::sync::atomic::{AtomicBool, Ordering};

use parking_lot::Mutex;

use crate::instance::{Instance, WeakInstance};

const QUEUE_LIMIT: usize = 20_000;

static USED: AtomicBool = AtomicBool::new(false);
static QUEUE: LazyLock<Mutex<HashMap<usize, Vec<WeakInstance>>>> = LazyLock::new(Default::default);

pub fn any_used() -> bool {
    USED.load(Ordering::Acquire)
}

pub fn touched(instance: &Instance) {
    if instance.behaviour().is_none() && !any_used() {
        return;
    }
    USED.store(true, Ordering::Release);
    let root = instance.root().ptr_id();
    let mut queue = QUEUE.lock();
    let list = queue.entry(root).or_default();
    if list.len() >= QUEUE_LIMIT {
        list.drain(..QUEUE_LIMIT / 2);
    }
    list.push(instance.downgrade());
}

pub fn take(root: &Instance) -> Vec<Instance> {
    let mut queue = QUEUE.lock();
    queue.retain(|_, list| {
        list.retain(|weak| weak.upgrade().is_some());
        !list.is_empty()
    });
    queue.remove(&root.ptr_id()).unwrap_or_default().iter().filter_map(WeakInstance::upgrade).collect()
}

pub fn wants(instance: &Instance, root: &Instance) -> Option<Instance> {
    if instance.is_destroyed() || !instance.awake() || instance.is_a("BaseScript") || instance.root() != *root {
        return None;
    }
    instance.behaviour()
}
