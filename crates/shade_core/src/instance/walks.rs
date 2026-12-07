use std::collections::{HashSet, VecDeque};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use parking_lot::Mutex;

use super::{Instance, WeakInstance};

const MAX_WALKS: usize = 128;
const MAX_MATCHES: usize = 32;
const MAX_PENDING: usize = 4096;
const MAX_PENDING_ITEMS: usize = 1 << 18;
const HISTORY: usize = 32;
const SMALL_RUN: usize = 8;

type Block = Arc<Vec<(Instance, u32)>>;

enum Delta {
    Removed(usize),
    Added { parent: usize, block: Block },
}

struct Batch {
    from: u64,
    removed: Vec<usize>,
    added: Vec<WeakInstance>,
}

struct Matched {
    name: &'static str,
    version: u64,
    items: Arc<Vec<Instance>>,
}

struct Walk {
    key: usize,
    root: WeakInstance,
    revision: u64,
    version: u64,
    items: Arc<Vec<Instance>>,
    depths: Vec<u32>,
    pending: Vec<Delta>,
    pending_items: usize,
    history: VecDeque<Batch>,
    matches: Vec<Matched>,
    used: bool,
}

static WALKS: Mutex<Vec<Walk>> = Mutex::new(Vec::new());
static LIVE: AtomicUsize = AtomicUsize::new(0);
static VERSIONS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn mark(instance: &Instance, walked: bool) {
    instance.0.walked.store(walked, Ordering::Release);
}

fn walked(instance: &Instance) -> bool {
    instance.0.walked.load(Ordering::Acquire)
}

fn unregister(walk: &Walk) {
    if let Some(root) = walk.root.upgrade() {
        mark(&root, false);
    }
    LIVE.fetch_sub(1, Ordering::AcqRel);
}

fn take_at(walks: &mut Vec<Walk>, index: usize) -> Walk {
    let walk = walks.remove(index);
    unregister(&walk);
    walk
}

fn full_walk(root: &Instance) -> (Vec<Instance>, Vec<u32>) {
    let mut items = Vec::new();
    let mut depths = Vec::new();
    let mut stack: Vec<(Instance, u32)> = root.children().into_iter().rev().map(|child| (child, 0)).collect();
    while let Some((next, depth)) = stack.pop() {
        stack.extend(next.children().into_iter().rev().map(|child| (child, depth + 1)));
        items.push(next);
        depths.push(depth);
    }
    (items, depths)
}

fn snapshot(moved: &Instance) -> Vec<(Instance, u32)> {
    let mut block = Vec::new();
    let mut stack = vec![(moved.clone(), 0u32)];
    while let Some((next, depth)) = stack.pop() {
        stack.extend(next.children().into_iter().rev().map(|child| (child, depth + 1)));
        block.push((next, depth));
    }
    block
}

pub(super) fn logging() -> bool {
    LIVE.load(Ordering::Acquire) > 0
}

pub(super) fn log(moved: &Instance, old: Option<&Instance>, new: Option<&Instance>) {
    let chain = |start: Option<&Instance>| -> Vec<usize> {
        let mut found = Vec::new();
        let mut node = start.cloned();
        while let Some(current) = node {
            if walked(&current) {
                found.push(current.ptr_id());
            }
            node = current.parent();
        }
        found
    };
    let removed = chain(old);
    let added = chain(new);
    if removed.is_empty() && added.is_empty() {
        return;
    }
    let appended = new.is_some_and(|parent| parent.0.data.read().children.back().is_some_and(|last| last == moved));
    let block: Option<Block> = (!added.is_empty() && appended).then(|| Arc::new(snapshot(moved)));
    let parent = new.map(Instance::ptr_id).unwrap_or(0);
    let mut released = Vec::new();
    let mut walks = WALKS.lock();
    let mut index = 0;
    while index < walks.len() {
        let walk = &mut walks[index];
        if removed.contains(&walk.key) {
            walk.pending.push(Delta::Removed(moved.ptr_id()));
        }
        if added.contains(&walk.key)
            && let Some(block) = &block
        {
            walk.pending_items += block.len();
            walk.pending.push(Delta::Added { parent, block: block.clone() });
        }
        let misplaced = block.is_none() && added.contains(&walk.key);
        if misplaced || walk.pending.len() > MAX_PENDING || walk.pending_items > MAX_PENDING_ITEMS {
            released.push(take_at(&mut walks, index));
            continue;
        }
        index += 1;
    }
    drop(walks);
    drop(released);
}

