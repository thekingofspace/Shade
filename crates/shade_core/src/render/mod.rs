pub mod environment;
pub mod glow;
pub mod cloud_layers;
pub mod sky_image;
pub mod cloud_noise;
pub mod volumetric_clouds;
pub mod gui;
pub mod gui_world;
pub mod viewport_frames;
pub mod highlight;
pub mod lights;
pub mod medium;
pub mod voxels;
pub mod water;
pub mod hooks;
pub mod queries;
pub mod ray_queries;
pub mod popups;
mod voxel_shaders;
pub mod blades;
pub mod editable_images;
pub mod videos;
mod blade_shaders;
pub mod batches;
pub mod nanite;
pub mod nanite_shapes;
pub mod overlap_box;
pub mod parts;
mod part_tracking;
pub mod preload;
pub mod shad;
pub mod shadow_dither;
pub mod skinning;
pub mod display;
pub mod splash;
pub mod capture;
pub mod textures;
pub mod fog_masks;
pub mod fog_volumes;
pub mod light_textures;
pub mod lens_flare;
pub mod post_extras;
pub mod reflection_probes;
pub mod light_effects;
pub mod trails;
pub mod post_volumes;
pub mod terrain;
pub mod timings;
pub mod quality;
pub mod view_caches;
pub mod view_gate;

use bevy::camera::Exposure;
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll};
use bevy::light::{AmbientLight, DirectionalLight};
use bevy::prelude::*;

use crate::datatypes::{CFrame, Vector3};
use crate::enums::CameraType;
use crate::instance::{Camera as CameraInstance, DataModel, Instance};
use crate::output::OutputSink;
use crate::scene::{ClientNetwork, SceneDirector, process_scene_switches};
use crate::scripting::{
    ScriptRuntimeSlot, close_on_exit, exit_when_requested, frame_heartbeat, frame_pre_render, frame_pre_simulation, step_scripts,
};

const MAX_PITCH: f32 = 1.55;
const SCROLL_STEP: f32 = 2.0;
const SPEED_SCROLL_FACTOR: f32 = 1.2;
pub const MIN_MOVE_SPEED: f32 = 1.0;
pub const MAX_MOVE_SPEED: f32 = 1000.0;

#[derive(Resource, Default, Clone)]
pub struct ActiveGame(pub Option<Instance>);

impl ActiveGame {
    pub fn data_model(&self) -> Option<DataModel> {
        self.0.as_ref().and_then(|game| game.cast())
    }

    pub fn current_camera(&self) -> Option<CameraInstance> {
        self.data_model()?.current_camera()
    }
}

#[derive(Component)]
pub struct GameCamera;

pub fn mask_output() -> bevy::camera::CameraOutputMode {
    bevy::camera::CameraOutputMode::Write { blend_state: None, clear_color: ClearColorConfig::Custom(Color::NONE) }
}

#[derive(Component)]
pub struct SunLight;

#[derive(Resource, Clone)]
pub struct CameraInputSettings {
    pub enabled: bool,
    pub move_speed: f32,
    pub fast_multiplier: f32,
    pub look_sensitivity: f32,
    pub speed_changed: bool,
}

