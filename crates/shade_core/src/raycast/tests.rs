use std::sync::Arc;
use std::time::{Duration, Instant};

use super::*;
use crate::instance::{DataModel, Folder, Part, Variant};

fn reference_accepts(filter: &RayFilter, part: &BasePart, state: &BasePartState) -> bool {
    if (filter.respect_can_collide && !state.can_collide) || (!filter.ignore_can_query && !state.can_query) {
        return false;
    }
    if !filter.include_hidden && state.transparency >= 1.0 {
        return false;
    }
    let listed = filter.instances.iter().any(|instance| instance == part.instance() || part.is_descendant_of(instance));
    match filter.mode {
        FilterMode::Exclude => !listed,
        FilterMode::Include => listed,
    }
}

fn reference_hit(part: &BasePart, origin: Vector3, unit: Vector3, length: f32, filter: &RayFilter) -> Option<RayHit> {
    let state = part.read(Clone::clone);
    if part.class_name() == "Union" || !reference_accepts(filter, part, &state) {
        return None;
    }
    if !sphere_reachable(Vector3::from_vec3(state.cframe.position), state.size.magnitude() * 0.5, origin, unit, length) {
        return None;
    }
    let (distance, normal) = intersect_part(&state, origin, unit)?;
    (distance <= length).then(|| RayHit { part: part.clone(), position: origin + unit * distance, normal, distance })
}

fn reference_nearest(parts: &[BasePart], origin: Vector3, direction: Vector3, filter: &RayFilter) -> Option<RayHit> {
    let length = direction.magnitude();
    if length < EPSILON {
        return None;
    }
    let unit = direction * (1.0 / length);
    let mut best: Option<RayHit> = None;
    for part in parts {
        let Some(hit) = reference_hit(part, origin, unit, length, filter) else {
            continue;
        };
        if best.as_ref().is_some_and(|best| best.distance <= hit.distance) {
            continue;
        }
        best = Some(hit);
    }
    best
}

fn reference_all(parts: &[BasePart], origin: Vector3, direction: Vector3, filter: &RayFilter) -> Vec<RayHit> {
    let length = direction.magnitude();
    if length < EPSILON {
        return Vec::new();
    }
    let unit = direction * (1.0 / length);
    let mut hits: Vec<RayHit> = parts.iter().filter_map(|part| reference_hit(part, origin, unit, length, filter)).collect();
    hits.sort_by(|a, b| a.distance.total_cmp(&b.distance));
    hits
}

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u32 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((self.0 >> 33) ^ self.0) as u32
    }

    fn unit(&mut self) -> f32 {
        self.next() as f32 / u32::MAX as f32
    }

    fn range(&mut self, low: f32, high: f32) -> f32 {
        low + (high - low) * self.unit()
    }

    fn below(&mut self, count: usize) -> usize {
        self.next() as usize % count.max(1)
    }

    fn vector(&mut self, extent: f32) -> Vector3 {
        Vector3::new(self.range(-extent, extent), self.range(-extent, extent), self.range(-extent, extent))
    }
}

fn same(a: &Option<RayHit>, b: &Option<RayHit>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => {
            a.part.instance() == b.part.instance()
                && a.distance.to_bits() == b.distance.to_bits()
                && a.position == b.position
                && a.normal.x.to_bits() == b.normal.x.to_bits()
                && a.normal.y.to_bits() == b.normal.y.to_bits()
                && a.normal.z.to_bits() == b.normal.z.to_bits()
        }
        _ => false,
    }
}

fn describe(hit: &Option<RayHit>) -> String {
    match hit {
        Some(hit) => format!("{} at {} n {}", hit.part.instance().name(), hit.distance, hit.normal),
        None => String::from("none"),
    }
}

