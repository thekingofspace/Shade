use super::*;

fn source(name: &str, text: &str) -> ClassSource {
    ClassSource {
        name: name.to_string(),
        class_path: format!("classes/{name}.class"),
        declaration: Ok(text.to_string()),
        unit_path: format!("classes/{name}/unit.luau"),
        unit: None,
        icon_path: None,
    }
}

fn messages(built: &Built) -> Vec<(String, u32, String)> {
    built.diagnostics.iter().filter(|diagnostic| diagnostic.severity == Severity::Error).map(|diagnostic| (diagnostic.path.clone(), diagnostic.line, diagnostic.message.clone())).collect()
}

#[test]
fn builds_inheritance_chains_in_parent_order() {
    let built = build(vec![
        source("BuildBag", "class BuildBag\ninherits BuildBox\nproperty Capacity: number = 10\nmethod Add(item: string): boolean"),
        source("BuildBox", "class BuildBox\nbehaviour denied\nproperty Label: string = \"box\"\nproperty readonly Serial: number = 7\nmethod Open(): ()"),
    ]);
    assert!(messages(&built).is_empty(), "{:?}", built.diagnostics);
    let names: Vec<&str> = built.classes.iter().map(|class| class.name).collect();
    assert_eq!(names, ["BuildBox", "BuildBag"]);
    let bag = &built.classes[1];
    assert_eq!(bag.parent, Some("BuildBox"));
    assert!(!bag.behaviour, "an unspecified behaviour inherits the parent's");
    assert!(bag.descriptor.is_a("BuildBox"));
    assert!(bag.descriptor.is_a("BaseInstance"));
    let slots: Vec<&str> = bag.descriptor.meta.custom.unwrap().slots.iter().map(|slot| slot.name).collect();
    assert_eq!(slots, ["Label", "Serial", "Capacity"]);
    assert!(bag.descriptor.find_property("Serial").unwrap().read_only);
    assert_eq!(bag.descriptor.find_property("Capacity").unwrap().category, "BuildBag");
    let again = build(vec![
        source("BuildBag", "class BuildBag\ninherits BuildBox\nproperty Capacity: number = 10\nmethod Add(item: string): boolean"),
        source("BuildBox", "class BuildBox\nbehaviour denied\nproperty Label: string = \"box\"\nproperty readonly Serial: number = 7\nmethod Open(): ()"),
    ]);
    assert!(std::ptr::eq(again.classes[1].descriptor, bag.descriptor), "identical declarations reuse their descriptor");
}

#[test]
fn rejects_built_in_parents_unknown_parents_and_cycles() {
    let built = build(vec![
        source("BadFolder", "class BadFolder\ninherits Folder"),
        source("BadInstance", "class BadInstance\n\ninherits Instance"),
        source("BadOrphan", "class BadOrphan\ninherits Nowhere"),
        source("BadA", "class BadA\ninherits BadB"),
        source("BadB", "class BadB\ninherits BadC"),
        source("BadC", "class BadC\ninherits BadA"),
        source("BadChild", "class BadChild\ninherits BadA"),
    ]);
    let found = messages(&built);
    assert!(built.classes.is_empty(), "{:?}", built.classes);
    assert!(found.contains(&(String::from("classes/BadFolder.class"), 2, String::from("BadFolder can only inherit another custom class; Folder is built in"))));
    assert!(found.iter().any(|(path, line, message)| path == "classes/BadInstance.class" && *line == 3 && message.contains("leave out `inherits`")));
    assert!(found.contains(&(String::from("classes/BadOrphan.class"), 2, String::from("BadOrphan inherits Nowhere, but there is no classes/Nowhere.class"))));
    for class in ["BadA", "BadB", "BadC"] {
        assert!(found.iter().any(|(path, line, message)| path == &format!("classes/{class}.class") && *line == 2 && message.starts_with("inheritance cycle: ")), "{class}: {found:?}");
    }
    assert!(found.iter().any(|(path, _, message)| path == "classes/BadA.class" && message == "inheritance cycle: BadA -> BadB -> BadC -> BadA"));
}

