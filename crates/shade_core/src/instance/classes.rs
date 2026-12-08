use super::class::{ClassMeta, ServiceScope, no_state};
use super::{ClassDescriptor, Instance, InstanceError, PropertyDescriptor, PropertyKind, TrackedState, Variant, WeakInstance};
use crate::datatypes::{CFrame, Vector3};
use crate::enums::{CAMERA_TYPE, CameraType, LIGHTING_TECHNOLOGY, LightingTechnology, ShadeEnum};
use crate::vfs::Vfs;

pub const DEFAULT_FIELD_OF_VIEW: f32 = 70.0;

#[derive(Clone, PartialEq)]
pub struct CameraState {
    pub camera_type: CameraType,
    pub cframe: CFrame,
    pub field_of_view: f32,
}

impl Default for CameraState {
    fn default() -> Self {
        Self {
            camera_type: CameraType::Freecam,
            cframe: CFrame::look_at(Vector3::new(0.0, 8.0, 16.0), Vector3::ZERO, Vector3::Y_AXIS),
            field_of_view: DEFAULT_FIELD_OF_VIEW,
        }
    }
}

impl TrackedState for CameraState {
    fn changed_properties(before: &Self, after: &Self) -> Vec<&'static str> {
        let mut changed = Vec::new();
        if before.camera_type != after.camera_type {
            changed.push("CameraType");
        }
        if before.cframe != after.cframe {
            changed.push("CFrame");
            if before.cframe.position != after.cframe.position {
                changed.push("Position");
            }
        }
        if before.field_of_view != after.field_of_view {
            changed.push("FieldOfView");
        }
        changed
    }
}

pub const DEFAULT_GRAVITY: f32 = 196.2;

#[derive(Clone)]
pub struct WorkspaceState {
    pub current_camera: WeakInstance,
    pub gravity: f32,
    pub wind: crate::datatypes::Vector3,
    pub default_camera_type: CameraType,
    pub rays: crate::raycast::RayCacheSlot,
}

impl Default for WorkspaceState {
    fn default() -> Self {
        Self {
            current_camera: WeakInstance::new(),
            gravity: DEFAULT_GRAVITY,
            wind: crate::datatypes::Vector3::ZERO,
            default_camera_type: CameraType::Freecam,
            rays: crate::raycast::RayCacheSlot::default(),
        }
    }
}

impl TrackedState for WorkspaceState {
    fn changed_properties(before: &Self, after: &Self) -> Vec<&'static str> {
        let mut changed = Vec::new();
        if before.current_camera.upgrade() != after.current_camera.upgrade() {
            changed.push("CurrentCamera");
        }
        if before.gravity != after.gravity {
            changed.push("Gravity");
        }
        if before.wind != after.wind {
            changed.push("Wind");
        }
        if before.default_camera_type != after.default_camera_type {
            changed.push("DefaultCameraType");
        }
        changed
    }
}

#[derive(Clone, Default)]
pub struct FileStorageState {
    pub vfs: Option<Vfs>,
    pub path: String,
}

#[derive(Clone, PartialEq)]
pub struct ScriptServiceState {
    pub allow_load_string: bool,
    pub default_path: String,
    pub defer_window: bool,
    pub max_threads: u32,
    pub max_spawnables: u32,
    pub thread_timeout: f64,
}

pub const DEFAULT_MAX_THREADS: u32 = 64;
pub const DEFAULT_MAX_SPAWNABLES: u32 = 32;
pub const HARD_MAX_THREADS: u32 = 512;
pub const DEFAULT_THREAD_TIMEOUT: f64 = 10.0;

impl Default for ScriptServiceState {
    fn default() -> Self {
        Self {
            allow_load_string: false,
            default_path: String::new(),
            defer_window: false,
            max_threads: DEFAULT_MAX_THREADS,
            max_spawnables: DEFAULT_MAX_SPAWNABLES,
            thread_timeout: DEFAULT_THREAD_TIMEOUT,
        }
    }
}

impl TrackedState for ScriptServiceState {
    fn changed_properties(before: &Self, after: &Self) -> Vec<&'static str> {
        let mut changed = Vec::new();
        if before.allow_load_string != after.allow_load_string {
            changed.push("AllowLoadString");
        }
        if before.default_path != after.default_path {
            changed.push("DefaultPath");
        }
        if before.defer_window != after.defer_window {
            changed.push("DeferWindow");
        }
        if before.max_threads != after.max_threads {
            changed.push("MaxThreads");
        }
        if before.max_spawnables != after.max_spawnables {
            changed.push("MaxSpawnables");
        }
        if before.thread_timeout != after.thread_timeout {
            changed.push("ThreadTimeout");
        }
        changed
    }
}

pub fn normalize_default_path(path: &str) -> Result<String, InstanceError> {
    let cleaned = path.trim().replace('\\', "/");
    let cleaned = cleaned.trim_matches('/');
    let invalid = cleaned.split('/').any(|segment| segment == ".." || segment == "." || segment.contains(':'))
        || std::path::Path::new(cleaned).is_absolute();
    if invalid {
        return Err(InstanceError::InvalidValue(format!("DefaultPath must be a folder inside the project, got \"{path}\"")));
    }
    Ok(cleaned.split('/').filter(|segment| !segment.is_empty()).collect::<Vec<_>>().join("/"))
}

pub const DEFAULT_PATH: PropertyDescriptor = PropertyDescriptor {
    name: "DefaultPath",
    kind: PropertyKind::String,
    category: "Scripts",
    read_only: false,
    serialized: true,
    get: |instance| Variant::String(read(instance, |state: &ScriptServiceState| state.default_path.clone())),
    set: Some(|instance, value| {
        let path = normalize_default_path(&value.string_value()?)?;
        write(instance, |state: &mut ScriptServiceState| state.default_path = path)
    }),
};

const ALLOW_LOAD_STRING: PropertyDescriptor = PropertyDescriptor {
    name: "AllowLoadString",
    kind: PropertyKind::Bool,
    category: "Security",
    read_only: false,
    serialized: true,
    get: |instance| Variant::Bool(read(instance, |state: &ScriptServiceState| state.allow_load_string)),
    set: Some(|instance, value| {
        let allowed = value.bool_value()?;
        write(instance, |state: &mut ScriptServiceState| state.allow_load_string = allowed)
    }),
};

