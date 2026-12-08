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
        traits: Vec::new(),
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
        globals: Vec::new(),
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

fn trait_source(name: &str, text: &str) -> ClassSource {
    ClassSource {
        name: name.to_string(),
        class_path: format!("classes/{name}.trait"),
        declaration: Ok(text.to_string()),
        unit_path: format!("classes/{name}/unit.luau"),
        unit: None,
        icon_path: None,
    }
}

fn all_errors(built: &Built) -> Vec<(String, u32, String)> {
    built.diagnostics.iter().filter(|diagnostic| diagnostic.severity == Severity::Error).map(|diagnostic| (diagnostic.path.clone(), diagnostic.line, diagnostic.message.clone())).collect()
}

#[test]
fn ranges_check_defaults_and_clamp_implicit_ones() {
    let built = build(vec![
        source("RangeGood", "class RangeGood\nproperty Health: number = 100 min 0 max 100\nproperty Floor: number min 5\nproperty Cap: number = -3 max 0"),
        source("RangeBad", "class RangeBad\nproperty High: number = 150 min 0 max 100\nproperty Label: string min 1\nproperty Low: number = -1 min 0"),
    ]);
    let errors = all_errors(&built);
    assert_eq!(
        errors,
        [
            (String::from("classes/RangeBad.class"), 2, String::from("property High default 150 is outside its range (min 0 max 100)")),
            (String::from("classes/RangeBad.class"), 3, String::from("property Label: min and max only work on number properties")),
            (String::from("classes/RangeBad.class"), 4, String::from("property Low default -1 is outside its range (min 0 max math.huge)")),
        ]
    );
    let good = &built.classes[0];
    let slots = &good.descriptor.meta.custom.unwrap().slots;
    assert_eq!(slots[0].range, Some((0.0, 100.0)));
    assert_eq!(slots[1].range, Some((5.0, f64::INFINITY)));
    assert_eq!(slots[1].default, Variant::Number(5.0), "an implicit default is clamped into the range");
    assert_eq!(slots[2].range, Some((f64::NEG_INFINITY, 0.0)));
    assert_eq!(good.properties[0].range, Some((0.0, 100.0)));
}