#[test]
fn rejects_name_clashes() {
    let built = build(vec![
        source("Part", "class Part"),
        source("ClashA", "class ClashB"),
        source("ClashC", "class ClashC\nproperty Name: string\nmethod Destroy()\nevent Changed()\nmethod Registered()\nproperty Data: number"),
        source("ClashD", "class ClashD\nproperty Size: number\nevent Hit()\nmethod Go()"),
        source("ClashE", "class ClashE\ninherits ClashD\nproperty Size: number\nevent Hit()\nmethod Go(x: number)"),
        source("ClashF", "class ClashF\ninherits ClashD\n\nmethod Size()"),
    ]);
    let found = messages(&built);
    assert!(found.contains(&(String::from("classes/Part.class"), 1, String::from("Part is a built-in class; pick another name"))));
    assert!(found.iter().any(|(path, line, message)| path == "classes/ClashA.class" && *line == 1 && message.contains("must match the file name")));
    let clash_c: Vec<u32> = found.iter().filter(|(path, ..)| path == "classes/ClashC.class").map(|(_, line, _)| *line).collect();
    assert_eq!(clash_c, [2, 3, 4, 5, 6]);
    let clash_e: Vec<(u32, &str)> = found.iter().filter(|(path, ..)| path == "classes/ClashE.class").map(|(_, line, message)| (*line, message.as_str())).collect();
    assert_eq!(
        clash_e,
        [
            (3, "Size is already declared as a property by ClashD"),
            (4, "Hit is already declared as an event by ClashD"),
        ]
    );
    assert!(found.contains(&(String::from("classes/ClashF.class"), 4, String::from("Size is already declared as a property by ClashD"))));
    let names: Vec<&str> = built.classes.iter().map(|class| class.name).collect();
    assert_eq!(names, ["ClashD"]);
}

#[test]
fn resolves_property_types_and_defaults() {
    let built = build(vec![
        source(
            "TypedKit",
            "class TypedKit\nproperty Count: number = -3\nproperty Tint: Color3 = Color3.fromRGB(255, 0, 0)\nproperty Look: Enum.PartShape = \"Cylinder\"\nproperty Target: BasePart?\nproperty Holder: Instance\nproperty Peer: TypedKit?\nproperty Picture: AssetRef<Image>\nproperty Fired: signal(who: Instance, count: number)",
        ),
        source(
            "TypedBad",
            "class TypedBad\nproperty A: number = \"x\"\nproperty B: Widget\nproperty C: number?\nproperty D: BasePart = workspace\nproperty E: Enum.Nope\nproperty F: AssetRef<Sound>\nproperty G: Vector3 = Vector3.new(1, 2)",
        ),
    ]);
    let found = messages(&built);
    let kit = built.classes.iter().find(|class| class.name == "TypedKit").expect("TypedKit builds");
    let slots = &kit.descriptor.meta.custom.unwrap().slots;
    assert_eq!(slots[0].default, Variant::Number(-3.0));
    assert_eq!(slots[1].default, Variant::Color3(crate::datatypes::Color3::new(1.0, 0.0, 0.0)));
    assert_eq!(slots[2].default.display(), "Enum.PartShape.Cylinder");
    assert!(matches!(slots[3].kind, PropertyKind::Instance("BasePart")));
    assert!(matches!(slots[4].kind, PropertyKind::Instance("BaseInstance")));
    assert!(matches!(slots[5].kind, PropertyKind::Instance("TypedKit")));
    assert!(matches!(slots[6].kind, PropertyKind::Asset(AssetFilter::Image)));
    assert_eq!(kit.events[0].name, "Fired");
    let lines: Vec<u32> = found.iter().filter(|(path, ..)| path == "classes/TypedBad.class").map(|(_, line, _)| *line).collect();
    assert_eq!(lines, [2, 3, 4, 5, 6, 7]);
    assert!(found.iter().any(|(_, line, message)| *line == 3 && message.contains("unknown type \"Widget\"")));
    assert!(found.iter().any(|(_, line, message)| *line == 4 && message.contains("can't be nil")));
}

