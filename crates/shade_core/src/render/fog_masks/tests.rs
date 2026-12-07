use std::time::{Duration, Instant};

use super::*;
use crate::datatypes::Vector3;
use crate::instance::light_effects::FogVolume as FogVolumeInstance;
use crate::instance::overlap::{LAYER_INSTANCE_NAME, OVERLAP_BOX_NAME, base_layer, is_base_layer, layers};
use crate::instance::{ClassHandle, DataModel, Instance, Variant};
use crate::overlap_box::snapshot;
use crate::render::fog_volumes::tiling_noise;

struct Scene {
    _game: DataModel,
    overlap: Instance,
    base: Instance,
    cut: Instance,
    _guard: parking_lot::RwLockReadGuard<'static, ()>,
}

fn shape_region(layer: &Instance, shape: &str, position: Vec3, size: f32) {
    layer.set_property("Position", Variant::Vector3(Vector3::from_vec3(position))).unwrap();
    layer.set_property("Size", Variant::Vector3(Vector3::new(size, size, size))).unwrap();
    layer.set_property("Shape", Variant::String(shape.to_string())).unwrap();
}

fn scene(shape: &str, position: Vec3, size: f32) -> Scene {
    let guard = crate::overlap_box::STYLE_GUARD.read();
    let game = DataModel::new(None);
    let overlap = Instance::new(OVERLAP_BOX_NAME).unwrap();
    overlap.set_parent(Some(game.workspace().unwrap().instance())).unwrap();
    let base = base_layer(&overlap).unwrap();
    let cut = layers(&overlap).into_iter().find(|layer| !is_base_layer(layer)).unwrap();
    shape_region(&cut, shape, position, size);
    Scene { _game: game, overlap, base, cut, _guard: guard }
}

fn fog_in(layer: &Instance) -> Instance {
    let fog = FogVolumeInstance::new();
    fog.instance().set_parent(Some(layer)).unwrap();
    fog.instance().clone()
}

fn cube(center: Vec3, size: f32) -> Transform {
    Transform { translation: center, rotation: Quat::IDENTITY, scale: Vec3::splat(size) }
}

fn job_for(fog: &Instance, transform: Transform, noise: Option<(u8, Vec3)>) -> MaskBake {
    let snapshot = snapshot();
    let key = snapshot.part_key(fog).expect("fog volume sits in a layer");
    let base = Arc::new(Vec::new());
    let request = Request { snapshot: &snapshot, key, transform, noise, base: noise.map(|_| &base), displayed: false };
    match wanted_bake(&request) {
        Ok(job) => job,
        Err(_) => panic!("expected a bake"),
    }
}

fn texel_of(job: &MaskBake, point: Vec3) -> usize {
    let local = Mat3::from_quat(job.transform.rotation).transpose() * (point - job.transform.translation) / job.transform.scale + Vec3::splat(0.5);
    let index = (local * job.dims.as_vec3()).floor().as_uvec3().min(job.dims - UVec3::ONE);
    ((index.z * job.dims.y + index.y) * job.dims.x + index.x) as usize
}

fn at(data: &[u8], job: &MaskBake, point: Vec3) -> u8 {
    data[texel_of(job, point)]
}

#[test]
fn resolution_scales_with_the_box_and_softening_follows_texels() {
    assert_eq!(resolution(Vec3::splat(10.0)), UVec3::splat(MIN_RESOLUTION));
    assert_eq!(resolution(Vec3::new(160.0, 60.0, 160.0)), UVec3::new(64, 32, 64));
    assert_eq!(resolution(Vec3::new(100.0, 1000.0, 64.0)), UVec3::new(50, 64, 32));
    assert!((soften(Vec3::splat(64.0), UVec3::splat(32)) - 1.5).abs() < 1e-6);
    assert_eq!(quantize(Vec3::new(1.0 / 1024.0 + 0.25, -0.25, 1.25)), Vec3::new(0.25 + 1.0 / 512.0, 0.75, 0.25));
}