#[derive(Clone, Default, PartialEq)]
pub struct LightingState {
    pub technology: LightingTechnology,
}

impl TrackedState for LightingState {
    fn changed_properties(before: &Self, after: &Self) -> Vec<&'static str> {
        if before.technology != after.technology { vec!["Technology"] } else { Vec::new() }
    }
}

#[derive(Clone, PartialEq)]
pub struct ScriptState {
    pub source_path: String,
    pub enabled: bool,
    pub yield_for_instance: bool,
    pub expose_instances: String,
    pub container: WeakInstance,
    pub spawn_signal_name: String,
}

impl Default for ScriptState {
    fn default() -> Self {
        Self {
            source_path: String::new(),
            enabled: true,
            yield_for_instance: false,
            expose_instances: String::new(),
            container: WeakInstance::new(),
            spawn_signal_name: String::new(),
        }
    }
}

impl TrackedState for ScriptState {
    fn changed_properties(before: &Self, after: &Self) -> Vec<&'static str> {
        let mut changed = Vec::new();
        if before.source_path != after.source_path {
            changed.push("SourcePath");
        }
        if before.enabled != after.enabled {
            changed.push("Enabled");
        }
        if before.yield_for_instance != after.yield_for_instance {
            changed.push("YieldForInstance");
        }
        if before.expose_instances != after.expose_instances {
            changed.push("ExposeInstances");
        }
        if before.spawn_signal_name != after.spawn_signal_name {
            changed.push("SpawnSignalName");
        }
        changed
    }
}

#[derive(Clone, Default, PartialEq)]
pub struct FileAssetState {
    pub asset_path: String,
}

impl TrackedState for FileAssetState {
    fn changed_properties(before: &Self, after: &Self) -> Vec<&'static str> {
        if before.asset_path != after.asset_path { vec!["AssetPath"] } else { Vec::new() }
    }
}

pub fn no_state_box() -> Box<dyn super::ClassState> {
    no_state()
}

pub fn read<T: 'static, R>(instance: &Instance, reader: impl FnOnce(&T) -> R) -> R {
    instance
        .with_state(reader)
        .unwrap_or_else(|| panic!("{} is missing its {} state", instance.class_name(), std::any::type_name::<T>()))
}

pub fn write<T: 'static>(instance: &Instance, writer: impl FnOnce(&mut T)) -> Result<(), InstanceError> {
    instance
        .with_state_mut(writer)
        .ok_or_else(|| InstanceError::InvalidValue(format!("{} has no {} state", instance.class_name(), std::any::type_name::<T>())))
}

const fn meta(icon: &'static str) -> ClassMeta {
    ClassMeta::new(icon)
}

pub static BASE_INSTANCE: ClassDescriptor = ClassDescriptor {
    name: "BaseInstance",
    superclass: None,
    is_abstract: true,
    meta: meta("◇"),
    properties: &[
        PropertyDescriptor {
            name: "Name",
            kind: PropertyKind::String,
            category: "Data",
            read_only: false,
            serialized: false,
            get: |instance| Variant::String(instance.name()),
            set: Some(|instance, value| {
                instance.set_name_raw(value.string_value()?);
                Ok(())
            }),
        },
        PropertyDescriptor {
            name: "ClassName",
            kind: PropertyKind::String,
            category: "Data",
            read_only: true,
            serialized: false,
            get: |instance| Variant::String(instance.class_name().to_string()),
            set: None,
        },
        PropertyDescriptor {
            name: "UUID",
            kind: PropertyKind::Uuid,
            category: "Data",
            read_only: true,
            serialized: false,
            get: |instance| Variant::Uuid(instance.uuid()),
            set: None,
        },
        PropertyDescriptor {
            name: "Parent",
            kind: PropertyKind::Instance("BaseInstance"),
            category: "Data",
            read_only: false,
            serialized: false,
            get: |instance| Variant::Instance(instance.parent()),
            set: Some(|instance, value| instance.set_parent(value.instance_value()?.as_ref())),
        },
        PropertyDescriptor {
            name: "Archivable",
            kind: PropertyKind::Bool,
            category: "Behavior",
            read_only: false,
            serialized: false,
            get: |instance| Variant::Bool(instance.archivable()),
            set: Some(|instance, value| {
                instance.set_archivable_raw(value.bool_value()?);
                Ok(())
            }),
        },
        PropertyDescriptor {
            name: "Behaviour",
            kind: PropertyKind::Instance("BehaviourScript"),
            category: "Behaviour",
            read_only: false,
            serialized: true,
            get: |instance| Variant::Instance(instance.behaviour()),
            set: Some(|instance, value| {
                let behaviour = value.instance_value()?;
                if let Some(script) = &behaviour
                    && script.class_name() != "BehaviourScript"
                {
                    return Err(InstanceError::InvalidValue(format!("Behaviour must be a BehaviourScript, got a {}", script.class_name())));
                }
                if behaviour.is_some() && instance.is_a("BaseScript") {
                    return Err(InstanceError::InvalidValue(String::from("scripts, modules and behaviours can't have a Behaviour of their own")));
                }
                if behaviour.is_some() && !crate::custom::behaviour_allowed(instance) {
                    return Err(InstanceError::InvalidValue(format!("{} instances can't take a Behaviour (its class declares behaviour denied)", instance.class_name())));
                }
                instance.set_behaviour(behaviour.as_ref());
                Ok(())
            }),
        },
        PropertyDescriptor {
            name: "BehaviourExpose",
            kind: PropertyKind::String,
            category: "Hidden",
            read_only: false,
            serialized: true,
            get: |instance| Variant::String(instance.behaviour_expose()),
            set: Some(|instance, value| {
                instance.set_behaviour_expose(value.string_value()?);
                Ok(())
            }),
        },
        PropertyDescriptor {
            name: "DenyExternalEditing",
            kind: PropertyKind::Bool,
            category: "Behaviour",
            read_only: false,
            serialized: true,
            get: |instance| Variant::Bool(instance.deny_external_editing()),
            set: Some(|instance, value| {
                instance.set_deny_external_editing(value.bool_value()?);
                Ok(())
            }),
        },
        PropertyDescriptor {
            name: "Awake",
            kind: PropertyKind::Bool,
            category: "Behaviour",
            read_only: false,
            serialized: true,
            get: |instance| Variant::Bool(instance.awake()),
            set: Some(|instance, value| {
                instance.set_awake(value.bool_value()?);
                Ok(())
            }),
        },
    ],
    new_state: no_state,
};

