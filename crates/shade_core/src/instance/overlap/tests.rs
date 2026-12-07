use super::*;
use crate::datatypes::Vector3;
use crate::instance::{ClassHandle, Model, Part};
use crate::instance::SerializedValue;
use crate::project::{deserialize_instance, serialize_instance};

fn new_box() -> Instance {
    Instance::new(OVERLAP_BOX_NAME).expect("OverlapBox is creatable")
}

fn base_count(overlap: &Instance) -> usize {
    layers(overlap).iter().filter(|layer| is_base_layer(layer)).count()
}

#[test]
fn new_boxes_start_with_a_base_and_a_cut_out() {
    let _guard = crate::overlap_box::STYLE_GUARD.read();
    let overlap = new_box();
    let layers = layers(&overlap);
    assert_eq!(layers.len(), 2);
    assert_eq!(layers[0].name(), BASE_LAYER_NAME);
    assert!(is_base_layer(&layers[0]));
    assert_eq!(layers[1].name(), STARTER_LAYER_NAME);
    assert!(!is_base_layer(&layers[1]));
    assert_eq!(layers[0].get_property("IsBase").unwrap(), Variant::Bool(true));
    assert!(layers[0].set_property("IsBase", Variant::Bool(false)).is_err());
    let plain = Instance::new(LAYER_INSTANCE_NAME).unwrap();
    assert!(plain.children().is_empty());
    assert!(!is_base_layer(&plain));
}

#[test]
fn the_base_layer_is_locked() {
    let _guard = crate::overlap_box::STYLE_GUARD.read();
    let overlap = new_box();
    let base = base_layer(&overlap).unwrap();
    let folder = Instance::new("Folder").unwrap();
    assert!(base.set_parent(None).is_err());
    assert!(base.set_parent(Some(&folder)).is_err());
    assert!(base.set_property("Parent", Variant::Nil).is_err());
    assert!(base.destroy().is_err());
    assert!(!base.is_destroyed());
    assert!(base.set_name("Renamed").is_err());
    assert_eq!(base.name(), BASE_LAYER_NAME);
    overlap.clear_all_children();
    assert_eq!(layers(&overlap).len(), 1);
    assert_eq!(base.parent().as_ref(), Some(&overlap));
    let cut = Instance::new(LAYER_INSTANCE_NAME).unwrap();
    cut.set_parent(Some(&overlap)).unwrap();
    cut.set_name("Reveal").unwrap();
    assert!(cut.set_parent(Some(&folder)).is_err(), "layers only live under an OverlapBox");
    cut.set_parent(None).unwrap();
    cut.set_parent(Some(&overlap)).unwrap();
    cut.destroy().unwrap();
    overlap.destroy().unwrap();
    assert!(base.is_destroyed(), "the base goes away with its box");
}

#[test]
fn clones_keep_exactly_one_base() {
    let _guard = crate::overlap_box::STYLE_GUARD.read();
    let overlap = new_box();
    let copy = overlap.clone_instance().unwrap();
    assert_eq!(base_count(&copy), 1);
    assert_eq!(layers(&copy).len(), 2);
    let lone = base_layer(&overlap).unwrap().clone_instance().unwrap();
    assert!(!is_base_layer(&lone), "a cloned base layer becomes a cut-out");
    lone.set_parent(Some(&overlap)).unwrap();
    assert_eq!(base_count(&overlap), 1);
    let foreign = base_layer(&copy).unwrap();
    assert!(foreign.set_parent(Some(&overlap)).is_err());
}

