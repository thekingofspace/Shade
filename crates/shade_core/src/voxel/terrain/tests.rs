use std::sync::Arc;

use bevy::math::{IVec3, Vec3};

use super::compile::compile;
use super::eval::{ParamValue, PlanInstance, Space, evaluate_points};
use super::generate::{self, GeneratorRuntime, Settings};
use super::graph::{NodeValue, TerrainGraph};
use super::nodes::{NODES, PinDefault, PinType};
use super::templates;
use crate::voxel::field::{BLOCK, VoxelField, new_shared};

fn instance(graph: &TerrainGraph, seed: i32) -> PlanInstance {
    let plan = Arc::new(compile(graph).unwrap_or_else(|error| panic!("compiles: {}", error.message)));
    PlanInstance::new(plan, seed, &[], Space::default(), |_| None)
}

fn density_at(graph: &TerrainGraph, points: &[Vec3]) -> Vec<f32> {
    let instance = instance(graph, 1);
    let results = evaluate_points(&instance, &instance.plan.terrain_program, points);
    (0..points.len()).map(|index| results.get(&instance, instance.plan.density.unwrap(), index)).collect()
}

fn single(kind: &str, values: &[(&str, NodeValue)], output: &str) -> TerrainGraph {
    let mut graph = TerrainGraph::empty();
    let node = graph.add_node(kind, [0.0, 0.0]);
    for (key, value) in values {
        graph.set_value(node, key, value.clone());
    }
    let out = graph.add_node("Terrain Output", [300.0, 0.0]);
    graph.connect(node, output, out, "Density");
    graph
}

fn n(value: f32) -> NodeValue {
    NodeValue::Number(value)
}

fn v(value: [f32; 3]) -> NodeValue {
    NodeValue::Vector(value.to_vec())
}

#[test]
fn graphs_round_trip_through_json() {
    for name in ["Blank", "Rolling Hills", "Island", "Mountains"] {
        let graph = templates::template(name);
        let json = graph.to_json();
        let parsed = TerrainGraph::parse(json.as_bytes()).expect("parses");
        assert_eq!(parsed, graph, "{name} survives a round trip");
        assert!(compile(&parsed).is_ok(), "{name} compiles: {:?}", compile(&parsed).err());
    }
    let newer = r#"{"format": 99, "nodes": [], "links": []}"#;
    assert!(TerrainGraph::parse(newer.as_bytes()).unwrap_err().contains("newer"));
}

#[test]
fn compile_errors_name_the_node() {
    let missing = TerrainGraph::empty();
    assert!(compile(&missing).unwrap_err().message.contains("Terrain Output"));

    let mut cycle = TerrainGraph::empty();
    let a = cycle.add_node("Add", [0.0, 0.0]);
    let b = cycle.add_node("Multiply", [0.0, 0.0]);
    let out = cycle.add_node("Terrain Output", [0.0, 0.0]);
    cycle.connect(a, "Result", b, "A");
    cycle.connect(b, "Result", a, "A");
    cycle.connect(b, "Result", out, "Density");
    let error = compile(&cycle).unwrap_err();
    assert!(error.message.contains("feeds back"), "{}", error.message);
    assert!(error.node == Some(a) || error.node == Some(b));

    let mut mismatch = TerrainGraph::empty();
    let material = mismatch.add_node("Material", [0.0, 0.0]);
    let out = mismatch.add_node("Terrain Output", [0.0, 0.0]);
    mismatch.connect(material, "Material", out, "Density");
    let error = compile(&mismatch).unwrap_err();
    assert_eq!(error.node, Some(out));
    assert!(error.message.contains("Terrain Output (#2)") && error.message.contains("Material (#1)"), "{}", error.message);

    let mut vector = TerrainGraph::empty();
    let position = vector.add_node("Position", [0.0, 0.0]);
    let add = vector.add_node("Add", [0.0, 0.0]);
    let out = vector.add_node("Terrain Output", [0.0, 0.0]);
    vector.connect(position, "Position", add, "A");
    vector.connect(add, "Result", out, "Density");
    let error = compile(&vector).unwrap_err();
    assert!(error.message.contains("Vector") && error.node == Some(out), "{}", error.message);

    let mut varying = TerrainGraph::empty();
    let noise = varying.add_node("Perlin Noise", [0.0, 0.0]);
    let wave = varying.add_node("Wave Layer", [0.0, 0.0]);
    let ocean = varying.add_node("Ocean", [0.0, 0.0]);
    let out = varying.add_node("Terrain Output", [0.0, 0.0]);
    varying.connect(noise, "Value", wave, "Amplitude");
    varying.connect(wave, "Waves", ocean, "Waves");
    varying.connect(ocean, "Water", out, "Water");
    let error = compile(&varying).unwrap_err();
    assert_eq!(error.node, Some(wave));
    assert!(error.message.contains("Amplitude"), "{}", error.message);

    let mut unknown = TerrainGraph::empty();
    unknown.add_node("Teleporter", [0.0, 0.0]);
    assert!(compile(&unknown).unwrap_err().message.contains("Unknown terrain node Teleporter"));

    let mut three_dimensional = TerrainGraph::empty();
    let noise = three_dimensional.add_node("Perlin Noise", [0.0, 0.0]);
    three_dimensional.set_value(noise, "Dimensions", NodeValue::Text(String::from("3D")));
    let erosion = three_dimensional.add_node("Thermal Erosion", [0.0, 0.0]);
    let out = three_dimensional.add_node("Terrain Output", [0.0, 0.0]);
    three_dimensional.connect(noise, "Value", erosion, "Height");
    three_dimensional.connect(erosion, "Height", out, "Density");
    let error = compile(&three_dimensional).unwrap_err();
    assert_eq!(error.node, Some(erosion));
    assert!(error.message.contains("2D"), "{}", error.message);
}

