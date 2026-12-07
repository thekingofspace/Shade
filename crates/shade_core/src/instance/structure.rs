use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

use parking_lot::Mutex;

use super::{Instance, WeakInstance};

pub const CAPACITY: usize = 1 << 16;

pub struct Moved {
    pub instance: Instance,
    pub from: Option<Instance>,
    pub to: Option<Instance>,
}

pub enum Drained {
    Moves(Vec<Moved>),
    Overflowed,
}

struct Queue {
    id: u64,
    root: Option<(usize, WeakInstance)>,
    events: Vec<Moved>,
    detached: std::collections::HashSet<usize>,
    overflowed: bool,
}

static QUEUES: Mutex<Vec<Queue>> = Mutex::new(Vec::new());
static LISTENING: AtomicUsize = AtomicUsize::new(0);
static NEXT: AtomicU64 = AtomicU64::new(1);

pub struct StructureFeed {
    id: u64,
}

impl Default for StructureFeed {
    fn default() -> Self {
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        QUEUES.lock().push(Queue { id, root: None, events: Vec::new(), detached: std::collections::HashSet::new(), overflowed: false });
        Self { id }
    }
}

impl StructureFeed {
    pub fn watch(&self, root: Option<&Instance>) -> bool {
        let mut released = Vec::new();
        let changed = {
            let mut queues = QUEUES.lock();
            let Some(queue) = queues.iter_mut().find(|queue| queue.id == self.id) else {
                return true;
            };
            let current = queue.root.as_ref().and_then(|(_, weak)| weak.upgrade());
            if current.as_ref() == root {
                false
            } else {
                if queue.root.is_some() {
                    LISTENING.fetch_sub(1, Ordering::AcqRel);
                }
                queue.root = root.map(|root| (root.ptr_id(), root.downgrade()));
                if queue.root.is_some() {
                    LISTENING.fetch_add(1, Ordering::AcqRel);
                }
                released = std::mem::take(&mut queue.events);
                queue.detached.clear();
                queue.overflowed = false;
                true
            }
        };
        drop(released);
        changed
    }

    pub fn drain(&self) -> Drained {
        let mut queues = QUEUES.lock();
        let Some(queue) = queues.iter_mut().find(|queue| queue.id == self.id) else {
            return Drained::Overflowed;
        };
        queue.detached.clear();
        if std::mem::take(&mut queue.overflowed) {
            return Drained::Overflowed;
        }
        Drained::Moves(std::mem::take(&mut queue.events))
    }
}

impl Drop for StructureFeed {
    fn drop(&mut self) {
        let removed = {
            let mut queues = QUEUES.lock();
            let position = queues.iter().position(|queue| queue.id == self.id);
            position.map(|position| queues.swap_remove(position))
        };
        if let Some(queue) = removed
            && queue.root.is_some()
        {
            LISTENING.fetch_sub(1, Ordering::AcqRel);
        }
    }
}

pub(super) fn listening() -> bool {
    LISTENING.load(Ordering::Acquire) > 0
}

pub(super) fn record(instance: &Instance, from: Option<&Instance>, to: Option<&Instance>) {
    let from_root = from.map(Instance::root).map(|root| root.ptr_id());
    let to_root = to.map(Instance::root).map(|root| root.ptr_id());
    let own = instance.ptr_id();
    let mut released = Vec::new();
    {
        let mut queues = QUEUES.lock();
        for queue in queues.iter_mut() {
            let Some((root, _)) = &queue.root else {
                continue;
            };
            let root = *root;
            let tracked = |tree: Option<usize>| tree.is_some_and(|tree| tree == root || queue.detached.contains(&tree));
            if !tracked(from_root) && !tracked(to_root) && !queue.detached.contains(&own) {
                continue;
            }
            if queue.overflowed {
                continue;
            }
            if queue.events.len() >= CAPACITY {
                queue.overflowed = true;
                queue.detached.clear();
                released.push(std::mem::take(&mut queue.events));
                continue;
            }
            let destination = to_root.unwrap_or(own);
            if destination != root {
                queue.detached.insert(destination);
            }
            queue.events.push(Moved { instance: instance.clone(), from: from.cloned(), to: to.cloned() });
        }
    }
    drop(released);
}

pub fn roots(moves: &[Moved]) -> Vec<Instance> {
    let mut seen = std::collections::HashSet::with_capacity(moves.len());
    let unique: Vec<Instance> = moves.iter().filter(|moved| seen.insert(moved.instance.ptr_id())).map(|moved| moved.instance.clone()).collect();
    unique.iter().filter(|instance| !instance.ancestors().any(|ancestor| seen.contains(&ancestor.ptr_id()))).cloned().collect()
}

