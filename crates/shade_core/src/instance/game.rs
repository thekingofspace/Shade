use super::class::{ServiceScope, service_classes};
use super::classes::{CAMERA, DATA_MODEL, FILE_STORAGE, GAME_STORAGE, LIGHTING_SERVICE, WORKSPACE};
use super::{Camera, ClassHandle, FileStorage, Instance, Skybox, Workspace};
use crate::vfs::Vfs;

pub const GAME_NAME: &str = "Game";
pub const SERVER_NAME: &str = "Server";
pub const SHARED_NAME: &str = "Shared";
pub const CUSTOM_NAME: &str = "Custom";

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

pub fn empty_game_with_uuid(uuid: uuid::Uuid) -> Instance {
    let root = Instance::with_uuid(&DATA_MODEL, if uuid.is_nil() { uuid::Uuid::new_v4() } else { uuid });
    root.set_name_raw(GAME_NAME.to_string());
    root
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

pub fn new_custom_tree() -> Instance {
    let custom = named_root(CUSTOM_NAME);
    ensure_custom_services(&custom);
    custom
}

pub fn ensure_custom_services(custom: &Instance) {
    for child in custom.children() {
        if child.is_service() && child.class().meta.custom.is_none() {
            child.reparent_detached();
        }
    }
    ensure_scoped(custom, ServiceScope::in_custom);
}

pub fn is_custom_panel_service(instance: &Instance) -> bool {
    instance.is_service() && instance.class().meta.scope.in_custom()
}

pub fn custom_leftovers(custom: &Instance) -> Vec<Instance> {
    custom
        .children()
        .into_iter()
        .filter(|child| !is_custom_panel_service(child) && !child.class().meta.custom.is_some_and(|shape| shape.placeholder))
        .collect()
}

pub struct ServiceMove {
    pub instance: Instance,
    pub from: Instance,
    pub index: Option<usize>,
    pub adopted: bool,
}

pub fn settle_custom_services(custom: &Instance, others: &[Instance]) -> Vec<ServiceMove> {
    let mut strays: Vec<(usize, Instance)> = others
        .iter()
        .flat_map(Instance::children)
        .filter(is_custom_panel_service)
        .map(|stray| (stray.subtree_size(usize::MAX), stray))
        .collect();
    strays.sort_by_key(|(size, _)| std::cmp::Reverse(*size));
    let mut moves = Vec::new();
    for (_, stray) in strays {
        let Some(from) = stray.parent() else {
            continue;
        };
        let index = stray.child_index();
        let adopted = custom.find_first_child_of_class(stray.class_name()).is_none();
        let target = adopted.then_some(custom);
        if stray.move_service(target, None).is_ok() {
            moves.push(ServiceMove { instance: stray, from, index, adopted });
        }
    }
    moves
}

pub fn describe_settled(moves: &[ServiceMove]) -> Vec<String> {
    moves
        .iter()
        .map(|moved| {
            let tree = match moved.from.name().as_str() {
                SHARED_NAME => String::from("the shared tree"),
                SERVER_NAME => String::from("the server tree"),
                _ => String::from("the scene"),
            };
            if moved.adopted {
                format!("{} is a `service custom` service now, so it moved with its children from {tree} into the Custom panel", moved.instance.name())
            } else {
                format!("{} is a `service custom` service now and the Custom panel already has one, so the copy in {tree} was removed", moved.instance.name())
            }
        })
        .collect()
}

fn reaches(scope: ServiceScope, server: bool) -> bool {
    scope.custom_reach().is_some_and(|reach| if server { reach.server() } else { reach.client() })
}

fn attach_custom(target: &Instance, custom: &Instance, server: bool) {
    remove_services(target, ServiceScope::in_custom);
    for service in custom.children() {
        if service.is_service() && reaches(service.class().meta.scope, server) && target.find_first_child_of_class(service.class_name()).is_none() {
            service.deep_clone_keeping_seeds().attach_unchecked(target);
        }
    }
    ensure_scoped(target, |scope| reaches(scope, server));
}

pub fn ensure_server_services(server: &Instance) {
    remove_services(server, |scope| scope == ServiceScope::Client);
    ensure_scoped(server, ServiceScope::in_server);
}

pub fn ensure_services(game: &Instance, vfs: Option<Vfs>) {
    ensure_scene_services(game, None);
    ensure_scoped(game, ServiceScope::in_shared);
    attach_vfs(game, vfs);
}

pub fn ensure_scene_services(game: &Instance, _vfs: Option<Vfs>) {
    remove_services(game, |scope| scope == ServiceScope::Server);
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
            service.deep_clone_keeping_seeds().attach_unchecked(target);
        }
    }
    ensure_scoped(target, ServiceScope::in_shared);
}