#[test]
fn every_node_compiles_with_defaults() {
    for spec in NODES {
        if spec.name == "Terrain Output" {
            continue;
        }
        let mut graph = TerrainGraph::empty();
        let node = graph.add_node(spec.name, [0.0, 0.0]);
        let out = graph.add_node("Terrain Output", [0.0, 0.0]);
        for input in spec.inputs {
            if input.default == PinDefault::None {
                let source = match input.ty {
                    PinType::Material => Some(("Material", "Material")),
                    PinType::Water => Some(("Ocean", "Water")),
                    PinType::Waves => Some(("Wave Layer", "Waves")),
                    PinType::Look => Some(("Water Look", "Look")),
                    PinType::Grass => Some(("Grass", "Grass")),
                    _ => None,
                };
                if let Some((kind, port)) = source {
                    let feeder = graph.add_node(kind, [0.0, 0.0]);
                    graph.connect(feeder, port, node, input.name);
                }
            }
        }
        if let Some(output) = spec.outputs.first() {
            let pin = match output.ty {
                PinType::Material => "Material",
                PinType::Water => "Water",
                PinType::Grass => "Grass1",
                PinType::Number | PinType::Any => "Density",
                _ => "",
            };
            if !pin.is_empty() {
                graph.connect(node, output.name, out, pin);
            } else if output.ty == PinType::Vector || output.ty == PinType::Color {
                let length = graph.add_node("Length", [0.0, 0.0]);
                graph.connect(node, output.name, length, "Vector");
                graph.connect(length, "Result", out, "Density");
            } else if output.ty == PinType::Waves {
                let ocean = graph.add_node("Ocean", [0.0, 0.0]);
                graph.connect(node, output.name, ocean, "Waves");
                graph.connect(ocean, "Water", out, "Water");
            } else if output.ty == PinType::Look {
                let ocean = graph.add_node("Ocean", [0.0, 0.0]);
                graph.connect(node, output.name, ocean, "Look");
                graph.connect(ocean, "Water", out, "Water");
            }
        }
        let instance = instance(&graph, 3);
        let points: Vec<Vec3> = (0..64).map(|index| Vec3::new(index as f32 * 3.7 - 90.0, (index % 9) as f32 * 4.0 - 16.0, index as f32 * -2.3 + 40.0)).collect();
        let results = evaluate_points(&instance, &instance.plan.terrain_program, &points);
        for index in 0..points.len() {
            let value = results.get(&instance, instance.plan.density.unwrap(), index);
            assert!(!value.is_nan(), "{} gives NaN", spec.name);
        }
    }
}

