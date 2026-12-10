use super::*;
use crate::datatypes::Vector3;
use crate::instance::{ClassHandle, DataModel, Folder, Part};

struct Lcg(u64);

impl Lcg {
    fn next(&mut self, bound: usize) -> usize {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((self.0 >> 33) as usize) % bound.max(1)
    }
}

fn grouping(index: &AssemblyIndex) -> Vec<(Vec<usize>, bool)> {
    let mut groups: Vec<(Vec<usize>, bool)> = index
        .assemblies()
        .map(|assembly| {
            let mut members: Vec<usize> = assembly.members.iter().map(|part| part.ptr_id()).collect();
            members.sort_unstable();
            (members, assembly.anchored)
        })
        .collect();
    groups.sort();
    groups
}

fn brute(game: &Instance) -> Vec<(Vec<usize>, bool)> {
    let (parts, welds) = crate::physics::workspace_parts(game);
    let mut groups: Vec<(Vec<usize>, bool)> = crate::physics::assemblies(&parts, &welds)
        .into_iter()
        .map(|group| {
            let mut members: Vec<usize> = group.iter().map(|index| parts[*index].ptr_id()).collect();
            members.sort_unstable();
            (members, group.iter().any(|index| parts[*index].anchored()))
        })
        .collect();
    groups.sort();
    groups
}

fn keys(index: &AssemblyIndex) -> Vec<(Vec<usize>, u64)> {
    let mut keys: Vec<(Vec<usize>, u64)> = index
        .assemblies()
        .map(|assembly| {
            let mut members: Vec<usize> = assembly.members.iter().map(|part| part.ptr_id()).collect();
            members.sort_unstable();
            (members, assembly.key)
        })
        .collect();
    keys.sort();
    keys
}

fn sync(index: &mut AssemblyIndex, game: &Instance) -> Rebuilt {
    sync_with(index, game, &mut Vec::new())
}

fn sync_with(index: &mut AssemblyIndex, game: &Instance, changed: &mut Vec<Instance>) -> Rebuilt {
    let changed = std::mem::take(changed);
    index.sync(game, &crate::instance::collision::groups_of(game), &changed)
}

#[test]
fn incremental_assemblies_match_a_full_rebuild_after_random_edits() {
    let _style = crate::overlap_box::STYLE_GUARD.write();
    for seed in [11, 23, 57, 91] {
        random_edits(seed);
    }
}

fn random_edits(seed: u64) {
    let game = DataModel::new(None);
    let game = game.instance().clone();
    let workspace = game.find_first_child_of_class("Workspace").expect("workspace");
    let mut index = AssemblyIndex::default();
    sync(&mut index, &game);
    let mut touched: Vec<Instance> = Vec::new();
    let mut parts: Vec<Part> = Vec::new();
    let mut folders: Vec<Instance> = vec![workspace.clone()];
    let mut welds: Vec<Weld> = Vec::new();
    let mut random = Lcg(seed);
    for step in 0..700 {
        match random.next(10) {
            0 | 1 => {
                let part = Part::new();
                part.set_anchored(random.next(5) == 0);
                let parent = if random.next(3) == 0 && !parts.is_empty() { parts[random.next(parts.len())].instance().clone() } else { folders[random.next(folders.len())].clone() };
                let _ = part.instance().set_parent(Some(&parent));
                parts.push(part);
            }
            2 => {
                let folder = Folder::new().instance().clone();
                let _ = folder.set_parent(Some(&folders[random.next(folders.len())]));
                folders.push(folder);
            }
            3 if parts.len() > 1 => {
                let weld = Weld::new();
                let a = &parts[random.next(parts.len())];
                let b = &parts[random.next(parts.len())];
                weld.attach(a, b);
                let holder = if random.next(2) == 0 { a.instance().clone() } else { folders[random.next(folders.len())].clone() };
                let _ = weld.instance().set_parent(Some(&holder));
                welds.push(weld);
            }
            4 if !welds.is_empty() => {
                let weld = &welds[random.next(welds.len())];
                let _ = weld.update_state(|state: &mut crate::instance::parts::WeldState| state.enabled = !state.enabled);
                touched.push(weld.instance().clone());
            }
            5 if !parts.is_empty() => {
                let part = parts[random.next(parts.len())].clone();
                let target = if random.next(2) == 0 { folders[random.next(folders.len())].clone() } else { parts[random.next(parts.len())].instance().clone() };
                let _ = part.instance().set_parent(Some(&target));
            }
            6 if folders.len() > 1 => {
                let index = 1 + random.next(folders.len() - 1);
                let folder = folders[index].clone();
                match random.next(3) {
                    0 => {
                        let _ = folder.set_parent(None);
                    }
                    1 => {
                        touched.extend(folder.descendants());
                        let _ = folder.destroy();
                        folders.swap_remove(index);
                    }
                    _ => {
                        let _ = folder.set_parent(Some(&folders[random.next(folders.len())]));
                    }
                }
            }
            7 if !parts.is_empty() => {
                let part = parts[random.next(parts.len())].clone();
                if random.next(2) == 0 {
                    touched.push(part.instance().clone());
                    let _ = part.instance().destroy();
                } else {
                    part.set_anchored(!part.anchored());
                    touched.push(part.instance().clone());
                }
            }
            9 if !parts.is_empty() => {
                let part = parts[random.next(parts.len())].clone();
                if random.next(3) == 0 {
                    part.set_size(Vector3::new(1.0 + random.next(4) as f32, 2.0, 2.0));
                } else {
                    part.set_position(Vector3::new(random.next(50) as f32, random.next(50) as f32, 0.0));
                }
                touched.push(part.instance().clone());
            }
            _ if !folders.is_empty() => {
                let folder = folders[random.next(folders.len())].clone();
                let copy = folder.deep_clone();
                let _ = copy.set_parent(Some(&workspace));
                folders.push(copy);
            }
            _ => {}
        }
        if step % 5 == 0 || step % 13 == 0 {
            sync_with(&mut index, &game, &mut touched);
            assert_eq!(grouping(&index), brute(&game), "seed {seed} step {step}");
        }
    }
    sync_with(&mut index, &game, &mut touched);
    assert_eq!(grouping(&index), brute(&game));
    let incremental = keys(&index);
    let mut fresh = AssemblyIndex::default();
    sync(&mut fresh, &game);
    assert_eq!(keys(&fresh), incremental, "keys do not depend on the order edits arrived in");
}

