use bevy::platform::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};

use super::{Check, PartStamp, hash_weld, part_hash};
use crate::instance::ClassHandle;
use crate::instance::collision::CollisionGroups;
use crate::instance::structure::{Drained, Moved, StructureFeed};
use crate::instance::{BasePart, Instance, Weld};

struct Tracked {
    part: BasePart,
    order: u64,
    hash: u64,
    assembly: Option<u64>,
    volatile: bool,
}

struct TrackedWeld {
    weld: Weld,
    order: u64,
    ends: Option<(usize, usize)>,
    revision: u64,
}

pub struct Assembly {
    pub members: Vec<BasePart>,
    pub key: u64,
    pub anchored: bool,
}

#[derive(Default)]
pub struct Rebuilt {
    pub dissolved: Vec<Assembly>,
    pub formed: Vec<u64>,
}

#[derive(Default)]
struct Dirty {
    parts: Vec<usize>,
    assemblies: Vec<u64>,
}

#[derive(Default)]
pub struct AssemblyIndex {
    feed: StructureFeed,
    game: Option<usize>,
    workspace: Option<usize>,
    settings: Option<(u64, u64)>,
    next_order: u64,
    next_id: u64,
    parts: HashMap<usize, Tracked>,
    welds: HashMap<usize, TrackedWeld>,
    touching: HashMap<usize, Vec<usize>>,
    assemblies: HashMap<u64, Assembly>,
    stamps: HashMap<usize, PartStamp>,
    volatile: HashSet<usize>,
    generations: (u64, u64),
    weld_list: Option<Vec<Weld>>,
    framed_welds: HashMap<usize, (Weld, u64)>,
    framed_list: Option<Vec<Weld>>,
}

const VIEWPORT_FRAME: &str = "ViewportFrame";

fn viewports_exist() -> bool {
    crate::instance::any_live(&[VIEWPORT_FRAME])
}

fn in_viewport(instance: &Instance) -> bool {
    instance.ancestors().any(|ancestor| ancestor.is_a(VIEWPORT_FRAME))
}

fn framed_descendants(workspace: &Instance) -> HashSet<usize> {
    let frames = workspace.cached_class_matching("physics_viewport_frames", &[VIEWPORT_FRAME], |instance| instance.is_a(VIEWPORT_FRAME));
    frames.iter().flat_map(|frame| frame.cached_descendants().iter().map(Instance::ptr_id).collect::<Vec<_>>()).collect()
}

fn release_feeds(part: &Instance, weld_end: bool) {
    crate::instance::changes::unwatch(part, crate::instance::changes::BODIES);
    if !weld_end {
        crate::instance::changes::unwatch(part, crate::instance::changes::PHYSICS);
    }
}

fn settings_key(groups: &CollisionGroups) -> (u64, u64) {
    let style = if crate::overlap_box::active() { crate::overlap_box::snapshot().style } else { 0 };
    (mix(groups.encode()), style)
}

fn mix(value: impl Hash) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    value.hash(&mut hasher);
    hasher.finish()
}

fn weld_ends(weld: &Weld) -> Option<(usize, usize)> {
    weld.read(|state| state.parts().map(|(a, b)| (a.ptr_id(), b.ptr_id())))
}

fn watch_ends(weld: &Weld) {
    if let Some((a, b)) = weld.read(|state| state.parts()) {
        crate::instance::changes::watch(&a, crate::instance::changes::PHYSICS);
        crate::instance::changes::watch(&b, crate::instance::changes::PHYSICS);
    }
}

fn ends_of(ends: Option<(usize, usize)>) -> impl Iterator<Item = usize> {
    ends.into_iter().flat_map(|(a, b)| [a, b])
}

impl AssemblyIndex {
    pub fn covers(&self, game: &Instance) -> bool {
        self.game == Some(game.ptr_id())
    }

    pub fn clear(&mut self) {
        self.feed.watch(None);
        self.game = None;
        self.workspace = None;
        self.settings = None;
        self.parts.clear();
        self.welds.clear();
        self.touching.clear();
        self.assemblies.clear();
        self.stamps.clear();
        self.volatile.clear();
        self.weld_list = None;
        self.framed_welds.clear();
        self.framed_list = None;
    }

    pub fn epoch(&self) -> u64 {
        self.next_id
    }

    pub fn tracks(&self, part: usize) -> bool {
        self.parts.contains_key(&part)
    }

