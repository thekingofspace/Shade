use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use shade_core::instance::{ClassHandle, Instance, ServerScript, SpawnableScript, game};
use shade_core::net::NetworkRole;
use shade_core::output::{OutputLevel, OutputSink};
use shade_core::scene::SceneDirector;
use shade_core::scripting::{RuntimeConfig, ScriptRuntime};

static SERIAL: Mutex<()> = Mutex::new(());

struct Server {
    runtime: Option<ScriptRuntime>,
    output: OutputSink,
    root: PathBuf,
    game: Instance,
}

impl Server {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("shade-threads-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(root.join("scripts/Server")).unwrap();
        let game = game::new_server_game();
        Self { runtime: None, output: OutputSink::new(), root, game }
    }

    fn service(&self) -> Instance {
        game::get_service(&self.game, "ServerScriptService").unwrap()
    }

    fn write(&self, relative: &str, contents: &str) {
        std::fs::write(self.root.join(relative), contents).unwrap();
    }

    fn server_script(&self, name: &str, source: &str) -> ServerScript {
        let path = format!("scripts/Server/{name}.Server.luau");
        self.write(&path, source);
        let script = ServerScript::new();
        script.set_name(name).unwrap();
        script.set_source_path(path);
        script.set_parent(Some(&self.service())).unwrap();
        script
    }

    fn spawnable(&self, name: &str, signal: &str, source: &str) -> SpawnableScript {
        let path = format!("scripts/Server/{name}.S.luau");
        self.write(&path, source);
        let script = SpawnableScript::new();
        script.set_name(name).unwrap();
        script.set_source_path(path);
        script.set_spawn_signal_name(signal);
        script.set_parent(Some(&self.service())).unwrap();
        script
    }

    fn arena(&self) -> Instance {
        if let Some(arena) = self.game.find_first_child("Arena", false) {
            return arena;
        }
        let arena = Instance::new("Folder").unwrap();
        arena.set_name("Arena").unwrap();
        arena.set_parent(Some(&self.game)).unwrap();
        arena
    }

    fn start(&mut self) {
        self.arena();
        let config = RuntimeConfig::new(self.root.clone(), self.output.clone(), SceneDirector::default()).with_role(NetworkRole::Server).with_threads(true);
        let runtime = ScriptRuntime::new(self.game.clone(), config).unwrap();
        runtime.start();
        self.runtime = Some(runtime);
    }

    fn runtime(&self) -> &ScriptRuntime {
        self.runtime.as_ref().unwrap()
    }

    fn run(&self, source: &str) {
        self.runtime().execute("Main", source).unwrap();
    }

    fn step(&self) {
        if let Some(runtime) = &self.runtime {
            runtime.step();
        }
    }