#[test]
fn a_sphere_cut_clears_the_base_fog_and_bounds_the_cut_out_fog() {
    let scene = scene("Sphere", Vec3::ZERO, 20.0);
    let base_fog = fog_in(&scene.base);
    let cut_fog = fog_in(&scene.cut);
    let transform = cube(Vec3::ZERO, 64.0);
    let base_job = job_for(&base_fog, transform, None);
    let cut_job = job_for(&cut_fog, transform, None);
    assert_eq!(base_job.dims, UVec3::splat(32));
    assert_eq!(base_job.regions.len(), 1);
    assert_eq!(base_job.transform, transform, "base fog keeps its whole box");
    assert!(base_job.code == BASE && cut_job.code != BASE);
    assert!((cut_job.transform.scale - Vec3::splat(23.0)).abs().max_element() < 1e-4, "cut-out fog shrinks to its region: {:?}", cut_job.transform);
    assert_eq!(cut_job.transform.translation, Vec3::ZERO);
    assert!(cut_job.soften < base_job.soften, "the tighter box has finer texels");
    let base = bake(&base_job, None);
    let cut = bake(&cut_job, None);
    assert_eq!(base.len(), 32 * 32 * 32);
    let center = Vec3::splat(1.0);
    let corner = Vec3::splat(-31.0);
    let inside = Vec3::new(7.0, 1.0, 1.0);
    let outside = Vec3::new(15.0, 1.0, 1.0);
    assert_eq!(at(&base, &base_job, center), 0);
    assert_eq!(at(&base, &base_job, inside), 0);
    assert_eq!(at(&base, &base_job, corner), 255);
    assert_eq!(at(&base, &base_job, outside), 255);
    assert_eq!(at(&cut, &cut_job, center), 255);
    assert_eq!(at(&cut, &cut_job, inside), 255);
    assert_eq!(at(&cut, &cut_job, Vec3::new(11.3, 0.2, 0.2)), 0);
    assert_eq!(at(&cut, &cut_job, Vec3::new(11.0, 11.0, 11.0)), 0);
    let surface = at(&base, &base_job, Vec3::new(9.0, 1.0, 1.0));
    assert!(surface > 0 && surface < 255, "the region surface is soft: {surface}");
    let whole = bake(&MaskBake { transform, dims: base_job.dims, soften: base_job.soften, ..cut_job.clone() }, None);
    for (base, cut) in base.iter().zip(&whole) {
        assert!((*base as i32 + *cut as i32 - 255).abs() <= 1, "base and cut-out fog add up to the full fog");
    }
}

#[test]
fn shrunk_cut_out_fog_keeps_the_noise_of_its_whole_box() {
    let scene = scene("Sphere", Vec3::new(10.0, 0.0, 0.0), 20.0);
    let fog = fog_in(&scene.cut);
    let noise = tiling_noise(32);
    let frame = cube(Vec3::ZERO, 64.0);
    let job = job_for(&fog, frame, Some((10, Vec3::new(0.25, 0.5, 0.0))));
    assert_ne!(job.transform, frame);
    assert_eq!(job.frame, frame);
    let data = bake(&job, Some(&noise));
    let cell = job.transform.scale / job.dims.as_vec3();
    let texel = UVec3::new(job.dims.x / 2, job.dims.y / 2, job.dims.z / 2);
    let point = job.transform.translation - job.transform.scale * 0.5 + (texel.as_vec3() + Vec3::splat(0.5)) * cell;
    let index = ((texel.z * job.dims.y + texel.y) * job.dims.x + texel.x) as usize;
    let uvw = point / frame.scale + Vec3::splat(0.5) + job.noise.unwrap().1;
    let expected = (sample_noise(&noise, 32, uvw) * 255.0).round() as i32;
    assert!((data[index] as i32 - expected).abs() <= 1, "{} vs {expected}", data[index]);
}