    pub fn framed_welds(&mut self) -> &[Weld] {
        if self.framed_list.is_none() {
            let mut welds: Vec<&(Weld, u64)> = self.framed_welds.values().collect();
            welds.sort_unstable_by_key(|(_, order)| *order);
            self.framed_list = Some(welds.into_iter().map(|(weld, _)| weld.clone()).collect());
        }
        self.framed_list.as_deref().unwrap_or_default()
    }

    pub fn assembly(&self, id: u64) -> Option<&Assembly> {
        self.assemblies.get(&id)
    }

    pub fn assemblies(&self) -> impl Iterator<Item = &Assembly> {
        self.assemblies.values()
    }

    pub fn anchored(&self, part: usize) -> bool {
        self.parts.get(&part).and_then(|tracked| tracked.assembly).and_then(|id| self.assemblies.get(&id)).is_some_and(|assembly| assembly.anchored)
    }

    pub fn welds(&mut self) -> &[Weld] {
        if self.weld_list.is_none() {
            let mut welds: Vec<&TrackedWeld> = self.welds.values().collect();
            welds.sort_unstable_by_key(|weld| weld.order);
            self.weld_list = Some(welds.into_iter().map(|weld| weld.weld.clone()).collect());
        }
        self.weld_list.as_deref().unwrap_or_default()
    }

    pub fn moving_welds(&mut self) -> Vec<Weld> {
        self.welds();
        let list = self.weld_list.as_deref().unwrap_or_default();
        list.iter()
            .filter(|weld| match self.welds.get(&weld.ptr_id()) {
                Some(tracked) => tracked.revision != weld.revision() || tracked.ends.is_some_and(|(_, part1)| self.anchored(part1)),
                None => true,
            })
            .cloned()
            .collect()
    }

    pub fn sync(&mut self, game: &Instance, groups: &CollisionGroups, changed: &[Instance]) -> Rebuilt {
        let rewatched = self.feed.watch(Some(game));
        let drained = self.feed.drain();
        let settings = settings_key(groups);
        let workspace = game.find_first_child_of_class("Workspace");
        let wanted = (Some(game.ptr_id()), workspace.as_ref().map(Instance::ptr_id), Some(settings));
        let moves = match drained {
            Drained::Moves(moves) if !rewatched && (self.game, self.workspace, self.settings) == wanted => moves,
            _ => {
                (self.game, self.workspace, self.settings) = wanted;
                return self.rescan(workspace.as_ref(), groups);
            }
        };
        let mut dirty = Dirty::default();
        if let Some(workspace) = &workspace
            && !moves.is_empty()
        {
            self.apply_moves(game, workspace, &moves, &mut dirty);
        }
        let generations = (crate::mesh::mesh_generation(), super::collider_generation());
        let mut recheck = generations.0 != self.generations.0;
        for instance in changed {
            let key = instance.ptr_id();
            if self.parts.contains_key(&key) {
                self.rehash(key, &mut dirty, Check::Loose);
            } else if self.welds.contains_key(&key) {
                self.refresh_weld(key, &mut dirty);
            } else {
                recheck |= crate::instance::nanite::is_nanite_group(instance);
                if let Some(parent) = instance.parent().filter(|parent| self.parts.contains_key(&parent.ptr_id())) {
                    self.rehash(parent.ptr_id(), &mut dirty, Check::Loose);
                } else if let Some(welds) = self.touching.get(&key).cloned() {
                    for weld in welds {
                        self.refresh_weld(weld, &mut dirty);
                    }
                }
            }
        }
        if recheck || generations.1 != self.generations.1 {
            self.generations = generations;
            let stamps = &self.stamps;
            let volatile: Vec<usize> = self.volatile.iter().copied().filter(|key| recheck || !stamps.get(key).and_then(|stamp| stamp.mesh.as_ref()).is_some_and(|mesh| mesh.inputs.ready)).collect();
            for key in volatile {
                self.rehash(key, &mut dirty, Check::Loose);
            }
        }
        if dirty.parts.is_empty() && dirty.assemblies.is_empty() {
            return Rebuilt::default();
        }
        self.regroup(dirty, groups)
    }

