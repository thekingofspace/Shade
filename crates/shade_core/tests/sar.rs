use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use shade_core::bevy::prelude::{App, IntoScheduleConfigs, Update};
use shade_core::instance::{ClassHandle, DataModel, ModuleScript, Script, SarFolder, Variant};
use shade_core::output::{OutputLevel, OutputSink};
use shade_core::scene::{ActiveProject, ClientNetwork, SceneDirector, process_scene_switches};
use shade_core::scripting::{RuntimeConfig, ScriptRuntime, ScriptRuntimeSlot, step_scripts};
use shade_core::{ActiveGame, Instance, Project};

fn scratch(name: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("shade-sar-runtime-{name}-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(root.join("scripts")).unwrap();
    std::fs::create_dir_all(root.join("mods")).unwrap();
    root
}

fn write(root: &Path, relative: &str, contents: &[u8]) {
    let path = root.join(relative);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, contents).unwrap();
}

fn example() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/examples/sar-mod")
}

fn lines(output: &OutputSink, level: OutputLevel) -> Vec<String> {
    output.snapshot().into_iter().filter(|entry| entry.level == level).map(|entry| entry.message).collect()
}

struct Harness {
    runtime: ScriptRuntime,
    output: OutputSink,
    root: PathBuf,
    game: DataModel,
}

impl Harness {
    fn new(name: &str) -> Self {
        let root = scratch(name);
        let output = OutputSink::new();
        let game = DataModel::new(None);
        let runtime = ScriptRuntime::new(game.instance().clone(), RuntimeConfig::new(root.clone(), output.clone(), SceneDirector::default())).unwrap();
        Self { runtime, output, root, game }
    }

    fn module(&self, name: &str, source: &str) {
        let path = format!("scripts/{name}.luau");
        write(&self.root, &path, source.as_bytes());
        let module = ModuleScript::new();
        module.set_name(name).unwrap();
        module.set_source_path(path);
        module.set_parent(Some(self.game.module_service().unwrap().instance())).unwrap();
    }

    fn printed(&self) -> Vec<String> {
        lines(&self.output, OutputLevel::Info)
    }

