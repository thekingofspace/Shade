use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use bevy::prelude::{Res, ResMut, Resource};
use crossbeam_channel::{Receiver, Sender, unbounded};
use parking_lot::{Mutex, RwLock};

use crate::extension::attach_network_extensions;
use crate::instance::{DataModel, Instance, game};
use crate::environment::Environment;
use crate::net::{ConnectionSlot, NetworkHub, connection_slot};
use crate::output::OutputSink;
use crate::project::Project;
use crate::render::ActiveGame;
use crate::scripting::{RuntimeConfig, ScriptRuntime, ScriptRuntimeSlot};
use crate::tasks::spawn_blocking;
use crate::vfs::Vfs;

#[derive(Resource, Clone)]
pub struct ActiveProject {
    pub project: Project,
    pub vfs: Vfs,
    pub shared: Instance,
    pub custom: Instance,
    pub environment: Option<Environment>,
}

impl ActiveProject {
    pub fn new(project: Project) -> Result<Self, crate::project::ProjectError> {
        let vfs = project.vfs();
        let shared = project.load_shared()?;
        let custom = project.load_custom()?;
        let environment = Environment::load(project.root()).ok();
        Ok(Self { project, vfs, shared, custom, environment })
    }
}

struct LoadedScene {
    generation: u64,
    scene: String,
    result: Result<Instance, String>,
    notes: Vec<String>,
}

struct DirectorInner {
    persistent: crate::scripting::PersistentGlobals,
    studio: std::sync::atomic::AtomicBool,
    requested: Mutex<Option<String>>,
    transition_gui: Mutex<Option<Instance>>,
    current: Mutex<Option<String>>,
    catalog: RwLock<Vec<String>>,
    loading: Mutex<Option<String>>,
    generation: AtomicU64,
    loaded_tx: Sender<LoadedScene>,
    loaded_rx: Receiver<LoadedScene>,
}

#[derive(Resource, Clone)]
pub struct SceneDirector(Arc<DirectorInner>);

impl Default for SceneDirector {
    fn default() -> Self {
        let (loaded_tx, loaded_rx) = unbounded();
        Self(Arc::new(DirectorInner {
            persistent: crate::scripting::PersistentGlobals::default(),
            studio: std::sync::atomic::AtomicBool::new(false),
            requested: Mutex::new(None),
            transition_gui: Mutex::new(None),
            current: Mutex::new(None),
            catalog: RwLock::new(Vec::new()),
            loading: Mutex::new(None),
            generation: AtomicU64::new(0),
            loaded_tx,
            loaded_rx,
        }))
    }
}

impl SceneDirector {
    pub fn set_studio(&self, studio: bool) {
        self.0.studio.store(studio, Ordering::SeqCst);
    }

    pub fn is_studio(&self) -> bool {
        self.0.studio.load(Ordering::SeqCst)
    }

    pub fn persistent_globals(&self) -> crate::scripting::PersistentGlobals {
        self.0.persistent.clone()
    }

    pub fn set_catalog(&self, scenes: Vec<String>) {
        *self.0.catalog.write() = scenes;
    }

    pub fn catalog(&self) -> Vec<String> {
        self.0.catalog.read().clone()
    }

    pub fn has_scene(&self, scene: &str) -> bool {
        self.0.catalog.read().iter().any(|name| name == scene)
    }

    pub fn current_scene(&self) -> Option<String> {
        self.0.current.lock().clone()
    }

    pub fn set_current_scene(&self, scene: Option<String>) {
        *self.0.current.lock() = scene;
    }

    pub fn pending_request(&self) -> Option<String> {
        self.0.requested.lock().clone()
    }

    pub fn loading_scene(&self) -> Option<String> {
        self.0.loading.lock().clone()
    }

    pub fn request_switch(&self, scene: &str) -> Result<(), String> {
        if !self.has_scene(scene) {
            return Err(format!("Scene \"{scene}\" does not exist"));
        }
        let mut requested = self.0.requested.lock();
        if requested.is_some() || self.0.loading.lock().is_some() {
            return Err("A scene switch is already in progress".to_string());
        }
        *requested = Some(scene.to_string());
        Ok(())
    }

    pub fn set_transition_gui(&self, gui: Option<Instance>) {
        *self.0.transition_gui.lock() = gui;
    }

    pub fn transition_gui(&self) -> Option<Instance> {
        self.0.transition_gui.lock().clone()
    }

    pub fn is_switching(&self) -> bool {
        self.0.requested.lock().is_some() || self.0.loading.lock().is_some()
    }

    pub fn cancel(&self) {
        self.0.generation.fetch_add(1, Ordering::SeqCst);
        *self.0.requested.lock() = None;
        *self.0.loading.lock() = None;
        *self.0.transition_gui.lock() = None;
    }

    fn take_request(&self) -> Option<String> {
        self.0.requested.lock().take()
    }

    fn begin_loading(&self, project: &ActiveProject, scene: String) {
        *self.0.loading.lock() = Some(scene.clone());
        let generation = self.0.generation.load(Ordering::SeqCst);
        let sender = self.0.loaded_tx.clone();
        let project = project.clone();
        let kept = self.0.persistent.kept_sars().clone();
        spawn_blocking(move || {
            let result = project
                .project
                .load_scene(&scene, Some(project.vfs.clone()))
                .map(|loaded| game::compose_client_game(&loaded, &project.shared, &project.custom, Some(project.vfs.clone())))
                .map_err(|error| format!("Failed to load scene {scene}: {error}"));
            let notes = result.as_ref().map(|game| crate::sar::attach_kept(game, &kept)).unwrap_or_default();
            let _ = sender.send(LoadedScene { generation, scene, result, notes });
        });
    }

