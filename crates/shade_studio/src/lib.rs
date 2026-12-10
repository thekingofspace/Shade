mod animation_editor;
mod appearance;
mod class_sync;
mod command_bar;
mod compile;
mod expose_panel;
mod extension_reload;
mod file_sync;
mod geometry;
mod graph_comments;
mod graph_text;
mod gui_editor;
mod history;
mod host_templates;
mod ipc;
mod home;
mod modelling;
mod node_palette;
mod packages;
mod play;
mod plugins;
mod roblox;
mod roblox_studio;
mod sar_export;
mod runtime_files;
mod script_files;
mod script_sync;
mod session;
mod settings;
mod shader_editor;
mod sound_graph_editor;
mod terrain_graph_editor;
mod state;
mod templates;
mod ui;
mod updates;
mod window_state;

use std::path::PathBuf;

use bevy::camera::CameraOutputMode;
use bevy::camera::visibility::RenderLayers;
use bevy::prelude::*;
use bevy::render::render_resource::BlendState;
use bevy::render::view::screenshot::{Screenshot, ScreenshotCaptured, save_to_disk};
use bevy::window::WindowCloseRequested;
use bevy_egui::{EguiGlobalSettings, EguiPlugin, EguiPrimaryContextPass, PrimaryEguiContext};
use shade_core::{GameCamera, ShadeCorePlugin};
use shade_core::scene::ClientNetwork;

use home::HomeState;
use settings::StudioSettings;
use state::{StudioState, load_project};

pub static LINKED_EXTENSIONS: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
pub static PROJECT_BUILD: std::sync::OnceLock<extension_reload::ProjectBuild> = std::sync::OnceLock::new();

const SCREENSHOT_DELAY_FRAMES: u32 = 420;
const SCREENSHOT_EXIT_FRAMES: u32 = 30;

#[derive(Resource)]
struct AutoScreenshot {
    path: PathBuf,
    viewport: bool,
    frames: u32,
    taken: bool,
}

#[derive(Default)]
struct Options {
    project: Option<PathBuf>,
    screenshot: Option<PathBuf>,
    screenshot_viewport: bool,
    autoplay: bool,
    select: Vec<String>,
    tool: Option<String>,
    tab: Option<String>,
    write_types: Option<PathBuf>,
    open_shader: Option<String>,
    open_sound_graph: Option<String>,
    open_terrain_graph: Option<String>,
    animate: Option<String>,
    resume: Option<PathBuf>,
}

fn parse_options() -> Options {
    let mut options = Options::default();
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--screenshot" => options.screenshot = args.next().map(PathBuf::from),
            "--screenshot-viewport" => {
                options.screenshot = args.next().map(PathBuf::from);
                options.screenshot_viewport = true;
            }
            "--play" => options.autoplay = true,
            "--select" => options.select.extend(args.next()),
            "--tool" => options.tool = args.next(),
            "--tab" => options.tab = args.next(),
            "--write-types" => options.write_types = args.next().map(PathBuf::from),
            "--open-shader" => options.open_shader = args.next(),
            "--open-sound-graph" => options.open_sound_graph = args.next(),
            "--open-terrain-graph" => options.open_terrain_graph = args.next(),
            "--animate" => options.animate = args.next(),
            "--resume" => options.resume = args.next().map(PathBuf::from),
            other => options.project = Some(PathBuf::from(other)),
        }
    }
    options
}

fn run_ipc_client(arguments: &[String]) -> ! {
    let [project, action, rest @ ..] = arguments else {
        eprintln!("usage: shade_studio ipc <project dir> <action> [json arguments]");
        eprintln!("actions: {}", ipc::ACTIONS.iter().map(|(name, _)| *name).collect::<Vec<_>>().join(", "));
        std::process::exit(2);
    };
    match ipc::client(std::path::Path::new(project), action, rest.first().map(String::as_str)) {
        Ok(result) => {
            println!("{result}");
            std::process::exit(0);
        }
        Err(error) => {
            eprintln!("{error}");
            std::process::exit(1);
        }
    }
}

pub fn run() {
    run_with_extensions(&[]);
}

pub fn run_project_build(linked: &[&str], fingerprint: &str, project: &str) {
    PROJECT_BUILD.get_or_init(|| extension_reload::ProjectBuild { fingerprint: fingerprint.to_string(), project: PathBuf::from(project) });
    run_with_extensions(linked);
}