#[test]
fn a_box_cut_matches_the_gpu_weight_at_texel_centers() {
    let scene = scene("Box", Vec3::new(10.0, 0.0, 0.0), 20.0);
    scene.cut.set_property("EdgeWidth", Variant::Number(4.0)).unwrap();
    let fog = fog_in(&scene.base);
    let transform = Transform { translation: Vec3::new(4.0, 2.0, -3.0), rotation: Quat::from_rotation_y(0.4), scale: Vec3::new(64.0, 30.0, 50.0) };
    let job = job_for(&fog, transform, None);
    assert_eq!(job.regions[0].band, 2.0, "an EdgeWidth wider than a texel keeps its own band");
    let data = bake(&job, None);
    assert_eq!(at(&data, &job, Vec3::new(11.0, 1.0, 1.0)), 0);
    assert_eq!(at(&data, &job, Vec3::new(-21.0, 1.0, 1.0)), 255);
    let snapshot = snapshot();
    let key = snapshot.part_key(&fog).unwrap();
    let rotation = Mat3::from_quat(transform.rotation);
    let cell = transform.scale / job.dims.as_vec3();
    for (index, value) in data.iter().enumerate().step_by(7) {
        let (x, y, z) = (index % job.dims.x as usize, (index / job.dims.x as usize) % job.dims.y as usize, index / (job.dims.x * job.dims.y) as usize);
        let local = (Vec3::new(x as f32, y as f32, z as f32) + Vec3::splat(0.5)) * cell - transform.scale * 0.5;
        let point = transform.translation + rotation * local;
        let expected = (snapshot.weight(key, point) * 255.0).round() as i32;
        assert!((*value as i32 - expected).abs() <= 1, "texel {index}: {value} vs {expected}");
    }
}

#[test]
fn plans_skip_the_bake_when_the_mask_is_constant() {
    let scene = scene("Sphere", Vec3::ZERO, 40.0);
    let base_fog = fog_in(&scene.base);
    let cut_fog = fog_in(&scene.cut);
    let snapshot = snapshot();
    let base_key = snapshot.part_key(&base_fog).unwrap();
    let cut_key = snapshot.part_key(&cut_fog).unwrap();
    let far = cube(Vec3::new(200.0, 0.0, 0.0), 30.0);
    assert_eq!(plan(&snapshot, base_key, &far, 1.0), MaskPlan::Full);
    assert_eq!(plan(&snapshot, cut_key, &far, 1.0), MaskPlan::Empty);
    let within = cube(Vec3::ZERO, 10.0);
    assert_eq!(plan(&snapshot, base_key, &within, 1.0), MaskPlan::Empty);
    assert_eq!(plan(&snapshot, cut_key, &within, 1.0), MaskPlan::Full);
    let across = cube(Vec3::new(20.0, 0.0, 0.0), 30.0);
    assert!(matches!(plan(&snapshot, base_key, &across, 1.0), MaskPlan::Bake(regions) if regions.len() == 1));
    let hidden = crate::overlap_box::LayerKey { code: HIDDEN, ..cut_key };
    assert_eq!(plan(&snapshot, hidden, &across, 1.0), MaskPlan::Empty);
    let second = Instance::new(LAYER_INSTANCE_NAME).unwrap();
    second.set_parent(Some(&scene.overlap)).unwrap();
    shape_region(&second, "Box", Vec3::ZERO, 100.0);
    second.set_property("Priority", Variant::Number(5.0)).unwrap();
    let snapshot = crate::overlap_box::snapshot();
    assert_eq!(plan(&snapshot, cut_key, &across, 1.0), MaskPlan::Empty, "a higher-priority region owning the whole box hides the fog");
    second.set_property("Priority", Variant::Number(-5.0)).unwrap();
    let snapshot = crate::overlap_box::snapshot();
    assert!(matches!(plan(&snapshot, cut_key, &across, 1.0), MaskPlan::Bake(regions) if regions.len() == 1), "regions after the layer's own never matter");
    assert!(matches!(plan(&snapshot, base_key, &across, 1.0), MaskPlan::Empty));
}