    fn pump_until(&self, what: &str, timeout: Duration, done: impl Fn(&Server) -> bool) {
        let deadline = Instant::now() + timeout;
        while !done(self) {
            assert!(Instant::now() < deadline, "timed out waiting for {what}; output: {:#?}", self.lines());
            self.step();
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    fn lines(&self) -> Vec<(OutputLevel, Option<String>, String)> {
        self.output.snapshot().into_iter().map(|entry| (entry.level, entry.source.map(|source| source.to_string()), entry.message)).collect()
    }

    fn printed(&self) -> Vec<String> {
        self.lines().into_iter().filter(|(level, _, _)| *level == OutputLevel::Info).map(|(_, _, message)| message).collect()
    }

    fn errors(&self) -> Vec<String> {
        self.lines().into_iter().filter(|(level, _, _)| *level == OutputLevel::Error).map(|(_, _, message)| message).collect()
    }

    fn has(&self, text: &str) -> bool {
        self.printed().iter().any(|line| line == text)
    }

    fn wait_for(&self, text: &str) {
        self.pump_until(text, Duration::from_secs(10), |server| server.has(text));
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.runtime.take();
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn lock() -> std::sync::MutexGuard<'static, ()> {
    SERIAL.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[cfg(target_os = "linux")]
fn os_threads(prefix: &str) -> usize {
    std::fs::read_dir("/proc/self/task")
        .map(|entries| {
            entries
                .flatten()
                .filter(|entry| std::fs::read_to_string(entry.path().join("comm")).is_ok_and(|name| name.starts_with(prefix)))
                .count()
        })
        .unwrap_or(0)
}

#[cfg(not(target_os = "linux"))]
fn os_threads(_: &str) -> usize {
    0
}

const WORK: &str = r#"
local function work()
    local total = 0
    for index = 1, 12000000 do
        total = (total + index * 7) % 1000003
    end
    return total
end
"#;

#[test]
fn server_scripts_work_in_parallel() {
    let _guard = lock();
    let mut server = Server::new();
    server.start();
    let sequential = Instant::now();
    server.run(&format!("{WORK}\nprint('sequential', work() == work())"));
    server.wait_for("sequential true");
    let sequential = sequential.elapsed();

    let mut threaded = Server::new();
    for name in ["A", "B"] {
        threaded.server_script(name, &format!("{WORK}\nprint('worker', script.Name, game:IsServerThread(), work() >= 0)"));
    }
    let started = Instant::now();
    threaded.start();
    threaded.wait_for("worker A true true");
    threaded.wait_for("worker B true true");
    let parallel = started.elapsed();
    println!("sequential {:?}, two server threads {:?}", sequential, parallel);
    let cores = std::thread::available_parallelism().map(|count| count.get()).unwrap_or(1);
    if cores >= 2 {
        assert!(parallel.as_secs_f64() < sequential.as_secs_f64() * 0.8, "threads were not faster: sequential {sequential:?}, parallel {parallel:?}");
    }
    let sources: Vec<Option<String>> = threaded.lines().into_iter().filter(|(_, _, message)| message.starts_with("worker")).map(|(_, source, _)| source).collect();
    assert!(sources.contains(&Some(String::from("Server:Thread A"))), "{sources:?}");
    assert!(sources.contains(&Some(String::from("Server:Thread B"))), "{sources:?}");
    assert!(threaded.errors().is_empty(), "{:?}", threaded.errors());
}

#[test]
fn threads_mutate_shared_instances() {
    let _guard = lock();
    let mut server = Server::new();
    let source = r#"
local folder = Instance.new("Folder")
folder.Name = script.Name .. "Parts"
for index = 1, 400 do
    local part = Instance.new("Part")
    part.Name = "Part" .. index
    part.Position = Vector3.new(index, 0, 0)
    part.Parent = folder
    game.Arena.Shared.Position = Vector3.new(index, 1, 1)
    game.Arena.Shared:SetAttribute(script.Name, index)
end
folder.Parent = game.Arena
print("built", script.Name, #folder:GetChildren())
"#;
    let shared = Instance::new("Part").unwrap();
    shared.set_name("Shared").unwrap();
    shared.set_parent(Some(&server.arena())).unwrap();
    server.server_script("Left", source);
    server.server_script("Right", source);
    server.start();
    server.wait_for("built Left 400");
    server.wait_for("built Right 400");
    server.run(
        r#"
local shared = game.Arena.Shared
print("main sees", #game.Arena.LeftParts:GetChildren(), #game.Arena.RightParts:GetChildren(), shared:GetAttribute("Left"), shared:GetAttribute("Right"), shared.Position.Y)
"#,
    );
    server.wait_for("main sees 400 400 400 400 1");
    assert!(server.errors().is_empty(), "{:?}", server.errors());
}

#[test]
fn signals_resume_on_their_own_runtime() {
    let _guard = lock();
    let mut server = Server::new();
    server.server_script(
        "Listener",
        r#"
local messaging = game:GetService("MessagingService")
game.Arena.ChildAdded:BindAction("listener", function(child)
    print("worker saw", child.Name, game:IsServerThread())
end)
game.Arena:GetAttributeChangedSignal("Ping"):BindAction("listener", function(position, data)
    print("worker ping", typeof(position), position.X, data.list[2], game:IsServerThread())
end)
messaging:PostAsync("ListenerReady", true)
local child = game.Arena:WaitForChild("Late")
print("worker waited", child.Name, game:IsServerThread())
game.Arena:GetAttributeChangedSignal("Pong"):Fire(CFrame.new(4, 5, 6), { name = "from worker" })
"#,
    );
    server.start();
    server.run(
        r#"
local messaging = game:GetService("MessagingService")
game.Arena:GetAttributeChangedSignal("Pong"):BindAction("main", function(cframe, data)
    print("main pong", typeof(cframe), cframe.Position.Z, data.name, game:IsServerThread())
end)
messaging:ReceiveAsync("ListenerReady")
local part = Instance.new("Part")
part.Name = "Added"
part.Parent = game.Arena
game.Arena:GetAttributeChangedSignal("Ping"):Fire(Vector3.new(7, 8, 9), { list = { "a", "b" } })
task.wait(0.05)
local late = Instance.new("Folder")
late.Name = "Late"
late.Parent = game.Arena
"#,
    );
    server.wait_for("worker saw Added true");
    server.wait_for("worker ping Vector3 7 b true");
    server.wait_for("worker waited Late true");
    server.wait_for("main pong CFrame 6 from worker false");
    assert!(server.errors().is_empty(), "{:?}", server.errors());
}

#[test]
fn messaging_carries_complex_data_between_runtimes() {
    let _guard = lock();
    let mut server = Server::new();
    server.server_script(
        "Doubler",
        r#"
local messaging = game:GetService("MessagingService")
while true do
    local number, cframe, blob, nested = messaging:ReceiveAsync("Double")
    messaging:PostAsync("Doubled", number * 2, cframe * CFrame.new(0, 1, 0), buffer.tostring(blob), nested.inner.list[3], nested.part)
end
"#,
    );
    server.start();
    server.run(
        r#"
local messaging = game:GetService("MessagingService")
local part = Instance.new("Part")
part.Name = "Payload"
part.Parent = game.Arena
messaging:Subscribe("Doubled", function(number)
    print("subscriber", number)
end)
print("timeout", messaging:ReceiveAsync("Nothing", 0.05))
print("posted", messaging:PostAsync("Double", 21, CFrame.new(1, 2, 3), buffer.fromstring("bytes"), { inner = { list = { 1, 2, "three" } }, part = part }))
"#,
    );
    server.wait_for("timeout");
    server.wait_for("subscriber 42");
    server.run(
        r#"
local messaging = game:GetService("MessagingService")
task.spawn(function()
    local number, cframe, text, third, part = messaging:ReceiveAsync("Reply")
    print("reply", number, cframe.Position.Y, text, third, part == game.Arena.Payload)
end)
"#,
    );
    server.runtime().execute(
        "Relay",
        r#"
local messaging = game:GetService("MessagingService")
messaging:Subscribe("Doubled", function(...)
    messaging:PostAsync("Reply", ...)
end)
messaging:PostAsync("Double", 5, CFrame.new(0, 10, 0), buffer.fromstring("again"), { inner = { list = { 0, 0, "x" } }, part = game.Arena.Payload })
"#,
    )
    .unwrap();
    server.wait_for("reply 10 11 again x true");
    server.server_script(
        "Summer",
        r#"
local messaging = game:GetService("MessagingService")
local points, stats = messaging:ReceiveAsync("Points")
local total = 0
for index = 1, #points do
    total += points[index].X
end
stats.Total = total
points[1] = Vector3.new(100, 0, 0)
messaging:PostAsync("Summed", total, stats, points)
"#,
    );
    server.run(
        r#"
local messaging = game:GetService("MessagingService")
local points = Alloc(Enum.Allocation.Vector3, 3)
for index = 1, 3 do
    points[index] = Vector3.new(index, 0, 0)
end
local stats = Alloc({ Total = Enum.Allocation.F64, Count = Enum.Allocation.U8 })
stats.Count = 3
messaging:PostAsync("Points", points, stats)
local total, copied, back = messaging:ReceiveAsync("Summed")
print("alloc", total, copied.Total, copied.Count, back[1].X, points[1].X, #back)
"#,
    );
    server.wait_for("alloc 6 6 3 100 1 3");
    assert!(server.errors().is_empty(), "{:?}", server.errors());
}

#[test]
fn spawnables_launch_with_arguments_and_stop() {
    let _guard = lock();
    let mut server = Server::new();
    server.spawnable(
        "Lobby",
        "Lobby",
        r#"
local messaging = game:GetService("MessagingService")
local port, name = game:GetLaunchArguments()
local first = ...
messaging:PostAsync("LobbyReady", name, port, first == port)
local command = messaging:ReceiveAsync("Lobby/" .. name)
return command, port
"#,
    );
    server.start();
    server.run(
        r#"
local messaging = game:GetService("MessagingService")
local a = game:LaunchSpawnable("Lobby", 1111, "A")
local b = game:LaunchSpawnable("Lobby", 2222, "B")
local ready = {}
for _ = 1, 2 do
    local name, port, same = messaging:ReceiveAsync("LobbyReady")
    ready[name] = port
    assert(same)
end
print("ready", ready.A, ready.B, #game:GetSpawnedThreads("Lobby"), a.Running, a ~= b)
messaging:PostAsync("Lobby/A", "close")
print("a finished", a:Wait())
print("a running", a.Running)
b.Finished:BindAction("watch", function(ok, reason)
    print("b finished event", ok, reason)
end)
print("stop b", b:Stop())
print("b finished", (b:Wait()))
print("left", #game:GetSpawnedThreads("Lobby"))
"#,
    );
    server.wait_for("ready 1111 2222 2 true true");
    server.wait_for("a finished true close 1111");
    server.wait_for("a running false");
    server.wait_for("stop b true");
    server.wait_for("b finished false");
    server.wait_for("b finished event false the thread was stopped");
    server.wait_for("left 0");
    assert!(server.errors().is_empty(), "{:?}", server.errors());
}

#[test]
fn limits_and_timeouts_apply_per_thread() {
    let _guard = lock();
    let mut server = Server::new();
    server.service().set_property("MaxSpawnables", shade_core::instance::Variant::Number(2.0)).unwrap();
    server.service().set_property("ThreadTimeout", shade_core::instance::Variant::Number(0.2)).unwrap();
    server.spawnable("Spin", "Spin", "while true do end");
    server.server_script("Busy", "print('busy start') while true do end");
    server.start();
    server.wait_for("busy start");
    server.pump_until("timeout error", Duration::from_secs(5), |server| server.errors().iter().any(|line| line.contains("Script timeout")));
    let timeout_source = server.lines().into_iter().find(|(level, _, message)| *level == OutputLevel::Error && message.contains("Script timeout")).and_then(|(_, source, _)| source);
    assert_eq!(timeout_source.as_deref(), Some("Server:Thread Busy"));
    server.service().set_property("ThreadTimeout", shade_core::instance::Variant::Number(0.0)).unwrap();
    server.run(
        r#"
local one = game:LaunchSpawnable("Spin")
local two = game:LaunchSpawnable("Spin")
print("third", pcall(game.LaunchSpawnable, game, "Spin"))
task.wait(0.3)
print("still running", one.Running, two.Running)
one:Stop()
two:Stop()
print("stopped", (one:Wait()), (two:Wait()))
print("missing", pcall(game.LaunchSpawnable, game, "Nobody"))
"#,
    );
    server.pump_until("limit", Duration::from_secs(10), |server| server.printed().iter().any(|line| line.starts_with("third false") && line.contains("MaxSpawnables 2")));
    server.wait_for("still running true true");
    server.wait_for("stopped false false");
    server.pump_until("missing", Duration::from_secs(5), |server| server.printed().iter().any(|line| line.starts_with("missing false") && line.contains("Nobody")));
}

#[test]
fn threads_stop_and_release_everything() {
    let _guard = lock();
    let runtimes = shade_core::memory::runtimes();
    let os_before = os_threads("shade-thread") + os_threads("shade-spawn");
    {
        let mut server = Server::new();
        let keep = server.server_script(
            "Keep",
            r#"
game:BindToClose(function()
    print("keep closing")
end)
print("keep up")
"#,
        );
        let doomed = server.server_script("Doomed", "print('doomed up') task.wait(60)");
        server.spawnable("Idle", "Idle", "game:GetService('MessagingService'):ReceiveAsync('Never')");
        server.start();
        server.wait_for("keep up");
        server.wait_for("doomed up");
        server.run("local spawned = game:LaunchSpawnable('Idle') print('spawned', spawned.Running)");
        server.wait_for("spawned true");
        assert_eq!(shade_core::scripting::threads::live_threads(), 3);
        server.pump_until("worker runtimes", Duration::from_secs(5), |_| shade_core::memory::runtimes() == runtimes + 4);
        if cfg!(target_os = "linux") {
            assert_eq!(os_threads("shade-thread") + os_threads("shade-spawn"), os_before + 3);
        }
        doomed.destroy().unwrap();
        server.pump_until("doomed thread to stop", Duration::from_secs(5), |_| shade_core::scripting::threads::live_threads() == 2);
        keep.set_enabled(false);
        server.pump_until("disabled thread to stop", Duration::from_secs(5), |_| shade_core::scripting::threads::live_threads() == 1);
        keep.set_enabled(true);
        server.pump_until("re-enabled thread", Duration::from_secs(5), |server| server.printed().iter().filter(|line| *line == "keep up").count() == 2);
        server.runtime().close(Duration::from_secs(2));
        server.wait_for("keep closing");
        server.runtime.take();
        assert_eq!(shade_core::scripting::threads::live_threads(), 0);
        assert_eq!(shade_core::memory::runtimes(), runtimes);
        if cfg!(target_os = "linux") {
            assert_eq!(os_threads("shade-thread") + os_threads("shade-spawn"), os_before);
        }
        assert!(server.errors().is_empty(), "{:?}", server.errors());
    }
}

#[test]
fn server_only_scripts_never_reach_clients() {
    let _guard = lock();
    let shared = game::new_shared_tree();
    let modules = game::get_service(&shared, "GameModuleService").unwrap();
    let thread = ServerScript::new();
    thread.set_parent(Some(&modules)).unwrap();
    let spawnable = SpawnableScript::new();
    spawnable.set_parent(Some(&modules)).unwrap();
    let scene = game::new_scene_game(None);
    let client = game::compose_client_game(&scene, &shared, &game::new_custom_tree(), None);
    assert!(!client.descendants().iter().any(|instance| instance.is_a("ServerScript") || instance.is_a("SpawnableScript")));
    let server = game::compose_server_game(&game::new_server_game(), &shared, &game::new_custom_tree(), None);
    assert_eq!(server.descendants().iter().filter(|instance| instance.is_a("ServerScript") || instance.is_a("SpawnableScript")).count(), 2);
    assert!(game::get_service(&server, "MessagingService").is_some());
    assert_eq!(shade_core::layout::class_for_file("Worker.Server.luau"), Some(("Worker", "ServerScript")));
    assert_eq!(shade_core::layout::class_for_file("Lobby.S.luau"), Some(("Lobby", "SpawnableScript")));
    assert_eq!(shade_core::layout::class_for_file("Worker.server.luau"), Some(("Worker.server", "ModuleScript")));
    assert!(shade_core::layout::is_server_only_file("scripts/Shared/Worker.Server.luau"));
    assert!(!shade_core::layout::is_server_only_file("scripts/Shared/Worker.luau"));
    assert_eq!(thread.instance().class_name(), "ServerScript");
}