impl Default for CameraInputSettings {
    fn default() -> Self {
        Self { enabled: true, move_speed: 16.0, fast_multiplier: 4.0, look_sensitivity: 0.004, speed_changed: false }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RenderMode {
    Visible,
    CachedHidden,
    NotRendered,
}

pub fn render_mode(instance: &Instance) -> RenderMode {
    let container = std::iter::once(instance.clone())
        .chain(instance.ancestors())
        .find(|ancestor| ancestor.is_service());
    match container.as_ref().map(Instance::class_name) {
        Some("Workspace") => RenderMode::Visible,
        Some("RenderedStorage") => RenderMode::CachedHidden,
        _ => RenderMode::NotRendered,
    }
}

pub struct ShadeCorePlugin;

fn report_class_diagnostics(output: Res<OutputSink>) {
    crate::custom::report_pending(&output);
}

impl Plugin for ShadeCorePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<ActiveGame>()
            .init_resource::<ScriptRuntimeSlot>()
            .init_resource::<crate::scripting::BootRuntimeSlot>()
            .init_resource::<CameraInputSettings>()
            .init_resource::<OutputSink>()
            .init_resource::<SceneDirector>()
            .init_resource::<ClientNetwork>()
            .init_resource::<parts::PartRenderer>()
            .init_resource::<textures::TextureCache>()
            .init_resource::<lights::LightRenderer>()
            .init_resource::<gui::GuiRenderer>()
            .init_resource::<gui::GuiFonts>()
            .init_resource::<gui_world::WorldGuiRenderer>()
            .init_resource::<gui_world::WorldGuiJobs>()
            .init_resource::<gui_world::WorldGuiChanges>()
            .init_resource::<viewport_frames::ViewportRenderer>()
            .init_resource::<medium::MediumRenderer>()
            .init_resource::<editable_images::EditableTextures>()
            .init_resource::<videos::VideoTextures>()
            .init_resource::<crate::input::InputCapture>()
            .init_resource::<crate::input::InputQueue>()
            .init_resource::<hooks::CameraOffset>()
            .init_resource::<hooks::GameCameraRig>()
            .init_resource::<display::DisplayControl>()
            .init_resource::<terrain::TerrainStreamer>()
            .add_plugins((crate::physics::ShadePhysicsPlugin, environment::EnvironmentPlugin, shad::ShadPlugin, medium::MediumPlugin, voxels::VoxelPlugin, blades::BladePlugin, shadow_dither::ShadowDitherPlugin, highlight::HighlightPlugin, glow::GlowPlugin, water::WaterPlugin, queries::AreaQueryPlugin, ray_queries::RayQueryPlugin, popups::PopupPlugin, light_effects::LightEffectsPlugin))
            .add_plugins((sky_image::SkyImagePlugin, volumetric_clouds::VolumetricCloudsPlugin))
            .add_plugins(overlap_box::OverlapRenderPlugin)
            .add_plugins(trails::TrailPlugin)
            .add_plugins(post_volumes::PostVolumePlugin)
            .add_plugins(timings::FrameTimingsPlugin)
            .add_plugins(view_caches::ViewCachePlugin)
            .add_plugins(view_gate::ViewGatePlugin)
            .insert_resource(ClearColor(Color::srgb(0.09, 0.09, 0.10)))
            .add_systems(Startup, spawn_render_world)
            .add_systems(Update, report_class_diagnostics)
            .add_systems(
                Update,
                (
                    (
                        process_scene_switches,
                        crate::input::collect_input,
                        crate::gui::input::process_gui_input,
                        crate::detector::process_detectors,
                        crate::scripting::dispatch_input,
                        crate::physics::pull_from_physics,
                        crate::physics::dispatch_touches,
                        frame_heartbeat,
                        step_scripts,
                        frame_pre_simulation,
                        crate::physics::push_to_physics,
                        crate::physics::sync_assemblies,
                        freecam_controller,
                        frame_pre_render,
                        crate::scripting::step_animations,
                        crate::physics::solve_welds,
                        step_sounds,
                        sync_camera,
                    )
                        .chain(),
                    (
                        environment::advance_time_of_day,
                        environment::gather_environment,
                        shad::poll_shader_graphs,
                        (nanite::evaluate_nanite, overlap_box::upload_overlap, parts::render_parts).chain(),
                        (medium::render_media, trails::render_trails).chain(),
                        (terrain::stream_terrain, voxels::render_voxels).chain(),
                        voxels::stamp_shores,
                        blades::render_blades,
                        (editable_images::sync_editable_images, videos::step_videos),
                        (gui_world::prepare_world_gui, popups::sync_popups, gui::render_gui, gui_world::settle_world_gui, viewport_frames::prepare_viewport_frames, preload::prepare_preloads).chain(),
                        (highlight::render_highlights, post_volumes::render_post_volumes),
                        glow::apply_glow,
                        lights::render_lights,
                        environment::apply_atmosphere,
                        environment::apply_sun,
                        environment::apply_sky,
                        environment::apply_camera_effects,
                        (crate::input::apply_mouse_behavior, crate::cursor::apply_cursor).chain(),
                        exit_when_requested,
                    )
                        .chain(),
                    (display::measure_frame_rate, display::apply_anti_aliasing, display::apply_window_settings, display::apply_window_look, display::apply_render_scale, hooks::follow_game_views, hooks::request_frame_captures, queries::dispatch_queries, display::open_window_when_requested, publish_memory_gauges, release_idle_meshes, ray_queries::dispatch_ray_batches, view_gate::gate_view),
                )
                    .chain(),
            )
            .add_systems(PostUpdate, skinning::sync_skins.before(bevy::transform::TransformSystems::Propagate))
            .add_systems(
                PostUpdate,
                viewport_frames::prune_light_cascades
                    .after(bevy::light::SimulationLightSystems::UpdateDirectionalLightCascades)
                    .before(bevy::light::SimulationLightSystems::UpdateLightFrusta),
            )
            .add_systems(Last, (close_on_exit, display::limit_frame_rate));
    }
}