pub fn run_with_extensions(linked: &[&str]) {
    LINKED_EXTENSIONS.get_or_init(|| linked.iter().map(|name| name.to_string()).collect());
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    if arguments.first().map(String::as_str) == Some("ipc") {
        run_ipc_client(&arguments[1..]);
    }
    let options = parse_options();
    let mut settings = StudioSettings::load();
    let mut resumed = options.resume.as_ref().map(|directory| (directory.clone(), session::read(directory)));
    if let Some((_, Ok(resumed))) = &resumed {
        if let Some(window) = &resumed.session.window {
            settings.window = window.clone();
        }
        if let Some(layout) = &resumed.session.layout {
            settings.layout = layout.clone();
        }
    }
    let remember_window = options.screenshot.is_none();
    let initial_window = if remember_window { settings.window.clone() } else { settings::WindowState::default() };
    shade_core::extension::set_host(shade_core::extension::HostInfo::new(shade_core::extension::HostKind::Studio));
    let mut app = App::new();
    app.add_plugins(shade_extensions::plugins(DefaultPlugins.set(WindowPlugin {
        primary_window: Some(window_state::primary_window(&initial_window)),
        close_when_requested: false,
        ..default()
    })))
    .add_plugins(EguiPlugin::default())
    .add_plugins(ShadeCorePlugin)
    .add_plugins(window_state::WindowStatePlugin { remember: remember_window, initial: initial_window });
    shade_extensions::install(&mut app);
    if let Some(directory) = &options.write_types {
        for diagnostic in shade_core::custom::load_project(directory) {
            eprintln!("{}", diagnostic.text());
        }
        match shade_core::typedefs::write_to(directory) {
            Ok(()) => println!("Wrote {}", directory.join(shade_core::typedefs::TYPES_FILE).display()),
            Err(error) => {
                eprintln!("Could not write types: {error}");
                std::process::exit(1);
            }
        }
        return;
    }

    let mut commands_queue = Vec::new();
    let mut restore = None;
    let mut notes: Vec<(shade_core::output::OutputLevel, String)> = Vec::new();
    if let Some(root) = options.project {
        let mut loaded = None;
        match resumed.take() {
            Some((_, Ok(snapshot))) => match session::load_project(&snapshot) {
                Ok(project) => {
                    loaded = Some(project);
                    restore = Some(snapshot);
                }
                Err(error) => {
                    notes.push((shade_core::output::OutputLevel::Error, restore_failure(&snapshot.directory, &error)));
                    resumed = Some((snapshot.directory.clone(), Err(error)));
                }
            },
            Some((directory, Err(error))) => {
                notes.push((shade_core::output::OutputLevel::Error, restore_failure(&directory, &error)));
                resumed = Some((directory, Err(error)));
            }
            None => {}
        }
        let loaded = match loaded {
            Some(loaded) => loaded,
            None => match load_project(&root, false) {
                Ok(loaded) => loaded,
                Err(error) => {
                    eprintln!("Could not open project at {}: {error}", root.display());
                    std::process::exit(1);
                }
            },
        };
        commands_queue.push((loaded, options.autoplay));
    }
    if let Some(snapshot) = &restore {
        let output = app.world().resource::<shade_core::output::OutputSink>().clone();
        output.restore(snapshot.session.output.iter().cloned().map(session::OutputLine::into_entry).collect());
        if let Some(speed) = snapshot.session.camera_speed
            && let Some(mut camera) = app.world_mut().get_resource_mut::<shade_core::CameraInputSettings>()
        {
            camera.move_speed = speed;
        }
    }
    for (loaded, autoplay) in commands_queue {
        settings.remember(&loaded.project);
        app.insert_resource(shade_core::scene::ActiveProject {
            project: loaded.project.clone(),
            vfs: loaded.vfs.clone(),
            shared: loaded.shared.clone(),
            custom: loaded.custom.clone(),
            environment: Some(loaded.environment.clone()),
        })
        .insert_resource(shade_core::ActiveGame(Some(loaded.game.clone())));
        let mut state = StudioState::new(loaded);
        state.autoplay = autoplay;
        let found: Vec<shade_core::instance::Instance> = state
            .edit_game
            .descendants()
            .into_iter()
            .filter(|instance| options.select.iter().any(|name| name == &instance.name()))
            .collect();
        state.reveal = found.last().cloned();
        state.select_many(found, false);
        if let Some(tool) = options.tool.as_deref() {
            state.ribbon = state::RibbonTab::Modelling;
            state.modelling.tool = modelling::Tool::ALL
                .into_iter()
                .find(|candidate| candidate.label().eq_ignore_ascii_case(tool))
                .unwrap_or_default();
        }
        if let Some(relative) = &options.open_shader {
            let root = state.vfs.root().to_path_buf();
            let path = root.join(relative);
            match std::fs::read(&path).map_err(|error| error.to_string()).and_then(|bytes| shade_core::shading::ShaderGraph::parse(&bytes)) {
                Ok(graph) => state.shader_editors.push(shader_editor::ShaderEditor::open(path, Some(&root), graph)),
                Err(error) => eprintln!("Could not open {}: {error}", path.display()),
            }
        }
        if let Some(relative) = &options.open_sound_graph {
            let root = state.vfs.root().to_path_buf();
            let path = root.join(relative);
            match std::fs::read(&path).map_err(|error| error.to_string()).and_then(|bytes| shade_core::sound::graph::SoundGraph::parse(&bytes)) {
                Ok(graph) => state.sound_graph_editors.push(sound_graph_editor::SoundGraphEditor::open(path, root, graph)),
                Err(error) => eprintln!("Could not open {}: {error}", path.display()),
            }
        }
        if let Some(relative) = &options.open_terrain_graph {
            let root = state.vfs.root().to_path_buf();
            let path = root.join(relative);
            match std::fs::read(&path).map_err(|error| error.to_string()).and_then(|bytes| shade_core::voxel::terrain::TerrainGraph::parse(&bytes)) {
                Ok(graph) => state.terrain_graph_editors.push(terrain_graph_editor::TerrainGraphEditor::open(path, graph)),
                Err(error) => eprintln!("Could not open {}: {error}", path.display()),
            }
        }
        if let Some(relative) = &options.animate {
            let model = state.selection.as_ref().and_then(|instance| {
                instance.cast::<shade_core::instance::Model>().or_else(|| instance.ancestors().find_map(|ancestor| ancestor.cast::<shade_core::instance::Model>()))
            });
            state.animation_editor.open = true;
            state.animation_editor.set_rig(model);
            let path = state.project.assets_dir().join(relative);
            match std::fs::read(&path).map_err(|error| error.to_string()).and_then(|bytes| shade_core::animation::AnimationData::parse(&bytes)) {
                Ok(data) => state.animation_editor.load(data.name.clone(), data),
                Err(error) => eprintln!("Could not open {}: {error}", path.display()),
            }
        }
        if let Some(snapshot) = restore.take() {
            for note in session::apply(&mut state, snapshot) {
                notes.push((shade_core::output::OutputLevel::Info, note));
            }
        } else if let Some((directory, Err(_))) = &resumed {
            state.reload.resume = Some(session::fallback(directory));
        }
        if let Some(tab) = options.tab.as_deref() {
            state.ribbon = match tab.to_ascii_lowercase().as_str() {
                "home" => state::RibbonTab::Home,
                "modelling" => state::RibbonTab::Modelling,
                "plugins" => state::RibbonTab::Plugins,
                _ => state::RibbonTab::Plugin(crate::plugins::ribbon_tab_id(tab)),
            };
        }
        app.insert_resource(state);
    }
    if !notes.is_empty() {
        let output = app.world().resource::<shade_core::output::OutputSink>().with_source("Extensions");
        for (level, note) in notes {
            output.write(level, note, false, None);
        }
    }
    if let Some(path) = options.screenshot {
        app.insert_resource(AutoScreenshot { path, viewport: options.screenshot_viewport, frames: 0, taken: false }).add_systems(Update, auto_screenshot);
    }
    app.insert_resource(ClientNetwork::new(false))
        .insert_resource(settings)
        .init_resource::<HomeState>()
        .init_resource::<appearance::Appearance>()
        .init_resource::<updates::Updates>()
        .add_systems(Startup, setup_ui_camera)
        .add_systems(
            EguiPrimaryContextPass,
            (
                ui::studio_ui.run_if(resource_exists::<StudioState>),
                home::home_ui.run_if(not(resource_exists::<StudioState>)),
            ),
        )
        .insert_gizmo_config(OverlayGizmos, GizmoConfig { depth_bias: -1.0, ..default() })
        .add_systems(Update, (request_close, settings::persist_settings, draw_selection, requested_screenshots))
        .run();
}