#[test]
fn welds_across_moved_subtrees_join_and_split_assemblies() {
    let _style = crate::overlap_box::STYLE_GUARD.write();
    let game = DataModel::new(None);
    let game = game.instance().clone();
    let workspace = game.find_first_child_of_class("Workspace").expect("workspace");
    let mut index = AssemblyIndex::default();
    let left = Folder::new();
    let right = Folder::new();
    let a = Part::new();
    let b = Part::new();
    a.instance().set_parent(Some(left.instance())).expect("parent");
    b.instance().set_parent(Some(right.instance())).expect("parent");
    let weld = Weld::new();
    weld.attach(&a, &b);
    weld.instance().set_parent(Some(left.instance())).expect("parent");
    left.instance().set_parent(Some(&workspace)).expect("parent");
    sync(&mut index, &game);
    assert_eq!(index.assemblies().count(), 1);
    right.instance().set_parent(Some(&workspace)).expect("parent");
    sync(&mut index, &game);
    assert_eq!(grouping(&index), brute(&game));
    assert_eq!(index.assemblies().count(), 1);
    assert_eq!(index.assemblies().next().map(|assembly| assembly.members.len()), Some(2));
    left.instance().set_parent(None).expect("unparent");
    let rebuilt = sync(&mut index, &game);
    assert_eq!(rebuilt.dissolved.len(), 1);
    assert_eq!(grouping(&index), brute(&game));
    assert_eq!(index.assemblies().next().map(|assembly| assembly.members.len()), Some(1));
    left.instance().set_parent(Some(right.instance())).expect("parent");
    sync(&mut index, &game);
    assert_eq!(grouping(&index), brute(&game));
    assert_eq!(index.assemblies().count(), 1);
}

#[test]
fn unchanged_assemblies_keep_their_keys_and_are_not_touched() {
    let _style = crate::overlap_box::STYLE_GUARD.write();
    let game = DataModel::new(None);
    let game = game.instance().clone();
    let workspace = game.find_first_child_of_class("Workspace").expect("workspace");
    let mut index = AssemblyIndex::default();
    let still = Part::new();
    still.instance().set_parent(Some(&workspace)).expect("parent");
    sync(&mut index, &game);
    let before = keys(&index);
    let model = Folder::new();
    let inner = Part::new();
    inner.instance().set_parent(Some(model.instance())).expect("parent");
    model.instance().set_parent(Some(&workspace)).expect("parent");
    let rebuilt = sync(&mut index, &game);
    assert!(rebuilt.dissolved.is_empty());
    assert_eq!(rebuilt.formed.len(), 1);
    let folder = Folder::new();
    folder.instance().set_parent(Some(&workspace)).expect("parent");
    let rebuilt = sync(&mut index, &game);
    assert!(rebuilt.dissolved.is_empty() && rebuilt.formed.is_empty());
    model.instance().set_parent(Some(folder.instance())).expect("parent");
    let rebuilt = sync(&mut index, &game);
    assert_eq!(rebuilt.dissolved.len(), 1);
    assert_eq!(rebuilt.formed.len(), 1);
    let moved = index.assembly(rebuilt.formed[0]).map(|assembly| assembly.key);
    assert_eq!(Some(rebuilt.dissolved[0].key), moved, "a model moved inside the Workspace keeps its body");
    assert!(keys(&index).contains(&before[0]));
}