#[test]
fn traits_merge_into_classes_and_report_conflicts() {
    let built = build(Sources {
        classes: vec![
            source("TraitChest", "class TraitChest\nimplements TraitDamageable, TraitBurnable\nproperty Label: string\nmethod Open()"),
            source("TraitBigChest", "class TraitBigChest\ninherits TraitChest\nimplements TraitDamageable, TraitShiny"),
            source("TraitClash", "class TraitClash\nimplements TraitDamageable, TraitHealthy"),
            source("TraitOwnClash", "class TraitOwnClash\nimplements TraitDamageable\n\nproperty Health: number"),
            source("TraitParentClash", "class TraitParentClash\ninherits TraitHasArmor\nimplements TraitArmored"),
            source("TraitHasArmor", "class TraitHasArmor\nproperty Armor: number"),
            source("TraitWrong", "class TraitWrong\nimplements TraitChest, TraitNowhere"),
            source("TraitInherits", "class TraitInherits\ninherits TraitDamageable"),
        ],
        traits: vec![
            trait_source("TraitLiving", "trait TraitLiving\nproperty readonly Alive: boolean = true\nevent Died()"),
            trait_source("TraitDamageable", "trait TraitDamageable\nrequires TraitLiving\nproperty Health: number = 100 min 0 max 100\nmethod TakeDamage(amount: number)"),
            trait_source("TraitBurnable", "trait TraitBurnable\nrequires TraitLiving\nmethod Ignite(): boolean"),
            trait_source("TraitShiny", "trait TraitShiny\nproperty Sparkle: number = 1"),
            trait_source("TraitHealthy", "trait TraitHealthy\nproperty Health: number"),
            trait_source("TraitArmored", "trait TraitArmored\nproperty Armor: number"),
            trait_source("TraitChest", "trait TraitChest\nproperty X: number"),
            trait_source("TraitCycleA", "trait TraitCycleA\nrequires TraitCycleB"),
            trait_source("TraitCycleB", "trait TraitCycleB\nrequires TraitCycleA"),
            trait_source("TraitNeedsClass", "trait TraitNeedsClass\nrequires TraitHasArmor"),
            trait_source("TraitDouble", "trait TraitDouble\nrequires TraitHealthy\nproperty Health: number"),
            trait_source("TraitBadMember", "trait TraitBadMember\nmethod Destroy()"),
        ],
        enums: Vec::new(),
        globals: Vec::new(),
    });
    let errors = all_errors(&built);
    let at = |path: &str| -> Vec<(u32, String)> { errors.iter().filter(|(file, ..)| file == path).map(|(_, line, message)| (*line, message.clone())).collect() };
    assert_eq!(at("classes/TraitChest.trait"), [(1, String::from("TraitChest is already a class; traits and classes share names"))]);
    assert_eq!(at("classes/TraitCycleA.trait"), [(2, String::from("trait requirement cycle: TraitCycleA -> TraitCycleB -> TraitCycleA"))]);
    assert_eq!(at("classes/TraitNeedsClass.trait"), [(2, String::from("TraitNeedsClass can only require other traits; TraitHasArmor is a class"))]);
    assert_eq!(at("classes/TraitDouble.trait"), [(3, String::from("Health is already declared by trait TraitHealthy"))]);
    assert_eq!(at("classes/TraitBadMember.trait"), [(2, String::from("Destroy is already a member of every Instance; pick another method name"))]);
    assert_eq!(at("classes/TraitClash.class"), [(2, String::from("TraitDamageable and TraitHealthy both declare Health"))]);
    assert_eq!(at("classes/TraitOwnClash.class"), [(4, String::from("Health is already declared by trait TraitDamageable"))]);
    assert_eq!(at("classes/TraitParentClash.class"), [(3, String::from("Armor from trait TraitArmored is already declared as a property by TraitHasArmor"))]);
    let wrong = at("classes/TraitWrong.class");
    assert!(wrong.contains(&(2, String::from("TraitWrong can only implement traits; TraitChest is a class"))), "{wrong:?}");
    assert!(wrong.contains(&(2, String::from("TraitWrong implements TraitNowhere, but there is no classes/TraitNowhere.trait"))), "{wrong:?}");
    assert_eq!(at("classes/TraitInherits.class"), [(2, String::from("TraitInherits can't inherit TraitDamageable because it is a trait; use `implements TraitDamageable`"))]);

    let chest = built.classes.iter().find(|class| class.name == "TraitChest").unwrap();
    assert_eq!(chest.traits, ["TraitLiving", "TraitDamageable", "TraitBurnable"]);
    let properties: Vec<(&str, &str)> = chest.descriptor.properties.iter().map(|property| (property.name, property.category)).collect();
    assert_eq!(properties, [("Alive", "TraitLiving"), ("Health", "TraitDamageable"), ("Label", "TraitChest")]);
    assert!(chest.descriptor.find_property("Alive").unwrap().read_only);
    assert_eq!(chest.methods.iter().map(|method| (method.name, method.origin)).collect::<Vec<_>>(), [("TakeDamage", Some("TraitDamageable")), ("Ignite", Some("TraitBurnable")), ("Open", None)]);
    assert_eq!(chest.events[0].name, "Died");
    let big = built.classes.iter().find(|class| class.name == "TraitBigChest").unwrap();
    assert_eq!(big.traits, ["TraitShiny", "TraitLiving", "TraitDamageable", "TraitBurnable"], "a trait the parent already implements is not added twice");
    assert_eq!(big.descriptor.properties.iter().map(|property| property.name).collect::<Vec<_>>(), ["Sparkle"]);
    assert!(crate::custom::class_is_a(big.descriptor, "TraitDamageable") && crate::custom::class_is_a(big.descriptor, "TraitChest"));
}

#[test]
fn hierarchy_rules_resolve_names_and_combine_with_parents() {
    let built = build(Sources {
        classes: vec![
            source("RuleVault", "class RuleVault\nchildren [RuleCoin, Folder]\ndescendants [RuleValuable, Folder]"),
            source("RuleSafe", "class RuleSafe\ninherits RuleVault\nchildren [RuleCoin]\nparents [Model, Instance]"),
            source("RuleCoin", "class RuleCoin\nimplements RuleValuable\nparents [RuleVault, Model]"),
            source("RuleBad", "class RuleBad\nparents [Nowhere, Folder]"),
        ],
        traits: vec![trait_source("RuleValuable", "trait RuleValuable\nproperty Worth: number")],
        enums: Vec::new(),
        globals: Vec::new(),
    });
    assert_eq!(all_errors(&built), [(String::from("classes/RuleBad.class"), 2, String::from("parents: there is no class or trait named Nowhere"))]);
    let safe = built.classes.iter().find(|class| class.name == "RuleSafe").unwrap();
    let rules = &safe.descriptor.meta.custom.unwrap().rules;
    assert_eq!(rules.children, [vec!["RuleCoin", "Folder"], vec!["RuleCoin"]]);
    assert_eq!(rules.descendants, [vec!["RuleValuable", "Folder"]]);
    assert_eq!(rules.parents, [vec!["Model", "BaseInstance"]]);
}