    fn rescan(&mut self, workspace: Option<&Instance>, groups: &CollisionGroups) -> Rebuilt {
        let mut parts: Vec<BasePart> = Vec::new();
        let mut welds: Vec<Weld> = Vec::new();
        let mut framed_welds: Vec<Weld> = Vec::new();
        if let Some(workspace) = workspace {
            let framed = framed_descendants(workspace);
            for descendant in workspace.cached_descendants().iter() {
                let inside = !framed.contains(&descendant.ptr_id());
                if let Some(part) = descendant.cast::<BasePart>() {
                    if inside {
                        parts.push(part);
                    }
                } else if let Some(weld) = descendant.cast::<Weld>() {
                    if inside {
                        welds.push(weld);
                    } else {
                        framed_welds.push(weld);
                    }
                }
            }
        }
        let previous: HashMap<usize, u64> = self
            .parts
            .iter()
            .map(|(key, tracked)| (*key, tracked.order))
            .chain(self.welds.iter().map(|(key, weld)| (*key, weld.order)))
            .chain(self.framed_welds.iter().map(|(key, (_, order))| (*key, *order)))
            .collect();
        let mut rebuilt = Rebuilt { dissolved: self.assemblies.drain().map(|(_, assembly)| assembly).collect(), formed: Vec::new() };
        let old_parts = std::mem::take(&mut self.parts);
        self.welds.clear();
        self.touching.clear();
        self.volatile.clear();
        self.weld_list = None;
        self.framed_welds.clear();
        self.framed_list = None;
        let live: HashSet<usize> = parts.iter().map(|part| part.ptr_id()).collect();
        self.stamps.retain(|key, _| live.contains(key));
        for part in parts {
            let key = part.ptr_id();
            let order = previous.get(&key).copied().unwrap_or_else(|| self.allocate_order());
            self.track(part, order, Check::Exact);
        }
        for weld in welds {
            let key = weld.ptr_id();
            let order = previous.get(&key).copied().unwrap_or_else(|| self.allocate_order());
            self.track_weld(weld, order);
        }
        for weld in framed_welds {
            let key = weld.ptr_id();
            let order = previous.get(&key).copied().unwrap_or_else(|| self.allocate_order());
            self.framed_welds.insert(key, (weld, order));
        }
        for (key, tracked) in old_parts {
            if !self.parts.contains_key(&key) {
                release_feeds(tracked.part.instance(), self.touching.contains_key(&key));
            }
        }
        let seeds: Vec<usize> = self.parts.keys().copied().collect();
        self.form_all(seeds, groups, &mut rebuilt);
        rebuilt
    }

    fn allocate_order(&mut self) -> u64 {
        self.next_order += 1;
        self.next_order
    }

    fn track(&mut self, part: BasePart, order: u64, check: Check) {
        let key = part.ptr_id();
        let (hash, volatile) = part_hash(&part, &mut self.stamps, check);
        if volatile {
            self.volatile.insert(key);
        } else {
            self.volatile.remove(&key);
        }
        let assembly = self.parts.get(&key).and_then(|tracked| tracked.assembly);
        self.parts.insert(key, Tracked { part, order, hash, assembly, volatile });
    }

    fn untrack(&mut self, key: usize, dirty: &mut Dirty) {
        self.stamps.remove(&key);
        self.volatile.remove(&key);
        if let Some(tracked) = self.parts.remove(&key) {
            dirty.assemblies.extend(tracked.assembly);
            release_feeds(tracked.part.instance(), self.touching.contains_key(&key));
        }
    }

    fn track_weld(&mut self, weld: Weld, order: u64) -> Option<(usize, usize)> {
        let key = weld.ptr_id();
        crate::instance::changes::watch(weld.instance(), crate::instance::changes::PHYSICS);
        watch_ends(&weld);
        let revision = weld.revision();
        let ends = weld_ends(&weld);
        self.link(key, ends);
        self.welds.insert(key, TrackedWeld { weld, order, ends, revision });
        self.weld_list = None;
        ends
    }

    fn link(&mut self, weld: usize, ends: Option<(usize, usize)>) {
        for part in ends_of(ends) {
            let list = self.touching.entry(part).or_default();
            if !list.contains(&weld) {
                list.push(weld);
            }
        }
    }

    fn unlink(&mut self, weld: usize, ends: Option<(usize, usize)>) {
        for part in ends_of(ends) {
            if let Some(list) = self.touching.get_mut(&part) {
                list.retain(|candidate| *candidate != weld);
                if list.is_empty() {
                    self.touching.remove(&part);
                }
            }
        }
    }

