use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use shade_core::custom::{self, Severity};
use shade_core::instance::{ClassHandle, DataModel, Instance, ModuleScript, Script};
use shade_core::output::{OutputLevel, OutputSink};
use shade_core::scene::SceneDirector;
use shade_core::scripting::{PersistentGlobals, RuntimeConfig, ScriptRuntime};

static LOCK: Mutex<()> = Mutex::new(());

struct Project {
    root: PathBuf,
}

impl Project {
    fn new(files: &[(&str, &str)]) -> Self {
        let root = std::env::temp_dir().join(format!("shade-globals-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(root.join("scripts")).unwrap();
        let project = Self { root };
        for (relative, contents) in files {
            project.write(relative, contents.as_bytes());
        }
        project
    }

    fn write(&self, relative: &str, contents: &[u8]) {
        let path = self.root.join(relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, contents).unwrap();
    }

    fn install(&self) {
        let diagnostics = custom::load_project(&self.root);
        let errors: Vec<String> = diagnostics.iter().filter(|diagnostic| diagnostic.severity == Severity::Error).map(|diagnostic| diagnostic.text()).collect();
        assert!(errors.is_empty(), "{errors:#?}");
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        custom::clear();
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

struct Run {
    runtime: ScriptRuntime,
    output: OutputSink,
}

impl Run {
    fn new(project: &Project, game: DataModel, output: &OutputSink) -> Self {
        let scenes = SceneDirector::default();
        let config = RuntimeConfig::new(project.root.clone(), output.clone(), scenes).with_persistent(Some(PersistentGlobals::default()));
        let runtime = ScriptRuntime::new(game.instance().clone(), config).unwrap();
        Self { runtime, output: output.clone() }
    }

    fn exec(&self, source: &str) {
        self.runtime.execute("Test", source).unwrap();
    }

    fn lines(&self, level: OutputLevel) -> Vec<String> {
        self.output.snapshot().into_iter().filter(|entry| entry.level == level).map(|entry| entry.message).collect()
    }

    fn printed(&self) -> Vec<String> {
        self.lines(OutputLevel::Info)
    }

    fn pump_until(&self, done: impl Fn(&Run) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while !done(self) {
            assert!(Instant::now() < deadline, "timed out; output so far: {:#?}", self.output.snapshot());
            self.runtime.step();
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn expect(&self, count: usize) -> Vec<String> {
        self.pump_until(|run| run.printed().len() >= count || !run.lines(OutputLevel::Error).is_empty());
        assert!(self.lines(OutputLevel::Error).is_empty(), "errors: {:#?}", self.lines(OutputLevel::Error));
        self.printed()
    }
}

fn module(game: &DataModel, name: &str) -> ModuleScript {
    let module = ModuleScript::new();
    module.set_name(name).unwrap();
    module.set_source_path(format!("scripts/{name}.luau"));
    module.set_parent(Some(game.module_service().unwrap().instance())).unwrap();
    module
}

fn script(game: &DataModel, name: &str) -> Script {
    let script = Script::new();
    script.set_name(name).unwrap();
    script.set_source_path(format!("scripts/{name}.luau"));
    script.set_parent(Some(game.script_service().unwrap().instance())).unwrap();
    script
}

fn bytecode(source: &str) -> Vec<u8> {
    shade_core::scripting::compile_bytecode(source.as_bytes()).unwrap()
}

const UTIL: &str = r#"
local loads = 0
local Util = {}

function Util.Loads()
	return loads
end

function Util.Volume()
	return Settings.Volume
end

loads += 1
print("Util loaded")
return Util
"#;

const GAUGE_UNIT: &str = r#"
local Util = require("Util")

function class.Registered()
	class.Data.Loads = Util.Loads()
end

function class.Constructed(self)
	self.Volume = if Settings then Settings.Volume else -1
end

function class.Info(self)
	return `{self.Volume} {class.Data.Loads}`
end
"#;

const MAIN: &str = r#"
local Util = require(game.GameModuleService.Util)
print("main", Settings.Volume, Settings.Loads, Hud.Volume, Hud.Item.ClassName, Util.Loads(), Util.Volume())
print("gauge", workspace.Gauge:Info(), workspace.Gauge.Volume)
print("internal", (pcall(Instance.new, "Token")))
"#;

#[test]
fn globals_and_units_set_up_before_scripts_and_share_the_module_cache() {
    let _lock = LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let project = Project::new(&[
        ("classes/Settings.global", "-- game settings\nglobal Settings: {\n\tVolume: number,\n\tLoads: number,\n}\n"),
        ("classes/Hud.global", "global Hud: { Volume: number, Item: Token }\n"),
        ("classes/Hud/unit.luau", "return { Volume = Settings.Volume * 2, Item = Instance.new(\"Token\") }\n"),
        ("classes/Token.class", "class Token\ninternal\n"),
        ("classes/Gauge.class", "class Gauge\nproperty Volume: number\nmethod Info(): string\n"),
        ("classes/Gauge/unit.luau", GAUGE_UNIT),
        ("scripts/Main.luau", MAIN),
    ]);
    project.write("classes/Settings/unit.luau", &bytecode("local Util = require(game.GameModuleService.Util)\nreturn { Volume = 0.5, Loads = Util.Loads() }\n"));
    project.write("scripts/Util.luau", &bytecode(UTIL));
    project.install();
    let order: Vec<&str> = custom::current().globals.iter().map(|global| global.name).collect();
    assert_eq!(order, ["Settings", "Hud"], "Hud's unit mentions Settings, so Settings sets up first");

    let game = DataModel::new(None);
    module(&game, "Util");
    script(&game, "Main");
    let gauge = Instance::new("Gauge").unwrap();
    gauge.set_name("Gauge").unwrap();
    gauge.set_parent(Some(game.workspace().unwrap().instance())).unwrap();
    let output = OutputSink::new();
    let run = Run::new(&project, game, &output);
    assert!(!run.runtime.setup_finished(), "the units wait for Util to load from disk");
    run.runtime.start();
    let printed = run.expect(4);
    assert_eq!(printed, ["Util loaded", "main 0.5 1 1 Token 1 0.5", "gauge 0.5 1 0.5", "internal false"]);
    assert!(run.runtime.setup_finished());

    let types = shade_core::typedefs::generate();
    assert!(types.contains("\ndeclare Settings: { Volume: number, Loads: number, }\n"), "{}", &types[types.len().saturating_sub(400)..]);
    assert!(types.contains("\ndeclare Hud: { Volume: number, Item: Token }\n"));
    assert!(types.contains("declare Globals: GlobalsLibrary"));
    if let Ok(directory) = std::env::var("SHADE_TYPES_OUT") {
        shade_core::typedefs::write_to(std::path::Path::new(&directory)).unwrap();
    }
    drop(run);
    drop(project);
}

#[test]
fn custom_globals_stay_fresh_in_code_loaded_before_and_after_them() {
    let _lock = LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let project = Project::new(&[
        ("classes/Config.global", "global Config: { Level: number }\n"),
        ("classes/Config/unit.luau", "return { Level = 1 }\n"),
        ("classes/Probe.class", "class Probe\nmethod Read(): number?\n"),
        ("classes/Probe/unit.luau", "function class.Read(self)\n\treturn if Boss then Boss.Health else nil\nend\n"),
        ("scripts/Reader.luau", "return function()\n\treturn Config.Level\nend\n"),
    ]);
    project.install();
    let game = DataModel::new(None);
    module(&game, "Reader");
    let output = OutputSink::new();
    let run = Run::new(&project, game, &output);
    assert!(run.runtime.setup_finished());
    run.exec("Globals.Declare(\"ReadBoss\", function() return if Boss then Boss.Health else nil end)");
    run.exec("local function read() return Config.Level end\nGlobals.Declare(\"ReadConfig\", read)\nprint(\"a\", read())");
    run.exec("Config.Level = 5\nprint(\"b\", ReadConfig(), Config.Level)");
    run.exec("local reader = require(game.GameModuleService.Reader)\nConfig.Level = 6\nprint(\"c\", reader(), ReadConfig())");
    run.expect(3);
    run.exec("Globals.Declare(\"Boss\", { Health = 10 })\nprint(\"d\", ReadBoss(), Boss.Health)");
    run.exec("Globals.Declare(\"ReadBossLater\", function() return Boss.Health end)\nBoss.Health = 3\nprint(\"e\", ReadBoss(), ReadBossLater())");
    run.exec("Globals.Declare(\"Boss\", { Health = 99 })\nprint(\"f\", ReadBoss(), ReadBossLater(), Instance.new(\"Probe\"):Read())");
    run.exec("Boss.Health = 7\nprint(\"g\", ReadBossLater(), Instance.new(\"Probe\"):Read())");
    let printed = run.expect(7);
    assert_eq!(printed, ["a 1", "b 5 5", "c 6 6", "d 10 10", "e 3 3", "f 99 99 99", "g 7 7"]);

    project.write("classes/Config/unit.luau", b"return { Level = 2 }\n");
    project.install();
    run.runtime.step();
    run.exec("print(\"h\", ReadConfig(), Config.Level)");
    assert_eq!(run.expect(8)[7], "h 2 2");
    drop(run);
}

#[test]
fn deferred_globals_run_their_unit_at_init() {
    let _lock = LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let project = Project::new(&[
        ("classes/Boss.global", "global Boss: { Health: number }\ndeferred\n"),
        ("classes/Boss/unit.luau", "print(\"boss unit\", Globals.Has(\"Boss\"))\ntask.wait()\nreturn { Health = 100 }\n"),
        ("classes/Alarm.global", "deferred\nglobal Alarm: boolean\n"),
        ("classes/Alarm/unit.luau", "workspace:SetAttribute(\"Alarm\", true)\nreturn true\n"),
        ("classes/Broken.global", "global Broken: number\ndeferred\n"),
        ("classes/Broken/unit.luau", "error(\"no boss\")\n"),
    ]);
    project.install();
    let output = OutputSink::new();
    let run = Run::new(&project, DataModel::new(None), &output);
    assert!(run.runtime.setup_finished());
    run.exec(
        r#"
        Globals.Declared:BindAction("log", function(name) print("declared", name) end)
        print("before", Boss, Globals.Has("Boss"), Alarm, workspace:GetAttribute("Alarm"))
        print("alarm", Globals.Init("Alarm"), workspace:GetAttribute("Alarm"))
        local boss = Globals.Init("Boss")
        print("after", boss.Health, Boss == boss, Globals.Get("Boss") == boss, Globals.Init("Boss") == boss)
        local ok, message = pcall(Globals.Init, "Broken")
        print("broken", ok, Broken, string.find(tostring(message), "Global Broken failed to set up, so it is nil: classes/Broken/unit.luau:1: no boss", 1, true) ~= nil)
        local found, missing = pcall(Globals.Init, "Nope")
        print("missing", found, string.match(tostring(missing), "(Globals%.Init: [^\n]*)"))
        "#,
    );
    let printed = run.expect(8);
    let position = |prefix: &str| printed.iter().position(|line| line.starts_with(prefix)).unwrap_or_else(|| panic!("no {prefix} in {printed:#?}"));
    assert_eq!(printed[position("before")], "before nil false nil nil");
    assert_eq!(printed[position("alarm")], "alarm true true");
    assert_eq!(printed[position("boss unit")], "boss unit false");
    assert_eq!(printed[position("after")], "after 100 true true true");
    assert_eq!(printed[position("broken")], "broken false nil true");
    assert_eq!(printed[position("missing")], "missing false Globals.Init: there is no Nope.global in classes/");
    assert!(position("before") < position("alarm") && position("alarm") < position("boss unit") && position("boss unit") < position("after"));
    run.pump_until(|run| run.printed().iter().filter(|line| line.starts_with("declared")).count() >= 2);
    let declared: Vec<String> = run.printed().into_iter().filter(|line| line.starts_with("declared")).collect();
    assert_eq!(declared, ["declared Alarm", "declared Boss"]);
    assert!(run.lines(OutputLevel::Error).is_empty(), "{:#?}", run.lines(OutputLevel::Error));
    drop(run);
}

#[test]
fn global_errors_and_declaration_clashes_are_reported() {
    let _lock = LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let project = Project::new(&[
        ("classes/Config.global", "global Config: number\n"),
        ("classes/Config/unit.luau", "return 3\n"),
        ("classes/Bad.global", "global Bad: number\n"),
        ("classes/Bad/unit.luau", "local missing = nil\nreturn missing.value\n"),
        ("classes/Empty.global", "global Empty: number\n"),
        ("classes/Empty/unit.luau", "local _ = 1\n"),
    ]);
    project.install();
    let output = OutputSink::new();
    let run = Run::new(&project, DataModel::new(None), &output);
    let errors = run.lines(OutputLevel::Error);
    assert_eq!(errors.len(), 2, "{errors:#?}");
    assert!(errors.iter().any(|line| line.starts_with("Global Bad failed to set up, so it is nil: classes/Bad/unit.luau:2: attempt to index nil")), "{errors:#?}");
    assert!(errors.iter().any(|line| line == "Global Empty failed to set up, so it is nil: classes/Empty/unit.luau: a global's unit must return exactly one value, but it returned 0"), "{errors:#?}");
    let located = output.snapshot().into_iter().find(|entry| entry.message.starts_with("Global Bad")).and_then(|entry| entry.location).unwrap();
    assert_eq!((located.path.as_deref(), located.line), (Some("classes/Bad/unit.luau"), 2));
    output.clear();
    run.runtime.define_global("Extra", 1).unwrap();
    run.exec(
        r#"
        print("values", Config, Bad, Empty, Globals.Has("Bad"))
        local function message(ok, text) return if ok then "ok" else string.match(tostring(text), "(Globals%.%a+: [^\n]*)") end
        print(message(pcall(Globals.Declare, "game", 1)))
        print(message(pcall(Globals.Declare, "Config", 1)))
        print(message(pcall(Globals.Declare, "9lives", 1)))
        print(message(pcall(Globals.Declare, "Temp", nil)))
        print(message(pcall(Globals.Declare, "Extra", 1)))
        Globals.Declare("Temp", 1)
        print("temp", Temp, Globals.Has("Temp"), table.concat(Globals.GetNames(), ","))
        print(message(pcall(Globals.Remove, "Config")))
        print("removed", Globals.Remove("Temp"), Temp, Globals.Remove("Temp"), Globals.Has("Temp"))
        "#,
    );
    let printed = run.expect(9);
    assert_eq!(
        printed,
        [
            "values 3 nil nil false",
            "Globals.Declare: game is an engine global",
            "Globals.Declare: Config is declared by classes/Config.global",
            "Globals.Declare: \"9lives\" is not a valid global name; use letters, digits and _, starting with a letter",
            "Globals.Declare: Temp needs a value; remove a global with Globals.Remove",
            "Globals.Declare: Extra is already a global",
            "temp 1 true Config,Temp",
            "Globals.Remove: Config comes from classes/Config.global; only globals made with Globals.Declare can be removed",
            "removed true nil false false",
        ]
    );
    drop(run);
}

#[test]
fn every_engine_global_is_reserved() {
    let _lock = LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let project = Project::new(&[]);
    let run = Run::new(&project, DataModel::new(None), &OutputSink::new());
    let lua = run.runtime.lua();
    let engine: mlua::Table = lua.globals().metatable().unwrap().raw_get("__index").unwrap();
    let mut missing: Vec<String> = engine.pairs::<String, mlua::Value>().filter_map(Result::ok).map(|(name, _)| name).filter(|name| !custom::ENGINE_GLOBALS.contains(&name.as_str())).collect();
    missing.sort();
    assert!(missing.is_empty(), "add these to custom::ENGINE_GLOBALS: {missing:?}");
    drop(run);
}

#[test]
fn a_scene_switch_rebuilds_globals_and_class_state() {
    let _lock = LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let project = Project::new(&[
        ("classes/Session.global", "global Session: { Scene: string }\n"),
        ("classes/Session/unit.luau", "print(\"session setup\")\nreturn { Scene = workspace.Name }\n"),
        ("classes/Marker.class", "class Marker\nmethod Mark(value: string)\nmethod Read(): string?\n"),
        (
            "classes/Marker/unit.luau",
            "function class.Registered()\n\tprint(\"marker registered\")\nend\n\nfunction class.Mark(self, value)\n\tclass.Data.Marker = value\n\tself.Data.Marker = value\nend\n\nfunction class.Read(self)\n\treturn class.Data.Marker\nend\n",
        ),
    ]);
    project.install();
    let output = OutputSink::new();
    let first = Run::new(&project, DataModel::new(None), &output);
    first.exec("Globals.Declare(\"Temp\", 1)\nlocal marker = Instance.new(\"Marker\")\nmarker:Mark(\"A\")\nprint(\"A\", Temp, marker:Read(), Session ~= nil)");
    first.expect(3);
    drop(first);
    let second = Run::new(&project, DataModel::new(None), &output);
    second.exec("print(\"B\", Temp, Globals.Has(\"Temp\"), Instance.new(\"Marker\"):Read(), Session ~= nil)");
    let printed = second.expect(6);
    assert_eq!(printed, ["marker registered", "session setup", "A 1 A true", "marker registered", "session setup", "B nil false nil true"]);
    drop(second);
}