#[test]
fn noise_is_multiplied_into_the_mask_with_its_scroll() {
    let scene = scene("Sphere", Vec3::ZERO, 20.0);
    let fog = fog_in(&scene.base);
    let noise = tiling_noise(32);
    let offset = Vec3::new(0.3, 0.1, 0.7);
    let job = job_for(&fog, cube(Vec3::ZERO, 64.0), Some((10, offset)));
    let data = bake(&job, Some(&noise));
    assert_eq!(at(&data, &job, Vec3::splat(1.0)), 0, "noise never fills a cut");
    let texel = Vec3::ONE / job.dims.as_vec3();
    let corner = Vec3::splat(-31.0);
    let index = texel_of(&job, corner);
    let uvw = Vec3::splat(0.5) * texel + quantize(offset);
    let expected = (sample_noise(&noise, 32, uvw) * 255.0).round() as i32;
    assert!((data[index] as i32 - expected).abs() <= 1, "{} vs {expected}", data[index]);
    let unscrolled = bake(&MaskBake { noise: Some((10, Vec3::ZERO)), ..job.clone() }, Some(&noise));
    assert_eq!(unscrolled[index], noise[0], "texel centers sample the noise texel exactly");
    let half = bake(&MaskBake { noise: Some((5, Vec3::ZERO)), ..job.clone() }, Some(&noise));
    let mixed = (0.5 + 0.5 * noise[0] as f32 / 255.0) * 255.0;
    assert!((half[index] as f32 - mixed).abs() <= 1.0);
    assert!(data.iter().zip(&unscrolled).any(|(a, b)| a != b), "the scroll offset moves the noise");
}

#[test]
fn bakes_start_once_at_a_time_and_only_when_inputs_change() {
    let scene = scene("Sphere", Vec3::ZERO, 20.0);
    let fog = fog_in(&scene.base);
    let first = job_for(&fog, cube(Vec3::ZERO, 64.0), None);
    let moved = job_for(&fog, cube(Vec3::new(0.5, 0.0, 0.0), 64.0), None);
    assert_ne!(first, moved, "moving the volume changes the wanted bake");
    let mut mask = MaskState::default();
    assert!(mask.wants(&first));
    let (sender, receiver) = crossbeam_channel::bounded(1);
    mask.start(first.clone(), receiver);
    assert!(!mask.wants(&first) && !mask.wants(&moved), "one bake in flight per volume");
    assert!(mask.receive().is_none());
    sender.send(vec![7]).unwrap();
    let (done, data) = mask.receive().unwrap();
    assert_eq!(data, vec![7]);
    assert!(compatible(&done, &moved), "a moved bake still shows while the next one runs");
    mask.accept(done);
    assert!(!mask.in_flight());
    assert!(!mask.wants(&first), "unchanged inputs never rebake");
    assert!(mask.wants(&moved));
    shape_region(&scene.cut, "Sphere", Vec3::new(3.0, 0.0, 0.0), 20.0);
    let region_moved = job_for(&fog, cube(Vec3::ZERO, 64.0), None);
    assert!(mask.wants(&region_moved), "moving a region that touches the volume rebakes");
    let unrelated = Instance::new(LAYER_INSTANCE_NAME).unwrap();
    unrelated.set_parent(Some(&scene.overlap)).unwrap();
    shape_region(&unrelated, "Box", Vec3::new(500.0, 0.0, 0.0), 10.0);
    assert_eq!(job_for(&fog, cube(Vec3::ZERO, 64.0), None), first_with_region(&first, Vec3::new(3.0, 0.0, 0.0)), "regions away from the volume don't rebake");
    let layered = MaskBake { code: 1, ..first.clone() };
    assert!(!compatible(&layered, &first), "a bake for another layer is stale");
    assert!(!compatible(&MaskBake { noise: Some((4, Vec3::ZERO)), ..first.clone() }, &first));
    let (sender, receiver) = crossbeam_channel::bounded::<Vec<u8>>(1);
    mask.start(moved.clone(), receiver);
    drop(sender);
    assert!(mask.receive().is_none() && !mask.in_flight(), "a lost bake frees the slot");
    mask.reset();
    assert!(mask.shown().is_none() && mask.wants(&first));
}

fn first_with_region(first: &MaskBake, center: Vec3) -> MaskBake {
    let mut job = first.clone();
    job.regions[0].center = center;
    job
}