fn mesh(offset: f32) -> Arc<MeshData> {
    let positions = vec![
        [-1.0 + offset, -1.0, -1.0],
        [1.0 + offset, -1.0, -1.0],
        [0.0 + offset, 1.0, 0.0],
        [-1.0 + offset, -1.0, 1.0],
        [1.0 + offset, -1.0, 1.0],
        [0.0 + offset, 1.0, 1.0],
    ];
    Arc::new(MeshData {
        normals: vec![[0.0, 1.0, 0.0]; positions.len()],
        uvs: vec![[0.0, 0.0]; positions.len()],
        indices: vec![0, 1, 2, 3, 4, 5, 0, 1, 4, 2, 5, 3],
        positions,
        size: Vec3::new(2.0, 2.0, 2.0),
        color: [1.0; 3],
        texture: None,
        skin: None,
        colors: None,
    })
}

struct World {
    game: DataModel,
    containers: Vec<Instance>,
    parts: Vec<BasePart>,
    _meshes: Vec<Arc<MeshData>>,
}

fn random_part(rng: &mut Rng, index: usize, extent: f32) -> BasePart {
    let class = match rng.below(20) {
        0 => &crate::instance::parts::MESH_PART,
        1 => &crate::instance::parts::UNION,
        _ => &crate::instance::parts::PART,
    };
    let part = BasePart::cast(&Instance::new_of(class)).unwrap();
    part.instance().set_name(format!("P{index}")).unwrap();
    let shape = [PartShape::Block, PartShape::Wedge, PartShape::Ball, PartShape::Cylinder][rng.below(4)];
    let size = Vector3::new(rng.range(0.2, 8.0), rng.range(0.2, 8.0), rng.range(0.2, 8.0));
    let rotation = if rng.below(3) == 0 {
        CFrame::IDENTITY
    } else {
        CFrame::from_euler_angles_yxz(rng.range(-3.2, 3.2), rng.range(-3.2, 3.2), rng.range(-3.2, 3.2))
    };
    let position = if rng.below(10) == 0 { Vector3::new(rng.range(-extent, extent).round(), 0.0, 0.0) } else { rng.vector(extent) };
    let transparency = if rng.below(8) == 0 { 1.0 } else { 0.0 };
    let can_collide = rng.below(6) != 0;
    let can_query = rng.below(10) != 0;
    let mesh_id = if class.name == "MeshPart" { format!("raycast-test://mesh{}", rng.below(2)) } else { String::new() };
    part.update(|state| {
        state.shape = shape;
        state.size = size;
        state.cframe = rotation.with_position(position);
        state.transparency = transparency;
        state.can_collide = can_collide;
        state.can_query = can_query;
        state.mesh_id = mesh_id;
    });
    part
}

fn build_world(seed: u64, count: usize, extent: f32) -> World {
    let mut rng = Rng(seed);
    let game = DataModel::new(None);
    let workspace = game.workspace().unwrap();
    let meshes = vec![mesh(0.0), mesh(3.0)];
    crate::mesh::register_mesh("raycast-test://mesh0", &meshes[0]);
    crate::mesh::register_mesh("raycast-test://mesh1", &meshes[1]);
    let mut containers = vec![workspace.instance().clone()];
    for index in 0..8 {
        let folder = Folder::new();
        folder.instance().set_name(format!("F{index}")).unwrap();
        let parent = containers[rng.below(containers.len())].clone();
        folder.instance().set_parent(Some(&parent)).unwrap();
        containers.push(folder.instance().clone());
    }
    let mut parts = Vec::new();
    for index in 0..count {
        let part = random_part(&mut rng, index, extent);
        let parent = if rng.below(4) == 0 && !parts.is_empty() {
            let host: &BasePart = &parts[rng.below(parts.len())];
            host.instance().clone()
        } else {
            containers[rng.below(containers.len())].clone()
        };
        part.instance().set_parent(Some(&parent)).unwrap();
        parts.push(part);
    }
    World { game, containers, parts, _meshes: meshes }
}