fn restore_failure(directory: &std::path::Path, error: &str) -> String {
    format!(
        "Could not restore the session after reloading extensions: {error}. Opened the project from disk instead; the unsaved trees are kept in {}",
        directory.display()
    )
}

fn requested_screenshots(mut commands: Commands, state: Option<ResMut<StudioState>>, cameras: Query<&Camera, With<GameCamera>>) {
    if let Some(mut state) = state
        && let Some((path, viewport)) = state.screenshot_request.take()
    {
        take_screenshot(&mut commands, path, viewport.then(|| viewport_area(&cameras)).flatten());
    }
}

fn viewport_area(cameras: &Query<&Camera, With<GameCamera>>) -> Option<(UVec2, UVec2)> {
    cameras.iter().find_map(|camera| camera.viewport.as_ref().map(|viewport| (viewport.physical_position, viewport.physical_size)))
}

fn take_screenshot(commands: &mut Commands, path: PathBuf, area: Option<(UVec2, UVec2)>) {
    let Some((position, size)) = area else {
        commands.spawn(Screenshot::primary_window()).observe(save_to_disk(path));
        return;
    };
    commands.spawn(Screenshot::primary_window()).observe(move |captured: On<ScreenshotCaptured>| {
        let image = captured.image.clone();
        let path = path.clone();
        std::thread::spawn(move || {
            let saved = image
                .try_into_dynamic()
                .map_err(|error| error.to_string())
                .map(|full| {
                    let x = position.x.min(full.width().saturating_sub(1));
                    let y = position.y.min(full.height().saturating_sub(1));
                    let width = size.x.min(full.width() - x).max(1);
                    let height = size.y.min(full.height() - y).max(1);
                    full.crop_imm(x, y, width, height).to_rgb8()
                })
                .and_then(|cropped| cropped.save(&path).map_err(|error| error.to_string()));
            if let Err(error) = saved {
                error!("could not save screenshot to {}: {error}", path.display());
            }
        });
    });
}