#[test]
fn unit_compile_errors_point_at_the_unit_line() {
    let mut unit = source("UnitBroken", "class UnitBroken\nmethod Go()");
    unit.unit = Some(Ok(b"local x = 1\nfunction class.Go(self\n".to_vec()));
    let mut missing = source("UnitMissing", "class UnitMissing\nmethod Go()");
    missing.unit = None;
    let built = build(vec![unit, missing]);
    let broken = built.diagnostics.iter().find(|diagnostic| diagnostic.path == "classes/UnitBroken/unit.luau").expect("compile error reported");
    assert_eq!(broken.severity, Severity::Error);
    assert!(broken.line >= 2, "{broken:?}");
    let warning = built.diagnostics.iter().find(|diagnostic| diagnostic.path == "classes/UnitMissing.class").expect("missing unit warned");
    assert_eq!(warning.severity, Severity::Warning);
    assert!(warning.message.contains("has no classes/UnitMissing/unit.luau"));
}

#[test]
fn typedef_lines_cover_members() {
    let built = build(vec![source(
        "TypesInventory",
        "class TypesInventory\nproperty readonly Size: number\nmethod AddItem(item: string, count: number?): boolean\nmethod Clear()\nevent ItemAdded(item: string, count: number)\nevent Emptied\nproperty Spread: signal(...: number)",
    )]);
    let class = &built.classes[0];
    let mut lines = Vec::new();
    for event in &class.events {
        lines.push(format!("{}: GameBindableInput<{}>", event.name, luau_param_types(&event.params)));
    }
    assert_eq!(lines, ["ItemAdded: GameBindableInput<string, number>", "Emptied: GameBindableInput<()>", "Spread: GameBindableInput<...number>"]);
}

fn enum_source(path: &str, text: &str) -> EnumSource {
    let name = path.rsplit('/').next().unwrap().trim_end_matches(".enum").to_string();
    EnumSource { name, path: path.to_string(), declaration: Ok(text.to_string()) }
}

#[test]
fn enums_build_and_type_class_properties() {
    let built = build(Sources {
        classes: vec![
            source("EnumLoot", "class EnumLoot\nproperty Tier: Enum.BuildRarity = Rare\nproperty Other: Enum.BuildRarity = Enum.BuildRarity.Legendary\nproperty Plain: Enum.BuildRarity\nproperty Shape: Enum.PartShape = Ball\nmethod Roll(): Enum.BuildRarity"),
            source("EnumBad", "class EnumBad\nproperty A: Enum.BuildRarity = Mythic\nproperty B: Enum.Missing\nproperty C: Enum.BuildRarity = 7"),
        ],
        enums: vec![
            enum_source("classes/BuildRarity.enum", "enum BuildRarity\nCommon\nRare = 5\nEpic\nLegendary = 10"),
            enum_source("classes/PartShape.enum", "enum PartShape\nRound"),
            enum_source("classes/Wrong.enum", "enum Right\nA"),
            enum_source("classes/More/BuildRarity.enum", "enum BuildRarity\nOnly"),
            enum_source("classes/Broken.enum", "enum Broken\nA = x"),
        ],
    });
    let errors: Vec<(String, u32, String)> = built.diagnostics.iter().map(|diagnostic| (diagnostic.path.clone(), diagnostic.line, diagnostic.message.clone())).collect();
    assert_eq!(built.enums.iter().map(|custom| custom.name).collect::<Vec<_>>(), ["BuildRarity"]);
    assert!(errors.contains(&(String::from("classes/PartShape.enum"), 1, String::from("Enum.PartShape is a built-in enum; pick another name"))));
    assert!(errors.iter().any(|(path, line, message)| path == "classes/Wrong.enum" && *line == 1 && message.contains("must match the file name")));
    assert!(errors.contains(&(String::from("classes/More/BuildRarity.enum"), 1, String::from("enum BuildRarity is already declared in classes/BuildRarity.enum"))));
    assert!(errors.iter().any(|(path, line, _)| path == "classes/Broken.enum" && *line == 2));
    let loot = built.classes.iter().find(|class| class.name == "EnumLoot").expect("EnumLoot builds");
    let slots = &loot.descriptor.meta.custom.unwrap().slots;
    assert_eq!(slots[0].default.display(), "Enum.BuildRarity.Rare");
    assert_eq!(slots[1].default.display(), "Enum.BuildRarity.Legendary");
    assert_eq!(slots[2].default.display(), "Enum.BuildRarity.Common");
    assert_eq!(slots[3].default.display(), "Enum.PartShape.Ball");
    assert_eq!(loot.properties[0].type_text, "EnumBuildRarity");
    let bad: Vec<(u32, &str)> = errors.iter().filter(|(path, ..)| path == "classes/EnumBad.class").map(|(_, line, message)| (*line, message.as_str())).collect();
    assert_eq!(bad.iter().map(|(line, _)| *line).collect::<Vec<_>>(), [2, 3, 4]);
    assert!(bad[0].1.contains("Mythic is not a valid member of Enum.BuildRarity"));
    assert!(bad[1].1.contains("Enum.Missing is not an enum"));
    assert!(bad[2].1.contains("7 is not a valid value of Enum.BuildRarity"));
}

