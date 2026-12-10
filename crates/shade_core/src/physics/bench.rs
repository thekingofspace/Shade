use std::time::{Duration, Instant};

use super::*;
use crate::instance::{DataModel, MeshPart, Part};

#[derive(Resource, Default)]
struct Clock {
    marks: [Option<Instant>; 6],
    segments: [Duration; 5],
    fixed_start: Option<Instant>,
    fixed: Duration,
    steps: u32,
}

fn mark<const N: usize>(mut clock: ResMut<Clock>) {
    let now = Instant::now();
    if N > 0
        && let Some(previous) = clock.marks[N - 1]
    {
        clock.segments[N - 1] += now - previous;
    }
    clock.marks[N] = Some(now);
}

fn fixed_begin(mut clock: ResMut<Clock>) {
    clock.fixed_start = Some(Instant::now());
}

fn fixed_end(mut clock: ResMut<Clock>) {
    if let Some(start) = clock.fixed_start.take() {
        clock.fixed += start.elapsed();
        clock.steps += 1;
    }
}

fn bench_app(game: &DataModel) -> App {
    use bevy::time::TimeUpdateStrategy;

    let mut app = App::new();
    app.add_plugins((MinimalPlugins, TransformPlugin, bevy::asset::AssetPlugin::default()))
        .init_asset::<Mesh>()
        .add_plugins(ShadePhysicsPlugin)
        .init_resource::<Clock>()
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(1.0 / 60.0)))
        .insert_resource(SimulationSettings { enabled: true })
        .insert_resource(ActiveGame(Some(game.instance().clone())))
        .add_systems(FixedFirst, fixed_begin)
        .add_systems(FixedLast, fixed_end)
        .add_systems(
            Update,
            (mark::<0>, pull_from_physics, mark::<1>, dispatch_touches, mark::<2>, push_to_physics, mark::<3>, sync_assemblies, mark::<4>, solve_welds, mark::<5>).chain(),
        );
    app.finish();
    app.cleanup();
    app
}

fn mesh_id() -> &'static str {
    static ONCE: std::sync::OnceLock<std::sync::Arc<crate::mesh::MeshData>> = std::sync::OnceLock::new();
    let id = "bench/Ball.fbx#Ball";
    let data = ONCE.get_or_init(|| {
        let rings = 16;
        let segments = rings * 2;
        let mut positions = Vec::new();
        for ring in 0..=rings {
            let theta = std::f32::consts::PI * ring as f32 / rings as f32;
            for segment in 0..segments {
                let phi = std::f32::consts::TAU * segment as f32 / segments as f32;
                positions.push([theta.sin() * phi.cos(), theta.cos(), theta.sin() * phi.sin()]);
            }
        }
        let mut indices = Vec::new();
        for ring in 0..rings as u32 {
            for segment in 0..segments as u32 {
                let next = (segment + 1) % segments as u32;
                let (a, b) = (ring * segments as u32 + segment, ring * segments as u32 + next);
                let (c, d) = (a + segments as u32, b + segments as u32);
                indices.extend([a, c, b, b, c, d]);
            }
        }
        std::sync::Arc::new(crate::mesh::MeshData {
            normals: positions.clone(),
            uvs: vec![[0.0, 0.0]; positions.len()],
            positions,
            indices,
            size: Vec3::splat(2.0),
            color: [1.0; 3],
            texture: None,
            skin: None,
            colors: None,
        })
    });
    crate::mesh::register_mesh(id, data);
    id
}

fn mesh_part(position: Vector3, anchored: bool) -> MeshPart {
    let part = MeshPart::new();
    let id = mesh_id();
    part.update(|state| {
        state.set_mesh_id(id.to_string());
        state.mesh_size = Vector3::new(2.0, 2.0, 2.0);
        state.size = Vector3::new(2.0, 2.0, 2.0);
        state.anchored = anchored;
        state.cframe = CFrame::new(position);
    });
    part
}

