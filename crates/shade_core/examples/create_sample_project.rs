use std::path::PathBuf;

use shade_core::datatypes::{Color3, Vector3};
use shade_core::enums::PartShape;
use shade_core::enums::NormalId;
use shade_core::instance::{
    Atmosphere, ClassHandle, Clouds, DataModel, Folder, Instance, LightManager, Material, ModuleScript, Part, PartLight, PointLight,
    PostProcessing, Script, SpotLight, TimeOfDay, Weld, game,
};
use shade_core::project::Project;
use shade_core::shading::{Endpoint, NodeValue, ShaderGraph};

const MAIN: &str = r#"local Greeter = require(game:GetService("GameModuleService").Greeter)
local Workspace = game:GetService("Workspace")
local RunService = game:GetService("RunService")
local network = game:GetService("NetworkingService")
local camera = Workspace.CurrentCamera

print(Greeter.greet(script.Name))

local chat = network:CreateStream({ Name = "Chat", Mode = "Bidirectional", BufferSize = 4096 })
chat.OnData:BindAction("print", function(message)
	print("Server says:", message)
end)
chat:Write({ text = "Hello server!", position = camera.Position })
chat:Flush()

local spawned = Instance.new("Folder")
spawned.Name = "Spawned"
spawned.Destroying:BindAction("log", function()
	print("Spawned folder destroyed")
end)
spawned.Parent = Workspace

task.delay(2, function()
	spawned:Destroy()
end)

local dummy = Workspace:WaitForChild("Dummy")
local animator = dummy:WaitForChild("AnimationController"):WaitForChild("Animator")
local wave = animator:LoadAnimation(dummy:WaitForChild("Wave"))
local greeted = false
wave:GetMarkerReachedSignal("Wave"):BindAction("greet", function(hand)
	if not greeted then
		greeted = true
		print(`Dummy waved with the {hand} hand`)
	end
end)
wave:Play()

local elapsed = task.wait(1)
print(`Waited {math.floor(elapsed * 10) / 10}s, camera is {camera.CameraType.Name}`)
"#;

const GREETER: &str = r#"local Greeter = {}

function Greeter.greet(name: string): string
	return `Hello from {name}!`
end

return Greeter
"#;

const SERVER: &str = r#"local network = game:GetService("NetworkingService")
local chat = network:CreateStream({ Name = "Chat", Mode = "Bidirectional", BufferSize = 4096 })

local function welcome(client)
	print("Client joined:", client.Id)
end

network.ClientConnected:BindAction("join", welcome)
for _, client in network:GetClients() do
	welcome(client)
end

chat.OnData:BindAction("echo", function(data, client)
	print(`Client {client.Id} says {data.text} from {data.position}`)
	chat:WriteTo(client, `Welcome, client {client.Id}!`)
end)

print("Server ready")
"#;

fn link(graph: &mut ShaderGraph, from: u32, out: &str, to: u32, input: &str) {
    graph.connect(Endpoint { node: from, port: out.into() }, Endpoint { node: to, port: input.into() });
}