#[test]
fn services_and_internal_classes_inherit_sensibly() {
    use crate::instance::ClassExt;
    let built = build(vec![
        source("FlagBase", "class FlagBase\nproperty Size: number"),
        source("FlagService", "class FlagService\ninherits FlagBase\nservice shared"),
        source("FlagAfterService", "class FlagAfterService\ninherits FlagService"),
        source("FlagInternal", "class FlagInternal\ninternal"),
        source("FlagInternalChild", "class FlagInternalChild\ninherits FlagInternal"),
    ]);
    assert!(built.diagnostics.is_empty(), "{:?}", built.diagnostics);
    let class = |name: &str| built.classes.iter().find(|class| class.name == name).unwrap().clone();
    assert!(class("FlagService").descriptor.is_service());
    assert_eq!(class("FlagService").descriptor.meta.scope, ServiceScope::Shared);
    assert!(!class("FlagService").descriptor.creatable());
    assert!(class("FlagService").descriptor.find_property("Size").is_some());
    assert!(!class("FlagAfterService").descriptor.is_service(), "only the class with the service line is a service");
    assert!(class("FlagAfterService").descriptor.creatable());
    assert!(class("FlagInternal").internal && !class("FlagInternal").descriptor.creatable());
    assert!(class("FlagInternalChild").internal, "internal is inherited");
    assert!(!class("FlagBase").internal && class("FlagBase").descriptor.creatable());
}

#[test]
fn extension_crates_ship_shade_script_and_clashes_are_reported() {
    let root = std::env::temp_dir().join(format!("shade-extension-classes-{}", uuid::Uuid::new_v4()));
    for (path, text) in [
        ("classes/ExtShared.class", "class ExtShared\n"),
        ("extensions/alpha/classes/ExtShared.class", "class ExtShared\n"),
        ("extensions/alpha/classes/ExtAlpha.class", "class ExtAlpha\nproperty Tier: Enum.ExtGrade\n"),
        ("extensions/beta/classes/Deep/ExtGrade.enum", "enum ExtGrade\nLow\nHigh\n"),
        ("extensions/beta/src/lib.rs", ""),
    ] {
        let file = root.join(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    }
    let sources = read_sources(&root);
    let paths: Vec<&str> = sources.classes.iter().map(|source| source.class_path.as_str()).collect();
    assert_eq!(paths, ["classes/ExtShared.class", "extensions/alpha/classes/ExtAlpha.class", "extensions/alpha/classes/ExtShared.class"]);
    assert_eq!(sources.enums[0].path, "extensions/beta/classes/Deep/ExtGrade.enum");
    let built = build(sources);
    let _ = std::fs::remove_dir_all(&root);
    let errors = messages(&built);
    assert_eq!(errors, [(String::from("extensions/alpha/classes/ExtShared.class"), 1, String::from("class ExtShared is already declared in classes/ExtShared.class"))]);
    assert_eq!(built.classes.iter().map(|class| class.name).collect::<Vec<_>>(), ["ExtShared", "ExtAlpha"]);
}