#[test]
fn update_swaps_finished_bakes_into_one_image() {
    let scene = scene("Sphere", Vec3::ZERO, 20.0);
    let fog = fog_in(&scene.base);
    let mut images = Assets::<Image>::default();
    let mut mask = MaskState::default();
    let wait = |mask: &mut MaskState, images: &mut Assets<Image>, transform: Transform| -> (Transform, Handle<Image>) {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let snapshot = snapshot();
            let key = snapshot.part_key(&fog).unwrap();
            let request = Request { snapshot: &snapshot, key, transform, noise: None, base: None, displayed: false };
            if let Display::Masked(shown, image) = update(mask, request, images)
                && shown == transform
                && !mask.in_flight()
            {
                return (shown, image);
            }
            assert!(Instant::now() < deadline, "bake never finished");
            std::thread::sleep(Duration::from_millis(2));
        }
    };
    let first = cube(Vec3::ZERO, 64.0);
    let (_, image) = wait(&mut mask, &mut images, first);
    let job = mask.shown().unwrap().clone();
    let data = images.get(&image).unwrap().data.clone().unwrap();
    assert_eq!(data, bake(&job, None));
    let second = cube(Vec3::new(5.0, 0.0, 0.0), 64.0);
    let (_, again) = wait(&mut mask, &mut images, second);
    assert_eq!(again.id(), image.id(), "the image asset is reused");
    assert_eq!(images.len(), 1);
    let snapshot = snapshot();
    let key = snapshot.part_key(&fog).unwrap();
    let far = Request { snapshot: &snapshot, key, transform: cube(Vec3::new(500.0, 0.0, 0.0), 64.0), noise: None, base: None, displayed: true };
    assert!(matches!(update(&mut mask, far, &mut images), Display::Plain), "a base volume away from every region is plain fog");
    assert!(mask.shown().is_none());
}

#[test]
fn follow_camera_volumes_rebake_as_the_camera_moves() {
    let scene = scene("Sphere", Vec3::ZERO, 20.0);
    let instance = fog_in(&scene.base);
    let state = crate::instance::light_effects::FogVolumeState { follow_camera: true, size: Vector3::new(160.0, 60.0, 160.0), ..Default::default() };
    let here = crate::render::fog_volumes::volume_transform(&instance, &state, Some(Vec3::new(30.0, 5.0, 0.0)));
    let there = crate::render::fog_volumes::volume_transform(&instance, &state, Some(Vec3::new(31.0, 5.0, 0.0)));
    let near = job_for(&instance, here, None);
    let next = job_for(&instance, there, None);
    assert_eq!(near.dims, UVec3::new(64, 32, 64));
    assert_ne!(near, next);
    let data = bake(&near, None);
    assert_eq!(at(&data, &near, Vec3::new(1.0, 5.0, 1.0)), 0, "the bubble is cut where the sphere sits");
    assert_eq!(at(&data, &near, Vec3::new(90.0, 5.0, 60.0)), 255);
}

#[test]
#[ignore]
fn bake_timings() {
    let scene = scene("Sphere", Vec3::ZERO, 24.0);
    let fog = fog_in(&scene.base);
    let noise = tiling_noise(32);
    for (label, size) in [("32^3", Vec3::splat(40.0)), ("64x32x64", Vec3::new(160.0, 60.0, 160.0)), ("64^3", Vec3::splat(160.0))] {
        for noisy in [false, true] {
            let job = job_for(&fog, cube(Vec3::new(3.0, 0.0, 0.0), 1.0).with_scale(size), noisy.then_some((6, Vec3::new(0.2, 0.0, 0.1))));
            let runs = 50;
            let started = Instant::now();
            for _ in 0..runs {
                std::hint::black_box(bake(&job, Some(&noise)));
            }
            let parallel = started.elapsed() / runs;
            let pool = rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap();
            let started = Instant::now();
            for _ in 0..runs {
                pool.install(|| std::hint::black_box(bake(&job, Some(&noise))));
            }
            let single = started.elapsed() / runs;
            println!("{label} noise={noisy}: {parallel:?} parallel ({} threads), {single:?} one thread", rayon::current_num_threads());
        }
    }
}