fn lava_graph() -> ShaderGraph {
    let mut graph = ShaderGraph::new();
    let output = graph.nodes[0].id;
    graph.set_value(output, "Roughness", NodeValue::Number(0.85));
    let scroll = graph.add_node("ScrollUV", [-900.0, -40.0]);
    graph.set_value(scroll, "Speed", NodeValue::Vector(vec![0.02, 0.015]));
    let noise = graph.add_node("Noise", [-700.0, -40.0]);
    graph.set_value(noise, "Scale", NodeValue::Number(5.0));
    graph.set_value(noise, "Octaves", NodeValue::Number(5.0));
    link(&mut graph, scroll, "UV", noise, "UV");
    let cells = graph.add_node("Voronoi", [-900.0, 200.0]);
    graph.set_value(cells, "Scale", NodeValue::Number(4.0));
    let edges = graph.add_node("Smoothstep", [-700.0, 200.0]);
    graph.set_value(edges, "Low", NodeValue::Number(0.0));
    graph.set_value(edges, "High", NodeValue::Number(0.09));
    link(&mut graph, cells, "Edge", edges, "In");
    let cracks = graph.add_node("OneMinus", [-520.0, 200.0]);
    link(&mut graph, edges, "Out", cracks, "In");
    let heat = graph.add_node("Multiply", [-340.0, 120.0]);
    link(&mut graph, cracks, "Out", heat, "A");
    link(&mut graph, noise, "Value", heat, "B");
    let time = graph.add_node("Time", [-700.0, 400.0]);
    let pulse = graph.add_node("Remap", [-520.0, 400.0]);
    link(&mut graph, time, "Sine", pulse, "In");
    graph.set_value(pulse, "InMin", NodeValue::Number(-1.0));
    graph.set_value(pulse, "OutMin", NodeValue::Number(1.2));
    graph.set_value(pulse, "OutMax", NodeValue::Number(2.4));
    let strength = graph.add_node("Multiply", [-160.0, 260.0]);
    link(&mut graph, heat, "Out", strength, "A");
    link(&mut graph, pulse, "Out", strength, "B");
    let glow = graph.add_node("Gradient", [-340.0, -120.0]);
    graph.set_value(glow, "From", NodeValue::Vector(vec![1.0, 0.16, 0.0]));
    graph.set_value(glow, "To", NodeValue::Vector(vec![1.0, 0.5, 0.04]));
    link(&mut graph, noise, "Value", glow, "T");
    let emissive = graph.add_node("Multiply", [80.0, 120.0]);
    link(&mut graph, glow, "Color", emissive, "A");
    link(&mut graph, strength, "Out", emissive, "B");
    link(&mut graph, emissive, "Out", output, "Emissive");
    let rock = graph.add_node("Gradient", [80.0, -120.0]);
    graph.set_value(rock, "From", NodeValue::Vector(vec![0.05, 0.04, 0.035]));
    graph.set_value(rock, "To", NodeValue::Vector(vec![0.3, 0.07, 0.02]));
    link(&mut graph, heat, "Out", rock, "T");
    link(&mut graph, rock, "Color", output, "BaseColor");
    graph
}

fn hologram_graph() -> ShaderGraph {
    let mut graph = ShaderGraph::new();
    graph.nodes.clear();
    let output = graph.add_node("UnlitOutput", [420.0, 120.0]);
    let fresnel = graph.add_node("Fresnel", [-600.0, -60.0]);
    graph.set_value(fresnel, "Power", NodeValue::Number(2.0));
    let position = graph.add_node("WorldPosition", [-900.0, 200.0]);
    let split = graph.add_node("Split", [-720.0, 200.0]);
    link(&mut graph, position, "Position", split, "In");
    let time = graph.add_node("Time", [-720.0, 360.0]);
    let lines = graph.add_node("Multiply", [-540.0, 200.0]);
    link(&mut graph, split, "G", lines, "A");
    graph.set_value(lines, "B", NodeValue::Number(6.0));
    let moving = graph.add_node("Subtract", [-380.0, 240.0]);
    link(&mut graph, lines, "Out", moving, "A");
    link(&mut graph, time, "Time", moving, "B");
    let wrap = graph.add_node("Fraction", [-220.0, 240.0]);
    link(&mut graph, moving, "Out", wrap, "In");
    let scan = graph.add_node("Step", [-60.0, 240.0]);
    graph.set_value(scan, "Edge", NodeValue::Number(0.75));
    link(&mut graph, wrap, "Out", scan, "In");
    let tint = graph.add_node("Color", [-380.0, -220.0]);
    graph.set_value(tint, "Value", NodeValue::Vector(vec![0.25, 0.85, 1.0, 1.0]));
    let rim = graph.add_node("Remap", [-380.0, -60.0]);
    link(&mut graph, fresnel, "Value", rim, "In");
    graph.set_value(rim, "OutMin", NodeValue::Number(0.6));
    graph.set_value(rim, "OutMax", NodeValue::Number(3.0));
    let color = graph.add_node("Multiply", [-120.0, -140.0]);
    link(&mut graph, tint, "RGB", color, "A");
    link(&mut graph, rim, "Out", color, "B");
    link(&mut graph, color, "Out", output, "Color");
    let glow = graph.add_node("Multiply", [-60.0, 80.0]);
    link(&mut graph, scan, "Out", glow, "A");
    graph.set_value(glow, "B", NodeValue::Number(0.25));
    let alpha = graph.add_node("Add", [120.0, 40.0]);
    link(&mut graph, fresnel, "Value", alpha, "A");
    link(&mut graph, glow, "Out", alpha, "B");
    let visible = graph.add_node("Add", [260.0, 40.0]);
    link(&mut graph, alpha, "Out", visible, "A");
    graph.set_value(visible, "B", NodeValue::Number(0.12));
    link(&mut graph, visible, "Out", output, "Alpha");
    graph
}