#[test]
fn moving_a_layer_moves_only_its_region() {
    let _guard = crate::overlap_box::STYLE_GUARD.read();
    let overlap = new_box();
    let cut = layers(&overlap)[1].clone();
    let part = Part::new();
    part.set_position(Vector3::new(5.0, 0.0, 0.0));
    part.instance().set_parent(Some(&cut)).unwrap();
    let model = cut.cast::<Model>().unwrap();
    model.pivot_to(CFrame::from_position(10.0, 2.0, 0.0));
    assert_eq!(part.position(), Vector3::new(5.0, 0.0, 0.0));
    assert_eq!(model.pivot().position(), Vector3::new(10.0, 2.0, 0.0));
    cut.set_property("Position", Variant::Vector3(Vector3::new(1.0, 1.0, 1.0))).unwrap();
    assert_eq!(layer_region(&cut).unwrap().position(), Vector3::new(1.0, 1.0, 1.0));
    assert_eq!(part.position(), Vector3::new(5.0, 0.0, 0.0));
    model.scale_to(2.0);
    assert_eq!(cut.get_property("Size").unwrap(), Variant::Vector3(Vector3::new(32.0, 32.0, 32.0)));
    assert_eq!(part.instance().get_property("Size").unwrap(), Part::new().instance().get_property("Size").unwrap());
    let whole = overlap.cast::<Model>().unwrap();
    let before = whole.pivot();
    whole.pivot_to(before * CFrame::from_position(3.0, 0.0, 0.0));
    assert_eq!(part.position(), Vector3::new(8.0, 0.0, 0.0));
    assert_eq!(layer_region(&cut).unwrap().position(), Vector3::new(4.0, 1.0, 1.0));
}

#[test]
fn serialization_round_trips_and_never_duplicates_the_base() {
    let _guard = crate::overlap_box::STYLE_GUARD.read();
    let overlap = new_box();
    let cut = layers(&overlap)[1].clone();
    cut.set_property("Size", Variant::Vector3(Vector3::new(4.0, 6.0, 8.0))).unwrap();
    cut.set_property("Shape", Variant::String(String::from("Sphere"))).unwrap();
    cut.set_property("Priority", Variant::Number(3.0)).unwrap();
    cut.set_property("EdgeWidth", Variant::Number(1.5)).unwrap();
    cut.set_property("EdgeGlow", Variant::Number(4.0)).unwrap();
    cut.set_property("EdgeFeather", Variant::Bool(true)).unwrap();
    cut.set_property("EdgeShader", Variant::String(String::from("shaders/edge.shad"))).unwrap();
    cut.set_property("CFrame", Variant::CFrame(CFrame::from_position(7.0, 8.0, 9.0))).unwrap();
    overlap.set_property("ClipCollisions", Variant::Bool(false)).unwrap();
    let data = serialize_instance(&overlap).unwrap();
    let check = |loaded: &Instance| {
        assert_eq!(loaded.class_name(), OVERLAP_BOX_NAME);
        assert_eq!(layers(loaded).len(), 2);
        assert_eq!(base_count(loaded), 1);
        assert_eq!(base_layer(loaded).unwrap().name(), BASE_LAYER_NAME);
        let copy = layers(loaded).into_iter().find(|layer| !is_base_layer(layer)).unwrap();
        for property in ["Size", "Shape", "Priority", "EdgeWidth", "EdgeGlow", "EdgeFeather", "EdgeShader", "CFrame", "EdgeColor"] {
            assert_eq!(copy.get_property(property).unwrap(), cut.get_property(property).unwrap(), "{property}");
        }
        assert_eq!(loaded.get_property("ClipCollisions").unwrap(), Variant::Bool(false));
    };
    check(&deserialize_instance(&data, true).unwrap());
    let binary = crate::binary::decode(&crate::binary::encode(&data)).unwrap();
    check(&deserialize_instance(&binary, true).unwrap());
    let package = crate::ssmf::Package { roots: vec![data.clone()], ..Default::default() };
    let unpacked = crate::ssmf::decode(&crate::ssmf::encode(&package)).unwrap();
    check(&crate::ssmf::instantiate(&unpacked).unwrap()[0]);
    let json = serde_json::to_vec(&data).unwrap();
    check(&crate::project::load_model_bytes(&json).unwrap());

    let mut missing = data.clone();
    missing.children.retain(|child| !matches!(child.properties.get("IsBase"), Some(SerializedValue::Bool(true))));
    let repaired = deserialize_instance(&missing, true).unwrap();
    assert_eq!(base_count(&repaired), 1);
    assert_eq!(layers(&repaired).len(), 2);

    let mut doubled = data.clone();
    for child in &mut doubled.children {
        child.properties.insert(String::from("IsBase"), SerializedValue::Bool(true));
    }
    let fixed = deserialize_instance(&doubled, true).unwrap();
    assert_eq!(base_count(&fixed), 1);

    let lone = deserialize_instance(&serialize_instance(&base_layer(&overlap).unwrap()).unwrap(), true).unwrap();
    assert!(!is_base_layer(&lone));
}