pub static SERVICE_INSTANCE: ClassDescriptor = ClassDescriptor {
    name: "ServiceInstance",
    superclass: Some(&BASE_INSTANCE),
    is_abstract: true,
    meta: meta("▣"),
    properties: &[],
    new_state: no_state,
};

pub static DATA_MODEL: ClassDescriptor = ClassDescriptor {
    name: "DataModel",
    superclass: Some(&BASE_INSTANCE),
    is_abstract: false,
    meta: meta("🎮"),
    properties: &[
        PropertyDescriptor {
            name: "WindowTitle",
            kind: PropertyKind::String,
            category: "Window",
            read_only: false,
            serialized: false,
            get: |_| Variant::String(crate::render::display::window_title()),
            set: Some(|_, value| {
                crate::render::display::set_window_title(value.string_value()?);
                Ok(())
            }),
        },
        PropertyDescriptor {
            name: "WindowIcon",
            kind: PropertyKind::Asset(super::AssetFilter::Image),
            category: "Window",
            read_only: false,
            serialized: false,
            get: |_| Variant::String(crate::render::display::window_icon()),
            set: Some(|_, value| {
                let path = match value {
                    Variant::Nil => String::new(),
                    other => other.string_value()?.trim().replace('\\', "/"),
                };
                crate::render::display::set_window_icon(path);
                Ok(())
            }),
        },
    ],
    new_state: no_state,
};

pub static WORKSPACE: ClassDescriptor = ClassDescriptor {
    name: "Workspace",
    superclass: Some(&SERVICE_INSTANCE),
    is_abstract: false,
    meta: meta("🌐"),
    properties: &[PropertyDescriptor {
        name: "Gravity",
        kind: PropertyKind::Number,
        category: "Physics",
        read_only: false,
        serialized: true,
        get: |instance| Variant::Number(read(instance, |state: &WorkspaceState| state.gravity) as f64),
        set: Some(|instance, value| {
            let gravity = value.number_value()? as f32;
            write(instance, |state: &mut WorkspaceState| state.gravity = gravity)
        }),
    }, PropertyDescriptor {
        name: "Wind",
        kind: PropertyKind::Vector3,
        category: "Physics",
        read_only: false,
        serialized: true,
        get: |instance| Variant::Vector3(read(instance, |state: &WorkspaceState| state.wind)),
        set: Some(|instance, value| {
            let wind = value.vector3_value()?;
            write(instance, |state: &mut WorkspaceState| state.wind = wind)
        }),
    }, super::props::enum_property!(WorkspaceState, "DefaultCameraType", "Camera", default_camera_type, CameraType, CAMERA_TYPE), PropertyDescriptor {
        name: "CurrentCamera",
        kind: PropertyKind::Instance("Camera"),
        category: "Camera",
        read_only: false,
        serialized: true,
        get: |instance| {
            Variant::Instance(
                read(instance, |state: &WorkspaceState| state.current_camera.upgrade())
                    .filter(|camera| !camera.is_destroyed()),
            )
        },
        set: Some(|instance, value| {
            let camera = value.instance_value()?;
            write(instance, |state: &mut WorkspaceState| {
                state.current_camera = camera.as_ref().map(Instance::downgrade).unwrap_or_default();
            })
        }),
    }],
    new_state: || Box::new(WorkspaceState::default()),
};

pub static FILE_STORAGE: ClassDescriptor = ClassDescriptor {
    name: "FileStorage",
    superclass: Some(&SERVICE_INSTANCE),
    is_abstract: false,
    meta: meta("🗄").resolver(crate::vfs::resolve_file_storage_child),
    properties: &[],
    new_state: || Box::new(FileStorageState::default()),
};

pub static RENDERED_STORAGE: ClassDescriptor = ClassDescriptor {
    name: "RenderedStorage",
    superclass: Some(&SERVICE_INSTANCE),
    is_abstract: false,
    meta: meta("🖼"),
    properties: &[],
    new_state: no_state,
};

pub static GAME_STORAGE: ClassDescriptor = ClassDescriptor {
    name: "GameStorage",
    superclass: Some(&SERVICE_INSTANCE),
    is_abstract: false,
    meta: meta("📦").scope(ServiceScope::Client),
    properties: &[],
    new_state: no_state,
};

pub static GAME_UI: ClassDescriptor = ClassDescriptor {
    name: "GameUI",
    superclass: Some(&SERVICE_INSTANCE),
    is_abstract: false,
    meta: meta("🖥"),
    properties: &[],
    new_state: no_state,
};

pub static GAME_SCRIPT_SERVICE: ClassDescriptor = ClassDescriptor {
    name: "GameScriptService",
    superclass: Some(&SERVICE_INSTANCE),
    is_abstract: false,
    meta: meta("⚙"),
    properties: &[ALLOW_LOAD_STRING, DEFAULT_PATH],
    new_state: || Box::new(ScriptServiceState::default()),
};

pub static GAME_MODULE_SERVICE: ClassDescriptor = ClassDescriptor {
    name: "GameModuleService",
    superclass: Some(&SERVICE_INSTANCE),
    is_abstract: false,
    meta: meta("📚").scope(ServiceScope::Shared),
    properties: &[DEFAULT_PATH],
    new_state: || Box::new(ScriptServiceState::default()),
};

pub static LOADING_SERVICE: ClassDescriptor = ClassDescriptor {
    name: "LoadingService",
    superclass: Some(&SERVICE_INSTANCE),
    is_abstract: false,
    meta: meta("⏳").scope(ServiceScope::Shared),
    properties: &[DEFAULT_PATH, super::props::bool_property!(ScriptServiceState, "DeferWindow", "Window", defer_window)],
    new_state: || Box::new(ScriptServiceState::default()),
};