fn random_filter(rng: &mut Rng, world: &World) -> RayFilter {
    let mut instances = Vec::new();
    for _ in 0..rng.below(4) {
        if rng.below(2) == 0 {
            instances.push(world.containers[rng.below(world.containers.len())].clone());
        } else {
            instances.push(world.parts[rng.below(world.parts.len())].instance().clone());
        }
    }
    RayFilter {
        instances,
        mode: if rng.below(3) == 0 { FilterMode::Include } else { FilterMode::Exclude },
        respect_can_collide: rng.below(3) == 0,
        include_hidden: rng.below(3) == 0,
        ignore_can_query: rng.below(4) == 0,
    }
}

fn random_ray(rng: &mut Rng, extent: f32) -> (Vector3, Vector3) {
    let origin = rng.vector(extent * 1.2);
    let direction = match rng.below(6) {
        0 => Vector3::new(0.0, -rng.range(1.0, extent * 3.0), 0.0),
        1 => Vector3::new(rng.range(-1.0, 1.0) * extent * 3.0, 0.0, 0.0),
        _ => {
            let target = rng.vector(extent);
            (target - origin) * rng.range(0.3, 2.5)
        }
    };
    (origin, direction)
}

fn compare(world: &World, rng: &mut Rng, rays: usize, extent: f32) -> usize {
    let parts = workspace_parts(world.game.instance());
    let mut hits = 0;
    for index in 0..rays {
        let filter = if index % 3 == 0 { RayFilter::default() } else { random_filter(rng, world) };
        let (origin, direction) = random_ray(rng, extent);
        let expected = reference_nearest(&parts, origin, direction, &filter);
        let actual = raycast(world.game.instance(), origin, direction, &filter);
        assert!(same(&expected, &actual), "ray {index} from {origin} dir {direction}: expected {} got {}", describe(&expected), describe(&actual));
        hits += usize::from(expected.is_some());
        if index % 4 == 0 {
            let expected_all = reference_all(&parts, origin, direction, &filter);
            let actual_all = raycast_all_in(world.game.instance(), origin, direction, &filter);
            assert_eq!(expected_all.len(), actual_all.len(), "ray {index} all-hits count");
            for (a, b) in expected_all.iter().zip(&actual_all) {
                assert!(same(&Some(a.clone()), &Some(b.clone())), "ray {index} all-hits order");
            }
        }
    }
    hits
}

