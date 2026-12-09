use std::time::Duration;

use shade_core::extension::attach_network_extensions;
use shade_core::instance::game;
use shade_core::net::{NetworkHub, NetworkRole};
use shade_core::scene::launch_runtime;
use shade_core::scripting::run_api::FrameEvent;
use shade_core::scripting::{RuntimeConfig, ScriptRuntime};

const STOP_TIMEOUT: Duration = Duration::from_secs(3);

use crate::state::{PlaySession, StudioModal};
use crate::ui::StudioContext;

pub fn start(context: &mut StudioContext) {
    if context.state.is_playing() {
        return;
    }
    context.state.animation_editor.close();
    if let Err(error) = context.state.write_file_storage_now() {
        context.state.modal = Some(StudioModal::Error(format!("Could not write FileStorage before playing: {error}")));
        return;
    }
    if context.settings.output.clear_on_play {
        context.output.clear();
    }
    crate::ui::output::studio_note(&context.output, &format!("Playing scene <b>{}</b>", crate::ui::output::escape(&context.state.scene)));
    shade_core::extension::set_playing(true);
    context.director.set_studio(true);
    context.director.persistent_globals().clear();
    context.simulation.enabled = true;
    let vfs = Some(context.state.vfs.clone());
    let game = game::compose_client_game(&context.state.edit_game, &context.state.shared_tree, &context.state.custom_tree, vfs.clone());
    let server_game = game::compose_server_game(&context.state.server_tree, &context.state.shared_tree, &context.state.custom_tree, vfs);
    context.project.shared = context.state.shared_tree.clone();
    context.project.custom = context.state.custom_tree.clone();
    context.project.environment = Some(context.state.environment.clone());
    let server_hub = match NetworkHub::host("127.0.0.1:0") {
        Ok(hub) => {
            attach_network_extensions(&hub);
            Some(hub)
        }
        Err(error) => {
            context.output.error(format!("Local server could not listen: {error}"));
            None
        }
    };
    let server = server_hub.as_ref().and_then(|hub| {
        let config = RuntimeConfig::new(context.state.project.root(), context.output.clone(), context.director.clone())
            .with_role(NetworkRole::Server)
            .with_network(Some(hub.clone()))
            .with_environment(Some(context.state.environment.clone()))
            .in_studio(true)
            .with_threads(true);
        match ScriptRuntime::new(server_game, config) {
            Ok(runtime) => {
                runtime.start();
                Some(runtime)
            }
            Err(error) => {
                context.output.error(format!("Server runtime failed to start: {error}"));
                None
            }
        }
    });
    let client_hub = server_hub.as_ref().and_then(NetworkHub::local_addr).map(|address| {
        let hub = NetworkHub::connect(address.to_string());
        attach_network_extensions(&hub);
        hub
    });
    context.director.cancel();
    context.director.set_catalog(context.state.assets.scenes.clone());
    context.director.set_current_scene(Some(context.state.scene.clone()));
    context.network.shutdown();
    *context.network.connection.write() = client_hub.clone();
    context.network.auto_connect = false;
    shade_core::render::display::set_window_defaults(context.state.project.settings().window_title(context.state.project.name()), context.state.project.settings().icon.clone());
    context.boot.0 = shade_core::scene::launch_boot_runtime(&context.project, &context.state.shared_tree, &context.output, &context.director);
    context.runtime.0 = launch_runtime(&game, &context.project, &context.output, &context.director, Some(context.network.connection.clone()));
    shade_core::extension::notify_scene_started(&context.state.scene, &game);
    context.active.0 = Some(game.clone());
    context.state.select(None);
    context.state.renaming = None;
    context.state.picking = None;
    context.state.asset_picking = None;
    context.state.status = match server_hub.as_ref().and_then(NetworkHub::local_addr) {
        Some(address) => format!("Local server on {address}"),
        None => String::from("Offline"),
    };
    context.state.play = Some(PlaySession { game, server, server_hub, client_hub, started: std::time::Instant::now() });
}

pub fn stop(context: &mut StudioContext) {
    let Some(mut session) = context.state.play.take() else {
        return;
    };
    shade_core::extension::set_playing(false);
    if let Some(game) = context.active.0.clone() {
        let scene = context.director.current_scene().unwrap_or_else(|| context.state.scene.clone());
        shade_core::extension::notify_scene_ended(&scene, &game);
        shade_core::sar::scene_ended(&game);
    }
    context.director.persistent_globals().kept_sars().clear();
    let client = context.runtime.0.take();
    let boot = context.boot.0.take();
    let server = session.server.take();
    if let Some(runtime) = &server {
        shade_core::sar::scene_ended(runtime.game());
    }
    shade_core::popup::close_all();
    shade_core::scripting::messaging_api::clear();
    shade_core::host::clear_topics();
    shade_core::datasection::close_all();
    let connection = context.network.connection.write().take();
    let hubs: Vec<shade_core::net::NetworkHub> = [session.client_hub.take(), session.server_hub.take(), connection].into_iter().flatten().collect();
    context.simulation.enabled = false;
    context.director.cancel();
    let closing = [&client, &boot, &server].into_iter().any(|runtime| runtime.as_ref().is_some_and(ScriptRuntime::has_close_handlers));
    let finish = move || {
        if let Some(runtime) = &client {
            runtime.close(STOP_TIMEOUT);
        }
        if let Some(runtime) = &boot {
            runtime.close(STOP_TIMEOUT);
        }
        drop(boot);
        if let Some(runtime) = &server {
            runtime.close(STOP_TIMEOUT);
        }
        drop(client);
        drop(server);
        for hub in hubs {
            hub.shutdown();
        }
    };
    if closing {
        if let Err(error) = std::thread::Builder::new().name(String::from("shade-play-close")).spawn(finish) {
            context.output.warn(format!("Could not close the play session in the background: {error}"));
        }
    } else {
        finish();
    }
    context.active.0 = Some(context.state.edit_game.clone());
    context.state.select(None);
    context.state.renaming = None;
    context.state.picking = None;
    context.state.asset_picking = None;
    context.state.status = String::from("Stopped");
    crate::ui::output::studio_note(&context.output, &format!("Stopped play session after {}", crate::ui::output::duration_label(session.started.elapsed())));
}

pub fn shutdown_requested(context: &StudioContext) -> bool {
    let client = context.runtime.0.as_ref().is_some_and(ScriptRuntime::exit_requested);
    let server = context.state.play.as_ref().and_then(|play| play.server.as_ref()).is_some_and(ScriptRuntime::exit_requested);
    client || server
}

pub fn step_server(context: &mut StudioContext, delta: f64) {
    if let Some(server) = context.state.play.as_ref().and_then(|play| play.server.as_ref()) {
        server.fire_frame_event(FrameEvent::PreSimulation, delta);
        server.step();
        server.fire_frame_event(FrameEvent::Heartbeat, delta);
    }
    if let Some(play) = &mut context.state.play
        && let Some(active) = &context.active.0
        && active != &play.game
    {
        play.game = active.clone();
    }
}