pub static POPUP_SERVICE: ClassDescriptor = ClassDescriptor {
    name: "PopupService",
    superclass: Some(&SERVICE_INSTANCE),
    is_abstract: false,
    meta: meta("💬").hidden(),
    properties: &[],
    new_state: no_state,
};

pub static MESSAGING_SERVICE: ClassDescriptor = ClassDescriptor {
    name: "MessagingService",
    superclass: Some(&SERVICE_INSTANCE),
    is_abstract: false,
    meta: meta("✉").scope(ServiceScope::Both).hidden(),
    properties: &[],
    new_state: no_state,
};

pub static LIGHTING_SERVICE: ClassDescriptor = ClassDescriptor {
    name: "LightingService",
    superclass: Some(&SERVICE_INSTANCE),
    is_abstract: false,
    meta: meta("💡"),
    properties: &[PropertyDescriptor {
        name: "Technology",
        kind: PropertyKind::Enum(&LIGHTING_TECHNOLOGY),
        category: "Appearance",
        read_only: false,
        serialized: true,
        get: |instance| Variant::Enum(read(instance, |state: &LightingState| state.technology.to_item())),
        set: Some(|instance, value| {
            let item = value.enum_value()?;
            let technology = LightingTechnology::from_item(item)
                .ok_or_else(|| InstanceError::InvalidValue(format!("{item} is not a LightingTechnology")))?;
            write(instance, |state: &mut LightingState| state.technology = technology)
        }),
    }],
    new_state: || Box::new(LightingState::default()),
};

pub static SOUND_SERVICE: ClassDescriptor = ClassDescriptor {
    name: "SoundService",
    superclass: Some(&SERVICE_INSTANCE),
    is_abstract: false,
    meta: meta("🔊").toggles(&[("SoundOcclusion", &super::sound::OCCLUSION_TUNING)]),
    properties: &super::sound::SOUND_SERVICE_PROPERTIES,
    new_state: || Box::new(super::sound::SoundServiceState::default()),
};

pub static SERVER_SCRIPT_SERVICE: ClassDescriptor = ClassDescriptor {
    name: "ServerScriptService",
    superclass: Some(&SERVICE_INSTANCE),
    is_abstract: false,
    meta: meta("🛡").scope(ServiceScope::Server),
    properties: &[
        ALLOW_LOAD_STRING,
        DEFAULT_PATH,
        PropertyDescriptor {
            name: "MaxThreads",
            kind: PropertyKind::Number,
            category: "Threads",
            read_only: false,
            serialized: true,
            get: |instance| Variant::Number(read(instance, |state: &ScriptServiceState| state.max_threads) as f64),
            set: Some(|instance, value| {
                let count = value.number_value()?.round().clamp(0.0, HARD_MAX_THREADS as f64) as u32;
                write(instance, |state: &mut ScriptServiceState| state.max_threads = count)
            }),
        },
        PropertyDescriptor {
            name: "MaxSpawnables",
            kind: PropertyKind::Number,
            category: "Threads",
            read_only: false,
            serialized: true,
            get: |instance| Variant::Number(read(instance, |state: &ScriptServiceState| state.max_spawnables) as f64),
            set: Some(|instance, value| {
                let count = value.number_value()?.round().clamp(0.0, HARD_MAX_THREADS as f64) as u32;
                write(instance, |state: &mut ScriptServiceState| state.max_spawnables = count)
            }),
        },
        PropertyDescriptor {
            name: "ThreadTimeout",
            kind: PropertyKind::Number,
            category: "Threads",
            read_only: false,
            serialized: true,
            get: |instance| Variant::Number(read(instance, |state: &ScriptServiceState| state.thread_timeout)),
            set: Some(|instance, value| {
                let seconds = value.number_value()?;
                let seconds = if seconds.is_finite() { seconds.max(0.0) } else { 0.0 };
                write(instance, |state: &mut ScriptServiceState| state.thread_timeout = seconds)
            }),
        },
    ],
    new_state: || Box::new(ScriptServiceState::default()),
};

pub static ENVIRONMENT_SERVICE: ClassDescriptor = ClassDescriptor {
    name: "EnvironmentService",
    superclass: Some(&SERVICE_INSTANCE),
    is_abstract: false,
    meta: meta("🔐").scope(ServiceScope::Both).hidden(),
    properties: &[],
    new_state: no_state,
};

pub static FILE_DIRECTORY: ClassDescriptor = ClassDescriptor {
    name: "FileDirectory",
    superclass: Some(&BASE_INSTANCE),
    is_abstract: false,
    meta: meta("📂").resolver(crate::vfs::resolve_file_storage_child),
    properties: &[PropertyDescriptor {
        name: "AssetPath",
        kind: PropertyKind::String,
        category: "Data",
        read_only: true,
        serialized: false,
        get: |instance| Variant::String(read(instance, |state: &FileStorageState| state.path.clone())),
        set: None,
    }],
    new_state: || Box::new(FileStorageState::default()),
};

pub static ASSET_SERVICE: ClassDescriptor = ClassDescriptor {
    name: "AssetService",
    superclass: Some(&SERVICE_INSTANCE),
    is_abstract: false,
    meta: meta("🖼").scope(ServiceScope::Both).hidden(),
    properties: &[],
    new_state: no_state,
};

#[derive(Clone, Debug, PartialEq)]
pub struct RunServiceState {
    pub max_frame_rate: f32,
    pub vsync: bool,
    pub anti_aliasing: crate::enums::AntiAliasingMode,
    pub render_scale: f32,
    pub upscale_filter: crate::enums::UpscaleFilter,
    pub sharpening: f32,
    pub window_mode: crate::enums::WindowMode,
    pub window_size: crate::datatypes::Vector2,
    pub window_position: crate::datatypes::Vector2,
    pub resizable: bool,
    pub frame_rate: f32,
    pub graphics_quality: crate::enums::GraphicsQuality,
}

