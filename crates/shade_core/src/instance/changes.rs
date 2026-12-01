use std::sync::atomic::Ordering;

use parking_lot::Mutex;

use super::{Instance, WeakInstance};

pub const RENDER: u8 = 1;
pub const PHYSICS: u8 = 1 << 1;
pub const BODIES: u8 = 1 << 2;

const FEEDS: usize = 8;

static QUEUES: [Mutex<Vec<WeakInstance>>; FEEDS] = [const { Mutex::new(Vec::new()) }; FEEDS];

pub(super) fn notify(instance: &Instance, watch: u8) {
    let fresh = watch & !instance.0.queued.fetch_or(watch, Ordering::AcqRel);
    if fresh == 0 {
        return;
    }
    for (bit, queue) in QUEUES.iter().enumerate() {
        if fresh & (1 << bit) != 0 {
            queue.lock().push(instance.downgrade());
        }
    }
}

pub fn watch(instance: &Instance, feed: u8) {
    instance.0.watch.fetch_or(feed, Ordering::AcqRel);
}

pub fn unwatch(instance: &Instance, feed: u8) {
    instance.0.watch.fetch_and(!feed, Ordering::AcqRel);
}

pub fn is_watched(instance: &Instance, feed: u8) -> bool {
    instance.0.watch.load(Ordering::Acquire) & feed != 0
}

pub fn drain(feed: u8) -> Vec<Instance> {
    let Some(queue) = QUEUES.get(feed.trailing_zeros() as usize) else {
        return Vec::new();
    };
    let pending = std::mem::take(&mut *queue.lock());
    pending
        .into_iter()
        .filter_map(|weak| {
            let instance = weak.upgrade()?;
            instance.0.queued.fetch_and(!feed, Ordering::AcqRel);
            Some(instance)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::instance::{ClassHandle, Part};

    #[test]
    fn watched_writes_are_queued_once_per_drain_and_revisions_follow_the_write() {
        let part = Part::new();
        let instance = part.instance().clone();
        let feed = 1 << 7;
        part.set_anchored(true);
        assert!(drain(feed).is_empty());
        watch(&instance, feed);
        let before = instance.revision();
        part.set_anchored(false);
        part.set_locked(true);
        assert!(instance.revision() > before);
        let drained = drain(feed);
        assert_eq!(drained.len(), 1);
        assert!(drained[0] == instance);
        assert!(drain(feed).is_empty());
        part.set_locked(false);
        assert_eq!(drain(feed).len(), 1);
        unwatch(&instance, feed);
        part.set_locked(true);
        assert!(drain(feed).is_empty());
    }

    #[test]
    fn subtree_revisions_bump_only_the_changed_branch() {
        let root = crate::instance::Folder::new();
        let left = crate::instance::Folder::new();
        let right = crate::instance::Folder::new();
        left.instance().set_parent(Some(root.instance())).expect("parent");
        right.instance().set_parent(Some(root.instance())).expect("parent");
        let (root_before, left_before, right_before) = (root.instance().subtree_revision(), left.instance().subtree_revision(), right.instance().subtree_revision());
        let leaf = Part::new();
        leaf.instance().set_parent(Some(left.instance())).expect("parent");
        assert!(root.instance().subtree_revision() > root_before);
        assert!(left.instance().subtree_revision() > left_before);
        assert_eq!(right.instance().subtree_revision(), right_before);
        let walk = left.instance().cached_descendants();
        assert_eq!(walk.len(), 1);
        let unrelated = Part::new();
        unrelated.instance().set_parent(Some(right.instance())).expect("parent");
        assert!(std::sync::Arc::ptr_eq(&walk, &left.instance().cached_descendants()));
        leaf.instance().set_parent(None).expect("unparent");
        assert!(left.instance().cached_descendants().is_empty());
    }
}
