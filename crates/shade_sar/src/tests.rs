use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use super::*;
use crate::folder::{Diagnostic, build, scaffold};

fn scratch(name: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("shade-sar-{name}-{}-{:x}", std::process::id(), fnv64(name.as_bytes(), FNV_OFFSET)));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    root
}

fn write(root: &Path, relative: &str, contents: &[u8]) {
    let path = root.join(relative);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, contents).unwrap();
}

fn contents() -> Contents {
    Contents {
        manifest: Manifest { name: String::from("Lamps"), version: String::from("1.0.0"), entry_point: vec![String::from("Main")], ..Manifest::default() },
        tree: br#"{"class":"SarFolder","uuid":"00000000-0000-4000-8000-000000000001","name":"Lamps"}"#.to_vec(),
        scripts: BTreeMap::from([(String::from("Main.script.luau"), b"print('lamps')".to_vec())]),
        assets: BTreeMap::from([
            (String::from("textures/glow.png"), vec![7u8; 9000]),
            (String::from("data/noise.bin"), (0..4096u32).map(|value| (value.wrapping_mul(2654435761) >> 13) as u8).collect()),
        ]),
    }
}

#[test]
fn archives_round_trip_and_read_lazily() {
    let root = scratch("round-trip");
    let file = root.join("Lamps.sar");
    let size = super::write(&file, &contents()).unwrap();
    assert_eq!(std::fs::metadata(&file).unwrap().len() as usize, size);
    let archive = Archive::open(&file).unwrap();
    assert_eq!(archive.blob_reads(), 0);
    assert_eq!(archive.manifest().name, "Lamps");
    assert_eq!(archive.manifest().format_version, FORMAT_VERSION);
    assert_eq!(archive.scripts().collect::<Vec<_>>(), ["Main.script.luau"]);
    assert_eq!(archive.assets().collect::<Vec<_>>(), ["data/noise.bin", "textures/glow.png"]);
    assert!(archive.has_asset_folder("textures") && !archive.has_asset_folder("text"));
    assert_eq!(archive.read_asset("textures/glow.png").unwrap(), vec![7u8; 9000]);
    assert_eq!(archive.blob_reads(), 1);
    assert_eq!(archive.read_asset("data/noise.bin").unwrap(), contents().assets["data/noise.bin"]);
    assert_eq!(archive.read_script("Main.script.luau").unwrap(), b"print('lamps')");
    assert!(archive.read_tree().unwrap().starts_with(b"{\"class\":\"SarFolder\""));
    assert_eq!(archive.blob_reads(), 4);
    assert_eq!(archive.read_asset("missing.png").unwrap_err().kind(), std::io::ErrorKind::NotFound);
    let entries = archive.entries();
    assert_eq!(entries.len(), 4);
    assert!(entries.iter().any(|entry| entry.path == "textures/glow.png" && entry.stored < entry.size));
    assert_eq!(Archive::open(&file).unwrap().id(), archive.id());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_truncated_file_still_opens_its_index() {
    let root = scratch("truncated");
    let bytes = encode(&contents()).unwrap();
    let index_length = u32::from_le_bytes(bytes[8..12].try_into().unwrap()) as usize;
    let file = root.join("cut.sar");
    std::fs::write(&file, &bytes[..HEADER_LEN + index_length]).unwrap();
    let archive = Archive::open(&file).unwrap();
    assert_eq!(archive.assets().count(), 2);
    let error = archive.read_asset("textures/glow.png").unwrap_err().to_string();
    assert!(error.contains("cut short"), "{error}");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn bad_files_explain_themselves() {
    let root = scratch("bad");
    let mut bytes = encode(&contents()).unwrap();
    let file = root.join("bad.sar");
    std::fs::write(&file, b"nope").unwrap();
    assert!(Archive::open(&file).unwrap_err().contains("not a SAR file"));
    std::fs::write(&file, b"PK\x03\x04 this is a zip, not a sar").unwrap();
    assert!(Archive::open(&file).unwrap_err().ends_with("is not a SAR file"));
    bytes[4] = 9;
    std::fs::write(&file, &bytes).unwrap();
    let newer = Archive::open(&file).unwrap_err();
    assert!(newer.contains("format version 9") && newer.contains("reads up to version 1"), "{newer}");
    bytes[4] = 1;
    bytes[HEADER_LEN + 3] ^= 0xff;
    std::fs::write(&file, &bytes).unwrap();
    assert!(Archive::open(&file).unwrap_err().contains("checksum"));
    let mut unsafe_assets = contents();
    unsafe_assets.assets.insert(String::from("../escape.png"), vec![1]);
    assert!(encode(&unsafe_assets).unwrap_err().contains("unsafe asset path"));
    assert!(Archive::open(&root.join("missing.sar")).unwrap_err().starts_with("could not open"));
    let _ = std::fs::remove_dir_all(&root);
}

fn errors_of(folder: &Path) -> Vec<String> {
    match build(folder) {
        Ok(_) => Vec::new(),
        Err(errors) => errors.iter().map(Diagnostic::to_string).collect(),
    }
}

#[test]
fn scaffolded_folders_build() {
    let root = scratch("scaffold");
    let folder = scaffold(&root, "Hello Mod").unwrap();
    assert!(scaffold(&root, "Hello Mod").unwrap_err().contains("isn't empty"));
    let built = build(&folder).unwrap();
    assert!(built.warnings.is_empty());
    assert_eq!(built.contents.manifest.name, "Hello Mod");
    assert_eq!(built.contents.manifest.entry_point, ["Main"]);
    assert_eq!(built.contents.manifest.writer, "shade-sar");
    assert_eq!(built.contents.scripts.keys().collect::<Vec<_>>(), ["Main.script.luau", "lib/Greeting.luau"]);
    assert_eq!(built.instances, 4);
    let tree: serde_json::Value = serde_json::from_slice(&built.contents.tree).unwrap();
    assert_eq!(tree["class"], "SarFolder");
    let main = tree["children"].as_array().unwrap().iter().find(|child| child["name"] == "Main").unwrap();
    assert_eq!(tree["properties"]["EntryPoint"]["value"], main["uuid"]);
    assert_eq!(main["properties"]["SourcePath"]["value"], "Main.script.luau");
    let again = build(&folder).unwrap();
    assert_eq!(encode(&again.contents).unwrap(), encode(&built.contents).unwrap());
    assert_eq!(folder::file_name("Hello Mod"), "Hello Mod.sar");
    assert_eq!(folder::file_name("a/b"), "a_b.sar");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn folders_map_to_instances() {
    let root = scratch("layout");
    write(&root, "sar.json", br#"{ "name": "Shop", "version": "2.0", "entry": "Start", "references": { "Icons/Coin": "ui/coin.png" } }"#);
    write(&root, "Start/init.script.luau", b"print('start')");
    write(&root, "Start/Helper.luau", b"return {}");
    write(&root, "Items/Catalog/init.luau", b"return { 'sword' }");
    write(&root, "Items/Catalog/Prices.luau", b"return {}");
    write(&root, "Items/Empty/.keep", b"");
    write(&root, "Models/Stand.shademodel", br#"{"class":"Model","uuid":"6f0c1a52-8c55-4c55-9a8e-6a4d2f10aa01","name":"Old","properties":{"PrimaryPart":{"type":"Instance","value":"6f0c1a52-8c55-4c55-9a8e-6a4d2f10aa02"}},"children":[{"class":"Part","uuid":"6f0c1a52-8c55-4c55-9a8e-6a4d2f10aa02","name":"Base"}]}"#);
    write(&root, "assets/ui/coin.png", b"coin");
    write(&root, "assets/.hidden", b"skip");
    write(&root, "README.md", b"docs");
    write(&root, "Shop.sar", b"old build");
    let built = build(&root).unwrap();
    assert_eq!(built.contents.assets.keys().collect::<Vec<_>>(), ["ui/coin.png"]);
    assert_eq!(built.contents.manifest.entry_point, ["Start"]);
    let tree: serde_json::Value = serde_json::from_slice(&built.contents.tree).unwrap();
    let child = |node: &serde_json::Value, name: &str| node["children"].as_array().unwrap().iter().find(|child| child["name"] == name).cloned().unwrap();
    let start = child(&tree, "Start");
    assert_eq!(start["class"], "Script");
    assert_eq!(start["properties"]["SourcePath"]["value"], "Start/init.script.luau");
    assert_eq!(child(&start, "Helper")["class"], "ModuleScript");
    let catalog = child(&child(&tree, "Items"), "Catalog");
    assert_eq!(catalog["class"], "ModuleScript");
    assert_eq!(child(&catalog, "Prices")["properties"]["SourcePath"]["value"], "Items/Catalog/Prices.luau");
    assert_eq!(child(&child(&tree, "Items"), "Empty")["class"], "Folder");
    let stand = child(&child(&tree, "Models"), "Stand");
    assert_eq!(stand["class"], "Model");
    assert_ne!(stand["uuid"], "6f0c1a52-8c55-4c55-9a8e-6a4d2f10aa01");
    assert_eq!(stand["properties"]["PrimaryPart"]["value"], child(&stand, "Base")["uuid"]);
    let coin = child(&child(&tree, "Icons"), "Coin");
    assert_eq!(coin["class"], "AssetReference");
    assert_eq!(coin["properties"]["Asset"]["value"], "ui/coin.png");
    assert_eq!(tree["properties"]["EntryPoint"]["value"], start["uuid"]);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn mistakes_point_at_files_and_lines() {
    let root = scratch("mistakes");
    assert_eq!(errors_of(&root), ["sar.json: missing: every mod folder needs a sar.json manifest (shade-sar new makes one)"]);
    write(&root, "sar.json", b"{\n  \"name\": \"Broken\",\n  \"entry\": \"Main.script.luau\",\n  \"extra\": 1\n}");
    let errors = errors_of(&root);
    assert_eq!(errors.len(), 1);
    assert!(errors[0].starts_with("sar.json:4: unknown field `extra`"), "{errors:?}");
    write(&root, "sar.json", b"{\n  \"name\": \"Broken\",\n  \"entry\": \"Main.script.luau\",\n  \"references\": {\n    \"Logo\": \"ui/missing.png\"\n  }\n}");
    write(&root, "Tool.luau", b"return {}");
    write(&root, "Tool/init.luau", b"return {}");
    write(&root, "notes.txt", b"hi");
    write(&root, "Admin.Server.luau", b"print(1)");
    write(&root, "Bad.shademodel", b"{\n  \"class\": \"Model\",\n  oops\n}");
    let errors = errors_of(&root);
    let expect = [
        "Admin.Server.luau: ServerScripts can't be built by shade-sar",
        "Bad.shademodel:3: key must be a string",
        "Tool.luau: another file or folder next to it is also named \"Tool\"",
        "notes.txt: unknown file",
        "sar.json:3: \"entry\" Main.script.luau was not found",
        "sar.json:5: reference Logo: ui/missing.png is not a file in assets/",
    ];
    assert_eq!(errors.len(), expect.len(), "{errors:#?}");
    for (error, expected) in errors.iter().zip(expect) {
        assert!(error.starts_with(expected), "{error} should start with {expected}");
    }
    write(&root, "sar.json", b"{ \"name\": \"Broken\", \"entry\": \"Tool.luau\" }");
    assert!(errors_of(&root).iter().any(|error| error.contains("is a ModuleScript; the entry point must be a Script")));
    let _ = std::fs::remove_dir_all(&root);
}