impl Default for RunServiceState {
    fn default() -> Self {
        Self {
            max_frame_rate: 0.0,
            vsync: true,
            anti_aliasing: crate::enums::AntiAliasingMode::Automatic,
            render_scale: 1.0,
            upscale_filter: crate::enums::UpscaleFilter::Linear,
            sharpening: 0.0,
            window_mode: crate::enums::WindowMode::Windowed,
            window_size: crate::datatypes::Vector2::ZERO,
            window_position: crate::datatypes::Vector2::new(-1.0, -1.0),
            resizable: true,
            frame_rate: 0.0,
            graphics_quality: crate::enums::GraphicsQuality::Automatic,
        }
    }
}

super::props::tracked_fields!(RunServiceState {
    max_frame_rate => "MaxFrameRate",
    vsync => "VSync",
    anti_aliasing => "AntiAliasing",
    render_scale => "RenderScale",
    upscale_filter => "UpscaleFilter",
    sharpening => "Sharpening",
    window_mode => "WindowMode",
    window_size => "WindowSize",
    window_position => "WindowPosition",
    resizable => "Resizable",
    graphics_quality => "GraphicsQuality",
});

macro_rules! runtime_property {
    ($property:expr) => {
        PropertyDescriptor { serialized: false, ..$property }
    };
}

pub static RUN_SERVICE: ClassDescriptor = ClassDescriptor {
    name: "RunService",
    superclass: Some(&SERVICE_INSTANCE),
    is_abstract: false,
    meta: meta("⏱").scope(ServiceScope::Both).hidden(),
    properties: &[
        runtime_property!(super::props::number_property!(RunServiceState, "MaxFrameRate", "Performance", max_frame_rate, 0.0, 1000.0)),
        runtime_property!(super::props::bool_property!(RunServiceState, "VSync", "Performance", vsync)),
        runtime_property!(super::props::enum_property!(
            RunServiceState,
            "GraphicsQuality",
            "Performance",
            graphics_quality,
            crate::enums::GraphicsQuality,
            crate::enums::GRAPHICS_QUALITY
        )),
        runtime_property!(super::props::enum_property!(
            RunServiceState,
            "AntiAliasing",
            "Display",
            anti_aliasing,
            crate::enums::AntiAliasingMode,
            crate::enums::ANTI_ALIASING_MODE
        )),
        runtime_property!(super::props::number_property!(RunServiceState, "RenderScale", "Display", render_scale, 0.25, 2.0)),
        runtime_property!(super::props::enum_property!(
            RunServiceState,
            "UpscaleFilter",
            "Display",
            upscale_filter,
            crate::enums::UpscaleFilter,
            crate::enums::UPSCALE_FILTER
        )),
        runtime_property!(super::props::number_property!(RunServiceState, "Sharpening", "Display", sharpening, 0.0, 1.0)),
        runtime_property!(super::props::enum_property!(RunServiceState, "WindowMode", "Window", window_mode, crate::enums::WindowMode, crate::enums::WINDOW_MODE)),
        PropertyDescriptor {
            name: "WindowSize",
            kind: PropertyKind::Vector2,
            category: "Window",
            read_only: false,
            serialized: false,
            get: |instance| Variant::Vector2(read(instance, |state: &RunServiceState| state.window_size)),
            set: Some(|instance, value| {
                let size = value.vector2_value()?;
                let size = crate::datatypes::Vector2::new(size.x.clamp(0.0, 16384.0), size.y.clamp(0.0, 16384.0));
                write(instance, |state: &mut RunServiceState| state.window_size = size)
            }),
        },
        PropertyDescriptor {
            name: "WindowPosition",
            kind: PropertyKind::Vector2,
            category: "Window",
            read_only: false,
            serialized: false,
            get: |instance| Variant::Vector2(read(instance, |state: &RunServiceState| state.window_position)),
            set: Some(|instance, value| {
                let position = value.vector2_value()?;
                write(instance, |state: &mut RunServiceState| state.window_position = position)
            }),
        },
        runtime_property!(super::props::bool_property!(RunServiceState, "Resizable", "Window", resizable)),
        PropertyDescriptor {
            name: "FrameRate",
            kind: PropertyKind::Number,
            category: "Performance",
            read_only: true,
            serialized: false,
            get: |instance| Variant::Number(read(instance, |state: &RunServiceState| state.frame_rate) as f64),
            set: None,
        },
    ],
    new_state: || Box::new(RunServiceState::default()),
};

#[derive(Clone, Debug, PartialEq)]
pub struct InputServiceState {
    pub mouse_behavior: crate::enums::MouseBehavior,
    pub mouse_icon_enabled: bool,
    pub mouse_cursor: crate::enums::CursorType,
    pub mouse_icon: String,
    pub mouse_delta_sensitivity: f32,
    pub process_when_unfocused: bool,
}

impl Default for InputServiceState {
    fn default() -> Self {
        Self {
            mouse_behavior: crate::enums::MouseBehavior::Default,
            mouse_icon_enabled: true,
            mouse_cursor: crate::enums::CursorType::Default,
            mouse_icon: String::new(),
            mouse_delta_sensitivity: 1.0,
            process_when_unfocused: true,
        }
    }
}

super::props::tracked_fields!(InputServiceState {
    mouse_behavior => "MouseBehavior",
    mouse_icon_enabled => "MouseIconEnabled",
    mouse_cursor => "MouseCursor",
    mouse_icon => "MouseIcon",
    mouse_delta_sensitivity => "MouseDeltaSensitivity",
    process_when_unfocused => "ProcessInputWhenUnfocused",
});