fn wait_for_colliders(part: &BasePart) {
    for _ in 0..1000 {
        if MeshStamp::read(part).inputs.ready {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

struct Scene {
    game: DataModel,
    moved: Vec<(BasePart, CFrame)>,
    touches: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    _bindings: Vec<crate::signal::Binding>,
}

fn build(kind: &str, count: usize) -> Scene {
    let game = DataModel::new(None);
    let workspace = game.workspace().unwrap();
    let floor = Part::new();
    floor.set_size(Vector3::new(600.0, 2.0, 600.0));
    floor.set_position(Vector3::new(0.0, -1.0, 0.0));
    floor.set_anchored(true);
    floor.set_parent(Some(workspace.instance())).unwrap();
    let mut moved = Vec::new();
    let mut bindings = Vec::new();
    let touches = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    match kind {
        "fall" | "touch" | "meshfall" => {
            let side = ((count as f32 / 8.0).sqrt().floor() as usize).max(1);
            for index in 0..count {
                let cell = index % (side * side);
                let layer = index / (side * side);
                let x = (cell % side) as f32 * 3.2 - side as f32 * 1.6 + (layer % 2) as f32 * 0.7;
                let z = (cell / side) as f32 * 3.2 - side as f32 * 1.6 + (layer % 3) as f32 * 0.4;
                let cframe = CFrame::new(Vector3::new(x, 4.0 + layer as f32 * 3.0, z)) * CFrame::from_euler_angles_yxz(layer as f32 * 0.3, index as f32 * 0.7, 0.0);
                let part: BasePart = if kind == "meshfall" {
                    BasePart::clone(&mesh_part(Vector3::ZERO, false))
                } else {
                    let part = Part::new();
                    part.set_size(Vector3::new(2.0, 2.0, 2.0));
                    BasePart::clone(&part)
                };
                part.set_cframe(cframe);
                part.set_parent(Some(workspace.instance())).unwrap();
                if kind == "touch" {
                    for name in ["Touched", "TouchEnded"] {
                        let counter = touches.clone();
                        bindings.push(touch_signal(part.instance(), name).unwrap().bind_native(None, move |_| {
                            counter.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        }));
                    }
                }
            }
        }
        "welds" => {
            for group in 0..count {
                let x = (group % 10) as f32 * 14.0 - 70.0;
                let z = (group / 10) as f32 * 14.0 - 70.0;
                let base = CFrame::new(Vector3::new(x, 6.0 + (group % 3) as f32 * 3.0, z)) * CFrame::from_euler_angles_yxz(group as f32 * 0.37, 0.2 * (group % 4) as f32, 0.0);
                let mut root: Option<Part> = None;
                for index in 0..10 {
                    let part = Part::new();
                    part.set_size(Vector3::new(1.0, 1.0, 3.0));
                    part.set_cframe(base * CFrame::new(Vector3::new((index as f32 - 5.0) * 1.1, (index % 2) as f32 * 0.6, 0.0)) * CFrame::from_euler_angles_yxz(0.0, 0.0, index as f32 * 0.2));
                    part.set_parent(Some(workspace.instance())).unwrap();
                    match &root {
                        Some(root) => {
                            let weld = Weld::new();
                            weld.attach(root, &part);
                            weld.set_parent(Some(workspace.instance())).unwrap();
                        }
                        None => root = Some(part),
                    }
                }
            }
        }
        "meshidle" | "meshmove" | "meshvaried" | "scripted" => {
            for index in 0..count {
                let home = CFrame::new(Vector3::new((index % 40) as f32 * 6.0 - 120.0, 1.5, (index / 40) as f32 * -6.0 + 60.0));
                let part: BasePart = if kind == "scripted" {
                    let part = Part::new();
                    part.set_size(Vector3::new(2.0, 2.0, 2.0));
                    part.set_anchored(true);
                    BasePart::clone(&part)
                } else {
                    BasePart::clone(&mesh_part(Vector3::ZERO, true))
                };
                if kind == "meshvaried" {
                    part.set_size(Vector3::new(2.0 + index as f32 * 0.013, 2.0, 2.0));
                }
                part.set_cframe(home);
                part.set_parent(Some(workspace.instance())).unwrap();
                if kind == "meshmove" || kind == "scripted" {
                    moved.push((part, home));
                }
            }
        }
        _ => panic!("unknown scene {kind}"),
    }
    if kind.starts_with("mesh") {
        let probe = BasePart::clone(&mesh_part(Vector3::ZERO, true));
        wait_for_colliders(&probe);
        let probe = BasePart::clone(&mesh_part(Vector3::ZERO, false));
        let _ = probe.read(|state| mesh_collider(state, None));
        wait_for_colliders(&probe);
    }
    Scene { game, moved, touches, _bindings: bindings }
}

fn median(values: &mut [f64]) -> f64 {
    if values.is_empty() {
        return f64::NAN;
    }
    values.sort_by(f64::total_cmp);
    values[values.len() / 2]
}

#[test]
#[ignore]
fn physics_scenes_benchmark() {
    let _serial = super::tests::SIMULATION.lock();
    let kind = std::env::var("SHADE_BENCH_SCENE").unwrap_or_else(|_| String::from("fall"));
    let count: usize = std::env::var("SHADE_BENCH_COUNT").ok().and_then(|value| value.parse().ok()).unwrap_or(1000);
    let frames: usize = std::env::var("SHADE_BENCH_FRAMES").ok().and_then(|value| value.parse().ok()).unwrap_or(900);
    let scene = build(&kind, count);
    let mut app = bench_app(&scene.game);
    let windows = [(0usize, 60usize), (60, 240), (frames.saturating_sub(240), frames)];
    let mut rows: Vec<[f64; 9]> = Vec::with_capacity(frames);
    let mut angle = 0.0f32;
    let mut seen: std::collections::HashSet<Entity> = std::collections::HashSet::new();
    let mut respawned = 0usize;
    for _ in 0..frames {
        let script = Instant::now();
        if !scene.moved.is_empty() {
            angle += 1.0 / 60.0;
            for (part, home) in &scene.moved {
                part.set_cframe(*home * CFrame::from_euler_angles_yxz(angle, angle * 0.5, 0.0));
            }
        }
        let script = script.elapsed();
        *app.world_mut().resource_mut::<Clock>() = Clock::default();
        let start = Instant::now();
        app.update();
        let total = start.elapsed();
        let world = app.world_mut();
        let bodies: std::collections::HashSet<Entity> = world.query_filtered::<Entity, With<AssemblyBody>>().iter(world).collect();
        if !seen.is_empty() {
            respawned += bodies.difference(&seen).count();
        }
        seen = bodies;
        let clock = world.resource::<Clock>();
        let segments = clock.segments;
        let (fixed, steps) = (clock.fixed, clock.steps);
        let mut query = world.query::<(&RigidBody, Has<Sleeping>)>();
        let (awake, asleep) = query.iter(world).filter(|(body, _)| body.is_dynamic()).fold((0, 0), |(awake, asleep), (_, sleeping)| if sleeping { (awake, asleep + 1) } else { (awake + 1, asleep) });
        let ms = |duration: Duration| duration.as_secs_f64() * 1000.0;
        rows.push([ms(total), ms(fixed), steps as f64, ms(segments[0]), ms(segments[1]), ms(segments[2]), ms(segments[3]), ms(segments[4]), ms(script)]);
        let last = rows.len() - 1;
        if last % 60 == 0 {
            let mut speeds = app.world_mut().query::<(&RigidBody, &LinearVelocity, &AngularVelocity, Has<Sleeping>)>();
            let world = app.world_mut();
            let moving: Vec<(f32, f32)> = speeds.iter(world).filter(|(body, _, _, sleeping)| body.is_dynamic() && !sleeping).map(|(_, linear, angular, _)| (linear.0.length(), angular.0.length())).collect();
            let fast = moving.iter().filter(|(linear, angular)| *linear > 0.15 || *angular > 0.15).count();
            let top = moving.iter().fold((0.0f32, 0.0f32), |(a, b), (linear, angular)| (a.max(*linear), b.max(*angular)));
            eprintln!("frame {last}: total {:.3} fixed {:.3} awake {awake} asleep {asleep} above_threshold {fast} max_linear {:.3} max_angular {:.3}", rows[last][0], rows[last][1], top.0, top.1);
        }
    }
    for (start, end) in windows {
        let column = |index: usize| median(&mut rows[start..end.min(rows.len())].iter().map(|row| row[index]).collect::<Vec<_>>());
        eprintln!(
            "BENCH scene={kind} count={count} frames={start}..{end} total={:.3} avian={:.3} steps={:.0} pull={:.3} touches={:.3} push={:.3} sync={:.3} welds={:.3} script={:.3}",
            column(0),
            column(1),
            column(2),
            column(3),
            column(4),
            column(5),
            column(6),
            column(7),
            column(8)
        );
    }
    eprintln!("touch events {} bodies respawned {respawned} cached colliders {}", scene.touches.load(std::sync::atomic::Ordering::Relaxed), cached_colliders());
}