fn global_source(path: &str, text: &str, unit: Option<&str>) -> ClassSource {
    let name = path.rsplit('/').next().and_then(|file| file.strip_suffix(".global")).unwrap_or_default().to_string();
    let stem = path.strip_suffix(".global").unwrap_or(path);
    ClassSource {
        name,
        class_path: path.to_string(),
        declaration: Ok(text.to_string()),
        unit_path: format!("{stem}/unit.luau"),
        unit: unit.map(|source| Ok(source.as_bytes().to_vec())),
        icon_path: None,
    }
}

fn warnings(built: &Built) -> Vec<(String, u32, String)> {
    built.diagnostics.iter().filter(|diagnostic| diagnostic.severity == Severity::Warning).map(|diagnostic| (diagnostic.path.clone(), diagnostic.line, diagnostic.message.clone())).collect()
}

#[test]
fn globals_build_in_mention_order_with_checked_types() {
    let built = build(Sources {
        classes: vec![source("GlobalBag", "class GlobalBag")],
        enums: vec![enum_source("classes/GlobalGrade.enum", "enum GlobalGrade\nLow\nHigh\n")],
        globals: vec![
            global_source("classes/Alpha.global", "global Alpha: { Bag: GlobalBag, Grade: EnumGlobalGrade, Settings: typeof(nil)? }", Some("return {}")),
            global_source("classes/Beta.global", "global Beta: <T>(value: T) -> { T }\ndeferred", Some("return function(value) return { value } end")),
            global_source("classes/Ui.global", "global Ui: {\n\tread Scale: number,\n\t[string]: Vector3 | CFrame | \"auto\",\n\tOpen: (self: any, name: string, ...number) -> GameBindableInput<string>,\n}", Some("return { Scale = Zed.Scale, Theme = Beta(1) }")),
            global_source("classes/Zed.global", "global Zed: { Scale: number, Bag: GlobalBag, Grade: EnumGlobalGrade }", Some("return { Scale = 1 }")),
            global_source("extensions/kit/classes/Plain.global", "global Plain", None),
        ],
        ..Sources::default()
    });
    let errors = all_errors(&built);
    assert_eq!(errors, [(String::from("classes/Alpha.global"), 1, String::from("global Alpha: typeof(...) can't be used in a global's type; write the type out (a table or function type, a class name or a type from types.d.luau)"))]);
    let names: Vec<&str> = built.globals.iter().map(|global| global.name).collect();
    assert_eq!(names, ["Beta", "Plain", "Zed", "Ui"], "Ui's unit mentions Zed and Beta, so both set up before it");
    let ui = built.globals.iter().find(|global| global.name == "Ui").unwrap();
    assert_eq!(ui.after, ["Beta", "Zed"]);
    assert_eq!(ui.type_text, "{ read Scale: number, [string]: Vector3 | CFrame | \"auto\", Open: (self: any, name: string, ...number) -> GameBindableInput<string>, }");
    assert!(built.globals.iter().find(|global| global.name == "Beta").unwrap().deferred);
    assert!(built.globals.iter().find(|global| global.name == "Plain").unwrap().unit.is_none());
    assert_eq!(warnings(&built), [(String::from("extensions/kit/classes/Plain.global"), 1, String::from("global Plain has no extensions/kit/classes/Plain/unit.luau, so it stays nil; the unit returns its value"))]);
}