    fn rehash(&mut self, key: usize, dirty: &mut Dirty, check: Check) {
        let Some(tracked) = self.parts.get(&key) else {
            return;
        };
        let part = tracked.part.clone();
        let (hash, volatile) = part_hash(&part, &mut self.stamps, check);
        let Some(tracked) = self.parts.get_mut(&key) else {
            return;
        };
        if tracked.hash != hash {
            tracked.hash = hash;
            dirty.parts.push(key);
        }
        if tracked.volatile != volatile {
            tracked.volatile = volatile;
            if volatile {
                self.volatile.insert(key);
            } else {
                self.volatile.remove(&key);
            }
        }
    }

    fn refresh_weld(&mut self, key: usize, dirty: &mut Dirty) {
        let Some(weld) = self.welds.get_mut(&key) else {
            return;
        };
        weld.revision = weld.weld.revision();
        let ends = weld_ends(&weld.weld);
        let previous = weld.ends;
        dirty.parts.extend(ends_of(previous));
        dirty.parts.extend(ends_of(ends));
        if previous != ends {
            self.unlink(key, previous);
            self.link(key, ends);
            if let Some(weld) = self.welds.get_mut(&key) {
                watch_ends(&weld.weld);
                weld.ends = ends;
            }
        }
    }

    fn apply_moves(&mut self, game: &Instance, workspace: &Instance, moves: &[Moved], dirty: &mut Dirty) {
        let attached = workspace.parent().as_ref() == Some(game);
        let viewports = viewports_exist();
        for root in crate::instance::structure::roots(moves) {
            let inside = attached && (root == *workspace || root.is_descendant_of(workspace));
            let framed = inside && viewports && in_viewport(&root);
            let mut stack = vec![(root, framed)];
            while let Some((node, framed)) = stack.pop() {
                let key = node.ptr_id();
                let simulated = inside && !framed;
                if let Some(part) = node.cast::<BasePart>() {
                    self.mark_partners(key, dirty);
                    if simulated {
                        let order = self.parts.get(&key).map(|tracked| tracked.order).unwrap_or_else(|| self.allocate_order());
                        self.track(part, order, Check::Fresh);
                        dirty.parts.push(key);
                    } else if self.parts.contains_key(&key) {
                        self.untrack(key, dirty);
                    }
                } else if let Some(weld) = node.cast::<Weld>() {
                    if simulated {
                        if self.welds.contains_key(&key) {
                            self.refresh_weld(key, dirty);
                        } else {
                            let order = self.framed_welds.get(&key).map(|(_, order)| *order).unwrap_or_else(|| self.allocate_order());
                            let ends = self.track_weld(weld.clone(), order);
                            dirty.parts.extend(ends_of(ends));
                        }
                    } else if let Some(removed) = self.welds.remove(&key) {
                        dirty.parts.extend(ends_of(removed.ends));
                        self.unlink(key, removed.ends);
                        self.weld_list = None;
                    }
                    if inside && framed {
                        if !self.framed_welds.contains_key(&key) {
                            let order = self.allocate_order();
                            self.framed_welds.insert(key, (weld, order));
                            self.framed_list = None;
                        }
                    } else if self.framed_welds.remove(&key).is_some() {
                        self.framed_list = None;
                    }
                }
                let framed = framed || viewports && node.is_a(VIEWPORT_FRAME);
                stack.extend(node.children().into_iter().map(|child| (child, framed)));
            }
        }
        for parent in crate::instance::structure::parents(moves) {
            if self.parts.contains_key(&parent.ptr_id()) {
                self.rehash(parent.ptr_id(), dirty, Check::Fresh);
            }
        }
    }

    fn mark_partners(&self, key: usize, dirty: &mut Dirty) {
        for weld in self.touching.get(&key).into_iter().flatten() {
            if let Some((a, b)) = self.welds.get(weld).and_then(|weld| weld.ends) {
                dirty.parts.push(if a == key { b } else { a });
            }
        }
    }

    fn regroup(&mut self, dirty: Dirty, groups: &CollisionGroups) -> Rebuilt {
        let mut rebuilt = Rebuilt::default();
        let mut seeds: Vec<usize> = Vec::new();
        for id in dirty.assemblies {
            self.dissolve(id, &mut seeds, &mut rebuilt);
        }
        for key in dirty.parts {
            seeds.push(key);
            if let Some(id) = self.parts.get(&key).and_then(|tracked| tracked.assembly) {
                self.dissolve(id, &mut seeds, &mut rebuilt);
            }
        }
        self.form_all(seeds, groups, &mut rebuilt);
        rebuilt
    }