pub fn parents(moves: &[Moved]) -> Vec<Instance> {
    let mut seen = std::collections::HashSet::with_capacity(moves.len() * 2);
    moves.iter().flat_map(|moved| moved.from.iter().chain(moved.to.iter())).filter(|parent| seen.insert(parent.ptr_id())).cloned().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::instance::{ClassHandle, DataModel, Folder, Part};

    #[test]
    fn moves_into_and_out_of_the_watched_game_are_recorded_once_each() {
        let game = DataModel::new(None);
        let workspace = game.instance().find_first_child_of_class("Workspace").expect("workspace");
        let feed = StructureFeed::default();
        assert!(feed.watch(Some(game.instance())));
        assert!(!feed.watch(Some(game.instance())));
        let model = Folder::new();
        let part = Part::new();
        part.instance().set_parent(Some(model.instance())).expect("parent");
        let Drained::Moves(moves) = feed.drain() else { panic!("overflow") };
        assert!(moves.is_empty(), "moves inside detached trees are not recorded");
        model.instance().set_parent(Some(&workspace)).expect("parent");
        part.instance().set_parent(None).expect("unparent");
        let Drained::Moves(moves) = feed.drain() else { panic!("overflow") };
        assert_eq!(moves.len(), 2);
        assert!(moves[0].instance == *model.instance());
        assert!(moves[0].to.as_ref() == Some(&workspace));
        assert!(moves[1].instance == *part.instance());
        assert!(moves[1].from.as_ref() == Some(model.instance()));
        let other = DataModel::new(None);
        let stray = Part::new();
        stray.instance().set_parent(Some(other.instance())).expect("parent");
        let Drained::Moves(moves) = feed.drain() else { panic!("overflow") };
        assert!(moves.is_empty(), "other games are not recorded");
    }

    #[test]
    fn moves_inside_a_tree_that_left_the_game_are_recorded_until_the_next_drain() {
        let game = DataModel::new(None);
        let workspace = game.instance().find_first_child_of_class("Workspace").expect("workspace");
        let feed = StructureFeed::default();
        feed.watch(Some(game.instance()));
        let group = Folder::new();
        let weld = Part::new();
        weld.instance().set_parent(Some(group.instance())).expect("parent");
        group.instance().set_parent(Some(&workspace)).expect("parent");
        let _ = feed.drain();
        let holder = Folder::new();
        let outer = Folder::new();
        group.instance().set_parent(None).expect("unparent");
        weld.instance().set_parent(Some(holder.instance())).expect("parent");
        holder.instance().set_parent(Some(outer.instance())).expect("parent");
        group.instance().set_parent(Some(&workspace)).expect("parent");
        let Drained::Moves(moves) = feed.drain() else { panic!("overflow") };
        assert_eq!(moves.len(), 4, "the part left the game inside a detached tree and must still be reported");
        let roots = roots(&moves);
        assert!(roots.iter().any(|root| root == holder.instance()));
        let stray = Folder::new();
        let inner = Folder::new();
        inner.instance().set_parent(Some(stray.instance())).expect("parent");
        let Drained::Moves(moves) = feed.drain() else { panic!("overflow") };
        assert!(moves.is_empty(), "the detached set is cleared by the drain");
    }

    #[test]
    fn roots_skip_moves_inside_other_moved_subtrees() {
        let game = DataModel::new(None);
        let workspace = game.instance().find_first_child_of_class("Workspace").expect("workspace");
        let feed = StructureFeed::default();
        feed.watch(Some(game.instance()));
        let model = Folder::new();
        model.instance().set_parent(Some(&workspace)).expect("parent");
        let part = Part::new();
        part.instance().set_parent(Some(model.instance())).expect("parent");
        let Drained::Moves(moves) = feed.drain() else { panic!("overflow") };
        let roots = roots(&moves);
        assert_eq!(roots.len(), 1);
        assert!(roots[0] == *model.instance());
        assert_eq!(parents(&moves).len(), 2);
    }

    #[test]
    fn a_full_queue_reports_overflow_and_starts_over() {
        let game = DataModel::new(None);
        let workspace = game.instance().find_first_child_of_class("Workspace").expect("workspace");
        let feed = StructureFeed::default();
        feed.watch(Some(game.instance()));
        let left = Folder::new();
        let right = Folder::new();
        left.instance().set_parent(Some(&workspace)).expect("parent");
        right.instance().set_parent(Some(&workspace)).expect("parent");
        let part = Part::new();
        for _ in 0..CAPACITY / 2 + 1 {
            part.instance().set_parent(Some(left.instance())).expect("parent");
            part.instance().set_parent(Some(right.instance())).expect("parent");
        }
        assert!(matches!(feed.drain(), Drained::Overflowed));
        part.instance().set_parent(Some(left.instance())).expect("parent");
        let Drained::Moves(moves) = feed.drain() else { panic!("overflow") };
        assert_eq!(moves.len(), 1);
    }
}
