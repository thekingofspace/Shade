use std::path::PathBuf;
use std::time::{Duration, Instant};

use shade_core::extension::attach_network_extensions;
use shade_core::instance::game;
use shade_core::net::{DEFAULT_PORT, NetworkHub, NetworkRole};
use shade_core::project::Project;
use shade_core::scene::SceneDirector;
use shade_core::scripting::{RuntimeConfig, ScriptRuntime};
use shade_core::OutputSink;

const TICK: Duration = Duration::from_micros(16_667);

struct Options {
    root: PathBuf,
    bind: String,
}

fn parse_options() -> Options {
    parse_arguments(std::env::args().skip(1).collect(), default_root())
}

fn parse_arguments(arguments: Vec<String>, mut root: PathBuf) -> Options {
    let mut bind = format!("0.0.0.0:{DEFAULT_PORT}");
    let mut args = arguments.into_iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--bind" => bind = args.next().unwrap_or(bind),
            other => root = PathBuf::from(other),
        }
    }
    Options { root, bind }
}

pub const DATA_FOLDER: &str = "server";

fn default_root() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|directory| directory.join(DATA_FOLDER)))
        .filter(|directory| directory.join(shade_core::project::PROJECT_FILE).exists())
        .unwrap_or_else(|| PathBuf::from("."))
}

fn fail(message: String) -> ! {
    eprintln!("{message}");
    std::process::exit(1);
}

pub fn run() {
    run_with(None);
}

pub fn run_packed(first: [u8; 32], second: [u8; 32]) {
    run_with(Some(shade_core::pack::combine_key(first, second)));
}

fn run_with(key: Option<[u8; 32]>) {
    bevy::log::tracing_subscriber::fmt().with_target(false).init();
    if let Err(error) = serve(key, parse_options(), false) {
        fail(error);
    }
}

pub fn run_hosted(first: [u8; 32], second: [u8; 32], folder: Option<PathBuf>, arguments: Vec<String>) -> i32 {
    shade_core::host::mark_hosted();
    let _ = bevy::log::tracing_subscriber::fmt().with_target(false).try_init();
    let options = parse_arguments(arguments, folder.unwrap_or_else(default_root));
    match serve(Some(shade_core::pack::combine_key(first, second)), options, true) {
        Ok(()) => 0,
        Err(error) => {
            eprintln!("{error}");
            1
        }
    }
}

fn serve(key: Option<[u8; 32]>, options: Options, hosted: bool) -> Result<(), String> {
    if let Some(key) = key
        && options.root.join(shade_core::pack::PACK_FILE).exists()
    {
        shade_core::pack::mount(&options.root, key).map_err(|error| format!("Could not open the server data: {error}"))?;
    }
    let project = Project::open(&options.root).map_err(|error| format!("Could not open project: {error}"))?;
    shade_core::extension::set_host(shade_core::extension::HostInfo::new(shade_core::extension::HostKind::Server).with_project(&project));
    shade_extensions::install_headless();
    shade_core::custom::load_project(project.root());
    if !shade_core::pack::is_mounted() {
        shade_core::typedefs::write_in_background(project.root().to_path_buf());
    }
    let server_tree = project.load_server().map_err(|error| format!("Could not load server: {error}"))?;
    let shared = project.load_shared().map_err(|error| format!("Could not load shared modules: {error}"))?;
    let custom = project.load_custom().map_err(|error| format!("Could not load the custom tree: {error}"))?;
    let vfs = project.vfs();
    let server_game = game::compose_server_game(&server_tree, &shared, &custom, Some(vfs));
    let environment = shade_core::environment::Environment::load(project.root()).ok();
    let hub = NetworkHub::host(&options.bind).map_err(|error| format!("Could not listen on {}: {error}", options.bind))?;
    attach_network_extensions(&hub);
    let output = OutputSink::compact();
    let config = RuntimeConfig::new(project.root(), output.clone(), SceneDirector::default())
        .with_role(NetworkRole::Server)
        .with_network(Some(hub.clone()))
        .with_environment(environment)
        .with_threads(true);
    let runtime = ScriptRuntime::new(server_game, config).map_err(|error| format!("Server runtime failed: {error}"))?;
    bevy::log::info!("Shade server for {} listening on {}", project.name(), hub.local_addr().map(|addr| addr.to_string()).unwrap_or(options.bind));
    runtime.start();
    let stopping = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    if !hosted {
        let stopping = stopping.clone();
        shade_core::tasks::spawn(async move {
            if tokio::signal::ctrl_c().await.is_ok() {
                stopping.store(true, std::sync::atomic::Ordering::SeqCst);
            }
        });
    }
    let mut next = Instant::now();
    let delta = TICK.as_secs_f64();
    loop {
        if stopping.load(std::sync::atomic::Ordering::SeqCst) || runtime.exit_requested() || shade_core::host::stop_requested() {
            bevy::log::info!("Shutting down");
            runtime.close(shade_core::scripting::CLOSE_TIMEOUT);
            shade_core::connection::shutdown_all("The server is shutting down", Duration::from_millis(300));
            hub.shutdown();
            return Ok(());
        }
        shade_core::custom::report_pending(&output);
        runtime.fire_frame_event(shade_core::scripting::run_api::FrameEvent::PreSimulation, delta);
        runtime.step();
        runtime.fire_frame_event(shade_core::scripting::run_api::FrameEvent::Heartbeat, delta);
        next += TICK;
        let now = Instant::now();
        if next > now {
            std::thread::sleep(next - now);
        } else {
            next = now;
        }
    }
}
