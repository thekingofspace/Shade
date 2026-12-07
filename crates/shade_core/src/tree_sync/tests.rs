use super::*;
use crate::datatypes::Color3;
use crate::instance::game;
use crate::project::{decode_scene, encode_scene, snapshot_scene};

fn named(class: &str, name: &str, parent: &Instance) -> Instance {
    let instance = Instance::new(class).unwrap();
    instance.set_name(name).unwrap();
    instance.set_parent(Some(parent)).unwrap();
    instance
}

fn workspace(game: &Instance) -> Instance {
    game::get_service(game, "Workspace").unwrap()
}

fn names(parent: &Instance) -> Vec<String> {
    parent.children().iter().filter(|child| child.archivable()).map(Instance::name).collect()
}

fn find<'a>(tree: &'a mut SerializedInstance, name: &str) -> &'a mut SerializedInstance {
    let mut stack = vec![tree];
    while let Some(node) = stack.pop() {
        if node.name == name {
            return node;
        }
        stack.extend(node.children.iter_mut());
    }
    panic!("{name} is not in the tree")
}

fn take(tree: &mut SerializedInstance, name: &str) -> SerializedInstance {
    let mut stack = vec![tree];
    while let Some(node) = stack.pop() {
        if let Some(index) = node.children.iter().position(|child| child.name == name) {
            return node.children.remove(index);
        }
        stack.extend(node.children.iter_mut());
    }
    panic!("{name} is not in the tree")
}

fn scene() -> (Instance, Instance, Instance, Instance, Instance) {
    let game = game::new_scene_game(None);
    let space = workspace(&game);
    let first = named("Part", "First", &space);
    let second = named("Part", "Second", &space);
    let folder = named("Folder", "Folder", &space);
    let inner = named("Part", "Inner", &folder);
    (game, first, second, folder, inner)
}

#[test]
fn merging_a_changed_file_keeps_instances_with_matching_uuids() {
    let (game, first, second, folder, inner) = scene();
    let base = snapshot_scene(&game).unwrap();
    let mut theirs = base.clone();
    find(&mut theirs, "First").properties.insert(String::from("Color"), SerializedValue::Color3([1.0, 0.0, 0.0]));
    find(&mut theirs, "Folder").name = String::from("Renamed");
    take(&mut theirs, "Second");
    let moved = take(&mut theirs, "Inner");
    let space = find(&mut theirs, "Workspace");
    space.children.insert(0, moved);
    let mut added = serialize_node(&Instance::new("Part").unwrap());
    added.name = String::from("Added");
    added.uuid = Uuid::new_v4();
    find(&mut theirs, "Renamed").children.push(added.clone());

    let merged = merge(&game, &base, &theirs, TreeKind::Scene);
    assert!(merged.conflicts.is_empty(), "{:?}", merged.conflicts);
    let space = workspace(&game);
    let wanted: Vec<String> = find(&mut theirs.clone(), "Workspace").children.iter().map(|child| child.name.clone()).collect();
    assert_eq!(names(&space), wanted);
    assert_eq!(wanted[0], "Inner");
    assert_eq!(inner.parent().as_ref(), Some(&space), "the moved part is the same instance");
    assert_eq!(first.get_property("Color").unwrap(), Variant::Color3(Color3::new(1.0, 0.0, 0.0)));
    assert_eq!(folder.name(), "Renamed");
    assert!(second.parent().is_none(), "the removed part is detached");
    let created = folder.children();
    assert_eq!(created.len(), 1);
    assert_eq!(created[0].uuid(), added.uuid, "new instances keep the file's uuid");
    assert_eq!(snapshot_scene(&game).unwrap(), theirs, "the tree now matches the file");
}

#[test]
fn merging_keeps_unsaved_studio_edits_and_reports_conflicts() {
    let (game, first, second, _, _) = scene();
    let base = snapshot_scene(&game).unwrap();
    first.set_name("EditedInStudio").unwrap();
    second.set_property("Transparency", Variant::Number(0.25)).unwrap();
    let mut theirs = base.clone();
    find(&mut theirs, "Second").properties.insert(String::from("Transparency"), SerializedValue::Number(0.75));
    find(&mut theirs, "Second").properties.insert(String::from("CanCollide"), SerializedValue::Bool(false));

    let merged = merge(&game, &base, &theirs, TreeKind::Scene);
    assert_eq!(first.name(), "EditedInStudio", "a change the file did not touch survives");
    assert_eq!(second.get_property("CanCollide").unwrap(), Variant::Bool(false));
    assert_eq!(second.get_property("Transparency").unwrap(), Variant::Number(0.75), "the file wins a conflict");
    assert_eq!(merged.conflicts.len(), 1, "{:?}", merged.conflicts);
    assert!(merged.conflicts[0].contains("Transparency"));
}