fn spawn_render_world(mut commands: Commands) {
    commands.spawn((
        Camera3d::default(),
        GameCamera,
        Transform::default(),
        Projection::Perspective(PerspectiveProjection {
            fov: crate::instance::classes::DEFAULT_FIELD_OF_VIEW.to_radians(),
            ..default()
        }),
        Tonemapping::TonyMcMapface,
        Exposure::default(),
        AmbientLight::default(),
        bevy::camera::Hdr,
    ));
    commands.spawn((
        DirectionalLight { illuminance: 10_000.0, shadow_maps_enabled: true, ..default() },
        SunLight,
        Transform::from_xyz(30.0, 60.0, 20.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
}

fn freecam_controller(
    game: Res<ActiveGame>,
    mut settings: ResMut<CameraInputSettings>,
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    motion: Res<AccumulatedMouseMotion>,
    scroll: Res<AccumulatedMouseScroll>,
    time: Res<Time>,
) {
    if !settings.enabled {
        return;
    }
    let Some(camera) = game.current_camera() else {
        return;
    };
    if camera.camera_type() != CameraType::Freecam {
        return;
    }
    let mut cframe = camera.cframe();
    let mut changed = false;

    if mouse.pressed(MouseButton::Right) && motion.delta != Vec2::ZERO && !crate::gui::input::pointer_captured() {
        let look = cframe.look_vector();
        let mut yaw = (-look.x).atan2(-look.z);
        let mut pitch = look.y.clamp(-1.0, 1.0).asin();
        yaw -= motion.delta.x * settings.look_sensitivity;
        pitch = (pitch - motion.delta.y * settings.look_sensitivity).clamp(-MAX_PITCH, MAX_PITCH);
        cframe = CFrame::from_euler_angles_yxz(pitch, yaw, 0.0).with_position(cframe.position());
        changed = true;
    }

    let chord = keys.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight, KeyCode::SuperLeft, KeyCode::SuperRight, KeyCode::AltLeft, KeyCode::AltRight]);
    let axis = |positive: KeyCode, negative: KeyCode| {
        if chord {
            return 0.0;
        }
        (keys.pressed(positive) as i32 - keys.pressed(negative) as i32) as f32
    };
    let forward = axis(KeyCode::KeyW, KeyCode::KeyS);
    let right = axis(KeyCode::KeyD, KeyCode::KeyA);
    let up = axis(KeyCode::KeyE, KeyCode::KeyQ);
    let fast = keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight);
    let mut movement = cframe.look_vector() * forward + cframe.right_vector() * right + Vector3::Y_AXIS * up;
    if scroll.delta.y != 0.0 && !crate::gui::input::wheel_sunk() {
        if fast {
            let factor = SPEED_SCROLL_FACTOR.powf(scroll.delta.y.signum());
            settings.move_speed = (settings.move_speed * factor).clamp(MIN_MOVE_SPEED, MAX_MOVE_SPEED);
            settings.speed_changed = true;
        } else {
            movement = movement + cframe.look_vector() * (scroll.delta.y * SCROLL_STEP / time.delta_secs().max(1e-3) / settings.move_speed);
        }
    }
    if movement.magnitude() > 0.0 {
        let speed = settings.move_speed * if fast { settings.fast_multiplier } else { 1.0 };
        cframe = cframe + movement * (speed * time.delta_secs());
        changed = true;
    }
    if changed {
        camera.set_cframe(cframe);
    }
}

