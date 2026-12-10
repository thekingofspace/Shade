use std::time::{Duration, Instant};

use shade_core::instance::{ClassHandle, DataModel, Instance, Variant};
use shade_core::output::{OutputLevel, OutputSink};
use shade_core::scene::SceneDirector;
use shade_core::scripting::run_api::FrameEvent;
use shade_core::scripting::{RuntimeConfig, ScriptRuntime};

const PROPS: &str = r#"
local Workspace = game:GetService("Workspace")
local COUNT = 2000
local parts, homes = {}, {}
for i = 1, COUNT do
	local p = Instance.new("Part")
	p.Anchored = true
	local home = CFrame.new(i, 2, 0)
	p.CFrame = home
	p.Parent = Workspace
	parts[i] = p
	homes[i] = home
end
local function measure(name, body)
	if ONLY ~= "" and ONLY ~= name then
		return
	end
	local best, total = math.huge, 0
	for round = 1, ROUNDS do
		local t0 = os.clock()
		body(round)
		local spent = os.clock() - t0
		best = math.min(best, spent)
		total += spent
	end
	print(string.format("%s best=%.3fms mean=%.3fms", name, best * 1000, total / ROUNDS * 1000))
end
local rot = CFrame.Angles(0, 0.1, 0)
measure("write_cframe", function(round)
	local r = CFrame.Angles(0, round * 0.01, 0)
	for i = 1, COUNT do
		parts[i].CFrame = homes[i] * r
	end
end)
measure("read_position", function()
	local sum = 0
	for i = 1, COUNT do
		sum += parts[i].Position.X
	end
end)
measure("read_size", function()
	local sum = 0
	for i = 1, COUNT do
		sum += parts[i].Size.Y
	end
end)
measure("read_anchored", function()
	local n = 0
	for i = 1, COUNT do
		if parts[i].Anchored then n += 1 end
	end
end)
measure("write_transparency", function(round)
	for i = 1, COUNT do
		parts[i].Transparency = (round % 2) * 0.5
	end
end)
measure("method_isa", function()
	local n = 0
	for i = 1, COUNT do
		if parts[i]:IsA("BasePart") then n += 1 end
	end
end)
measure("cframe_mul", function()
	for i = 1, COUNT do
		local _ = homes[i] * rot
	end
end)
measure("scene_a", function(round)
	local r = CFrame.Angles(0, round * 0.01, 0)
	local sum = 0
	for i = 1, COUNT do
		local p = parts[i]
		p.CFrame = homes[i] * r
		local pos = p.Position
		local size = p.Size
		sum += pos.X + size.Y
	end
end)
measure("churn", function()
	for i = 1, 200 do
		local p = Instance.new("Part")
		p.Anchored = true
		p.Size = Vector3.new(1, 1, 1)
		p.CFrame = homes[i]
		p.Parent = Workspace
		p:Destroy()
	end
end)
measure("attributes", function(round)
	for i = 1, COUNT do
		parts[i]:SetAttribute("Health", round)
		local _ = parts[i]:GetAttribute("Health")
	end
end)
measure("find_child", function()
	for i = 1, COUNT do
		local _ = Workspace:FindFirstChild("Part")
	end
end)
print("props done")
"#;

const WORKER: &str = r#"
local RunService = game:GetService("RunService")
local counter = 0
RunService.Heartbeat:BindAction("tick" .. script.Name, function(dt)
	counter += dt
end)
task.spawn(function()
	while true do
		task.wait()
		counter += 1
	end
end)
"#;

fn pump_until(runtime: &ScriptRuntime, output: &OutputSink, line: &str) {
    let deadline = Instant::now() + Duration::from_secs(600);
    while !output.snapshot().iter().any(|entry| entry.message == line) {
        let errors: Vec<String> = output.snapshot().into_iter().filter(|entry| entry.level == OutputLevel::Error).map(|entry| entry.message).collect();
        assert!(errors.is_empty(), "{errors:#?}");
        assert!(Instant::now() < deadline);
        runtime.step();
    }
}

fn percentile(samples: &mut [f64], fraction: f64) -> f64 {
    samples.sort_by(|a, b| a.partial_cmp(b).unwrap());
    samples[((samples.len() as f64 - 1.0) * fraction) as usize]
}

fn main() {
    let mode = std::env::args().nth(1).unwrap_or_else(|| String::from("all"));
    let root = std::env::temp_dir().join(format!("shade-script-bench-{}", std::process::id()));
    std::fs::create_dir_all(root.join("scripts")).unwrap();
    std::fs::write(root.join("scripts/Worker.luau"), WORKER).unwrap();
    let output = OutputSink::new();
    let game = DataModel::new(None);
    let runtime = ScriptRuntime::new(game.instance().clone(), RuntimeConfig::new(root.clone(), output.clone(), SceneDirector::default())).unwrap();
    runtime.scheduler().set_execution_budget(Duration::from_secs(600));
    if mode == "all" || mode == "props" {
        let only = std::env::var("BENCH_ONLY").unwrap_or_default();
        let rounds = std::env::var("BENCH_ROUNDS").ok().and_then(|rounds| rounds.parse::<u32>().ok()).unwrap_or(40);
        runtime.execute("Props", &format!("local ONLY = {only:?}\nlocal ROUNDS = {rounds}\n{PROPS}")).unwrap();
        pump_until(&runtime, &output, "props done");
        for entry in output.snapshot() {
            if entry.message.contains("best=") {
                println!("{}", entry.message);
            }
        }
    }
    if mode == "all" || mode == "scripts" {
        let service = game.script_service().unwrap().instance().clone();
        for index in 0..500 {
            let script = Instance::new("Script").unwrap();
            script.set_property("Name", Variant::String(format!("Worker{index}"))).unwrap();
            script.set_property("SourcePath", Variant::String(String::from("scripts/Worker.luau"))).unwrap();
            script.set_parent(Some(&service)).unwrap();
            runtime.run_script(&script);
        }
        for _ in 0..30 {
            runtime.fire_frame_event(FrameEvent::Heartbeat, 1.0 / 60.0);
            runtime.step();
        }
        let mut frames = Vec::new();
        let count = std::env::var("BENCH_FRAMES").ok().and_then(|count| count.parse::<u32>().ok()).unwrap_or(600);
        for _ in 0..count {
            let started = Instant::now();
            runtime.fire_frame_event(FrameEvent::Heartbeat, 1.0 / 60.0);
            runtime.step();
            frames.push(started.elapsed().as_secs_f64() * 1000.0);
        }
        let errors: Vec<String> = output.snapshot().into_iter().filter(|entry| entry.level == OutputLevel::Error).map(|entry| entry.message).collect();
        assert!(errors.is_empty(), "{errors:#?}");
        let p10 = percentile(&mut frames, 0.1);
        let median = percentile(&mut frames, 0.5);
        println!("scripts_frame p10={p10:.3}ms median={median:.3}ms");
    }
    let _ = std::fs::remove_dir_all(&root);
}