#[test]
fn merging_an_unchanged_file_changes_nothing() {
    let (game, ..) = scene();
    let base = snapshot_scene(&game).unwrap();
    let merged = merge(&game, &base, &base.clone(), TreeKind::Scene);
    assert!(merged.is_empty());
}

#[test]
fn merging_reorders_children_to_the_file_order() {
    let (game, ..) = scene();
    let base = snapshot_scene(&game).unwrap();
    let mut theirs = base.clone();
    find(&mut theirs, "Workspace").children.reverse();
    let unsaved = named("Part", "Unsaved", &workspace(&game));
    let merged = merge(&game, &base, &theirs, TreeKind::Scene);
    let space = workspace(&game);
    let order: Vec<String> = space.children().iter().map(Instance::name).collect();
    let expected: Vec<String> = find(&mut theirs, "Workspace").children.iter().map(|child| child.name.clone()).collect();
    let listed: Vec<String> = order.iter().filter(|name| name.as_str() != "Unsaved").cloned().collect();
    assert_eq!(listed, expected);
    let after_folder = order.iter().position(|name| name == "Folder").map(|index| order[index + 1].as_str());
    assert_eq!(after_folder, Some("Unsaved"), "a child the file never had stays after the sibling it followed");
    assert!(unsaved.parent().is_some());
    assert!(merged.changes.iter().any(|change| matches!(change, TreeChange::Order { .. })));
}

#[test]
fn model_trees_merge_after_aligning_fresh_uuids() {
    let model = Instance::new("Model").unwrap();
    model.set_name("Crate").unwrap();
    let lid = named("Part", "Lid", &model);
    let on_disk = crate::project::encode_model(&model).unwrap();
    let loaded = crate::project::load_model_bytes(&on_disk).unwrap();
    let mut base = crate::project::parse_model_file(&on_disk).unwrap();
    let mut theirs = base.clone();
    find(&mut theirs, "Lid").properties.insert(String::from("Transparency"), SerializedValue::Number(0.5));
    let map = align_uuids(&base, &loaded);
    assert_eq!(map.len(), 2);
    remap_uuids(&mut base, &map);
    remap_uuids(&mut theirs, &map);
    let loaded_lid = loaded.children()[0].clone();
    let merged = merge(&loaded, &base, &theirs, TreeKind::Model);
    assert!(merged.conflicts.is_empty(), "{:?}", merged.conflicts);
    assert_eq!(loaded_lid.get_property("Transparency").unwrap(), Variant::Number(0.5));
    assert_eq!(loaded.children(), vec![loaded_lid]);
    drop(lid);
}

#[test]
fn reorder_children_keeps_unlisted_children_after_their_sibling() {
    let parent = Instance::new("Folder").unwrap();
    let [a, b, c, d] = ["A", "B", "C", "D"].map(|name| named("Folder", name, &parent));
    assert!(parent.reorder_children(&[c.clone(), a.clone()]));
    assert_eq!(names(&parent), ["C", "D", "A", "B"]);
    assert!(!parent.reorder_children(&[c.clone(), a.clone()]));
    b.set_parent_at(Some(&parent), 0).unwrap();
    assert_eq!(names(&parent), ["B", "C", "D", "A"]);
    d.set_parent(None).unwrap();
    d.set_parent_at(Some(&parent), 2).unwrap();
    assert_eq!(names(&parent), ["B", "C", "D", "A"]);
    assert_eq!(d.child_index(), Some(2));
}

#[test]
fn child_order_survives_save_and_load_round_trips() {
    let game = game::new_scene_game(None);
    let space = workspace(&game);
    let expected: Vec<String> = (0..40).map(|index| format!("Item{:02}", (index * 17) % 40)).collect();
    for name in &expected {
        named(if name.ends_with('3') { "Folder" } else { "Part" }, name, &space);
    }
    let services: Vec<String> = names(&game);
    let bytes = encode_scene(&game).unwrap();
    for _ in 0..3 {
        let loaded = decode_scene(&bytes, None).unwrap();
        let loaded_space = workspace(&loaded);
        let order: Vec<String> = names(&loaded_space).into_iter().filter(|name| name.starts_with("Item")).collect();
        assert_eq!(order, expected);
        assert_eq!(names(&loaded), services, "services keep their saved order");
        assert_eq!(loaded.uuid(), game.uuid(), "the root keeps its saved uuid");
        assert_eq!(encode_scene(&loaded).unwrap(), bytes, "saving a loaded scene writes the same bytes");
    }
}
