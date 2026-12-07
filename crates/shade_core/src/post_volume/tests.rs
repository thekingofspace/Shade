use super::*;
use crate::instance::{Variant, game};
use crate::project::{deserialize_instance, serialize_instance};
use crate::shading::parameters::{ParameterKind, ShaderParameter, edit_shader_data, read_shader_data};

fn workspace() -> (Instance, Instance) {
    let game = game::new_scene_game(None);
    let workspace = game.find_first_child_of_class("Workspace").expect("scenes have a Workspace");
    (game, workspace)
}

fn child(class: &str, name: &str, parent: &Instance) -> Instance {
    let instance = Instance::new(class).unwrap();
    instance.set_name_raw(name.to_string());
    instance.set_parent(Some(parent)).unwrap();
    instance
}

fn volume(parent: &Instance, effects: &[&str]) -> Instance {
    let volume = child(VOLUME_NAME, "Volume", parent);
    for effect in effects {
        child(effect, effect, &volume);
    }
    volume
}

fn owner(resolution: &Resolution, part: &Instance) -> Option<Instance> {
    resolution.owner_of(part).map(|volume| volume.instance.clone())
}

#[test]
fn targets_come_from_the_parent_or_the_adornee() {
    let (_game, workspace) = workspace();
    let model = child("Model", "Toon", &workspace);
    let part = child("Part", "Body", &model);
    let inner = child("Part", "Hat", &part);
    let loose = child("Part", "Loose", &workspace);
    let parented = volume(&model, &["OutlineEffect"]);
    assert_eq!(target(&parented).as_ref(), Some(&model));
    let resolution = resolve(&workspace);
    assert_eq!(owner(&resolution, &part).as_ref(), Some(&parented));
    assert_eq!(owner(&resolution, &inner).as_ref(), Some(&parented));
    assert_eq!(owner(&resolution, &loose), None);

    let folder = child("Folder", "Effects", &workspace);
    let adorned = volume(&folder, &["PosterizeEffect"]);
    adorned.set_property("Adornee", Variant::Instance(Some(loose.clone()))).unwrap();
    assert_eq!(target(&adorned).as_ref(), Some(&loose));
    let resolution = resolve(&workspace);
    assert_eq!(owner(&resolution, &loose).as_ref(), Some(&adorned));
    assert_eq!(owner(&resolution, &part).as_ref(), Some(&parented));

    loose.destroy().unwrap();
    assert_eq!(target(&adorned).as_ref(), Some(&folder));
    let script = child("Script", "Script", &workspace);
    let odd = volume(&script, &["BlurEffect"]);
    assert_eq!(target(&odd), None);

    let outside = Instance::new("Folder").unwrap();
    let stray = child("Part", "Stray", &outside);
    let remote = volume(&workspace, &["BlurEffect"]);
    remote.set_property("Adornee", Variant::Instance(Some(stray.clone()))).unwrap();
    assert_eq!(owner(&resolve(&workspace), &stray), None);
}

#[test]
fn the_innermost_enabled_volume_wins() {
    let (_game, workspace) = workspace();
    let outer_model = child("Model", "City", &workspace);
    let street = child("Part", "Street", &outer_model);
    let house = child("Model", "House", &outer_model);
    let wall = child("Part", "Wall", &house);
    let door = child("Part", "Door", &house);
    let everything = volume(&workspace, &["ColorGradeEffect"]);
    let outer = volume(&outer_model, &["CelShadingEffect"]);
    let inner = volume(&house, &["OutlineEffect"]);
    let lamp = child("Part", "Lamp", &workspace);
    let resolution = resolve(&workspace);
    assert_eq!(owner(&resolution, &street).as_ref(), Some(&outer));
    assert_eq!(owner(&resolution, &wall).as_ref(), Some(&inner));
    assert_eq!(owner(&resolution, &lamp).as_ref(), Some(&everything));

    let adorned = volume(&workspace, &["PixelateEffect"]);
    adorned.set_property("Adornee", Variant::Instance(Some(door.clone()))).unwrap();
    assert_eq!(owner(&resolve(&workspace), &door).as_ref(), Some(&adorned));

    inner.set_property("Enabled", Variant::Bool(false)).unwrap();
    let resolution = resolve(&workspace);
    assert_eq!(owner(&resolution, &wall).as_ref(), Some(&outer));
    assert_eq!(owner(&resolution, &door).as_ref(), Some(&adorned));

    let shield = volume(&house, &[]);
    let resolution = resolve(&workspace);
    assert_eq!(owner(&resolution, &wall), None, "an enabled volume without effects keeps its subtree plain");
    assert!(resolution.volumes.iter().any(|volume| volume.instance == shield));
    assert_eq!(owner(&resolution, &door).as_ref(), Some(&adorned));

    let twin = volume(&outer_model, &["BlurEffect"]);
    assert_eq!(owner(&resolve(&workspace), &street).as_ref(), Some(&outer), "the first volume in tree order owns a shared target");
    twin.destroy().unwrap();
}

