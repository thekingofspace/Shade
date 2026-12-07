use std::collections::HashMap;

use crate::instance::structure::{Drained, Moved, StructureFeed};
use crate::instance::{BasePart, Instance};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Scope {
    Out,
    Shown,
    Stored,
    Gui,
}

#[derive(Default)]
pub(super) struct PartTracker {
    feed: StructureFeed,
    synced: Option<(Option<usize>, u64)>,
    epoch: u64,
    parts: HashMap<usize, (BasePart, bool)>,
}

#[derive(Default)]
pub(super) struct Tracked {
    pub resynced: bool,
    pub moved: Vec<usize>,
    pub removed: Vec<usize>,
    pub parents: Vec<usize>,
}

impl PartTracker {
    pub(super) fn epoch(&self) -> u64 {
        self.epoch
    }

    pub(super) fn get(&self, key: usize) -> Option<&(BasePart, bool)> {
        self.parts.get(&key)
    }

    pub(super) fn contains(&self, key: usize) -> bool {
        self.parts.contains_key(&key)
    }

    pub(super) fn keys(&self) -> Vec<usize> {
        self.parts.keys().copied().collect()
    }

    pub(super) fn sync(&mut self, game: Option<&Instance>, layers: u64) -> Tracked {
        let rewatched = self.feed.watch(game);
        let drained = self.feed.drain();
        let wanted = (game.map(Instance::ptr_id), layers);
        let moves = match drained {
            Drained::Moves(moves) if !rewatched && self.synced == Some(wanted) => moves,
            _ => {
                self.synced = Some(wanted);
                self.epoch += 1;
                self.parts = game.map(collect).unwrap_or_default().into_iter().map(|(part, visible)| (part.ptr_id(), (part, visible))).collect();
                return Tracked { resynced: true, ..Tracked::default() };
            }
        };
        let mut tracked = Tracked::default();
        if let Some(game) = game
            && !moves.is_empty()
        {
            self.apply(game, &moves, &mut tracked);
        }
        tracked
    }

    fn apply(&mut self, game: &Instance, moves: &[Moved], tracked: &mut Tracked) {
        for parent in crate::instance::structure::parents(moves) {
            if self.parts.contains_key(&parent.ptr_id()) {
                tracked.parents.push(parent.ptr_id());
            }
        }
        for root in crate::instance::structure::roots(moves) {
            let (scope, framed) = scope_of(game, &root);
            let mut stack = vec![(root, framed)];
            while let Some((node, framed)) = stack.pop() {
                let class = node.class();
                if class.inherits(&crate::instance::parts::BASE_PART) && class.name != "Union" {
                    let key = node.ptr_id();
                    let visible = match scope {
                        Scope::Shown => Some(true),
                        Scope::Stored => Some(false),
                        Scope::Gui if framed => Some(true),
                        _ => None,
                    };
                    match visible.zip(node.cast::<BasePart>()) {
                        Some((visible, part)) => {
                            self.parts.insert(key, (part, visible));
                            tracked.moved.push(key);
                        }
                        None => {
                            if self.parts.remove(&key).is_some() {
                                tracked.removed.push(key);
                            }
                        }
                    }
                }
                let framed = framed || class.name == "ViewportFrame";
                stack.extend(node.children().into_iter().map(|child| (child, framed)));
            }
        }
    }
}

fn scope_of(game: &Instance, instance: &Instance) -> (Scope, bool) {
    let mut framed = false;
    let mut node = instance.clone();
    loop {
        let Some(parent) = node.parent() else {
            return (Scope::Out, false);
        };
        if parent == *game {
            let scope = match node.class_name() {
                "Workspace" => Scope::Shown,
                "RenderedStorage" => Scope::Stored,
                "GameUI" if node.is_service() => Scope::Gui,
                _ => Scope::Out,
            };
            return (scope, framed);
        }
        if parent.class_name() == "ViewportFrame" {
            framed = true;
        }
        node = parent;
    }
}

