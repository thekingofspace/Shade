use super::*;
use crate::instance::{ClassHandle, Folder, Part};

struct Lcg(u64);

impl Lcg {
    fn next(&mut self, bound: usize) -> usize {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((self.0 >> 33) as usize) % bound.max(1)
    }
}

fn ids(items: &[Instance]) -> Vec<usize> {
    items.iter().map(Instance::ptr_id).collect()
}

fn is_part(instance: &Instance) -> bool {
    instance.is_a("BasePart")
}

fn is_folder(instance: &Instance) -> bool {
    instance.class_name() == "Folder"
}

#[test]
fn incremental_walks_and_matches_equal_fresh_walks_after_random_edits() {
    for seed in [3, 5, 8, 13] {
        random_walk_edits(seed);
    }
}

fn random_walk_edits(seed: u64) {
    let root = Folder::new().instance().clone();
    let side = Folder::new().instance().clone();
    let mut pool: Vec<Instance> = vec![root.clone(), side.clone()];
    let mut random = Lcg(seed);
    let mut held = Vec::new();
    for step in 0..1500 {
        match random.next(8) {
            0 | 1 | 2 => {
                let instance = if random.next(3) == 0 { Folder::new().instance().clone() } else { Part::new().instance().clone() };
                let _ = instance.set_parent(Some(&pool[random.next(pool.len())]));
                pool.push(instance);
            }
            3 => {
                let instance = pool[2.min(pool.len() - 1) + random.next(pool.len().saturating_sub(2))].clone();
                let _ = instance.set_parent(Some(&pool[random.next(pool.len())]));
            }
            4 if pool.len() > 2 => {
                let index = 2 + random.next(pool.len() - 2);
                let _ = pool[index].set_parent(None);
            }
            5 if pool.len() > 2 => {
                let index = 2 + random.next(pool.len() - 2);
                let _ = pool[index].destroy();
                pool.swap_remove(index);
            }
            6 if pool.len() > 2 => {
                let index = 2 + random.next(pool.len() - 2);
                let copy = pool[index].deep_clone();
                let _ = copy.set_parent(Some(&pool[random.next(pool.len())]));
                pool.push(copy);
            }
            _ => {
                let index = random.next(pool.len());
                held.push(pool[index].cached_descendants());
                if held.len() > 4 {
                    held.remove(0);
                }
            }
        }
        if step % 3 == 0 {
            for candidate in [&root, &side, &pool[random.next(pool.len())]] {
                assert_eq!(ids(&candidate.cached_descendants()), ids(&candidate.descendants()), "seed {seed} step {step}");
                let parts: Vec<Instance> = candidate.descendants().into_iter().filter(is_part).collect();
                assert_eq!(ids(&candidate.cached_matching("test-parts", is_part)), ids(&parts), "step {step}");
                if step % 2 == 0 {
                    let folders: Vec<Instance> = candidate.descendants().into_iter().filter(is_folder).collect();
                    assert_eq!(ids(&candidate.cached_matching("test-folders", is_folder)), ids(&folders), "step {step}");
                }
            }
        }
    }
}

#[test]
fn unchanged_roots_return_the_same_list_and_changes_are_applied_in_place() {
    let root = Folder::new();
    let inner = Folder::new();
    inner.instance().set_parent(Some(root.instance())).expect("parent");
    let parts: Vec<Part> = (0..50).map(|_| Part::new()).collect();
    for part in &parts {
        part.instance().set_parent(Some(inner.instance())).expect("parent");
    }
    let first = root.instance().cached_descendants();
    assert_eq!(first.len(), 51);
    assert!(Arc::ptr_eq(&first, &root.instance().cached_descendants()));
    let walked_before = walked(root.instance());
    assert!(walked_before);
    drop(first);
    let extra = Part::new();
    extra.instance().set_parent(Some(inner.instance())).expect("parent");
    parts[10].instance().set_parent(None).expect("unparent");
    let after = root.instance().cached_descendants();
    assert_eq!(ids(&after), ids(&root.instance().descendants()));
    let matched = root.instance().cached_matching("unchanged-parts", is_part);
    assert_eq!(matched.len(), 50);
    let unrelated = Folder::new();
    unrelated.instance().set_parent(Some(parts[0].instance())).expect("parent");
    assert_eq!(ids(&root.instance().cached_matching("unchanged-parts", is_part)), ids(&matched), "a folder does not change the part list");
}

#[test]
fn destroying_a_large_model_applies_one_batched_removal() {
    let root = Folder::new();
    let keep = Part::new();
    keep.instance().set_parent(Some(root.instance())).expect("parent");
    let model = Folder::new();
    let nested = Folder::new();
    nested.instance().set_parent(Some(model.instance())).expect("parent");
    for index in 0..40 {
        let part = Part::new();
        let parent = if index % 2 == 0 { model.instance() } else { nested.instance() };
        part.instance().set_parent(Some(parent)).expect("parent");
    }
    model.instance().set_parent(Some(root.instance())).expect("parent");
    let after = Part::new();
    after.instance().set_parent(Some(root.instance())).expect("parent");
    assert_eq!(root.instance().cached_descendants().len(), 44);
    assert_eq!(root.instance().cached_matching("batched-parts", is_part).len(), 42);
    model.instance().destroy().expect("destroy");
    assert_eq!(ids(&root.instance().cached_descendants()), vec![keep.ptr_id(), after.ptr_id()]);
    assert_eq!(ids(&root.instance().cached_matching("batched-parts", is_part)), vec![keep.ptr_id(), after.ptr_id()]);
}

#[test]
fn a_root_with_too_many_pending_changes_falls_back_to_a_fresh_walk() {
    let root = Folder::new();
    let left = Folder::new();
    let right = Folder::new();
    left.instance().set_parent(Some(root.instance())).expect("parent");
    right.instance().set_parent(Some(root.instance())).expect("parent");
    root.instance().cached_descendants();
    let part = Part::new();
    for _ in 0..MAX_PENDING / 4 + 2 {
        part.instance().set_parent(Some(left.instance())).expect("parent");
        part.instance().set_parent(Some(right.instance())).expect("parent");
    }
    assert!(!walked(root.instance()));
    assert_eq!(ids(&root.instance().cached_descendants()), vec![left.ptr_id(), right.ptr_id(), part.ptr_id()]);
}