#[test]
fn volumes_inside_overlap_layers_target_the_layer() {
    let (_game, workspace) = workspace();
    let overlap = child("OverlapBox", "Reveal", &workspace);
    let layers = crate::instance::overlap::layers(&overlap);
    let cut = layers.iter().find(|layer| !crate::instance::overlap::is_base_layer(layer)).unwrap().clone();
    let inside = child("Part", "Inside", &cut);
    let base_part = child("Part", "Outside", &layers[0]);
    let toon = volume(&cut, &["CelShadingEffect", "OutlineEffect"]);
    assert_eq!(target(&toon).as_ref(), Some(&cut));
    let resolution = resolve(&workspace);
    assert_eq!(owner(&resolution, &inside).as_ref(), Some(&toon));
    assert_eq!(owner(&resolution, &base_part), None);
}

#[test]
fn effects_stack_in_child_order_and_skip_inactive_ones() {
    let (_game, workspace) = workspace();
    let model = child("Model", "Model", &workspace);
    let volume = volume(&model, &["OutlineEffect", "CelShadingEffect", "PosterizeEffect", "BlurEffect"]);
    let names = |volume: &Instance| effects(volume).iter().map(|effect| effect.kind.name()).collect::<Vec<_>>();
    assert_eq!(names(&volume), ["OutlineEffect", "CelShadingEffect", "PosterizeEffect", "BlurEffect"]);
    let cel = volume.find_first_child("CelShadingEffect", false).unwrap();
    cel.set_property("Enabled", Variant::Bool(false)).unwrap();
    let posterize = volume.find_first_child("PosterizeEffect", false).unwrap();
    posterize.set_property("Intensity", Variant::Number(0.0)).unwrap();
    assert_eq!(names(&volume), ["OutlineEffect", "BlurEffect"]);
    let blur = volume.find_first_child("BlurEffect", false).unwrap();
    blur.set_parent(None).unwrap();
    blur.set_parent(Some(&volume)).unwrap();
    cel.set_property("Enabled", Variant::Bool(true)).unwrap();
    assert_eq!(names(&volume), ["OutlineEffect", "CelShadingEffect", "BlurEffect"]);
    let outline = volume.find_first_child("OutlineEffect", false).unwrap();
    outline.set_parent(None).unwrap();
    outline.set_parent(Some(&volume)).unwrap();
    assert_eq!(names(&volume), ["CelShadingEffect", "BlurEffect", "OutlineEffect"]);
    child("ShaderEffect", "Empty", &volume);
    child("Part", "NotAnEffect", &volume);
    assert_eq!(names(&volume).len(), 3, "a ShaderEffect without a Shader and other children are skipped");
    for _ in 0..12 {
        child("PosterizeEffect", "More", &volume);
    }
    assert_eq!(effects(&volume).len(), MAX_EFFECTS);
    let grade = child("ColorGradeEffect", "Grade", &child(VOLUME_NAME, "Other", &model));
    grade.set_property("Intensity", Variant::Number(4.0)).unwrap();
    assert_eq!(effect_of(&grade).unwrap().intensity, 1.0);
}

#[test]
fn slots_are_stable_and_released() {
    let mut table = SlotTable::default();
    assert_eq!(table.assign(&[10, 20, 30]), [Some(1), Some(2), Some(3)]);
    assert_eq!(table.assign(&[30, 10]), [Some(3), Some(1)]);
    assert_eq!(table.slot(20), None);
    assert_eq!(table.assign(&[30, 10, 40]), [Some(3), Some(1), Some(2)], "a freed slot is reused");
    let many: Vec<usize> = (100..140).collect();
    let slots = table.assign(&many);
    assert_eq!(slots.iter().filter(|slot| slot.is_some()).count(), MAX_VOLUMES);
    assert!(slots[MAX_VOLUMES..].iter().all(Option::is_none));
    let mut unique: Vec<u8> = slots.iter().flatten().copied().collect();
    unique.sort();
    unique.dedup();
    assert_eq!(unique.len(), MAX_VOLUMES);
    assert!(unique.iter().all(|slot| (1..=MAX_VOLUMES as u8).contains(slot)));
    table.assign(&[]);
    assert!(table.is_empty());
}

#[test]
fn revision_key_follows_volume_and_effect_edits() {
    let (_game, workspace) = workspace();
    let model = child("Model", "Model", &workspace);
    let volume = volume(&model, &["OutlineEffect"]);
    let first = revision_key(&workspace);
    assert_eq!(first, revision_key(&workspace));
    volume.find_first_child("OutlineEffect", false).unwrap().set_property("Thickness", Variant::Number(4.0)).unwrap();
    let second = revision_key(&workspace);
    assert_ne!(first, second);
    child("Part", "Part", &model);
    let third = revision_key(&workspace);
    assert_ne!(second, third);
    let elsewhere = child("Folder", "Elsewhere", &workspace);
    child("Part", "Loose", &elsewhere);
    assert_eq!(third, revision_key(&workspace), "changes outside every target keep the resolution");
    model.set_parent(Some(&elsewhere)).unwrap();
    assert_ne!(third, revision_key(&workspace));
}