fn setup_ui_camera(mut commands: Commands, mut settings: ResMut<EguiGlobalSettings>) {
    settings.auto_create_primary_context = false;
    commands.spawn((
        PrimaryEguiContext,
        Camera2d,
        RenderLayers::none(),
        Camera {
            order: 1,
            output_mode: CameraOutputMode::Write {
                blend_state: Some(BlendState::ALPHA_BLENDING),
                clear_color: ClearColorConfig::None,
            },
            clear_color: ClearColorConfig::Custom(Color::NONE),
            ..default()
        },
    ));
}

const MODEL_OUTLINE_MARGIN: f32 = 0.1;
const TRAIL_POINT_RADIUS: f32 = 0.15;

const REGION_COLOR: Color = Color::srgb(1.0, 0.62, 0.2);
const REGION_DIM: Color = Color::srgb(0.75, 0.5, 0.25);

fn draw_region(gizmos: &mut Gizmos, layer: &shade_core::instance::Instance, color: Color) {
    let (Some(state), Some(region)) = (shade_core::instance::overlap::layer_state(layer), shade_core::instance::overlap::layer_region(layer)) else {
        return;
    };
    if state.base {
        return;
    }
    let half = state.size.to_vec3() * 0.5;
    let rotation = Quat::from_mat3(&region.rotation);
    let center = region.position;
    let flat = rotation * Quat::from_rotation_x(std::f32::consts::FRAC_PI_2);
    match state.shape {
        shade_core::enums::LayerShape::Box => {
            gizmos.cube(Transform { translation: center, rotation, scale: state.size.to_vec3() }, color);
        }
        shade_core::enums::LayerShape::Sphere => {
            gizmos.ellipse(Isometry3d::new(center, rotation), Vec2::new(half.x, half.y), color).resolution(48);
            gizmos.ellipse(Isometry3d::new(center, flat), Vec2::new(half.x, half.z), color).resolution(48);
            gizmos.ellipse(Isometry3d::new(center, rotation * Quat::from_rotation_y(std::f32::consts::FRAC_PI_2)), Vec2::new(half.z, half.y), color).resolution(48);
        }
        shade_core::enums::LayerShape::Cylinder => {
            let up = rotation * Vec3::Y * half.y;
            for offset in [up, -up] {
                gizmos.ellipse(Isometry3d::new(center + offset, flat), Vec2::new(half.x, half.z), color).resolution(48);
            }
            for side in [rotation * Vec3::X * half.x, rotation * Vec3::NEG_X * half.x, rotation * Vec3::Z * half.z, rotation * Vec3::NEG_Z * half.z] {
                gizmos.line(center + side - up, center + side + up, color);
            }
        }
    }
}

#[derive(Default, Reflect, GizmoConfigGroup)]
struct OverlayGizmos;