fn build_dummy(workspace: &Instance, project: &Project) {
    use shade_core::animation::{AnimationData, AnimationEvent, EasingDirection, EasingStyle, EventValue, Key, Pose};
    use shade_core::datatypes::CFrame;
    use shade_core::instance::{Bone, Model, Variant};

    let base = CFrame::from_euler_angles_yxz(0.0, std::f32::consts::PI, 0.0).with_position(Vector3::new(12.0, 0.0, 8.0));
    let model = Model::new();
    model.set_name("Dummy").unwrap();
    model.set_parent(Some(workspace)).unwrap();
    let part = |name: &str, size: Vector3, local: Vector3, color: Color3, parent: &Instance| {
        let part = Part::new();
        part.set_name(name).unwrap();
        part.set_size(size);
        part.set_cframe(base * CFrame::new(local));
        part.set_color(color);
        part.set_anchored(true);
        part.set_parent(Some(parent)).unwrap();
        part
    };
    let bone = |name: &str, offset: Vector3, parent: &Instance| {
        let bone = Bone::new();
        bone.set_name(name).unwrap();
        bone.update(|state| state.cframe = CFrame::new(offset));
        bone.set_parent(Some(parent)).unwrap();
        bone
    };
    let skin = Color3::from_rgb(232.0, 190.0, 150.0);
    let shirt = Color3::from_rgb(60.0, 120.0, 200.0);
    let pants = Color3::from_rgb(58.0, 60.0, 82.0);
    let root = part("RootPart", Vector3::new(2.0, 2.0, 1.0), Vector3::new(0.0, 3.0, 0.0), Color3::WHITE, model.instance());
    root.set_property("Transparency", Variant::Number(1.0)).unwrap();
    root.set_property("CanCollide", Variant::Bool(false)).unwrap();
    model.set_property("PrimaryPart", Variant::Instance(Some(root.instance().clone()))).unwrap();
    let torso_bone = bone("Torso", Vector3::ZERO, root.instance());
    part("Torso", Vector3::new(2.0, 2.0, 1.0), Vector3::new(0.0, 3.0, 0.0), shirt, torso_bone.instance());
    let neck = bone("Neck", Vector3::new(0.0, 1.0, 0.0), torso_bone.instance());
    part("Head", Vector3::new(2.0, 1.0, 1.0), Vector3::new(0.0, 4.5, 0.0), skin, neck.instance());
    for (side, x) in [("Right", 1.0f32), ("Left", -1.0)] {
        let shoulder = bone(&format!("{side}Shoulder"), Vector3::new(1.5 * x, 1.0, 0.0), torso_bone.instance());
        part(&format!("{side}Arm"), Vector3::new(1.0, 2.0, 1.0), Vector3::new(1.5 * x, 3.0, 0.0), skin, shoulder.instance());
        let hip = bone(&format!("{side}Hip"), Vector3::new(0.5 * x, -1.0, 0.0), torso_bone.instance());
        part(&format!("{side}Leg"), Vector3::new(1.0, 2.0, 1.0), Vector3::new(0.5 * x, 1.0, 0.0), pants, hip.instance());
    }
    let right_arm = model.instance().find_first_child("RightArm", true).and_then(|arm| arm.cast::<shade_core::instance::BasePart>()).unwrap();
    let sword = Part::new();
    sword.set_name("Sword").unwrap();
    sword.set_size(Vector3::new(0.3, 0.3, 3.0));
    sword.set_color(Color3::from_rgb(190.0, 195.0, 205.0));
    sword.set_property("CanCollide", Variant::Bool(false)).unwrap();
    sword.set_parent(Some(model.instance())).unwrap();
    let grip = Weld::new();
    grip.set_name("Grip").unwrap();
    grip.attach(&right_arm, &sword);
    grip.update_state(|state: &mut shade_core::instance::parts::WeldState| state.c0 = CFrame::new(Vector3::new(0.0, -1.0, -1.2)));
    grip.set_parent(Some(sword.instance())).unwrap();
    if let Some((part, target)) = grip.solve() {
        part.set_cframe(target);
    }

    let controller = Instance::new("AnimationController").unwrap();
    controller.set_parent(Some(model.instance())).unwrap();
    Instance::new("Animator").unwrap().set_parent(Some(&controller)).unwrap();
    let animation = Instance::new("Animation").unwrap();
    animation.set_name("Wave").unwrap();
    animation.set_property("AnimationId", Variant::String(String::from("animations/Wave.shadanim"))).unwrap();
    animation.set_parent(Some(model.instance())).unwrap();

    let mut data = AnimationData { name: String::from("Wave"), length: 1.6, looped: true, ..AnimationData::default() };
    let rotation = |x: f32, y: f32, z: f32| Pose {
        rotation: bevy::math::Quat::from_euler(bevy::math::EulerRot::XYZ, x.to_radians(), y.to_radians(), z.to_radians()),
        ..Pose::default()
    };
    let keys: [(&str, &[(f32, [f32; 3])]); 3] = [
        ("RightShoulder", &[(0.0, [0.0, 0.0, 0.0]), (0.4, [0.0, 0.0, 150.0]), (0.8, [0.0, 0.0, 120.0]), (1.2, [0.0, 0.0, 150.0]), (1.6, [0.0, 0.0, 0.0])]),
        ("Neck", &[(0.0, [0.0, 0.0, 0.0]), (0.8, [0.0, 0.0, -8.0]), (1.6, [0.0, 0.0, 0.0])]),
        ("Torso", &[(0.0, [0.0, 0.0, 0.0]), (0.8, [0.0, 6.0, 0.0]), (1.6, [0.0, 0.0, 0.0])]),
    ];
    for (target, frames) in keys {
        let track = data.track_mut(target);
        for (time, [x, y, z]) in frames {
            let mut key = Key::new(*time, &rotation(*x, *y, *z));
            key.easing.style = EasingStyle::Sine;
            key.easing.direction = EasingDirection::InOut;
            track.keys.push(key);
        }
    }
    let mut values = std::collections::BTreeMap::new();
    values.insert(String::from("hand"), EventValue::Text(String::from("Right")));
    data.events.push(AnimationEvent { time: 0.8, name: String::from("Wave"), values });
    let folder = project.assets_dir().join("animations");
    std::fs::create_dir_all(&folder).expect("create animation folder");
    std::fs::write(folder.join("Wave.shadanim"), data.to_json()).expect("write wave animation");
}

