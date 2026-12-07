use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use bevy::app::PluginGroupBuilder;
use bevy::prelude::App;
use mlua::{Function, Lua, Value};
use parking_lot::RwLock;

use crate::enums::{EnumDescriptor, register_enums};
use crate::instance::{ClassDescriptor, Instance, register_classes};
use crate::net::{NetworkHub, NetworkTransport};
use crate::scripting::RuntimeHandle;

pub trait ShadeExtension: Send + Sync + 'static {
    fn name(&self) -> &'static str;

    fn classes(&self) -> Vec<&'static ClassDescriptor> {
        Vec::new()
    }

    fn enums(&self) -> Vec<&'static EnumDescriptor> {
        Vec::new()
    }

    fn icons(&self) -> Vec<(&'static str, &'static str)> {
        Vec::new()
    }

    fn lua_methods(&self, _lua: &Lua, _class: &'static ClassDescriptor) -> mlua::Result<Vec<(&'static str, Function)>> {
        Ok(Vec::new())
    }

    fn index(&self, _lua: &Lua, _instance: &Instance, _key: &str) -> mlua::Result<Option<Value>> {
        Ok(None)
    }

    fn setup_runtime(&self, _lua: &Lua, _runtime: &RuntimeHandle) -> mlua::Result<()> {
        Ok(())
    }

    fn setup_network(&self, _hub: &NetworkHub) {}

    fn connection_opened(&self, _connection: &crate::connection::Connection) {}

    fn transports(&self) -> Vec<Arc<dyn NetworkTransport>> {
        Vec::new()
    }

    fn configure_plugins(&self, plugins: PluginGroupBuilder) -> PluginGroupBuilder {
        plugins
    }

    fn scene_started(&self, _scene: &str, _game: &Instance) {}

    fn scene_ended(&self, _scene: &str, _game: &Instance) {}

    fn build(&self, _app: &mut App) {}
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HostKind {
    Studio,
    Player,
    Server,
    Headless,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Platform {
    Windows,
    Linux,
    Other,
}

impl Platform {
    pub fn current() -> Self {
        if cfg!(target_os = "windows") {
            Self::Windows
        } else if cfg!(target_os = "linux") {
            Self::Linux
        } else {
            Self::Other
        }
    }
}

#[derive(Clone, Debug)]
pub struct HostInfo {
    pub kind: HostKind,
    pub platform: Platform,
    pub packed: bool,
    pub project_root: Option<PathBuf>,
    pub project_name: Option<String>,
    pub args: Vec<String>,
}

impl HostInfo {
    pub fn new(kind: HostKind) -> Self {
        Self { kind, platform: Platform::current(), packed: crate::pack::is_mounted(), project_root: None, project_name: None, args: std::env::args().skip(1).collect() }
    }

    pub fn with_project(mut self, project: &crate::project::Project) -> Self {
        self.project_root = Some(project.root().to_path_buf());
        self.project_name = Some(project.name().to_string());
        self
    }

    pub fn runs_client(&self) -> bool {
        matches!(self.kind, HostKind::Studio | HostKind::Player)
    }

    pub fn runs_server(&self) -> bool {
        matches!(self.kind, HostKind::Studio | HostKind::Server)
    }
}

pub const RUNTIME_DIR: &str = "runtime";

pub fn asset_path(crate_name: &str, relative: &str) -> String {
    let relative = relative.replace('\\', "/");
    format!("{}/{crate_name}/{}", crate::project::EXTENSIONS_DIR, relative.trim_start_matches('/'))
}

pub fn asset_file(project_root: &Path, crate_name: &str, relative: &str) -> PathBuf {
    asset_path(crate_name, relative)
        .split('/')
        .filter(|part| !part.is_empty())
        .fold(project_root.join(crate::project::ASSETS_DIR), |path, part| path.join(part))
}

pub fn read_asset(crate_name: &str, relative: &str) -> std::io::Result<Vec<u8>> {
    let root = host().project_root.ok_or_else(|| std::io::Error::new(std::io::ErrorKind::NotFound, "no project is open"))?;
    crate::pack::read(&asset_file(&root, crate_name, relative))
}

pub fn runtime_dir() -> Option<PathBuf> {
    let info = host();
    if info.packed
        && let Some(root) = info.project_root.as_ref()
    {
        let root = root.canonicalize().unwrap_or_else(|_| root.clone());
        if let Some(parent) = root.parent() {
            return Some(parent.to_path_buf());
        }
    }
    std::env::current_exe().ok().and_then(|exe| exe.parent().map(Path::to_path_buf))
}

pub fn runtime_file(name: &str) -> Option<PathBuf> {
    runtime_dir().map(|directory| name.split('/').filter(|part| !part.is_empty()).fold(directory, |path, part| path.join(part)))
}

static HOST: RwLock<Option<HostInfo>> = RwLock::new(None);
static PLAYING: AtomicBool = AtomicBool::new(false);

pub fn set_host(info: HostInfo) {
    PLAYING.store(matches!(info.kind, HostKind::Player | HostKind::Server), Ordering::Release);
    *HOST.write() = Some(info);
}

pub fn host() -> HostInfo {
    HOST.read().clone().unwrap_or_else(|| HostInfo::new(HostKind::Headless))
}

pub fn set_playing(playing: bool) {
    PLAYING.store(playing, Ordering::Release);
}

pub fn is_playing() -> bool {
    PLAYING.load(Ordering::Acquire)
}

static EXTENSIONS: RwLock<Vec<Arc<dyn ShadeExtension>>> = RwLock::new(Vec::new());
static EXTENSION_CLASSES: RwLock<Vec<&'static str>> = RwLock::new(Vec::new());

pub fn is_extension_class(name: &str) -> bool {
    EXTENSION_CLASSES.read().contains(&name)
}

pub struct ExtensionRegistration {
    pub create: fn() -> Arc<dyn ShadeExtension>,
}

inventory::collect!(ExtensionRegistration);

#[macro_export]
macro_rules! shade_extension {
    ($extension:expr) => {
        $crate::inventory::submit! {
            $crate::extension::ExtensionRegistration { create: || ::std::sync::Arc::new($extension) }
        }
    };
}

pub fn linked_extensions() -> Vec<Arc<dyn ShadeExtension>> {
    inventory::iter::<ExtensionRegistration>.into_iter().map(|registration| (registration.create)()).collect()
}

pub fn install_linked(app: &mut App) {
    for extension in linked_extensions() {
        match register_extension(extension.clone()) {
            Ok(true) => extension.build(app),
            Ok(false) => {}
            Err(error) => panic!("failed to register extension {}: {error}", extension.name()),
        }
    }
}

pub fn register_linked_headless() {
    for extension in linked_extensions() {
        if let Err(error) = register_extension(extension.clone()) {
            panic!("failed to register extension {}: {error}", extension.name());
        }
    }
}

pub fn register_extension(extension: Arc<dyn ShadeExtension>) -> Result<bool, shade_class::RegistryError> {
    if EXTENSIONS.read().iter().any(|existing| existing.name() == extension.name()) {
        return Ok(false);
    }
    register_enums(&extension.enums());
    let classes = extension.classes();
    register_classes(&classes)?;
    EXTENSION_CLASSES.write().extend(classes.iter().map(|class| class.name));
    for transport in extension.transports() {
        crate::net::register_transport(transport);
    }
    EXTENSIONS.write().push(extension);
    Ok(true)
}

pub fn class_icons() -> Vec<(&'static str, &'static str)> {
    extensions().iter().flat_map(|extension| extension.icons()).collect()
}

pub fn configure_plugins(plugins: PluginGroupBuilder) -> PluginGroupBuilder {
    linked_extensions().iter().fold(plugins, |plugins, extension| extension.configure_plugins(plugins))
}

pub fn extensions() -> Vec<Arc<dyn ShadeExtension>> {
    EXTENSIONS.read().clone()
}

pub fn notify_scene_started(scene: &str, game: &Instance) {
    for extension in extensions() {
        extension.scene_started(scene, game);
    }
}

pub fn notify_scene_ended(scene: &str, game: &Instance) {
    for extension in extensions() {
        extension.scene_ended(scene, game);
    }
}

pub fn attach_network_extensions(hub: &NetworkHub) {
    for extension in extensions() {
        extension.setup_network(hub);
    }
}

pub trait ShadeAppExt {
    fn add_shade_extension<E: ShadeExtension>(&mut self, extension: E) -> &mut Self;
}

impl ShadeAppExt for App {
    fn add_shade_extension<E: ShadeExtension>(&mut self, extension: E) -> &mut Self {
        let extension = Arc::new(extension);
        match register_extension(extension.clone()) {
            Ok(true) => extension.build(self),
            Ok(false) => {}
            Err(error) => panic!("failed to register Shade extension {}: {error}", extension.name()),
        }
        self
    }
}
