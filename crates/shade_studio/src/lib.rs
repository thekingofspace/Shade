mod animation_editor;
mod class_sync;
mod command_bar;
mod compile;
mod expose_panel;
mod gui_editor;
mod history;
mod host_templates;
mod ipc;
mod home;
mod modelling;
mod node_palette;
mod play;
mod plugins;
mod roblox;
mod roblox_studio;
mod script_files;
mod script_sync;
mod settings;
mod shader_editor;
mod sound_graph_editor;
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
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use bevy::window::WindowCloseRequested;
use bevy_egui::{EguiGlobalSettings, EguiPlugin, EguiPrimaryContextPass, PrimaryEguiContext};
use shade_core::ShadeCorePlugin;
use shade_core::scene::ClientNetwork;

use home::HomeState;
use settings::StudioSettings;
use state::{StudioState, load_project};

pub static LINKED_EXTENSIONS: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();

const SCREENSHOT_DELAY_FRAMES: u32 = 420;
const SCREENSHOT_EXIT_FRAMES: u32 = 30;

#[derive(Resource)]
struct AutoScreenshot {
    path: PathBuf,
    frames: u32,
    taken: bool,
}

#[derive(Default)]
struct Options {
    project: Option<PathBuf>,
    screenshot: Option<PathBuf>,
    autoplay: bool,
    select: Vec<String>,
    tool: Option<String>,
    tab: Option<String>,
    write_types: Option<PathBuf>,
    open_shader: Option<String>,
    open_sound_graph: Option<String>,
    animate: Option<String>,
}

fn parse_options() -> Options {
    let mut options = Options::default();
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--screenshot" => options.screenshot = args.next().map(PathBuf::from),
            "--play" => options.autoplay = true,
            "--select" => options.select.extend(args.next()),
            "--tool" => options.tool = args.next(),
            "--tab" => options.tab = args.next(),
            "--write-types" => options.write_types = args.next().map(PathBuf::from),
            "--open-shader" => options.open_shader = args.next(),
            "--open-sound-graph" => options.open_sound_graph = args.next(),
            "--animate" => options.animate = args.next(),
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

pub fn run_with_extensions(linked: &[&str]) {
    LINKED_EXTENSIONS.get_or_init(|| linked.iter().map(|name| name.to_string()).collect());
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    if arguments.first().map(String::as_str) == Some("ipc") {
        run_ipc_client(&arguments[1..]);
    }
    let options = parse_options();
    let mut settings = StudioSettings::load();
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
    if let Some(root) = options.project {
        match load_project(&root, false) {
            Ok(loaded) => commands_queue.push((loaded, options.autoplay)),
            Err(error) => {
                eprintln!("Could not open project at {}: {error}", root.display());
                std::process::exit(1);
            }
        }
    }
    for (loaded, autoplay) in commands_queue {
        settings.remember(&loaded.project);
        app.insert_resource(shade_core::scene::ActiveProject {
            project: loaded.project.clone(),
            vfs: loaded.vfs.clone(),
            shared: loaded.shared.clone(),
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
    if let Some(path) = options.screenshot {
        app.insert_resource(AutoScreenshot { path, frames: 0, taken: false }).add_systems(Update, auto_screenshot);
    }
    app.insert_resource(ClientNetwork::new(false))
        .insert_resource(settings)
        .init_resource::<HomeState>()
        .init_resource::<updates::Updates>()
        .add_systems(Startup, setup_ui_camera)
        .add_systems(
            EguiPrimaryContextPass,
            (
                ui::studio_ui.run_if(resource_exists::<StudioState>),
                home::home_ui.run_if(not(resource_exists::<StudioState>)),
            ),
        )
        .add_systems(Update, (request_close, settings::persist_settings, draw_selection, requested_screenshots))
        .run();
}

fn requested_screenshots(mut commands: Commands, state: Option<ResMut<StudioState>>) {
    if let Some(mut state) = state
        && let Some(path) = state.screenshot_request.take()
    {
        commands.spawn(Screenshot::primary_window()).observe(save_to_disk(path));
    }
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

fn draw_selection(mut gizmos: Gizmos, state: Option<Res<StudioState>>) {
    let Some(state) = state else {
        return;
    };
    for instance in state.selected_instances() {
        if let Some(model) = instance.cast::<shade_core::instance::Model>() {
            if let Some((cframe, size)) = model.oriented_bounding_box() {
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

fn auto_screenshot(mut screenshot: ResMut<AutoScreenshot>, mut commands: Commands) {
    screenshot.frames += 1;
    if !screenshot.taken && screenshot.frames >= SCREENSHOT_DELAY_FRAMES {
        screenshot.taken = true;
        commands.spawn(Screenshot::primary_window()).observe(save_to_disk(screenshot.path.clone()));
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
