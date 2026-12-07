use std::ops::Deref;

use super::classes::{
    BASE_INSTANCE, BASE_SCRIPT, CAMERA, CameraState, DATA_MODEL, FILE_ASSET, FILE_DIRECTORY, FILE_STORAGE, FOLDER,
    FileAssetState,
    FileStorageState, GAME_MODULE_SERVICE, GAME_STORAGE, GAME_SCRIPT_SERVICE, GAME_UI, LIGHTING_SERVICE, LightingState, MODULE_SCRIPT,
    NETWORKING_SERVICE, NetworkingState, RENDERED_STORAGE, SCRIPT, SERVER_SCRIPT, SERVER_SCRIPT_SERVICE, SERVICE_INSTANCE, SKYBOX, SPAWNABLE_SCRIPT,
    SOUND_SERVICE, ScriptServiceState, ScriptState, WORKSPACE, WorkspaceState,
    clamp_field_of_view, normalize_source_path,
};
use super::{ClassDescriptor, Instance, game};
use crate::datatypes::{CFrame, Vector3};
use crate::enums::{CameraType, LightingTechnology};
use crate::vfs::Vfs;

pub trait ClassHandle: Clone + Sized {
    fn descriptor() -> &'static ClassDescriptor;
    fn wrap_unchecked(instance: Instance) -> Self;
    fn instance(&self) -> &Instance;

    fn cast(instance: &Instance) -> Option<Self> {
        instance
            .class()
            .inherits(Self::descriptor())
            .then(|| Self::wrap_unchecked(instance.clone()))
    }

    fn into_instance(self) -> Instance {
        self.instance().clone()
    }
}

impl ClassHandle for Instance {
    fn descriptor() -> &'static ClassDescriptor {
        &BASE_INSTANCE
    }

    fn wrap_unchecked(instance: Instance) -> Self {
        instance
    }

    fn instance(&self) -> &Instance {
        self
    }
}

macro_rules! class_handle {
    ($handle:ident : $parent:ty => $descriptor:path) => {
        #[derive(Clone, Debug, PartialEq, Eq, Hash)]
        pub struct $handle($parent);

        impl ClassHandle for $handle {
            fn descriptor() -> &'static ClassDescriptor {
                &$descriptor
            }

            fn wrap_unchecked(instance: Instance) -> Self {
                Self(<$parent as ClassHandle>::wrap_unchecked(instance))
            }

            fn instance(&self) -> &Instance {
                self.0.instance()
            }
        }

        impl Deref for $handle {
            type Target = $parent;

            fn deref(&self) -> &$parent {
                &self.0
            }
        }

        impl From<$handle> for Instance {
            fn from(handle: $handle) -> Instance {
                handle.into_instance()
            }
        }
    };
}

macro_rules! creatable {
    ($handle:ident => $descriptor:path) => {
        impl $handle {
            pub fn new() -> Self {
                Self::wrap_unchecked(Instance::new_of(&$descriptor))
            }
        }

        impl Default for $handle {
            fn default() -> Self {
                Self::new()
            }
        }
    };
}

class_handle!(ServiceInstance: Instance => SERVICE_INSTANCE);
class_handle!(DataModel: Instance => DATA_MODEL);
class_handle!(Workspace: ServiceInstance => WORKSPACE);
class_handle!(FileStorage: ServiceInstance => FILE_STORAGE);
class_handle!(RenderedStorage: ServiceInstance => RENDERED_STORAGE);
class_handle!(GameStorage: ServiceInstance => GAME_STORAGE);
class_handle!(GameUI: ServiceInstance => GAME_UI);
class_handle!(GameScriptService: ServiceInstance => GAME_SCRIPT_SERVICE);
class_handle!(GameModuleService: ServiceInstance => GAME_MODULE_SERVICE);
class_handle!(LightingService: ServiceInstance => LIGHTING_SERVICE);
class_handle!(SoundService: ServiceInstance => SOUND_SERVICE);
class_handle!(ServerScriptService: ServiceInstance => SERVER_SCRIPT_SERVICE);
class_handle!(NetworkingService: ServiceInstance => NETWORKING_SERVICE);
class_handle!(Folder: Instance => FOLDER);
class_handle!(Skybox: Instance => SKYBOX);
class_handle!(Camera: Instance => CAMERA);
class_handle!(BaseScript: Instance => BASE_SCRIPT);
class_handle!(Script: BaseScript => SCRIPT);
class_handle!(ModuleScript: BaseScript => MODULE_SCRIPT);
class_handle!(ServerScript: BaseScript => SERVER_SCRIPT);
class_handle!(SpawnableScript: BaseScript => SPAWNABLE_SCRIPT);
class_handle!(FileAsset: Instance => FILE_ASSET);
class_handle!(FileDirectory: Instance => FILE_DIRECTORY);