pub(super) fn collect(game: &Instance) -> Vec<(BasePart, bool)> {
    let mut parts: Vec<(BasePart, bool)> = super::viewport_frames::viewport_parts(game)
        .into_iter()
        .filter(|instance| instance.class_name() != "Union")
        .filter_map(|instance| instance.cast::<BasePart>())
        .map(|part| (part, true))
        .collect();
    for (service, visible) in [("Workspace", true), ("RenderedStorage", false)] {
        if let Some(container) = game.find_first_child_of_class(service) {
            parts.extend(
                container
                    .cached_descendants()
                    .iter()
                    .filter(|instance| instance.class_name() != "Union")
                    .filter_map(|instance| instance.cast::<BasePart>())
                    .map(|part| (part, visible)),
            );
        }
    }
    parts
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::instance::{ClassHandle, DataModel, Folder, Part};

    fn snapshot(tracker: &PartTracker) -> Vec<(usize, bool)> {
        let mut parts: Vec<(usize, bool)> = tracker.parts.iter().map(|(key, (_, visible))| (*key, *visible)).collect();
        parts.sort_unstable();
        parts
    }

    fn full(game: &Instance) -> Vec<(usize, bool)> {
        let mut parts: Vec<(usize, bool)> = collect(game).into_iter().map(|(part, visible)| (part.ptr_id(), visible)).collect();
        parts.sort_unstable();
        parts.dedup();
        parts
    }

    struct Lcg(u64);

    impl Lcg {
        fn next(&mut self, bound: usize) -> usize {
            self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            ((self.0 >> 33) as usize) % bound.max(1)
        }
    }

    #[test]
    fn incremental_tracking_matches_a_full_collection_after_random_moves() {
        for seed in [7, 19, 31, 43] {
            random_moves(seed);
        }
    }

    fn random_moves(seed: u64) {
        let game = DataModel::new(None);
        let game = game.instance().clone();
        let workspace = game.find_first_child_of_class("Workspace").expect("workspace");
        let stored = crate::instance::game::get_service(&game, "RenderedStorage");
        let gui = crate::instance::game::get_service(&game, "GameUI");
        let mut tracker = PartTracker::default();
        assert!(tracker.sync(Some(&game), 0).resynced);
        let mut pool: Vec<Instance> = Vec::new();
        let mut containers: Vec<Instance> = vec![workspace.clone()];
        containers.extend(stored.iter().cloned());
        if let Some(gui) = &gui {
            let frame = Instance::new("ViewportFrame").expect("viewport frame");
            frame.set_parent(Some(gui)).expect("frame");
            containers.push(gui.clone());
            containers.push(frame);
        }
        let mut random = Lcg(seed);
        for step in 0..600 {
            match random.next(6) {
                0 | 1 => {
                    let instance = if random.next(3) == 0 { Folder::new().instance().clone() } else { Part::new().instance().clone() };
                    let parent = if random.next(4) == 0 || pool.is_empty() { containers[random.next(containers.len())].clone() } else { pool[random.next(pool.len())].clone() };
                    let _ = instance.set_parent(Some(&parent));
                    pool.push(instance);
                }
                2 if !pool.is_empty() => {
                    let instance = pool[random.next(pool.len())].clone();
                    let parent = if random.next(3) == 0 { containers[random.next(containers.len())].clone() } else { pool[random.next(pool.len())].clone() };
                    let _ = instance.set_parent(Some(&parent));
                }
                3 if !pool.is_empty() => {
                    let instance = pool[random.next(pool.len())].clone();
                    let _ = instance.set_parent(None);
                }
                4 if !pool.is_empty() => {
                    let index = random.next(pool.len());
                    let _ = pool[index].destroy();
                    pool.swap_remove(index);
                }
                _ if !pool.is_empty() => {
                    let instance = pool[random.next(pool.len())].clone();
                    let copy = instance.deep_clone();
                    let _ = copy.set_parent(Some(&containers[random.next(containers.len())]));
                    pool.push(copy);
                }
                _ => {}
            }
            if step % 7 == 0 || step % 11 == 0 {
                let tracked = tracker.sync(Some(&game), 0);
                assert!(!tracked.resynced);
                assert_eq!(snapshot(&tracker), full(&game), "seed {seed} step {step}");
            }
        }
        tracker.sync(Some(&game), 0);
        assert_eq!(snapshot(&tracker), full(&game));
    }

    #[test]
    fn removed_parts_and_parent_parts_are_reported() {
        let game = DataModel::new(None);
        let game = game.instance().clone();
        let workspace = game.find_first_child_of_class("Workspace").expect("workspace");
        let mut tracker = PartTracker::default();
        let holder = Part::new();
        holder.instance().set_parent(Some(&workspace)).expect("parent");
        tracker.sync(Some(&game), 0);
        let model = Folder::new();
        let inner = Part::new();
        inner.instance().set_parent(Some(model.instance())).expect("parent");
        model.instance().set_parent(Some(holder.instance())).expect("parent");
        let tracked = tracker.sync(Some(&game), 0);
        assert_eq!(tracked.moved, vec![inner.ptr_id()]);
        assert_eq!(tracked.parents, vec![holder.ptr_id()]);
        model.instance().set_parent(None).expect("unparent");
        let tracked = tracker.sync(Some(&game), 0);
        assert_eq!(tracked.removed, vec![inner.ptr_id()]);
        assert!(tracker.sync(Some(&game), 1).resynced, "a viewport layer change resyncs");
        let other = DataModel::new(None);
        assert!(tracker.sync(Some(other.instance()), 1).resynced, "a new game resyncs");
    }
}