pub static USER_INPUT_SERVICE: ClassDescriptor = ClassDescriptor {
    name: "UserInputService",
    superclass: Some(&SERVICE_INSTANCE),
    is_abstract: false,
    meta: meta("🎮").scope(ServiceScope::Client).leaf(),
    properties: &[
        super::props::bool_property!(InputServiceState, "ProcessInputWhenUnfocused", "Focus", process_when_unfocused),
        PropertyDescriptor {
            serialized: false,
            ..super::props::enum_property!(InputServiceState, "MouseBehavior", "Mouse", mouse_behavior, crate::enums::MouseBehavior, crate::enums::MOUSE_BEHAVIOR)
        },
        PropertyDescriptor { serialized: false, ..super::props::bool_property!(InputServiceState, "MouseIconEnabled", "Mouse", mouse_icon_enabled) },
        PropertyDescriptor {
            serialized: false,
            ..super::props::enum_property!(InputServiceState, "MouseCursor", "Mouse", mouse_cursor, crate::enums::CursorType, crate::enums::CURSOR_TYPE)
        },
        PropertyDescriptor { serialized: false, ..super::props::asset_property!(InputServiceState, "MouseIcon", "Mouse", mouse_icon, Image) },
        PropertyDescriptor {
            serialized: false,
            ..super::props::number_property!(InputServiceState, "MouseDeltaSensitivity", "Mouse", mouse_delta_sensitivity, 0.0, 10.0)
        },
        PropertyDescriptor {
            name: "KeyboardEnabled",
            kind: PropertyKind::Bool,
            category: "Devices",
            read_only: true,
            serialized: false,
            get: |_| Variant::Bool(crate::input::snapshot().keyboard),
            set: None,
        },
        PropertyDescriptor {
            name: "MouseEnabled",
            kind: PropertyKind::Bool,
            category: "Devices",
            read_only: true,
            serialized: false,
            get: |_| Variant::Bool(crate::input::snapshot().mouse),
            set: None,
        },
        PropertyDescriptor {
            name: "GamepadEnabled",
            kind: PropertyKind::Bool,
            category: "Devices",
            read_only: true,
            serialized: false,
            get: |_| Variant::Bool(!crate::input::snapshot().gamepads.is_empty()),
            set: None,
        },
    ],
    new_state: || Box::new(InputServiceState::default()),
};

pub static MEMORY_SERVICE: ClassDescriptor = ClassDescriptor {
    name: "MemoryService",
    superclass: Some(&SERVICE_INSTANCE),
    is_abstract: false,
    meta: meta("🧠").scope(ServiceScope::Both).hidden(),
    properties: &[],
    new_state: no_state,
};

pub static DATA_STORE_SERVICE: ClassDescriptor = ClassDescriptor {
    name: "DataStoreService",
    superclass: Some(&SERVICE_INSTANCE),
    is_abstract: false,
    meta: meta("💾").scope(ServiceScope::Both).hidden(),
    properties: &[],
    new_state: no_state,
};

pub static SCENE_SERVICE: ClassDescriptor = ClassDescriptor {
    name: "SceneService",
    superclass: Some(&SERVICE_INSTANCE),
    is_abstract: false,
    meta: meta("🎬").scope(ServiceScope::Both).hidden(),
    properties: &[],
    new_state: no_state,
};

pub static BUILD_SERVICE: ClassDescriptor = ClassDescriptor {
    name: "BuildService",
    superclass: Some(&SERVICE_INSTANCE),
    is_abstract: false,
    meta: meta("🔌").scope(ServiceScope::Server).hidden(),
    properties: &[],
    new_state: no_state,
};

#[derive(Clone, Debug, PartialEq)]
pub struct HttpServiceState {
    pub http_enabled: bool,
}

impl Default for HttpServiceState {
    fn default() -> Self {
        Self { http_enabled: true }
    }
}

super::props::tracked_fields!(HttpServiceState {
    http_enabled => "HttpEnabled",
});

pub static HTTP_SERVICE: ClassDescriptor = ClassDescriptor {
    name: "HttpService",
    superclass: Some(&SERVICE_INSTANCE),
    is_abstract: false,
    meta: meta("🌐").scope(ServiceScope::Both).hidden(),
    properties: &[super::props::bool_property!(HttpServiceState, "HttpEnabled", "Security", http_enabled)],
    new_state: || Box::new(HttpServiceState::default()),
};

pub static COLLECTION_SERVICE: ClassDescriptor = ClassDescriptor {
    name: "CollectionService",
    superclass: Some(&SERVICE_INSTANCE),
    is_abstract: false,
    meta: meta("🏷").scope(ServiceScope::Both).hidden(),
    properties: &[],
    new_state: no_state,
};

pub static DEBRIS_SERVICE: ClassDescriptor = ClassDescriptor {
    name: "DebrisService",
    superclass: Some(&SERVICE_INSTANCE),
    is_abstract: false,
    meta: meta("🧹").scope(ServiceScope::Both).hidden(),
    properties: &[],
    new_state: no_state,
};

pub static SKYBOX: ClassDescriptor = ClassDescriptor {
    name: "Skybox",
    superclass: Some(&BASE_INSTANCE),
    is_abstract: false,
    meta: meta("🌌").creatable("Lighting"),
    properties: &[],
    new_state: no_state,
};

#[derive(Clone, Default)]
pub struct NetworkingState {
    pub server_address: String,
    pub require_approval: bool,
    pub connection: Option<crate::net::ConnectionSlot>,
}

impl NetworkingState {
    fn hub(&self) -> Option<crate::net::NetworkHub> {
        self.connection.as_ref().and_then(|slot| slot.read().clone())
    }
}

impl TrackedState for NetworkingState {
    fn changed_properties(before: &Self, after: &Self) -> Vec<&'static str> {
        let mut changed = Vec::new();
        if before.server_address != after.server_address {
            changed.push("ServerAddress");
        }
        if before.require_approval != after.require_approval {
            changed.push("RequireApproval");
        }
        changed
    }
}

pub static NETWORKING_SERVICE: ClassDescriptor = ClassDescriptor {
    name: "NetworkingService",
    superclass: Some(&SERVICE_INSTANCE),
    is_abstract: false,
    meta: meta("📡").scope(ServiceScope::Both).hidden(),
    properties: &[
        PropertyDescriptor {
            name: "ServerAddress",
            kind: PropertyKind::String,
            category: "Networking",
            read_only: false,
            serialized: true,
            get: |instance| Variant::String(read(instance, |state: &NetworkingState| state.server_address.clone())),
            set: Some(|instance, value| {
                let address = value.string_value()?;
                write(instance, |state: &mut NetworkingState| state.server_address = address)
            }),
        },
        PropertyDescriptor {
            name: "RequireApproval",
            kind: PropertyKind::Bool,
            category: "Networking",
            read_only: false,
            serialized: true,
            get: |instance| Variant::Bool(read(instance, |state: &NetworkingState| state.require_approval)),
            set: Some(|instance, value| {
                let required = value.bool_value()?;
                write(instance, |state: &mut NetworkingState| state.require_approval = required)
            }),
        },
        PropertyDescriptor {
            name: "IsServer",
            kind: PropertyKind::Bool,
            category: "Networking",
            read_only: true,
            serialized: false,
            get: |instance| {
                Variant::Bool(read(instance, |state: &NetworkingState| {
                    state.hub().is_some_and(|hub| hub.role() == crate::net::NetworkRole::Server)
                }))
            },
            set: None,
        },
        PropertyDescriptor {
            name: "IsConnected",
            kind: PropertyKind::Bool,
            category: "Networking",
            read_only: true,
            serialized: false,
            get: |instance| {
                Variant::Bool(read(instance, |state: &NetworkingState| state.hub().is_some_and(|hub| hub.is_connected())))
            },
            set: None,
        },
    ],
    new_state: || Box::new(NetworkingState::default()),
};

