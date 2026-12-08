use std::collections::BTreeMap;

use super::*;
use crate::instance::{ClassHandle, Folder, ModuleScript, Part, Script};

fn scratch(name: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("shade-core-sar-{name}-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&root).unwrap();
    root
}

fn sample(root: &Path) -> PathBuf {
    let file = root.join("sample.sar");
    let contents = shade_sar::Contents {
        manifest: Manifest { name: String::from("Sample"), ..Manifest::default() },
        tree: br#"{"class":"SarFolder","uuid":"00000000-0000-4000-8000-000000000001","name":"Sample"}"#.to_vec(),
        scripts: BTreeMap::from([(String::from("scripts/Main.script.luau"), b"print('main')".to_vec())]),
        assets: BTreeMap::from([
            (String::from("shaders/glow.shad"), br#"{"nodes":[{"path":"textures/a.png"},{"path":"missing.png"},{"path":'textures/a.png#Body'}]}"#.to_vec()),
            (String::from("textures/a.png"), vec![1, 2, 3]),
        ]),
    };
    shade_sar::write(&file, &contents).unwrap();
    file
}

#[test]
fn mounted_archives_answer_virtual_paths_lazily() {
    let root = scratch("virtual");
    let file = sample(&root);
    let archive = open(&file).unwrap();
    let id = archive.id().to_string();
    assert_eq!(archive.blob_reads(), 0);
    assert!(Arc::ptr_eq(&archive, &open(&file).unwrap()));
    let assets = root.join("game").join(crate::project::ASSETS_DIR);
    let mounted_asset = |path: &str| assets.join(MOUNT_DIR).join(&id).join(path);
    assert_eq!(crate::pack::read(&mounted_asset("textures/a.png")).unwrap(), [1, 2, 3]);
    assert_eq!(archive.blob_reads(), 1);
    let shader = String::from_utf8(crate::pack::read(&mounted_asset("shaders/glow.shad")).unwrap()).unwrap();
    assert!(shader.contains(&format!("\"path\":\".sar/{id}/textures/a.png\"")), "{shader}");
    assert!(shader.contains("\"path\":\"missing.png\""), "{shader}");
    assert!(shader.contains(&format!("'.sar/{id}/textures/a.png#Body'")), "{shader}");
    assert!(crate::pack::exists(&mounted_asset("textures")));
    assert!(crate::pack::exists(&mounted_asset("textures/a.png")));
    assert!(!crate::pack::exists(&mounted_asset("textures/b.png")));
    let script = root.join("game").join(MOUNT_DIR).join(&id).join(SCRIPTS_DIR).join("scripts/Main.script.luau");
    assert_eq!(crate::pack::read(&script).unwrap(), b"print('main')");
    assert!(crate::pack::read(&mounted_asset("../escape.png")).is_err());
    let vfs = crate::vfs::Vfs::empty(&assets);
    let entry = vfs.find(&format!(".sar/{id}/textures/a.png")).unwrap();
    assert_eq!((entry.name.as_str(), entry.extension.as_str(), entry.is_dir), ("a", "png", false));
    assert_eq!(entry.parent, format!(".sar/{id}/textures"));
    assert!(vfs.find(&format!(".sar/{id}/textures")).unwrap().is_dir);
    assert!(vfs.find(&format!(".sar/{id}/nothing.png")).is_none());
    assert_eq!(scoped_asset(&archive.script_path("scripts/Main.script.luau"), "textures/a.png"), Some(format!(".sar/{id}/textures/a.png")));
    assert_eq!(scoped_asset(&archive.script_path("scripts/Main.script.luau"), "textures/other.png"), None);
    assert_eq!(scoped_asset("scripts/Game.script.luau", "textures/a.png"), None);
    drop(archive);
    assert!(mounted(&id).is_none());
    assert!(crate::pack::read(&mounted_asset("textures/a.png")).is_err());
    assert!(vfs.find(&format!(".sar/{id}/textures/a.png")).is_none());
    let _ = std::fs::remove_dir_all(&root);
}

fn script(name: &str, path: &str, parent: &Instance) -> Script {
    let script = Script::new();
    script.set_name(name).unwrap();
    script.set_source_path(path);
    script.set_parent(Some(parent)).unwrap();
    script
}

#[test]
fn studio_exports_validate_and_instantiate() {
    let root = scratch("export");
    let folder = SarFolder::new();
    folder.set_name("Badges").unwrap();
    folder.update(|state| {
        state.version = String::from("0.3.0");
        state.author = String::from("tester");
    });
    let sources = std::collections::HashMap::from([
        ("scripts/Main/Badges/Start.script.luau", String::from("local Award = require(script.Parent.Award)\nprint(Award.give())")),
        ("scripts/Main/Badges/Award.luau", String::from("return { give = function() return AssetService:GetAsset('ui/badge.png') end }")),
        ("scripts/Main/Broken.script.luau", String::from("local = ")),
    ]);
    let read_script = |path: &str| sources.get(path).cloned();
    let files = std::collections::HashMap::from([("ui/badge.png", vec![9u8; 64]), ("ui/frame.png", vec![8u8; 16])]);
    let read_asset = |path: &str| files.get(path).cloned();
    assert!(export(folder.instance(), &read_script, &read_asset).unwrap_err().contains("has no EntryPoint"));
    let outside = script("Outside", "scripts/Main/Outside.script.luau", Folder::new().instance());
    folder.set_property("EntryPoint", Variant::Instance(Some(outside.instance().clone()))).unwrap();
    assert!(export(folder.instance(), &read_script, &read_asset).unwrap_err().contains("is outside the SarFolder"));
    let start = script("Start", "scripts/Main/Badges/Start.script.luau", folder.instance());
    let module = ModuleScript::new();
    module.set_name("Award").unwrap();
    module.set_source_path("scripts/Main/Badges/Award.luau");
    module.set_parent(Some(folder.instance())).unwrap();
    folder.set_property("EntryPoint", Variant::Instance(Some(start.instance().clone()))).unwrap();
    start.set_property("Enabled", Variant::Bool(false)).unwrap();
    assert!(export(folder.instance(), &read_script, &read_asset).unwrap_err().contains("is disabled"));
    start.set_property("Enabled", Variant::Bool(true)).unwrap();
    let reference = crate::instance::AssetReference::new();
    reference.set_name("Frame").unwrap();
    reference.set_property("Asset", Variant::String(String::from("ui/frame.png"))).unwrap();
    reference.set_parent(Some(folder.instance())).unwrap();
    let anchor = Part::new();
    let weld = Instance::new("Weld").unwrap();
    weld.set_property("Part0", Variant::Instance(Some(anchor.instance().clone()))).unwrap();
    weld.set_parent(Some(folder.instance())).unwrap();
    let exported = export(folder.instance(), &read_script, &read_asset).unwrap();
    assert_eq!(exported.manifest.entry_point, ["Start"]);
    assert_eq!(exported.manifest.writer, WRITER);
    assert_eq!((exported.scripts, exported.assets), (2, 2));
    assert_eq!(exported.warnings.len(), 1);
    assert!(exported.warnings[0].contains("Weld.Part0 points at Part"), "{:?}", exported.warnings);
    let file = root.join("Badges.sar");
    std::fs::write(&file, &exported.bytes).unwrap();
    let prepared = prepare(&file).unwrap();
    let id = prepared.archive.id().to_string();
    assert_eq!(prepared.folder.class_name(), "SarFolder");
    assert!(!prepared.folder.archivable());
    assert_eq!(prepared.entry.name(), "Start");
    assert_eq!(prepared.entry.get_property("SourcePath").unwrap(), Variant::String(format!(".sar/{id}/.scripts/scripts/Main/Badges/Start.script.luau")));
    let frame = prepared.folder.find_first_child("Frame", false).unwrap();
    assert_eq!(frame.get_property("Asset").unwrap(), Variant::String(format!(".sar/{id}/ui/frame.png")));
    assert_eq!(prepared.archive.chunks().len(), 2);
    assert_eq!(prepared.archive.blob_reads(), 3);
    let game = crate::instance::DataModel::new(None);
    let service_instance = super::service(game.instance()).unwrap();
    let (attached, fresh) = attach(&service_instance, prepared, false).unwrap();
    assert!(fresh);
    let (again, fresh) = attach(&service_instance, prepare(&file).unwrap(), false).unwrap();
    assert!(!fresh && again == attached);
    assert_eq!(loaded(game.instance()).len(), 1);
    scene_ended(game.instance());
    assert!(attached.is_destroyed());
    assert!(archive_of(&attached).is_none());
    assert!(mounted(&id).is_none());
    let broken = script("Broken", "scripts/Main/Broken.script.luau", folder.instance());
    folder.set_property("EntryPoint", Variant::Instance(Some(broken.instance().clone()))).unwrap();
    let exported = export(folder.instance(), &read_script, &read_asset).unwrap();
    std::fs::write(&file, &exported.bytes).unwrap();
    let error = prepare(&file).map(|_| ()).unwrap_err();
    assert!(error.contains("Badges's entry point Broken does not compile"), "{error}");
    let _ = std::fs::remove_dir_all(&root);
}