    fn dissolve(&mut self, id: u64, seeds: &mut Vec<usize>, rebuilt: &mut Rebuilt) {
        let Some(assembly) = self.assemblies.remove(&id) else {
            return;
        };
        for member in &assembly.members {
            let key = member.ptr_id();
            if let Some(tracked) = self.parts.get_mut(&key)
                && tracked.assembly == Some(id)
            {
                tracked.assembly = None;
                seeds.push(key);
            }
        }
        rebuilt.dissolved.push(assembly);
    }

    fn form_all(&mut self, mut seeds: Vec<usize>, groups: &CollisionGroups, rebuilt: &mut Rebuilt) {
        let mut cursor = 0;
        while cursor < seeds.len() {
            let start = seeds[cursor];
            cursor += 1;
            if self.parts.get(&start).is_none_or(|tracked| tracked.assembly.is_some()) {
                continue;
            }
            let mut component: Vec<usize> = Vec::new();
            let mut visited: HashSet<usize> = HashSet::default();
            visited.insert(start);
            let mut stack = vec![start];
            while let Some(key) = stack.pop() {
                component.push(key);
                for neighbor in self.neighbors(key) {
                    if !visited.insert(neighbor) {
                        continue;
                    }
                    if let Some(id) = self.parts.get(&neighbor).and_then(|tracked| tracked.assembly) {
                        self.dissolve(id, &mut seeds, rebuilt);
                    }
                    stack.push(neighbor);
                }
            }
            let id = self.form(component, groups);
            rebuilt.formed.push(id);
        }
    }

    fn neighbors(&self, key: usize) -> Vec<usize> {
        let Some(tracked) = self.parts.get(&key) else {
            return Vec::new();
        };
        let mut found = Vec::new();
        if let Some(parent) = tracked.part.parent()
            && self.parts.contains_key(&parent.ptr_id())
        {
            found.push(parent.ptr_id());
        }
        for child in tracked.part.children() {
            if self.parts.contains_key(&child.ptr_id()) {
                found.push(child.ptr_id());
            }
        }
        for weld in self.touching.get(&key).into_iter().flatten() {
            let Some(tracked) = self.welds.get(weld) else {
                continue;
            };
            let pair = tracked.weld.read(|state| if state.enabled { state.parts().map(|(a, b)| (a.ptr_id(), b.ptr_id())) } else { None });
            let other = match pair {
                Some((a, b)) if a == key => b,
                Some((a, b)) if b == key => a,
                _ => continue,
            };
            if self.parts.contains_key(&other) {
                found.push(other);
            }
        }
        found
    }

    fn form(&mut self, mut component: Vec<usize>, groups: &CollisionGroups) -> u64 {
        component.sort_unstable_by_key(|key| self.parts.get(key).map_or(u64::MAX, |tracked| tracked.order));
        let mut members: Vec<BasePart> = Vec::with_capacity(component.len());
        let mut sum = 0u64;
        let mut welds: Vec<usize> = Vec::new();
        for key in &component {
            let Some(tracked) = self.parts.get(key) else {
                continue;
            };
            let masks = tracked.part.read(|state| groups.masks(&state.collision_group));
            sum = sum.wrapping_add(mix((tracked.hash, masks, crate::overlap_box::part_key(tracked.part.instance()))));
            members.push(tracked.part.clone());
            for weld in self.touching.get(key).into_iter().flatten() {
                if self.welds.get(weld).is_some_and(|tracked| weld_ends(&tracked.weld).is_some_and(|(a, b)| a == *key || b == *key)) {
                    welds.push(*weld);
                }
            }
        }
        welds.sort_unstable();
        welds.dedup();
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        sum.hash(&mut hasher);
        members.len().hash(&mut hasher);
        let mut weld_sum = 0u64;
        for weld in welds {
            if let Some(tracked) = self.welds.get(&weld) {
                let mut weld_hasher = std::collections::hash_map::DefaultHasher::new();
                hash_weld(&tracked.weld, &mut weld_hasher);
                weld_sum = weld_sum.wrapping_add(weld_hasher.finish());
            }
        }
        weld_sum.hash(&mut hasher);
        let key = hasher.finish();
        let anchored = members.iter().any(BasePart::anchored);
        for member in &members {
            crate::instance::changes::watch(member.instance(), crate::instance::changes::BODIES);
        }
        self.next_id += 1;
        let id = self.next_id;
        for key in &component {
            if let Some(tracked) = self.parts.get_mut(key) {
                tracked.assembly = Some(id);
            }
        }
        self.assemblies.insert(id, Assembly { members, key, anchored });
        id
    }
}

#[cfg(test)]
mod tests;