pub static CONNECTION_SERVICE: ClassDescriptor = ClassDescriptor {
    name: "ConnectionService",
    superclass: Some(&SERVICE_INSTANCE),
    is_abstract: false,
    meta: meta("🔌").scope(ServiceScope::Both).hidden(),
    properties: &[],
    new_state: no_state,
};

pub static FOLDER: ClassDescriptor = ClassDescriptor {
    name: "Folder",
    superclass: Some(&BASE_INSTANCE),
    is_abstract: false,
    meta: meta("📁").creatable("Organization"),
    properties: &[],
    new_state: no_state,
};

pub static SYNC_FOLDER: ClassDescriptor = ClassDescriptor {
    name: "SyncFolder",
    superclass: Some(&FOLDER),
    is_abstract: false,
    meta: meta("🔁").creatable("Organization"),
    properties: &[DEFAULT_PATH],
    new_state: || Box::new(ScriptServiceState::default()),
};

pub static CAMERA: ClassDescriptor = ClassDescriptor {
    name: "Camera",
    superclass: Some(&BASE_INSTANCE),
    is_abstract: false,
    meta: meta("🎥").creatable("World"),
    properties: &[
        PropertyDescriptor {
            name: "CameraType",
            kind: PropertyKind::Enum(&CAMERA_TYPE),
            category: "Camera",
            read_only: false,
            serialized: true,
            get: |instance| Variant::Enum(read(instance, |state: &CameraState| state.camera_type.to_item())),
            set: Some(|instance, value| {
                let item = value.enum_value()?;
                let camera_type = CameraType::from_item(item)
                    .ok_or_else(|| InstanceError::InvalidValue(format!("{item} is not a CameraType")))?;
                write(instance, |state: &mut CameraState| state.camera_type = camera_type)
            }),
        },
        PropertyDescriptor {
            name: "CFrame",
            kind: PropertyKind::CFrame,
            category: "Camera",
            read_only: false,
            serialized: true,
            get: |instance| Variant::CFrame(read(instance, |state: &CameraState| state.cframe)),
            set: Some(|instance, value| {
                let cframe = value.cframe_value()?;
                write(instance, |state: &mut CameraState| state.cframe = cframe)
            }),
        },
        PropertyDescriptor {
            name: "Position",
            kind: PropertyKind::Vector3,
            category: "Camera",
            read_only: false,
            serialized: false,
            get: |instance| Variant::Vector3(read(instance, |state: &CameraState| state.cframe.position())),
            set: Some(|instance, value| {
                let position = value.vector3_value()?;
                write(instance, |state: &mut CameraState| state.cframe = state.cframe.with_position(position))
            }),
        },
        PropertyDescriptor {
            name: "FieldOfView",
            kind: PropertyKind::Number,
            category: "Camera",
            read_only: false,
            serialized: true,
            get: |instance| Variant::Number(read(instance, |state: &CameraState| state.field_of_view) as f64),
            set: Some(|instance, value| {
                let field_of_view = clamp_field_of_view(value.number_value()? as f32);
                write(instance, |state: &mut CameraState| state.field_of_view = field_of_view)
            }),
        },
    ],
    new_state: || Box::new(CameraState::default()),
};

pub fn clamp_field_of_view(field_of_view: f32) -> f32 {
    field_of_view.clamp(1.0, 120.0)
}

pub static BASE_SCRIPT: ClassDescriptor = ClassDescriptor {
    name: "BaseScript",
    superclass: Some(&BASE_INSTANCE),
    is_abstract: true,
    meta: meta("📄"),
    properties: &[
        super::props::bool_property!(ScriptState, "YieldForInstance", "Expose", yield_for_instance),
        PropertyDescriptor {
        name: "ExposeInstances",
        kind: PropertyKind::String,
        category: "Hidden",
        read_only: false,
        serialized: true,
        get: |instance| Variant::String(read(instance, |state: &ScriptState| state.expose_instances.clone())),
        set: Some(|instance, value| {
            let text = value.string_value()?;
            write(instance, |state: &mut ScriptState| state.expose_instances = text)
        }),
    }, PropertyDescriptor {
        name: "SourcePath",
        kind: PropertyKind::String,
        category: "Source",
        read_only: false,
        serialized: true,
        get: |instance| Variant::String(read(instance, |state: &ScriptState| state.source_path.clone())),
        set: Some(|instance, value| {
            let path = normalize_source_path(&value.string_value()?);
            write(instance, |state: &mut ScriptState| state.source_path = path)
        }),
    }],
    new_state: || Box::new(ScriptState::default()),
};

pub fn normalize_source_path(path: &str) -> String {
    path.replace('\\', "/")
}

const SCRIPT_ENABLED: PropertyDescriptor = PropertyDescriptor {
    name: "Enabled",
    kind: PropertyKind::Bool,
    category: "Behavior",
    read_only: false,
    serialized: true,
    get: |instance| Variant::Bool(read(instance, |state: &ScriptState| state.enabled)),
    set: Some(|instance, value| {
        let enabled = value.bool_value()?;
        write(instance, |state: &mut ScriptState| state.enabled = enabled)
    }),
};

pub static SCRIPT: ClassDescriptor = ClassDescriptor {
    name: "Script",
    superclass: Some(&BASE_SCRIPT),
    is_abstract: false,
    meta: meta("📜").creatable("Scripting"),
    properties: &[SCRIPT_ENABLED],
    new_state: || Box::new(ScriptState::default()),
};