fn position(items: &[Instance], key: usize) -> Option<usize> {
    items.iter().position(|item| item.ptr_id() == key)
}

fn subtree_end(depths: &[u32], start: usize) -> usize {
    let depth = depths[start];
    let mut end = start + 1;
    while end < depths.len() && depths[end] > depth {
        end += 1;
    }
    end
}

fn remove_run(items: &mut Vec<Instance>, depths: &mut Vec<u32>, run: &HashSet<usize>, removed: &mut Vec<usize>) -> bool {
    let mut keep = Vec::with_capacity(items.len());
    let mut found = 0;
    let mut skip: Option<u32> = None;
    for (item, depth) in items.iter().zip(depths.iter()) {
        if skip.is_some_and(|skip| *depth <= skip) {
            skip = None;
        }
        let key = item.ptr_id();
        let hit = run.contains(&key);
        if hit {
            found += 1;
        }
        if skip.is_some() {
            removed.push(key);
            keep.push(false);
        } else if hit {
            skip = Some(*depth);
            removed.push(key);
            keep.push(false);
        } else {
            keep.push(true);
        }
    }
    if found != run.len() {
        return false;
    }
    let mut flags = keep.iter();
    items.retain(|_| flags.next().copied().unwrap_or(true));
    let mut flags = keep.iter();
    depths.retain(|_| flags.next().copied().unwrap_or(true));
    true
}

fn apply(walk: &mut Walk, revision: u64) -> bool {
    if walk.revision == revision && walk.pending.is_empty() {
        return true;
    }
    if walk.revision + walk.pending.len() as u64 != revision {
        return false;
    }
    let pending = std::mem::take(&mut walk.pending);
    walk.pending_items = 0;
    let items = Arc::make_mut(&mut walk.items);
    let depths = &mut walk.depths;
    let mut removed: Vec<usize> = Vec::new();
    let mut added: Vec<WeakInstance> = Vec::new();
    let mut index = 0;
    while index < pending.len() {
        match &pending[index] {
            Delta::Removed(_) => {
                let mut run: Vec<usize> = Vec::new();
                while let Some(Delta::Removed(key)) = pending.get(index) {
                    run.push(*key);
                    index += 1;
                }
                if run.len() <= SMALL_RUN {
                    for key in run {
                        let Some(start) = position(items, key) else {
                            return false;
                        };
                        let end = subtree_end(depths, start);
                        removed.extend(items.drain(start..end).map(|item| item.ptr_id()));
                        depths.drain(start..end);
                    }
                } else if !remove_run(items, depths, &run.into_iter().collect::<HashSet<usize>>(), &mut removed) {
                    return false;
                }
            }
            Delta::Added { parent, .. } => {
                let parent = *parent;
                let (at, base) = if parent == walk.key {
                    (items.len(), 0)
                } else {
                    let Some(start) = position(items, parent) else {
                        return false;
                    };
                    (subtree_end(depths, start), depths[start] + 1)
                };
                let mut block_items: Vec<Instance> = Vec::new();
                let mut block_depths: Vec<u32> = Vec::new();
                while let Some(Delta::Added { parent: next, block }) = pending.get(index)
                    && *next == parent
                {
                    block_items.extend(block.iter().map(|(instance, _)| instance.clone()));
                    block_depths.extend(block.iter().map(|(_, depth)| base + depth));
                    added.extend(block.iter().map(|(instance, _)| instance.downgrade()));
                    index += 1;
                }
                items.splice(at..at, block_items);
                depths.splice(at..at, block_depths);
            }
        }
    }
    walk.revision = revision;
    let from = walk.version;
    walk.version = VERSIONS.fetch_add(1, Ordering::Relaxed) + 1;
    walk.history.push_back(Batch { from, removed, added });
    while walk.history.len() > HISTORY {
        walk.history.pop_front();
    }
    true
}