fn draw_trail(overlay: &mut Gizmos<OverlayGizmos>, instance: &shade_core::instance::Instance, primary: bool) {
    let Some((first, second)) = shade_core::instance::trail::world_points(instance) else {
        return;
    };
    let (first, second) = (first.to_vec3(), second.to_vec3());
    overlay.line(first, second, if primary { Color::srgb(1.0, 0.6, 0.3) } else { Color::srgb(1.0, 0.75, 0.55) });
    overlay.sphere(Isometry3d::from_translation(first), TRAIL_POINT_RADIUS, Color::srgb(0.3, 0.9, 0.45));
    overlay.sphere(Isometry3d::from_translation(second), TRAIL_POINT_RADIUS, Color::srgb(0.95, 0.35, 0.35));
}

fn draw_selection(mut gizmos: Gizmos, mut overlay: Gizmos<OverlayGizmos>, state: Option<Res<StudioState>>) {
    let Some(state) = state else {
        return;
    };
    for instance in state.selected_instances() {
        if shade_core::instance::overlap::is_layer(&instance) {
            draw_region(&mut gizmos, &instance, REGION_COLOR);
            continue;
        }
        if shade_core::instance::overlap::is_overlap_box(&instance) {
            for layer in shade_core::instance::overlap::layers(&instance) {
                draw_region(&mut gizmos, &layer, REGION_DIM);
            }
        }
        if instance.class_name() == "Trail" {
            draw_trail(&mut overlay, &instance, state.selection.as_ref() == Some(&instance));
            continue;
        }
        if let Some(terrain) = instance.with_state(|terrain: &shade_core::instance::voxel::TerrainGeneratorState| terrain.clone()) {
            let space = shade_core::scripting::terrain_api::space_of(&terrain.cframe);
            let yaw = space.sin.atan2(space.cos);
            let mut transform = Transform::from_translation(space.origin).with_rotation(Quat::from_rotation_y(yaw));
            transform.scale = terrain.size.to_vec3().abs();
            if terrain.mode == shade_core::enums::TerrainMode::Streaming {
                transform.scale.x = terrain.streaming_radius * 2.0;
                transform.scale.z = terrain.streaming_radius * 2.0;
            }
            gizmos.cube(transform, Color::srgb(0.55, 0.85, 0.45));
            continue;
        }
        if let Some(model) = instance.cast::<shade_core::instance::Model>() {
            if let Some((cframe, size)) = state.geometry.oriented_bounding_box(&model) {
                let mut transform = cframe.to_transform();
                transform.scale = size.to_vec3() + Vec3::splat(MODEL_OUTLINE_MARGIN);
                let primary = state.selection.as_ref() == Some(&instance);
                gizmos.cube(transform, if primary { Color::srgb(0.25, 0.75, 1.0) } else { Color::srgb(0.5, 0.82, 1.0) });
            }
            continue;
        }
        let Some(part) = instance.cast::<shade_core::instance::BasePart>() else {
            continue;
        };
        let (cframe, size) = part.read(|state| (state.cframe, state.size));
        let mut transform = cframe.to_transform();
        transform.scale = size.to_vec3() * 1.02;
        let primary = state.selection.as_ref() == Some(&instance);
        gizmos.cube(transform, if primary { Color::srgb(0.2, 0.6, 1.0) } else { Color::srgb(0.45, 0.75, 1.0) });
    }
}

fn auto_screenshot(mut screenshot: ResMut<AutoScreenshot>, mut commands: Commands, cameras: Query<&Camera, With<GameCamera>>) {
    screenshot.frames += 1;
    if !screenshot.taken && screenshot.frames >= SCREENSHOT_DELAY_FRAMES {
        screenshot.taken = true;
        let area = if screenshot.viewport { viewport_area(&cameras) } else { None };
        take_screenshot(&mut commands, screenshot.path.clone(), area);
    }
    if screenshot.frames >= SCREENSHOT_DELAY_FRAMES + SCREENSHOT_EXIT_FRAMES {
        commands.write_message(AppExit::Success);
    }
}

fn request_close(
    mut requests: MessageReader<WindowCloseRequested>,
    state: Option<ResMut<StudioState>>,
    settings: Res<StudioSettings>,
    mut commands: Commands,
) {
    if requests.read().next().is_none() {
        return;
    }
    match state {
        Some(mut state) if state.dirty => {
            state.modal = Some(state::StudioModal::UnsavedChanges(state::Navigation::Exit));
        }
        _ => {
            settings.save_in_background();
            commands.write_message(AppExit::Success);
        }
    }
}