#[test]
fn globals_reject_bad_names_types_and_clashes() {
    let built = build(Sources {
        classes: vec![source("GlobalShop", "class GlobalShop")],
        traits: vec![trait_source("GlobalSellable", "trait GlobalSellable")],
        globals: vec![
            global_source("classes/task.global", "global task: number", Some("return 1")),
            global_source("classes/Globals.global", "global Globals: number", Some("return 1")),
            global_source("classes/GlobalShop.global", "global GlobalShop: GlobalShop", Some("return 1")),
            global_source("classes/GlobalSellable.global", "global GlobalSellable: number", Some("return 1")),
            global_source("classes/Wrong.global", "global Right: number", Some("return 1")),
            global_source("classes/Typo.global", "global Typo: { Count: numbr, Owner: Playr? }", Some("return 1")),
            global_source("classes/Dotted.global", "global Dotted: Enum.Material", Some("return 1")),
            global_source("classes/Broken.global", "global Broken: { Count: number", Some("return 1")),
            global_source("classes/Syntax.global", "global Syntax: number number", Some("return 1")),
            global_source("classes/Sneaky.global", "global Sneaky: number) x = (1", Some("return 1")),
            global_source("classes/Twice.global", "global Twice: number", Some("return 1")),
            global_source("extensions/kit/classes/Twice.global", "global Twice: number", Some("return 1")),
            global_source("classes/Bad.global", "global Bad: number", Some("return )")),
            global_source("classes/Loop.global", "global Loop: number", Some("return Spin")),
            global_source("classes/Spin.global", "global Spin: number", Some("return Loop")),
        ],
        ..Sources::default()
    });
    let errors = all_errors(&built);
    let expect = |path: &str, line: u32, text: &str| {
        assert!(errors.iter().any(|(found, at, message)| found == path && *at == line && message.contains(text)), "{path}:{line}: {text} not in {errors:#?}");
    };
    expect("classes/task.global", 1, "task is already an engine global; pick another name");
    expect("classes/Globals.global", 1, "Globals is already an engine global");
    expect("classes/GlobalShop.global", 1, "GlobalShop is already declared in classes/GlobalShop.class; globals, classes and traits share names");
    expect("classes/GlobalSellable.global", 1, "already declared in classes/GlobalSellable.trait");
    expect("classes/Wrong.global", 1, "this file declares global Right, but its name says Wrong");
    expect("classes/Typo.global", 1, "global Typo: unknown types numbr, Playr; use built-in types");
    expect("classes/Dotted.global", 1, "Enum.Material is not a type name here; enum types are written EnumMaterial");
    expect("classes/Broken.global", 1, "this declaration never closes its brackets");
    expect("classes/Syntax.global", 1, "global Syntax: the type doesn't parse");
    expect("classes/Sneaky.global", 1, "global Sneaky: the type doesn't parse: its brackets or quotes don't match");
    expect("extensions/kit/classes/Twice.global", 1, "global Twice is already declared in classes/Twice.global");
    expect("classes/Bad/unit.luau", 1, "Expected");
    let names: Vec<&str> = built.globals.iter().map(|global| global.name).collect();
    assert_eq!(names, ["Bad", "Twice", "Loop", "Spin"]);
    let cycle: Vec<(String, String)> = warnings(&built).into_iter().map(|(path, _, message)| (path, message)).collect();
    assert_eq!(cycle.len(), 2, "{cycle:#?}");
    assert!(cycle[0].1.starts_with("Loop's unit mentions Spin and the other way round, so they set up in name order"), "{cycle:#?}");
}

#[test]
fn global_names_types_and_bytecode_strings() {
    let bytecode = crate::scripting::luau_compiler().compile("return Settings.Volume + Other").unwrap();
    let strings: Vec<&[u8]> = globals::string_constants(&bytecode);
    assert!(strings.contains(&b"Settings".as_slice()) && strings.contains(&b"Other".as_slice()) && strings.contains(&b"Volume".as_slice()), "{strings:?}");
    assert!(globals::string_constants(&[0, b'x']).is_empty());
    assert!(globals::string_constants(&[]).is_empty());
    let known: HashSet<String> = ["number", "string", "Model"].iter().map(|name| name.to_string()).collect();
    assert_eq!(globals::unknown_types("{ Items: { [string]: Model }, Count: number, Owner: Player? }", &known).unwrap(), ["Player"]);
    assert_eq!(globals::unknown_types("<K, V...>(key: K, ...V) -> (V...)", &known).unwrap(), Vec::<String>::new());
    assert_eq!(globals::unknown_types("\"a\" | 'b' | Widget<number>", &known).unwrap(), ["Widget"]);
}