    fn pump_until(&self, done: impl Fn(&[String]) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while !done(&self.printed()) {
            assert!(Instant::now() < deadline, "timed out; output so far: {:#?}", self.output.snapshot());
            self.runtime.step();
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn run_until(&self, source: &str, marker: &str) {
        self.runtime.execute("Test", source).unwrap();
        self.pump_until(|printed| printed.iter().any(|line| line.starts_with(marker)) || !lines(&self.output, OutputLevel::Error).is_empty());
        assert!(lines(&self.output, OutputLevel::Error).is_empty(), "errors: {:#?}", lines(&self.output, OutputLevel::Error));
    }
}

impl Drop for Harness {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn mounted_reads(file: &Path) -> usize {
    let id = shade_sar::Archive::open(file).unwrap().id().to_string();
    shade_core::sar::mounted(&id).map(|archive| archive.blob_reads()).unwrap_or(usize::MAX)
}

#[test]
fn a_cli_built_mod_loads_runs_and_reads_assets_lazily() {
    let harness = Harness::new("cli");
    let built = shade_sar::folder::build(&example()).unwrap();
    let file = harness.root.join("mods/Lanterns.sar");
    shade_sar::write(&file, &built.contents).unwrap();
    harness.module("ModApi", "return { register = function(name, parts) print('registered', name, #parts, parts[1].Name) end }");
    harness.run_until(
        r#"
        local SarService = game:GetService("SarService")
        local info = SarService:GetInfoAsync("mods/Lanterns.sar")
        print("info", info.Name, info.Version, info.EntryPoint, info.Scripts, info.Assets, info.FormatVersion)
        print("list", table.concat(SarService:ListAsync(), ","), #SarService:ListAsync("scripts"))
        local sar = SarService:LoadAsync("mods/Lanterns.sar")
        print("loaded", sar.ClassName, sar.Name, sar.Parent == SarService, #SarService:GetLoaded(), sar.Version, sar.EntryPoint == sar.Main)
        print("again", SarService:LoadAsync("mods/Lanterns.sar") == sar)
        "#,
        "again",
    );
    harness.pump_until(|printed| printed.iter().any(|line| line.starts_with("Lanterns 1.0.0 placed")));
    let mut printed = harness.printed();
    printed.sort();
    assert_eq!(
        printed,
        [
            "Lanterns 1.0.0 placed 3 lantern(s)",
            "again true",
            "info Lanterns 1.0.0 Main 2 2 1",
            "list mods/Lanterns.sar 0",
            "loaded SarFolder Lanterns true 1 1.0.0 true",
            "registered Lanterns 3 Lantern1",
        ]
    );
    assert_eq!(mounted_reads(&file), 4);
    harness.run_until(
        r#"
        local sar = game:GetService("SarService"):GetLoaded()[1]
        local icon = sar.Assets.Icon.Asset
        local bytes = game:GetService("AssetService"):ReadAsync(icon.Path)
        print("icon", icon.Path:sub(1, 5), icon.Name, #bytes, workspace:FindFirstChild("Lantern3") ~= nil)
        "#,
        "icon",
    );
    assert_eq!(harness.printed().last().unwrap(), "icon .sar/ lantern 75 true");
    assert_eq!(mounted_reads(&file), 5);
}

#[test]
fn a_studio_export_loads_with_scoped_assets_and_shared_modules() {
    let harness = Harness::new("studio");
    harness.module("Shared", "return { greet = function() return 'shared hello' end }");
    write(&harness.root, "assets/ui/badge.png", b"game");
    write(&harness.root, "mod-assets/ui/badge.png", &[9u8; 64]);
    write(
        &harness.root,
        "scripts/Main/Badges/Start.script.luau",
        br#"local Award = require(script.Parent.Award)
local Shared = require(game:GetService("GameModuleService").Shared)
local AssetService = game:GetService("AssetService")
local scoped = AssetService:GetAsset("ui/badge.png")
print("start", Award.give(), Shared.greet(), scoped.Path == script.Parent.Badge.Asset.Path, #AssetService:ReadAsync("ui/badge.png"))"#,
    );
    write(&harness.root, "scripts/Main/Badges/Award.luau", b"return { give = function() return 'award' end }");
    let folder = SarFolder::new();
    folder.set_name("Badges").unwrap();
    let start = Script::new();
    start.set_name("Start").unwrap();
    start.set_source_path("scripts/Main/Badges/Start.script.luau");
    start.set_parent(Some(folder.instance())).unwrap();
    let award = ModuleScript::new();
    award.set_name("Award").unwrap();
    award.set_source_path("scripts/Main/Badges/Award.luau");
    award.set_parent(Some(folder.instance())).unwrap();
    let badge = shade_core::instance::AssetReference::new();
    badge.set_name("Badge").unwrap();
    badge.set_property("Asset", Variant::String(String::from("ui/badge.png"))).unwrap();
    badge.set_parent(Some(folder.instance())).unwrap();
    folder.set_property("EntryPoint", Variant::Instance(Some(start.instance().clone()))).unwrap();
    let root = harness.root.clone();
    let exported = shade_core::sar::export(
        folder.instance(),
        &|path| std::fs::read_to_string(root.join(path)).ok(),
        &|path| std::fs::read(root.join("mod-assets").join(path)).ok(),
    )
    .unwrap();
    assert!(exported.warnings.is_empty() && exported.missing.is_empty());
    let file = harness.root.join("Badges.sar");
    std::fs::write(&file, &exported.bytes).unwrap();
    harness.run_until(
        &format!(
            r#"
            local sar = game:GetService("SarService"):LoadAsync("{}")
            local AssetService = game:GetService("AssetService")
            print("game", AssetService:GetAsset("ui/badge.png").Path, #AssetService:ReadAsync("ui/badge.png"), sar.Badge.Asset.Path:sub(1, 5))
            "#,
            file.to_string_lossy().replace('\\', "/")
        ),
        "game",
    );
    harness.pump_until(|printed| printed.iter().any(|line| line.starts_with("start")));
    let mut printed = harness.printed();
    printed.sort();
    assert_eq!(printed, ["game ui/badge.png 4 .sar/", "start award shared hello true 64"]);
}

fn hand_built(root: &Path, name: &str, version: u8, entry_source: &str, with_entry: bool) -> PathBuf {
    let entry = if with_entry { r#","properties":{"EntryPoint":{"type":"Instance","value":"00000000-0000-4000-8000-000000000002"}}"# } else { "" };
    let tree = format!(
        r#"{{"class":"SarFolder","uuid":"00000000-0000-4000-8000-000000000001","name":"{name}"{entry},"children":[{{"class":"Script","uuid":"00000000-0000-4000-8000-000000000002","name":"Main","properties":{{"SourcePath":{{"type":"String","value":"Main.script.luau"}}}}}}]}}"#
    );
    let contents = shade_sar::Contents {
        manifest: shade_sar::Manifest { name: name.to_string(), ..Default::default() },
        tree: tree.into_bytes(),
        scripts: BTreeMap::from([(String::from("Main.script.luau"), entry_source.as_bytes().to_vec())]),
        assets: BTreeMap::new(),
    };
    let mut bytes = shade_sar::encode(&contents).unwrap();
    bytes[4] = version;
    let file = root.join(format!("mods/{name}.sar"));
    std::fs::write(&file, bytes).unwrap();
    file
}

#[test]
fn loading_errors_are_clear() {
    let harness = Harness::new("errors");
    write(&harness.root, "mods/plain.txt", b"just some text, definitely not an archive");
    hand_built(&harness.root, "Future", 7, "print('x')", true);
    hand_built(&harness.root, "Broken", 1, "local = ", true);
    hand_built(&harness.root, "Headless", 1, "print('x')", false);
    harness.run_until(
        r#"
        local SarService = game:GetService("SarService")
        for _, path in { "mods/missing.sar", "mods/plain.txt", "mods/Future.sar", "mods/Broken.sar", "mods/Headless.sar", "" } do
            local ok, message = pcall(function() return SarService:LoadAsync(path) end)
            print("load", ok, message)
        end
        print("keep", pcall(function() game:GetService("MemoryService"):KeepSAR(workspace) end))
        print("unload", pcall(function() SarService:Unload(workspace) end))
        print("done")
        "#,
        "done",
    );
    let printed = harness.printed();
    let expect = [
        ("load false", "SarService:LoadAsync: could not open"),
        ("load false", "plain.txt is not a SAR file"),
        ("load false", "uses SAR format version 7, but this build reads up to version 1"),
        ("load false", "SarService:LoadAsync: Broken's entry point Main does not compile: Main.script.luau:"),
        ("load false", "has no entry point: its SarFolder's EntryPoint is empty"),
        ("load false", "SarService:LoadAsync: expected a path to a .sar file"),
        ("keep false", "MemoryService:KeepSAR expects a SarFolder loaded with SarService:LoadAsync, got Workspace (Workspace)"),
        ("unload false", "SarService:Unload expects a SarFolder loaded with SarService:LoadAsync"),
    ];
    assert_eq!(printed.len(), expect.len() + 1, "{printed:#?}");
    for (line, (start, fragment)) in printed.iter().zip(expect) {
        assert!(line.starts_with(start) && line.contains(fragment), "{line:?} should start with {start:?} and contain {fragment:?}");
    }
    assert!(shade_core::sar::loaded(harness.game.instance()).is_empty());
}

fn simple_mod(root: &Path, name: &str) -> PathBuf {
    let tree = format!(
        r#"{{"class":"SarFolder","uuid":"00000000-0000-4000-8000-0000000000a1","name":"{name}","properties":{{"EntryPoint":{{"type":"Instance","value":"00000000-0000-4000-8000-0000000000a2"}}}},"children":[{{"class":"Script","uuid":"00000000-0000-4000-8000-0000000000a2","name":"Main","properties":{{"SourcePath":{{"type":"String","value":"Main.script.luau"}}}}}}]}}"#
    );
    let source = format!("print('{name} started in', game:GetService('SceneService'):GetCurrentScene())");
    let contents = shade_sar::Contents {
        manifest: shade_sar::Manifest { name: name.to_string(), entry_point: vec![String::from("Main")], ..Default::default() },
        tree: tree.into_bytes(),
        scripts: BTreeMap::from([(String::from("Main.script.luau"), source.into_bytes())]),
        assets: BTreeMap::new(),
    };
    let file = root.join(format!("mods/{name}.sar"));
    shade_sar::write(&file, &contents).unwrap();
    file
}

struct Game {
    app: App,
    output: OutputSink,
}

impl Game {
    fn runtime(&self) -> &ScriptRuntime {
        self.app.world().resource::<ScriptRuntimeSlot>().0.as_ref().expect("a scene is running")
    }

    fn active(&self) -> Option<Instance> {
        self.app.world().resource::<ActiveGame>().0.clone()
    }

    fn pump_until(&mut self, done: impl Fn(&Game) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(15);
        while !done(self) {
            assert!(Instant::now() < deadline, "timed out; output so far: {:#?}", self.output.snapshot());
            self.app.update();
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(lines(&self.output, OutputLevel::Error).is_empty(), "errors: {:#?}", lines(&self.output, OutputLevel::Error));
    }

    fn printed(&self, prefix: &str) -> usize {
        lines(&self.output, OutputLevel::Info).iter().filter(|line| line.starts_with(prefix)).count()
    }

    fn run(&mut self, source: &str, marker: &str) {
        let before = self.printed(marker);
        self.runtime().execute("Test", source).unwrap();
        self.pump_until(|game| game.printed(marker) > before);
    }
}

#[test]
fn scene_switches_destroy_loaded_sars_and_reattach_kept_ones() {
    let root = scratch("scenes");
    let project = Project::create(root.join("game"), "Mods").unwrap();
    project.create_scene("Other").unwrap();
    std::fs::create_dir_all(root.join("game/mods")).unwrap();
    let kept_file = simple_mod(&root.join("game"), "Kept");
    let temporary_file = simple_mod(&root.join("game"), "Temporary");
    let kept_id = shade_sar::Archive::open(&kept_file).unwrap().id().to_string();
    let temporary_id = shade_sar::Archive::open(&temporary_file).unwrap().id().to_string();
    let director = SceneDirector::default();
    director.set_catalog(vec![String::from("Main"), String::from("Other")]);
    let output = OutputSink::new();
    let mut app = App::new();
    app.insert_resource(director.clone())
        .insert_resource(ActiveProject::new(project).unwrap())
        .insert_resource(ClientNetwork::default())
        .insert_resource(output.clone())
        .insert_resource(ScriptRuntimeSlot::default())
        .insert_resource(ActiveGame::default())
        .add_systems(Update, (process_scene_switches, step_scripts).chain());
    let mut game = Game { app, output };
    director.request_switch("Main").unwrap();
    game.pump_until(|game| game.app.world().resource::<ScriptRuntimeSlot>().0.is_some());
    game.run(
        r#"
        local SarService = game:GetService("SarService")
        local memory = game:GetService("MemoryService")
        local kept = SarService:LoadAsync("mods/Kept.sar")
        local temporary = SarService:LoadAsync("mods/Temporary.sar")
        memory:KeepSAR(kept)
        memory:KeepSAR(kept)
        print("kept", memory:IsSARKept(kept), memory:IsSARKept(temporary), #memory:GetKeptSARs(), #SarService:GetLoaded())
        "#,
        "kept",
    );
    game.pump_until(|game| game.printed("Kept started in Main") == 1 && game.printed("Temporary started in Main") == 1);
    assert_eq!(game.printed("kept true false 1 2"), 1);
    let main = game.active().unwrap();
    let old: Vec<Instance> = shade_core::sar::loaded(&main).into_iter().map(|(folder, _)| folder).collect();
    assert_eq!(old.len(), 2);
    game.runtime().execute("Switch", "game:GetService('SceneService'):SwitchSceneAsync('Other')").unwrap();
    game.pump_until(|game| game.printed("Kept started in Other") == 1);
    let other = game.active().unwrap();
    assert_ne!(other, main);
    assert!(old.iter().all(Instance::is_destroyed));
    let names: Vec<String> = shade_core::sar::loaded(&other).into_iter().map(|(folder, _)| folder.name()).collect();
    assert_eq!(names, ["Kept"]);
    assert!(shade_core::sar::mounted(&temporary_id).is_none());
    assert!(shade_core::sar::mounted(&kept_id).is_some());
    assert_eq!(game.printed("Temporary started"), 1);
    game.run(
        r#"
        local SarService = game:GetService("SarService")
        local memory = game:GetService("MemoryService")
        local kept = SarService:LoadAsync("mods/Kept.sar")
        print("again", kept == memory:GetKeptSARs()[1], memory:ReleaseSAR(kept), memory:ReleaseSAR(kept), #memory:GetKeptSARs())
        "#,
        "again",
    );
    assert_eq!(game.printed("again true true false 0"), 1);
    assert_eq!(game.printed("Kept started in Other"), 1);
    game.runtime().execute("Switch", "game:GetService('SceneService'):SwitchSceneAsync('Main')").unwrap();
    game.pump_until(|game| game.active().is_some_and(|active| active != other) && game.app.world().resource::<ScriptRuntimeSlot>().0.is_some());
    game.app.update();
    let back = game.active().unwrap();
    assert!(shade_core::sar::loaded(&back).is_empty());
    assert!(shade_core::sar::mounted(&kept_id).is_none());
    assert_eq!(game.printed("Kept started"), 2);
    drop(game);
    let _ = std::fs::remove_dir_all(&root);
}