    fn take_loaded(&self) -> Option<LoadedScene> {
        let loaded = self.0.loaded_rx.try_recv().ok()?;
        if loaded.generation != self.0.generation.load(Ordering::SeqCst) {
            return None;
        }
        *self.0.loading.lock() = None;
        Some(loaded)
    }
}

#[derive(Resource, Clone)]
pub struct ClientNetwork {
    pub connection: ConnectionSlot,
    pub auto_connect: bool,
}

impl Default for ClientNetwork {
    fn default() -> Self {
        Self { connection: connection_slot(None), auto_connect: false }
    }
}

impl ClientNetwork {
    pub fn new(auto_connect: bool) -> Self {
        Self { connection: connection_slot(None), auto_connect }
    }

    pub fn hub(&self) -> Option<NetworkHub> {
        self.connection.read().clone()
    }

    pub fn shutdown(&self) {
        if let Some(hub) = self.connection.write().take() {
            hub.shutdown();
        }
    }

    fn connect_for(&mut self, game: &Instance) {
        if self.hub().is_some() || !self.auto_connect {
            return;
        }
        let address = game
            .cast::<DataModel>()
            .and_then(|game| game.networking())
            .map(|networking| networking.server_address())
            .unwrap_or_default();
        if address.trim().is_empty() {
            return;
        }
        let hub = NetworkHub::connect(address);
        attach_network_extensions(&hub);
        *self.connection.write() = Some(hub);
    }
}

pub fn apply_default_camera(game: &Instance) {
    let Some(workspace) = crate::instance::game::get_service(game, "Workspace").and_then(|workspace| workspace.cast::<crate::instance::Workspace>()) else {
        return;
    };
    let Some(kind) = crate::instance::ClassHandle::instance(&workspace).with_state(|state: &crate::instance::classes::WorkspaceState| state.default_camera_type) else {
        return;
    };
    if let Some(camera) = workspace.current_camera()
        && camera.camera_type() != kind
    {
        camera.set_camera_type(kind);
    }
}

pub fn launch_runtime(
    game: &Instance,
    project: &ActiveProject,
    output: &OutputSink,
    scenes: &SceneDirector,
    connection: Option<ConnectionSlot>,
) -> Option<ScriptRuntime> {
    let config = RuntimeConfig::new(project.project.root(), output.clone(), scenes.clone())
        .with_persistent(Some(scenes.persistent_globals()))
        .in_studio(scenes.is_studio())
        .with_connection(connection)
        .with_environment(project.environment.clone());
    apply_default_camera(game);
    match ScriptRuntime::new(game.clone(), config) {
        Ok(runtime) => {
            crate::scripting::sar_api::queue_kept(&runtime);
            runtime.start();
            Some(runtime)
        }
        Err(error) => {
            output.error(format!("Failed to start the script runtime: {error}"));
            None
        }
    }
}

pub fn launch_boot_runtime(project: &ActiveProject, shared: &Instance, output: &OutputSink, scenes: &SceneDirector) -> Option<ScriptRuntime> {
    let loading = crate::instance::game::get_service(shared, "LoadingService")?;
    if !loading.descendants().iter().any(|instance| instance.class_name() == "Script") {
        return None;
    }
    let game = crate::instance::game::compose_boot_game(shared, &project.custom, Some(project.vfs.clone()));
    let config = RuntimeConfig::new(project.project.root(), output.clone(), scenes.clone())
        .with_persistent(Some(scenes.persistent_globals()))
        .in_studio(scenes.is_studio())
        .with_environment(project.environment.clone())
        .for_loading().without_behaviours();
    match ScriptRuntime::new(game, config) {
        Ok(runtime) => {
            runtime.start_in("LoadingService");
            Some(runtime)
        }
        Err(error) => {
            output.error(format!("Failed to start LoadingService scripts: {error}"));
            None
        }
    }
}

pub fn defers_window(shared: &Instance) -> bool {
    crate::instance::game::get_service(shared, "LoadingService")
        .and_then(|service| service.with_state(|state: &crate::instance::classes::ScriptServiceState| state.defer_window))
        .unwrap_or(false)
}

pub fn process_scene_switches(
    director: Res<SceneDirector>,
    project: Option<Res<ActiveProject>>,
    mut network: ResMut<ClientNetwork>,
    output: Res<OutputSink>,
    mut runtime: ResMut<ScriptRuntimeSlot>,
    mut active: ResMut<ActiveGame>,
) {
    let Some(project) = project else {
        return;
    };
    if let Some(scene) = director.take_request() {
        runtime.0 = None;
        if let Some(previous) = active.0.as_ref() {
            crate::sar::scene_ended(previous);
        }
        if let (Some(previous), Some(name)) = (active.0.as_ref(), director.current_scene()) {
            crate::extension::notify_scene_ended(&name, previous);
        }
        if let Some(previous) = active.0.as_ref() {
            crate::gc::note(previous, previous.subtree_size(crate::gc::WEIGHT_LIMIT), crate::gc::Reason::SceneEnded);
        }
        director.begin_loading(&project, scene);
    }
    let Some(loaded) = director.take_loaded() else {
        return;
    };
    for note in &loaded.notes {
        output.error(note.clone());
    }
    match loaded.result {
        Ok(game) => {
            let scene = loaded.scene.clone();
            director.set_current_scene(Some(loaded.scene));
            network.connect_for(&game);
            runtime.0 = launch_runtime(&game, &project, &output, &director, Some(network.connection.clone()));
            crate::extension::notify_scene_started(&scene, &game);
            active.0 = Some(game);
            crate::render::view_gate::hold();
            director.set_transition_gui(None);
            crate::memory::release_soon();
        }
        Err(message) => {
            output.error(message);
            director.set_transition_gui(None);
        }
    }
}
