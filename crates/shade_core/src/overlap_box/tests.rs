use super::*;
use crate::datatypes::Vector3;
use crate::instance::overlap::{LAYER_INSTANCE_NAME, OVERLAP_BOX_NAME, base_layer, layers};
use crate::instance::{ClassHandle, DataModel, Part, Variant};

fn scene() -> (DataModel, Instance) {
    let game = DataModel::new(None);
    let overlap = Instance::new(OVERLAP_BOX_NAME).unwrap();
    overlap.set_parent(Some(game.workspace().unwrap().instance())).unwrap();
    (game, overlap)
}

fn cut(overlap: &Instance, name: &str, position: Vec3, size: f32, shape: &str) -> Instance {
    let layer = Instance::new(LAYER_INSTANCE_NAME).unwrap();
    layer.set_name(name).unwrap();
    layer.set_parent(Some(overlap)).unwrap();
    layer.set_property("Position", Variant::Vector3(Vector3::from_vec3(position))).unwrap();
    layer.set_property("Size", Variant::Vector3(Vector3::new(size, size, size))).unwrap();
    layer.set_property("Shape", Variant::String(shape.to_string())).unwrap();
    layer
}

#[test]
fn shapes_measure_signed_distance() {
    let half = Vec3::splat(2.0);
    assert!((shape_distance(LayerShape::Box, Vec3::new(3.0, 0.0, 0.0), half) - 1.0).abs() < 1e-5);
    assert!((shape_distance(LayerShape::Box, Vec3::ZERO, half) + 2.0).abs() < 1e-5);
    assert!((shape_distance(LayerShape::Sphere, Vec3::new(0.0, 3.0, 0.0), half) - 1.0).abs() < 1e-5);
    assert!(shape_distance(LayerShape::Sphere, Vec3::new(1.9, 1.9, 0.0), half) > 0.0);
    assert!(shape_distance(LayerShape::Box, Vec3::new(1.9, 1.9, 0.0), half) < 0.0);
    assert!(shape_distance(LayerShape::Cylinder, Vec3::new(1.5, 1.9, 0.0), half) < 0.0);
    assert!(shape_distance(LayerShape::Cylinder, Vec3::new(1.5, 2.1, 0.0), half) > 0.0);
    assert!(shape_distance(LayerShape::Cylinder, Vec3::new(1.5, 0.0, 1.5), half) > 0.0);
    let ellipsoid = Vec3::new(4.0, 1.0, 1.0);
    assert!(shape_distance(LayerShape::Sphere, Vec3::new(3.5, 0.0, 0.0), ellipsoid) < 0.0);
    assert!(shape_distance(LayerShape::Sphere, Vec3::new(0.0, 1.5, 0.0), ellipsoid) > 0.0);
}

#[test]
fn ownership_follows_priority_then_sibling_order() {
    let _guard = STYLE_GUARD.read();
    let (_game, overlap) = scene();
    for layer in layers(&overlap) {
        if !crate::instance::overlap::is_base_layer(&layer) {
            layer.destroy().unwrap();
        }
    }
    let a = cut(&overlap, "A", Vec3::ZERO, 10.0, "Box");
    let b = cut(&overlap, "B", Vec3::new(4.0, 0.0, 0.0), 10.0, "Sphere");
    let snapshot = snapshot();
    let base = snapshot.layer_key(&base_layer(&overlap).unwrap()).unwrap();
    let key_a = snapshot.layer_key(&a).unwrap();
    let key_b = snapshot.layer_key(&b).unwrap();
    assert!(base.is_base() && !key_a.is_base() && key_a != key_b);
    let overlap_point = Vec3::new(2.0, 0.0, 0.0);
    assert!(snapshot.visible(key_b, overlap_point), "ties go to the later sibling");
    assert!(!snapshot.visible(key_a, overlap_point));
    assert!(!snapshot.visible(base, overlap_point));
    assert!(snapshot.visible(key_a, Vec3::new(-4.0, 0.0, 0.0)));
    assert!(snapshot.visible(base, Vec3::new(-20.0, 0.0, 0.0)));
    assert!(!snapshot.visible(key_a, Vec3::new(-20.0, 0.0, 0.0)), "cut-out contents are invisible outside their region");
    assert_eq!(layer_at(&overlap, overlap_point).as_ref(), Some(&b));
    a.set_property("Priority", Variant::Number(5.0)).unwrap();
    let snapshot = super::snapshot();
    assert!(snapshot.visible(key_a, overlap_point), "higher priority wins");
    assert!(!snapshot.visible(key_b, overlap_point));
    assert!(snapshot.visible(key_b, Vec3::new(8.0, 0.0, 0.0)));
    assert_eq!(layer_at(&overlap, Vec3::new(-20.0, 0.0, 0.0)), base_layer(&overlap));
}

#[test]
fn parts_find_their_layer_and_keys_stay_stable_while_regions_move() {
    let _guard = STYLE_GUARD.write();
    let (_game, overlap) = scene();
    let reveal = layers(&overlap).into_iter().find(|layer| !crate::instance::overlap::is_base_layer(layer)).unwrap();
    let floor = Part::new();
    let nested = crate::instance::Folder::new();
    nested.instance().set_parent(Some(&reveal)).unwrap();
    floor.instance().set_parent(Some(nested.instance())).unwrap();
    let ruin = Part::new();
    ruin.instance().set_parent(base_layer(&overlap).as_ref()).unwrap();
    let loose = Part::new();
    loose.instance().set_parent(Some(&overlap)).unwrap();
    let key = part_key(floor.instance()).unwrap();
    assert_eq!(Some(key), snapshot().layer_key(&reveal));
    assert!(part_key(ruin.instance()).unwrap().is_base());
    assert!(part_key(loose.instance()).is_none());
    let box_keys = |snapshot: &Snapshot| layers(&overlap).iter().map(|layer| snapshot.layer_key(layer)).collect::<Vec<_>>();
    let keys = box_keys(&snapshot());
    for step in 0..5 {
        reveal.set_property("Position", Variant::Vector3(Vector3::new(step as f32 * 3.0, 0.0, 0.0))).unwrap();
        let snapshot = snapshot();
        assert_eq!(box_keys(&snapshot), keys, "moving a region never restyles parts");
        assert_eq!(part_key(floor.instance()), Some(key));
        assert!(snapshot.visible(key, Vec3::new(step as f32 * 3.0, 0.0, 0.0)));
    }
    assert!(point_visible(floor.instance(), Vec3::new(12.0, 0.0, 0.0)));
    assert!(!point_visible(ruin.instance(), Vec3::new(12.0, 0.0, 0.0)));
    assert!(point_visible(ruin.instance(), Vec3::new(40.0, 0.0, 0.0)));
    assert!(point_visible(loose.instance(), Vec3::new(12.0, 0.0, 0.0)));
    overlap.set_property("Enabled", Variant::Bool(false)).unwrap();
    assert!(part_key(floor.instance()).is_none());
    assert!(point_visible(ruin.instance(), Vec3::new(12.0, 0.0, 0.0)));
}