pub static SERVER_SCRIPT: ClassDescriptor = ClassDescriptor {
    name: "ServerScript",
    superclass: Some(&BASE_SCRIPT),
    is_abstract: false,
    meta: meta("🧵").creatable("Scripting"),
    properties: &[SCRIPT_ENABLED],
    new_state: || Box::new(ScriptState::default()),
};

pub static SPAWNABLE_SCRIPT: ClassDescriptor = ClassDescriptor {
    name: "SpawnableScript",
    superclass: Some(&BASE_SCRIPT),
    is_abstract: false,
    meta: meta("🪺").creatable("Scripting"),
    properties: &[
        SCRIPT_ENABLED,
        PropertyDescriptor {
            name: "SpawnSignalName",
            kind: PropertyKind::String,
            category: "Behavior",
            read_only: false,
            serialized: true,
            get: |instance| Variant::String(read(instance, |state: &ScriptState| state.spawn_signal_name.clone())),
            set: Some(|instance, value| {
                let name = value.string_value()?;
                write(instance, |state: &mut ScriptState| state.spawn_signal_name = name)
            }),
        },
    ],
    new_state: || Box::new(ScriptState::default()),
};

pub fn is_server_only_script(instance: &super::Instance) -> bool {
    matches!(instance.class_name(), "ServerScript" | "SpawnableScript")
}

pub static BEHAVIOUR_SCRIPT: ClassDescriptor = ClassDescriptor {
    name: "BehaviourScript",
    superclass: Some(&BASE_SCRIPT),
    is_abstract: false,
    meta: meta("🧩").creatable("Scripting"),
    properties: &[],
    new_state: || Box::new(ScriptState::default()),
};

pub static MODULE_SCRIPT: ClassDescriptor = ClassDescriptor {
    name: "ModuleScript",
    superclass: Some(&BASE_SCRIPT),
    is_abstract: false,
    meta: meta("📦").creatable("Scripting"),
    properties: &[],
    new_state: || Box::new(ScriptState::default()),
};

pub static FILE_ASSET: ClassDescriptor = ClassDescriptor {
    name: "FileAsset",
    superclass: Some(&BASE_INSTANCE),
    is_abstract: false,
    meta: meta("🗎"),
    properties: &[PropertyDescriptor {
        name: "AssetPath",
        kind: PropertyKind::String,
        category: "Data",
        read_only: true,
        serialized: true,
        get: |instance| Variant::String(read(instance, |state: &FileAssetState| state.asset_path.clone())),
        set: Some(|instance, value| {
            let path = value.string_value()?;
            write(instance, |state: &mut FileAssetState| state.asset_path = path)
        }),
    }],
    new_state: || Box::new(FileAssetState::default()),
};

pub static CORE_CLASSES: [&ClassDescriptor; 48] = [
    &BASE_INSTANCE,
    &SERVICE_INSTANCE,
    &DATA_MODEL,
    &WORKSPACE,
    &FILE_STORAGE,
    &RENDERED_STORAGE,
    &GAME_STORAGE,
    &GAME_UI,
    &GAME_SCRIPT_SERVICE,
    &GAME_MODULE_SERVICE,
    &LOADING_SERVICE,
    &POPUP_SERVICE,
    &MESSAGING_SERVICE,
    &LIGHTING_SERVICE,
    &SOUND_SERVICE,
    &SERVER_SCRIPT_SERVICE,
    &NETWORKING_SERVICE,
    &CONNECTION_SERVICE,
    &ENVIRONMENT_SERVICE,
    &ASSET_SERVICE,
    &RUN_SERVICE,
    &MEMORY_SERVICE,
    &DEBRIS_SERVICE,
    &HTTP_SERVICE,
    &COLLECTION_SERVICE,
    &BUILD_SERVICE,
    &SCENE_SERVICE,
    &DATA_STORE_SERVICE,
    &USER_INPUT_SERVICE,
    &SKYBOX,
    &FILE_DIRECTORY,
    &super::parts::BASE_PART,
    &super::parts::PART,
    &super::parts::MATERIAL,
    &super::parts::WELD,
    &super::parts::UNION,
    &super::parts::MESH_PART,
    &super::parts::MODEL,
    &FOLDER,
    &SYNC_FOLDER,
    &CAMERA,
    &BASE_SCRIPT,
    &SCRIPT,
    &MODULE_SCRIPT,
    &BEHAVIOUR_SCRIPT,
    &SERVER_SCRIPT,
    &SPAWNABLE_SCRIPT,
    &FILE_ASSET,
];

pub fn all_classes() -> Vec<&'static ClassDescriptor> {
    CORE_CLASSES
        .iter()
        .chain(super::lighting::LIGHTING_CLASSES.iter())
        .chain(super::sky::SKY_CLASSES.iter())
        .chain(super::animation::ANIMATION_CLASSES.iter())
        .chain(super::texture::TEXTURE_CLASSES.iter())
        .chain(super::shadable::SHADABLE_CLASSES.iter())
        .chain(super::collision::COLLISION_CLASSES.iter())
        .chain(super::sound::SOUND_CLASSES.iter())
        .chain(super::gui::GUI_CLASSES.iter())
        .chain(super::detector::DETECTOR_CLASSES.iter())
        .chain(super::plugin::PLUGIN_CLASSES.iter())
        .chain(super::medium::MEDIUM_CLASSES.iter())
        .chain(super::light_effects::LIGHT_EFFECT_CLASSES.iter())
        .chain(super::voxel::VOXEL_CLASSES.iter())
        .chain(super::physics_object::PHYSICS_OBJECT_CLASSES.iter())
        .chain(super::editable::EDITABLE_CLASSES.iter())
        .chain(super::nanite::NANITE_CLASSES.iter())
        .chain(super::overlap::OVERLAP_CLASSES.iter())
        .chain(super::trail::TRAIL_CLASSES.iter())
        .chain(super::post_volume::POST_VOLUME_CLASSES.iter())
        .chain(super::sar::SAR_CLASSES.iter())
        .copied()
        .collect()
}