pub fn strip_server_only_scripts(root: &Instance) {
    for script in root.descendants().into_iter().filter(super::classes::is_server_only_script) {
        script.reparent_detached();
    }
}

pub fn compose_client_game(scene: &Instance, shared: &Instance, custom: &Instance, vfs: Option<Vfs>) -> Instance {
    let game = scene.deep_clone_keeping_seeds();
    remove_services(&game, |scope| matches!(scope, ServiceScope::Studio | ServiceScope::Server));
    attach_shared(&game, shared);
    attach_custom(&game, custom, false);
    strip_server_only_scripts(&game);
    attach_vfs(&game, vfs);
    game
}

pub fn compose_boot_game(shared: &Instance, custom: &Instance, vfs: Option<Vfs>) -> Instance {
    let game = empty_game();
    ensure_scene_services(&game, None);
    attach_shared(&game, shared);
    attach_custom(&game, custom, false);
    strip_server_only_scripts(&game);
    attach_vfs(&game, vfs);
    game
}

pub fn compose_server_game(server_tree: &Instance, shared: &Instance, custom: &Instance, vfs: Option<Vfs>) -> Instance {
    let server = server_tree.deep_clone_keeping_seeds();
    server.set_name_raw(SERVER_NAME.to_string());
    remove_services(&server, |scope| !scope.in_server());
    ensure_server_services(&server);
    attach_shared(&server, shared);
    attach_custom(&server, custom, true);
    attach_vfs(&server, vfs);
    server
}

pub fn get_service(game: &Instance, class_name: &str) -> Option<Instance> {
    game.children()
        .into_iter()
        .find(|child| child.is_service() && child.class_name() == class_name)
}

pub fn is_inert_service(instance: &Instance) -> bool {
    instance.is_service() && (instance.class_name() == GAME_STORAGE.name || instance.class().meta.scope.in_custom())
}

pub fn in_inert_storage(instance: &Instance) -> bool {
    std::iter::once(instance.clone())
        .chain(instance.ancestors())
        .find(Instance::is_service)
        .is_some_and(|service| is_inert_service(&service))
}

pub fn live_descendants(game: &Instance) -> Vec<Instance> {
    let mut found = Vec::new();
    for child in game.children() {
        if is_inert_service(&child) {
            continue;
        }
        let descendants = child.cached_descendants();
        found.push(child);
        found.extend(descendants.iter().cloned());
    }
    found
}

struct LiveCache {
    game: crate::instance::WeakInstance,
    game_key: usize,
    key: &'static str,
    revision: u64,
    items: std::sync::Arc<Vec<Instance>>,
}

static LIVE_CACHE: parking_lot::Mutex<Vec<LiveCache>> = parking_lot::Mutex::new(Vec::new());

pub fn live_matching(game: &Instance, key: &'static str, filter: fn(&Instance) -> bool) -> std::sync::Arc<Vec<Instance>> {
    let revision = game.subtree_revision();
    let game_key = game.ptr_id();
    {
        let caches = LIVE_CACHE.lock();
        if let Some(cache) = caches.iter().find(|cache| cache.key == key && cache.game_key == game_key && cache.revision == revision) {
            return cache.items.clone();
        }
    }
    let mut items = Vec::new();
    for child in game.children() {
        if is_inert_service(&child) {
            continue;
        }
        if filter(&child) {
            items.push(child.clone());
        }
        items.extend(child.cached_matching(key, filter).iter().cloned());
    }
    let items = std::sync::Arc::new(items);
    let stale = {
        let mut caches = LIVE_CACHE.lock();
        let (kept, stale): (Vec<LiveCache>, Vec<LiveCache>) = std::mem::take(&mut *caches)
            .into_iter()
            .partition(|cache| !(cache.key == key && cache.game_key == game_key) && cache.game.upgrade().is_some_and(|game| game.subtree_revision() == cache.revision));
        *caches = kept;
        if game.subtree_revision() == revision {
            caches.push(LiveCache { game: game.downgrade(), game_key, key, revision, items: items.clone() });
        }
        stale
    };
    drop(stale);
    items
}

pub fn live_class_matching(game: &Instance, key: &'static str, classes: &[&'static str], filter: fn(&Instance) -> bool) -> std::sync::Arc<Vec<Instance>> {
    if !crate::instance::any_live(classes) {
        return crate::instance::empty_list();
    }
    live_matching(game, key, filter)
}

pub fn current_camera(game: &Instance) -> Option<Camera> {
    game.find_first_child_of_class(WORKSPACE.name)?.cast::<Workspace>()?.current_camera()
}