fn main() {
    let root = std::env::args().nth(1).map(PathBuf::from).unwrap_or_else(|| PathBuf::from("examples/SampleProject"));
    let project = Project::create(&root, "SampleProject").expect("create project");
    for (path, contents) in [
        ("scripts/Main/Main.luau", MAIN),
        ("scripts/Shared/Greeter.luau", GREETER),
        ("scripts/Server/Server.luau", SERVER),
    ] {
        let path = project.resolve(path);
        std::fs::create_dir_all(path.parent().expect("script folder")).expect("create script folder");
        std::fs::write(path, contents).expect("write script");
    }

    let game = DataModel::wrap_unchecked(game::new_scene_game(None));
    let level = Folder::new();
    level.set_name("Level").unwrap();
    level.set_parent(Some(game.workspace().unwrap().instance())).unwrap();
    let add_part = |name: &str, shape: PartShape, size: Vector3, position: Vector3, color: Color3, anchored: bool, parent: &Instance| {
        let part = Part::new();
        part.set_name(name).unwrap();
        part.set_shape(shape);
        part.set_size(size);
        part.set_position(position);
        part.set_color(color);
        part.set_anchored(anchored);
        part.set_parent(Some(parent)).unwrap();
        part
    };
    add_part("Baseplate", PartShape::Block, Vector3::new(512.0, 1.0, 512.0), Vector3::new(0.0, -0.5, 0.0), Color3::from_rgb(91.0, 154.0, 76.0), true, level.instance())
        .set_locked(true);
    let metal = Material::new();
    metal.set_name("BrushedMetal").unwrap();
    metal.update(|state| {
        state.color = Color3::from_rgb(200.0, 205.0, 215.0);
        state.metalness = 0.9;
        state.roughness = 0.35;
    });
    metal.set_parent(Some(level.instance())).unwrap();
    let crate_part = add_part("MetalCrate", PartShape::Block, Vector3::new(3.0, 3.0, 3.0), Vector3::new(-6.0, 14.0, 0.0), Color3::WHITE, false, level.instance());
    crate_part.set_material(Some(&metal));
    add_part("Ball", PartShape::Ball, Vector3::new(2.5, 2.5, 2.5), Vector3::new(0.0, 18.0, 2.0), Color3::from_rgb(196.0, 40.0, 28.0), false, level.instance());
    add_part("Ramp", PartShape::Wedge, Vector3::new(4.0, 3.0, 6.0), Vector3::new(6.0, 1.5, -4.0), Color3::from_rgb(245.0, 205.0, 48.0), true, level.instance());
    let left = add_part("WeldedLeft", PartShape::Cylinder, Vector3::new(4.0, 2.0, 2.0), Vector3::new(8.0, 10.0, 4.0), Color3::from_rgb(13.0, 105.0, 172.0), false, level.instance());
    let right = add_part("WeldedRight", PartShape::Block, Vector3::new(2.0, 2.0, 2.0), Vector3::new(11.0, 10.0, 4.0), Color3::from_rgb(218.0, 133.0, 65.0), false, level.instance());
    let weld = Weld::new();
    weld.attach(&left, &right);
    weld.set_parent(Some(left.instance())).unwrap();
    add_part("Spinner", PartShape::Block, Vector3::new(6.0, 0.5, 1.0), Vector3::new(0.0, 3.0, -8.0), Color3::from_rgb(162.0, 92.0, 214.0), true, level.instance());
    let pole = add_part("LampPost", PartShape::Cylinder, Vector3::new(8.0, 0.6, 0.6), Vector3::new(-12.0, 4.0, -6.0), Color3::from_rgb(40.0, 42.0, 48.0), true, level.instance());
    pole.set_cframe(shade_core::datatypes::CFrame::from_euler_angles_yxz(0.0, 0.0, std::f32::consts::FRAC_PI_2).with_position(Vector3::new(-12.0, 4.0, -6.0)));
    let lamp = add_part("Lamp", PartShape::Ball, Vector3::new(1.6, 1.6, 1.6), Vector3::new(-12.0, 8.6, -6.0), Color3::from_rgb(255.0, 214.0, 150.0), true, level.instance());
    let glow = PartLight::new();
    glow.update(|state| {
        state.color = Color3::from_rgb(255.0, 196.0, 120.0);
        state.brightness = 2.0;
        state.range = 24.0;
        state.cast_shadow = true;
    });
    glow.set_parent(Some(lamp.instance())).unwrap();
    let spot_holder = add_part("Spotlight", PartShape::Block, Vector3::new(1.0, 1.0, 1.0), Vector3::new(8.0, 9.0, -10.0), Color3::from_rgb(30.0, 30.0, 34.0), true, level.instance());
    let spot = SpotLight::new();
    spot.update(|state| {
        state.color = Color3::from_rgb(120.0, 190.0, 255.0);
        state.brightness = 4.0;
        state.range = 30.0;
        state.angle = 60.0;
        state.face = NormalId::Bottom;
        state.cast_shadow = true;
    });
    spot.set_parent(Some(spot_holder.instance())).unwrap();
    let ball_light = PointLight::new();
    ball_light.update(|state| {
        state.color = Color3::from_rgb(255.0, 80.0, 60.0);
        state.brightness = 0.6;
        state.range = 10.0;
    });
    ball_light.set_parent(level.instance().find_first_child("Ball", false).as_ref()).unwrap();

    let shader_folder = project.assets_dir().join("shaders");
    std::fs::create_dir_all(&shader_folder).expect("create shader folder");
    std::fs::write(shader_folder.join("Lava.shad"), lava_graph().to_json()).expect("write lava shader");
    std::fs::write(shader_folder.join("Hologram.shad"), hologram_graph().to_json()).expect("write hologram shader");
    std::fs::write(
        shader_folder.join("Ripple.shadcode"),
        r#"fn surface(input: ShadeInput) -> ShadeOutput {
    var out = shade_output(input);
    let center = input.uv - vec2<f32>(0.5);
    let wave = sin(length(center) * 40.0 - input.time * 4.0);
    let rings = smoothstep(0.6, 1.0, wave);
    out.color = mix(vec3<f32>(0.05, 0.12, 0.3), vec3<f32>(0.3, 0.8, 1.0), rings);
    out.emissive = vec3<f32>(0.2, 0.6, 1.0) * rings * 1.5;
    out.roughness = 0.2;
    return out;
}
"#,
    )
    .expect("write ripple shader");
    let ripple = Material::new();
    ripple.set_name("Ripple").unwrap();
    ripple.update(|state| state.shader = String::from("shaders/Ripple.shadcode"));
    ripple.set_parent(Some(level.instance())).unwrap();
    let pad = add_part("RipplePad", PartShape::Block, Vector3::new(6.0, 0.3, 6.0), Vector3::new(-2.0, 0.15, 8.0), Color3::WHITE, true, level.instance());
    pad.set_material(Some(&ripple));
    let lava = Material::new();
    lava.set_name("Lava").unwrap();
    lava.update(|state| state.shader = String::from("shaders/Lava.shad"));
    lava.set_parent(Some(level.instance())).unwrap();
    let pool = add_part("LavaPool", PartShape::Block, Vector3::new(10.0, 0.4, 7.0), Vector3::new(-7.0, 0.2, 2.0), Color3::WHITE, true, level.instance());
    pool.set_material(Some(&lava));
    let hologram = Material::new();
    hologram.set_name("Hologram").unwrap();
    hologram.update(|state| state.shader = String::from("shaders/Hologram.shad"));
    hologram.set_parent(Some(level.instance())).unwrap();
    let orb = add_part("HologramOrb", PartShape::Ball, Vector3::new(3.0, 3.0, 3.0), Vector3::new(5.0, 3.0, 3.0), Color3::WHITE, true, level.instance());
    orb.set_material(Some(&hologram));
    orb.set_property("CastShadow", shade_core::instance::Variant::Bool(false)).unwrap();

    let crate_highlight = shade_core::instance::Highlight::new();
    crate_highlight.set_parent(level.instance().find_first_child("MetalCrate", false).as_ref()).unwrap();
    let post_highlight = shade_core::instance::Highlight::new();
    post_highlight.update(|state| {
        state.fill_transparency = 1.0;
        state.outline_color = Color3::from_rgb(255.0, 210.0, 60.0);
        state.depth_mode = shade_core::enums::HighlightDepthMode::Occluded;
    });
    post_highlight.set_parent(level.instance().find_first_child("LampPost", false).as_ref()).unwrap();

    build_dummy(game.workspace().unwrap().instance(), &project);

    let lighting = game.lighting().unwrap();
    let skybox = lighting.skybox().unwrap();
    let clock = TimeOfDay::new();
    clock.update(|state| state.clock_time = 16.8);
    clock.set_parent(Some(skybox.instance())).unwrap();
    Clouds::new().set_parent(Some(skybox.instance())).unwrap();
    Atmosphere::new().set_parent(Some(skybox.instance())).unwrap();
    let post = PostProcessing::new();
    post.update(|state| {
        state.saturation = 0.1;
        state.contrast = 0.05;
        state.vignette = 0.25;
    });
    post.set_parent(Some(lighting.instance())).unwrap();
    LightManager::new().set_parent(Some(lighting.instance())).unwrap();

    let main = Script::new();
    main.set_name("Main").unwrap();
    main.set_source_path("scripts/Main/Main.luau");
    main.set_parent(Some(game.script_service().unwrap().instance())).unwrap();
    let greeter = ModuleScript::new();
    greeter.set_name("Greeter").unwrap();
    greeter.set_source_path("scripts/Shared/Greeter.luau");
    let shared = game::new_shared_tree();
    greeter.set_parent(shared.find_first_child_of_class("GameModuleService").as_ref()).unwrap();
    project.write_shared(&shared).expect("write shared modules");
    project.write_scene("Main", &game).expect("write Main scene");
    project.create_scene("Lobby").ok();

    let server = DataModel::wrap_unchecked(game::new_server_game());
    let server_script = Script::new();
    server_script.set_name("Server").unwrap();
    server_script.set_source_path("scripts/Server/Server.luau");
    server_script.set_parent(Some(server.server_script_service().unwrap().instance())).unwrap();
    project.write_server(server.instance()).expect("write server");
    shade_core::typedefs::write_to(project.root()).expect("write types");
    println!("Created sample project at {}", project.root().display());
}