#[test]
fn math_and_shape_nodes_hit_known_values() {
    let mut graph = TerrainGraph::empty();
    let a = graph.add_node("Constant", [0.0, 0.0]);
    graph.set_value(a, "Value", n(3.0));
    let b = graph.add_node("Constant", [0.0, 0.0]);
    graph.set_value(b, "Value", n(4.0));
    let add = graph.add_node("Add", [0.0, 0.0]);
    graph.connect(a, "Value", add, "A");
    graph.connect(b, "Value", add, "B");
    let out = graph.add_node("Terrain Output", [0.0, 0.0]);
    graph.connect(add, "Result", out, "Density");
    assert_eq!(density_at(&graph, &[Vec3::ZERO])[0], 7.0);
    let plan = compile(&graph).unwrap();
    assert!(plan.terrain_program.is_empty(), "constants fold away");

    let field = single("Heightfield", &[("Height", n(5.0))], "Shape");
    let values = density_at(&field, &[Vec3::new(0.0, 8.0, 0.0), Vec3::new(3.0, 2.0, -9.0)]);
    assert_eq!(values, vec![3.0, -3.0]);

    let sphere = single("Sphere", &[("Radius", n(10.0)), ("Center", v([1.0, 2.0, 3.0]))], "Shape");
    let values = density_at(&sphere, &[Vec3::new(16.0, 2.0, 3.0), Vec3::new(1.0, 2.0, 3.0)]);
    assert!((values[0] - 5.0).abs() < 1e-4 && (values[1] + 10.0).abs() < 1e-4, "{values:?}");

    let cube = single("Box", &[("Size", v([10.0, 20.0, 30.0]))], "Shape");
    let values = density_at(&cube, &[Vec3::new(8.0, 0.0, 0.0), Vec3::ZERO]);
    assert!((values[0] - 3.0).abs() < 1e-4 && (values[1] + 5.0).abs() < 1e-4, "{values:?}");

    let ring = single("Torus", &[("Radius", n(20.0)), ("Thickness", n(4.0))], "Shape");
    let values = density_at(&ring, &[Vec3::new(20.0, 0.0, 0.0), Vec3::new(0.0, 0.0, 30.0)]);
    assert!((values[0] + 4.0).abs() < 1e-4 && (values[1] - 6.0).abs() < 1e-4, "{values:?}");

    let tube = single("Cylinder", &[("Radius", n(5.0)), ("Height", n(10.0))], "Shape");
    let values = density_at(&tube, &[Vec3::new(8.0, 0.0, 0.0), Vec3::new(0.0, 7.0, 0.0)]);
    assert!((values[0] - 3.0).abs() < 1e-4 && (values[1] - 2.0).abs() < 1e-4, "{values:?}");

    let pill = single("Capsule", &[("A", v([0.0, 0.0, 0.0])), ("B", v([0.0, 10.0, 0.0])), ("Radius", n(2.0))], "Shape");
    let values = density_at(&pill, &[Vec3::new(5.0, 5.0, 0.0), Vec3::new(0.0, 14.0, 0.0)]);
    assert!((values[0] - 3.0).abs() < 1e-4 && (values[1] - 2.0).abs() < 1e-4, "{values:?}");

    let cone = single("Cone", &[("Radius", n(10.0)), ("Height", n(10.0))], "Shape");
    let values = density_at(&cone, &[Vec3::new(0.0, 1.0, 0.0), Vec3::new(0.0, 15.0, 0.0)]);
    assert!(values[0] < 0.0 && (values[1] - 5.0).abs() < 1e-3, "{values:?}");

    let mut moved = TerrainGraph::empty();
    let ball = moved.add_node("Sphere", [0.0, 0.0]);
    moved.set_value(ball, "Radius", n(4.0));
    let shift = moved.add_node("Translate", [0.0, 0.0]);
    moved.set_value(shift, "Offset", v([10.0, 0.0, 0.0]));
    moved.connect(ball, "Shape", shift, "Shape");
    let out = moved.add_node("Terrain Output", [0.0, 0.0]);
    moved.connect(shift, "Shape", out, "Density");
    let values = density_at(&moved, &[Vec3::new(10.0, 0.0, 0.0), Vec3::ZERO]);
    assert!((values[0] + 4.0).abs() < 1e-4 && (values[1] - 6.0).abs() < 1e-4, "{values:?}");

    let terrace = single("Terrace", &[("Value", n(13.0)), ("Step", n(8.0)), ("Sharpness", n(1.0))], "Result");
    assert_eq!(density_at(&terrace, &[Vec3::ZERO])[0], 8.0);
    let remap = single("Remap", &[("Value", n(0.0)), ("InMin", n(-1.0)), ("InMax", n(1.0)), ("OutMin", n(10.0)), ("OutMax", n(20.0))], "Result");
    assert_eq!(density_at(&remap, &[Vec3::ZERO])[0], 15.0);
    let soft = single("Smooth Min", &[("A", n(0.0)), ("B", n(0.0)), ("Smoothness", n(4.0))], "Result");
    assert_eq!(density_at(&soft, &[Vec3::ZERO])[0], -1.0);
    let quantize = single("Quantize", &[("Value", n(7.9)), ("Step", n(2.5))], "Result");
    assert_eq!(density_at(&quantize, &[Vec3::ZERO])[0], 7.5);
}

