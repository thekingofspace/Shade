use std::path::PathBuf;
use std::time::{Duration, Instant};

use shade_core::instance::{ClassHandle, DataModel, ModuleScript, Script};
use shade_core::net::NetworkRole;
use shade_core::output::{OutputLevel, OutputSink};
use shade_core::scene::SceneDirector;
use shade_core::scripting::{RuntimeConfig, ScriptRuntime};

struct Harness {
    runtime: ScriptRuntime,
    output: OutputSink,
    scenes: SceneDirector,
    root: PathBuf,
    game: DataModel,
}

impl Harness {
    fn new() -> Self {
        Self::build(DataModel::new(None), NetworkRole::Client)
    }

    fn server() -> Self {
        let game = shade_core::instance::game::new_server_game().cast::<DataModel>().expect("server root is a DataModel");
        Self::build(game, NetworkRole::Server)
    }

    fn build(game: DataModel, role: NetworkRole) -> Self {
        let root = std::env::temp_dir().join(format!("shade-runtime-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(root.join("scripts")).unwrap();
        let output = OutputSink::new();
        let scenes = SceneDirector::default();
        scenes.set_catalog(vec!["Main".into(), "Other".into()]);
        let runtime = ScriptRuntime::new(
            game.instance().clone(),
            RuntimeConfig::new(root.clone(), output.clone(), scenes.clone()).with_role(role),
        )
        .unwrap();
        Self { runtime, output, scenes, root, game }
    }

    fn write(&self, relative: &str, contents: &str) {
        std::fs::write(self.root.join(relative), contents).unwrap();
    }

    fn module(&self, name: &str, source: &str) -> ModuleScript {
        let path = format!("scripts/{name}.luau");
        self.write(&path, source);
        let module = ModuleScript::new();
        module.set_name(name).unwrap();
        module.set_source_path(path);
        module.set_parent(Some(self.game.module_service().unwrap().instance())).unwrap();
        module
    }

    fn run(&self, source: &str) {
        self.runtime.execute("Test", source).unwrap();
    }

    fn pump_until(&self, done: impl Fn(&Harness) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while !done(self) {
            assert!(Instant::now() < deadline, "timed out; output so far: {:#?}", self.output.snapshot());
            self.runtime.step();
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn pump_for(&self, duration: Duration) {
        let deadline = Instant::now() + duration;
        while Instant::now() < deadline {
            self.runtime.step();
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn lines(&self, level: OutputLevel) -> Vec<String> {
        self.output
            .snapshot()
            .into_iter()
            .filter(|entry| entry.level == level)
            .map(|entry| entry.message)
            .collect()
    }

    fn printed(&self) -> Vec<String> {
        self.lines(OutputLevel::Info)
    }

    fn expect_printed(&self, expected: &[&str]) {
        self.pump_until(|harness| harness.printed().len() >= expected.len() || !harness.lines(OutputLevel::Error).is_empty());
        assert!(self.lines(OutputLevel::Error).is_empty(), "errors: {:#?}", self.lines(OutputLevel::Error));
        assert_eq!(self.printed(), expected);
    }
}

impl Drop for Harness {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

#[test]
fn repeated_pivot_to_keeps_rotations_rigid() {
    let harness = Harness::new();
    harness.run(
        r#"
        local model = Instance.new("Model")
        local root = Instance.new("Part")
        root.Anchored = true
        root.Parent = model
        local arm = Instance.new("Part")
        arm.Anchored = true
        arm.Position = Vector3.new(4, 0, 0)
        arm.Parent = model
        model.Parent = workspace
        local start = model:GetPivot().Position
        local skew = CFrame.fromMatrix(Vector3.zero, Vector3.new(1.02, 0.004, 0), Vector3.new(0.003, 0.99, 0.002), Vector3.new(0, 0, 1.01))
        for step = 1, 3000 do
            model:PivotTo(model:GetPivot() * skew * CFrame.Angles(0.013, 0.021, 0.007))
        end
        local function rigid(cframe)
            local x, y, z = cframe.XVector, cframe.YVector, cframe.ZVector
            return math.abs(x.Magnitude - 1) < 1e-3 and math.abs(y.Magnitude - 1) < 1e-3 and math.abs(z.Magnitude - 1) < 1e-3
                and math.abs(x:Dot(y)) < 1e-3 and math.abs(y:Dot(z)) < 1e-3 and math.abs(x:Dot(z)) < 1e-3
        end
        print("rigid", rigid(root.CFrame), rigid(arm.CFrame), rigid(model:GetPivot()))
        print("distance", math.round((arm.Position - root.Position).Magnitude * 100) / 100, (model:GetPivot().Position - start).Magnitude < 1e-3)
        print("nan pivot", pcall(function() model:PivotTo(CFrame.new(0 / 0, 0, 0)) end))
        print("inf cframe", pcall(function() root.CFrame = CFrame.new(math.huge, 0, 0) end))
        print("flat cframe", pcall(function() root.CFrame = CFrame.fromMatrix(Vector3.zero, Vector3.zero, Vector3.yAxis, Vector3.zAxis) end))
        print("still rigid", rigid(root.CFrame), root.Position.X == root.Position.X)
        "#,
    );
    let printed = harness.printed();
    assert_eq!(printed[0], "rigid true true true");
    assert_eq!(printed[1], "distance 4 true");
    assert!(printed[2].starts_with("nan pivot false"), "{}", printed[2]);
    assert!(printed[3].starts_with("inf cframe false"), "{}", printed[3]);
    assert!(printed[4].starts_with("flat cframe false"), "{}", printed[4]);
    assert_eq!(printed[5], "still rigid true true");
}

#[test]
fn async_functions_yield_only_their_caller() {
    let harness = Harness::new();
    let lua = harness.runtime.lua();
    let slow = shade_core::scripting::async_function(lua, |(value,): (f64,)| async move {
        tokio::time::sleep(Duration::from_millis(30)).await;
        if value < 0.0 { Err(mlua::Error::runtime("negative")) } else { Ok(value * 2.0) }
    })
    .unwrap();
    harness.runtime.define_global("slowDouble", slow).unwrap();
    harness.run(
        r#"
        task.spawn(function()
            print("doubled", slowDouble(21))
            print("failed", pcall(slowDouble, -1))
        end)
        print("caller kept running")
        "#,
    );
    harness.pump_until(|harness| harness.printed().len() >= 3);
    let printed = harness.printed();
    assert_eq!(printed[0], "caller kept running");
    assert_eq!(printed[1], "doubled 42");
    assert!(printed[2].starts_with("failed false"), "{}", printed[2]);
}

#[test]
fn area_queries_yield_and_find_parts() {
    let harness = Harness::new();
    harness.run(
        r#"
        local function make(name, position, size)
            local part = Instance.new("Part")
            part.Name = name
            part.Anchored = true
            part.Position = position
            part.Size = size or Vector3.new(2, 2, 2)
            part.Parent = workspace
            return part
        end
        local a = make("A", Vector3.new(0, 0, 0))
        local b = make("B", Vector3.new(3, 0, 0))
        make("Far", Vector3.new(100, 0, 0))
        local hidden = make("Hidden", Vector3.new(0, 3, 0))
        hidden.CanQuery = false
        task.spawn(function()
            local inBox = workspace:GetPartBoundsInBox(CFrame.new(1.5, 0, 0), Vector3.new(6, 4, 4))
            local inRadius = workspace:GetPartBoundsInRadius(Vector3.new(0, 0, 0), 1.5)
            local params = OverlapParams.new()
            params.FilterDescendantsInstances = { b }
            local touching = workspace:GetPartsInPart(a, params)
            local all = workspace:GetPartsInPart(a)
            print("box", #inBox, "radius", #inRadius, "filtered", #touching, "all", #all)
        end)
        print("caller continued")
        "#,
    );
    harness.pump_until(|harness| harness.printed().len() >= 2);
    let printed = harness.printed();
    assert_eq!(printed[0], "caller continued");
    assert_eq!(printed[1], "box 2 radius 1 filtered 0 all 0");
}

#[test]
fn task_library_orders_spawn_defer_delay_and_wait() {
    let harness = Harness::new();
    harness.run(
        r#"
        print("a")
        task.spawn(function() print("b") task.wait() print("e") end)
        task.defer(function() print("d") end)
        print("c")
        local co = coroutine.create(function(x)
            print("resumed", x)
            local y = coroutine.yield()
            print("again", y)
        end)
        task.spawn(co, 1)
        task.defer(co, 2)
        task.delay(0.05, function(value) print("delayed", value) end, "ok")
        local elapsed = task.wait(0.02)
        print("waited", elapsed >= 0.015)
        local cancelled = task.delay(0.01, function() print("never") end)
        task.cancel(cancelled)
        "#,
    );
    harness.expect_printed(&["a", "b", "c", "resumed 1", "d", "again 2", "e", "waited true", "delayed ok"]);
    harness.pump_for(Duration::from_millis(30));
    assert!(!harness.output.contains("never"));
}

#[test]
fn bindables_bind_once_wait_next_fire_and_destroy() {
    let harness = Harness::new();
    harness.run(
        r#"
        local folder = Instance.new("Folder")
        local binding = folder.Changed:BindAction("count", function(property) print("changed", property) end)
        folder.Name = "Renamed"
        task.wait()
        binding:Fire("Manual")
        task.wait()
        print(folder.Changed:FindBinding("count") ~= nil)
        folder.Changed:UnbindAction("count")
        print(folder.Changed:FindBinding("count") == nil)
        local once = 0
        folder.Changed:Once("once", function() once += 1 end)
        folder.Name = "A"
        folder.Name = "B"
        task.wait()
        print("once", once)
        local unbound = folder.Changed:Once("unbound", function() print("never") end)
        unbound:Destroy()
        task.spawn(function()
            local property = folder.Changed:WaitNext()
            print("waitnext", property)
        end)
        folder.Name = "C"
        task.wait()
        local destroyed = false
        folder.Destroying:BindAction("watch", function() destroyed = true end)
        folder:Destroy()
        task.wait()
        print("destroyed", destroyed, typeof(folder.Destroying), typeof(binding))
        "#,
    );
    harness.expect_printed(&[
        "changed Name",
        "changed Manual",
        "true",
        "true",
        "once 1",
        "waitnext Name",
        "destroyed true GameBindableInput GameBinding",
    ]);
}

#[test]
fn hierarchy_services_and_properties() {
    let harness = Harness::new();
    harness.run(
        r#"
        local test = Instance.new("Folder")
        test.Name = "test"
        test.Parent = game:GetService("RenderedStorage")
        print(test:GetFullName(), test.Parent == game:GetService("RenderedStorage"))
        print(game.Workspace == workspace, workspace.CurrentCamera.ClassName, typeof(workspace), typeof(Vector3.new()))
        print("circular", pcall(function() test.Parent = test end) == false)
        print("badservice", pcall(function() game:GetService("Nope") end) == false)
        print("services", game:GetService("LightingService").Technology, game:FindService("SoundService") ~= nil)
        local camera = workspace.CurrentCamera
        camera.CameraType = "Scriptable"
        print(camera.CameraType, camera.CameraType.Name)
        camera.Position = Vector3.new(1, 2, 3)
        print(camera.CFrame.Position)
        local lookup = {}
        lookup[test] = true
        print(lookup[game:GetService("RenderedStorage").test])
        local copy = test:Clone()
        print(copy.UUID ~= test.UUID, copy.Parent)
        "#,
    );
    harness.expect_printed(&[
        "RenderedStorage.test true",
        "true Camera Instance Vector3",
        "circular true",
        "badservice true",
        "services Enum.LightingTechnology.Realistic true",
        "Enum.CameraType.Scriptable Scriptable",
        "1, 2, 3",
        "true",
        "true nil",
    ]);
}

#[test]
fn cached_members_stay_specific_to_each_class() {
    let harness = Harness::new();
    harness.run(
        r#"
        local part = Instance.new("Part")
        local frame = Instance.new("Frame")
        local folder = Instance.new("Folder")
        for _ = 1, 3 do
            part.Size = Vector3.new(2, 3, 4)
            frame.Size = UDim2.new(0, 5, 0, 6)
        end
        print(typeof(part.Size), typeof(frame.Size), part.Size.Y, frame.Size.Y.Offset)
        print((pcall(function() return folder.Size end)), (pcall(function() folder.Size = 1 end)))
        local child = Instance.new("Folder")
        child.Name = "Size"
        child.Parent = folder
        print(folder.Size == child, folder:FindFirstChild("Size") == child, folder:FindFirstChildOfClass("Folder") == child)
        print(part.FindFirstChild == folder.FindFirstChild, typeof(part.Changed))
        local fired = 0
        part.Changed:BindAction("count", function() fired += 1 end)
        part.Transparency = 0.5
        part:SetAttribute("Health", 3)
        part:SetAttribute("Health", 3)
        task.wait()
        print(fired, part:GetAttribute("Health"))
        "#,
    );
    harness.expect_printed(&["Vector3 UDim2 3 6", "false false", "true true true", "true GameBindableInput", "1 3"]);
}

#[test]
fn rust_side_updates_are_visible_to_luau() {
    let harness = Harness::new();
    let camera = harness.game.current_camera().unwrap();
    camera.update(|state| {
        state.field_of_view = 45.0;
        state.cframe = shade_core::CFrame::from_position(7.0, 8.0, 9.0);
    });
    harness.run(r#"print(workspace.CurrentCamera.FieldOfView, workspace.CurrentCamera.Position)"#);
    harness.expect_printed(&["45 7, 8, 9"]);
}

#[test]
fn wait_for_child_resumes_on_reparent_rename_and_timeout() {
    let harness = Harness::new();
    harness.run(
        r#"
        local parent = Instance.new("Folder")
        task.spawn(function() print("found", parent:WaitForChild("Late").Name) end)
        task.spawn(function() print("renamed", parent:WaitForChild("Renamed").Name) end)
        task.spawn(function() print("timeout", parent:WaitForChild("Never", 0.05)) end)
        task.wait(0.01)
        local late = Instance.new("Folder")
        late.Name = "Late"
        late.Parent = parent
        local other = Instance.new("Folder", parent)
        task.wait(0.01)
        other.Name = "Renamed"
        "#,
    );
    harness.expect_printed(&["found Late", "renamed Renamed", "timeout nil"]);
}

#[test]
fn require_runs_once_caches_by_uuid_and_reloads_clones() {
    let harness = Harness::new();
    harness.module(
        "Counter",
        r#"
        local count = 0
        print("loading", script.Name)
        task.wait(0.01)
        return { increment = function() count += 1 return count end }
        "#,
    );
    harness.run(
        r#"
        local modules = game:GetService("GameModuleService")
        local results = {}
        for index = 1, 3 do
            task.spawn(function()
                results[index] = require(modules.Counter).increment()
            end)
        end
        task.wait(0.2)
        print("results", results[1], results[2], results[3])
        print("same", require(modules.Counter) == require("Counter"))
        local clone = modules.Counter:Clone()
        clone.Name = "CounterCopy"
        clone.Parent = modules
        print("clone", require(clone).increment())
        "#,
    );
    harness.expect_printed(&["loading Counter", "results 1 2 3", "same true", "loading CounterCopy", "clone 1"]);
}

#[test]
fn cyclic_requires_fail_instead_of_deadlocking() {
    let harness = Harness::new();
    harness.module("A", "return require(script.Parent.B)");
    harness.module("B", "return require(script.Parent.A)");
    harness.module("Bad", "return 1, 2");
    harness.run(
        r#"
        local modules = game:GetService("GameModuleService")
        local ok, message = pcall(require, modules.A)
        print("cyclic", ok, string.find(message, "Cyclic require", 1, true) ~= nil)
        local okBad, badMessage = pcall(require, modules.Bad)
        print("bad", okBad, string.find(badMessage, "exactly one value", 1, true) ~= nil)
        "#,
    );
    harness.expect_printed(&["cyclic false true", "bad false true"]);
}

#[test]
fn scripts_in_game_script_service_start_from_files() {
    let harness = Harness::new();
    harness.write("scripts/Main.luau", "print('hello from', script.Name, script.ClassName)");
    harness.write("scripts/Disabled.luau", "print('should not run')");
    let services = harness.game.script_service().unwrap();
    for (name, enabled) in [("Main", true), ("Disabled", false)] {
        let script = Script::new();
        script.set_name(name).unwrap();
        script.set_source_path(format!("scripts/{name}.luau"));
        script.set_enabled(enabled);
        script.set_parent(Some(services.instance())).unwrap();
    }
    harness.runtime.start();
    harness.expect_printed(&["hello from Main Script"]);
}

#[test]
fn async_rust_functions_yield_only_the_calling_coroutine() {
    let harness = Harness::new();
    let lua = harness.runtime.lua();
    let double = harness
        .runtime
        .shared()
        .create_async_function(lua, |value: f64| async move {
            tokio::time::sleep(Duration::from_millis(20)).await;
            Ok(value * 2.0)
        })
        .unwrap();
    lua.globals().set("doubleAsync", double).unwrap();
    harness.run(
        r#"
        task.spawn(function() print("async", doubleAsync(21)) end)
        print("not blocked")
        "#,
    );
    harness.expect_printed(&["not blocked", "async 42"]);
}

#[test]
fn runaway_scripts_time_out_without_killing_the_runtime() {
    let harness = Harness::new();
    harness.runtime.scheduler().set_execution_budget(Duration::from_millis(100));
    harness.run("while true do end");
    assert!(harness.output.contains("Script timeout"));
    harness.run("print('still alive')");
    harness.pump_until(|harness| harness.printed() == ["still alive"]);
}

#[test]
fn scene_switch_requests_stop_the_caller() {
    let harness = Harness::new();
    harness.run(
        r#"
        local SceneService = game:GetService("SceneService")
        print("unknown", pcall(function() SceneService:SwitchSceneAsync("Missing") end) == false)
        print("folder rejected", pcall(function() SceneService:SetSceneSwitchGUI(Instance.new("Folder")) end) == false)
        local gui = Instance.new("ScreenGui")
        gui.Name = "LoadingScreen"
        SceneService:SetSceneSwitchGUI(gui)
        print("scenes", #SceneService:GetScenes())
        SceneService:SwitchSceneAsync("Other")
        print("never")
        "#,
    );
    harness.pump_for(Duration::from_millis(20));
    assert_eq!(harness.printed(), ["unknown true", "folder rejected true", "scenes 2"]);
    assert_eq!(harness.scenes.pending_request().as_deref(), Some("Other"));
    assert_eq!(harness.scenes.transition_gui().map(|gui| gui.name()).as_deref(), Some("LoadingScreen"));
}

#[test]
fn vector3_and_cframe_behave_like_roblox() {
    let harness = Harness::new();
    harness.run(
        r#"
        local v = Vector3.new(1, 2, 3) + Vector3.new(1, 1, 1) * 2
        print(v, -v, v / 2, 2 * v, v.Magnitude > 7)
        local cf = CFrame.new(0, 5, 0) * CFrame.Angles(0, math.rad(90), 0)
        print(cf.Position, cf.LookVector:FuzzyEq(Vector3.new(-1, 0, 0), 1e-4))
        local look = CFrame.lookAt(Vector3.new(0, 0, 10), Vector3.zero)
        print(look.LookVector:FuzzyEq(Vector3.new(0, 0, -1)), (look * Vector3.new(0, 0, -10)):FuzzyEq(Vector3.zero, 1e-4))
        print(typeof(cf), (cf:Inverse() * cf):FuzzyEq(CFrame.identity, 1e-5), Vector3.new(1, 2, 3) == Vector3.new(1, 2, 3))
        local rx, ry, rz = CFrame.fromOrientation(0.1, 0.2, 0.3):ToOrientation()
        print(math.abs(rx - 0.1) < 1e-4, math.abs(ry - 0.2) < 1e-4, math.abs(rz - 0.3) < 1e-4)
        "#,
    );
    harness.expect_printed(&[
        "3, 4, 5 -3, -4, -5 1.5, 2, 2.5 6, 8, 10 true",
        "0, 5, 0 true",
        "true true",
        "CFrame true true",
        "true true true",
    ]);
}

#[test]
fn streams_carry_data_types_and_buffers_between_client_and_server() {
    use shade_core::instance::game;
    use shade_core::net::NetworkHub;

    let root = std::env::temp_dir().join(format!("shade-network-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&root).unwrap();
    let server_hub = NetworkHub::host("127.0.0.1:0").unwrap();
    let address = server_hub.local_addr().unwrap().to_string();
    let client_hub = NetworkHub::connect(address);

    let server_output = OutputSink::new();
    let server = ScriptRuntime::new(
        game::new_server_game(),
        RuntimeConfig::new(&root, server_output.clone(), SceneDirector::default())
            .with_role(NetworkRole::Server)
            .with_network(Some(server_hub.clone())),
    )
    .unwrap();
    let client_output = OutputSink::new();
    let client = ScriptRuntime::new(
        DataModel::new(None).into_instance(),
        RuntimeConfig::new(&root, client_output.clone(), SceneDirector::default()).with_network(Some(client_hub.clone())),
    )
    .unwrap();

    server
        .execute(
            "Server",
            r#"
            local net = game:GetService("NetworkingService")
            local stream = net:CreateStream({ Name = "AssetTransfer", Mode = "Bidirectional", BufferSize = 4096 })
            stream.OnData:BindAction("echo", function(data, client)
                if typeof(data) == "buffer" then
                    print("server buffer", buffer.len(data), buffer.readu8(data, 0), typeof(client))
                    stream:WriteTo(client, data)
                elseif type(data) == "table" and data.Identity then
                    print("state", data.Identity.Name, data.Identity.Permissions[2], data.Character.Position,
                        data.Character.Attributes.IsSprinting, data.Inventory[2].Amount, typeof(client))
                    stream:WriteTo(client, { Ack = true })
                elseif type(data) == "table" then
                    print("server table", data.name, data.position, #data.list)
                else
                    print("server got", data)
                end
            end)
            local inbound = net:CreateStream({ Name = "Inbound", Mode = "ClientToServer" })
            print("server ready", net.IsServer, pcall(function() inbound:Write(1) end) == false)
            "#,
        )
        .unwrap();
    client
        .execute(
            "Client",
            r#"
            local net = game:GetService("NetworkingService")
            local stream = net:CreateStream({ Name = "AssetTransfer", Mode = "Bidirectional", BufferSize = 4096 })
            stream.OnData:BindAction("reply", function(data)
                if typeof(data) == "buffer" then
                    print("client buffer", typeof(data), buffer.readu8(data, 1))
                else
                    print("ack", data.Ack)
                end
            end)
            stream:Write("Hello ")
            stream:Write("World")
            stream:Write({ name = "crate", position = Vector3.new(1, 2, 3), list = { 1, 2, 3 } })
            local payload = buffer.create(4)
            buffer.writeu8(payload, 0, 7)
            buffer.writeu8(payload, 1, 9)
            stream:Write(payload)
            stream:Flush()
            stream:Write({
                Identity = { Name = "Tester", UserId = 1024, Permissions = { "Admin", "Developer" } },
                Character = {
                    Position = Vector3.new(10, 20, 30),
                    Rotation = CFrame.new(0, 90, 0),
                    Health = 100,
                    Attributes = { Stamina = 75, IsSprinting = false },
                },
                Inventory = { [1] = { Name = "Sword", Durability = 95 }, [2] = { Name = "Potion", Amount = 5 } },
            })
            stream:Flush()
            local roundTrip = net:Deserialize(net:Serialize({ list = { 1, 2, 3 }, nested = { ok = true } }))
            print("serialize", #roundTrip.list, roundTrip.nested.ok)
            print("client rejects instances", pcall(function() stream:Write(Instance.new("Folder")) end) == false)
            "#,
        )
        .unwrap();

    let deadline = Instant::now() + Duration::from_secs(10);
    while !(client_output.contains("client buffer") && client_output.contains("ack")) {
        assert!(Instant::now() < deadline, "server: {:#?}\nclient: {:#?}", server_output.snapshot(), client_output.snapshot());
        server.step();
        client.step();
        std::thread::sleep(Duration::from_millis(2));
    }
    let messages = |sink: &OutputSink| sink.snapshot().into_iter().map(|entry| entry.message).collect::<Vec<_>>();
    assert_eq!(
        messages(&server_output),
        [
            "server ready true true",
            "server got Hello ",
            "server got World",
            "server table crate 1, 2, 3 3",
            "server buffer 4 7 NetworkClient",
            "state Tester Developer 10, 20, 30 false 5 NetworkClient",
        ]
    );
    assert_eq!(
        messages(&client_output),
        ["serialize 3 true", "client rejects instances true", "client buffer buffer 9", "ack true"]
    );
    client_hub.shutdown();
    server_hub.shutdown();
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn file_storage_reads_from_disk_on_every_lookup() {
    use shade_core::instance::{Folder, game};
    use shade_core::project::encode_model;
    use shade_core::vfs::Vfs;

    let root = std::env::temp_dir().join(format!("shade-files-{}", uuid::Uuid::new_v4()));
    let assets = root.join("assets");
    std::fs::create_dir_all(assets.join("Weapons")).unwrap();
    let sword = Folder::new();
    sword.set_name("Sword").unwrap();
    let blade = Folder::new();
    blade.set_name("Blade").unwrap();
    blade.set_parent(Some(sword.instance())).unwrap();
    std::fs::write(assets.join("Weapons/Sword.shademodel"), encode_model(sword.instance()).unwrap()).unwrap();
    std::fs::write(assets.join("logo.png"), [137u8, 80, 78, 71]).unwrap();

    let game = game::new_game(Some(Vfs::new(&assets)));
    let output = OutputSink::new();
    let runtime = ScriptRuntime::new(game.clone(), RuntimeConfig::new(&root, output.clone(), SceneDirector::default())).unwrap();
    runtime
        .execute(
            "Test",
            r#"
            local storage = game:GetService("FileStorage")
            local first = storage.Weapons.Sword
            local second = storage.Weapons.Sword
            print(first.Name, first.Blade.ClassName, first ~= second, first.Parent, #storage:GetChildren())
            local waited = storage.Weapons:WaitForChild("Sword")
            print("waited", waited.Name, waited ~= first, storage.Weapons:FindFirstChild("Sword") ~= nil)
            print(storage.logo.ClassName, storage.logo.AssetPath, storage.Weapons.ClassName)
            local loaded = storage.Weapons:LoadAsync("Sword")
            print("async", loaded.Name, storage:FindFirstChild("Missing"))
            print(table.concat(storage:GetEntryNames(), ","))
            "#,
        )
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while !output.contains("Weapons,logo") {
        assert!(Instant::now() < deadline, "{:#?}", output.snapshot());
        runtime.step();
        std::thread::sleep(Duration::from_millis(2));
    }
    let lines: Vec<String> = output.snapshot().into_iter().map(|entry| entry.message).collect();
    assert_eq!(
        lines,
        [
            "Sword Folder true nil 0",
            "waited Sword true true",
            "FileAsset logo.png FileDirectory",
            "async Sword nil",
            "Weapons,logo",
        ]
    );
    assert!(game.find_first_child_of_class("FileStorage").unwrap().children().is_empty());
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn handshake_accepts_denies_and_kicks_clients() {
    use shade_core::instance::game;
    use shade_core::net::{NetworkHub, connection_slot};

    let root = std::env::temp_dir();
    let server_hub = NetworkHub::host("127.0.0.1:0").unwrap();
    let address = server_hub.local_addr().unwrap().to_string();
    let server_output = OutputSink::new();
    let server = ScriptRuntime::new(
        game::new_server_game(),
        RuntimeConfig::new(&root, server_output.clone(), SceneDirector::default())
            .with_role(NetworkRole::Server)
            .with_network(Some(server_hub.clone())),
    )
    .unwrap();
    server
        .execute(
            "Server",
            r#"
            local net = game:GetService("NetworkingService")
            net.ConnectionRequested:BindAction("auth", function(request)
                if request.Data and request.Data.token == "letmein" then
                    request:Accept()
                else
                    request:Deny("Bad token")
                end
            end)
            net.ClientConnected:BindAction("kick", function(client)
                print("accepted", client.Id, #net:GetClients())
                task.wait(0.05)
                client:Kick("Bye")
            end)
            "#,
        )
        .unwrap();

    let mut clients = Vec::new();
    for token in ["letmein", "wrong"] {
        let output = OutputSink::new();
        let runtime = ScriptRuntime::new(
            DataModel::new(None).into_instance(),
            RuntimeConfig::new(&root, output.clone(), SceneDirector::default()).with_connection(Some(connection_slot(None))),
        )
        .unwrap();
        runtime
            .execute(
                "Client",
                &format!(
                    r#"
                    local net = game:GetService("NetworkingService")
                    net.Connected:BindAction("up", function() print("connected") end)
                    net.Disconnected:BindAction("down", function(reason, kind) print("disconnected", reason, kind) end)
                    net:Connect("{address}", {{ token = "{token}" }})
                    "#
                ),
            )
            .unwrap();
        clients.push((runtime, output));
    }

    let deadline = Instant::now() + Duration::from_secs(10);
    while !clients.iter().all(|(_, output)| output.contains("disconnected")) {
        assert!(Instant::now() < deadline, "server {:#?}", server_output.snapshot());
        server.step();
        for (runtime, _) in &clients {
            runtime.step();
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    let messages = |sink: &OutputSink| sink.snapshot().into_iter().map(|entry| entry.message).collect::<Vec<_>>();
    assert_eq!(messages(&clients[0].1), ["connected", "disconnected Bye Kicked"]);
    assert_eq!(messages(&clients[1].1), ["disconnected Bad token Denied"]);
    assert_eq!(messages(&server_output), ["accepted 1 1"]);
    server_hub.shutdown();
}

#[test]
fn asset_service_loads_creates_and_receives_external_assets() {
    use shade_core::assets::{AssetKind, AssetSource, store};
    use shade_core::instance::game;
    use shade_core::vfs::Vfs;

    let root = std::env::temp_dir().join(format!("shade-assets-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(root.join("assets/ui")).unwrap();
    std::fs::write(root.join("assets/ui/banner.png"), [1u8, 2, 3, 4, 5]).unwrap();
    let output = OutputSink::new();
    let runtime = ScriptRuntime::new(
        game::new_game(Some(Vfs::new(root.join("assets")))),
        RuntimeConfig::new(&root, output.clone(), SceneDirector::default()),
    )
    .unwrap();
    runtime
        .execute(
            "Test",
            r#"
            local assets = game:GetService("AssetService")
            assets.AssetAdded:BindAction("log", function(asset)
                if asset.Source:sub(1, 9) == "External:" then
                    print("external", asset.Id, asset.Kind, asset.Size)
                end
            end)
            local banner = assets:LoadAsync("ui/banner.png")
            print("loaded", banner.Id, banner.Kind, banner.Size, buffer.readu8(banner:ToBuffer(), 4))
            local made = assets:Create("notes.txt", "hello")
            local saved = assets:SaveAsync(made, "uploads/notes.txt")
            print("saved", saved, pcall(function() assets:SaveAsync(made, "../escape.txt") end) == false)
            print("created", made.Kind, made:ToString(), assets:Get("notes.txt") == made)
            "#,
        )
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while !output.contains("created") {
        assert!(Instant::now() < deadline, "{:#?}", output.snapshot());
        runtime.step();
        std::thread::sleep(Duration::from_millis(2));
    }
    std::thread::spawn(|| {
        store().insert_bytes("https://example.com/avatar.png", AssetKind::Image, vec![9u8; 16], AssetSource::External("web".into()));
    })
    .join()
    .unwrap();
    while !output.contains("external") {
        assert!(Instant::now() < deadline, "{:#?}", output.snapshot());
        runtime.step();
        std::thread::sleep(Duration::from_millis(2));
    }
    let lines: Vec<String> = output.snapshot().into_iter().map(|entry| entry.message).collect();
    assert_eq!(std::fs::read_to_string(root.join("assets/uploads/notes.txt")).unwrap(), "hello");
    assert!(!root.join("escape.txt").exists());
    assert_eq!(lines, [
        "loaded ui/banner.png Image 5 5",
        "saved uploads/notes.txt true",
        "created Text hello true",
        "external https://example.com/avatar.png Image 16",
    ]);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn run_service_bind_to_close_and_memory_service() {
    use shade_core::scripting::PersistentGlobals;
    use shade_core::scripting::run_api::FrameEvent;

    let root = std::env::temp_dir();
    let output = OutputSink::new();
    let persistent = PersistentGlobals::default();
    let make = || {
        ScriptRuntime::new(
            DataModel::new(None).into_instance(),
            RuntimeConfig::new(&root, output.clone(), SceneDirector::default()).with_persistent(Some(persistent.clone())),
        )
        .unwrap()
    };
    let first = make();
    first
        .execute(
            "First",
            r##"
            local run = game:GetService("RunService")
            local beats = 0
            run.Heartbeat:BindAction("count", function(delta)
                beats += 1
                if beats == 2 then
                    print("heartbeat", delta > 0)
                end
            end)
            local memory = game:GetService("MemoryService")
            local save = memory:GetTable("Save")
            save.score = 42
            save.nested = { name = "kept", list = { 1, 2 } }
            table.insert(save.nested.list, 3)
            local rejected = {}
            for _, bad in { function() end, Vector3.new(1, 2, 3), buffer.create(4), workspace, { inner = { CFrame.new() } } } do
                local ok = pcall(function()
                    save.bad = bad
                end)
                table.insert(rejected, tostring(not ok))
            end
            print("rejected", table.concat(rejected, ","), save.bad, _G)
            print("memory", #save.nested.list, memory:Increment("Save", "score", 8), memory:IsStorable({ 1, "two", { three = true } }))
            game:BindToClose(function()
                task.wait(0.01)
                print("closing")
            end)
            local info = run:GetSystemInfo()
            print("info", info.CPUCount >= 1, run:IsClient(), run:IsServer(), typeof(info.OS))
            print("color", Color3.fromRGB(255, 0, 0), Color3.fromHex("#00ff00"):ToHex())
            local part = Instance.new("Part")
            part.Color = Color3.new(0, 0, 1)
            part.Size = Vector3.new(2, 3, 4)
            part.Shape = "Ball"
            print("part", part.Color, part.Size, part.Shape.Name, part.Anchored, part.ClassName, part:IsA("BasePart"))
            run:Shutdown("tests are done")
            "##,
        )
        .unwrap();
    first.fire_frame_event(FrameEvent::Heartbeat, 0.016);
    first.fire_frame_event(FrameEvent::Heartbeat, 0.016);
    assert!(first.exit_requested(), "{:#?}", output.snapshot());
    first.close(Duration::from_secs(2));
    drop(first);
    let second = make();
    second
        .execute(
            "Second",
            r#"
            local memory = game:GetService("MemoryService")
            local save = memory:GetTable("Save")
            local values = {}
            for index, value in save.nested.list do
                table.insert(values, value)
            end
            print("restored", save.score, save.nested.name, table.concat(values, "-"), table.concat(memory:GetTableNames(), ","))
            "#,
        )
        .unwrap();
    let lines: Vec<String> = output.snapshot().into_iter().map(|entry| entry.message).collect();
    assert_eq!(
        lines,
        [
            "rejected true,true,true,true,true nil nil",
            "memory 3 50 true nil",
            "info true true false string",
            "color 1, 0, 0 00ff00",
            "part 0, 0, 1 2, 3, 4 Ball false Part true",
            "Shutdown requested: tests are done",
            "heartbeat true",
            "closing",
            "restored 50 kept 1-2-3 Save",
        ]
    );
}

#[test]
fn every_service_is_reachable_through_get_service() {
    let _classes = exclusive_classes();
    shade_core::custom::clear();
    let harness = Harness::new();
    harness.run(
        r#"
        local names = {}
        for _, service in game:GetChildren() do
            assert(game:GetService(service.ClassName) == service, service.ClassName)
            table.insert(names, service.ClassName)
        end
        table.sort(names)
        print(table.concat(names, ","))
        print(game:GetService("Workspace") == workspace, game:GetService("RunService").ClassName)
        "#,
    );
    harness.expect_printed(&[
        "AssetService,CollectionService,ConnectionService,DataStoreService,DebrisService,EnvironmentService,FileStorage,GameModuleService,GameScriptService,GameStorage,GameUI,HttpService,LightingService,LoadingService,MemoryService,MessagingService,NetworkingService,PhysicsService,PopupService,RenderedStorage,RunService,SarService,SceneService,SoundService,UserInputService,VoxelService,Workspace",
        "true RunService",
    ]);
}

#[test]
fn bulk_raycasts_match_sequential_raycasts() {
    let harness = Harness::new();
    harness.run(
        r#"
        local seed = 7
        local function rand()
            seed = (seed * 1103515245 + 12345) % 2147483648
            return seed / 2147483648
        end
        local shapes = { "Block", "Ball", "Cylinder", "Wedge" }
        local parts = {}
        for i = 1, 400 do
            local part = Instance.new("Part")
            part.Name = "P" .. i
            part.Anchored = true
            part.Shape = shapes[i % 4 + 1]
            part.Size = Vector3.new(1 + rand() * 6, 1 + rand() * 6, 1 + rand() * 6)
            part.CFrame = CFrame.new(rand() * 200 - 100, rand() * 200 - 100, rand() * 200 - 100) * CFrame.Angles(rand() * 6, rand() * 6, rand() * 6)
            part.Parent = workspace
            parts[i] = part
        end
        local params = RaycastParams.new()
        params.FilterDescendantsInstances = { parts[1], parts[2] }
        local rays = {}
        for i = 1, 300 do
            local origin = Vector3.new(rand() * 240 - 120, rand() * 240 - 120, rand() * 240 - 120)
            local target = Vector3.new(rand() * 200 - 100, rand() * 200 - 100, rand() * 200 - 100)
            local direction = (target - origin) * 1.5
            rays[i] = if i % 2 == 0 then Ray.new(origin, direction) else { Origin = origin, Direction = direction }
        end
        task.spawn(function()
            local results = workspace:BulkRaycastAsync(rays, params)
            local same, hits = 0, 0
            for i, ray in rays do
                local expected = workspace:Raycast(ray.Origin, ray.Direction, params)
                local actual = results[i]
                if expected == nil and actual == nil then
                    same += 1
                elseif expected and actual and expected.Instance == actual.Instance and expected.Distance == actual.Distance and expected.Position == actual.Position and expected.Normal == actual.Normal then
                    same += 1
                    hits += 1
                end
            end
            print("bulk", same, #rays, hits > 20)
            local empty = workspace:BulkRaycastAsync({})
            print("empty", #empty)
            local ok, message = pcall(function()
                return workspace:BulkRaycastAsync({ 5 })
            end)
            print("bad", ok, string.find(tostring(message), "rays%[1%]") ~= nil)
        end)
        print("caller continued")
        "#,
    );
    harness.expect_printed(&["caller continued", "bulk 300 300 true", "empty 0", "bad false true"]);
}

#[test]
fn raycasts_pivots_impulses_and_lighting_from_luau() {
    let harness = Harness::new();
    harness.run(
        r#"
        local floor = Instance.new("Part")
        floor.Name = "Floor"
        floor.Size = Vector3.new(20, 1, 20)
        floor.Position = Vector3.new(0, -0.5, 0)
        floor.Parent = workspace
        local crate = Instance.new("Part")
        crate.Name = "Crate"
        crate.Size = Vector3.new(2, 2, 2)
        crate.Position = Vector3.new(0, 3, 0)
        crate.Parent = workspace

        local hit = workspace:Raycast(Vector3.new(0, 10, 0), Vector3.new(0, -50, 0))
        print(hit.Instance.Name, hit.Position.Y, hit.Normal.Y, hit.Distance)
        local params = RaycastParams.new()
        params.FilterDescendantsInstances = { crate }
        local below = workspace:Raycast(Vector3.new(0, 10, 0), Vector3.new(0, -50, 0), params)
        print(below.Instance.Name, below.Position.Y)
        params.FilterType = "Include"
        print(workspace:Raycast(Vector3.new(5, 10, 5), Vector3.new(0, -50, 0), params))

        crate.Pivot = CFrame.new(0, -1, 0)
        crate:PivotTo(CFrame.new(10, 0, 0))
        print(crate.Position.X, crate.Position.Y, crate:GetPivot().Position.Y)
        crate.Force = Vector3.new(0, 100, 0)
        crate:ApplyImpulse(Vector3.new(1, 0, 0))
        print(crate.Force.Y)

        local lighting = game:GetService("LightingService")
        local clock = Instance.new("TimeOfDay")
        clock.Parent = lighting:FindFirstChildOfClass("Skybox")
        clock:SetMinutesAfterMidnight(12 * 60)
        print(clock.ClockTime, clock:GetSunDirection().Y > 0.8)
        local light = Instance.new("SpotLight")
        light.Face = "Top"
        light.Brightness = 3
        light.Parent = crate
        print(light.Face.Name, light.Brightness, light:IsA("Light"))
        "#,
    );
    harness.expect_printed(&["Crate 4 1 6", "Floor 0", "nil", "10 1 0", "100", "12 true", "Top 3 true"]);
}

#[test]
fn user_input_service_fires_roblox_style_events() {
    use shade_core::datatypes::Vector3;
    use shade_core::enums::{KeyCode, UserInputState, UserInputType};
    use shade_core::input::{InputMessage, InputObjectData, InputPhase, update_snapshot};

    let harness = Harness::new();
    harness.run(
        r#"
        local UserInputService = game:GetService("UserInputService")
        UserInputService.InputBegan:BindAction("keys", function(input, processed)
            if input.KeyCode == Enum.KeyCode.W then
                print("began", input.UserInputType.Name, input.UserInputState.Name, processed, UserInputService:IsKeyDown(Enum.KeyCode.W), UserInputService:IsKeyDown("S"))
            end
        end)
        UserInputService.InputChanged:BindAction("mouse", function(input)
            if input.UserInputType == Enum.UserInputType.MouseMovement then
                local location = UserInputService:GetMouseLocation()
                print("moved", input.Delta.X, location.X, location.Y, typeof(location))
            end
        end)
        UserInputService.GamepadConnected:BindAction("pad", function(gamepad)
            print("gamepad", gamepad.Name)
        end)
        "#,
    );
    update_snapshot(|snapshot| {
        snapshot.keys.insert(KeyCode::W);
        snapshot.mouse_position = bevy::math::Vec2::new(120.0, 80.0);
    });
    harness.runtime.dispatch_input(vec![
        InputMessage::Input {
            phase: InputPhase::Began,
            object: InputObjectData {
                input_type: UserInputType::Keyboard,
                key_code: KeyCode::W,
                state: UserInputState::Begin,
                position: Vector3::ZERO,
                delta: Vector3::ZERO,
            },
            processed: false,
        },
        InputMessage::Input {
            phase: InputPhase::Changed,
            object: InputObjectData {
                input_type: UserInputType::MouseMovement,
                key_code: KeyCode::Unknown,
                state: UserInputState::Change,
                position: Vector3::new(120.0, 80.0, 0.0),
                delta: Vector3::new(4.0, 0.0, 0.0),
            },
            processed: true,
        },
        InputMessage::GamepadConnected(UserInputType::Gamepad1),
    ]);
    harness.expect_printed(&["began Keyboard Begin false true false", "moved 4 120 80 Vector2", "gamepad Gamepad1"]);

    update_snapshot(|snapshot| {
        snapshot.viewport_size = bevy::math::Vec2::new(800.0, 600.0);
        snapshot.mouse_position = bevy::math::Vec2::new(400.0, 300.0);
    });
    let mouse_harness = Harness::new();
    mouse_harness.run(
        r#"
        local UserInputService = game:GetService("UserInputService")
        local GameUI = game:GetService("GameUI")
        local camera = workspace.CurrentCamera
        camera.CFrame = CFrame.lookAt(Vector3.new(0, 10, 20), Vector3.new(0, 10, 0))
        local target = Instance.new("Part")
        target.Name = "Target"
        target.Anchored = true
        target.Size = Vector3.new(8, 8, 2)
        target.Position = Vector3.new(0, 10, 0)
        target.Parent = workspace
        local mouse = UserInputService:GetMouse()
        print(mouse.Target and mouse.Target.Name, math.round(mouse.Hit.Position.Z), mouse.TargetSurface.Name, mouse.ViewSizeX, typeof(mouse.UnitRay))
        mouse.TargetFilter = target
        print(mouse.Target, mouse.TargetFilter == target)
        mouse.Button1Down:BindAction("click", function()
            print("clicked")
        end)
        local ray = camera:ViewportPointToRay(400, 300)
        print(math.round(ray.Direction.Z), typeof(ray), math.round(ray:Distance(Vector3.new(3, 10, 0))))
        local point, visible = camera:WorldToViewportPoint(Vector3.new(0, 10, 0))
        print(math.round(point.X), math.round(point.Y), visible, camera.ViewportSize.Y)
        local bounds, onScreen = camera:GetScreenBounds(target)
        print(typeof(bounds), onScreen, bounds.Min.X < 400 and bounds.Max.X > 400, camera:IsOnScreen(target))
        print(camera:GetScreenBounds(Instance.new("Model")))
        print(GameUI:GetViewportSize().X)
        GameUI.ViewportSizeChanged:BindAction("resize", function(size)
            print("resized", size.X, size.Y)
        end)
        GameUI.WindowFocusReleased:BindAction("blur", function()
            print("focus lost")
        end)
        GameUI.WindowFocused:BindAction("focus", function()
            print("focus gained")
        end)
        print("uis focus", pcall(function()
            return UserInputService.WindowFocused
        end))
        "#,
    );
    mouse_harness.runtime.dispatch_input(vec![
        InputMessage::Input {
            phase: InputPhase::Began,
            object: InputObjectData {
                input_type: UserInputType::MouseButton1,
                key_code: KeyCode::Unknown,
                state: UserInputState::Begin,
                position: Vector3::ZERO,
                delta: Vector3::ZERO,
            },
            processed: false,
        },
        InputMessage::Viewport(bevy::math::Vec2::new(1024.0, 768.0)),
        InputMessage::Focus(false),
        InputMessage::Focus(true),
    ]);
    mouse_harness.expect_printed(&[
        "Target 1 Back 800 Ray",
        "nil true",
        "-1 Ray 3",
        "400 300 true 600",
        "Rect true true true",
        "nil false",
        "800",
        &mouse_harness.printed().get(7).cloned().unwrap_or_default(),
        "clicked",
        "resized 1024 768",
        "focus lost",
        "focus gained",
    ]);
    assert!(mouse_harness.printed()[7].starts_with("uis focus false"), "{}", mouse_harness.printed()[7]);
}

#[test]
fn asset_properties_take_asset_references() {
    let harness = Harness::new();
    std::fs::create_dir_all(harness.root.join("assets/textures")).unwrap();
    std::fs::write(harness.root.join("assets/textures/rock.png"), b"png").unwrap();
    harness.run(
        r#"
        local AssetService = game:GetService("AssetService")
        local material = Instance.new("Material")
        print(material.ColorMap)
        print(pcall(function() material.ColorMap = "textures/rock.png" end))
        local rock = AssetService:GetAsset("textures/rock.png")
        material.ColorMap = rock
        print(material.ColorMap.Path, material.ColorMap.Kind, material.ColorMap.Name, typeof(material.ColorMap))
        print(pcall(function() material.Shader = rock end))
        print(pcall(function() AssetService:GetAsset("textures/missing.png") end))
        material.ColorMap = nil
        print(material.ColorMap)
        "#,
    );
    let lines = harness.printed();
    harness.expect_printed(&[
        "nil",
        &lines.get(1).cloned().unwrap_or_default(),
        "textures/rock.png Image rock AssetRef",
        &lines.get(3).cloned().unwrap_or_default(),
        &lines.get(4).cloned().unwrap_or_default(),
        "nil",
    ]);
    assert!(lines[1].starts_with("false") && lines[1].contains("AssetService:GetAsset"), "{}", lines[1]);
    assert!(lines[3].starts_with("false") && lines[3].contains("Shader asset"), "{}", lines[3]);
    assert!(lines[4].starts_with("false") && lines[4].contains("was not found"), "{}", lines[4]);
}

#[test]
fn shader_image_parameters_work_on_every_shader_class() {
    let harness = Harness::new();
    std::fs::create_dir_all(harness.root.join("assets/textures")).unwrap();
    std::fs::write(harness.root.join("assets/textures/dots.png"), b"png").unwrap();
    std::fs::write(harness.root.join("assets/notes.txt"), b"notes").unwrap();
    harness.run(
        r#"
        local AssetService = game:GetService("AssetService")
        local dots = AssetService:GetAsset("textures/dots.png")
        for _, class in {"Material", "Shadable", "EffectMedium", "EffectMedium2D"} do
            local item = Instance.new(class)
            local before = item:GetTexture("Pattern")
            item:SetTexture("Pattern", dots)
            local got = item:GetTexture("Pattern")
            local cloned = item:Clone():GetTexture("Pattern")
            item:SetTexture("Pattern", nil)
            local reset = item:GetTexture("Pattern")
            item:SetTexture("Pattern", dots)
            item:ClearTexture("Pattern")
            print(class, before, typeof(got), got.Path, got == dots, cloned.Path, reset, item:GetTexture("Pattern"))
        end
        local shadable = Instance.new("Shadable")
        print(pcall(function() shadable:SetTexture("Pattern", "textures/dots.png") end))
        print(pcall(function() shadable:SetTexture("Pattern", AssetService:GetAsset("notes.txt")) end))
        print(pcall(function() shadable:SetTexture("  ", dots) end))
        print(pcall(function() shadable:SetTexture("Pattern", Instance.new("Folder")) end))
        local canvas = Instance.new("EditableImage")
        shadable:SetTexture("Canvas", canvas)
        local reference = shadable:GetTexture("Canvas")
        print(string.sub(reference.Path, 1, 11), reference.Path == tostring(canvas.Image))
        local material = Instance.new("Material")
        material:SetTexture("Canvas", reference)
        print(material:GetTexture("Canvas") == reference)
        print(pcall(function() Instance.new("Part"):SetTexture("Pattern", dots) end))
        "#,
    );
    let lines = harness.printed();
    let line = |index: usize| lines.get(index).cloned().unwrap_or_default();
    harness.expect_printed(&[
        "Material nil AssetRef textures/dots.png true textures/dots.png nil nil",
        "Shadable nil AssetRef textures/dots.png true textures/dots.png nil nil",
        "EffectMedium nil AssetRef textures/dots.png true textures/dots.png nil nil",
        "EffectMedium2D nil AssetRef textures/dots.png true textures/dots.png nil nil",
        &line(4),
        &line(5),
        &line(6),
        &line(7),
        &line(8),
        "true",
        &line(10),
    ]);
    assert!(lines[4].starts_with("false") && lines[4].contains("AssetService:GetAsset"), "{}", lines[4]);
    assert!(lines[5].starts_with("false") && lines[5].contains("needs an image asset"), "{}", lines[5]);
    assert!(lines[6].starts_with("false") && lines[6].contains("needs a texture name"), "{}", lines[6]);
    assert!(lines[7].starts_with("false") && lines[7].contains("not a Folder"), "{}", lines[7]);
    assert_eq!(lines[8], "editable:// true");
    assert!(lines[10].starts_with("false"), "{}", lines[10]);
}

#[test]
fn animators_play_tracks_on_anchored_rigs() {
    use shade_core::animation::{AnimationData, AnimationEvent, EasingStyle, EventValue, Key, Pose};

    let harness = Harness::new();
    let mut data = AnimationData { name: String::from("Wave"), length: 1.0, ..AnimationData::default() };
    let track = data.track_mut("Arm");
    let mut start = Key::new(0.0, &Pose::default());
    start.easing.style = EasingStyle::Linear;
    track.keys.push(start);
    track.keys.push(Key::new(1.0, &Pose { position: bevy::math::Vec3::new(0.0, 4.0, 0.0), ..Pose::default() }));
    let mut values = std::collections::BTreeMap::new();
    values.insert(String::from("power"), EventValue::Number(3.0));
    data.events.push(AnimationEvent { time: 0.25, name: String::from("Swing"), values });
    std::fs::create_dir_all(harness.root.join("assets/animations")).unwrap();
    std::fs::write(harness.root.join("assets/animations/Wave.shadanim"), data.to_json()).unwrap();
    harness.run(
        r#"
        local AssetService = game:GetService("AssetService")
        local model = Instance.new("Model")
        model.Parent = workspace
        local root = Instance.new("Part")
        root.Name = "Root"
        root.Anchored = true
        root.Parent = model
        local arm = Instance.new("Part")
        arm.Name = "Arm"
        arm.Position = Vector3.new(0, 2, 0)
        arm.Parent = model
        local controller = Instance.new("AnimationController", model)
        local animator = Instance.new("Animator", controller)
        local animation = Instance.new("Animation")
        animation.AnimationId = AssetService:GetAsset("animations/Wave.shadanim")
        print(pcall(function() return animator:LoadAnimation(animation) end))
        model.PrimaryPart = root
        local track = animator:LoadAnimation(animation)
        track.KeyframeReached:BindAction("events", function(name, power)
            print("event", name, power)
        end)
        track:Play(0)
        print("loaded", track.Length, track.IsPlaying)
        "#,
    );
    harness.pump_until(|harness| harness.printed().len() >= 2);
    shade_core::animation::step_all(harness.game.instance(), 0.5);
    harness.pump_for(Duration::from_millis(20));
    let arm = harness.game.workspace().unwrap().find_first_child("Model", false).unwrap().find_first_child("Arm", false).unwrap();
    let position = arm.get_property("Position").unwrap().vector3_value().unwrap();
    let lines = harness.printed();
    assert!(lines[0].starts_with("false") && lines[0].contains("PrimaryPart"), "{}", lines[0]);
    assert_eq!(&lines[1..], ["loaded 1 true", "event Swing 3"]);
    assert!((position.y - 4.0).abs() < 1e-3, "arm moved halfway up, got {position}");
}

#[test]
fn trails_are_created_configured_and_cleared_from_luau() {
    let harness = Harness::new();
    harness.run(
        r#"
        local part = Instance.new("Part")
        part.Parent = workspace
        local trail = Instance.new("Trail")
        trail.Point0 = Vector3.new(0, 1, 0)
        trail.Color = ColorSequence.new(Color3.new(1, 0, 0), Color3.new(0, 0, 1))
        trail.Transparency = NumberSequence.new(0, 1)
        trail.WidthScale = NumberSequence.new(1, 0.5)
        trail.TextureMode = Enum.TextureMode.Wrap
        trail.Lifetime = 100
        trail.Parent = part
        print(trail.Point0, trail.Lifetime, trail.TextureMode, trail.Enabled, trail.MaxLength, trail.FaceCamera)
        local copy = part:Clone()
        print(copy.Trail.TextureMode.Name, copy.Trail.Color.Keypoints[2].Value, copy.Trail.Transparency.Keypoints[2].Value)
        print(pcall(function() trail.TextureMode = "Sideways" end))
        "#,
    );
    let printed = {
        harness.pump_until(|harness| harness.printed().len() >= 3 || !harness.lines(OutputLevel::Error).is_empty());
        harness.printed()
    };
    assert_eq!(printed[..2], ["0, 1, 0 20 Enum.TextureMode.Wrap true 0 false", "Wrap 0, 0, 1 1"]);
    assert!(printed[2].starts_with("false"), "{}", printed[2]);
    let trail = harness.game.workspace().unwrap().instance().find_first_child("Part", false).unwrap().find_first_child_of_class("Trail").unwrap();
    let state = trail.with_state(|state: &shade_core::instance::trail::TrailState| state.clone()).unwrap();
    trail.with_extra(|path: &mut shade_core::trail::TrailPath| {
        path.step(0.0, Some((bevy::math::Vec3::ZERO, bevy::math::Vec3::Y)), &state);
        path.step(0.1, Some((bevy::math::Vec3::X, bevy::math::Vec3::new(1.0, 1.0, 0.0))), &state);
        assert!(path.point_count() >= 2);
    });
    harness.run(r#"workspace.Part.Trail:Clear() print("cleared")"#);
    harness.pump_until(|harness| harness.printed().len() >= 4);
    assert!(trail.existing_extra(|path: &mut shade_core::trail::TrailPath| path.is_empty()).unwrap());
}

#[test]
fn bone_rigs_rotate_parts_around_bone_offsets() {
    use shade_core::animation::{AnimationData, EasingStyle, Key, Pose};

    let harness = Harness::new();
    let mut data = AnimationData { name: String::from("Raise"), length: 1.0, ..AnimationData::default() };
    let track = data.track_mut("Shoulder");
    let mut start = Key::new(0.0, &Pose::default());
    start.easing.style = EasingStyle::Linear;
    track.keys.push(start);
    let raised = bevy::math::Quat::from_rotation_z(std::f32::consts::PI);
    track.keys.push(Key::new(1.0, &Pose { rotation: raised, ..Pose::default() }));
    std::fs::create_dir_all(harness.root.join("assets/animations")).unwrap();
    std::fs::write(harness.root.join("assets/animations/Raise.shadanim"), data.to_json()).unwrap();
    harness.run(
        r#"
        local AssetService = game:GetService("AssetService")
        local model = Instance.new("Model")
        model.Name = "Rig"
        model.Parent = workspace
        local root = Instance.new("Part")
        root.Name = "Root"
        root.Anchored = true
        root.Position = Vector3.new(0, 3, 0)
        root.Parent = model
        model.PrimaryPart = root
        local shoulder = Instance.new("Bone")
        shoulder.Name = "Shoulder"
        shoulder.CFrame = CFrame.new(1.5, 1, 0)
        shoulder.Parent = root
        local arm = Instance.new("Part")
        arm.Name = "Arm"
        arm.Anchored = true
        arm.Size = Vector3.new(1, 2, 1)
        arm.Position = Vector3.new(1.5, 3, 0)
        arm.Parent = shoulder
        local sword = Instance.new("Part")
        sword.Name = "Sword"
        sword.Size = Vector3.new(0.4, 3, 0.4)
        sword.Position = Vector3.new(1.5, 0.5, 0)
        sword.Parent = model
        local weld = Instance.new("Weld")
        weld.Part0 = arm
        weld.Part1 = sword
        weld.C0 = CFrame.new(0, -2.5, 0)
        weld.Parent = sword
        local animator = Instance.new("Animator", Instance.new("AnimationController", model))
        local animation = Instance.new("Animation")
        animation.AnimationId = AssetService:GetAsset("animations/Raise.shadanim")
        local track = animator:LoadAnimation(animation)
        track:Play(0)
        print("ready")
        "#,
    );
    harness.pump_until(|harness| !harness.printed().is_empty());
    shade_core::animation::step_all(harness.game.instance(), 0.5);
    let rig = harness.game.workspace().unwrap().find_first_child("Rig", false).unwrap();
    let arm = rig.find_first_child("Arm", true).unwrap();
    let shoulder = rig.find_first_child("Shoulder", true).unwrap();
    let position = arm.get_property("Position").unwrap().vector3_value().unwrap();
    assert!((position.x - 2.5).abs() < 1e-3 && (position.y - 4.0).abs() < 1e-3, "arm swings out around the shoulder, got {position}");
    let transform = shoulder.get_property("Transform").unwrap();
    assert_ne!(transform, shade_core::instance::Variant::CFrame(shade_core::datatypes::CFrame::IDENTITY));
    shade_core::physics::solve_kinematic_welds(harness.game.instance(), true);
    harness.run(
        r#"
        local rig = workspace.Rig
        local shoulder = rig.Root.Shoulder
        local tip = shoulder.TransformedWorldCFrame * CFrame.new(0, -2, 0)
        print("pose", shoulder.WorldPosition.X, shoulder.TransformedWorldCFrame.Position.Y, math.round(shoulder.Arm.Position.X * 10) / 10, math.round(tip.Position.X * 10) / 10, math.round(rig.Sword.Position.X * 10) / 10)
        "#,
    );
    harness.pump_until(|harness| harness.printed().len() >= 2);
    assert_eq!(harness.printed().last().map(String::as_str), Some("pose 1.5 4 2.5 3.5 5"));
    let sword = rig.find_first_child("Sword", true).unwrap();
    let sword_position = sword.get_property("Position").unwrap().vector3_value().unwrap();
    assert!((sword_position.x - 5.0).abs() < 1e-3 && (sword_position.y - 4.0).abs() < 1e-3, "the welded sword follows the raised arm, got {sword_position}");
    shade_core::animation::step_all(harness.game.instance(), 0.5);
    let position = arm.get_property("Position").unwrap().vector3_value().unwrap();
    assert!((position.x - 1.5).abs() < 1e-3 && (position.y - 3.0).abs() < 1e-3, "arm returns to rest when the track ends, got {position}");
    assert_eq!(shoulder.get_property("Transform").unwrap(), shade_core::instance::Variant::CFrame(shade_core::datatypes::CFrame::IDENTITY));
}

static PACK_MOUNT: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[test]
fn asset_service_reports_optional_paks_and_installed_assets() {
    let _mounted = PACK_MOUNT.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let harness = Harness::new();
    let mut files = std::collections::BTreeMap::new();
    files.insert(String::from("assets/base/readme.txt"), shade_core::pack::PackSource::Bytes(b"base".to_vec()));
    files.insert(String::from("assets/dlc/forest/forest.json"), shade_core::pack::PackSource::Bytes(b"{}".to_vec()));
    let groups = shade_core::pack::PakGroups::resolve(vec![shade_core::pack::MetaSource {
        folder: String::from("assets/dlc/forest"),
        file: harness.root.join("assets/dlc/forest/.meta"),
        shown: String::from("assets/dlc/forest/.meta"),
        text: String::from(r#"{"name": "forest", "required": false}"#),
    }])
    .unwrap();
    let key = shade_core::pack::random_key();
    let build = shade_core::pack::PackBuild { data: &harness.root, key, cache: None, reuse: &[], groups: &groups };
    shade_core::pack::build_packs(&build, &files, &|| false).unwrap();
    std::fs::remove_file(shade_core::pack::pak_path(&harness.root, 1, Some("forest"))).unwrap();
    shade_core::pack::mount(&harness.root, key).unwrap();
    harness.run(
        r#"
        local AssetService = game:GetService("AssetService")
        print("base", AssetService:IsAsset("base/readme.txt"), AssetService:ReadAsync("base/readme.txt"))
        print("dlc", AssetService:IsAsset("dlc/forest/forest.json"), AssetService:IsPakInstalled("forest"))
        print("other", AssetService:IsAsset("base"), AssetService:IsAsset("../project.shade"), AssetService:IsAsset("nope.txt"))
        local paks = AssetService:GetPaks()
        print("paks", #paks, paks[1].Name, paks[1].Required, paks[1].Installed, paks[2].Name, paks[2].Required, paks[2].Installed)
        print("read", pcall(function() return AssetService:ReadAsync("dlc/forest/forest.json") end))
        "#,
    );
    harness.expect_printed(&[
        "base true base",
        "dlc false false",
        "other false false false",
        "paks 2 forest false false 0002 true true",
        "read false Asset dlc/forest/forest.json is in paks/forest.shadepak, which is not installed",
    ]);
}

#[test]
fn packed_builds_run_bytecode_and_read_assets() {
    let _mounted = PACK_MOUNT.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let harness = Harness::new();
    let mut files = std::collections::BTreeMap::new();
    let source = br#"print("from bytecode", script.Name)"#;
    files.insert(String::from("scripts/Packed.luau"), shade_core::scripting::compile_bytecode(source).unwrap());
    files.insert(String::from("assets/notes/readme.txt"), b"packed asset".to_vec());
    files.insert(String::from("assets/data/levels.json"), br#"{"levels":3}"#.to_vec());
    let key = shade_core::pack::random_key();
    shade_core::pack::write_pack(&harness.root.join(shade_core::pack::PACK_FILE), &files, key).unwrap();
    shade_core::pack::mount(&harness.root, key).unwrap();
    let script = Script::new();
    script.set_name("Packed").unwrap();
    script.set_source_path("scripts/Packed.luau");
    script.set_parent(Some(harness.game.script_service().unwrap().instance())).unwrap();
    harness.runtime.run_script(script.instance());
    harness.run(
        r#"
        local AssetService = game:GetService("AssetService")
        print(AssetService:LoadAsync("notes/readme.txt"):ToString())
        print("read", AssetService:ReadAsync("data/levels.json"))
        "#,
    );
    harness.pump_until(|harness| harness.printed().len() >= 3);
    let mut lines = harness.printed();
    lines.sort();
    assert_eq!(lines, ["from bytecode Packed", "packed asset", r#"read {"levels":3}"#]);
}

#[test]
fn read_async_returns_any_asset_file_as_raw_text() {
    let harness = Harness::new();
    let data = harness.root.join("assets").join("data");
    std::fs::create_dir_all(&data).unwrap();
    std::fs::write(data.join("items.json"), "{\"sword\": 12}\n").unwrap();
    std::fs::write(data.join("map.level"), "##..\n#..#").unwrap();
    harness.run(
        r#"
        local AssetService = game:GetService("AssetService")
        local json = AssetService:ReadAsync("data/items.json")
        print("json", json == '{"sword": 12}\n', typeof(json))
        local level = AssetService:ReadAsync("data/map.level")
        print("custom", #level, string.split(level, "\n")[2])
        print("missing", pcall(function() return AssetService:ReadAsync("data/nope.txt") end))
        print("folder", (pcall(function() return AssetService:ReadAsync("data") end)))
        print("escape", (pcall(function() return AssetService:ReadAsync("../project.shade") end)))
        "#,
    );
    harness.expect_printed(&["json true string", "custom 9 #..#", "missing false Asset data/nope.txt was not found", "folder false", "escape false"]);
}

#[test]
fn destroying_scripts_and_animators_releases_their_connections() {
    use shade_core::animation::{AnimationData, Key, Pose};

    let harness = Harness::new();
    let target = shade_core::instance::Part::new();
    target.set_name("Target").unwrap();
    target.set_parent(Some(harness.game.workspace().unwrap().instance())).unwrap();
    harness.write(
        "scripts/Owner.luau",
        r#"
        local UserInputService = game:GetService("UserInputService")
        UserInputService.InputBegan:BindAction("owned", function() end)
        workspace.Target.Changed:BindAction("owned", function() end)
        print("bound")
        "#,
    );
    let owner = Script::new();
    owner.set_name("Owner").unwrap();
    owner.set_source_path("scripts/Owner.luau");
    owner.set_parent(Some(harness.game.script_service().unwrap().instance())).unwrap();
    harness.runtime.run_script(owner.instance());
    harness.pump_until(|harness| harness.output.contains("bound"));
    assert!(target.signals().changed.has_bindings());
    owner.destroy().unwrap();
    assert!(!target.signals().changed.has_bindings(), "the destroyed script's Changed binding is released");
    harness.run(
        r#"
        print("input bound", game:GetService("UserInputService").InputBegan:FindBinding("owned") ~= nil)
        "#,
    );
    harness.pump_until(|harness| harness.output.contains("input bound"));
    assert!(harness.output.contains("input bound false"), "{:#?}", harness.output.snapshot());

    let mut data = AnimationData { name: String::from("Idle"), length: 1.0, looped: true, ..AnimationData::default() };
    data.track_mut("Arm").keys.push(Key::new(0.0, &Pose::default()));
    std::fs::create_dir_all(harness.root.join("assets/animations")).unwrap();
    std::fs::write(harness.root.join("assets/animations/Idle.shadanim"), data.to_json()).unwrap();
    harness.run(
        r#"
        local model = Instance.new("Model")
        model.Name = "Rig"
        model.Parent = workspace
        local root = Instance.new("Part")
        root.Anchored = true
        root.Parent = model
        model.PrimaryPart = root
        local arm = Instance.new("Part")
        arm.Name = "Arm"
        arm.Parent = model
        local animator = Instance.new("Animator", Instance.new("AnimationController", model))
        local animation = Instance.new("Animation")
        animation.AnimationId = game:GetService("AssetService"):GetAsset("animations/Idle.shadanim")
        local track = animator:LoadAnimation(animation)
        track.DidLoop:BindAction("loop", function() end)
        track:Play(0)
        _G_track = track
        print("track playing", track.IsPlaying)
        animator:Destroy()
        print("after destroy", track.IsPlaying, track.DidLoop:FindBinding("loop") ~= nil)
        "#,
    );
    harness.pump_until(|harness| harness.output.contains("after destroy"));
    assert!(harness.output.contains("after destroy false false"), "{:#?}", harness.output.snapshot());
}

fn sine_wav(seconds: f32, rate: u32) -> Vec<u8> {
    let frames = (seconds * rate as f32) as u32;
    let data_len = frames * 2;
    let mut bytes = Vec::with_capacity(44 + data_len as usize);
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&(36 + data_len).to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt ");
    bytes.extend_from_slice(&16u32.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&rate.to_le_bytes());
    bytes.extend_from_slice(&(rate * 2).to_le_bytes());
    bytes.extend_from_slice(&2u16.to_le_bytes());
    bytes.extend_from_slice(&16u16.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&data_len.to_le_bytes());
    for index in 0..frames {
        let sample = ((index as f32 / rate as f32 * std::f32::consts::TAU * 440.0).sin() * 12000.0) as i16;
        bytes.extend_from_slice(&sample.to_le_bytes());
    }
    bytes
}

#[test]
fn sounds_play_tick_and_end_and_wires_build_paths() {
    let harness = Harness::new();
    std::fs::create_dir_all(harness.root.join("assets/audio")).unwrap();
    std::fs::write(harness.root.join("assets/audio/tone.wav"), sine_wav(1.0, 22050)).unwrap();
    let assets = harness.root.join("assets");
    harness.run(
        r#"
        local AssetService = game:GetService("AssetService")
        local sound = Instance.new("Sound")
        sound.Name = "Tone"
        sound.SoundId = AssetService:GetAsset("audio/tone.wav")
        sound.Parent = workspace
        local ticks = 0
        sound.Played:BindAction("played", function() print("played") end)
        sound:OnTick(0.25):BindAction("tick", function()
            ticks += 1
        end)
        sound.Ended:BindAction("ended", function() print("ended after", ticks, "ticks", sound.Playing) end)

        local emitter = Instance.new("SoundEmitter", workspace)
        local muffle = Instance.new("SoundLowPass", workspace)
        local echo = Instance.new("SoundEcho", workspace)
        local output = Instance.new("SoundOutput", workspace)
        local function wire(source, target)
            local link = Instance.new("Wire", workspace)
            link.SourceInstance = source
            link.TargetInstance = target
        end
        wire(emitter, muffle)
        wire(muffle, echo)
        wire(echo, output)
        wire(emitter, output)
        print("ready", typeof(sound.Stopped), typeof(emitter.Ended))
        "#,
    );
    harness.pump_until(|harness| harness.output.contains("ready"));
    let listener = shade_core::datatypes::CFrame::IDENTITY;
    let deadline = Instant::now() + Duration::from_secs(5);
    let tone = harness.game.workspace().unwrap().find_first_child("Tone", false).unwrap();
    while tone.get_property("TimeLength").unwrap().number_value().unwrap() < 0.99 {
        assert!(Instant::now() < deadline, "the wav never decoded");
        shade_core::sound::step(Some(harness.game.instance()), &[], Some(&assets), listener, 0.0);
        std::thread::sleep(Duration::from_millis(5));
    }
    harness.run(r#"workspace.Tone:Play()"#);
    harness.pump_until(|harness| harness.output.contains("played"));
    for _ in 0..30 {
        shade_core::sound::step(Some(harness.game.instance()), &[], Some(&assets), listener, 0.05);
        harness.runtime.step();
    }
    harness.pump_until(|harness| harness.output.contains("ended after"));
    assert!(harness.output.contains("ended after 4 ticks false"), "{:#?}", harness.output.snapshot());

    let emitter = harness.game.workspace().unwrap().find_first_child_of_class("SoundEmitter").unwrap();
    let mut paths: Vec<Vec<&'static str>> = shade_core::sound::wired_outputs(&emitter, harness.game.instance()).into_iter().map(|(effects, _)| effects).collect();
    paths.sort();
    assert_eq!(paths, vec![vec![], vec!["SoundLowPass", "SoundEcho"]]);
}

#[test]
fn wired_sounds_expose_parameters_events_and_dampening() {
    use shade_core::sound::graph::{NodeValue, SoundGraph};
    let harness = Harness::new();
    std::fs::create_dir_all(harness.root.join("assets/sounds")).unwrap();
    let mut graph = SoundGraph::new();
    let parameter = graph.add_node("Parameter", [0.0, 0.0]);
    graph.set_value(parameter, "Name", NodeValue::Text(String::from("Pitch")));
    graph.set_value(parameter, "Default", NodeValue::Number(220.0));
    let oscillator = graph.nodes.iter().find(|node| node.kind == "Oscillator").map(|node| node.id).unwrap();
    graph.connect(parameter, "Value", oscillator, "Frequency");
    let loudness = graph.add_node("Parameter", [0.0, 0.0]);
    graph.set_value(loudness, "Name", NodeValue::Text(String::from("Loudness")));
    graph.set_value(loudness, "Default", NodeValue::Number(0.5));
    let output = graph.nodes.iter().find(|node| node.kind == "Output").map(|node| node.id).unwrap();
    graph.connect(loudness, "Value", output, "Volume");
    std::fs::write(harness.root.join("assets/sounds/test.shadsg"), graph.to_json()).unwrap();
    let assets = harness.root.join("assets");
    harness.run(
        r#"
        local AssetService = game:GetService("AssetService")
        local SoundService = game:GetService("SoundService")
        SoundService.SoundDampeningMode = Enum.SoundDampeningMode.SewerPipe
        local wired = Instance.new("WiredSound")
        wired.Name = "Wired"
        wired.Graph = AssetService:GetAsset("sounds/test.shadsg")
        wired.Parent = workspace
        local ticks = 0
        wired:OnTick(0.1):BindAction("tick", function()
            ticks += 1
            if ticks == 3 then print("three ticks", wired.TimePosition > 0.25) end
        end)
        wired:GetEventSignal("Hit"):BindAction("hit", function(value) print("hit", value) end)
        wired.SoundEvent:BindAction("any", function(name, value) print("event", name, value) end)
        wired:SetParameter("Pitch", 440)
        print("ready", wired:GetParameter("Pitch"), wired:GetParameter("Missing"), typeof(wired.SoundEvent), SoundService.SoundDampeningMode)
        wired.Stopped:BindAction("stopped", function() print("stopped", wired.Playing, wired.TimePosition) end)
        wired:Play()
        print("playing", wired.Playing)
        "#,
    );
    harness.pump_until(|harness| harness.output.contains("playing"));
    let output = harness.output.snapshot().into_iter().map(|entry| entry.message).collect::<Vec<_>>().join("\n");
    assert!(output.contains("ready 440 nil GameBindableInput Enum.SoundDampeningMode.SewerPipe"), "{output}");
    assert!(output.contains("playing true"), "{output}");
    let listener = shade_core::datatypes::CFrame::IDENTITY;
    let deadline = Instant::now() + Duration::from_secs(5);
    while !harness.output.contains("three ticks") {
        assert!(Instant::now() < deadline, "OnTick never fired: {:#?}", harness.output.snapshot());
        shade_core::sound::step(Some(harness.game.instance()), &[], Some(&assets), listener, 0.05);
        harness.runtime.step();
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(harness.output.contains("three ticks true"), "{:#?}", harness.output.snapshot());
    harness.run(r#"print("default", workspace.Wired:GetParameter("Loudness"), workspace.Wired:GetParameter("Missing"))"#);
    harness.pump_until(|harness| harness.output.contains("default"));
    assert!(harness.output.contains("default 0.5 nil"), "{:#?}", harness.output.snapshot());
    harness.run(r#"workspace.Wired:Stop()"#);
    harness.pump_until(|harness| harness.output.contains("stopped"));
    assert!(harness.output.contains("stopped false 0"), "{:#?}", harness.output.snapshot());
}

#[test]
fn sound_occlusion_methods_validate_and_occlude_3d_sounds() {
    let harness = Harness::new();
    std::fs::create_dir_all(harness.root.join("assets/audio")).unwrap();
    std::fs::write(harness.root.join("assets/audio/hum.wav"), sine_wav(1.0, 22050)).unwrap();
    let assets = harness.root.join("assets");
    harness.run(
        r#"
        local SoundService = game:GetService("SoundService")
        local AssetService = game:GetService("AssetService")
        local function fails(callback, ...)
            local ok, message = pcall(callback, ...)
            return if ok then "no error" else "error"
        end
        local wall = Instance.new("Part")
        wall.Name = "Wall"
        wall.Anchored = true
        wall.Size = Vector3.new(10, 10, 1)
        wall.Position = Vector3.new(0, 0, -10)
        wall.Parent = workspace
        local glass = Instance.new("Material")
        glass.Name = "Glass"
        glass.Parent = workspace
        local speaker = Instance.new("Part")
        speaker.Anchored = true
        speaker.Size = Vector3.new(1, 1, 1)
        speaker.Position = Vector3.new(0, 0, -20)
        speaker.Parent = workspace
        local hum = Instance.new("Sound")
        hum.Name = "Hum"
        hum.SoundId = AssetService:GetAsset("audio/hum.wav")
        hum.Looped = true
        hum.Parent = speaker
        local music = Instance.new("Sound")
        music.Name = "Music"
        music.SoundId = AssetService:GetAsset("audio/hum.wav")
        music.Looped = true
        music.Parent = SoundService

        print("defaults", SoundService.SoundOcclusion, SoundService.OcclusionDefaultDampening, SoundService.OcclusionCutoff, SoundService:GetPartDampening(wall))
        print("checks",
            fails(SoundService.SetPartDampening, SoundService, glass, 0.5),
            fails(SoundService.SetPartDampening, SoundService, wall, 1.5),
            fails(SoundService.SetPartDampening, SoundService, wall, -0.1),
            fails(SoundService.SetPartDampening, SoundService, wall, 0 / 0),
            fails(SoundService.SetPartDampening, SoundService, wall),
            fails(SoundService.GetPartDampening, SoundService, nil),
            fails(SoundService.SetMaterialDampening, SoundService, wall, 0.5),
            fails(SoundService.ClearMaterialDampening, SoundService, wall),
            fails(SoundService.SetPartDampening, SoundService, wall, 1))
        SoundService:SetPartDampening(wall, 0.25)
        SoundService:SetMaterialDampening(glass, 1)
        print("stored", SoundService:GetPartDampening(wall), SoundService:GetMaterialDampening(glass), SoundService:GetPartDampening(speaker))
        SoundService:ClearMaterialDampening(glass)
        print("cleared", SoundService:GetMaterialDampening(glass))

        local behaviour = Instance.new("SoundBehaviour")
        print("parents",
            fails(function() behaviour.Parent = workspace end),
            fails(function() behaviour.Parent = SoundService end),
            fails(Instance.new, "SoundBehaviour", workspace),
            behaviour.Parent == nil)
        behaviour.Parent = wall
        local onGlass = Instance.new("SoundBehaviour", glass)
        print("placed", behaviour.Parent == wall, onGlass.Parent == glass, behaviour.Enabled, math.abs(behaviour.Dampening - 0.8) < 1e-6, math.abs(behaviour.Muffle - 0.8) < 1e-6,
            fails(function() onGlass.Parent = workspace end), onGlass.Parent == glass)
        behaviour.Enabled = false
        SoundService.SoundOcclusion = true
        hum:Play()
        music:Play()
        print("ready")
        "#,
    );
    harness.pump_until(|harness| harness.output.contains("ready"));
    let printed = harness.printed().join("\n");
    assert!(printed.contains("defaults false 0.5 400 nil"), "{printed}");
    assert!(printed.contains("checks error error error error error error error error no error"), "{printed}");
    assert!(printed.contains("stored 0.25 1 nil"), "{printed}");
    assert!(printed.contains("cleared nil"), "{printed}");
    assert!(printed.contains("parents error error error true"), "{printed}");
    assert!(printed.contains("placed true true true true true error true"), "{printed}");
    let workspace = harness.game.workspace().unwrap();
    let speaker_sound = workspace.instance().find_first_child("Hum", true).unwrap();
    let music = harness.game.instance().find_first_child("Music", true).unwrap();
    let listener = shade_core::datatypes::CFrame::IDENTITY;
    let step = |delta: f32| shade_core::sound::step(Some(harness.game.instance()), &[], Some(&assets), listener, delta);
    step(0.0);
    let hidden = shade_core::sound::occlusion_of(&speaker_sound).expect("a playing 3D sound behind a wall is occluded");
    assert!((hidden.gain - (1.0 - 0.25 * 0.7)).abs() < 1e-4, "the disabled SoundBehaviour falls back to SetPartDampening: {hidden:?}");
    assert!(hidden.cutoff < 10000.0, "{hidden:?}");
    assert!(shade_core::sound::occlusion_of(&music).is_none(), "sounds in SoundService are flat and never occluded");
    harness.run(r#"workspace.Wall:FindFirstChildOfClass("SoundBehaviour").Enabled = true"#);
    harness.pump_for(Duration::from_millis(20));
    for _ in 0..4 {
        step(0.05);
    }
    let walled = shade_core::sound::occlusion_of(&speaker_sound).unwrap();
    assert!((walled.gain - (1.0 - 0.8 * 0.7)).abs() < 1e-4, "an enabled SoundBehaviour wins over SetPartDampening: {walled:?}");
    assert!(walled.cutoff < hidden.cutoff);
    harness.run(r#"workspace.Wall.CanQuery = false"#);
    harness.pump_for(Duration::from_millis(20));
    for _ in 0..4 {
        step(0.05);
    }
    assert!(shade_core::sound::occlusion_of(&speaker_sound).unwrap().is_open(), "a wall that can't be queried doesn't block");
    harness.run(r#"game:GetService("SoundService").SoundOcclusion = false"#);
    harness.pump_for(Duration::from_millis(20));
    step(0.05);
    assert!(shade_core::sound::occlusion_of(&speaker_sound).is_none(), "turning occlusion off stops all occlusion work");
}

#[test]
fn voxels_draw_blend_warp_and_raycast_from_luau() {
    let harness = Harness::new();
    harness.run(
        r#"
        local voxels = game:GetService("VoxelService")
        local rock = Instance.new("Material")
        rock.Name = "Rock"
        local grass = Instance.new("Material")
        grass.Name = "Grass"
        local sand = Instance.new("Material")
        sand.Name = "Sand"
        local hill = voxels:NewChunk(Vector3.new(0, 0, 0), Vector3.new(20, 10, 20))
        hill.Shape = Enum.VoxelShape.Terrain
        hill.Material = rock
        local beach = voxels:NewChunk(Vector3.new(16, -3, 0), Vector3.new(14, 4, 20))
        beach.Material = sand
        local water = voxels:NewChunk(Vector3.new(30, -4, 0), Vector3.new(16, 2, 20))
        water.CanCollide = false
        local wave = Instance.new("WaveModifier")
        wave.Parent = water
        local graph = voxels:NewGraph()
        graph:Link(hill, beach, 3)
        graph:Add(water)
        graph:Layer(hill, grass, { MaxSlope = 40, Depth = 1.5 })
        print("chunks", #graph:GetChunks(), hill.Parent == voxels)
        voxels:Draw(graph)
        print("solid", voxels:IsSolid(Vector3.new(0, -4, 0)), voxels:IsSolid(Vector3.new(0, 30, 0)))
        print("beach", voxels:GetMaterial(Vector3.new(18, -3, 0)) == sand)
        local pool = voxels:NewChunk(Vector3.new(-60, -4, 0), Vector3.new(16, 2, 20))
        local calm = voxels:NewGraph()
        calm:Waves(pool, { { Amplitude = 1, Wavelength = 20, Speed = 0, Choppiness = 0 } })
        voxels:Draw(calm)
        local level = voxels:GetWaterLevel(Vector3.new(-55, -2, 0))
        print("waves", level ~= nil and math.abs(level + 2) < 0.3, pcall(function() calm:Waves(pool, { workspace }) end))
        local hit = workspace:Raycast(Vector3.new(0, 40, 0), Vector3.new(0, -80, 0))
        print("ray", hit ~= nil and hit.Instance == voxels, hit ~= nil and (hit.Material == grass or hit.Material == rock))
        local surface = hit.Position
        voxels:Warp(surface, 3, -4)
        print("dug", not voxels:IsSolid(surface - Vector3.new(0, 1, 0)))
        voxels:Remove(Vector3.new(0, 0, 0), Vector3.new(60, 60, 60))
        print("removed", voxels:IsSolid(Vector3.new(0, -4, 0)))
        print("bad", pcall(function() voxels:Draw(workspace) end))
        voxels:AddFoam(Vector3.new(0, 0, 0), 4, 0.5)
        print("foam", type(voxels:GetFoam(Vector3.new(0, 0, 0))) == "number", pcall(function() voxels:AddFoam(Vector3.new(0, 0, 0), -1) end))
        "#,
    );
    harness.pump_until(|harness| harness.printed().len() >= 9 || !harness.lines(shade_core::output::OutputLevel::Error).is_empty());
    let printed = harness.printed();
    assert!(harness.lines(shade_core::output::OutputLevel::Error).is_empty(), "{:#?}", harness.lines(shade_core::output::OutputLevel::Error));
    assert_eq!(&printed[..3], &["chunks 3 true", "solid true false", "beach true"]);
    assert!(printed[3].starts_with("waves true false"), "{}", printed[3]);
    assert_eq!(&printed[4..7], &["ray true true", "dug true", "removed false"]);
    assert!(printed[7].starts_with("bad false"), "{}", printed[7]);
    assert!(printed[8].starts_with("foam true false"), "{}", printed[8]);
}

#[test]
fn terrain_generators_generate_parameters_and_clear_from_luau() {
    let harness = Harness::new();
    let folder = harness.root.join("assets").join("terrain");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("island.shadterrain"), shade_core::voxel::terrain::templates::island().to_json()).unwrap();
    harness.run(
        r#"
        local voxels = game:GetService("VoxelService")
        local terrain = Instance.new("TerrainGenerator")
        terrain.Graph = game:GetService("AssetService"):GetAsset("terrain/island.shadterrain")
        terrain.Size = Vector3.new(256, 64, 256)
        terrain.Enabled = false
        terrain.Parent = workspace
        local count = terrain:GenerateAsync()
        print("generated", count > 0, terrain:GetGeneratedBlockCount() > 0)
        print("world", voxels:IsSolid(Vector3.new(20, 0, -10)), voxels:GetWaterLevel(Vector3.new(120, 0, 120)) ~= nil)
        terrain:SetParameter("Height", 3)
        terrain:SetParameter("Tint", Color3.new(1, 0, 0))
        print("parameters", terrain:GetParameter("Height"), terrain:GetParameter("Tint") == Color3.new(1, 0, 0), pcall(function() terrain:SetParameter("Bad", {}) end))
        terrain:ClearParameter("Height")
        print("cleared parameter", terrain:GetParameter("Height"))
        local removed = terrain:Clear()
        print("cleared", removed > 0, terrain:GetGeneratedBlockCount(), voxels:IsSolid(Vector3.new(20, 0, -10)))
        local part = terrain:GenerateRegionAsync(CFrame.new(0, 0, 0), Vector3.new(64, 64, 64))
        print("region", part > 0, voxels:IsSolid(Vector3.new(20, 0, -10)), voxels:IsSolid(Vector3.new(100, -12, 0)))
        print("empty", pcall(function() Instance.new("TerrainGenerator", workspace):GenerateAsync() end))
        "#,
    );
    harness.pump_until(|harness| harness.printed().len() >= 7 || !harness.lines(shade_core::output::OutputLevel::Error).is_empty());
    let printed = harness.printed();
    assert!(harness.lines(shade_core::output::OutputLevel::Error).is_empty(), "{:#?}", harness.lines(shade_core::output::OutputLevel::Error));
    assert_eq!(&printed[..2], &["generated true true", "world true true"]);
    assert!(printed[2].starts_with("parameters 3 true false"), "{}", printed[2]);
    assert_eq!(&printed[3..6], &["cleared parameter nil", "cleared true 0 false", "region true true false"]);
    assert!(printed[6].starts_with("empty false") && printed[6].contains("no Graph"), "{}", printed[6]);
}

#[test]
fn video_frames_from_luau() {
    let harness = Harness::new();
    harness.run(
        r#"
        local video = Instance.new("VideoFrame")
        print("class", video:IsA("GuiObject"), video.ScaleType == Enum.ScaleType.Fit, video.Size == UDim2.fromOffset(320, 180))
        print("defaults", video.Playing, video.Looped, video.Volume, video.PlaybackSpeed, video.TimePosition, video.IsLoaded, video.TimeLength)
        video.PlaybackSpeed = 10
        video.Volume = 2
        print("ranges", video.PlaybackSpeed, video.Volume)
        print("readonly", (pcall(function() video.TimeLength = 5 end)), (pcall(function() video.IsLoaded = true end)))
        print("asset", (pcall(function() video.Video = "clip.webm" end)))
        local fired = {}
        for _, name in { "Played", "Paused", "Resumed", "Stopped" } do
            video[name]:BindAction(name, function() table.insert(fired, name) end)
        end
        video:Play()
        print("play", video.Playing)
        video:Pause()
        print("pause", video.Playing)
        video:Resume()
        print("resume", video.Playing)
        video.TimePosition = 2
        video:Stop()
        print("stop", video.Playing, video.TimePosition)
        task.wait()
        print("events", table.concat(fired, " "))
        "#,
    );
    harness.expect_printed(&[
        "class true true true",
        "defaults false false 1 1 0 false 0",
        "ranges 4 2",
        "readonly false false",
        "asset false",
        "play true",
        "pause false",
        "resume true",
        "stop false 0",
        "events Played Paused Resumed Stopped",
    ]);
}

#[test]
fn editable_meshes_and_images_from_luau() {
    let harness = Harness::new();
    harness.run(
        r#"
        local mesh = Instance.new("EditableMesh")
        mesh.Anchored = true
        local a = mesh:AddVertex(Vector3.new(0, 0, 0))
        local b = mesh:AddVertex(Vector3.new(10, 0, 0))
        local c = mesh:AddVertex(Vector3.new(0, 0, 10))
        local face = mesh:AddTriangle(a, c, b)
        mesh:SetColor(b, Color3.new(1, 0, 0), 0.5)
        mesh.Parent = workspace
        print("mesh", #mesh:GetVertices(), #mesh:GetFaces(), mesh:FindClosestVertex(Vector3.new(9, 0, 1)) == b)
        local hitFace, point = mesh:RaycastLocal(Vector3.new(1, 5, 1), Vector3.new(0, -10, 0))
        print("local", hitFace == face, point.Y == 0)
        local hit = workspace:Raycast(Vector3.new(2, 5, 2), Vector3.new(0, -10, 0))
        print("world", hit ~= nil and hit.Instance == mesh, mesh.Size.X == 10)
        local part = mesh:ToMesh()
        print("tomesh", part.ClassName, part.Size.X == 10)
        local back = part:ToEditable()
        print("toeditable", back.ClassName, #back:GetFaces())

        local image = Instance.new("EditableImage")
        image:Resize(Vector2.new(16, 8))
        image:Fill(Color3.new(0, 0, 0))
        image:DrawRectangle(Vector2.new(2, 2), Vector2.new(4, 4), Color3.new(1, 0, 0))
        local color, transparency = image:GetPixel(Vector2.new(3, 3))
        print("pixel", color.R == 1, transparency == 0, image.Resolution.X)
        local pixels = image:ReadPixelsBuffer(Vector2.new(0, 0), Vector2.new(2, 1))
        print("buffer", buffer.len(pixels), buffer.readu8(pixels, 3))
        image:WritePixelsBuffer(Vector2.new(0, 0), Vector2.new(1, 1), buffer.fromstring("\255\0\255\255"))
        print("written", (image:GetPixel(Vector2.new(0, 0))).B == 1)
        local size = image:DrawText("Hi", Vector2.new(0, 0), 8, Color3.new(1, 1, 1))
        print("text", size.X > 0)
        local label = image:ToImage()
        print("toimage", label.ClassName, label.Image ~= nil)
        print("combine", pcall(function() image:DrawCircle(Vector2.new(4, 4), 2, Color3.new(0, 1, 0), 0, Enum.ImageCombineType.Add) end))
        "#,
    );
    harness.expect_printed(&[
        "mesh 3 1 true",
        "local true true",
        "world true true",
        "tomesh MeshPart true",
        "toeditable EditableMesh 1",
        "pixel true true 16",
        "buffer 8 255",
        "written true",
        "text true",
        "toimage ImageLabel true",
        "combine true",
    ]);
}

#[test]
fn mesh_part_triangles_in_world_and_mesh_space() {
    let harness = Harness::new();
    harness.run(
        r#"
        local function near(v, x, y, z)
            return (v - Vector3.new(x, y, z)).Magnitude < 1e-3
        end
        local mesh = Instance.new("EditableMesh")
        local a = mesh:AddVertex(Vector3.new(0, 0, 0))
        local b = mesh:AddVertex(Vector3.new(2, 0, 0))
        local c = mesh:AddVertex(Vector3.new(0, 0, 4))
        local d = mesh:AddVertex(Vector3.new(0, 2, 0))
        mesh:AddTriangle(a, c, b)
        mesh:AddTriangle(a, b, d)
        mesh.Size = Vector3.new(4, 2, 8)
        mesh.CFrame = CFrame.new(10, 5, 0) * CFrame.Angles(0, math.rad(90), 0)
        local world = mesh:GetTriangles()
        local up, side = world[1], world[2]
        print("count", #world)
        print("up", near(up.A, 10, 5, 0), near(up.B, 18, 5, 0), near(up.C, 10, 5, -4), near(up.Normal, 0, 1, 0))
        print("side", near(side.A, 10, 5, 0), near(side.B, 10, 5, -4), near(side.C, 10, 7, 0), near(side.Normal, 1, 0, 0))
        local flat = mesh:GetTriangles(true)[1]
        print("mesh", near(flat.A, 0, 0, 0), near(flat.B, 0, 0, 4), near(flat.C, 2, 0, 0), near(flat.Normal, 0, 1, 0))
        print("tomesh", #mesh:ToMesh():GetTriangles())
        print("empty", #Instance.new("MeshPart"):GetTriangles())
        "#,
    );
    harness.expect_printed(&[
        "count 2",
        "up true true true true",
        "side true true true true",
        "mesh true true true true",
        "tomesh 2",
        "empty 0",
    ]);
}

#[test]
fn messaging_runs_async_subscribers_in_parallel_and_serial_ones_in_loading_scripts() {
    let harness = Harness::new();
    harness.write(
        "scripts/Math.luau",
        "local Math = {}\nfunction Math.double(value)\n\treturn value * 2\nend\nreturn Math\n",
    );
    harness.write(
        "scripts/Boot.luau",
        r#"local Messaging = game:GetService("MessagingService")
local Math = require(game:GetService("GameModuleService").Math)
local settings = { offset = 3, label = "result" }

local function combine(value)
	return Math.double(value) + settings.offset
end

Messaging:SubscribeAsync("parallel-test-ping", function(message)
	local total = 0
	for _, value in message.values do
		total += combine(value)
	end
	Messaging:PostSerial("parallel-test-pong", { label = settings.label, total = total })
end)

Messaging:SubscribeSerial("parallel-test-pong", function(message)
	print(message.label, message.total, script.Name)
end)

local ok, problem = pcall(function()
	Messaging:SubscribeAsync("parallel-test-bad", function()
		print(workspace, script)
		return game
	end)
end)
print("captured game:", ok, problem ~= nil)
"#,
    );
    let boot_game = DataModel::new(None);
    let module = ModuleScript::new();
    module.set_name("Math").unwrap();
    module.set_source_path("scripts/Math.luau".to_string());
    module.set_parent(Some(boot_game.module_service().unwrap().instance())).unwrap();
    let loading = shade_core::instance::game::get_service(boot_game.instance(), "LoadingService").unwrap();
    let boot = Script::new();
    boot.set_name("Boot").unwrap();
    boot.set_source_path("scripts/Boot.luau".to_string());
    boot.set_parent(Some(&loading)).unwrap();
    let runtime = ScriptRuntime::new(
        boot_game.instance().clone(),
        RuntimeConfig::new(harness.root.clone(), harness.output.clone(), harness.scenes.clone()).for_loading(),
    )
    .unwrap();
    runtime.start_in("LoadingService");
    let deadline = Instant::now() + Duration::from_secs(5);
    while harness.printed().is_empty() && harness.lines(OutputLevel::Error).is_empty() {
        assert!(Instant::now() < deadline, "boot script never finished: {:#?}", harness.output.snapshot());
        runtime.step();
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(harness.printed(), vec!["captured game: false true".to_string()], "{:#?}", harness.output.snapshot());
    harness.run(
        r#"local Messaging = game:GetService("MessagingService")
assert(Messaging:PostAsync("parallel-test-ping", { values = { 1, 2, 3 } }))
assert(not Messaging:PostAsync("parallel-test-nobody", 1))
assert(not Messaging:PostSerial("parallel-test-ping", 1))
assert(not Messaging:PostAsync("parallel-test-pong", 1))
assert(not pcall(function() Messaging:SubscribeAsync("x", print) end))"#,
    );
    let deadline = Instant::now() + Duration::from_secs(5);
    while harness.printed().len() < 2 && harness.lines(OutputLevel::Error).is_empty() {
        assert!(Instant::now() < deadline, "no reply: {:#?}", harness.output.snapshot());
        runtime.step();
        harness.runtime.step();
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(harness.lines(OutputLevel::Error).is_empty(), "{:#?}", harness.lines(OutputLevel::Error));
    assert_eq!(harness.printed()[1], "result 21 Boot");
}

#[test]
fn game_window_title_and_icon_properties() {
    let harness = Harness::new();
    shade_core::render::display::set_window_defaults("Default Title", "icons/game.png");
    harness.run(
        r#"print(game.WindowTitle, game.WindowIcon)
game.WindowTitle = "Round 2"
print(game.WindowTitle)
game.WindowTitle = ""
print(game.WindowTitle)
workspace.Gravity = 12
print(workspace.Gravity)
workspace.Gravity = 30
print(workspace.Gravity, script == nil)"#,
    );
    harness.expect_printed(&["Default Title icons/game.png", "Round 2", "Default Title", "12", "30 true"]);
}

#[test]
fn collection_service_tracks_tagged_instances() {
    let harness = Harness::new();
    harness.run(
        r#"local CollectionService = game:GetService("CollectionService")
CollectionService:GetInstanceAddedSignal("Coin"):BindAction("added", function(instance)
	print("added", instance.Name)
end)
CollectionService:GetInstanceRemovedSignal("Coin"):BindAction("removed", function(instance)
	print("removed", instance.Name)
end)
local coin = Instance.new("Folder")
coin.Name = "Gold"
coin:AddTag("Coin")
CollectionService:AddTag(coin, "Shiny")
print(coin:HasTag("Coin"), #CollectionService:GetTagged("Coin"), table.concat(coin:GetTags(), ","))
coin.Parent = workspace
task.wait()
print(#CollectionService:GetTagged("Coin"), table.concat(CollectionService:GetAllTags(), ","))
local copy = coin:Clone()
copy.Name = "Copy"
copy.Parent = workspace
task.wait()
coin:RemoveTag("Coin")
task.wait()
copy:Destroy()
task.wait()
print(#CollectionService:GetTagged("Coin"))"#,
    );
    harness.expect_printed(&["true 0 Coin,Shiny", "added Gold", "1 Coin,Shiny", "added Copy", "removed Gold", "removed Copy", "0"]);
}

#[test]
fn data_sections_query_like_mongo() {
    let harness = Harness::new();
    harness.run(
        r#"local DataStoreService = game:GetService("DataStoreService")
local players = DataStoreService:GetDataSection("Players")
players:CreateIndexAsync("userId", { Unique = true })
players:InsertManyAsync({
	{ userId = 1, name = "Ann", level = 12, inventory = { "Sword", "Shield" }, stats = { kills = 4 } },
	{ userId = 2, name = "Bob", level = 3, inventory = { "Bow" } },
	{ userId = 3, name = "Cid", level = 40, banned = true },
})
print(players.Name, players.Scope, typeof(players), players:CountAsync())
print(pcall(function() players:InsertAsync({ userId = 1, name = "Copy" }) end))
local strong = players:FindAsync({ level = DataQuery.Gte(10), banned = DataQuery.NoValue }, { Sort = "-level", Fields = { "name" } })
print(#strong, strong[1].name, strong[1].level, strong[1]._id ~= nil)
print(players:CountAsync(DataQuery.Or({ level = DataQuery.Lt(5) }, { banned = true })))
print(players:CountAsync({ inventory = "Bow" }), players:CountAsync({ name = DataQuery.Match("^a", "i") }))
local result = players:UpdateOneAsync({ userId = 1 }, { ["stats.kills"] = DataQuery.Inc(2), inventory = DataQuery.AddToSet("Shield", "Potion"), title = "Hero" })
print(result.Matched, result.Modified)
local ann = players:FindOneAsync({ userId = 1 })
print(ann.stats.kills, #ann.inventory, ann.title)
players:UpdateManyAsync({}, { title = DataQuery.NoValue, level = DataQuery.Inc(1) })
print(players:CountAsync({ title = DataQuery.Exists() }), players:FindOneAsync({ userId = 2 }).level)
local upsert = players:UpdateOneAsync({ userId = 4 }, { name = "Dee" }, { Upsert = true })
print(upsert.Matched, upsert.UpsertedId ~= nil, players:FindOneAsync({ userId = 4 }).name)
local claimed = players:FindOneAndUpdateAsync({ banned = DataQuery.NoValue }, { claimed = true }, { Sort = "level" })
print(claimed.name, claimed.claimed)
print(players:DeleteManyAsync({ banned = true }), players:CountAsync())
print(table.concat(players:DistinctAsync("inventory"), ","))
print(pcall(function() players:FindAsync({ level = DataQuery.Inc(1) }) end))"#,
    );
    harness.pump_until(|harness| harness.printed().len() >= 13 || !harness.lines(OutputLevel::Error).is_empty());
    assert!(harness.lines(OutputLevel::Error).is_empty(), "{:#?}", harness.lines(OutputLevel::Error));
    let printed = harness.printed();
    assert_eq!(printed[0], "Players global DataSection 3");
    assert!(printed[1].starts_with("false") && printed[1].contains("userId"), "{}", printed[1]);
    assert_eq!(printed[2], "1 Ann nil true");
    assert_eq!(printed[3], "2");
    assert_eq!(printed[4], "1 1");
    assert_eq!(printed[5], "1 1");
    assert_eq!(printed[6], "6 3 Hero");
    assert_eq!(printed[7], "0 4");
    assert_eq!(printed[8], "0 true Dee");
    assert_eq!(printed[9], "Dee true");
    assert_eq!(printed[10], "1 3");
    assert_eq!(printed[11], "Bow,Potion,Shield,Sword");
    assert!(printed[12].starts_with("false") && printed[12].contains("update"), "{}", printed[12]);
}

#[test]
fn random_matches_roblox_and_adds_utilities() {
    let harness = Harness::new();
    harness.run(
        r#"local a, b = Random.new(42), Random.new(42)
local same = true
for _ = 1, 100 do
	if a:NextInteger(1, 6) ~= b:NextInteger(1, 6) then same = false end
end
local inRange = true
for _ = 1, 1000 do
	local value = a:NextInteger(-3, 3)
	local number = a:NextNumber(5, 10)
	if value < -3 or value > 3 or value % 1 ~= 0 or number < 5 or number >= 10 then inRange = false end
end
print(same, inRange, typeof(a), a.Seed)
local copy = a:Clone()
print(copy:NextNumber() == a:NextNumber(), math.abs(a:NextUnitVector().Magnitude - 1) < 1e-4)
local list = { 1, 2, 3, 4, 5, 6, 7, 8 }
a:Shuffle(list)
table.sort(list)
print(table.concat(list, ","), a:NextChoice({ "only" }), a:NextWeighted({ never = 0, always = 3 }))
local uuid = a:NextUUID()
print(#uuid, uuid:sub(15, 15), #a:NextUUID(true), uuid == uuid:upper())
local noise = Random.new(7)
print(noise:Noise(1, 2, 3), noise:Noise(0.5, 0.25, 0.125) == Random.new(7):Noise(Vector3.new(0.5, 0.25, 0.125)), math.abs(noise:FractalNoise(0.5, 1.25, 2, 5)) <= 1)
print(pcall(function() return a:NextInteger(5, 1) end))"#,
    );
    harness.pump_until(|harness| harness.printed().len() >= 6 || !harness.lines(OutputLevel::Error).is_empty());
    assert!(harness.lines(OutputLevel::Error).is_empty(), "{:#?}", harness.lines(OutputLevel::Error));
    let printed = harness.printed();
    assert_eq!(printed[0], "true true Random 42");
    assert_eq!(printed[1], "true true");
    assert_eq!(printed[2], "1,2,3,4,5,6,7,8 only always");
    assert_eq!(printed[3], "36 4 38 true");
    assert_eq!(printed[4], "0 true true");
    assert!(printed[5].starts_with("false") && printed[5].contains("empty"), "{}", printed[5]);
}

unsafe extern "C" fn fake_host(kind: i32, id: u64, topic: *const std::ffi::c_char, json: *const std::ffi::c_char, _: *mut std::ffi::c_void) {
    let topic = unsafe { std::ffi::CStr::from_ptr(topic) }.to_string_lossy().to_string();
    let json = unsafe { std::ffi::CStr::from_ptr(json) }.to_string_lossy().to_string();
    if kind == shade_core::host::INVOKE {
        let answer = match topic.as_str() {
            "double" => (json.parse::<f64>().unwrap_or(0.0) * 2.0).to_string(),
            _ => String::from("\"unknown\""),
        };
        let answer = std::ffi::CString::new(answer).unwrap();
        unsafe { shade_core::host::reply(id, answer.as_ptr(), i32::from(topic == "fail")) };
    } else {
        let echo = std::ffi::CString::new(format!("{{\"text\":\"echo {topic}\",\"body\":{json}}}")).unwrap();
        let channel = std::ffi::CString::new("echo").unwrap();
        unsafe { shade_core::host::send(channel.as_ptr(), echo.as_ptr()) };
    }
}

#[test]
fn build_service_talks_to_a_host_program() {
    let client = Harness::new();
    client.run(r#"local ok, problem = pcall(function() return game:GetService("BuildService") end)
print(game:FindService("BuildService"), ok, string.find(tostring(problem), "is not a valid Service name", 1, true) ~= nil)"#);
    client.expect_printed(&["nil false true"]);
    let harness = Harness::server();
    harness.run(r#"print(game:GetService("BuildService"):IsHosted(), game:GetService("BuildService"):PostAsync("nobody", 1))"#);
    harness.expect_printed(&["false false"]);
    unsafe { shade_core::host::set_callback(Some(fake_host), std::ptr::null_mut()) };
    shade_core::host::mark_hosted();
    harness.run(
        r#"local BuildService = game:GetService("BuildService")
print(BuildService:IsHosted(), BuildService:InvokeAsync("double", 21))
print(BuildService:PostAsync("hello", { a = 1 }))
BuildService:Subscribe("echo", function(message)
	print(message.text, message.body.a)
end)
print(pcall(function() return BuildService:InvokeAsync("fail", 1) end))"#,
    );
    harness.pump_until(|harness| harness.printed().len() >= 5 || !harness.lines(OutputLevel::Error).is_empty());
    unsafe { shade_core::host::set_callback(None, std::ptr::null_mut()) };
    assert!(harness.lines(OutputLevel::Error).is_empty(), "{:#?}", harness.lines(OutputLevel::Error));
    let printed = harness.printed();
    assert_eq!(printed[1], "true 42");
    assert_eq!(printed[2], "true");
    assert!(printed.iter().any(|line| line.starts_with("false") && line.contains("host program failed")), "{printed:#?}");
    assert!(printed.contains(&String::from("echo hello 1")), "{printed:#?}");
}

#[test]
fn bulk_update_sets_many_properties_in_one_call() {
    let harness = Harness::new();
    harness.run(
        r#"local parts = {}
local updates = {}
local folder = Instance.new("Folder")
for index = 1, 2000 do
	local part = Instance.new("Part")
	parts[index] = part
	updates[part] = { Name = `Part{index}`, Size = Vector3.new(index, 1, 1), Anchored = true, Transparency = 0.5, Parent = folder }
end
local started = os.clock()
local count = game:BulkUpdate(updates)
local bulk = os.clock() - started
started = os.clock()
for index, part in parts do
	part.Name = `Again{index}`
	part.Size = Vector3.new(index, 2, 1)
	part.Anchored = false
	part.Transparency = 0.25
	part.Parent = folder
end
local plain = os.clock() - started
print(count, #folder:GetChildren(), parts[7].Name, parts[7].Size.X)
local ok, problem = pcall(function()
	game:BulkUpdate({ [parts[1]] = { Name = "Changed" }, [parts[2]] = { Size = "wrong" } })
end)
print(ok, parts[1].Name, string.find(tostring(problem), "BulkUpdate") ~= nil)
print(pcall(function() game:BulkUpdate({ [parts[1]] = { NotAProperty = 1 } }) end))
print(string.format("bulk %.4f plain %.4f", bulk, plain))"#,
    );
    harness.pump_until(|harness| harness.printed().len() >= 4 || !harness.lines(OutputLevel::Error).is_empty());
    assert!(harness.lines(OutputLevel::Error).is_empty(), "{:#?}", harness.lines(OutputLevel::Error));
    let printed = harness.printed();
    assert_eq!(printed[0], "10000 2000 Again7 7");
    assert_eq!(printed[1], "false Again1 true");
    assert!(printed[2].starts_with("false"), "{}", printed[2]);
    eprintln!("{}", printed[3]);
}

#[test]
fn workspace_default_camera_type_applies_when_a_scene_starts() {
    let game = DataModel::new(None);
    let workspace = game.workspace().unwrap();
    let camera = workspace.current_camera().unwrap();
    assert_eq!(camera.camera_type(), shade_core::enums::CameraType::Freecam);
    workspace.instance().set_property("DefaultCameraType", shade_core::instance::Variant::Enum(shade_core::enums::CAMERA_TYPE.item_by_name("Scriptable").unwrap())).unwrap();
    shade_core::scene::apply_default_camera(game.instance());
    assert_eq!(camera.camera_type(), shade_core::enums::CameraType::Scriptable);
}

#[test]
fn behaviours_expose_and_update_run_per_container() {
    let harness = Harness::new();
    harness.write(
        "scripts/Spinner.b.luau",
        r#"script.Expose = { Speed = 2, Target = Instance, Nested = { Label = "spin" } }
local container = script.Container
print("start", container.Name, script.Expose.Speed, script.Expose.Nested.Label, script.Expose.Target and script.Expose.Target.Name)
local ticks = 0
script.Update:BindAction("tick", function(deltaTime)
	ticks += 1
	if ticks == 3 then
		print("ticked", container.Name)
	end
end)
script.ExposedChanged:BindAction("watch", function(path)
	print("changed", container.Name, path)
end)
script.Destroying:BindAction("cleanup", function()
	print("cleanup", container.Name)
end)
script.Closed:BindAction("closed", function()
	print("closed", container.Name)
end)
task.delay(0.02, function()
	script.Expose = { Speed = 3, Target = Instance, Nested = { Label = "fast" } }
end)
task.spawn(function()
	while true do
		task.wait(0.01)
		container:SetAttribute("Alive", (container:GetAttribute("Alive") or 0) + 1)
	end
end)"#,
    );
    let behaviour = shade_core::instance::Instance::new("BehaviourScript").unwrap();
    behaviour.set_name("Spinner").unwrap();
    behaviour.set_property("SourcePath", shade_core::instance::Variant::String("scripts/Spinner.b.luau".into())).unwrap();
    behaviour.set_property("ExposeInstances", shade_core::instance::Variant::String(r#"{"Target":"Workspace.Goal"}"#.into())).unwrap();
    behaviour.set_parent(Some(harness.game.script_service().unwrap().instance())).unwrap();
    harness.run(
        r#"local goal = Instance.new("Part")
goal.Name = "Goal"
goal.Parent = workspace
local behaviour = game:GetService("GameScriptService").Spinner
local first = Instance.new("Part")
first.Name = "First"
first.Behaviour = behaviour
first.BehaviourExpose = '{"Speed":"7","Nested/Label":"\\"custom\\""}'
first.Parent = workspace
local template = Instance.new("Part")
template.Name = "Template"
template.Awake = false
template.Behaviour = behaviour
template.Parent = workspace
task.wait(0.1)
local copy = template:Clone()
copy.Name = "Copy"
copy.Parent = workspace
copy.Awake = true
task.wait(0.1)
print("template ran", template:GetAttribute("Alive") ~= nil)
print("first expose", first.Expose.Speed, first.Expose.Nested.Label, copy.Expose.Speed)
local cleared = Instance.new("Part")
cleared.Behaviour = behaviour
cleared.BehaviourExpose = '{"Speed":"1"}'
cleared.Behaviour = nil
print("cleared", cleared.BehaviourExpose == "")
first.Awake = false
task.wait(0.05)
local stopped = first:GetAttribute("Alive")
task.wait(0.1)
print("first stopped", first:GetAttribute("Alive") == stopped)
behaviour:Destroy()
task.wait(0.05)
local copyStopped = copy:GetAttribute("Alive")
task.wait(0.1)
print("copy stopped", copy:GetAttribute("Alive") == copyStopped)"#,
    );
    let deadline = Instant::now() + Duration::from_secs(5);
    while !harness.printed().iter().any(|line| line.starts_with("copy stopped")) && harness.lines(OutputLevel::Error).is_empty() {
        assert!(Instant::now() < deadline, "timed out: {:#?}", harness.output.snapshot());
        harness.runtime.fire_frame_event(shade_core::scripting::run_api::FrameEvent::Heartbeat, 0.016);
        harness.runtime.step();
        std::thread::sleep(Duration::from_millis(2));
    }
    harness.pump_for(Duration::from_millis(50));
    assert!(harness.lines(OutputLevel::Error).is_empty(), "{:#?}", harness.lines(OutputLevel::Error));
    let printed = harness.printed();
    assert!(printed.contains(&String::from("start First 7 custom Goal")), "{printed:#?}");
    assert!(printed.contains(&String::from("changed Copy Speed")), "{printed:#?}");
    assert!(printed.contains(&String::from("changed Copy Nested/Label")), "{printed:#?}");
    assert!(!printed.contains(&String::from("changed First Speed")), "{printed:#?}");
    assert!(printed.contains(&String::from("first expose 7 custom 3")), "{printed:#?}");
    assert!(printed.contains(&String::from("cleared true")), "{printed:#?}");
    assert!(!printed.iter().any(|line| line.contains("Target")), "{printed:#?}");
    assert!(printed.contains(&String::from("closed First")), "{printed:#?}");
    assert!(!printed.contains(&String::from("cleanup First")), "{printed:#?}");
    assert!(!printed.contains(&String::from("closed Copy")), "{printed:#?}");
    assert!(printed.contains(&String::from("cleanup Copy")), "{printed:#?}");
    assert!(printed.contains(&String::from("start Copy 2 spin Goal")), "{printed:#?}");
    assert!(printed.contains(&String::from("ticked First")), "{printed:#?}");
    assert!(printed.contains(&String::from("template ran false")), "{printed:#?}");
    assert!(printed.contains(&String::from("first stopped true")), "{printed:#?}");
    assert!(printed.contains(&String::from("copy stopped true")), "{printed:#?}");
}

#[test]
fn exposed_tables_can_be_edited_by_any_script() {
    let harness = Harness::new();
    harness.module(
        "Config",
        r#"script.Expose = { Speed = 2, Gun = { Damage = 5 }, List = { "a" } }
script.ExposedChanged:BindAction("watch", function(path)
	print("changed", path)
end)
script.Expose.Speed = 3
return {}"#,
    );
    harness.write(
        "scripts/Mover.b.luau",
        r#"script.Expose = { Speed = 1 }
script.ExposedChanged:BindAction("watch", function(path)
	print("mover", path, script.Expose.Speed)
end)"#,
    );
    let behaviour = shade_core::instance::Instance::new("BehaviourScript").unwrap();
    behaviour.set_name("Mover").unwrap();
    behaviour.set_property("SourcePath", shade_core::instance::Variant::String("scripts/Mover.b.luau".into())).unwrap();
    behaviour.set_parent(Some(harness.game.script_service().unwrap().instance())).unwrap();
    harness.run(
        r#"local module = game:GetService("GameModuleService").Config
require(module)
local expose = module.Expose
expose.Speed = 9
expose.Speed = 9
expose.Gun.Damage = 12
expose.Gun = { Damage = 12, Range = 40 }
table.insert(expose.List, "b")
local keys = 0
for _ in pairs(expose) do
	keys += 1
end
local generic = 0
for _, value in expose do
	generic += 1
end
local mem = game:GetService("MemoryService"):GetTable("Probe")
mem.A = 1
mem.B = 2
local memoryKeys = 0
for _ in pairs(mem) do
	memoryKeys += 1
end
local indexed = 0
for _ in ipairs(expose.List) do
	indexed += 1
end
print("iterate", memoryKeys, indexed)
print("read", expose.Speed, expose.Gun.Range, keys, generic, #expose.List, type(expose), expose == module.Expose, expose.Gun == expose.Gun)
print("unproxy", Random.new(1):NextChoice(expose.List) ~= nil, table.concat(expose.List, ","))
local part = Instance.new("Part")
part.Behaviour = game:GetService("GameScriptService").Mover
part.Parent = workspace
task.wait(0.05)
part.Expose.Speed = 4
task.wait(0.02)
part.Expose = { Speed = 6 }
task.wait(0.02)
part.ExposedUpdate:BindAction("relay", function(...)
	print("part update", ...)
end)
part:SendUpdate("hello", 2)
task.wait(0.02)
print("done", part.Expose.Speed)"#,
    );
    harness.pump_until(|harness| harness.printed().iter().any(|line| line.starts_with("done")) || !harness.lines(OutputLevel::Error).is_empty());
    harness.pump_for(Duration::from_millis(50));
    assert!(harness.lines(OutputLevel::Error).is_empty(), "{:#?}", harness.lines(OutputLevel::Error));
    let printed = harness.printed();
    let count = |line: &str| printed.iter().filter(|printed| printed.as_str() == line).count();
    assert_eq!(count("changed Speed"), 2, "{printed:#?}");
    assert_eq!(count("changed Gun/Damage"), 1, "{printed:#?}");
    assert_eq!(count("changed Gun/Range"), 1, "{printed:#?}");
    assert_eq!(count("changed List/2"), 1, "{printed:#?}");
    assert!(printed.contains(&String::from("read 9 40 3 3 2 table true true")), "{printed:#?}");
    assert!(printed.contains(&String::from("unproxy true a,b")), "{printed:#?}");
    assert!(printed.contains(&String::from("iterate 2 2")), "{printed:#?}");
    assert_eq!(count("mover Speed 4"), 1, "{printed:#?}");
    assert_eq!(count("mover Speed 6"), 1, "{printed:#?}");
    assert!(printed.contains(&String::from("done 6")), "{printed:#?}");
    assert_eq!(count("part update hello 2"), 1, "{printed:#?}");
    harness.runtime.set_exposed("scripts/Config.luau", "List/1", "\"z\"");
    harness.run(r#"local list = game:GetService("GameModuleService").Config.Expose.List
print("live", list[1], list["1"], #list)"#);
    harness.pump_until(|harness| harness.printed().iter().any(|line| line.starts_with("live")));
    assert!(harness.printed().contains(&String::from("live z nil 2")), "{:#?}", harness.printed());
    assert_eq!(harness.printed().iter().filter(|line| line.as_str() == "changed List/1").count(), 1, "{:#?}", harness.printed());
}

#[test]
fn deny_external_editing_getters_and_setters() {
    let harness = Harness::new();
    let guarded = harness.module(
        "Guarded",
        r#"script.Expose = { Speed = 1, Secret = "hidden" }
script:BindGetter(function(name)
	if name == "Secret" then
		return "nope"
	end
	return script.Expose[name]
end)
script:BindSetter(function(name, value)
	if name == "Speed" then
		script.Expose.Speed = math.clamp(value, 0, 10)
		script:SendUpdate("Speed", script.Expose.Speed)
	end
end)
return {}"#,
    );
    guarded.instance().set_property("DenyExternalEditing", shade_core::instance::Variant::Bool(true)).unwrap();
    let open = harness.module(
        "Open",
        r##"script.Expose = { Gun = { Damage = 5 } }
script:BindGetter(function(...)
	return select("#", ...), ...
end)
script:BindSetter(function(first, second, third)
	script.Expose.Gun.Damage = first + second + third
	return "set"
end)
return {}"##,
    );
    open.instance().set_property("DenyExternalEditing", shade_core::instance::Variant::Bool(false)).unwrap();
    harness.module(
        "Intruder",
        r#"local service = game:GetService("GameModuleService")
local guarded = service.Guarded
return {
	poke = function() guarded.Expose.Speed = 99 end,
	reassign = function() guarded.Expose = {} end,
	bind = function() guarded:BindGetter(nil) end,
	update = function() guarded:SendUpdate("forged") end,
	peek = function() return guarded.Expose.Speed end,
	peekOpen = function() return service.Open.Expose.Gun.Damage end,
	set = function(value) guarded:Set("Speed", value) end,
	get = function(name) return guarded:Get(name) end,
	open = function() return service.Open:Set(2, 3, 4), service.Open:Get("a", nil, 3) end,
}"#,
    );
    harness.run(
        r#"local service = game:GetService("GameModuleService")
require(service.Guarded)
require(service.Open)
local intruder = require(service.Intruder)
service.Guarded.ExposedUpdate:BindAction("watch", function(...)
	print("update", ...)
end)
print("forged", (pcall(intruder.update)))
print("peek", (pcall(intruder.peek)), intruder.peekOpen())
local ok, problem = pcall(intruder.poke)
print("poke", ok, string.find(tostring(problem), "DenyExternalEditing") ~= nil, service.Guarded.Expose.Speed)
print("reassign", (pcall(intruder.reassign)))
print("bind", (pcall(intruder.bind)))
intruder.set(50)
print("set", service.Guarded.Expose.Speed, intruder.get("Speed"), intruder.get("Secret"))
print("open", intruder.open())
print("damage", service.Open.Expose.Gun.Damage, (pcall(function() return service.Intruder:Get() end)))
print("part", (pcall(function() return Instance.new("Part"):Get("Speed") end)))
local behaviour = Instance.new("BehaviourScript")
local ok2, problem2 = pcall(function() Instance.new("Script").Behaviour = behaviour end)
print("script behaviour", ok2, string.find(tostring(problem2), "can't have a Behaviour") ~= nil, (pcall(function() behaviour.Behaviour = behaviour end)))"#,
    );
    harness.expect_printed(&[
        "forged false",
        "peek false 5",
        "poke false true 1",
        "reassign false",
        "bind false",
        "set 10 10 nope",
        "open set 3 a nil 3",
        "damage 9 false",
        "part false",
        "script behaviour false true false",
        "update Speed 10",
    ]);
}

#[test]
fn scene_scripts_receive_messages_with_subscribe_serial() {
    let harness = Harness::new();
    harness.run(
        r#"local MessagingService = game:GetService("MessagingService")
MessagingService:SubscribeSerial("SceneSerialPing", function(message)
	print("got", message.value)
end)
print("posted", MessagingService:PostSerial("SceneSerialPing", { value = 7 }))
print("async only", MessagingService:PostAsync("SceneSerialPing", { value = 8 }))
print("async", (pcall(function()
	MessagingService:SubscribeAsync("SceneSerialPing", function() end)
end)))"#,
    );
    harness.expect_printed(&["posted true", "async only false", "async false", "got 7"]);
}

#[test]
fn enum_items_are_the_same_object_every_time() {
    let harness = Harness::new();
    harness.run(
        r#"local bindings = {}
bindings[Enum.KeyCode.E] = "interact"
print("key", bindings[Enum.KeyCode.E], rawequal(Enum.KeyCode.E, Enum.KeyCode.E))
print("enum", Enum.KeyCode == Enum.KeyCode, rawequal(Enum.KeyCode, Enum.KeyCode), rawequal(Enum.KeyCode.E.EnumType, Enum.KeyCode))
local listed = false
for _, item in Enum.KeyCode:GetEnumItems() do
	if rawequal(item, Enum.KeyCode.E) then
		listed = true
	end
end
local part = Instance.new("Part")
part.Shape = Enum.PartShape.Ball
local shapes = { [Enum.PartShape.Ball] = "ball" }
print("listed", listed, shapes[part.Shape], Enum.KeyCode.E == Enum.KeyCode.Q)"#,
    );
    harness.expect_printed(&["key interact true", "enum true true true", "listed true ball false"]);
}

#[test]
fn early_resumed_waits_do_not_resume_a_later_yield() {
    let harness = Harness::new();
    harness.run(
        r#"local waiter
local ready = false
waiter = task.spawn(function()
	while not ready do
		task.wait(0.05)
	end
	local started = os.clock()
	local value = coroutine.yield()
	print("resumed with", value, os.clock() - started >= 0.15)
end)
task.wait()
ready = true
task.spawn(waiter)
task.wait(0.2)
task.spawn(waiter, "expected")"#,
    );
    harness.expect_printed(&["resumed with expected true"]);
}

#[test]
fn print_snapshots_tables_with_locations() {
    let harness = Harness::new();
    harness.run(
        r##"local inner = { 1, 2 }
local data = { name = "Ada", list = inner, [10] = true }
data.self = data
print("data", data)
warn("<font color=\"#ff0000\">careful</font>")"##,
    );
    harness.pump_until(|harness| harness.output.snapshot().len() >= 2);
    let entries = harness.output.snapshot();
    let table = entries.iter().find(|entry| entry.parts.is_some()).expect("a table print");
    assert_eq!(table.source.as_deref(), Some("Client"));
    assert!(table.location.as_ref().is_some_and(|location| location.line == 4), "{:?}", table.location);
    assert!(table.message.starts_with("data {[10] = true, [\"list\"] = {[1] = 1, [2] = 2}, [\"name\"] = \"Ada\", [\"self\"] = "), "{}", table.message);
    let pretty = shade_core::output::join_parts(table.parts.as_deref().unwrap(), true);
    assert!(pretty.contains("*** cycle table reference detected ***"), "{pretty}");
    let warning = entries.iter().find(|entry| entry.level == OutputLevel::Warning).expect("a warning");
    assert_eq!(warning.text(), "careful");
}

#[test]
fn game_storage_keeps_instances_in_memory_without_running_them() {
    let harness = Harness::new();
    harness.write("scripts/Stored.luau", r#"print("stored script ran")"#);
    harness.write("scripts/Active.luau", r#"print("active script ran")"#);
    harness.write(
        "scripts/Ticker.b.luau",
        r#"local lid = script.Container
lid:SetAttribute("Started", (lid:GetAttribute("Started") or 0) + 1)
print("behaviour", lid.Parent.Parent.Name)
script.Closed:BindAction("closed", function()
	print("closed", lid.Parent.Parent.Name)
end)"#,
    );
    let storage = harness.game.game_storage().expect("scenes have a GameStorage");
    let stored = Script::new();
    stored.set_name("Stored").unwrap();
    stored.set_source_path("scripts/Stored.luau");
    stored.set_parent(Some(storage.instance())).unwrap();
    let active = Script::new();
    active.set_name("Active").unwrap();
    active.set_source_path("scripts/Active.luau");
    active.set_parent(Some(harness.game.script_service().unwrap().instance())).unwrap();
    let behaviour = shade_core::instance::Instance::new("BehaviourScript").unwrap();
    behaviour.set_name("Ticker").unwrap();
    behaviour.set_property("SourcePath", shade_core::instance::Variant::String("scripts/Ticker.b.luau".into())).unwrap();
    behaviour.set_parent(Some(harness.game.script_service().unwrap().instance())).unwrap();
    harness.runtime.start();
    harness.run(
        r#"local GameStorage = game:GetService("GameStorage")
local model = Instance.new("Model")
model.Name = "Crate"
local lid = Instance.new("Part")
lid.Name = "Lid"
lid.Behaviour = game:GetService("GameScriptService").Ticker
lid.Parent = model
model.Parent = GameStorage
task.wait(0.1)
print("kept", GameStorage.Crate == model, GameStorage:FindFirstChild("Crate") == model, GameStorage:GetFullName())
print("stored behaviour", lid:GetAttribute("Started"))
local copy = GameStorage.Crate:Clone()
print("clone", copy.Parent, copy.Name, copy.Lid ~= lid, copy.Lid.Behaviour == lid.Behaviour, copy.Lid:GetAttribute("Started"))
copy.Name = "Placed"
copy.Parent = workspace
task.wait(0.1)
print("placed behaviour", copy.Lid:GetAttribute("Started"))
copy.Parent = GameStorage
task.wait(0.1)
print("stored again", copy.Lid:GetAttribute("Started"), lid:GetAttribute("Started"))
print("done")"#,
    );
    let deadline = Instant::now() + Duration::from_secs(5);
    while !harness.printed().iter().any(|line| line == "done") && harness.lines(OutputLevel::Error).is_empty() {
        assert!(Instant::now() < deadline, "timed out: {:#?}", harness.output.snapshot());
        harness.runtime.fire_frame_event(shade_core::scripting::run_api::FrameEvent::Heartbeat, 0.016);
        harness.runtime.step();
        std::thread::sleep(Duration::from_millis(2));
    }
    harness.pump_for(Duration::from_millis(50));
    assert!(harness.lines(OutputLevel::Error).is_empty(), "{:#?}", harness.lines(OutputLevel::Error));
    let printed = harness.printed();
    assert!(printed.contains(&String::from("active script ran")), "{printed:#?}");
    assert!(!printed.contains(&String::from("stored script ran")), "{printed:#?}");
    assert!(printed.contains(&String::from("kept true true GameStorage")), "{printed:#?}");
    assert!(printed.contains(&String::from("stored behaviour nil")), "{printed:#?}");
    assert!(printed.contains(&String::from("clone nil Crate true true nil")), "{printed:#?}");
    assert!(printed.contains(&String::from("behaviour Workspace")), "{printed:#?}");
    assert!(printed.contains(&String::from("placed behaviour 1")), "{printed:#?}");
    assert!(printed.contains(&String::from("closed GameStorage")), "{printed:#?}");
    assert!(printed.contains(&String::from("stored again 1 nil")), "{printed:#?}");
    assert_eq!(printed.iter().filter(|line| line.starts_with("behaviour")).count(), 1, "{printed:#?}");
}

#[test]
fn game_storage_is_saved_in_scenes_and_never_on_the_server() {
    use shade_core::instance::game;
    let scene = DataModel::new(None);
    let crate_model = shade_core::instance::Instance::new("Model").unwrap();
    crate_model.set_name("Crate").unwrap();
    crate_model.set_parent(Some(scene.game_storage().unwrap().instance())).unwrap();
    let json = shade_core::project::encode_scene(scene.instance()).unwrap();
    let binary = shade_core::project::compile_tree_file(&json).unwrap();
    for bytes in [&json, &binary] {
        let loaded = shade_core::project::decode_scene(bytes, None).unwrap();
        let storage = game::get_service(&loaded, "GameStorage").expect("the scene keeps its GameStorage");
        assert!(storage.find_first_child("Crate", false).is_some());
    }

    let server = game::new_server_game();
    assert!(game::get_service(&server, "GameStorage").is_none(), "the server tree has no storage services");
    let bytes = shade_core::project::encode_scene(scene.instance()).unwrap();
    let loaded = shade_core::project::decode_server(&bytes).unwrap();
    let composed = game::compose_server_game(&loaded, &game::new_shared_tree(), &game::new_custom_tree(), None);
    assert!(game::get_service(&composed, "GameStorage").is_none(), "an old server file's GameStorage is dropped");
    for service in ["FileStorage", "RenderedStorage", "GameStorage"] {
        assert!(game::get_service(&composed, service).is_none(), "{service} is not on the server");
    }
    let client = game::compose_client_game(scene.instance(), &game::new_shared_tree(), &game::new_custom_tree(), None);
    let storage = game::get_service(&client, "GameStorage").unwrap();
    assert!(storage.find_first_child("Crate", false).is_some());
}

#[test]
fn heap_reports_counts_and_collects() {
    let harness = Harness::new();
    harness.run(
        r#"
        local info = heap:Info()
        print("fields", type(info.LuaMemory), info.Instances > 0, info.Runtimes >= 1, type(info.ProcessMemory), type(info.DecodedSounds))
        local before = heap:Snapshot()
        local lights = {}
        for index = 1, 25 do
            lights[index] = Instance.new("PointLight")
        end
        local diff = heap:Diff(before)
        print("diff", type(diff.Counts.PointLight) == "number", type(diff.Instances) == "number")
        print("counts", heap:GetInstanceCounts().PointLight >= 25)
        lights = nil
        local junk = {}
        for index = 1, 20000 do
            junk[index] = { index }
        end
        local holding = heap:Info().LuaMemory
        junk = nil
        print("collected", heap:Collect() >= 0 and heap:Info().LuaMemory < holding)
        print("trim", type(heap:Trim()))
        print("type", typeof(heap), (pcall(function() return heap.Missing end)))
        "#,
    );
    harness.expect_printed(&["fields number true true number number", "diff true true", "counts true", "collected true", "trim number", "type Heap false"]);
}

#[test]
fn dropped_runtimes_leave_global_signals_clean() {
    use shade_core::scripting::signal_api::LuaSignal;
    let signal = shade_core::GameBindableInput::new("Probe");
    {
        let harness = Harness::new();
        harness.runtime.define_global("probe", LuaSignal(signal.clone())).unwrap();
        harness.run(
            r#"
            for index = 1, 50 do
                probe:BindAction("handler" .. index, function() end)
            end
            print("bound")
            "#,
        );
        harness.expect_printed(&["bound"]);
        assert_eq!(signal.binding_count(), 50);
    }
    assert_eq!(signal.binding_count(), 0, "a dropped runtime's handlers no longer count");
    for _ in 0..100 {
        signal.fire(Vec::new());
    }
    assert!(!signal.has_bindings());
}

#[test]
fn scheduler_bookkeeping_stays_bounded() {
    let harness = Harness::new();
    harness.run(
        r#"
        for index = 1, 500 do
            task.spawn(function() task.wait() end)
            local co = coroutine.wrap(function() coroutine.yield() end)
            co()
            co()
            task.defer(function() end)
            task.delay(0, function() end)
        end
        task.wait(0.05)
        print("done")
        "#,
    );
    harness.expect_printed(&["done"]);
    harness.pump_for(Duration::from_millis(20));
    harness.runtime.lua().gc_collect().unwrap();
    let tracked = harness.runtime.scheduler().tracked_threads(harness.runtime.lua());
    assert!(tracked < 5, "{tracked} finished threads are still tracked");
}

#[test]
fn preload_async_takes_lists_and_reports_each_item() {
    use shade_core::preload::{ItemState, PreloadStatus, TargetKey};
    shade_core::preload::mark_rendering();
    let harness = Harness::new();
    let storage = harness.game.rendered_storage().unwrap().instance().clone();
    harness.run(
        r#"
        local RenderedStorage = game:GetService("RenderedStorage")
        task.spawn(function()
            local ok = RenderedStorage:PreloadAsync({ "ui/a.png", "ui/b.png" }, function(item, status, message)
                print("item", item, status, message ~= nil)
            end)
            print("list", ok)
        end)
        task.spawn(function()
            print("single", RenderedStorage:PreloadAsync("ui/c.png", 1))
        end)
        task.spawn(function()
            print("timed", RenderedStorage:PreloadAsync({ "ui/d.png" }, function(item, status, message)
                print("late", item, status, message)
            end, 0.2))
        end)
        print("bad", (pcall(function() RenderedStorage:PreloadAsync({ "notes.txt" }) end)))
        "#,
    );
    harness.pump_for(Duration::from_millis(30));
    let states = [("ui/a.png", ItemState::Ready), ("ui/b.png", ItemState::Failed), ("ui/c.png", ItemState::Ready), ("ui/d.png", ItemState::Pending)]
        .into_iter()
        .map(|(path, state)| (TargetKey::Asset(path.to_string()), state))
        .collect();
    shade_core::preload::publish(&storage, PreloadStatus { ready: 2, pending: 1, failed: 1 }, &states);
    harness.pump_until(|harness| harness.printed().len() >= 7);
    assert_eq!(
        harness.printed(),
        [
            "bad false",
            "item ui/a.png Loaded false",
            "item ui/b.png Failed true",
            "list false",
            "single true",
            "late ui/d.png Failed ui/d.png did not load before the timeout",
            "timed false",
        ]
    );
    harness.run(
        r#"
        local RenderedStorage = game:GetService("RenderedStorage")
        local order = {}
        local ok = RenderedStorage:PreloadAsync({ "ui/a.png" }, function(item, status)
            table.insert(order, item .. " " .. status)
        end)
        print("ready", ok, order[1], RenderedStorage:IsPreloaded("ui/a.png"))
        "#,
    );
    harness.pump_until(|harness| harness.printed().len() >= 8);
    assert_eq!(harness.printed()[7], "ready true ui/a.png Loaded true");
}

fn gc_project(class: &str, count: usize) -> (PathBuf, ScriptRuntime, OutputSink) {
    let root = std::env::temp_dir().join(format!("shade-gc-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(root.join("assets")).unwrap();
    let model = shade_core::Instance::new("Folder").unwrap();
    model.set_name("Big").unwrap();
    for _ in 0..count {
        shade_core::Instance::new(class).unwrap().set_parent(Some(&model)).unwrap();
    }
    std::fs::write(root.join("assets/Big.shademodel"), shade_core::project::encode_model(&model).unwrap()).unwrap();
    let game = DataModel::new(Some(shade_core::Vfs::new(root.join("assets"))));
    let output = OutputSink::new();
    let runtime = ScriptRuntime::new(game.instance().clone(), RuntimeConfig::new(root.clone(), output.clone(), SceneDirector::default())).unwrap();
    (root, runtime, output)
}

fn live(class: &str) -> usize {
    shade_core::instance::class_registry().get(class).unwrap().meta.live()
}

fn pump_until(runtime: &ScriptRuntime, output: &OutputSink, done: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !done() {
        assert!(Instant::now() < deadline, "timed out; output so far: {:#?}", output.snapshot());
        runtime.step();
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn shade_gc_frees_dropped_file_storage_reads() {
    let (root, runtime, output) = gc_project("SoundTremolo", 3000);
    let before = live("SoundTremolo");
    let collected = shade_core::gc::stats().collected;
    runtime
        .execute(
            "Test",
            r#"
            local storage = game:GetService("FileStorage")
            for index = 1, 3 do
                local copy = storage.Big
                assert(#copy:GetChildren() == 3000)
            end
            local loaded = storage:LoadAsync("Big")
            loaded = nil
            print("dropped")
            "#,
        )
        .unwrap();
    pump_until(&runtime, &output, || output.contains("dropped"));
    pump_until(&runtime, &output, || live("SoundTremolo") <= before);
    assert!(shade_core::gc::stats().collected >= collected + 3000);
    assert!(output.snapshot().iter().all(|entry| entry.level != OutputLevel::Error), "{:#?}", output.snapshot());
    drop(runtime);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn shade_gc_keeps_everything_still_reachable() {
    let (root, runtime, output) = gc_project("SoundChorus", 500);
    let before = live("SoundChorus");
    runtime
        .execute(
            "Test",
            r#"
            local storage = game:GetService("FileStorage")
            local held = storage.Big
            local kept = { model = storage:LoadAsync("Big") }
            local reparented = storage.Big
            reparented.Name = "Placed"
            reparented.Parent = workspace
            reparented = nil
            local captured = storage.Big
            local function later()
                return captured
            end
            local part = Instance.new("Part")
            local detached = Instance.new("Folder", workspace)
            detached.Parent = nil
            for round = 1, 6 do
                local garbage = storage.Big
                garbage = nil
                heap:Collect()
                task.wait(0.05)
            end
            part.Parent = workspace
            print("held", held.Name, #held:GetChildren(), kept.model.Name, workspace.Placed ~= nil, later().Name, part.Parent == workspace, detached.Parent == nil)
            "#,
        )
        .unwrap();
    pump_until(&runtime, &output, || output.contains("held"));
    for _ in 0..50 {
        runtime.step();
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(output.contains("held Big 500 Big true Big true true"), "{:#?}", output.snapshot());
    assert!(live("SoundChorus") >= before + 2000, "the four reachable copies survive collection");
    drop(runtime);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn nanite_groups_control_quality_and_pivot_like_models() {
    let harness = Harness::new();
    harness.run(
        r#"
        local group = Instance.new("NaniteGroup")
        group.Parent = workspace
        print(group:IsA("Model"), group.FullQualityDistance, group.Falloff, group.Levels, group.UseOriginalHitbox, group.ManualQuality)
        local near = Instance.new("Part")
        near.Position = Vector3.new(0, 0, 0)
        near.Parent = group
        local far = Instance.new("Part")
        far.Position = Vector3.new(4000, 0, 0)
        far.Parent = group
        local loose = Instance.new("Part")
        loose.Parent = workspace
        group.DefaultQuality = 0.25
        print(group:GetQuality(near), group:GetLevel(near))
        print(group:GetQualityAt(0), group:GetQualityAt(5000))
        group.Falloff = Enum.QualityFalloff.Linear
        print(group:GetQualityAt(544))
        group.QualityCurve = NumberSequence.new(1, 0.5)
        group.Falloff = "Custom"
        print(group:GetQualityAt(5000))
        workspace.CurrentCamera.CFrame = CFrame.new(0, 0, 0)
        print(group:GetDistance(far))
        group.Tracker = far
        print(group:GetDistance(near), group.Tracker == far)
        print("badtracker", (pcall(function() group.Tracker = Instance.new("Folder") end)), group.Tracker == far)
        group:SetPartQuality(near, 0.75)
        print(group:GetPartQuality(near), near:GetAttribute("NaniteQuality"), group:GetQuality(near))
        group:SetPartQuality(near, nil)
        print(group:GetPartQuality(near), near:GetAttribute("NaniteQuality"))
        group:SetPartIgnored(far, true)
        print(far:GetAttribute("NaniteIgnore"), group:GetQuality(far), #group:GetMembers())
        group:SetPartIgnored(far, false)
        print(#group:GetMembers(), (pcall(group.GetQuality, group, loose)))
        group.ManualQuality = 0.5
        print(group:GetQuality(near), group:GetQualityAt(0))
        group.ManualQuality = -1
        group:Refresh()
        local inner = Instance.new("NaniteGroup")
        inner.Parent = group
        far.Parent = inner
        print(#group:GetMembers(), #inner:GetMembers(), (pcall(group.GetQuality, group, far)))
        far.Parent = group
        inner:Destroy()
        group:PivotTo(CFrame.new(10, 0, 0))
        print(near.Position, far.Position, group:GetPivot().Position)
        group:ScaleTo(2)
        print(group:GetScale(), near.Size, near.Position, far.Position)
        print(group:GetQuality(near), group.WorldPivot.Position)
        local copy = group:Clone()
        print(copy.ClassName, copy.DefaultQuality, copy.Falloff, copy.QualityCurve.Keypoints[2].Value, #copy:GetMembers())
        "#,
    );
    harness.expect_printed(&[
        "true 64 Enum.QualityFalloff.Smooth 4 true -1",
        "0.25 3",
        "1 0",
        "0.5",
        "0.5",
        "4000",
        "4000 true",
        "badtracker false true",
        "0.75 0.75 0.75",
        "nil nil",
        "true 1 1",
        "2 false",
        "0.5 0.5",
        "1 1 false",
        "-1990, 0, 0 2010, 0, 0 10, 0, 0",
        "2 8, 2, 4 -3990, 0, 0 4010, 0, 0",
        "0.25 10, 0, 0",
        "NaniteGroup 0.25 Enum.QualityFalloff.Custom 0.5 2",
    ]);
}

const TEST_CONTAINER_CLASS: &str = r#"
class TestContainer
behaviour allowed

property Label: string = "box"
property readonly Serial: number = 7
property Position: Vector3
property Owner: BasePart?
property Link: TestContainer?
property Signalled: signal(count: number)
method Describe(): string
method Info(): string
method Stamp(value: number)
method Place(position: Vector3)
event Opened(who: string)
"#;

const TEST_CONTAINER_UNIT: &str = r##"
function class.Registered()
	class.Data.Registered = (class.Data.Registered or 0) + 1
	class.Data.Order = {}
end

function class.Constructed(self)
	self.Data.Log = { "container" }
	table.insert(class.Data.Order, self.Name)
end

function class.Describe(self)
	return "container " .. self.Label
end

function class.Info(self)
	return `{class.Data.Registered}/{#class.Data.Order}`
end

function class.Stamp(self, value)
	self.Serial = value
end

function class.Place(self, position)
	self.Position = position
end

function class.Changing(self, property, value)
	if property == "Position" then
		return Vector3.new(math.round(value.X), math.round(value.Y), math.round(value.Z))
	end
	if property == "Label" and value == "forbidden" then
		error("Label can't be forbidden", 0)
	end
	return value
end

function class.Changed(self, property)
	table.insert(self.Data.Log, property)
end

function class.ChildAdded(self, child)
	table.insert(self.Data.Log, "+" .. child.Name)
end

function class.ChildRemoved(self, child)
	table.insert(self.Data.Log, "-" .. child.Name)
end

function class.AncestryChanged(self, child, parent)
	table.insert(self.Data.Log, `^{child.Name}>{if parent then parent.Name else "nil"}`)
end

function class.AttributeChanged(self, name, value)
	table.insert(self.Data.Log, `@{name}={value}`)
end

function class.TagAdded(self, tag)
	table.insert(self.Data.Log, "#" .. tag)
end

function class.TagRemoved(self, tag)
	table.insert(self.Data.Log, "!" .. tag)
end

function class.Destroying(self)
	print("destroying", self.Name)
end
"##;

const TEST_INVENTORY_CLASS: &str = r#"
-- an inventory is a container with a capacity
class TestInventory
inherits TestContainer
behaviour denied

property Capacity: number = 10
property Items: number = 0
method AddItem(item: string, count: number?): boolean
method Describe(): string
method ParentFirst(): boolean
event ItemAdded(item: string, count: number)
"#;

const TEST_INVENTORY_UNIT: &str = r#"
function class.Registered()
	class.Data.ParentFirst = class.Super.Data.Registered == 1
end

function class.Constructed(self)
	table.insert(self.Data.Log, "inventory")
	self.Data.Items = {}
end

function class.AddItem(self, item, count)
	count = count or 1
	if self.Items + count > self.Capacity then
		return false
	end
	table.insert(self.Data.Items, item)
	self.Items += count
	self.ItemAdded:Fire(item, count)
	return true
end

function class.Describe(self)
	return "inventory/" .. class.Super.Describe(self)
end

function class.ParentFirst(self)
	return class.Data.ParentFirst
end

function class.Changing(self, property, value)
	if property == "Capacity" then
		return math.clamp(value, 0, 100)
	end
	return class.Super.Changing(self, property, value)
end

function class.Changed(self, property, value, old)
	class.Super.Changed(self, property, value, old)
	self.Data.Last = property
end
"#;

const TEST_BROKEN_CLASS: &str = "class TestBroken\nmethod Missing()\nmethod Poke(target: Instance)\n";

const TEST_BROKEN_UNIT: &str = "function class.Poke(self, target)\n\ttarget.Serial = 1\nend\n\nfunction class.Undeclared(self)\nend\n";

const TEST_SERVICE_CLASS: &str = "class TestService\nservice\nproperty Counter: number = 0\nproperty readonly Made: number = 0\nmethod Bump(): number\nmethod MakeItem(name: string): TestItem\nmethod CloneItem(item: TestItem): TestItem\nmethod Constructions(): number\n";

const TEST_SERVICE_UNIT: &str = r#"
function class.Constructed(self)
	self.Data.Constructed = (self.Data.Constructed or 0) + 1
	class.Data.Count = (class.Data.Count or 0) + 1
end

function class.Bump(self)
	self.Counter += 1
	return self.Counter
end

function class.MakeItem(self, name)
	local item = Instance.new("TestItem")
	item.Name = name
	self.Made += 1
	return item
end

function class.CloneItem(self, item)
	return item:Clone()
end

function class.Constructions(self)
	return class.Data.Count
end
"#;

const TEST_DAMAGEABLE_TRAIT: &str = "trait TestDamageable\nrequires TestLiving\nproperty readonly Health: number = 100 min 0 max 100\nmethod TakeDamage(amount: number): number\nmethod Heal(amount: number)\nevent Damaged(amount: number)\n";

const TEST_DAMAGEABLE_UNIT: &str = r#"
function trait.Registered()
	trait.Data.Registered = (trait.Data.Registered or 0) + 1
end

function trait.Constructed(self)
	self.Data.TraitLog = { "damageable" }
end

function trait.TakeDamage(self, amount)
	self.Health -= amount
	self.Damaged:Fire(amount)
	return self.Health
end

function trait.Heal(self, amount)
	self.Health += amount
end
"#;

const TEST_GOLEM_UNIT: &str = r#"
function class.Constructed(self)
	table.insert(self.Data.TraitLog, "golem")
end

function class.Heal(self, amount)
	self.Health += amount * 2
end

function class.Describe(self)
	return `golem {self.Health}`
end

function class.Changing(self, property, value)
	if property == "Speed" then
		self.Data.SawSpeed = value
	end
	return value
end
"#;

static CLASS_LOCK: std::sync::RwLock<()> = std::sync::RwLock::new(());
static CLASS_INSTALL: std::sync::Mutex<u64> = std::sync::Mutex::new(u64::MAX);
static CLASS_FIXTURE: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

fn write_classes(root: &std::path::Path, files: &[(&str, &str)]) {
    for (relative, contents) in files {
        let path = root.join(relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, contents).unwrap();
    }
}

fn class_fixture() -> &'static PathBuf {
    CLASS_FIXTURE.get_or_init(|| {
        let root = std::env::temp_dir().join(format!("shade-classes-{}", uuid::Uuid::new_v4()));
        write_classes(
            &root,
            &[
                ("classes/TestContainer.class", TEST_CONTAINER_CLASS),
                ("classes/TestContainer/unit.luau", TEST_CONTAINER_UNIT),
                ("classes/TestInventory.class", TEST_INVENTORY_CLASS),
                ("classes/TestInventory/unit.luau", TEST_INVENTORY_UNIT),
                ("classes/Broken/TestBroken.class", TEST_BROKEN_CLASS),
                ("classes/Broken/TestBroken/unit.luau", TEST_BROKEN_UNIT),
                ("classes/Enums/TestRarity.enum", "-- loot tiers\nenum TestRarity\nCommon\nRare = 5\nEpic\nLegendary = 10\n"),
                ("classes/TestLoot.class", "class TestLoot\nproperty Tier: Enum.TestRarity = Rare\nproperty Backup: Enum.TestRarity\nmethod Upgrade()\nmethod Grade(): Enum.TestRarity\nevent Rolled(tier: Enum.TestRarity)\n"),
                ("classes/Services/TestService.class", TEST_SERVICE_CLASS),
                ("classes/Services/TestService/unit.luau", TEST_SERVICE_UNIT),
                ("classes/Services/TestServerOnly.class", "class TestServerOnly\nservice server\n"),
                ("classes/Services/TestSharedService.class", "class TestSharedService\nservice shared\nproperty Motd: string = \"hi\"\n"),
                ("classes/Services/TestPlayers.class", "class TestPlayers\nservice custom\nproperty MaxPlayers: number = 8\nmethod Count(): number\n"),
                ("classes/Services/TestPlayers/unit.luau", "function class.Constructed(self)\n\tself.Data.Seen = #self:GetChildren()\nend\n\nfunction class.Count(self)\n\treturn #self:GetChildren()\nend\n"),
                ("classes/Services/TestServerRegistry.class", "class TestServerRegistry\nservice custom server\n"),
                ("classes/Services/TestClientHud.class", "class TestClientHud\nservice custom client\n"),
                ("classes/TestItem.class", "class TestItem\ninternal\nproperty Power: number = 1\n"),
                ("classes/TestSubItem.class", "class TestSubItem\ninherits TestItem\n"),
                ("classes/Traits/TestLiving.trait", "trait TestLiving\nproperty readonly Alive: boolean = true\nmethod Kill()\n"),
                ("classes/Traits/TestLiving/unit.luau", "function trait.Kill(self)\n\tself.Alive = false\nend\n"),
                ("classes/Traits/TestDamageable.trait", TEST_DAMAGEABLE_TRAIT),
                ("classes/Traits/TestDamageable/unit.luau", TEST_DAMAGEABLE_UNIT),
                ("classes/TestGolem.class", "class TestGolem\nimplements TestDamageable\nproperty Speed: number = 4 min 0 max 10\nmethod Describe(): string\n"),
                ("classes/TestGolem/unit.luau", TEST_GOLEM_UNIT),
                ("classes/Rules/TestVault.class", "class TestVault\nchildren [TestCoin, Folder]\ndescendants [TestCoin, Folder, TestGolem]\n"),
                ("classes/Rules/TestPurse.class", "class TestPurse\ninherits TestVault\nchildren [TestCoin]\n"),
                ("classes/Rules/TestCoin.class", "class TestCoin\nparents [TestVault, Folder]\nproperty Value: number = 1 min 1\nproperty Owner: TestDamageable?\n"),
                ("classes/TestLoot/unit.luau", "function class.Upgrade(self)\n\tself.Tier = Enum.TestRarity.Legendary\n\tself.Rolled:Fire(self.Tier)\nend\n\nfunction class.Grade(self)\n\treturn self.Tier\nend\n"),
            ],
        );
        root
    })
}

fn install_fixture() {
    let mut installed = CLASS_INSTALL.lock().unwrap_or_else(|error| error.into_inner());
    if *installed == shade_core::custom::generation() {
        return;
    }
    let diagnostics = shade_core::custom::load_project(class_fixture());
    let errors: Vec<String> = diagnostics.iter().filter(|diagnostic| diagnostic.severity == shade_core::custom::Severity::Error).map(|diagnostic| diagnostic.text()).collect();
    assert!(errors.is_empty(), "fixture classes failed: {errors:#?}");
    *installed = shade_core::custom::generation();
}

fn shared_classes() -> std::sync::RwLockReadGuard<'static, ()> {
    let guard = CLASS_LOCK.read().unwrap_or_else(|error| error.into_inner());
    install_fixture();
    guard
}

fn exclusive_classes() -> std::sync::RwLockWriteGuard<'static, ()> {
    CLASS_LOCK.write().unwrap_or_else(|error| error.into_inner())
}

#[test]
fn custom_classes_construct_inherit_and_dispatch() {
    let _classes = shared_classes();
    let harness = Harness::new();
    harness.run(
        r#"
        local inv = Instance.new("TestInventory")
        print(inv.ClassName, inv:IsA("TestContainer"), inv:IsA("BaseInstance"), inv:IsA("Folder"))
        print(inv.Capacity, inv.Label, inv.Serial, inv.Position, inv.Owner)
        print(table.concat(inv.Data.Log, ","), inv:ParentFirst())
        print(inv:Describe(), inv:Info())
        print(inv:AddItem("apple", 3), inv.Items, inv:AddItem("rock", 20), #inv.Data.Items)
        local folder = Instance.new("Folder")
        inv.Parent = folder
        print(folder:FindFirstChildOfClass("TestInventory") == inv, folder:FindFirstChildWhichIsA("TestContainer") == inv)
        local box = Instance.new("TestContainer")
        print(box:Describe(), box.Data ~= inv.Data, rawequal(box.Data, box.Data), box:Info())
        local names = {}
        for _, name in inv:GetPropertyNames() do
            if name == "Capacity" or name == "Serial" then
                table.insert(names, name)
            end
        end
        print(table.concat(names, ","))
        "#,
    );
    harness.expect_printed(&[
        "TestInventory true true false",
        "10 box 7 0, 0, 0 nil",
        "container,inventory true",
        "inventory/container box 1/1",
        "true 3 false 1",
        "true true",
        "container box true true 1/2",
        "Serial,Capacity",
    ]);
}

#[test]
fn custom_properties_fire_changed_and_guard_read_only() {
    let _classes = shared_classes();
    let harness = Harness::new();
    harness.run(
        r#"
        local box = Instance.new("TestContainer")
        local changed = {}
        box.Changed:BindAction("t", function(name) table.insert(changed, name) end)
        box:GetPropertyChangedSignal("Label"):BindAction("t", function() print("label", box.Label) end)
        box:GetPropertyChangedSignal("Serial"):BindAction("t", function() print("serial", box.Serial) end)
        box.Label = "crate"
        box:Stamp(42)
        task.wait()
        print(table.concat(changed, ","))
        local ok, message = pcall(function() box.Serial = 1 end)
        print(ok, tostring(message):find("Serial is a read%-only property of TestContainer") ~= nil, box.Serial)
        "#,
    );
    harness.expect_printed(&["label crate", "serial 42", "Label,Serial", "false true 42"]);
}

#[test]
fn unit_hooks_shape_outside_writes_and_inside_writes_skip_changing() {
    let _classes = shared_classes();
    let harness = Harness::new();
    harness.run(
        r#"
        local box = Instance.new("TestContainer")
        box.Position = Vector3.new(1.5, 2.25, 3.75)
        print(box.Position)
        box:Place(Vector3.new(1.5, 2.25, 3.75))
        print(box.Position)
        local ok, message = pcall(function() box.Label = "forbidden" end)
        print(ok, tostring(message):find("Label can't be forbidden", 1, true) ~= nil, box.Label)
        local inv = Instance.new("TestInventory")
        inv.Capacity = 500
        inv.Position = Vector3.new(0.75, 0, 0)
        print(inv.Capacity, inv.Position)
        inv:Stamp(9)
        print(inv.Serial, tostring((select(2, pcall(function() inv.Serial = 3 end)))):find("read%-only") ~= nil)
        local other = Instance.new("TestBroken")
        local poked, reason = pcall(function() other:Poke(inv) end)
        print(poked, tostring(reason):find("Serial is a read%-only property of TestInventory") ~= nil, inv.Serial)
        task.wait()
        print(table.concat(box.Data.Log, ","))
        print(table.concat(inv.Data.Log, ","), inv.Data.Last)
        "#,
    );
    harness.expect_printed(&[
        "2, 2, 4",
        "1.5, 2.25, 3.75",
        "false true box",
        "100 1, 0, 0",
        "9 true",
        "false true 9",
        "container,Position,Position",
        "container,inventory,Capacity,Position,Serial Serial",
    ]);
}

#[test]
fn unit_hooks_mirror_instance_events() {
    let _classes = shared_classes();
    let harness = Harness::new();
    harness.run(
        r#"
        local box = Instance.new("TestContainer")
        box.Name = "Box"
        local outer = Instance.new("Folder")
        outer.Name = "Outer"
        box.Parent = outer
        local child = Instance.new("Folder")
        child.Name = "Kid"
        child.Parent = box
        child.Parent = nil
        box:SetAttribute("Level", 3)
        box:AddTag("Loot")
        box:RemoveTag("Loot")
        local top = Instance.new("Folder")
        top.Name = "Top"
        outer.Parent = top
        task.wait()
        print(table.concat(box.Data.Log, ","))
        box:Destroy()
        task.wait()
        print("done")
        "#,
    );
    harness.expect_printed(&["container,Name,Parent,^Box>Outer,+Kid,-Kid,@Level=3,#Loot,!Loot,^Outer>Top", "destroying Box", "done"]);
}

#[test]
fn custom_events_and_signal_properties_fire() {
    let _classes = shared_classes();
    let harness = Harness::new();
    harness.run(
        r#"
        local inv = Instance.new("TestInventory")
        inv.ItemAdded:BindAction("t", function(item, count) print("added", item, count) end)
        inv.Signalled:BindAction("t", function(count) print("signalled", count) end)
        inv.Opened:Once("t", function(who) print("opened by", who) end)
        inv:AddItem("pear", 2)
        inv.Signalled:Fire(5)
        inv.Opened:Fire("ada")
        task.wait()
        local ok, message = pcall(function() inv.ItemAdded = 1 end)
        print(ok, tostring(message):find("ItemAdded is an event of TestInventory") ~= nil, inv.ItemAdded.Name)
        "#,
    );
    harness.expect_printed(&["added pear 2", "signalled 5", "opened by ada", "false true ItemAdded"]);
}

#[test]
fn custom_instances_clone_with_remapped_references() {
    let _classes = shared_classes();
    let harness = Harness::new();
    harness.run(
        r#"
        local inv = Instance.new("TestInventory")
        inv.Name = "Bag"
        local part = Instance.new("Part")
        part.Name = "Handle"
        part.Parent = inv
        local inner = Instance.new("TestContainer")
        inner.Name = "Inner"
        inner.Parent = inv
        inv.Owner = part
        inv.Link = inner
        inv.Capacity = 42
        inv:AddItem("gem")
        local ok, message = pcall(function() inv.Owner = Instance.new("Folder") end)
        print(ok, tostring(message):find("BasePart expected, got Folder") ~= nil)
        ok, message = pcall(function() inv.Link = Instance.new("Part") end)
        print(ok, tostring(message):find("TestContainer expected, got Part") ~= nil)
        local copy = inv:Clone()
        print(copy.Capacity, copy.Owner == copy.Handle, copy.Link == copy.Inner, copy.Owner ~= part, copy.Items)
        print(#copy.Data.Items, table.concat(copy.Data.Log, ","), copy.Inner.Data.Log[1])
        print(inv:Info(), copy:Info())
        part:Destroy()
        print(inv.Owner, copy.Owner ~= nil)
        "#,
    );
    harness.expect_printed(&["false true", "false true", "42 true true true 1", "0 container,inventory container", "1/4 1/4", "nil true"]);
}

#[test]
fn custom_classes_deny_behaviours_and_explain_missing_methods() {
    let _classes = shared_classes();
    let harness = Harness::new();
    harness.run(
        r#"
        local inv = Instance.new("TestInventory")
        local ok, message = pcall(function() inv.Behaviour = Instance.new("BehaviourScript") end)
        print(ok, tostring(message):find("can't take a Behaviour") ~= nil)
        local box = Instance.new("TestContainer")
        box.Behaviour = Instance.new("BehaviourScript")
        print(box.Behaviour ~= nil)
        local broken = Instance.new("TestBroken")
        ok, message = pcall(function() broken:Missing() end)
        print(ok, tostring(message):find("doesn't define function class.Missing", 1, true) ~= nil)
        ok, message = pcall(function() return broken.Undeclared end)
        print(ok, tostring(message):find("Undeclared is not a valid member of TestBroken", 1, true) ~= nil)
        ok, message = pcall(function() broken.Data = {} end)
        print(ok, tostring(message):find("can't be replaced", 1, true) ~= nil)
        "#,
    );
    harness.expect_printed(&["false true", "true", "false true", "false true", "false true"]);
}

#[test]
fn runtimes_construct_existing_instances_before_scripts_run() {
    let _classes = shared_classes();
    let game = DataModel::new(None);
    let pre = shade_core::instance::Instance::new("TestContainer").unwrap();
    pre.set_name("Pre").unwrap();
    pre.set_parent(Some(game.workspace().unwrap().instance())).unwrap();
    let harness = Harness::build(game, NetworkRole::Client);
    harness.run(
        r#"
        local fresh = Instance.new("TestContainer")
        fresh.Name = "Fresh"
        print(fresh:Info(), workspace.Pre.Data.Log[1])
        "#,
    );
    harness.expect_printed(&["1/2 container"]);
}

#[test]
fn custom_instances_round_trip_through_scene_json_and_binary() {
    let _classes = shared_classes();
    let harness = Harness::new();
    harness.run(
        r#"
        local inv = Instance.new("TestInventory")
        inv.Name = "Bag"
        inv.Capacity = 33
        inv.Label = "sack"
        inv:Stamp(77)
        inv.Position = Vector3.new(4, 5, 6)
        local part = Instance.new("Part")
        part.Name = "Handle"
        part.Parent = inv
        inv.Owner = part
        inv.Parent = workspace
        print("ready")
        "#,
    );
    harness.expect_printed(&["ready"]);
    let game = harness.game.instance().clone();
    let json = shade_core::project::encode_scene(&game).unwrap();
    let text = String::from_utf8(json.clone()).unwrap();
    assert!(text.contains("\"Capacity\"") && text.contains("\"Serial\"") && text.contains("\"TestInventory\""), "{text}");
    let binary = shade_core::binary::encode(&shade_core::project::snapshot_scene(&game).unwrap());
    for bytes in [json, binary] {
        let loaded = shade_core::project::decode_scene(&bytes, None).unwrap();
        let workspace = loaded.find_first_child_of_class("Workspace").unwrap();
        let bag = workspace.find_first_child("Bag", false).unwrap();
        assert_eq!(bag.class_name(), "TestInventory");
        assert_eq!(bag.get_property("Capacity").unwrap(), shade_core::instance::Variant::Number(33.0));
        assert_eq!(bag.get_property("Serial").unwrap(), shade_core::instance::Variant::Number(77.0));
        assert_eq!(bag.get_property("Label").unwrap(), shade_core::instance::Variant::String("sack".into()));
        assert_eq!(bag.get_property("Position").unwrap().display(), "4, 5, 6");
        let handle = bag.find_first_child("Handle", false).unwrap();
        assert_eq!(bag.get_property("Owner").unwrap(), shade_core::instance::Variant::Instance(Some(handle)));
        let reloaded = Harness::build(loaded.cast::<DataModel>().unwrap(), NetworkRole::Client);
        reloaded.run("print(table.concat(workspace.Bag.Data.Log, ','), workspace.Bag:Describe(), workspace.Bag.Owner.Name)");
        reloaded.expect_printed(&["container,inventory inventory/container sack Handle"]);
    }
}

#[test]
fn unknown_classes_keep_their_data_until_defined_and_reloads_migrate() {
    use shade_core::instance::{SerializedValue, Variant};
    let _classes = exclusive_classes();
    let game = DataModel::new(None);
    let folder = shade_core::instance::Instance::new("Folder").unwrap();
    folder.set_name("Friend").unwrap();
    folder.set_parent(Some(game.workspace().unwrap().instance())).unwrap();
    let mut snapshot = shade_core::project::snapshot_scene(game.instance()).unwrap();
    let workspace = snapshot.children.iter_mut().find(|child| child.class == "Workspace").unwrap();
    let mut ghost = workspace.children[0].clone();
    ghost.class = String::from("TestGhost");
    ghost.uuid = uuid::Uuid::new_v4();
    ghost.name = String::from("Ghost");
    ghost.properties.insert(String::from("Power"), SerializedValue::Number(5.0));
    ghost.properties.insert(String::from("Friend"), SerializedValue::Instance(Some(folder.uuid())));
    ghost.properties.insert(String::from("Tint"), SerializedValue::Color3([1.0, 0.5, 0.0]));
    workspace.children.push(ghost);
    let bytes = shade_core::project::encode_snapshot(snapshot).unwrap();
    let loaded = shade_core::project::decode_scene(&bytes, None).unwrap();
    let ghost = loaded.find_first_child_of_class("Workspace").unwrap().find_first_child("Ghost", false).unwrap();
    assert_eq!(ghost.class_name(), "TestGhost");
    assert!(ghost.get_property("Power").is_err());
    let saved = String::from_utf8(shade_core::project::encode_scene(&loaded).unwrap()).unwrap();
    assert!(saved.contains("\"TestGhost\"") && saved.contains("\"Power\"") && saved.contains("\"Tint\"") && saved.contains(&folder.uuid().to_string()));

    let root = std::env::temp_dir().join(format!("shade-ghost-{}", uuid::Uuid::new_v4()));
    write_classes(&root, &[("classes/TestGhost.class", "class TestGhost\nproperty Power: number\nproperty Friend: Folder?\nproperty Tint: Color3\n")]);
    let diagnostics = shade_core::custom::load_project(&root);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    assert!(std::ptr::eq(ghost.class(), shade_core::instance::class_registry().get("TestGhost").unwrap()));
    assert_eq!(ghost.get_property("Power").unwrap(), Variant::Number(5.0));
    assert_eq!(ghost.get_property("Friend").unwrap().display(), "Workspace.Friend");
    assert_eq!(ghost.get_property("Tint").unwrap().display(), shade_core::datatypes::Color3::new(1.0, 0.5, 0.0).to_string());

    write_classes(&root, &[("classes/TestGhost.class", "class TestGhost\nproperty Power: string\nproperty Friend: Part?\nproperty Extra: number = 3\n")]);
    let diagnostics = shade_core::custom::load_project(&root);
    assert_eq!(diagnostics.len(), 1, "{diagnostics:?}");
    assert_eq!(diagnostics[0].severity, shade_core::custom::Severity::Warning);
    assert!(diagnostics[0].text().starts_with("classes/TestGhost.class:3: TestGhost.Friend: 1 instance(s)"), "{}", diagnostics[0].text());
    assert_eq!(ghost.get_property("Power").unwrap(), Variant::String(String::from("5")));
    assert_eq!(ghost.get_property("Friend").unwrap(), Variant::Instance(None));
    assert_eq!(ghost.get_property("Extra").unwrap(), Variant::Number(3.0));
    let saved = String::from_utf8(shade_core::project::encode_scene(&loaded).unwrap()).unwrap();
    assert!(saved.contains("\"Tint\""), "removed properties keep their saved value");

    shade_core::custom::clear();
    let orphan = shade_core::instance::Instance::new("TestGhost");
    assert!(orphan.is_err());
    assert_eq!(ghost.class_name(), "TestGhost");
    let _ = std::fs::remove_dir_all(&root);
}

fn documented_block(document: &str, marker: &str) -> String {
    let start = document.find(marker).unwrap_or_else(|| panic!("the guide has no {marker}"));
    let fence = document[start..].find("```").unwrap() + start;
    let body = document[fence..].find('\n').unwrap() + fence + 1;
    let end = document[body..].find("```").unwrap() + body;
    document[body..end].to_string()
}

#[test]
fn custom_class_guide_example_runs_as_documented() {
    let _classes = exclusive_classes();
    let document = include_str!("../../../docs/pages/shade-script.md");
    let section = &document[document.find("## Full example").unwrap()..];
    let root = std::env::temp_dir().join(format!("shade-guide-{}", uuid::Uuid::new_v4()));
    let files: Vec<(&str, String)> = ["classes/Container.class", "classes/Container/unit.luau", "classes/Inventory.class", "classes/Inventory/unit.luau"]
        .into_iter()
        .map(|path| (path, documented_block(section, &format!("`{path}`:"))))
        .collect();
    write_classes(&root, &files.iter().map(|(path, contents)| (*path, contents.as_str())).collect::<Vec<_>>());
    let diagnostics = shade_core::custom::load_project(&root);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    let harness = Harness::new();
    harness.run(&documented_block(section, "A script using it:"));
    harness.pump_until(|harness| harness.printed().len() >= 7);
    let printed = harness.printed();
    assert_eq!(&printed[..5], ["true", "false", "100", "3, 5, 0", "box is open true"]);
    assert!(printed[5].starts_with("false ") && printed[5].contains("Count is a read-only property of Inventory"), "{}", printed[5]);
    assert_eq!(printed[6], "added sword 1");
    harness.run("task.wait() print(workspace.Backpack.Grip.Position)");
    harness.pump_until(|harness| harness.printed().len() >= 8);
    assert_eq!(harness.printed()[7], "3, 5, 0");
    shade_core::custom::clear();
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn custom_panel_guide_example_runs_as_documented() {
    use shade_core::datatypes::Color3;
    use shade_core::instance::{Instance, Variant, game};
    let _classes = exclusive_classes();
    let document = include_str!("../../../docs/pages/shade-script.md");
    let section = &document[document.find("#### Example: a Players service").unwrap()..];
    let root = std::env::temp_dir().join(format!("shade-custom-guide-{}", uuid::Uuid::new_v4()));
    let files: Vec<(&str, String)> = ["classes/Players.class", "classes/Players/unit.luau"].into_iter().map(|path| (path, documented_block(section, &format!("`{path}`:")))).collect();
    write_classes(&root, &files.iter().map(|(path, contents)| (*path, contents.as_str())).collect::<Vec<_>>());
    let diagnostics = shade_core::custom::load_project(&root);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    let custom = game::new_custom_tree();
    let players = game::get_service(&custom, "Players").unwrap();
    let add = |class: &str, name: &str, parent: &Instance| -> Instance {
        let instance = Instance::new(class).unwrap();
        instance.set_name(name).unwrap();
        instance.set_parent(Some(parent)).unwrap();
        instance
    };
    let teams = add("Folder", "Teams", &players);
    add("Folder", "Red", &teams).set_attribute("Color", Variant::Color3(Color3::new(1.0, 0.0, 0.0))).unwrap();
    add("Folder", "Blue", &teams).set_attribute("Color", Variant::Color3(Color3::new(0.0, 0.0, 1.0))).unwrap();
    add("Model", "Template", &players);
    let roster = add("ModuleScript", "Roster", &players);
    roster.set_property("SourcePath", Variant::String(String::from("scripts/Custom/Players/Roster.luau"))).unwrap();
    let client = game::compose_client_game(&game::new_scene_game(None), &game::new_shared_tree(), &custom, None);
    let harness = Harness::build(client.cast::<DataModel>().unwrap(), NetworkRole::Client);
    std::fs::create_dir_all(harness.root.join("scripts/Custom/Players")).unwrap();
    harness.write("scripts/Custom/Players/Roster.luau", &documented_block(section, "(its file is `scripts/Custom/Players/Roster.luau`):"));
    harness.run(&documented_block(section, "A Script in GameScriptService can then use it:"));
    harness.pump_until(|harness| harness.printed().len() >= 2 || !harness.lines(OutputLevel::Error).is_empty());
    assert!(harness.lines(OutputLevel::Error).is_empty(), "{:?}", harness.lines(OutputLevel::Error));
    let printed = harness.printed();
    assert!(printed[0].starts_with("8 2 Red 1, 0, 0"), "{}", printed[0]);
    assert_eq!(printed[1], "true true");
    shade_core::custom::clear();
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn custom_enums_behave_like_built_in_enums() {
    let _classes = shared_classes();
    let harness = Harness::new();
    harness.run(
        r#"
        local common = Enum.TestRarity.Common
        print(common.Name, common.Value, common.EnumType == Enum.TestRarity, tostring(common), typeof(common), typeof(Enum.TestRarity))
        print(Enum.TestRarity.Rare.Value, Enum.TestRarity.Epic.Value, Enum.TestRarity.Legendary.Value)
        local names = {}
        for _, item in Enum.TestRarity:GetEnumItems() do
            table.insert(names, `{item.Name}={item.Value}`)
        end
        print(table.concat(names, ","))
        print(Enum.TestRarity:FromName("Epic") == Enum.TestRarity.Epic, Enum.TestRarity:FromValue(10) == Enum.TestRarity.Legendary, Enum.TestRarity:FromName("Nope"), Enum.TestRarity:FromValue(3))
        print(rawequal(Enum.TestRarity.Rare, Enum.TestRarity.Rare), common:IsA("TestRarity"), common == Enum.TestRarity.Rare)
        local counts = { [Enum.TestRarity.Rare] = 1 }
        counts[Enum.TestRarity.Rare] += 1
        print(counts[Enum.TestRarity.Rare], counts[Enum.TestRarity.Epic])
        local found = false
        for _, enum in Enum:GetEnums() do
            if enum == Enum.TestRarity then
                found = true
            end
        end
        print(found, Enum.PartShape:FromName("Ball") == Enum.PartShape.Ball, (pcall(function() return Enum.TestRarity.Mythic end)))
        "#,
    );
    harness.expect_printed(&[
        "Common 0 true Enum.TestRarity.Common EnumItem Enum",
        "5 6 10",
        "Common=0,Rare=5,Epic=6,Legendary=10",
        "true true nil nil",
        "true true false",
        "2 nil",
        "true true false",
    ]);
}

#[test]
fn custom_enum_properties_default_check_and_fire_changed() {
    let _classes = shared_classes();
    let harness = Harness::new();
    harness.run(
        r#"
        local loot = Instance.new("TestLoot")
        print(loot.Tier, loot.Backup)
        loot:GetPropertyChangedSignal("Tier"):BindAction("t", function() print("tier", loot.Tier.Name) end)
        loot.Rolled:BindAction("t", function(tier) print("rolled", tier == Enum.TestRarity.Legendary) end)
        loot.Tier = Enum.TestRarity.Epic
        task.wait()
        loot.Tier = "Common"
        task.wait()
        loot:Upgrade()
        task.wait()
        local ok, message = pcall(function() loot.Tier = Enum.PartShape.Ball end)
        print(ok, tostring(message):find("Enum.TestRarity expected, got Enum.PartShape.Ball", 1, true) ~= nil)
        ok, message = pcall(function() loot.Tier = "Mythic" end)
        print(ok, tostring(message):find("Mythic is not a valid member of Enum.TestRarity", 1, true) ~= nil)
        ok, message = pcall(function() loot.Tier = 3 end)
        print(ok, tostring(message):find("3 is not a valid value of Enum.TestRarity", 1, true) ~= nil)
        loot.Backup = 6
        print(loot.Tier == Enum.TestRarity.Legendary, loot:Grade() == Enum.TestRarity.Legendary, loot.Backup.Name)
        "#,
    );
    harness.expect_printed(&[
        "Enum.TestRarity.Rare Enum.TestRarity.Common",
        "tier Epic",
        "tier Common",
        "tier Legendary",
        "rolled true",
        "false true",
        "false true",
        "false true",
        "true true Epic",
    ]);
    let loot = shade_core::instance::Instance::new("TestLoot").unwrap();
    loot.set_property("Tier", shade_core::instance::Variant::String("Epic".into())).unwrap();
    loot.set_parent(Some(harness.game.workspace().unwrap().instance())).unwrap();
    let game = harness.game.instance().clone();
    let json = shade_core::project::encode_scene(&game).unwrap();
    let text = String::from_utf8(json.clone()).unwrap();
    assert!(text.contains("\"Enum\"") && text.contains("\"Epic\""), "{text}");
    let binary = shade_core::binary::encode(&shade_core::project::snapshot_scene(&game).unwrap());
    for bytes in [json, binary] {
        let loaded = shade_core::project::decode_scene(&bytes, None).unwrap();
        let copy = loaded.find_first_child_of_class("Workspace").unwrap().find_first_child_of_class("TestLoot").unwrap();
        assert_eq!(copy.get_property("Tier").unwrap().display(), "Enum.TestRarity.Epic");
        assert_eq!(copy.get_property("Backup").unwrap().display(), "Enum.TestRarity.Common");
    }
}

#[test]
fn custom_enum_reloads_reset_removed_items_and_keep_data_without_the_enum() {
    use shade_core::instance::Variant;
    let _classes = exclusive_classes();
    let root = std::env::temp_dir().join(format!("shade-enum-reload-{}", uuid::Uuid::new_v4()));
    let class = "class ReloadThing\nproperty Grade: Enum.ReloadGrade = Low\n";
    write_classes(&root, &[("classes/ReloadGrade.enum", "enum ReloadGrade\nLow\nMid\nHigh\n"), ("classes/ReloadThing.class", class)]);
    assert!(shade_core::custom::load_project(&root).is_empty());
    let high = shade_core::instance::Instance::new("ReloadThing").unwrap();
    high.set_property("Grade", Variant::String("High".into())).unwrap();
    let mid = shade_core::instance::Instance::new("ReloadThing").unwrap();
    mid.set_property("Grade", Variant::String("Mid".into())).unwrap();

    write_classes(&root, &[("classes/ReloadGrade.enum", "enum ReloadGrade\nLow\nMid = 7\n")]);
    let diagnostics = shade_core::custom::load_project(&root);
    assert_eq!(diagnostics.len(), 1, "{diagnostics:?}");
    assert!(diagnostics[0].text().starts_with("classes/ReloadThing.class:2: ReloadThing.Grade: 1 instance(s) had a value that doesn't fit ReloadGrade"), "{}", diagnostics[0].text());
    assert_eq!(high.get_property("Grade").unwrap().display(), "Enum.ReloadGrade.Low");
    let Variant::Enum(item) = mid.get_property("Grade").unwrap() else { panic!("Grade is an enum") };
    assert_eq!((item.name(), item.value()), ("Mid", 7));
    assert!(std::ptr::eq(item.enum_type(), shade_core::enums::registry().get("ReloadGrade").unwrap()));

    std::fs::remove_file(root.join("classes/ReloadGrade.enum")).unwrap();
    let diagnostics = shade_core::custom::load_project(&root);
    assert!(diagnostics.iter().any(|diagnostic| diagnostic.text().starts_with("classes/ReloadThing.class:2: property Grade: Enum.ReloadGrade is not an enum")), "{diagnostics:?}");
    assert!(shade_core::enums::registry().get("ReloadGrade").is_none());
    assert_eq!(mid.get_property("Grade").unwrap().display(), "Enum.ReloadGrade.Mid", "instances keep their values while the class can't load");

    let game = DataModel::new(None);
    mid.set_parent(Some(game.workspace().unwrap().instance())).unwrap();
    let saved = shade_core::project::encode_scene(game.instance()).unwrap();
    shade_core::custom::clear();
    let loaded = shade_core::project::decode_scene(&saved, None).unwrap();
    let ghost = loaded.find_first_child_of_class("Workspace").unwrap().find_first_child_of_class("ReloadThing").unwrap();
    assert!(ghost.get_property("Grade").is_err());
    let resaved = String::from_utf8(shade_core::project::encode_scene(&loaded).unwrap()).unwrap();
    let grade = resaved.find("\"Grade\"").expect("the placeholder keeps Grade");
    assert!(resaved[grade..].trim_start_matches(|c: char| c != '{').starts_with("{") && resaved[grade..grade + 80].contains("\"Enum\""), "{resaved}");

    write_classes(&root, &[("classes/ReloadGrade.enum", "enum ReloadGrade\nLow\nMid = 7\n")]);
    assert!(shade_core::custom::load_project(&root).is_empty());
    assert_eq!(ghost.class_name(), "ReloadThing");
    assert_eq!(ghost.get_property("Grade").unwrap().display(), "Enum.ReloadGrade.Mid");
    shade_core::custom::clear();
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn custom_services_are_singletons_per_runtime() {
    let _classes = shared_classes();
    let harness = Harness::new();
    harness.module("Holder", "return {}");
    let lua = harness.runtime.lua();
    let strong = lua.create_function(|_, instance: shade_core::instance::Instance| Ok(instance.strong_count())).unwrap();
    harness.runtime.define_global("strongCount", strong).unwrap();
    harness.run(
        r#"
        local holder = require(game.GameModuleService.Holder)
        local a = game:GetService("TestService")
        local b = game:GetService("TestService")
        holder.first = a
        print(a.ClassName, rawequal(a, b), a == b, game:FindService("TestService") == a, game.TestService == a)
        local keys = { [a] = "service" }
        print(keys[game:GetService("TestService")])
        local children = #game:GetChildren()
        local before = strongCount(a)
        for _ = 1, 1000 do
            assert(rawequal(game:GetService("TestService"), a))
        end
        print(strongCount(a) == before, #game:GetChildren() == children, #game:GetChildren() == #game:GetChildren())
        print(a:Bump(), game:GetService("TestService"):Bump(), a.Data.Constructed, a:Constructions())
        print(tostring(select(2, pcall(Instance.new, "TestService"))):find("TestService is a service; get it with game:GetService", 1, true) ~= nil)
        print(tostring(select(2, pcall(function() return a:Clone() end))):find("Cannot clone", 1, true) ~= nil)
        print((pcall(function() a.Parent = workspace end)), (pcall(function() a:Destroy() end)), a.Parent == game)
        print(game:FindService("TestServerOnly"), game:GetService("TestSharedService").Motd)
        print(rawequal(game:GetService("Workspace"), workspace), rawequal(game:GetService("RunService"), game:GetService("RunService")))
        "#,
    );
    harness.run(
        r#"
        local holder = require(game.GameModuleService.Holder)
        print("second script", rawequal(holder.first, game:GetService("TestService")))
        "#,
    );
    harness.expect_printed(&["TestService true true true true", "service", "true true true", "1 2 1 1", "true", "true", "false false true", "nil hi", "true true", "second script true"]);
}

#[test]
fn custom_services_load_in_their_trees_and_save_with_them() {
    use shade_core::instance::{Variant, game};
    let _classes = shared_classes();
    let names = |tree: &shade_core::instance::Instance| -> Vec<String> {
        let mut found: Vec<String> = tree.children().iter().map(|child| child.class_name().to_string()).filter(|name| name.starts_with("Test")).collect();
        found.sort();
        found
    };
    let scene = game::new_scene_game(None);
    let server = game::new_server_game();
    let shared = game::new_shared_tree();
    assert_eq!(names(&scene), ["TestService"]);
    assert_eq!(names(&server), ["TestServerOnly", "TestService"]);
    assert_eq!(names(&shared), ["TestSharedService"]);
    let custom = game::new_custom_tree();
    assert_eq!(names(&custom), ["TestClientHud", "TestPlayers", "TestServerRegistry"]);
    assert_eq!(names(&game::compose_client_game(&scene, &shared, &custom, None)), ["TestClientHud", "TestPlayers", "TestService", "TestSharedService"]);
    assert_eq!(names(&game::compose_server_game(&server, &shared, &custom, None)), ["TestPlayers", "TestServerOnly", "TestServerRegistry", "TestService", "TestSharedService"]);
    let service = game::get_service(&scene, "TestService").unwrap();
    assert!(service.is_service() && service.set_parent(None).is_err() && service.destroy().is_err() && service.clone_instance().is_err());
    service.set_property("Counter", Variant::Number(7.0)).unwrap();
    let bytes = shade_core::project::encode_scene(&scene).unwrap();
    let loaded = shade_core::project::decode_scene(&bytes, None).unwrap();
    assert_eq!(names(&loaded), ["TestService"]);
    assert_eq!(game::get_service(&loaded, "TestService").unwrap().get_property("Counter").unwrap(), Variant::Number(7.0));
    let mut snapshot = shade_core::project::snapshot_scene(&scene).unwrap();
    snapshot.children.retain(|child| child.class != "TestService");
    let older = shade_core::project::decode_scene(&shade_core::project::encode_snapshot(snapshot).unwrap(), None).unwrap();
    assert_eq!(game::get_service(&older, "TestService").unwrap().get_property("Counter").unwrap(), Variant::Number(0.0), "scenes saved before the service existed get one by default");
    let server_bytes = shade_core::project::encode_scene(&server).unwrap();
    assert_eq!(names(&shade_core::project::decode_server(&server_bytes).unwrap()), ["TestServerOnly", "TestService"]);
    let creatable: Vec<&str> = shade_core::instance::creatable_classes().iter().map(|class| class.name).collect();
    assert!(!creatable.contains(&"TestService") && !creatable.contains(&"TestItem") && !creatable.contains(&"TestSubItem") && creatable.contains(&"TestLoot"));
}

#[test]
fn custom_panel_services_save_compose_per_scope_and_stay_in_memory() {
    use shade_core::datatypes::Vector3;
    use shade_core::instance::{Instance, Variant, game};
    let _classes = shared_classes();
    let names = |tree: &Instance| -> Vec<String> {
        let mut found: Vec<String> = tree.children().iter().map(|child| child.class_name().to_string()).filter(|name| name.starts_with("Test")).collect();
        found.sort();
        found
    };
    let add = |class: &str, name: &str, parent: &Instance| -> Instance {
        let instance = Instance::new(class).unwrap();
        instance.set_name(name).unwrap();
        instance.set_parent(Some(parent)).unwrap();
        instance
    };
    let custom = game::new_custom_tree();
    assert_eq!(custom.name(), game::CUSTOM_NAME);
    game::ensure_custom_services(&custom);
    assert_eq!(names(&custom), ["TestClientHud", "TestPlayers", "TestServerRegistry"], "ensure creates one instance per `service custom` class and never duplicates it");
    for tree in [game::new_scene_game(None), game::new_shared_tree(), game::new_server_game()] {
        assert!(names(&tree).iter().all(|name| !["TestClientHud", "TestPlayers", "TestServerRegistry"].contains(&name.as_str())), "custom-panel services live only in the Custom tree");
    }
    let players = game::get_service(&custom, "TestPlayers").unwrap();
    assert!(game::is_custom_panel_service(&players) && players.set_parent(None).is_err());
    players.set_property("MaxPlayers", Variant::Number(12.0)).unwrap();
    let spawns = add("Folder", "Spawns", &players);
    let spawn = add("Part", "SpawnA", &spawns);
    spawn.set_property("Position", Variant::Vector3(Vector3::new(4.0, 5.0, 6.0))).unwrap();
    let roster = add("ModuleScript", "Roster", &players);
    roster.set_property("SourcePath", Variant::String(String::from("scripts/Custom/TestPlayers/Roster.luau"))).unwrap();
    add("ServerScript", "Tick", &players);
    add("Folder", "Teams", &players);
    let loose = Instance::new("Folder").unwrap();
    loose.set_name("Loose").unwrap();
    loose.set_parent(Some(&custom)).unwrap();
    assert_eq!(shade_core::layout::desired_script_path(&roster, "Main").as_deref(), Some("scripts/Custom/TestPlayers/Roster.luau"));

    let root = std::env::temp_dir().join(format!("shade-custom-tree-{}", uuid::Uuid::new_v4()));
    let project = shade_core::project::Project::create(&root, "Custom").unwrap();
    assert!(!project.custom_path().exists(), "projects without custom-panel services get no custom file");
    project.write_custom(&custom).unwrap();
    let text = std::fs::read_to_string(project.custom_path()).unwrap();
    assert!(text.contains("\"TestPlayers\"") && text.contains("\"Spawns\""), "the custom file is editable JSON");
    let loaded = project.load_custom().unwrap();
    assert_eq!(shade_core::project::snapshot_scene(&loaded).unwrap(), shade_core::project::snapshot_scene(&custom).unwrap(), "uuids, child order and values survive a save and load");
    let order: Vec<String> = game::get_service(&loaded, "TestPlayers").unwrap().children().iter().map(Instance::name).collect();
    assert_eq!(order, ["Spawns", "Roster", "Tick", "Teams"]);
    assert!(loaded.find_first_child("Loose", false).is_some(), "children that aren't custom-panel services are kept");
    for server in [false, true] {
        let packed = shade_core::project::compile_custom_tree_file(&std::fs::read(project.custom_path()).unwrap(), server).unwrap().unwrap();
        assert!(shade_core::binary::is_binary(&packed));
        let tree = shade_core::project::parse_tree_file(&packed).unwrap();
        let mut kept: Vec<&str> = tree.children.iter().map(|child| child.class.as_str()).collect();
        kept.sort();
        let expected: &[&str] = if server { &["TestPlayers", "TestServerRegistry"] } else { &["TestClientHud", "TestPlayers"] };
        assert_eq!(kept, expected, "server: {server}");
        let players = tree.children.iter().find(|child| child.class == "TestPlayers").unwrap();
        assert_eq!(players.children.iter().any(|child| child.name == "Tick"), server, "client builds drop server-only scripts");
        let compiled = shade_core::project::decode_custom(&packed).unwrap();
        assert_eq!(game::get_service(&compiled, "TestPlayers").unwrap().find_first_child("Spawns", false).unwrap().children().len(), 1);
    }
    std::fs::remove_file(project.custom_path()).unwrap();

    let shared = game::new_shared_tree();
    let client = game::compose_client_game(&game::new_scene_game(None), &shared, &loaded, None);
    let server = game::compose_server_game(&game::new_server_game(), &shared, &loaded, None);
    let boot = game::compose_boot_game(&shared, &loaded, None);
    assert_eq!(names(&client), ["TestClientHud", "TestPlayers", "TestService", "TestSharedService"]);
    assert_eq!(names(&server), ["TestPlayers", "TestServerOnly", "TestServerRegistry", "TestService", "TestSharedService"]);
    assert!(names(&boot).contains(&String::from("TestPlayers")) && names(&boot).contains(&String::from("TestClientHud")));
    assert!(client.find_first_child("Loose", false).is_none() && server.find_first_child("Loose", false).is_none());
    let client_players = game::get_service(&client, "TestPlayers").unwrap();
    assert!(client_players != game::get_service(&loaded, "TestPlayers").unwrap(), "each game gets its own copy");
    assert!(client_players.find_first_child("Tick", false).is_none() && game::get_service(&server, "TestPlayers").unwrap().find_first_child("Tick", false).is_some());
    let client_spawn = client_players.find_first_child("Spawns", false).unwrap().find_first_child("SpawnA", false).unwrap();
    assert!(game::in_inert_storage(&client_spawn), "custom-panel services hold live instances that don't simulate, play or run behaviours");
    assert!(!game::live_descendants(&client).contains(&client_spawn));
    let again = game::compose_client_game(&game::new_scene_game(None), &shared, &loaded, None);
    assert!(game::get_service(&again, "TestPlayers").unwrap() != client_players, "a new scene gets a fresh copy");

    let harness = Harness::build(client.cast::<DataModel>().unwrap(), NetworkRole::Client);
    std::fs::create_dir_all(harness.root.join("scripts/Custom/TestPlayers")).unwrap();
    harness.write("scripts/Custom/TestPlayers/Roster.luau", "return { ok = true }");
    harness.run(
        r#"
        local players = game:GetService("TestPlayers")
        local spawns = players:FindFirstChild("Spawns")
        local spawn = spawns:FindFirstChild("SpawnA")
        local same = true
        for _ = 1, 500 do
            local service = game:GetService("TestPlayers")
            same = same
                and rawequal(service, players)
                and rawequal(service.Spawns, spawns)
                and rawequal(service:FindFirstChild("Spawns"), spawns)
                and rawequal(service:GetChildren()[1], spawns)
                and rawequal(spawns.SpawnA, spawn)
                and spawn.Position == Vector3.new(4, 5, 6)
        end
        print(same, players.MaxPlayers, #players:GetChildren(), players:Count(), players.Data.Seen)
        print(require(players.Roster).ok, game:FindService("TestServerRegistry"), game:GetService("TestClientHud").Parent == game)
        spawn.Changed:BindAction("watch", function(property)
            print("changed", property, spawn.Name)
        end)
        spawn.Name = "SpawnB"
        local copy = spawns:Clone()
        print(copy.SpawnB.Position == spawn.Position, copy ~= spawns, rawequal(players.Spawns, spawns))
        "#,
    );
    harness.expect_printed(&["true 12 3 3 3", "true nil true", "true true true", "changed Name SpawnB"]);
    let server_harness = Harness::build(server.cast::<DataModel>().unwrap(), NetworkRole::Server);
    server_harness.run(
        r#"
        local players = game:GetService("TestPlayers")
        print(rawequal(players, game:GetService("TestPlayers")), players.MaxPlayers, players.Tick.ClassName, game:GetService("TestServerRegistry").ClassName, game:FindService("TestClientHud"))
        "#,
    );
    server_harness.expect_printed(&["true 12 ServerScript TestServerRegistry nil"]);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn stray_custom_panel_services_move_into_the_custom_tree() {
    use shade_core::instance::{Instance, game};
    let _classes = shared_classes();
    let custom = game::new_custom_tree();
    let shared = game::new_shared_tree();
    let scene = game::new_scene_game(None);
    let stray = game::get_service(&custom, "TestPlayers").unwrap();
    stray.move_service(Some(&shared), None).unwrap();
    let child = Instance::new("Folder").unwrap();
    child.set_parent(Some(&stray)).unwrap();
    let small = game::get_service(&game::new_custom_tree(), "TestPlayers").unwrap();
    small.move_service(Some(&scene), None).unwrap();
    assert!(game::get_service(&custom, "TestPlayers").is_none());
    let bytes = shade_core::project::encode_scene(&shared).unwrap();
    let reloaded = shade_core::project::decode_shared(&bytes).unwrap();
    assert!(game::get_service(&reloaded, "TestPlayers").is_some(), "decoding keeps a stray so Studio can move it into the Custom tree");
    let moves = game::settle_custom_services(&custom, &[shared.clone(), scene.clone()]);
    assert_eq!(moves.len(), 2);
    assert!(moves[0].adopted && moves[0].instance == stray && moves[0].from == shared, "the copy with the most content is adopted");
    assert!(!moves[1].adopted && moves[1].instance == small && small.parent().is_none());
    assert_eq!(game::get_service(&custom, "TestPlayers").unwrap(), stray);
    assert_eq!(child.parent().as_ref(), Some(&stray));
    assert!(game::get_service(&shared, "TestPlayers").is_none() && game::get_service(&scene, "TestPlayers").is_none());
    assert_eq!(game::describe_settled(&moves).len(), 2);
    assert!(stray.move_service(Some(&custom), None).is_ok(), "moving onto its own parent is fine");
    let other = game::get_service(&game::new_custom_tree(), "TestPlayers").unwrap();
    assert!(other.move_service(Some(&custom), None).is_err(), "a root never gets a second copy of a service");
    assert!(child.move_service(Some(&custom), None).is_err(), "only services move with move_service");
}

#[test]
fn internal_classes_are_created_only_by_class_code() {
    let _classes = shared_classes();
    assert_eq!(shade_core::instance::Instance::new("TestItem").unwrap_err().to_string(), "TestItem can only be created by class code");
    let harness = Harness::new();
    harness.run(
        r#"
        print(tostring(select(2, pcall(Instance.new, "TestItem"))):find("TestItem can only be created by class code", 1, true) ~= nil)
        print(tostring(select(2, pcall(Instance.new, "TestSubItem"))):find("TestSubItem can only be created by class code", 1, true) ~= nil)
        local service = game:GetService("TestService")
        local item = service:MakeItem("Sword")
        print(item.ClassName, item.Name, item.Power, service.Made)
        print(tostring(select(2, pcall(function() return item:Clone() end))):find("only a class's unit can Clone it", 1, true) ~= nil)
        local folder = Instance.new("Folder")
        item.Parent = folder
        print((pcall(function() return folder:Clone() end)))
        local copy = service:CloneItem(item)
        print(copy.Name, copy ~= item, copy.Power)
        item.Parent = workspace
        print("ready")
        "#,
    );
    harness.expect_printed(&["true", "true", "TestItem Sword 1 1", "true", "false", "Sword true 1", "ready"]);
    let bytes = shade_core::project::encode_scene(harness.game.instance()).unwrap();
    let loaded = shade_core::project::decode_scene(&bytes, None).unwrap();
    let sword = loaded.find_first_child_of_class("Workspace").unwrap().find_first_child("Sword", false).unwrap();
    assert_eq!(sword.class_name(), "TestItem");
}

#[test]
fn custom_service_scope_changes_warn_on_reload() {
    let _classes = exclusive_classes();
    let root = std::env::temp_dir().join(format!("shade-service-reload-{}", uuid::Uuid::new_v4()));
    write_classes(&root, &[("classes/ReloadService.class", "class ReloadService\nservice client\nproperty Level: number = 2\n")]);
    assert!(shade_core::custom::load_project(&root).is_empty());
    let scene = shade_core::instance::game::new_scene_game(None);
    let service = shade_core::instance::game::get_service(&scene, "ReloadService").unwrap();
    write_classes(&root, &[("classes/ReloadService.class", "class ReloadService\nservice server\nproperty Level: number = 2\n")]);
    let diagnostics = shade_core::custom::load_project(&root);
    assert_eq!(diagnostics.len(), 1, "{diagnostics:?}");
    assert!(diagnostics[0].text().starts_with("classes/ReloadService.class:2: ReloadService moved from the client to the server service scope"), "{}", diagnostics[0].text());
    write_classes(&root, &[("classes/ReloadService.class", "class ReloadService\nproperty Level: number = 2\n")]);
    let diagnostics = shade_core::custom::load_project(&root);
    assert!(diagnostics[0].text().contains("ReloadService is no longer a service"), "{diagnostics:?}");
    assert!(!service.is_service());
    assert!(shade_core::instance::Instance::new("ReloadService").is_ok());
    shade_core::custom::clear();
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn shade_script_service_example_runs_as_documented() {
    let _classes = exclusive_classes();
    let document = include_str!("../../../docs/pages/shade-script.md");
    let start = document.find("## Example: a service that hands out internal items").unwrap();
    let section = &document[start..document.find("## Full example").unwrap()];
    let root = std::env::temp_dir().join(format!("shade-guide-service-{}", uuid::Uuid::new_v4()));
    let files: Vec<(&str, String)> = ["classes/Sword.class", "classes/Sword/unit.luau", "classes/Armory.class", "classes/Armory/unit.luau"]
        .into_iter()
        .map(|path| (path, documented_block(section, &format!("`{path}`:"))))
        .collect();
    write_classes(&root, &files.iter().map(|(path, contents)| (*path, contents.as_str())).collect::<Vec<_>>());
    let diagnostics = shade_core::custom::load_project(&root);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    let harness = Harness::new();
    harness.run(&documented_block(section, "A script using it:"));
    harness.pump_until(|harness| harness.printed().len() >= 4);
    let printed = harness.printed();
    assert_eq!(&printed[..2], ["true", "ada's sword ada 10 2"]);
    assert!(printed[2].starts_with("false ") && printed[2].contains("Sword can only be created by class code"), "{}", printed[2]);
    assert!(printed[3].starts_with("false ") && printed[3].contains("Armory is a service; get it with game:GetService(\"Armory\") instead of creating one"), "{}", printed[3]);
    shade_core::custom::clear();
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn shade_script_ranges_clamp_every_write() {
    let _classes = shared_classes();
    let harness = Harness::new();
    harness.run(
        r#"
        local golem = Instance.new("TestGolem")
        golem.Speed = 50
        print(golem.Speed, golem.Data.SawSpeed)
        golem.Speed = -3
        print(golem.Speed, golem.Data.SawSpeed)
        golem.Speed = 7.5
        print(golem.Speed)
        print(golem:TakeDamage(500), golem.Health)
        golem:Heal(1000)
        print(golem.Health)
        local coin = Instance.new("TestCoin")
        coin.Value = 0
        print(coin.Value)
        "#,
    );
    harness.expect_printed(&["10 10", "0 0", "7.5", "0 0", "100", "1"]);
    let golem = shade_core::instance::Instance::new("TestGolem").unwrap();
    golem.set_property("Speed", shade_core::instance::Variant::Number(99.0)).unwrap();
    assert_eq!(golem.get_property("Speed").unwrap(), shade_core::instance::Variant::Number(10.0));
    assert_eq!(shade_core::custom::property_range(&golem, "Speed"), Some((0.0, 10.0)));
}

#[test]
fn shade_script_traits_add_members_defaults_and_overrides() {
    let _classes = shared_classes();
    let harness = Harness::new();
    harness.run(
        r#"
        local golem = Instance.new("TestGolem")
        print(golem:IsA("TestDamageable"), golem:IsA("TestLiving"), golem:Implements("TestDamageable"), golem:Implements("TestGolem"), Instance.new("Folder"):Implements("TestDamageable"))
        print(golem.Health, golem.Alive, table.concat(golem.Data.TraitLog, ","))
        golem.Damaged:BindAction("t", function(amount) print("damaged", amount) end)
        print(golem:TakeDamage(30))
        golem:Heal(5)
        print(golem.Health)
        golem:Kill()
        print(golem.Alive)
        local ok, message = pcall(function() golem.Health = 5 end)
        print(ok, tostring(message):find("Health is a read-only property of TestGolem", 1, true) ~= nil)
        local folder = Instance.new("Folder")
        golem.Parent = folder
        print(folder:FindFirstChildWhichIsA("TestDamageable") == golem, golem:Describe())
        local coin = Instance.new("TestCoin")
        coin.Owner = golem
        ok, message = pcall(function() coin.Owner = Instance.new("Folder") end)
        print(coin.Owner == golem, ok, tostring(message):find("TestDamageable expected, got Folder", 1, true) ~= nil)
        task.wait()
        "#,
    );
    harness.expect_printed(&[
        "true true true false false",
        "100 true damageable,golem",
        "70",
        "80",
        "false",
        "false true",
        "true golem 80",
        "true false true",
        "damaged 30",
    ]);
    let types = shade_core::typedefs::generate();
    for expected in [
        "export type TestDamageable = BaseInstance & {",
        "\tHealth: number,",
        "\tTakeDamage: (self: any, amount: number) -> number,",
        "\tDamaged: GameBindableInput<number>,",
        "\tAlive: boolean,",
        "export type TestDamageableTrait = {",
        "declare trait: ShadeTrait",
        "\"TestDamageable\"",
        "\tread Health: number",
        "\tfunction TakeDamage(self, amount: number): number",
        "\tOwner: TestDamageable?",
        "function Implements(self, traitName: string): boolean",
    ] {
        assert!(types.contains(expected), "missing {expected:?}");
    }
}

#[test]
fn shade_script_hierarchy_rules_guard_moves_and_warn_on_load() {
    let _classes = shared_classes();
    let harness = Harness::new();
    harness.run(
        r#"
        local function reason(action)
            local ok, message = pcall(action)
            if ok then
                return "ok"
            end
            local text = tostring(message)
            for _, known in { "can only be parented to [%w, ]+", "only accepts [%w, ]+ children", "only accepts [%w, ]+ descendants, not %w+" } do
                local found = text:match("Test%w+ " .. known)
                if found then
                    return found
                end
            end
            return text
        end
        local vault = Instance.new("TestVault")
        local coin = Instance.new("TestCoin")
        print(reason(function() coin.Parent = vault end))
        print(reason(function() coin.Parent = workspace end))
        print(reason(function() Instance.new("Part").Parent = vault end))
        local folder = Instance.new("Folder")
        folder.Parent = vault
        print(reason(function() Instance.new("Part").Parent = folder end))
        local box = Instance.new("Folder")
        local stray = Instance.new("Part")
        stray.Parent = box
        print(reason(function() box.Parent = vault end), box.Parent == nil)
        local golem = Instance.new("TestGolem")
        print(reason(function() golem.Parent = folder end))
        local purse = Instance.new("TestPurse")
        print(reason(function() Instance.new("Folder").Parent = purse end))
        print(reason(function() coin.Parent = purse end))
        print(reason(function() Instance.new("TestCoin", workspace) end))
        "#,
    );
    harness.expect_printed(&[
        "ok",
        "TestCoin can only be parented to TestVault or Folder",
        "TestVault only accepts TestCoin and Folder children",
        "TestVault only accepts TestCoin, Folder and TestGolem descendants, not Part",
        "TestVault only accepts TestCoin, Folder and TestGolem descendants, not Part true",
        "ok",
        "TestPurse only accepts TestCoin children",
        "ok",
        "TestCoin can only be parented to TestVault or Folder",
    ]);
    let game = DataModel::new(None);
    let folder = shade_core::instance::Instance::new("Folder").unwrap();
    folder.set_parent(Some(game.workspace().unwrap().instance())).unwrap();
    let coin = shade_core::instance::Instance::new("TestCoin").unwrap();
    coin.set_name("StrayCoin").unwrap();
    coin.set_parent(Some(&folder)).unwrap();
    let mut snapshot = shade_core::project::snapshot_scene(game.instance()).unwrap();
    let workspace = snapshot.children.iter_mut().find(|child| child.class == "Workspace").unwrap();
    let folder_index = workspace.children.iter().position(|child| child.class == "Folder").unwrap();
    let moved = workspace.children[folder_index].children.remove(0);
    workspace.children.push(moved);
    let loaded = shade_core::project::decode_scene(&shade_core::project::encode_snapshot(snapshot).unwrap(), None).unwrap();
    let stray = loaded.find_first_child_of_class("Workspace").unwrap().find_first_child("StrayCoin", false).expect("rule breakers still load");
    assert_eq!(stray.class_name(), "TestCoin");
    let warnings: Vec<String> = shade_core::custom::take_pending().into_iter().map(|diagnostic| diagnostic.text()).filter(|text| text.contains("StrayCoin")).collect();
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(warnings[0].starts_with("classes/Rules/TestCoin.class:1: Workspace.StrayCoin breaks a hierarchy rule and was loaded anyway: TestCoin can only be parented to TestVault or Folder"), "{}", warnings[0]);
}

#[test]
fn script_timeout_still_stops_runaway_loops() {
    let harness = Harness::new();
    harness.runtime.scheduler().set_execution_budget(Duration::from_millis(200));
    harness.run(
        r#"
        local total = 0
        for index = 1, 200000 do
            total += index
        end
        print("short loop", total > 0)
        task.spawn(function()
            while true do
            end
        end)
        "#,
    );
    harness.pump_until(|harness| harness.lines(OutputLevel::Error).iter().any(|line| line.contains("Script timeout")));
    assert_eq!(harness.printed(), vec![String::from("short loop true")]);
}

fn run_alloc_script(source: &str) {
    let harness = Harness::new();
    harness.run(source);
    harness.expect_printed(&["done"]);
}

#[test]
fn alloc_scalar_kinds_store_read_and_default() {
    run_alloc_script(
        r#"
        local K = Enum.Allocation
        local function same(a, b)
            return a == b or tostring(a) == tostring(b)
        end
        local cases = {
            { K.Number, 0, 0.1 }, { K.F64, 0, -1e300 }, { K.F32, 0, 0.5 },
            { K.I8, 0, -128 }, { K.I16, 0, 32767 }, { K.I32, 0, -2147483648 },
            { K.U8, 0, 255 }, { K.U16, 0, 65535 }, { K.U32, 0, 4294967295 },
            { K.Boolean, false, true },
            { K.Vector2, Vector2.new(0, 0), Vector2.new(1.5, -2) },
            { K.Vector3, Vector3.new(0, 0, 0), Vector3.new(1, 2, 3) },
            { K.Color3, Color3.new(0, 0, 0), Color3.new(0.25, 0.5, 1) },
            { K.CFrame, CFrame.new(), CFrame.new(1, 2, 3) * CFrame.Angles(0, math.rad(90), 0) },
            { K.UDim, UDim.new(0, 0), UDim.new(0.5, 10) },
            { K.UDim2, UDim2.new(0, 0, 0, 0), UDim2.new(1, -4, 0.5, 8) },
            { K.Rect, Rect.new(0, 0, 0, 0), Rect.new(1, 2, 3, 4) },
            { K.Ray, Ray.new(Vector3.new(), Vector3.new()), Ray.new(Vector3.new(1, 2, 3), Vector3.new(0, -1, 0)) },
        }
        for _, case in cases do
            local kind, default, value = case[1], case[2], case[3]
            local buffer = Alloc(kind, 3)
            assert(#buffer == 3, kind.Name .. " length")
            assert(Alloc.KindOf(buffer) == kind and buffer:KindOf() == kind, kind.Name .. " kind")
            for index = 1, 3 do
                assert(same(buffer[index], default), kind.Name .. " default " .. tostring(buffer[index]))
            end
            buffer[2] = value
            assert(same(buffer[2], value), kind.Name .. " stored " .. tostring(buffer[2]) .. " vs " .. tostring(value))
            assert(same(buffer[1], default) and same(buffer[3], default), kind.Name .. " neighbours")
            assert(typeof(buffer) == "Alloc", typeof(buffer))
        end
        local floats = Alloc(K.F32, 1)
        floats[1] = 0.1
        assert(floats[1] ~= 0.1 and math.abs(floats[1] - 0.1) < 1e-7, "f32 rounds")
        print("done")
        "#,
    );
}

const ALLOC_PRELUDE: &str = r#"
local K = Enum.Allocation
local function fails(f, needle)
    local ok, problem = pcall(f)
    assert(not ok, "expected an error containing: " .. needle)
    problem = tostring(problem)
    assert(string.find(problem, needle, 1, true), "expected '" .. needle .. "' in: " .. problem)
end
"#;

fn run_alloc_test(body: &str) {
    run_alloc_script(&format!("{ALLOC_PRELUDE}\n{body}\nprint(\"done\")"));
}

#[test]
fn alloc_rejects_bad_indexes_values_and_schemas() {
    run_alloc_test(
        r#"
        local bytes = Alloc(K.U8, 4)
        fails(function() return bytes[5] end, "index 5 is out of range for an Alloc array of 4 elements")
        fails(function() return bytes[0] end, "index 0 is out of range")
        fails(function() bytes[1.5] = 1 end, "indexed by whole numbers from 1, got 1.5")
        fails(function() bytes[1] = 256 end, "256 is out of range for Enum.Allocation.U8 (0 to 255)")
        fails(function() bytes[1] = -1 end, "-1 is out of range for Enum.Allocation.U8")
        fails(function() bytes[1] = 1.5 end, "Enum.Allocation.U8 expects a whole number, got 1.5")
        fails(function() bytes[1] = 0 / 0 end, "expects a whole number")
        fails(function() bytes[1] = "1" end, "Enum.Allocation.U8 expects a number, got string")
        fails(function() bytes[1] = true end, "expects a number, got boolean")
        fails(function() bytes[1] = nil end, "expects a number, got nil")
        fails(function() bytes[1] = Vector3.new() end, "Enum.Allocation.U8 expects a number, got Vector3")
        fails(function() return bytes.Name end, "Name is not a column of this Alloc array of U8")
        fails(function() return bytes[true] end, "can't be indexed with a boolean")
        fails(function() bytes:Explode() end, "Explode is not a valid method of Alloc")
        local flags = Alloc(K.Boolean, 1)
        fails(function() flags[1] = 1 end, "Enum.Allocation.Boolean expects a boolean, got number")
        local points = Alloc(K.Vector3, 1)
        fails(function() points[1] = Color3.new() end, "Enum.Allocation.Vector3 expects a Vector3, got Color3")
        fails(function() points[1] = 5 end, "Enum.Allocation.Vector3 expects a Vector3, got number")
        fails(function() points[1] = Instance.new("Folder") end, "expects a Vector3")
        local floats = Alloc(K.F32, 1)
        fails(function() floats[1] = 1e39 end, "is out of range for Enum.Allocation.F32")
        floats[1] = math.huge
        assert(floats[1] == math.huge)
        floats[1] = 0 / 0
        assert(floats[1] ~= floats[1])
        local wide = Alloc(K.I32, 1)
        fails(function() wide[1] = 2 ^ 31 end, "out of range for Enum.Allocation.I32 (-2147483648 to 2147483647)")
        fails(function() Alloc("Vector3", 4) end, "\"Vector3\" is not an allocation kind; use Enum.Allocation.Vector3")
        fails(function() Alloc("number", 4) end, "use Enum.Allocation.Number")
        fails(function() Alloc("float", 4) end, "use Enum.Allocation.F32")
        fails(function() Alloc("Banana", 4) end, "use an Enum.Allocation item")
        fails(function() Alloc(Enum.CameraType.Freecam, 4) end, "Enum.CameraType.Freecam is not an Enum.Allocation item")
        fails(function() Alloc(K.U8) end, "Alloc(Enum.Allocation.U8, count) needs a count")
        fails(function() Alloc(K.U8, -1) end, "whole number from 0, got -1")
        fails(function() Alloc(K.U8, 1.5) end, "whole number from 0, got 1.5")
        fails(function() Alloc(K.Number, 2 ^ 31) end, "can't be larger than 4 GiB")
        fails(function() Alloc() end, "expected an Enum.Allocation item or a schema table, got nil")
        fails(function() Alloc({}) end, "is an empty schema table")
        fails(function() Alloc({ A = K.U8, K.U8 }) end, "mixes named fields with array entries")
        fails(function() Alloc({ A = { K.U8, 0 } }) end, "Alloc.A: a fixed array needs a whole count from 1")
        fails(function() Alloc({ A = { K.U8, 2.5 } }) end, "whole count from 1")
        fails(function() Alloc({ A = { B = "Vector3" } }) end, "use Enum.Allocation.Vector3")
        fails(function() Alloc({ A = { K.U8 } }) end, "Alloc.A: a fixed array is written { kind, count }")
        fails(function() Alloc({ A = 5 }) end, "Alloc.A: expected an Enum.Allocation item or a schema table, got number")
        fails(function() Alloc({ [true] = K.U8 }) end, "schema keys must be field names")
        fails(function() Alloc({ A = { K.Number, 1048576 }, B = { K.Number, 1048576 }, C = { K.Number, 1048576 } }) end, "larger than 16 MiB")
        local deep = K.U8
        for _ = 1, 20 do
            deep = { Inner = deep }
        end
        fails(function() Alloc(deep) end, "schemas can nest at most 16 levels deep")
        fails(function() Alloc.Resize(5, 1) end, "Alloc.Resize expects an Alloc buffer as argument #1, got number")
        fails(function() Alloc.CopyFrom(bytes, {}) end, "Alloc.CopyFrom expects an Alloc buffer as argument #2, got table")
        fails(function() Dealloc({}) end, "Dealloc expects an Alloc buffer as argument #1, got table")
        fails(function() getmetatable(bytes).__index = nil end, "")
        assert(getmetatable(bytes) == "The metatable is locked")
        fails(function() Alloc.Extra = 1 end, "")
        "#,
    );
}

#[test]
fn alloc_dealloc_frees_at_once_and_kills_views() {
    run_alloc_test(
        r#"
        local buffer = Alloc(K.Number, 100)
        local before = Alloc.Stats()
        assert(before.Live >= 1 and before.Bytes >= 800 and before.Kinds[K.Number] >= 1)
        assert(Alloc.IsAlive(buffer) and buffer:IsAlive())
        Dealloc(buffer)
        assert(not Alloc.IsAlive(buffer) and not buffer:IsAlive())
        local after = Alloc.Stats()
        assert(after.Live == before.Live - 1 and after.Bytes == before.Bytes - 800, after.Bytes)
        fails(function() return buffer[1] end, "attempt to use a deallocated Alloc buffer")
        fails(function() buffer[1] = 1 end, "attempt to use a deallocated Alloc buffer")
        fails(function() return #buffer end, "deallocated")
        fails(function() for _ in buffer do end end, "deallocated")
        fails(function() buffer:Resize(10) end, "deallocated")
        fails(function() buffer:Fill(1) end, "deallocated")
        fails(function() buffer:ToTable() end, "deallocated")
        fails(function() Alloc.SizeOf(buffer) end, "deallocated")
        fails(function() Dealloc(buffer) end, "deallocated")
        assert(tostring(buffer) == "Alloc (deallocated)", tostring(buffer))
        assert(Alloc.IsAlive(5) == false and Alloc.IsAlive(nil) == false)
        local player = Alloc({ Stats = { Strength = K.U16 }, Slots = { K.U16, 4 } })
        local stats, slots = player.Stats, player.Slots
        stats.Strength = 3
        fails(function() Dealloc(stats) end, "Dealloc expects the buffer returned by Alloc, not a view into it")
        Dealloc(player)
        fails(function() return stats.Strength end, "attempt to use a deallocated Alloc buffer")
        fails(function() slots[1] = 1 end, "attempt to use a deallocated Alloc buffer")
        fails(function() return player.Stats end, "deallocated")
        assert(not Alloc.IsAlive(stats) and not Alloc.IsAlive(slots))
        local ran = pcall(function()
            local doomed = Alloc(K.U8, 1)
            Dealloc(doomed)
            doomed[1] = 1
            print("unreachable")
        end)
        assert(not ran)
        "#,
    );
}

#[test]
fn alloc_records_nest_tables_arrays_and_arrays_of_records() {
    run_alloc_test(
        r#"
        local player = Alloc({
            Health = K.Number,
            Alive = K.Boolean,
            Tint = K.Color3,
            Stats = { Strength = K.U16, Agility = K.U16 },
            Slots = { K.U16, 32 },
            Bones = { { Position = K.Vector3, Weight = K.F32 }, 64 },
            Grid = { { K.I8, 3 }, 3 },
        })
        assert(player.Health == 0 and player.Alive == false and player.Tint == Color3.new(0, 0, 0))
        player.Health = 75
        player.Alive = true
        player.Tint = Color3.new(1, 0, 0)
        player.Stats.Strength = 10
        player.Slots[3] = 7
        player.Bones[5].Weight = 0.5
        player.Bones[5].Position = Vector3.new(1, 2, 3)
        player.Grid[2][3] = -4
        assert(player.Health == 75 and player.Alive and player.Tint == Color3.new(1, 0, 0))
        assert(player.Stats.Strength == 10 and player.Stats.Agility == 0)
        assert(player.Slots[3] == 7 and #player.Slots == 32 and player.Slots[1] == 0)
        assert(player.Bones[5].Weight == 0.5 and player.Bones[5].Position == Vector3.new(1, 2, 3))
        assert(#player.Bones == 64 and #player.Grid == 3 and player.Grid[2][3] == -4 and player.Grid[3][2] == 0)
        assert(rawequal(player.Stats, player.Stats) and rawequal(player.Bones[5], player.Bones[5]))
        assert(player.Stats ~= player.Bones[5])
        local weights = player.Bones.Weight
        weights[6] = 0.25
        assert(player.Bones[6].Weight == 0.25 and #weights == 64)
        assert(player.Bones.Position.Y[5] == 2 and player.Bones.Position[5] == Vector3.new(1, 2, 3))
        player.Stats = { Strength = 1, Agility = 2 }
        assert(player.Stats.Strength == 1 and player.Stats.Agility == 2)
        player.Stats = { Agility = 9 }
        assert(player.Stats.Strength == 0 and player.Stats.Agility == 9)
        player.Slots = { 1, 2, 3 }
        assert(player.Slots[1] == 1 and player.Slots[3] == 3 and player.Slots[4] == 0)
        player.Bones[2] = { Position = Vector3.new(4, 5, 6), Weight = 1 }
        assert(player.Bones[2].Position == Vector3.new(4, 5, 6) and player.Bones[2].Weight == 1)
        player.Grid = { { 1, 2, 3 }, nil, { 7 } }
        assert(player.Grid[1][3] == 3 and player.Grid[2][3] == 0 and player.Grid[3][1] == 7)
        fails(function() player.Slots = table.create(33, 1) end, "Slots has room for 32 values, got index 33")
        fails(function() player.Stats = { Speed = 1 } end, "Speed is not a field of Stats")
        fails(function() player.Stats = { Strength = -1 } end, "Stats.Strength: -1 is out of range for Enum.Allocation.U16")
        fails(function() player.Stats = 5 end, "assign a table to copy values into it, got number")
        fails(function() player.Bones[1] = { Position = 3 } end, "[1].Position: Enum.Allocation.Vector3 expects a Vector3, got number")
        fails(function() return player.Mana end, "Mana is not a field of this Alloc record")
        fails(function() return player.Stats.Luck end, "Luck is not a field of this Alloc record")
        fails(function() return player.Slots[33] end, "index 33 is out of range for an Alloc array of 32 elements")
        fails(function() return player.Bones[65] end, "index 65 is out of range for an Alloc array of 64 elements")
        fails(function() return player.Bones[1].Speed end, "Speed is not a field of this Alloc record")
        fails(function() return player.Grid[1][4] end, "index 4 is out of range for an Alloc array of 3 elements")
        fails(function() return player[1] end, "Alloc records are indexed by field name, not by number")
        fails(function() player.Stats.Strength = 70000 end, "70000 is out of range for Enum.Allocation.U16")
        local names = {}
        for name, value in player.Stats do
            table.insert(names, name .. "=" .. value)
        end
        assert(table.concat(names, ",") == "Agility=9,Strength=0", table.concat(names, ","))
        local fields = {}
        for name in player do
            table.insert(fields, name)
        end
        assert(table.concat(fields, ",") == "Alive,Bones,Grid,Health,Slots,Stats,Tint", table.concat(fields, ","))
        local total = 0
        for index, slot in player.Slots do
            total += slot * index
        end
        assert(total == 1 + 4 + 9)
        local copy = player:ToTable()
        assert(copy.Stats.Agility == 9 and copy.Slots[2] == 2 and #copy.Slots == 32 and copy.Bones[2].Weight == 1 and copy.Grid[1][2] == 2)
        assert(copy.Bones[2].Position == Vector3.new(4, 5, 6) and copy.Alive == true and copy.Health == 75)
        copy.Stats.Agility = 100
        assert(player.Stats.Agility == 9)
        local other = Alloc({ Strength = K.U16, Agility = K.U16 })
        other.Strength = 42
        player.Stats = other
        assert(player.Stats.Strength == 42 and player.Stats.Agility == 0)
        fails(function() player.Stats = Alloc({ Strength = K.U8, Agility = K.U16 }) end, "same fields")
        assert(tostring(player.Stats) == "Alloc<record {Agility, Strength}>", tostring(player.Stats))
        assert(Alloc.SizeOf(player.Stats) == 4 and Alloc.SizeOf(player.Slots) == 64)
        local deep = K.U8
        for _ = 1, 16 do
            deep = { Inner = deep }
        end
        local nested = Alloc(deep)
        local cursor = nested
        for _ = 1, 15 do
            cursor = cursor.Inner
        end
        cursor.Inner = 9
        assert(nested:ToTable().Inner.Inner.Inner.Inner.Inner.Inner.Inner.Inner.Inner.Inner.Inner.Inner.Inner.Inner.Inner.Inner == 9)
        local wide = {}
        for index = 1, 40 do
            wide["Field" .. index] = K.U16
        end
        local many = Alloc(wide)
        for index = 1, 40 do
            many["Field" .. index] = index
        end
        for index = 1, 40 do
            assert(many["Field" .. index] == index)
        end
        fails(function() return many.Field41 end, "Field41 is not a field")
        local pose = Alloc({ Pose = K.CFrame, Offsets = { K.CFrame, 2 } })
        assert(pose.Pose == CFrame.new() and pose.Offsets[2] == CFrame.new())
        pose:Clear()
        assert(pose.Pose == CFrame.new())
        "#,
    );
}

#[test]
fn alloc_arrays_resize_copy_fill_clone_and_convert() {
    run_alloc_test(
        r#"
        local particles = Alloc({ Position = K.Vector3, Life = K.F32 }, 3)
        assert(#particles == 3)
        particles[1].Life = 1
        particles.Position.X[2] = 5
        assert(particles[2].Position == Vector3.new(5, 0, 0))
        particles:Resize(5)
        assert(#particles == 5 and particles[1].Life == 1 and particles[5].Life == 0 and particles[2].Position.X == 5)
        local last = particles[5]
        local lives = particles.Life
        particles:Resize(2)
        assert(#particles == 2 and #lives == 2)
        fails(function() return last.Life end, "points past the end of its buffer (it was shrunk by Resize)")
        fails(function() return particles[3] end, "index 3 is out of range for an Alloc array of 2 elements")
        fails(function() particles.Position:Resize(3) end, "only arrays created by Alloc(kind, count) or Alloc(schema, count) can be resized")
        fails(function() Alloc({ A = K.U8 }):Resize(2) end, "can be resized")
        fails(function() Alloc({ A = { K.U8, 2 } }).A:Resize(4) end, "can be resized")
        fails(function() particles:Resize(-2) end, "whole number from 0")
        particles:Resize(0)
        assert(#particles == 0)
        particles:Resize(1)
        assert(particles[1].Life == 0)
        local poses = Alloc({ Pose = K.CFrame }, 1)
        poses:Resize(3)
        assert(poses[3].Pose == CFrame.new())
        local frames = Alloc(K.CFrame, 0)
        frames:Resize(2)
        assert(frames[2] == CFrame.new())
        local numbers = Alloc(K.I32, 4)
        numbers:Fill(7)
        assert(numbers[1] == 7 and numbers[4] == 7)
        fails(function() numbers:Fill(1.5) end, "Alloc.Fill: Enum.Allocation.I32 expects a whole number, got 1.5")
        numbers:Clear()
        assert(numbers[1] == 0 and numbers[4] == 0)
        local crowd = Alloc({ Position = K.Vector3, Life = K.F32 }, 3)
        crowd:Fill({ Life = 2, Position = Vector3.new(1, 1, 1) })
        assert(crowd[3].Life == 2 and crowd[3].Position == Vector3.one)
        crowd.Life:Fill(4)
        assert(crowd[2].Life == 4 and crowd[2].Position == Vector3.one)
        crowd.Position.Y:Fill(9)
        assert(crowd[1].Position == Vector3.new(1, 9, 1))
        fails(function() Alloc({ A = K.U8 }):Fill(1) end, "Alloc.Fill works on arrays")
        local list = Alloc.FromTable(K.U16, { 1, 2, 3, 4 })
        assert(#list == 4 and list[4] == 4)
        fails(function() Alloc.FromTable(K.U16, { 1, "two" }) end, "Alloc.FromTable[2]: Enum.Allocation.U16 expects a number, got string")
        fails(function() Alloc.FromTable(K.U16, { 1, 2, x = 3 }) end, "x is not an index")
        local copy = list:Clone()
        copy[1] = 100
        assert(list[1] == 1 and copy[1] == 100 and #copy == 4)
        copy:Resize(8)
        assert(#copy == 8 and #list == 4)
        local target = Alloc(K.U16, 6)
        target:CopyFrom(list)
        assert(target[4] == 4 and target[5] == 0)
        target:CopyFrom(list, 2, 5)
        assert(target[5] == 2 and target[6] == 3)
        Alloc.CopyFrom(target, list, 4, 1, 1)
        assert(target[1] == 4 and target[2] == 2)
        fails(function() target:CopyFrom(list, 1, 1, 5) end, "can't copy 5 elements")
        fails(function() target:CopyFrom(Alloc(K.U8, 2)) end, "Alloc.CopyFrom needs arrays of the same kind")
        fails(function() target:CopyFrom(Alloc({ A = K.U16 })) end, "copies an array into an array or a record into a record")
        list:CopyFrom(list, 1, 2, 3)
        assert(list[1] == 1 and list[2] == 1 and list[3] == 2 and list[4] == 3)
        local plain = Alloc(K.Number, 3)
        plain:CopyFrom(Alloc.FromTable(K.F64, { 1.5, 2.5, 3.5 }))
        assert(plain[3] == 3.5)
        local values = list:ToTable()
        assert(#values == 4 and values[4] == 3 and type(values) == "table")
        local records = Alloc.FromTable({ Name = { K.U8, 4 }, Score = K.U32 }, { { Score = 5 }, { Score = 6, Name = { 65, 66 } } })
        assert(#records == 2 and records[2].Score == 6 and records[2].Name[2] == 66 and records[1].Name[1] == 0)
        local scores = records.Score
        assert(scores[1] == 5 and scores[2] == 6)
        local cloned = records[2]:Clone()
        cloned.Score = 1
        assert(records[2].Score == 6 and cloned.Name[1] == 65)
        local column = records.Score:Clone()
        assert(#column == 2 and column[2] == 6 and Alloc.KindOf(column) == K.U32)
        records:Assign({ { Score = 9 } })
        assert(records[1].Score == 9 and records[2].Score == 0)
        fails(function() records:Assign({ { Score = -1 } }) end, "Alloc.Assign[1].Score: -1 is out of range for Enum.Allocation.U32")
        assert(Alloc.SizeOf(Alloc(K.Vector3, 10)) == 120)
        assert(Alloc.SizeOf(records) == 2 * 8 and Alloc.SizeOf(records[1]) == 8 and Alloc.KindOf(records) == nil)
        local points = Alloc(K.Vector3, 3)
        points.X[1] = 1
        points.Y[1] = 2
        points.Z[1] = 3
        assert(points[1] == Vector3.new(1, 2, 3) and points.X[2] == 0)
        local colors = Alloc(K.Color3, 1)
        colors.G[1] = 0.5
        assert(colors[1] == Color3.new(0, 0.5, 0))
        local cframes = Alloc(K.CFrame, 1)
        cframes.Position[1] = Vector3.new(4, 5, 6)
        assert(cframes[1].Position == Vector3.new(4, 5, 6) and cframes.R00[1] == 1 and cframes.R01[1] == 0)
        local frames2 = Alloc(K.UDim2, 1)
        frames2.X.Offset[1] = 12
        assert(frames2[1] == UDim2.new(0, 12, 0, 0))
        local rays = Alloc(K.Ray, 1)
        rays.Direction.Y[1] = -1
        assert(rays[1].Direction == Vector3.new(0, -1, 0))
        fails(function() return points.W end, "W is not a column of this Alloc array of Vector3")
        local seen = 0
        for index, value in Alloc.FromTable(K.Number, { 10, 20, 30 }) do
            seen += index * value
        end
        assert(seen == 10 + 40 + 90)
        local count = 0
        for index, element in records do
            count += element.Score + index
        end
        assert(count == 9 + 1 + 2)
        assert(tostring(Alloc(K.Vector3, 2)) == "Alloc<Vector3>[2]")
        assert(tostring(records) == "Alloc<record {Name, Score}>[2]", tostring(records))
        local stats = Alloc.Stats()
        assert(stats.Records >= 1 and stats.Kinds[K.U16] >= 2 and stats.ProcessLive >= stats.Live and stats.ProcessBytes >= stats.Bytes)
        "#,
    );
}

#[test]
fn alloc_garbage_collects_unreachable_buffers_but_not_held_views() {
    run_alloc_test(
        r#"
        heap:Collect()
        local start = Alloc.Stats()
        local function churn()
            for _ = 1, 50 do
                local scratch = Alloc(K.Number, 1000)
                scratch[1] = 1
            end
        end
        churn()
        assert(Alloc.Stats().Live > start.Live)
        heap:Collect()
        local after = Alloc.Stats()
        assert(after.Live == start.Live and after.Bytes == start.Bytes, after.Live .. " vs " .. start.Live)
        local function keepView()
            local player = Alloc({ Stats = { Strength = K.U16 }, Pad = { K.U8, 100 } })
            player.Stats.Strength = 5
            return player.Stats
        end
        local view = keepView()
        heap:Collect()
        assert(view.Strength == 5)
        assert(Alloc.Stats().Live == start.Live + 1)
        view = nil
        heap:Collect()
        assert(Alloc.Stats().Live == start.Live)
        local info = heap:Info()
        assert(type(info.AllocMemory) == "number" and type(info.AllocBuffers) == "number")
        local big = Alloc(K.U8, 1024 * 1024)
        assert(heap:Info().AllocMemory >= 1024 and heap:Info().AllocBuffers >= 1)
        Dealloc(big)
        local function flood()
            for _ = 1, 40 do
                local chunk = Alloc(K.U8, 4 * 1024 * 1024)
                chunk[1] = 1
            end
        end
        flood()
        assert(Alloc.Stats().Bytes < 64 * 1024 * 1024, "large dropped buffers should be reclaimed while allocating: " .. Alloc.Stats().Bytes)
        "#,
    );
}

#[test]
fn alloc_top_level_array_schemas_and_empty_arrays() {
    run_alloc_test(
        r#"
        local bytes = Alloc({ K.U8, 10 })
        assert(#bytes == 10 and Alloc.KindOf(bytes) == K.U8)
        bytes:Resize(12)
        assert(#bytes == 12)
        local grid = Alloc({ K.I16, 4 }, 3)
        assert(#grid == 3 and #grid[1] == 4)
        grid[2][3] = -5
        grid[3] = { 1, 2, 3, 4 }
        assert(grid[2][3] == -5 and grid[3][4] == 4 and grid:ToTable()[3][2] == 2)
        fails(function() return grid.X end, "is not a column of this Alloc array of array of 4 Enum.Allocation.I16")
        local empty = Alloc(K.Number, 0)
        assert(#empty == 0)
        for _ in empty do
            error("an empty array has no elements")
        end
        assert(#empty:ToTable() == 0 and Alloc.SizeOf(empty) == 0)
        fails(function() return empty[1] end, "index 1 is out of range for an Alloc array of 0 elements")
        local copied = Alloc.FromTable(K.Boolean, {})
        assert(#copied == 0)
        "#,
    );
}

#[test]
fn alloc_buffers_print_and_stay_in_their_runtime() {
    let harness = Harness::new();
    harness.run(
        r#"
        local K = Enum.Allocation
        local buffer = Alloc(K.U8, 2)
        print(buffer, typeof(buffer))
        print(Alloc({ Health = K.Number }))
        print(pcall(function() game:GetService("MemoryService"):GetTable("Alloc").Buffer = buffer end) == false)
        print(pcall(function() game:GetService("MessagingService"):PostSerial("Alloc", buffer) end) == false)
        print(pcall(function() game:GetService("MessagingService"):PostSerial("Alloc", buffer:ToTable()) end))
        "#,
    );
    harness.expect_printed(&["Alloc<U8>[2] Alloc", "Alloc<record {Health}>", "true", "true", "true"]);
}

#[test]
#[ignore]
fn alloc_benchmark() {
    for interrupt in [true, false] {
        let harness = Harness::new();
        harness.runtime.scheduler().set_execution_budget(Duration::from_secs(600));
        if !interrupt {
            harness.runtime.lua().remove_interrupt();
        }
        harness.run(include_str!("alloc_bench.luau"));
        harness.pump_until(|harness| harness.printed().iter().any(|line| line == "bench done") || !harness.lines(OutputLevel::Error).is_empty());
        assert!(harness.lines(OutputLevel::Error).is_empty(), "{:#?}", harness.lines(OutputLevel::Error));
        println!("{}", if interrupt { "with the script-timeout interrupt (a normal runtime)" } else { "interrupt removed (access cost alone)" });
        for line in harness.printed() {
            println!("{line}");
        }
    }
}

#[path = "support/http_server.rs"]
mod http_server;

#[test]
fn raycast_filter_type_accepts_enums_and_legacy_strings() {
    let harness = Harness::new();
    harness.run(
        r#"
        local floor = Instance.new("Part")
        floor.Name = "Floor"
        floor.Anchored = true
        floor.Size = Vector3.new(20, 1, 20)
        floor.Position = Vector3.new(0, -0.5, 0)
        floor.Parent = workspace
        local crate = Instance.new("Part")
        crate.Name = "Crate"
        crate.Anchored = true
        crate.Size = Vector3.new(2, 2, 2)
        crate.Position = Vector3.new(0, 3, 0)
        crate.Parent = workspace

        local params = RaycastParams.new()
        print(typeof(params.FilterType), params.FilterType == Enum.RaycastFilterType.Exclude)
        params.FilterDescendantsInstances = { crate }
        local results = {}
        for _, filter in { Enum.RaycastFilterType.Include, "Include", "Whitelist", Enum.RaycastFilterType.Whitelist, Enum.RaycastFilterType.Exclude, "Exclude", "Blacklist" } do
            params.FilterType = filter
            local hit = workspace:Raycast(Vector3.new(0, 10, 0), Vector3.new(0, -50, 0), params)
            table.insert(results, `{params.FilterType.Name}:{hit and hit.Instance.Name or "nil"}`)
        end
        print(table.concat(results, " "))
        print(Enum.RaycastFilterType.Blacklist == Enum.RaycastFilterType.Exclude, Enum.RaycastFilterType:FromName("Whitelist") == Enum.RaycastFilterType.Include, #Enum.RaycastFilterType:GetEnumItems())

        local plain = workspace:Raycast(Vector3.new(0, 10, 0), Vector3.new(0, -50, 0), { FilterDescendantsInstances = { crate }, FilterType = "Include" })
        local enum = workspace:Raycast(Vector3.new(0, 10, 0), Vector3.new(0, -50, 0), { FilterDescendantsInstances = { crate }, FilterType = Enum.RaycastFilterType.Include })
        print(plain.Instance == enum.Instance, plain.Distance == enum.Distance)

        local ok, message = pcall(function() params.FilterType = "Sideways" end)
        print(ok, string.find(tostring(message), "Unknown FilterType", 1, true) ~= nil, params.FilterType.Name)
        ok, message = pcall(function() params.FilterType = Enum.KeyCode.W end)
        print(ok, string.find(tostring(message), "Enum.RaycastFilterType", 1, true) ~= nil)

        local include = RaycastParams.new()
        include.FilterDescendantsInstances = { crate }
        include.FilterType = Enum.RaycastFilterType.Include
        local legacy = RaycastParams.new()
        legacy.FilterDescendantsInstances = { crate }
        legacy.FilterType = "Whitelist"
        local rays = { { Origin = Vector3.new(0, 10, 0), Direction = Vector3.new(0, -50, 0) }, { Origin = Vector3.new(5, 10, 5), Direction = Vector3.new(0, -50, 0) } }
        local a = workspace:BulkRaycastAsync(rays, include)
        local b = workspace:BulkRaycastAsync(rays, legacy)
        print(a[1].Instance.Name, a[2], b[1].Instance.Name, b[2])

        local overlap = OverlapParams.new()
        overlap.FilterDescendantsInstances = { floor }
        overlap.FilterType = "Include"
        local found = workspace:GetPartBoundsInBox(CFrame.new(0, 1, 0), Vector3.new(30, 10, 30), overlap)
        overlap.FilterType = Enum.RaycastFilterType.Include
        local again = workspace:GetPartBoundsInBox(CFrame.new(0, 1, 0), Vector3.new(30, 10, 30), overlap)
        print(#found, found[1].Name, #again, again[1].Name, overlap.FilterType == Enum.RaycastFilterType.Include)
        "#,
    );
    harness.expect_printed(&[
        "EnumItem true",
        "Include:Crate Include:Crate Include:Crate Include:Crate Exclude:Floor Exclude:Floor Exclude:Floor",
        "true true 2",
        "true true",
        "false true Exclude",
        "false true",
        "Crate nil Crate nil",
        "1 Floor 1 Floor true",
    ]);
}

#[test]
fn cursor_properties_take_cursor_type_items() {
    let harness = Harness::new();
    harness.run(
        r#"
        local UserInputService = game:GetService("UserInputService")
        print(UserInputService.MouseCursor.Name, UserInputService:GetMouse().Icon)
        UserInputService.MouseCursor = Enum.CursorType.Pointer
        print(UserInputService.MouseCursor == Enum.CursorType.Pointer)
        UserInputService.MouseCursor = "Crosshair"
        print(UserInputService.MouseCursor.Name)
        local sink = Instance.new("UISink")
        print(sink.HoverCursor.Name)
        sink.HoverCursor = Enum.CursorType.Text
        local detector = Instance.new("InputSinkDetector")
        detector.HoverCursor = Enum.CursorType.Grab
        print(sink.HoverCursor.Name, detector.HoverCursor.Name, #Enum.CursorType:GetEnumItems())
        print(pcall(function() UserInputService:GetMouse().Icon = "cursor.png" end) == false)
        UserInputService:GetMouse().Icon = nil
        print(UserInputService.MouseIcon)
        "#,
    );
    harness.expect_printed(&["Default nil", "true", "Crosshair", "Default", "Text Grab 35", "true", "nil"]);
}

#[test]
fn http_service_encodes_and_decodes_json() {
    let harness = Harness::new();
    harness.run(
        r#"
        local HttpService = game:GetService("HttpService")
        print(HttpService:JSONEncode({ 1, 2.5, "three", true }))
        print(HttpService:JSONEncode({ b = { x = false }, a = 1, ["with space"] = "y" }))
        print(HttpService:JSONEncode({}), HttpService:JSONEncode("quote\"d"), HttpService:JSONEncode(nil), HttpService:JSONEncode(1e300))
        local source = { name = "shade", list = { 1, 2, 3 }, nested = { ok = true, deeper = { { id = 1 }, { id = 2 } } }, ratio = 0.125 }
        local copy = HttpService:JSONDecode(HttpService:JSONEncode(source))
        print(copy.name, #copy.list, copy.list[3], copy.nested.ok, copy.nested.deeper[2].id, copy.ratio)
        print(HttpService:JSONEncode(copy) == HttpService:JSONEncode(source))
        local decoded = HttpService:JSONDecode('{"a":[1,null,3],"b":null,"c":"\\u00e9"}')
        print(decoded.a[1], decoded.a[2], decoded.a[3], decoded.b, decoded.c == "é")

        local function failure(value)
            local ok, message = pcall(function() return HttpService:JSONEncode(value) end)
            return ok, tostring(message)
        end
        local cycle = {}
        cycle.self = cycle
        for _, case in {
            { { pos = Vector3.new(1, 2, 3) }, "value.pos: JSON can't hold a Vector3" },
            { { 1, 2, extra = true }, "can't mix array items with string keys" },
            { { [1] = "a", [3] = "c" }, "index 2 is nil" },
            { cycle, "value.self: the table refers back to itself" },
            { { list = { 0 / 0 } }, "value.list[1]: JSON can't hold NaN or infinity" },
            { { [true] = 1 }, "found the key a boolean" },
            { { part = workspace }, "can't hold an Instance" },
        } do
            local ok, message = failure(case[1])
            print(ok, string.find(message, case[2], 1, true) ~= nil, message)
        end
        local ok, message = pcall(function() return HttpService:JSONDecode("{bad") end)
        message = tostring(message)
        print(ok, string.find(message, "JSONDecode", 1, true) ~= nil, string.find(message, "line 1", 1, true) ~= nil)
        print(HttpService:UrlEncode("a b&c=é"), #HttpService:GenerateGUID(), #HttpService:GenerateGUID(false), string.sub(HttpService:GenerateGUID(), 1, 1))
        "#,
    );
    harness.pump_until(|harness| harness.printed().len() >= 15 || !harness.lines(OutputLevel::Error).is_empty());
    assert!(harness.lines(OutputLevel::Error).is_empty(), "{:#?}", harness.lines(OutputLevel::Error));
    let printed = harness.printed();
    assert_eq!(printed[0], r#"[1,2.5,"three",true]"#);
    assert_eq!(printed[1], r#"{"a":1,"b":{"x":false},"with space":"y"}"#);
    assert_eq!(printed[2], r#"[] "quote\"d" null 1e+300"#);
    assert_eq!(printed[3], "shade 3 3 true 2 0.125");
    assert_eq!(printed[4], "true");
    assert_eq!(printed[5], "1 nil 3 nil true");
    for line in &printed[6..13] {
        assert!(line.starts_with("false true"), "{line}");
    }
    assert_eq!(printed[13], "false true true");
    assert_eq!(printed[14], "a%20b%26c%3D%C3%A9 38 36 {");
}

#[test]
fn http_service_requests_yield_and_report_failures() {
    let server = http_server::start();
    let harness = Harness::new();
    harness.run(
        &r#"
        local HttpService = game:GetService("HttpService")
        task.spawn(function()
            local response = HttpService:RequestAsync({ Url = "BASE/hello" })
            print("get", response.Success, response.StatusCode, response.StatusMessage, response.Headers["x-test"], response.Body)
            local posted = HttpService:RequestAsync({ Url = "BASE/echo", Method = "post", Headers = { ["X-Custom"] = "abc", ["Content-Type"] = "text/plain" }, Body = "payload" })
            print("post", posted.Body)
            local missing = HttpService:RequestAsync({ Url = "BASE/missing" })
            print("missing", missing.Success, missing.StatusCode, missing.Body)
            local ok, message = pcall(HttpService.RequestAsync, HttpService, { Url = "BASE/slow", Timeout = 0.3 })
            print("slow", ok, string.find(message, "timed out", 1, true) ~= nil)
            ok, message = pcall(HttpService.RequestAsync, HttpService, { Url = "BASE/big/16777217" })
            print("big", ok, string.find(message, "byte limit", 1, true) ~= nil)
            print("json", HttpService:JSONDecode(HttpService:GetAsync("BASE/json")).nested.ok)
            print("getasync", HttpService:GetAsync("BASE/hello", true, { ["X-Ignored"] = "1" }))
            ok, message = pcall(HttpService.GetAsync, HttpService, "BASE/missing")
            print("getasync404", ok, message)
            print("postasync", HttpService:PostAsync("BASE/echo", HttpService:JSONEncode({ n = 1 })))
            print("postform", HttpService:PostAsync("BASE/echo", "a=1", Enum.HttpContentType.ApplicationUrlEncoded, false, { ["X-Custom"] = "z" }))
            print("gzip", HttpService:PostAsync("BASE/echo", "packed", "text/plain", true))
            ok, message = pcall(HttpService.RequestAsync, HttpService, { Url = "BASE/hello", Body = "x" })
            print("getbody", ok, string.find(message, "can't have a Body", 1, true) ~= nil)
            HttpService.HttpEnabled = false
            ok, message = pcall(HttpService.GetAsync, HttpService, "BASE/hello")
            print("disabled", ok, string.find(message, "HttpEnabled", 1, true) ~= nil)
        end)
        print("caller continued")
        "#
        .replace("BASE/", &server.url("/")),
    );
    harness.expect_printed(&[
        "caller continued",
        "get true 200 OK yes hello",
        "post POST|abc|text/plain|payload",
        "missing false 404 nope",
        "slow false true",
        "big false true",
        "json true",
        "getasync hello",
        "getasync404 false HTTP 404 (Not Found)",
        r#"postasync POST||application/json|{"n":1}"#,
        "postform POST|z|application/x-www-form-urlencoded|a=1",
        "gzip POST||text/plain|packed",
        "getbody false true",
        "disabled false true",
    ]);
}

struct ConnectionPeer {
    runtime: ScriptRuntime,
    output: OutputSink,
}

impl ConnectionPeer {
    fn server(hub: &shade_core::net::NetworkHub) -> Self {
        let output = OutputSink::new();
        let runtime = ScriptRuntime::new(
            shade_core::instance::game::new_server_game(),
            RuntimeConfig::new(std::env::temp_dir(), output.clone(), SceneDirector::default())
                .with_role(NetworkRole::Server)
                .with_network(Some(hub.clone())),
        )
        .unwrap();
        Self { runtime, output }
    }

    fn client() -> Self {
        let output = OutputSink::new();
        let runtime = ScriptRuntime::new(
            DataModel::new(None).into_instance(),
            RuntimeConfig::new(std::env::temp_dir(), output.clone(), SceneDirector::default())
                .with_connection(Some(shade_core::net::connection_slot(None))),
        )
        .unwrap();
        Self { runtime, output }
    }

    fn run(&self, source: &str) {
        self.runtime.execute("Test", source).unwrap();
    }

    fn lines(&self) -> Vec<String> {
        self.output.snapshot().into_iter().map(|entry| entry.message).collect()
    }

    fn has(&self, line: &str) -> bool {
        self.lines().iter().any(|existing| existing == line)
    }
}

fn port_closes(port: u16) -> bool {
    let deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < deadline {
        if std::net::TcpStream::connect(("127.0.0.1", port)).is_err() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    false
}

fn pump_peers(peers: &[&ConnectionPeer], done: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(15);
    while !done() {
        let report: Vec<Vec<String>> = peers.iter().map(|peer| peer.lines()).collect();
        assert!(Instant::now() < deadline, "timed out: {report:#?}");
        for peer in peers {
            peer.runtime.step();
        }
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn connection_service_joins_channels_sends_values_and_kicks() {
    let hub = shade_core::net::NetworkHub::host("127.0.0.1:0").unwrap();
    let address = hub.local_addr().unwrap().to_string();
    let server = ConnectionPeer::server(&hub);
    server.run(
        r#"
        local ConnectionService = game:GetService("ConnectionService")
        local server = ConnectionService:Connect()
        print("server", ConnectionService.IsServer, server.IsMain, typeof(server), ConnectionService:Connect() == server)
        local chat = server:OpenChannel({ Name = "Chat", MaxMessageSize = 4096 })
        local news = server:OpenChannel({ Name = "News", Direction = "ServerToClient" })
        server.PlayerJoining:BindAction("gate", function(client, data)
            if data.Token ~= "ok" then
                client:Kick("Bad token")
            end
        end)
        server.PlayerJoined:BindAction("joined", function(client)
            print("joined", client.Data.Name, #server:GetClients(), server:GetClient(client.Id) == client)
        end)
        server.PlayerLeaving:BindAction("left", function(client, reason, code)
            print("left", client.Data.Name, reason, code.Name)
        end)
        chat.ClientJoined:BindAction("chat", function(client)
            print("chat joined", client.Data.Name, chat:HasMember(client))
            news:Broadcast("welcome", client.Data.Name)
        end)
        chat.Received:BindAction("recv", function(client, text, vector, cframe, color, udim2, item, data, bytes, packet)
            if text == "values" then
                print("values", client.Data.Name, vector, cframe.Position, color.R, udim2.X.Offset, item.Name, data.list[3], data.nested.ok, buffer.len(bytes), packet:Deserialize().Score)
                chat:SendTo(client, "echo", vector, packet)
            elseif text == "kick me" then
                client:Kick("asked to leave")
            end
        end)
        chat.Shutdown:BindAction("left", function(client, reason, code)
            print("chat shutdown", client.Data.Name, reason, code.Name)
        end)
        print("server rejects instances", pcall(function() chat:Broadcast(Instance.new("Folder")) end) == false)
        print("server Send", pcall(function() chat:Send("x") end) == false)
        print("duplicate channel", pcall(function() server:OpenChannel({ Name = "Chat" }) end) == false)
        "#,
    );
    let ann = ConnectionPeer::client();
    ann.run(&format!(
        r#"
        local ConnectionService = game:GetService("ConnectionService")
        local connection = ConnectionService:Connect("{address}", {{ Data = {{ Name = "Ann", Token = "ok" }} }})
        connection.Disconnected:BindAction("down", function(reason, code)
            print("disconnected", reason, code.Name, connection.State.Name)
        end)
        print("connected", connection.IsConnected, connection.State.Name, typeof(connection), connection.ClientId ~= nil)
        local news = connection:OpenChannel({{ Name = "News" }})
        news.Received:BindAction("news", function(kind, name)
            print("news", kind, name)
        end)
        local chat = connection:OpenChannel({{ Name = "Chat", Direction = Enum.ChannelDirection.Both }})
        chat.Received:BindAction("echo", function(kind, vector, packet)
            print("echo", kind, vector, typeof(packet), packet:Deserialize().Score)
        end)
        chat:Send("values", Vector3.new(1, 2, 3), CFrame.new(4, 5, 6), Color3.new(1, 0, 0), UDim2.new(0, 1, 0, 2), Enum.ChannelDirection.ServerToClient, {{ list = {{ 1, 2, 3 }}, nested = {{ ok = true }} }}, buffer.create(4), ConnectionService:CreatePacket({{ Score = 10 }}))
        print("client news send", pcall(function() news:Send("x") end) == false)
        local ok, message = pcall(function() chat:Send(Instance.new("Folder")) end)
        print("client instance", ok, string.find(tostring(message), "Instance", 1, true) ~= nil)
        print("too large", pcall(function() chat:Send(string.rep("x", 5000)) end) == false)
        local found, problem = pcall(function() return connection:OpenChannel({{ Name = "Missing", Timeout = 0.2 }}) end)
        print("missing", found, string.find(tostring(problem), "Missing", 1, true) ~= nil)
        "#
    ));
    let bob = ConnectionPeer::client();
    bob.run(&format!(
        r#"
        local ConnectionService = game:GetService("ConnectionService")
        local ok, problem = pcall(function()
            return ConnectionService:Connect("{address}", {{ Data = {{ Name = "Bob", Token = "nope" }}, Timeout = 5 }})
        end)
        print("bob", ok, string.find(tostring(problem), "Bad token", 1, true) ~= nil)
        "#
    ));
    pump_peers(&[&server, &ann, &bob], || ann.has("echo echo 1, 2, 3 Packet 10") && bob.lines().len() == 1 && ann.has("missing false true"));
    assert_eq!(bob.lines(), ["bob false true"]);
    ann.run(
        r#"
        local ConnectionService = game:GetService("ConnectionService")
        local connection = ConnectionService:GetConnections()[1]
        connection:GetChannel("Chat"):Disconnect("bye chat")
        print("ann channels", #connection:GetChannels())
        local chat = connection:OpenChannel({ Name = "Chat" })
        chat:Send("kick me")
        "#,
    );
    pump_peers(&[&server, &ann], || ann.lines().iter().any(|line| line.starts_with("disconnected")) && server.has("left Ann asked to leave Kicked"));
    let server_lines = server.lines();
    for expected in [
        "server true true ServerConnection true",
        "server rejects instances true",
        "server Send true",
        "duplicate channel true",
        "joined Ann 1 true",
        "chat joined Ann true",
        "values Ann 1, 2, 3 4, 5, 6 1 1 ServerToClient 3 true 4 10",
        "chat shutdown Ann bye chat Left",
        "chat shutdown Ann asked to leave ConnectionClosed",
        "left Ann asked to leave Kicked",
    ] {
        assert!(server_lines.iter().any(|line| line == expected), "missing {expected:?} in {server_lines:#?}");
    }
    assert!(!server_lines.iter().any(|line| line.contains("Bob")), "{server_lines:#?}");
    let ann_lines = ann.lines();
    for expected in [
        "connected true Connected ClientConnection true",
        "news welcome Ann",
        "client news send true",
        "client instance false true",
        "too large true",
        "echo echo 1, 2, 3 Packet 10",
        "ann channels 1",
        "disconnected asked to leave Kicked Disconnected",
    ] {
        assert!(ann_lines.iter().any(|line| line == expected), "missing {expected:?} in {ann_lines:#?}");
    }
    drop(server);
    hub.shutdown();
}

#[test]
fn connection_service_hosts_isolated_lobbies_on_their_own_ports() {
    let hub = shade_core::net::NetworkHub::host("127.0.0.1:0").unwrap();
    let server = ConnectionPeer::server(&hub);
    server.run(
        r#"
        local ConnectionService = game:GetService("ConnectionService")
        local function lobby(name)
            local endpoint = ConnectionService:Host(0, { MaxClients = 4 })
            local match = endpoint:OpenChannel({ Name = "Match" })
            endpoint.PlayerJoined:BindAction("join", function(client)
                print(name, "joined", client.Data, #endpoint:GetClients())
            end)
            match.ClientJoined:BindAction("greet", function(client)
                match:Broadcast(name, client.Data)
            end)
            endpoint.PlayerLeaving:BindAction("leave", function(client, reason, code)
                print(name, "left", client.Data, code.Name)
            end)
            endpoint.Closed:BindAction("closed", function(reason)
                print(name, "closed", reason)
            end)
            return endpoint
        end
        local red = lobby("red")
        local blue = lobby("blue")
        print("ports", red.Port, blue.Port, red.IsMain, #ConnectionService:GetConnections())
        "#,
    );
    pump_peers(&[&server], || server.lines().iter().any(|line| line.starts_with("ports")));
    let ports: Vec<u16> = server.lines().iter().find(|line| line.starts_with("ports")).unwrap().split(' ').skip(1).take(2).map(|port| port.parse().unwrap()).collect();
    assert_ne!(ports[0], ports[1]);
    let clients: Vec<(ConnectionPeer, &str, u16)> = vec![(ConnectionPeer::client(), "r1", ports[0]), (ConnectionPeer::client(), "b1", ports[1])];
    for (peer, name, port) in &clients {
        peer.run(&format!(
            r#"
            local ConnectionService = game:GetService("ConnectionService")
            local connection = ConnectionService:Connect("127.0.0.1:{port}", {{ Data = "{name}" }})
            connection.Disconnected:BindAction("down", function(reason, code)
                print("disconnected", reason, code.Name)
            end)
            local match = connection:OpenChannel({{ Name = "Match" }})
            match.Received:BindAction("match", function(lobby, who)
                print("match", lobby, who)
            end)
            "#
        ));
    }
    let (red_client, blue_client) = (&clients[0].0, &clients[1].0);
    pump_peers(&[&server, red_client, blue_client], || red_client.has("match red r1") && blue_client.has("match blue b1"));
    assert!(server.has("red joined r1 1") && server.has("blue joined b1 1"), "{:#?}", server.lines());
    assert!(!red_client.lines().iter().any(|line| line.contains("blue")));
    server.run(
        r#"
        local ConnectionService = game:GetService("ConnectionService")
        local red, blue = ConnectionService:GetConnections()[1], ConnectionService:GetConnections()[2]
        red:GetClients()[1]:Kick("red kick")
        red:Close("red over")
        blue:GetChannel("Match"):Broadcast("blue", "still here")
        "#,
    );
    pump_peers(&[&server, red_client, blue_client], || {
        red_client.has("disconnected red kick Kicked")
            && blue_client.has("match blue still here")
            && server.has("red closed red over")
            && server.has("red left r1 Kicked")
    });
    assert!(!blue_client.lines().iter().any(|line| line.starts_with("disconnected")));
    assert!(!server.lines().iter().any(|line| line.starts_with("blue left")));
    assert!(port_closes(ports[0]));
    server.run(
        r#"
        local ConnectionService = game:GetService("ConnectionService")
        print("open endpoints", #ConnectionService:GetConnections())
        "#,
    );
    pump_peers(&[&server], || server.has("open endpoints 1"));
    drop(server);
    pump_peers(&[blue_client], || blue_client.has("disconnected The script runtime stopped ServerShutdown"));
    assert!(port_closes(ports[1]));
    hub.shutdown();
}

#[test]
fn connection_service_packets_and_edit_mode() {
    let output = OutputSink::new();
    let runtime = ScriptRuntime::new(
        DataModel::new(None).into_instance(),
        RuntimeConfig::new(std::env::temp_dir(), output.clone(), SceneDirector::default()).in_studio(true),
    )
    .unwrap();
    runtime
        .execute(
            "Test",
            r#"
            local ConnectionService = game:GetService("ConnectionService")
            local ok, problem = pcall(function() return ConnectionService:Connect("127.0.0.1:1") end)
            print("edit mode", ok, string.find(tostring(problem), "Press Play", 1, true) ~= nil, ConnectionService.IsAvailable, ConnectionService.IsServer)
            print("host", pcall(function() return ConnectionService:Host(0) end) == false)
            local packet = ConnectionService:CreatePacket({
                Name = "Crate",
                Items = { { Id = 1, Name = "Sword" }, { Id = 2, Name = "Shield" } },
                Spot = Vector3.new(1, 2, 3),
                Kind = Enum.ChannelDirection.Both,
                Inner = ConnectionService:CreatePacket({ Deep = true }),
            })
            local copy = packet:Deserialize()
            print(typeof(packet), packet.Version, copy.Name, copy.Items[2].Name, copy.Spot, copy.Kind.Name, typeof(copy.Inner), copy.Inner:Deserialize().Deep)
            local loaded = ConnectionService:LoadPacket(packet:ToBuffer())
            print(loaded == packet, #packet == packet.Size, packet:Deserialize() ~= copy)
            local bytes = packet:ToBuffer()
            buffer.writeu8(bytes, 1, 9)
            local loadedOk, versionProblem = pcall(function() return ConnectionService:LoadPacket(bytes) end)
            print("future version", loadedOk, string.find(tostring(versionProblem), "version 9", 1, true) ~= nil)
            local instanceOk, instanceProblem = pcall(function() return ConnectionService:CreatePacket({ Folder = Instance.new("Folder") }) end)
            print("instance", instanceOk, string.find(tostring(instanceProblem), "Instance", 1, true) ~= nil)
            local loop = {}
            loop.self = loop
            print("cycle", pcall(function() return ConnectionService:CreatePacket(loop) end) == false)
            local K = Enum.Allocation
            local positions = Alloc(K.Vector3, 3)
            positions[2] = Vector3.new(1, 2, 3)
            local stats = Alloc({ Health = K.U16, Speed = K.F32 })
            stats.Health = 77
            local back = ConnectionService:CreatePacket({ Positions = positions, Stats = stats }):Deserialize()
            print("alloc", typeof(back.Positions), #back.Positions, back.Positions[2], back.Stats.Health, back.Positions ~= positions)
            "#,
        )
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while output.snapshot().len() < 8 {
        assert!(Instant::now() < deadline, "{:#?}", output.snapshot());
        runtime.step();
        std::thread::sleep(Duration::from_millis(2));
    }
    let lines: Vec<String> = output.snapshot().into_iter().map(|entry| entry.message).collect();
    assert_eq!(
        lines,
        [
            "edit mode false true false false",
            "host true",
            "Packet 1 Crate Shield 1, 2, 3 Both Packet true",
            "true true true",
            "future version false true",
            "instance false true",
            "cycle true",
            "alloc Alloc 3 1, 2, 3 77 true",
        ]
    );
}

#[test]
fn networking_service_server_closes_hosted_streams() {
    use shade_core::instance::game;
    use shade_core::net::NetworkHub;

    let server_hub = NetworkHub::host("127.0.0.1:0").unwrap();
    let client_hub = NetworkHub::connect(server_hub.local_addr().unwrap().to_string());
    let server_output = OutputSink::new();
    let server = ScriptRuntime::new(
        game::new_server_game(),
        RuntimeConfig::new(std::env::temp_dir(), server_output.clone(), SceneDirector::default())
            .with_role(NetworkRole::Server)
            .with_network(Some(server_hub.clone())),
    )
    .unwrap();
    let client_output = OutputSink::new();
    let client = ScriptRuntime::new(
        DataModel::new(None).into_instance(),
        RuntimeConfig::new(std::env::temp_dir(), client_output.clone(), SceneDirector::default()).with_network(Some(client_hub.clone())),
    )
    .unwrap();
    server
        .execute(
            "Server",
            r#"
            local net = game:GetService("NetworkingService")
            local match = net:CreateStream({ Name = "Match", Mode = "Bidirectional" })
            match.OnData:BindAction("ready", function(text, client)
                match:Write("round 1")
                match:Close("match over")
                print("server closed", match.IsClosed, net:GetStream("Match") == nil)
            end)
            match.Closed:BindAction("closed", function(reason) print("server stream closed", reason) end)
            "#,
        )
        .unwrap();
    client
        .execute(
            "Client",
            r#"
            local net = game:GetService("NetworkingService")
            local match = net:CreateStream({ Name = "Match", Mode = "Bidirectional" })
            match.Closed:BindAction("closed", function(reason)
                print("client stream closed", reason, match.IsClosed)
                print("write after close", pcall(function() match:Write("x") end) == false)
                print("client close", pcall(function() match:Close() end) == false)
            end)
            net.Connected:BindAction("up", function()
                match:Write("ready")
            end)
            "#,
        )
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    while !client_output.contains("client close") {
        assert!(Instant::now() < deadline, "server {:#?} client {:#?}", server_output.snapshot(), client_output.snapshot());
        server.step();
        client.step();
        std::thread::sleep(Duration::from_millis(2));
    }
    let messages = |sink: &OutputSink| sink.snapshot().into_iter().map(|entry| entry.message).collect::<Vec<_>>();
    assert_eq!(messages(&server_output), ["server closed true true", "server stream closed match over"]);
    assert_eq!(messages(&client_output), ["client stream closed match over true", "write after close true", "client close true"]);
    client_hub.shutdown();
    server_hub.shutdown();
}