pub(super) fn descendants(root: &Instance) -> Arc<Vec<Instance>> {
    let key = root.ptr_id();
    let revision = root.subtree_revision();
    let mut released = Vec::new();
    {
        let mut walks = WALKS.lock();
        if let Some(index) = walks.iter().position(|walk| walk.key == key) {
            if apply(&mut walks[index], revision) {
                let walk = &mut walks[index];
                walk.used = true;
                return walk.items.clone();
            }
            released.push(take_at(&mut walks, index));
        }
    }
    drop(released);
    let (items, depths) = full_walk(root);
    let items = Arc::new(items);
    let mut released = Vec::new();
    {
        let mut walks = WALKS.lock();
        let mut index = 0;
        while index < walks.len() {
            if walks[index].root.is_alive() {
                index += 1;
            } else {
                released.push(take_at(&mut walks, index));
            }
        }
        if root.subtree_revision() == revision && !walks.iter().any(|walk| walk.key == key) {
            if walks.len() >= MAX_WALKS {
                let index = walks.iter().position(|walk| !walk.used).unwrap_or(0);
                released.push(take_at(&mut walks, index));
            }
            mark(root, true);
            LIVE.fetch_add(1, Ordering::AcqRel);
            let version = VERSIONS.fetch_add(1, Ordering::Relaxed) + 1;
            walks.push(Walk {
                key,
                root: root.downgrade(),
                revision,
                version,
                items: items.clone(),
                depths,
                pending: Vec::new(),
                pending_items: 0,
                history: VecDeque::new(),
                matches: Vec::new(),
                used: true,
            });
        }
    }
    drop(released);
    items
}

enum Plan {
    Ready(Arc<Vec<Instance>>),
    Trim { base: Arc<Vec<Instance>>, removed: HashSet<usize>, added: Vec<WeakInstance>, version: u64 },
    Filter { version: u64 },
}

pub(super) fn matching(root: &Instance, name: &'static str, filter: fn(&Instance) -> bool) -> Arc<Vec<Instance>> {
    let items = descendants(root);
    let key = root.ptr_id();
    let plan = {
        let walks = WALKS.lock();
        match walks.iter().find(|walk| walk.key == key && Arc::ptr_eq(&walk.items, &items)) {
            None => None,
            Some(walk) => {
                let matched = walk.matches.iter().find(|matched| matched.name == name);
                let start = matched.and_then(|matched| walk.history.iter().position(|batch| batch.from == matched.version));
                Some(match (matched, start) {
                    (Some(matched), _) if matched.version == walk.version => Plan::Ready(matched.items.clone()),
                    (Some(matched), Some(start)) => {
                        let mut removed = HashSet::new();
                        let mut added = Vec::new();
                        for batch in walk.history.iter().skip(start) {
                            removed.extend(batch.removed.iter().copied());
                            added.extend(batch.added.iter().cloned());
                        }
                        Plan::Trim { base: matched.items.clone(), removed, added, version: walk.version }
                    }
                    _ => Plan::Filter { version: walk.version },
                })
            }
        }
    };
    let (result, version) = match plan {
        None => return Arc::new(items.iter().filter(|instance| filter(instance)).cloned().collect()),
        Some(Plan::Ready(result)) => return result,
        Some(Plan::Trim { base, removed, added, version }) => {
            if added.iter().filter_map(WeakInstance::upgrade).any(|instance| filter(&instance)) {
                (Arc::new(items.iter().filter(|instance| filter(instance)).cloned().collect::<Vec<_>>()), version)
            } else if base.iter().any(|instance| removed.contains(&instance.ptr_id())) {
                (Arc::new(base.iter().filter(|instance| !removed.contains(&instance.ptr_id())).cloned().collect::<Vec<_>>()), version)
            } else {
                (base, version)
            }
        }
        Some(Plan::Filter { version }) => (Arc::new(items.iter().filter(|instance| filter(instance)).cloned().collect::<Vec<_>>()), version),
    };
    let mut walks = WALKS.lock();
    if let Some(walk) = walks.iter_mut().find(|walk| walk.key == key && walk.version == version) {
        match walk.matches.iter_mut().find(|matched| matched.name == name) {
            Some(matched) => {
                matched.version = version;
                matched.items = result.clone();
            }
            None => {
                if walk.matches.len() >= MAX_MATCHES {
                    walk.matches.remove(0);
                }
                walk.matches.push(Matched { name, version, items: result.clone() });
            }
        }
    }
    result
}

pub fn maintain() {
    let released = {
        let mut walks = WALKS.lock();
        let mut released = Vec::new();
        let mut index = 0;
        while index < walks.len() {
            let walk = &mut walks[index];
            if walk.used && walk.root.is_alive() {
                walk.used = false;
                index += 1;
            } else {
                released.push(take_at(&mut walks, index));
            }
        }
        released
    };
    drop(released);
}

pub fn count() -> usize {
    WALKS.lock().len()
}

#[cfg(test)]
mod tests;