#[test]
fn masks_slopes_and_materials_follow_the_rules() {
    let mut graph = TerrainGraph::empty();
    let position = graph.add_node("Position", [0.0, 0.0]);
    let tilt = graph.add_node("Multiply", [0.0, 0.0]);
    graph.connect(position, "X", tilt, "A");
    graph.set_value(tilt, "B", n(1.0));
    let ground = graph.add_node("Heightfield", [0.0, 0.0]);
    graph.connect(tilt, "Result", ground, "Height");
    let slope = graph.add_node("Slope", [0.0, 0.0]);
    graph.connect(ground, "Shape", slope, "Shape");
    let out = graph.add_node("Terrain Output", [0.0, 0.0]);
    graph.connect(slope, "Slope", out, "Density");
    let values = density_at(&graph, &[Vec3::new(3.0, 3.0, 0.0)]);
    assert!((values[0] - 45.0).abs() < 0.5, "a 1:1 ramp is 45 degrees: {}", values[0]);

    let mask = single("Height Mask", &[("Min", n(0.0)), ("Max", n(10.0)), ("Falloff", n(2.0))], "Mask");
    let values = density_at(&mask, &[Vec3::new(0.0, 5.0, 0.0), Vec3::new(0.0, 11.0, 0.0), Vec3::new(0.0, 20.0, 0.0)]);
    assert_eq!(values[0], 1.0);
    assert!(values[1] > 0.0 && values[1] < 1.0);
    assert_eq!(values[2], 0.0);

    let mut layered = TerrainGraph::empty();
    let rock = layered.add_node("Material", [0.0, 0.0]);
    let snow = layered.add_node("Material", [0.0, 0.0]);
    let flat = layered.add_node("Heightfield", [0.0, 0.0]);
    let rules = layered.add_node("Layer Rules", [0.0, 0.0]);
    layered.connect(rock, "Material", rules, "Base");
    layered.connect(snow, "Material", rules, "Layer");
    layered.connect(flat, "Shape", rules, "Shape");
    layered.set_value(rules, "MinHeight", n(-1.0));
    layered.set_value(rules, "Depth", n(2.0));
    let out = layered.add_node("Terrain Output", [0.0, 0.0]);
    layered.connect(flat, "Shape", out, "Density");
    layered.connect(rules, "Material", out, "Material");
    let instance = instance(&layered, 1);
    let points = [Vec3::new(0.0, -0.5, 0.0), Vec3::new(0.0, -8.0, 0.0), Vec3::new(0.0, -0.5, 30.0)];
    let results = evaluate_points(&instance, &instance.plan.terrain_program, &points);
    let material = instance.plan.material.unwrap();
    assert_eq!(results.get(&instance, material, 0), 1.0, "near the surface takes the layer");
    assert_eq!(results.get(&instance, material, 1), 0.0, "too deep keeps the base");
    assert_eq!(results.get(&instance, material, 2), 1.0);

    let mut biomes = TerrainGraph::empty();
    let regions = biomes.add_node("Voronoi Regions", [0.0, 0.0]);
    biomes.set_value(regions, "Scale", n(50.0));
    let weight = biomes.add_node("Biome Mask", [0.0, 0.0]);
    biomes.connect(regions, "Index", weight, "Index");
    biomes.connect(regions, "Neighbor", weight, "Neighbor");
    biomes.connect(regions, "Edge", weight, "Edge");
    let out = biomes.add_node("Terrain Output", [0.0, 0.0]);
    biomes.connect(weight, "Mask", out, "Density");
    let points: Vec<Vec3> = (0..400).map(|index| Vec3::new((index % 20) as f32 * 13.0, 0.0, (index / 20) as f32 * 13.0)).collect();
    let values = density_at(&biomes, &points);
    assert!(values.iter().all(|value| (0.0..=1.0).contains(value)));
    assert!(values.iter().any(|value| *value > 0.9) && values.iter().any(|value| *value < 0.1), "biome 0 owns some cells, not all");
}

