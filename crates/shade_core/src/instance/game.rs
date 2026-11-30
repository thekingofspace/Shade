use super::class::{ServiceScope, service_classes};
use super::classes::{CAMERA, DATA_MODEL, FILE_STORAGE, LIGHTING_SERVICE, WORKSPACE};
use super::{Camera, ClassHandle, FileStorage, Instance, Skybox, Workspace};
use crate::vfs::Vfs;

pub const GAME_NAME: &str = "Game";
pub const SERVER_NAME: &str = "Server";
pub const SHARED_NAME: &str = "Shared";

fn named_root(name: &str) -> Instance {
    let root = Instance::new_of(&DATA_MODEL);
    root.set_name_raw(name.to_string());
    root
}

fn ensure_scoped(root: &Instance, include: impl Fn(ServiceScope) -> bool) {
    for class in service_classes(include) {
        if root.find_first_child_of_class(class.name).is_none() {
            Instance::new_of(class).attach_unchecked(root);
        }
    }
}

pub fn remove_services(root: &Instance, remove: impl Fn(ServiceScope) -> bool) {
    for child in root.children() {
        if child.is_service() && remove(child.class().meta.scope) {
            child.reparent_detached();
        }
    }
}

pub fn empty_game() -> Instance {
    named_root(GAME_NAME)
}

pub fn new_scene_game(vfs: Option<Vfs>) -> Instance {
    let game = empty_game();
    ensure_scene_services(&game, vfs);
    if let Some(lighting) = game.find_first_child_of_class(LIGHTING_SERVICE.name) {
        Skybox::new().attach_unchecked(&lighting);
    }
    game
}

pub fn new_game(vfs: Option<Vfs>) -> Instance {
    let game = new_scene_game(None);
    ensure_scoped(&game, ServiceScope::in_shared);
    attach_vfs(&game, vfs);
    game
}

pub fn attach_vfs(game: &Instance, vfs: Option<Vfs>) {
    if let Some(storage) = game.find_first_child_of_class(FILE_STORAGE.name).and_then(|storage| storage.cast::<FileStorage>()) {
        storage.clear_all_children();
        storage.set_vfs(vfs);
    }
}

pub fn new_shared_tree() -> Instance {
    let shared = named_root(SHARED_NAME);
    ensure_shared_services(&shared);
    shared
}

pub fn new_server_game() -> Instance {
    let server = named_root(SERVER_NAME);
    ensure_server_services(&server);
    server
}

pub fn ensure_shared_services(shared: &Instance) {
    ensure_scoped(shared, ServiceScope::in_shared);
}

pub fn ensure_server_services(server: &Instance) {
    ensure_scoped(server, ServiceScope::in_server);
}

pub fn ensure_services(game: &Instance, vfs: Option<Vfs>) {
    ensure_scene_services(game, None);
    ensure_scoped(game, ServiceScope::in_shared);
    attach_vfs(game, vfs);
}

pub fn ensure_scene_services(game: &Instance, _vfs: Option<Vfs>) {
    ensure_scoped(game, ServiceScope::in_scene);
    let Some(workspace) = game.find_first_child_of_class(WORKSPACE.name).and_then(|workspace| workspace.cast::<Workspace>())
    else {
        return;
    };
    if workspace.current_camera().is_none() {
        let camera = workspace
            .find_first_child_of_class(CAMERA.name)
            .and_then(|camera| camera.cast::<Camera>())
            .unwrap_or_else(|| {
                let camera = Camera::new();
                camera.attach_unchecked(workspace.instance());
                camera
            });
        workspace.set_current_camera(Some(&camera));
    }
}

fn attach_shared(target: &Instance, shared: &Instance) {
    remove_services(target, ServiceScope::in_shared);
    for service in shared.children() {
        if service.is_service() && service.class().meta.scope.in_shared() {
            service.deep_clone().attach_unchecked(target);
        }
    }
    ensure_scoped(target, ServiceScope::in_shared);
}

pub fn compose_client_game(scene: &Instance, shared: &Instance, vfs: Option<Vfs>) -> Instance {
    let game = scene.deep_clone();
    remove_services(&game, |scope| scope == ServiceScope::Studio);
    attach_shared(&game, shared);
    attach_vfs(&game, vfs);
    game
}

pub fn compose_boot_game(shared: &Instance, vfs: Option<Vfs>) -> Instance {
    let game = empty_game();
    ensure_scene_services(&game, None);
    attach_shared(&game, shared);
    attach_vfs(&game, vfs);
    game
}

pub fn compose_server_game(server_tree: &Instance, shared: &Instance, vfs: Option<Vfs>) -> Instance {
    let server = server_tree.deep_clone();
    server.set_name_raw(SERVER_NAME.to_string());
    remove_services(&server, |scope| !scope.in_server());
    ensure_server_services(&server);
    attach_shared(&server, shared);
    attach_vfs(&server, vfs);
    server
}

pub fn get_service(game: &Instance, class_name: &str) -> Option<Instance> {
    game.children()
        .into_iter()
        .find(|child| child.is_service() && child.class_name() == class_name)
}

pub fn current_camera(game: &Instance) -> Option<Camera> {
    game.find_first_child_of_class(WORKSPACE.name)?.cast::<Workspace>()?.current_camera()
}