fn step_sounds(
    game: Res<ActiveGame>,
    project: Option<Res<crate::scene::ActiveProject>>,
    simulation: Res<crate::physics::SimulationSettings>,
    time: Res<Time>,
    mut was_running: Local<bool>,
) {
    if !simulation.enabled {
        if std::mem::take(&mut *was_running) {
            crate::sound::silence_all();
        }
        return;
    }
    *was_running = true;
    crate::sound::start_engine();
    let popups: Vec<Instance> = crate::popup::active().into_iter().map(|popup| popup.gui).collect();
    let listener = game.current_camera().map(|camera| camera.cframe()).unwrap_or(crate::datatypes::CFrame::IDENTITY);
    if game.0.is_none() && popups.is_empty() {
        return;
    }
    let root = project.as_ref().map(|project| project.vfs.root().to_path_buf());
    crate::sound::step(game.0.as_ref(), &popups, root.as_deref(), listener, time.delta_secs());
}

#[allow(clippy::too_many_arguments)]
fn publish_memory_gauges(
    time: Res<Time>,
    mut elapsed: Local<f32>,
    visuals: Query<(), With<parts::PartVisual>>,
    bodies: Query<(), With<crate::physics::AssemblyBody>>,
    materials: Res<Assets<shadow_dither::PartMaterial>>,
    meshes: Res<Assets<Mesh>>,
    images: Res<Assets<Image>>,
    textures: Res<textures::TextureCache>,
    gui: Res<gui::GuiRenderer>,
    entities: &bevy::ecs::entity::Entities,
) {
    *elapsed += time.delta_secs();
    if *elapsed < 0.5 {
        return;
    }
    *elapsed = 0.0;
    use crate::memory::{Gauge, set_gauge};
    set_gauge(Gauge::PartVisuals, visuals.iter().count());
    set_gauge(Gauge::PhysicsBodies, bodies.iter().count());
    set_gauge(Gauge::PartMaterials, materials.len());
    set_gauge(Gauge::GpuMeshes, meshes.len());
    set_gauge(Gauge::GpuImages, images.len());
    set_gauge(Gauge::Textures, textures.resident());
    set_gauge(Gauge::GuiElements, gui.element_count());
    set_gauge(Gauge::Entities, entities.count_spawned() as usize);
}

fn release_idle_meshes(time: Res<Time>, mut elapsed: Local<f32>, game: Res<ActiveGame>) {
    *elapsed += time.delta_secs();
    if *elapsed < 2.0 {
        return;
    }
    *elapsed = 0.0;
    let mut games = crate::memory::tracked_games();
    games.extend(game.0.clone());
    let in_use = crate::memory::meshes_in_use(&games);
    crate::mesh::release_idle_holds(&in_use);
}

fn sync_camera(game: Res<ActiveGame>, offset: Res<hooks::CameraOffset>, mut rig: ResMut<hooks::GameCameraRig>, mut cameras: Query<(&mut Transform, &mut Projection), With<GameCamera>>) {
    let Some(camera) = game.current_camera() else {
        return;
    };
    let (cframe, field_of_view) = camera.read(|state| (state.cframe, state.field_of_view));
    let base = cframe.to_transform();
    if rig.0 != base {
        rig.0 = base;
    }
    for (mut transform, mut projection) in &mut cameras {
        *transform = base * offset.0;
        if let Projection::Perspective(perspective) = projection.as_mut() {
            perspective.fov = field_of_view.to_radians();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::instance::{ClassHandle, DataModel};

    fn drive(camera_type: CameraType) -> (CFrame, CFrame) {
        let game = DataModel::new(None);
        let camera = game.current_camera().unwrap();
        camera.set_camera_type(camera_type);
        let before = camera.cframe();
        let mut app = App::new();
        let mut keys = ButtonInput::<KeyCode>::default();
        keys.press(KeyCode::KeyW);
        let mut mouse = ButtonInput::<MouseButton>::default();
        mouse.press(MouseButton::Right);
        let mut time = Time::<()>::default();
        time.advance_by(std::time::Duration::from_millis(100));
        app.insert_resource(ActiveGame(Some(game.instance().clone())))
            .insert_resource(CameraInputSettings::default())
            .insert_resource(keys)
            .insert_resource(mouse)
            .insert_resource(AccumulatedMouseMotion { delta: Vec2::new(40.0, 10.0) })
            .insert_resource(AccumulatedMouseScroll::default())
            .insert_resource(time)
            .add_systems(Update, freecam_controller);
        app.update();
        (before, camera.cframe())
    }

    #[test]
    fn scriptable_cameras_ignore_freecam_input() {
        let (before, after) = drive(CameraType::Scriptable);
        assert_eq!(before, after);
        let (before, after) = drive(CameraType::Freecam);
        assert_ne!(before, after);
    }
}