creatable!(Folder => FOLDER);
creatable!(Skybox => SKYBOX);
creatable!(Camera => CAMERA);
creatable!(Script => SCRIPT);
creatable!(ModuleScript => MODULE_SCRIPT);
creatable!(ServerScript => SERVER_SCRIPT);
creatable!(SpawnableScript => SPAWNABLE_SCRIPT);

impl DataModel {
    pub fn new(vfs: Option<Vfs>) -> Self {
        Self::wrap_unchecked(game::new_game(vfs))
    }

    pub fn service<T: ClassHandle>(&self) -> Option<T> {
        self.children().iter().find_map(T::cast)
    }

    pub fn service_by_name(&self, class_name: &str) -> Option<Instance> {
        game::get_service(self.instance(), class_name)
    }

    pub fn workspace(&self) -> Option<Workspace> {
        self.service()
    }

    pub fn file_storage(&self) -> Option<FileStorage> {
        self.service()
    }

    pub fn rendered_storage(&self) -> Option<RenderedStorage> {
        self.service()
    }

    pub fn game_storage(&self) -> Option<GameStorage> {
        self.service()
    }

    pub fn game_ui(&self) -> Option<GameUI> {
        self.service()
    }

    pub fn script_service(&self) -> Option<GameScriptService> {
        self.service()
    }

    pub fn module_service(&self) -> Option<GameModuleService> {
        self.service()
    }

    pub fn lighting(&self) -> Option<LightingService> {
        self.service()
    }

    pub fn sound(&self) -> Option<SoundService> {
        self.service()
    }

    pub fn server_script_service(&self) -> Option<ServerScriptService> {
        self.service()
    }

    pub fn networking(&self) -> Option<NetworkingService> {
        self.service()
    }

    pub fn current_camera(&self) -> Option<Camera> {
        self.workspace()?.current_camera()
    }
}

impl GameScriptService {
    pub fn allow_load_string(&self) -> bool {
        self.with_state(|state: &ScriptServiceState| state.allow_load_string).unwrap_or(false)
    }

    pub fn set_allow_load_string(&self, allowed: bool) {
        self.update_state(|state: &mut ScriptServiceState| state.allow_load_string = allowed);
    }
}

impl ServerScriptService {
    pub fn allow_load_string(&self) -> bool {
        self.with_state(|state: &ScriptServiceState| state.allow_load_string).unwrap_or(false)
    }

    pub fn set_allow_load_string(&self, allowed: bool) {
        self.update_state(|state: &mut ScriptServiceState| state.allow_load_string = allowed);
    }
}

impl LightingService {
    pub fn skybox(&self) -> Option<Skybox> {
        self.children().iter().find_map(Skybox::cast)
    }
}

impl NetworkingService {
    pub fn server_address(&self) -> String {
        self.with_state(|state: &NetworkingState| state.server_address.clone()).unwrap_or_default()
    }

    pub fn set_server_address(&self, address: impl Into<String>) {
        let address = address.into();
        self.update_state(|state: &mut NetworkingState| state.server_address = address);
    }

    pub fn require_approval(&self) -> bool {
        self.with_state(|state: &NetworkingState| state.require_approval).unwrap_or(false)
    }

    pub fn set_require_approval(&self, required: bool) {
        self.update_state(|state: &mut NetworkingState| state.require_approval = required);
    }

    pub fn connection(&self) -> Option<crate::net::ConnectionSlot> {
        self.with_state(|state: &NetworkingState| state.connection.clone()).flatten()
    }

    pub fn attach_connection(&self, connection: Option<crate::net::ConnectionSlot>) {
        self.with_state_mut(|state: &mut NetworkingState| state.connection = connection);
    }
}

impl LightingService {
    pub fn technology(&self) -> LightingTechnology {
        self.with_state(|state: &LightingState| state.technology).unwrap_or_default()
    }

    pub fn set_technology(&self, technology: LightingTechnology) {
        self.update_state(|state: &mut LightingState| state.technology = technology);
    }
}

impl Workspace {
    pub fn gravity(&self) -> f32 {
        self.with_state(|state: &WorkspaceState| state.gravity).unwrap_or(super::classes::DEFAULT_GRAVITY)
    }

    pub fn wind(&self) -> crate::datatypes::Vector3 {
        self.with_state(|state: &WorkspaceState| state.wind).unwrap_or(crate::datatypes::Vector3::ZERO)
    }

    pub fn set_gravity(&self, gravity: f32) {
        self.update_state(|state: &mut WorkspaceState| state.gravity = gravity);
    }