#[test]
fn volumes_and_effects_round_trip() {
    let (_game, workspace) = workspace();
    let root = child("Folder", "Root", &workspace);
    let model = child("Model", "Statue", &root);
    child("Part", "Base", &model);
    let volume = volume(&root, &["OutlineEffect", "CelShadingEffect", "PosterizeEffect", "PixelateEffect", "ColorGradeEffect", "BlurEffect", "ShaderEffect"]);
    volume.set_property("Adornee", Variant::Instance(Some(model.clone()))).unwrap();
    volume.set_property("Enabled", Variant::Bool(false)).unwrap();
    let set = |class: &str, property: &str, value: Variant| volume.find_first_child(class, false).unwrap().set_property(property, value).unwrap();
    set("OutlineEffect", "Color", Variant::Color3(Color3::new(0.2, 0.1, 0.9)));
    set("OutlineEffect", "Thickness", Variant::Number(3.5));
    set("OutlineEffect", "DepthThreshold", Variant::Number(0.2));
    set("OutlineEffect", "NormalThreshold", Variant::Number(25.0));
    set("CelShadingEffect", "Bands", Variant::Number(5.0));
    set("CelShadingEffect", "ShadowTint", Variant::Color3(Color3::new(0.4, 0.5, 0.6)));
    set("PosterizeEffect", "Levels", Variant::Number(9.0));
    set("PixelateEffect", "PixelSize", Variant::Number(12.0));
    set("ColorGradeEffect", "Saturation", Variant::Number(-0.5));
    set("ColorGradeEffect", "Hue", Variant::Number(45.0));
    set("ColorGradeEffect", "TintColor", Variant::Color3(Color3::new(1.0, 0.8, 0.6)));
    set("BlurEffect", "Radius", Variant::Number(10.0));
    set("BlurEffect", "Intensity", Variant::Number(0.25));
    set("ShaderEffect", "Shader", Variant::String(String::from("shaders/sketch.shadcode")));
    let shader = volume.find_first_child("ShaderEffect", false).unwrap();
    edit_shader_data(&shader, |parameters, textures| {
        parameters.insert(String::from("Ink"), ShaderParameter::new(ParameterKind::Color3, [0.1, 0.2, 0.3, 1.0]));
        textures.insert(String::from("Paper"), String::from("textures/paper.png"));
    })
    .unwrap();
    let snapshot = |root: &Instance| -> Vec<(String, String, Variant)> {
        let volume = root.find_first_child_of_class(VOLUME_NAME).unwrap();
        let mut values = Vec::new();
        for item in std::iter::once(volume.clone()).chain(volume.children()) {
            for property in item.class().ancestry().flat_map(|class| class.properties.iter()).filter(|property| property.serialized && property.name != "Adornee") {
                values.push((item.name(), property.name.to_string(), item.get_property(property.name).unwrap()));
            }
        }
        let adornee = volume.get_property("Adornee").unwrap();
        let Variant::Instance(Some(adornee)) = adornee else { panic!("the Adornee survives") };
        values.push((String::from("Adornee"), adornee.name(), Variant::Bool(adornee.parent().as_ref() == Some(root))));
        let shader = volume.find_first_child("ShaderEffect", false).unwrap();
        let (parameters, textures) = read_shader_data(&shader, |parameters, textures| (parameters.clone(), textures.clone())).unwrap();
        values.push((String::from("Shader"), format!("{parameters:?}"), Variant::String(format!("{textures:?}"))));
        values
    };
    let expected = snapshot(&root);
    assert!(expected.iter().any(|(item, property, value)| item == "BlurEffect" && property == "Intensity" && *value == Variant::Number(0.25)));
    let data = serialize_instance(&root).unwrap();
    assert_eq!(snapshot(&deserialize_instance(&data, true).unwrap()), expected);
    let binary = crate::binary::decode(&crate::binary::encode(&data)).unwrap();
    assert_eq!(snapshot(&deserialize_instance(&binary, true).unwrap()), expected);
    let package = crate::ssmf::Package { roots: vec![data.clone()], ..Default::default() };
    let unpacked = crate::ssmf::decode(&crate::ssmf::encode(&package)).unwrap();
    assert_eq!(snapshot(&crate::ssmf::instantiate(&unpacked).unwrap()[0]), expected);
    let json = serde_json::to_vec(&data).unwrap();
    assert_eq!(snapshot(&crate::project::load_model_bytes(&json).unwrap()), expected);
    assert_eq!(snapshot(&root.deep_clone()), expected);
}
