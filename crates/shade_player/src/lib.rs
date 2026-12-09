use std::path::PathBuf;

use bevy::prelude::*;
use bevy::window::{PresentMode, WindowPosition, WindowResolution};
use shade_core::render::capture::{CapturePlugin, CaptureSettings};
use shade_core::project::Project;
use shade_core::scene::{ActiveProject, ClientNetwork, SceneDirector};
use shade_core::{OutputSink, ShadeCorePlugin};

pub fn run() {
    run_with(None);
}

pub fn run_packed(first: [u8; 32], second: [u8; 32]) {
    run_with(Some(shade_core::pack::combine_key(first, second)));
}

fn run_with(key: Option<[u8; 32]>) {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let root = args.first().filter(|first| !first.starts_with("--")).map(PathBuf::from).unwrap_or_else(default_root);
    let capture = match CaptureSettings::parse(&args) {
        Ok(capture) => capture,
        Err(error) => {
            eprintln!("{error}");
            std::process::exit(2);
        }
    };
    if let Err(error) = launch(key, root, false, capture) {
        eprintln!("{error}");
        std::process::exit(1);
    }
}

pub fn run_hosted(first: [u8; 32], second: [u8; 32], folder: Option<PathBuf>) -> i32 {
    shade_core::host::mark_hosted();
    match launch(Some(shade_core::pack::combine_key(first, second)), folder.unwrap_or_else(default_root), true, None) {
        Ok(AppExit::Success) => 0,
        Ok(AppExit::Error(code)) => code.get() as i32,
        Err(error) => {
            eprintln!("{error}");
            1
        }
    }
}

fn stop_when_host_asks(mut exit: MessageWriter<AppExit>) {
    if shade_core::host::stop_requested() {
        exit.write(AppExit::Success);
    }
}

fn launch(key: Option<[u8; 32]>, root: PathBuf, hosted: bool, capture: Option<CaptureSettings>) -> Result<AppExit, String> {
    if let Some(key) = key
        && root.join(shade_core::pack::PACK_FILE).exists()
    {
        shade_core::pack::mount(&root, key).map_err(|error| format!("Could not open the game data: {error}"))?;
    }
    let project = Project::open(&root).map_err(|error| format!("Could not open project at {}: {error}", root.display()))?;
    shade_core::extension::set_host(shade_core::extension::HostInfo::new(shade_core::extension::HostKind::Player).with_project(&project));
    shade_core::custom::load_project(project.root());
    let splash = shade_core::render::splash::wanted(&project);
    let title = project.settings().window_title(project.name());
    shade_core::render::display::set_window_defaults(title.clone(), project.settings().icon.clone());
    let root = project.root().to_path_buf();
    let active = ActiveProject::new(project).map_err(|error| format!("Could not load the shared or custom tree: {error}"))?;
    let deferred = shade_core::scene::defers_window(&active.shared);
    let window = match &capture {
        Some(capture) => Window {
            title,
            resolution: WindowResolution::new(capture.size.x, capture.size.y).with_scale_factor_override(1.0),
            resizable: false,
            decorations: false,
            present_mode: PresentMode::AutoNoVsync,
            position: WindowPosition::At(IVec2::ZERO),
            ..default()
        },
        None => Window { title, resolution: (1280, 720).into(), ..default() },
    };
    let mut app = App::new();
    let window_plugin = if deferred {
        WindowPlugin { primary_window: None, exit_condition: bevy::window::ExitCondition::DontExit, ..default() }
    } else {
        WindowPlugin { primary_window: Some(window.clone()), ..default() }
    };
    let plugins = DefaultPlugins.set(window_plugin).set(bevy::winit::WinitPlugin { run_on_any_thread: hosted, ..default() });
    app.insert_resource(OutputSink::compact());
    app.add_plugins(shade_extensions::plugins(plugins)).add_plugins(ShadeCorePlugin);
    if deferred {
        app.insert_resource(shade_core::render::display::DeferredWindow(Some(window)))
            .add_systems(Last, shade_core::render::display::exit_after_primary_closed);
    }
    if hosted {
        app.add_systems(Last, stop_when_host_asks);
    }
    if splash {
        app.add_plugins(shade_core::render::splash::SplashPlugin);
    }
    let display = shade_core::render::display::DisplayControl { window: capture.is_none() };
    if let Some(capture) = capture {
        app.add_plugins(CapturePlugin(capture));
    }
    shade_extensions::install(&mut app);
    if !shade_core::pack::is_mounted() {
        shade_core::typedefs::write_in_background(root);
    }
    Ok(app
        .insert_resource(ClientNetwork::new(true))
        .insert_resource(shade_core::SimulationSettings { enabled: true })
        .insert_resource(shade_core::scripting::ExitOnShutdown(true))
        .insert_resource(display)
        .insert_resource(active)
        .add_systems(Startup, boot)
        .run())
}

pub const DATA_FOLDER: &str = "game";

fn default_root() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|directory| directory.join(DATA_FOLDER)))
        .filter(|directory| directory.join(shade_core::project::PROJECT_FILE).exists())
        .unwrap_or_else(|| PathBuf::from("."))
}

fn boot(project: Res<ActiveProject>, director: Res<SceneDirector>, output: Res<OutputSink>, mut boot: ResMut<shade_core::scripting::BootRuntimeSlot>) {
    boot.0 = shade_core::scene::launch_boot_runtime(&project, &project.shared, &output, &director);
    director.set_catalog(project.project.scene_names());
    if let Err(error) = director.request_switch(project.project.start_scene()) {
        output.error(error);
    }
}