    pub fn current_camera(&self) -> Option<Camera> {
        self.with_state(|state: &WorkspaceState| state.current_camera.upgrade())
            .flatten()
            .filter(|camera| !camera.is_destroyed())
            .and_then(|camera| camera.cast())
    }

    pub fn set_current_camera(&self, camera: Option<&Camera>) {
        self.update_state(|state: &mut WorkspaceState| {
            state.current_camera = camera.map(|camera| camera.downgrade()).unwrap_or_default();
        });
    }
}

impl FileStorage {
    pub fn vfs(&self) -> Option<Vfs> {
        self.with_state(|state: &FileStorageState| state.vfs.clone()).flatten()
    }

    pub fn set_vfs(&self, vfs: Option<Vfs>) {
        self.with_state_mut(|state: &mut FileStorageState| state.vfs = vfs);
    }


}

impl Camera {
    pub fn read<R>(&self, reader: impl FnOnce(&CameraState) -> R) -> R {
        self.with_state(reader).expect("Camera instances carry CameraState")
    }

    pub fn update<R>(&self, update: impl FnOnce(&mut CameraState) -> R) -> R {
        self.update_state(|state: &mut CameraState| {
            let result = update(state);
            state.field_of_view = clamp_field_of_view(state.field_of_view);
            result
        })
        .expect("Camera instances carry CameraState")
    }

    pub fn camera_type(&self) -> CameraType {
        self.read(|state| state.camera_type)
    }

    pub fn set_camera_type(&self, camera_type: CameraType) {
        self.update(|state| state.camera_type = camera_type);
    }

    pub fn cframe(&self) -> CFrame {
        self.read(|state| state.cframe)
    }

    pub fn set_cframe(&self, cframe: CFrame) {
        self.update(|state| state.cframe = cframe);
    }

    pub fn position(&self) -> Vector3 {
        self.read(|state| state.cframe.position())
    }

    pub fn set_position(&self, position: Vector3) {
        self.update(|state| state.cframe = state.cframe.with_position(position));
    }

    pub fn field_of_view(&self) -> f32 {
        self.read(|state| state.field_of_view)
    }

    pub fn set_field_of_view(&self, field_of_view: f32) {
        self.update(|state| state.field_of_view = field_of_view);
    }
}

impl BaseScript {
    pub fn read<R>(&self, reader: impl FnOnce(&ScriptState) -> R) -> R {
        self.with_state(reader).expect("script instances carry ScriptState")
    }

    pub fn update<R>(&self, update: impl FnOnce(&mut ScriptState) -> R) -> R {
        self.update_state(|state: &mut ScriptState| {
            let result = update(state);
            state.source_path = normalize_source_path(&state.source_path);
            result
        })
        .expect("script instances carry ScriptState")
    }

    pub fn source_path(&self) -> String {
        self.read(|state| state.source_path.clone())
    }

    pub fn set_source_path(&self, path: impl Into<String>) {
        let path = path.into();
        self.update(|state| state.source_path = path);
    }
}

impl Script {
    pub fn enabled(&self) -> bool {
        self.read(|state| state.enabled)
    }

    pub fn set_enabled(&self, enabled: bool) {
        self.update(|state| state.enabled = enabled);
    }
}

impl ServerScript {
    pub fn enabled(&self) -> bool {
        self.read(|state| state.enabled)
    }

    pub fn set_enabled(&self, enabled: bool) {
        self.update(|state| state.enabled = enabled);
    }
}

impl SpawnableScript {
    pub fn enabled(&self) -> bool {
        self.read(|state| state.enabled)
    }

    pub fn set_enabled(&self, enabled: bool) {
        self.update(|state| state.enabled = enabled);
    }

    pub fn spawn_signal_name(&self) -> String {
        self.read(|state| state.spawn_signal_name.clone())
    }

    pub fn set_spawn_signal_name(&self, name: impl Into<String>) {
        let name = name.into();
        self.update(|state| state.spawn_signal_name = name);
    }
}

impl FileDirectory {
    pub fn new(vfs: Vfs, path: impl Into<String>) -> Self {
        let directory = Self::wrap_unchecked(Instance::new_of(&FILE_DIRECTORY));
        let path = path.into();
        directory.with_state_mut(|state: &mut FileStorageState| {
            state.vfs = Some(vfs);
            state.path = path;
        });
        directory
    }
}

impl FileAsset {
    pub fn new(asset_path: impl Into<String>) -> Self {
        let asset = Self::wrap_unchecked(Instance::new_of(&FILE_ASSET));
        let path = asset_path.into();
        asset.update_state(|state: &mut FileAssetState| state.asset_path = path);
        asset
    }

    pub fn asset_path(&self) -> String {
        self.with_state(|state: &FileAssetState| state.asset_path.clone()).unwrap_or_default()
    }
}