#[test]
fn noise_is_deterministic_by_seed() {
    let graph = templates::template("Mountains");
    let points: Vec<Vec3> = (0..200).map(|index| Vec3::new(index as f32 * 7.3 - 500.0, (index % 17) as f32 * 6.0 - 20.0, index as f32 * -3.1 + 120.0)).collect();
    let sample = |seed: i32| {
        let instance = instance(&graph, seed);
        let results = evaluate_points(&instance, &instance.plan.terrain_program, &points);
        (0..points.len()).map(|index| results.get(&instance, instance.plan.density.unwrap(), index)).collect::<Vec<f32>>()
    };
    assert_eq!(sample(7), sample(7));
    assert_ne!(sample(7), sample(8));
}

fn settings(graph: &TerrainGraph, path: &std::path::Path, size: Vec3, streaming: bool) -> Settings {
    std::fs::write(path, graph.to_json()).unwrap();
    super::plans::reload(path);
    Settings { path: path.to_path_buf(), root: None, seed: 5, space: Space::default(), size, streaming, parameters: Vec::new() }
}

fn scratch_file(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("shade-terrain-tests-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(name)
}

#[test]
fn block_generation_is_parallel_safe_and_seeded() {
    let graph = templates::template("Rolling Hills");
    let path = scratch_file("hills.shadterrain");
    let settings = settings(&graph, &path, Vec3::new(128.0, 64.0, 128.0), false);
    let field = new_shared(1.0);
    let runtime = Arc::new(GeneratorRuntime::default());
    let generator = crate::instance::Instance::new_of(&crate::instance::voxel::TERRAIN_GENERATOR);
    let (resolved, _, voxel_size) = generate::prepare(&generator, &runtime, &field, &settings).expect("prepares");
    let coords = generate::region_blocks(&settings.space, settings.size, voxel_size);
    let parallel = generate::generate_blocks(&resolved, &coords, voxel_size);
    let serial = generate::generate_serial(&resolved, &coords, voxel_size);
    assert_eq!(parallel.len(), serial.len());
    let mut solid = 0;
    for ((a, block_a), (b, block_b)) in parallel.iter().zip(&serial) {
        assert_eq!(a, b);
        match (block_a, block_b) {
            (Some(x), Some(y)) => {
                assert!(x.same_as(y), "block {a} matches");
                solid += 1;
            }
            (None, None) => {}
            _ => panic!("block {a} differs"),
        }
    }
    assert!(solid > 10, "{solid}");
    let other = Settings { seed: 6, ..settings.clone() };
    let runtime_b = Arc::new(GeneratorRuntime::default());
    let (resolved_b, _, _) = generate::prepare(&generator, &runtime_b, &field, &other).unwrap();
    let different = generate::generate_blocks(&resolved_b, &coords, voxel_size);
    assert!(parallel.iter().zip(&different).any(|((_, a), (_, b))| match (a, b) {
        (Some(x), Some(y)) => !x.same_as(y),
        (None, None) => false,
        _ => true,
    }));
}

#[test]
fn water_and_grass_reach_the_field() {
    let graph = templates::template("Island");
    let path = scratch_file("island.shadterrain");
    let settings = settings(&graph, &path, Vec3::new(320.0, 64.0, 320.0), false);
    let field = new_shared(1.0);
    let runtime = Arc::new(GeneratorRuntime::default());
    let generator = crate::instance::Instance::new_of(&crate::instance::voxel::TERRAIN_GENERATOR);
    let count = generate::generate_now(&generator, &runtime, &field, &settings, generate::Request { region: None, focus: None, radius: 0.0 }).expect("generates");
    assert!(count > 0);
    let guard = field.read();
    let palette = guard.palette();
    let water = palette.iter().find(|entry| entry.water).expect("a water entry");
    assert!(water.wave.is_some() && water.water_look.is_some() && !water.can_collide);
    assert_eq!(water.wave.unwrap().trains().len(), 10, "two wave layers: 6 + 4 trains");
    let land: Vec<_> = palette.iter().filter(|entry| entry.surface.is_some() && !entry.water).collect();
    assert_eq!(land.len(), 4);
    assert!(land.iter().all(|entry| entry.grass.as_ref().is_some_and(|grass| grass.0.layers.len() == 2)));
    let level = guard.water_surface(Vec3::new(150.0, 0.0, 150.0), 0.0).expect("open ocean has a surface");
    assert!(level.abs() < 3.0, "{level}");
    assert!(guard.density_at(Vec3::new(20.0, 2.0, -10.0)) < 0.0, "the island peak is solid");
    let mut seeds = 0;
    for coord in (-4..4).flat_map(|z| (0..3).flat_map(move |y| (-4..4).map(move |x| IVec3::new(x, y, z)))) {
        let mut data = crate::voxel::mesh::mesh_block(&guard, coord);
        let before = data.seeds.len();
        super::grass::shade_seeds(&mut data.seeds, palette, (coord * BLOCK).as_vec3());
        assert!(data.seeds.len() <= before);
        assert!(data.seeds.iter().all(|seed| seed.kind > 0 && seed.scale >= 0.0));
        seeds += data.seeds.len();
    }
    assert!(seeds > 50, "grass grows on the island: {seeds}");
    let open_water = [IVec3::new(8, -1, 8), IVec3::new(8, 0, 8)].map(|coord| crate::voxel::mesh::mesh_block(&guard, coord));
    let deepest = open_water.iter().flat_map(|data| data.depths.iter().map(|depth| depth[0])).fold(0.0f32, f32::max);
    assert!(open_water.iter().any(|data| !data.depths.is_empty() && data.depths.len() == data.positions.len()), "water with a look carries depths");
    assert!(deepest > 8.0, "open water measures its depth to the seabed: {deepest}");
    drop(guard);
    let removed = generate::clear(&runtime, &field);
    assert_eq!(removed, count.min(removed));
    assert_eq!(field.read().block_count(), 0);
}

#[test]
fn parameters_override_defaults() {
    let mut graph = TerrainGraph::empty();
    let level = graph.add_node("Parameter", [0.0, 0.0]);
    graph.set_value(level, "Name", NodeValue::Text(String::from("GroundLevel")));
    graph.set_value(level, "Default", n(4.0));
    let ground = graph.add_node("Heightfield", [0.0, 0.0]);
    graph.connect(level, "Value", ground, "Height");
    let out = graph.add_node("Terrain Output", [0.0, 0.0]);
    graph.connect(ground, "Shape", out, "Density");
    let plan = Arc::new(compile(&graph).unwrap());
    assert_eq!(plan.parameters.len(), 1);
    assert_eq!(plan.parameters[0].default[0], 4.0);
    let default = PlanInstance::new(plan.clone(), 1, &[], Space::default(), |_| None);
    let raised = PlanInstance::new(plan.clone(), 1, &[(String::from("GroundLevel"), ParamValue::Values([10.0, 0.0, 0.0]))], Space::default(), |_| None);
    let at = [Vec3::new(0.0, 6.0, 0.0)];
    let low = evaluate_points(&default, &plan.terrain_program, &at).get(&default, plan.density.unwrap(), 0);
    let high = evaluate_points(&raised, &plan.terrain_program, &at).get(&raised, plan.density.unwrap(), 0);
    assert_eq!((low, high), (2.0, -4.0));
}

#[test]
fn region_nodes_are_seamless_across_tiles() {
    let mut graph = TerrainGraph::empty();
    let noise = graph.add_node("FBM", [0.0, 0.0]);
    graph.set_value(noise, "Scale", n(40.0));
    let scale = graph.add_node("Multiply", [0.0, 0.0]);
    graph.set_value(scale, "B", n(20.0));
    graph.connect(noise, "Value", scale, "A");
    let erosion = graph.add_node("Thermal Erosion", [0.0, 0.0]);
    graph.connect(scale, "Result", erosion, "Height");
    graph.set_value(erosion, "Iterations", n(8.0));
    let out = graph.add_node("Terrain Output", [0.0, 0.0]);
    graph.connect(erosion, "Height", out, "Density");
    let instance = instance(&graph, 1);
    let span = super::region::TILE_CELLS as f32 * 2.0;
    let near: Vec<Vec3> = (0..40).map(|index| Vec3::new(span - 0.01 - index as f32 * 0.001, 0.0, index as f32 * 3.0)).collect();
    let across: Vec<Vec3> = near.iter().map(|point| *point + Vec3::new(0.02, 0.0, 0.0)).collect();
    let a = evaluate_points(&instance, &instance.plan.terrain_program, &near);
    let b = evaluate_points(&instance, &instance.plan.terrain_program, &across);
    for index in 0..near.len() {
        let (x, y) = (a.get(&instance, instance.plan.density.unwrap(), index), b.get(&instance, instance.plan.density.unwrap(), index));
        assert!((x - y).abs() < 0.05, "tile seam at {index}: {x} vs {y}");
    }
}

#[test]
fn existing_field_api_still_merges_with_generated_blocks() {
    let mut field = VoxelField::new(1.0);
    let center = Vec3::new(8.0, 8.0, 8.0);
    field.union(Vec3::splat(0.0), Vec3::splat(16.0), 0.0, |point| Some((point.distance(center) - 5.0, 1))).unwrap();
    let solid = crate::voxel::field::Block::uniform(-4.0, 1);
    field.apply_blocks(vec![(IVec3::new(0, -1, 0), Some(solid))], false);
    assert!(field.density_at(Vec3::new(8.0, -8.0, 8.0)) < 0.0);
    field.warp(Vec3::new(8.0, -1.0, 8.0), 3.0, -9.0, None).unwrap();
    assert!(field.density_at(Vec3::new(8.0, -1.0, 8.0)) > 0.0, "warp edits expand uniform blocks");
    assert!(field.density_at(Vec3::new(2.0, -12.0, 2.0)) < 0.0);
}

#[test]
#[ignore]
fn generation_benchmark() {
    for name in ["Rolling Hills", "Island", "Mountains"] {
        let graph = templates::template(name);
        let path = scratch_file(&format!("{name}.shadterrain"));
        let settings = settings(&graph, &path, Vec3::new(512.0, 128.0, 512.0), false);
        let field = new_shared(1.0);
        let runtime = Arc::new(GeneratorRuntime::default());
        let generator = crate::instance::Instance::new_of(&crate::instance::voxel::TERRAIN_GENERATOR);
        let started = std::time::Instant::now();
        let (resolved, _, voxel_size) = generate::prepare(&generator, &runtime, &field, &settings).unwrap();
        let coords = generate::region_blocks(&settings.space, settings.size, voxel_size);
        let blocks = generate::generate_blocks(&resolved, &coords, voxel_size);
        let elapsed = started.elapsed();
        let solid = blocks.iter().filter(|(_, block)| block.is_some()).count();
        let uniform = blocks.iter().filter(|(_, block)| block.as_ref().is_some_and(|block| block.is_uniform())).count();
        let bytes: usize = blocks.iter().filter_map(|(_, block)| block.as_ref().map(|block| block.memory())).sum();
        let one = std::time::Instant::now();
        let single = generate::generate_serial(&resolved, &coords[..64.min(coords.len())], voxel_size);
        let serial_per_block = one.elapsed().as_secs_f64() / single.len() as f64;
        println!(
            "{name}: {} blocks ({} solid, {} uniform, {:.1} MB) in {:.0} ms on {} threads; {:.2} ms per block serial; {} voxel instructions",
            coords.len(),
            solid,
            uniform,
            bytes as f64 / 1.0e6,
            elapsed.as_secs_f64() * 1000.0,
            rayon::current_num_threads(),
            serial_per_block * 1000.0,
            resolved.instance.plan.voxel_instructions(),
        );
        let focus_path: Vec<Vec3> = (0..12).map(|step| Vec3::new(step as f32 * 32.0, 0.0, 0.0)).collect();
        let streaming = Settings { streaming: true, ..settings.clone() };
        let stream_runtime = Arc::new(GeneratorRuntime::default());
        let stream_field = new_shared(1.0);
        let (stream_resolved, epoch, _) = generate::prepare(&generator, &stream_runtime, &stream_field, &streaming).unwrap();
        let started = std::time::Instant::now();
        let mut generated = 0;
        for focus in focus_path {
            let wanted = generate::window_blocks(&streaming.space, streaming.size, focus, 256.0, voxel_size);
            let missing: Vec<IVec3> = {
                let inner = stream_runtime.inner.lock();
                wanted.into_iter().filter(|coord| !inner.done.contains(coord)).collect()
            };
            generated += missing.len();
            let results = generate::generate_blocks(&stream_resolved, &missing, voxel_size);
            generate::apply(&stream_runtime, &stream_field, results, epoch, voxel_size, true);
        }
        println!("{name} streaming: {generated} blocks over a 352-stud walk at radius 256 in {:.0} ms", started.elapsed().as_secs_f64() * 1000.0);
    }
}

#[test]
fn heightmaps_sample_images_from_assets() {
    let root = scratch_file("maps");
    std::fs::create_dir_all(&root).unwrap();
    let mut pixels = image::GrayImage::new(8, 8);
    for (x, _, pixel) in pixels.enumerate_pixels_mut() {
        pixel.0 = [(x * 255 / 7) as u8];
    }
    pixels.save(root.join("ramp.png")).unwrap();
    let mut graph = TerrainGraph::empty();
    let map = graph.add_node("Heightmap", [0.0, 0.0]);
    graph.set_value(map, "Image", NodeValue::Text(String::from("ramp.png")));
    graph.set_value(map, "Scale", n(80.0));
    graph.set_value(map, "Height", n(40.0));
    let ground = graph.add_node("Heightfield", [0.0, 0.0]);
    graph.connect(map, "Height", ground, "Height");
    let out = graph.add_node("Terrain Output", [0.0, 0.0]);
    graph.connect(ground, "Shape", out, "Density");
    let plan = Arc::new(compile(&graph).unwrap());
    let instance = PlanInstance::new(plan.clone(), 1, &[], Space::default(), |path| generate::load_image(Some(&root), path, 0));
    let points = [Vec3::new(-40.0, 0.0, 0.0), Vec3::new(40.0, 0.0, 0.0), Vec3::new(0.0, 0.0, 0.0)];
    let results = evaluate_points(&instance, &plan.terrain_program, &points);
    let heights: Vec<f32> = (0..3).map(|index| -results.get(&instance, plan.density.unwrap(), index)).collect();
    assert!(heights[0] < 2.0 && heights[1] > 38.0 && (heights[2] - 20.0).abs() < 4.0, "{heights:?}");
}

#[test]
fn comments_round_trip_and_never_change_the_plan() {
    let plain = templates::hills();
    let json = plain.to_json();
    assert!(!json.contains("comments"), "graphs without comments save exactly as before");
    assert_eq!(TerrainGraph::parse(json.as_bytes()).unwrap().to_json(), json);
    let mut graph = plain.clone();
    graph.comments.push(super::graph::GraphComment { id: 1, title: String::from("Ground"), color: [0.8, 0.6, 0.3], position: [0.0, 0.0], size: [700.0, 380.0] });
    assert_eq!(TerrainGraph::parse(graph.to_json().as_bytes()).unwrap(), graph);
    let mut with_comments = compile(&graph).unwrap_or_else(|error| panic!("compiles: {}", error.message));
    let mut without = compile(&plain).unwrap_or_else(|error| panic!("compiles: {}", error.message));
    with_comments.id = 0;
    without.id = 0;
    assert_eq!(format!("{with_comments:?}"), format!("{without:?}"));
    let points = [Vec3::new(3.0, 10.0, -7.0), Vec3::new(120.0, 2.0, 40.0)];
    assert_eq!(density_at(&graph, &points), density_at(&plain, &points));
}