fn wait_for_tree(world: &World) {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        let scene = scene(world.game.instance()).unwrap();
        if scene.tree_size() > 0 || Instant::now() > deadline {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn mutate(world: &mut World, rng: &mut Rng, extent: f32) {
    for _ in 0..world.parts.len() / 10 {
        let part = world.parts[rng.below(world.parts.len())].clone();
        match rng.below(5) {
            0 => part.set_position(part.position() + rng.vector(3.0)),
            1 => part.set_position(rng.vector(extent)),
            2 => part.set_size(Vector3::new(rng.range(0.2, 6.0), rng.range(0.2, 6.0), rng.range(0.2, 6.0))),
            3 => {
                part.instance().set_property("CanCollide", Variant::Bool(rng.below(2) == 0)).unwrap();
            }
            _ => part.update(|state| state.cframe = CFrame::from_euler_angles_yxz(rng.range(-3.0, 3.0), 0.5, 0.0).with_position(state.cframe.position())),
        }
    }
    for _ in 0..world.parts.len() / 20 {
        let index = rng.below(world.parts.len());
        let part = world.parts.swap_remove(index);
        if rng.below(2) == 0 {
            part.instance().set_parent(None).unwrap();
        } else {
            let target = world.containers[rng.below(world.containers.len())].clone();
            if !target.is_descendant_of(part.instance()) {
                part.instance().set_parent(Some(&target)).unwrap();
                world.parts.push(part);
            }
        }
    }
    for index in 0..world.parts.len() / 20 {
        let part = random_part(rng, 100_000 + index, extent);
        let parent = world.containers[rng.below(world.containers.len())].clone();
        part.instance().set_parent(Some(&parent)).unwrap();
        world.parts.push(part);
    }
}

#[test]
fn rays_hit_every_shape_and_respect_filters() {
    let game = DataModel::new(None);
    let workspace = game.workspace().unwrap();
    let shapes = [PartShape::Block, PartShape::Ball, PartShape::Cylinder, PartShape::Wedge];
    let mut parts = Vec::new();
    for (index, shape) in shapes.into_iter().enumerate() {
        let part = Part::new();
        part.set_shape(shape);
        part.set_size(Vector3::new(2.0, 2.0, 2.0));
        part.set_position(Vector3::new(index as f32 * 10.0, 0.0, 0.0));
        part.set_parent(Some(workspace.instance())).unwrap();
        parts.push(part);
    }
    for (index, part) in parts.iter().enumerate() {
        let origin = Vector3::new(index as f32 * 10.0, 10.0, -0.5);
        let hit = raycast(game.instance(), origin, Vector3::new(0.0, -20.0, 0.0), &RayFilter::default()).expect("ray hits the shape");
        assert_eq!(hit.part.instance(), part.instance());
        assert!(hit.normal.y > 0.5, "{:?} normal {}", part.shape(), hit.normal);
    }
    let block = raycast(game.instance(), Vector3::new(0.0, 10.0, 0.0), Vector3::new(0.0, -20.0, 0.0), &RayFilter::default()).unwrap();
    assert!((block.position.y - 1.0).abs() < 1e-4);
    assert!((block.distance - 9.0).abs() < 1e-4);
    let side = raycast(game.instance(), Vector3::new(-10.0, 0.0, 0.0), Vector3::new(20.0, 0.0, 0.0), &RayFilter::default()).unwrap();
    assert!(side.normal.x < -0.9);
    let excluded = RayFilter { instances: vec![parts[0].instance().clone()], ..RayFilter::default() };
    assert!(raycast(game.instance(), Vector3::new(0.0, 10.0, 0.0), Vector3::new(0.0, -20.0, 0.0), &excluded).is_none());
    let short = raycast(game.instance(), Vector3::new(0.0, 10.0, 0.0), Vector3::new(0.0, -5.0, 0.0), &RayFilter::default());
    assert!(short.is_none());
    parts[0].set_property("CanCollide", Variant::Bool(false)).unwrap();
    let solid = RayFilter { respect_can_collide: true, ..RayFilter::default() };
    assert!(raycast(game.instance(), Vector3::new(0.0, 10.0, 0.0), Vector3::new(0.0, -20.0, 0.0), &solid).is_none());
    let all = workspace_parts(game.instance());
    let through = raycast_all(all.iter(), Vector3::new(-10.0, 0.0, 0.0), Vector3::new(45.0, 0.0, 0.0), &RayFilter::default());
    assert_eq!(through.iter().map(|hit| hit.part.instance().clone()).collect::<Vec<_>>(), parts.iter().take(4).map(|part| part.instance().clone()).collect::<Vec<_>>());
    assert!(through.windows(2).all(|pair| pair[0].distance <= pair[1].distance));
    assert_eq!(raycast_all(all.iter(), Vector3::new(-10.0, 0.0, 0.0), Vector3::new(20.0, 0.0, 0.0), &RayFilter::default()).len(), 2);
    let cached = raycast_all_in(game.instance(), Vector3::new(-10.0, 0.0, 0.0), Vector3::new(45.0, 0.0, 0.0), &RayFilter::default());
    assert_eq!(cached.len(), 4);
}

#[test]
fn moved_parts_and_ties_follow_the_tree() {
    let game = DataModel::new(None);
    let workspace = game.workspace().unwrap();
    let mut floor = Vec::new();
    for index in 0..64 {
        let part = Part::new();
        part.instance().set_name(format!("Tile{index}")).unwrap();
        part.set_size(Vector3::new(4.0, 1.0, 4.0));
        part.set_position(Vector3::new((index % 8) as f32 * 4.0, 0.0, (index / 8) as f32 * 4.0));
        part.set_parent(Some(workspace.instance())).unwrap();
        floor.push(part);
    }
    let twin = Part::new();
    twin.set_size(Vector3::new(4.0, 1.0, 4.0));
    twin.set_position(Vector3::new(0.0, 0.0, 0.0));
    twin.set_parent(Some(workspace.instance())).unwrap();
    let down = Vector3::new(0.0, -20.0, 0.0);
    let hit = raycast(game.instance(), Vector3::new(0.5, 10.0, 0.5), down, &RayFilter::default()).unwrap();
    assert_eq!(hit.part.instance(), floor[0].instance(), "equal distances keep the first part in tree order");
    floor[0].instance().set_parent(None).unwrap();
    let hit = raycast(game.instance(), Vector3::new(0.5, 10.0, 0.5), down, &RayFilter::default()).unwrap();
    assert_eq!(hit.part.instance(), twin.instance());
    floor[9].set_position(Vector3::new(100.0, 50.0, 100.0));
    assert!(raycast(game.instance(), Vector3::new(4.5, 10.0, 4.5), down, &RayFilter::default()).is_none());
    let moved = raycast(game.instance(), Vector3::new(100.0, 60.0, 100.0), down, &RayFilter::default()).unwrap();
    assert_eq!(moved.part.instance(), floor[9].instance());
    let include = RayFilter { instances: vec![floor[20].instance().clone()], mode: FilterMode::Include, ..RayFilter::default() };
    let only = raycast(game.instance(), Vector3::new(16.5, 10.0, 8.5), down, &include).unwrap();
    assert_eq!(only.part.instance(), floor[20].instance());
    assert!(raycast(game.instance(), Vector3::new(0.5, 10.0, 0.5), down, &include).is_none());
}

#[test]
fn bvh_matches_brute_force_on_random_scenes() {
    for (seed, count, extent) in [(7u64, 300usize, 60.0f32), (11, 1500, 150.0), (23, 5200, 160.0)] {
        let mut world = build_world(seed, count, extent);
        let mut rng = Rng(seed * 977 + 1);
        if count > 4096 {
            raycast(world.game.instance(), Vector3::ZERO, Vector3::new(0.0, 1.0, 0.0), &RayFilter::default());
            wait_for_tree(&world);
        }
        let hits = compare(&world, &mut rng, 1200, extent);
        assert!(hits > 60, "seed {seed}: the random rays should hit something ({hits})");
        for round in 0..3 {
            mutate(&mut world, &mut rng, extent);
            compare(&world, &mut rng, 500, extent);
            if count > 4096 && round == 1 {
                wait_for_tree(&world);
            }
        }
    }
}

#[test]
#[ignore]
fn raycast_benchmark() {
    let count = 20_000;
    let rays = 10_000;
    let extent = 400.0;
    let mut world = build_world(99, count, extent);
    let mut rng = Rng(4242);
    let samples: Vec<(Vector3, Vector3)> = (0..rays).map(|_| random_ray(&mut rng, extent)).collect();
    let filter = RayFilter::default();
    let parts = workspace_parts(world.game.instance());
    let started = Instant::now();
    let expected: Vec<Option<RayHit>> = samples.iter().take(1000).map(|(origin, direction)| reference_nearest(&parts, *origin, *direction, &filter)).collect();
    let brute = started.elapsed() * (rays as u32 / 1000);
    let started = Instant::now();
    raycast(world.game.instance(), Vector3::ZERO, Vector3::Y_AXIS, &filter);
    let first = started.elapsed();
    wait_for_tree(&world);
    let built = started.elapsed();
    let started = Instant::now();
    let actual: Vec<Option<RayHit>> = samples.iter().map(|(origin, direction)| raycast(world.game.instance(), *origin, *direction, &filter)).collect();
    let fast = started.elapsed();
    for (expected, actual) in expected.iter().zip(&actual) {
        assert!(same(expected, actual));
    }
    let workspace = workspace_of(world.game.instance()).unwrap();
    let started = Instant::now();
    let batch = BatchScene::new(&workspace, filter.clone()).unwrap();
    let batched: Vec<Option<CastResult>> = {
        use rayon::prelude::*;
        samples.par_iter().map(|(origin, direction)| batch.cast(*origin, *direction)).collect()
    };
    let parallel = started.elapsed();
    for (expected, actual) in actual.iter().zip(&batched) {
        assert_eq!(expected.as_ref().map(|hit| hit.part.instance().clone()), actual.as_ref().map(|hit| hit.instance.clone()));
    }
    let mut moved = 0;
    let started = Instant::now();
    for (index, (origin, direction)) in samples.iter().take(2000).enumerate() {
        let part = &world.parts[index * 7 % world.parts.len()];
        part.set_position(part.position() + Vector3::new(0.0, 0.01, 0.0));
        moved += 1;
        raycast(world.game.instance(), *origin, *direction, &filter);
    }
    let interleaved = started.elapsed();
    mutate(&mut world, &mut rng, extent);
    let started = Instant::now();
    raycast(world.game.instance(), Vector3::ZERO, Vector3::Y_AXIS, &filter);
    let after_mutation = started.elapsed();
    println!(
        "{count} parts, {rays} rays: brute force {:.1} ms ({:.2} us/ray, extrapolated from 1000), bvh {:.1} ms ({:.3} us/ray), CPU batch on {} threads {:.1} ms; first call {:.2} ms, tree ready after {:.1} ms; {moved} write+ray pairs {:.1} ms ({:.2} us each); first ray after 10% mutation {:.2} ms",
        brute.as_secs_f64() * 1000.0,
        brute.as_secs_f64() * 1e6 / rays as f64,
        fast.as_secs_f64() * 1000.0,
        fast.as_secs_f64() * 1e6 / rays as f64,
        rayon::current_num_threads(),
        parallel.as_secs_f64() * 1000.0,
        first.as_secs_f64() * 1000.0,
        built.as_secs_f64() * 1000.0,
        interleaved.as_secs_f64() * 1000.0,
        interleaved.as_secs_f64() * 1e6 / moved as f64,
        after_mutation.as_secs_f64() * 1000.0,
    );
}

fn clipped_reference(parts: &[BasePart], origin: Vector3, direction: Vector3, filter: &RayFilter) -> Vec<RayHit> {
    let length = direction.magnitude();
    if length < EPSILON {
        return Vec::new();
    }
    let unit = direction * (1.0 / length);
    let snapshot = crate::overlap_box::snapshot();
    let mut hits: Vec<RayHit> = parts
        .iter()
        .filter_map(|part| reference_hit(part, origin, unit, length, filter))
        .filter(|hit| snapshot.part_key(hit.part.instance()).is_none_or(|key| snapshot.visible(key, hit.position.to_vec3())))
        .collect();
    hits.sort_by(|a, b| a.distance.total_cmp(&b.distance));
    hits
}

fn layered_part(rng: &mut Rng, index: usize, extent: f32, parent: &Instance) {
    let part = Part::new();
    part.instance().set_name(format!("L{index}")).unwrap();
    let shape = [PartShape::Block, PartShape::Wedge, PartShape::Ball, PartShape::Cylinder][rng.below(4)];
    let size = Vector3::new(rng.range(0.5, 9.0), rng.range(0.5, 9.0), rng.range(0.5, 9.0));
    let rotation = if rng.below(3) == 0 { CFrame::IDENTITY } else { CFrame::from_euler_angles_yxz(rng.range(-3.2, 3.2), rng.range(-3.2, 3.2), rng.range(-3.2, 3.2)) };
    let position = rng.vector(extent);
    part.set_shape(shape);
    part.set_size(size);
    part.set_property("CFrame", Variant::CFrame(rotation.with_position(position))).unwrap();
    part.set_parent(Some(parent)).unwrap();
}

fn place_region(rng: &mut Rng, layer: &Instance, extent: f32) {
    let size = Vector3::new(rng.range(6.0, 30.0), rng.range(6.0, 30.0), rng.range(6.0, 30.0));
    let rotation = CFrame::from_euler_angles_yxz(rng.range(-3.2, 3.2), rng.range(-3.2, 3.2), rng.range(-3.2, 3.2));
    layer.set_property("CFrame", Variant::CFrame(rotation.with_position(rng.vector(extent * 0.6)))).unwrap();
    layer.set_property("Size", Variant::Vector3(size)).unwrap();
}

fn compare_layered(game: &Instance, rng: &mut Rng, rays: usize, extent: f32) -> usize {
    let parts = workspace_parts(game);
    let mut hits = 0;
    for index in 0..rays {
        let filter = RayFilter::default();
        let (origin, direction) = random_ray(rng, extent);
        let expected = clipped_reference(&parts, origin, direction, &filter);
        let actual = raycast(game, origin, direction, &filter);
        let nearest = expected.first().cloned();
        assert!(same(&nearest, &actual), "layered ray {index} from {origin} dir {direction}: expected {} got {}", describe(&nearest), describe(&actual));
        hits += usize::from(nearest.is_some());
        if index % 4 == 0 {
            let actual_all = raycast_all_in(game, origin, direction, &filter);
            assert_eq!(expected.len(), actual_all.len(), "layered ray {index} all-hits count");
            for (a, b) in expected.iter().zip(&actual_all) {
                assert!(same(&Some(a.clone()), &Some(b.clone())), "layered ray {index} all-hits order");
            }
        }
    }
    hits
}

#[test]
fn layered_parts_are_clipped_like_brute_force() {
    use crate::instance::overlap::{LAYER_INSTANCE_NAME, OVERLAP_BOX_NAME, base_layer};
    let _guard = crate::overlap_box::STYLE_GUARD.read();
    let extent = 40.0;
    let mut rng = Rng(4242);
    let game = DataModel::new(None);
    let workspace = game.workspace().unwrap();
    let overlap = Instance::new(OVERLAP_BOX_NAME).unwrap();
    overlap.set_parent(Some(workspace.instance())).unwrap();
    let base = base_layer(&overlap).unwrap();
    let mut cuts = Vec::new();
    for (index, shape) in ["Box", "Sphere", "Cylinder", "Sphere"].into_iter().enumerate() {
        let layer = Instance::new(LAYER_INSTANCE_NAME).unwrap();
        layer.set_name(format!("Cut{index}")).unwrap();
        layer.set_parent(Some(&overlap)).unwrap();
        layer.set_property("Shape", Variant::String(shape.to_string())).unwrap();
        layer.set_property("Priority", Variant::Number(rng.below(3) as f64)).unwrap();
        place_region(&mut rng, &layer, extent);
        cuts.push(layer);
    }
    for index in 0..500 {
        let parent = match rng.below(4) {
            0 => workspace.instance().clone(),
            1 | 2 => base.clone(),
            _ => cuts[rng.below(cuts.len())].clone(),
        };
        layered_part(&mut rng, index, extent, &parent);
    }
    let hits = compare_layered(game.instance(), &mut rng, 1500, extent);
    assert!(hits > 100, "random rays should hit something ({hits})");
    for _ in 0..3 {
        for layer in &cuts {
            place_region(&mut rng, layer, extent);
        }
        compare_layered(game.instance(), &mut rng, 400, extent);
    }
    overlap.set_property("Enabled", Variant::Bool(false)).unwrap();
    compare_layered(game.instance(), &mut rng, 300, extent);
    overlap.set_property("Enabled", Variant::Bool(true)).unwrap();
    compare_layered(game.instance(), &mut rng, 300, extent);
}

#[test]
fn rays_pass_through_hidden_base_and_hit_the_cut_out() {
    use crate::instance::overlap::{OVERLAP_BOX_NAME, base_layer, layers};
    let _guard = crate::overlap_box::STYLE_GUARD.read();
    let game = DataModel::new(None);
    let workspace = game.workspace().unwrap();
    let overlap = Instance::new(OVERLAP_BOX_NAME).unwrap();
    overlap.set_parent(Some(workspace.instance())).unwrap();
    let base = base_layer(&overlap).unwrap();
    let cut = layers(&overlap).into_iter().find(|layer| layer != &base).unwrap();
    cut.set_property("CFrame", Variant::CFrame(CFrame::IDENTITY)).unwrap();
    cut.set_property("Size", Variant::Vector3(Vector3::new(10.0, 10.0, 10.0))).unwrap();
    let wall = Part::new();
    wall.set_size(Vector3::new(1.0, 40.0, 40.0));
    wall.set_position(Vector3::new(0.0, 0.0, 0.0));
    wall.set_parent(Some(&base)).unwrap();
    let ruin = Part::new();
    ruin.set_size(Vector3::new(1.0, 40.0, 40.0));
    ruin.set_position(Vector3::new(2.0, 0.0, 0.0));
    ruin.set_parent(Some(&cut)).unwrap();
    let right = Vector3::new(40.0, 0.0, 0.0);
    let inside = raycast(game.instance(), Vector3::new(-20.0, 0.0, 0.0), right, &RayFilter::default()).unwrap();
    assert_eq!(inside.part.instance(), ruin.instance(), "inside the region the base wall is cut away");
    let outside = raycast(game.instance(), Vector3::new(-20.0, 12.0, 0.0), right, &RayFilter::default()).unwrap();
    assert_eq!(outside.part.instance(), wall.instance(), "outside the region the base wall stays");
    cut.set_property("Position", Variant::Vector3(Vector3::new(0.0, 12.0, 0.0))).unwrap();
    let moved = raycast(game.instance(), Vector3::new(-20.0, 12.0, 0.0), right, &RayFilter::default()).unwrap();
    assert_eq!(moved.part.instance(), ruin.instance(), "moving the region moves the cut");
    let behind = raycast(game.instance(), Vector3::new(-20.0, 0.0, 0.0), right, &RayFilter::default()).unwrap();
    assert_eq!(behind.part.instance(), wall.instance());
    ruin.set_parent(Some(workspace.instance())).unwrap();
    let ruin_ray = Vector3::new(21.0, 0.0, 0.0);
    let void = raycast(game.instance(), Vector3::new(-20.0, 12.0, 0.0), ruin_ray, &RayFilter::default());
    assert!(void.is_none(), "an empty cut-out leaves a void");
}

#[test]
fn parts_inside_viewport_frames_are_never_hit() {
    let game = DataModel::new(None);
    let workspace = game.workspace().unwrap();
    let sign = Part::new();
    sign.set_size(Vector3::new(4.0, 4.0, 1.0));
    sign.set_position(Vector3::new(0.0, 0.0, 20.0));
    sign.set_parent(Some(workspace.instance())).unwrap();
    let surface = Instance::new("SurfaceGui").unwrap();
    surface.set_parent(Some(sign.instance())).unwrap();
    let frame = Instance::new("ViewportFrame").unwrap();
    frame.set_parent(Some(&surface)).unwrap();
    let inner = Part::new();
    inner.set_size(Vector3::new(2.0, 2.0, 2.0));
    inner.set_position(Vector3::new(0.0, 0.0, 0.0));
    inner.set_parent(Some(&frame)).unwrap();
    let down = Vector3::new(0.0, -20.0, 0.0);
    assert!(raycast(game.instance(), Vector3::new(0.0, 10.0, 0.0), down, &RayFilter::default()).is_none());
    assert!(parts_near(game.instance(), bevy::math::Vec3::ZERO, 5.0).iter().all(|part| part.instance() != inner.instance()));
    assert!(workspace_parts(game.instance()).iter().all(|part| part.instance() != inner.instance()));
    inner.set_parent(Some(workspace.instance())).unwrap();
    let hit = raycast(game.instance(), Vector3::new(0.0, 10.0, 0.0), down, &RayFilter::default()).expect("the part is hittable outside the frame");
    assert_eq!(hit.part.instance(), inner.instance());
    inner.set_parent(Some(&frame)).unwrap();
    assert!(raycast(game.instance(), Vector3::new(0.0, 10.0, 0.0), down, &RayFilter::default()).is_none());
}
