use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::instance::{ClassExt, Instance, PropertyDescriptor, PropertyKind, SerializedValue, Variant, class_registry, game};
use crate::vfs::Vfs;

pub const PROJECT_FILE: &str = "project.shade";
pub const SERVER_FILE: &str = "server.shadeserver";
pub const SHARED_FILE: &str = "shared.shadeshared";
pub const CUSTOM_FILE: &str = "custom.shadecustom";
pub const SCENE_EXTENSION: &str = "shadescene";
pub const DEFAULT_SCENE: &str = "Main";
pub const MODEL_EXTENSION: &str = "shademodel";
pub const SCRIPT_EXTENSION: &str = "luau";
pub const ASSETS_DIR: &str = "assets";
pub const SCRIPTS_DIR: &str = "scripts";
pub const SCENES_DIR: &str = "scenes";
pub const EXTENSIONS_DIR: &str = "extensions";
pub const BUILD_DIR: &str = "build";
pub const FORMAT_VERSION: u32 = 2;

#[derive(Debug)]
pub enum ProjectError {
    Io(io::Error),
    Format(serde_json::Error),
    Invalid(String),
}

impl fmt::Display for ProjectError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(f, "{error}"),
            Self::Format(error) => write!(f, "invalid project file: {error}"),
            Self::Invalid(message) => write!(f, "{message}"),
        }
    }
}

impl std::error::Error for ProjectError {}

impl From<io::Error> for ProjectError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<serde_json::Error> for ProjectError {
    fn from(error: serde_json::Error) -> Self {
        Self::Format(error)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SerializedInstance {
    pub class: String,
    pub uuid: Uuid,
    pub name: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub properties: BTreeMap<String, SerializedValue>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub attributes: BTreeMap<String, SerializedValue>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub shader_parameters: BTreeMap<String, SerializedValue>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub shader_textures: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<SerializedInstance>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum BuildMethod {
    #[default]
    Executable,
    SharedLibrary,
}

impl BuildMethod {
    pub const ALL: [BuildMethod; 2] = [BuildMethod::Executable, BuildMethod::SharedLibrary];

    pub fn label(self) -> &'static str {
        match self {
            BuildMethod::Executable => "Executable (default)",
            BuildMethod::SharedLibrary => "Shared library for a host program",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CompileSettings {
    pub windows: bool,
    pub linux: bool,
    pub release: bool,
    pub include_server: bool,
    pub include_environment_key: bool,
    pub output_directory: String,
    pub game_build: BuildMethod,
    pub server_build: BuildMethod,
}

impl Default for CompileSettings {
    fn default() -> Self {
        Self {
            windows: cfg!(windows),
            linux: !cfg!(windows),
            release: true,
            include_server: true,
            include_environment_key: false,
            output_directory: BUILD_DIR.to_string(),
            game_build: BuildMethod::Executable,
            server_build: BuildMethod::Executable,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ProjectSettings {
    pub game_name: String,
    pub author: String,
    pub version: String,
    pub icon: String,
    pub show_splash: bool,
    pub compile: CompileSettings,
}

impl Default for ProjectSettings {
    fn default() -> Self {
        Self {
            game_name: String::new(),
            author: String::new(),
            version: String::from("0.1.0"),
            icon: String::new(),
            show_splash: true,
            compile: CompileSettings::default(),
        }
    }
}

impl ProjectSettings {
    pub fn window_title(&self, project_name: &str) -> String {
        let name = self.game_name.trim();
        if name.is_empty() { project_name.to_string() } else { name.to_string() }
    }
}

#[derive(Serialize, Deserialize)]
struct ProjectFile {
    format: u32,
    name: String,
    start_scene: String,
    #[serde(default)]
    settings: ProjectSettings,
}

#[derive(Serialize, Deserialize)]
struct SceneFile {
    format: u32,
    game: SerializedInstance,
}

#[derive(Clone, Debug)]
pub struct Project {
    root: PathBuf,
    name: String,
    start_scene: String,
    settings: ProjectSettings,
}

impl Project {
    pub fn create(root: impl Into<PathBuf>, name: &str) -> Result<Self, ProjectError> {
        let settings = ProjectSettings { game_name: name.to_string(), ..ProjectSettings::default() };
        let project = Self { root: root.into(), name: name.to_string(), start_scene: DEFAULT_SCENE.to_string(), settings };
        project.ensure_layout()?;
        if !project.scene_path(DEFAULT_SCENE).exists() {
            project.write_scene(DEFAULT_SCENE, &game::new_scene_game(None))?;
        }
        if !project.shared_path().exists() {
            project.write_shared(&game::new_shared_tree())?;
        }
        project.write_project_file()?;
        project.write_editor_settings()?;
        Ok(project)
    }

    fn write_editor_settings(&self) -> io::Result<()> {
        let directory = self.root.join(".vscode");
        let path = directory.join("settings.json");
        if path.exists() {
            return Ok(());
        }
        std::fs::create_dir_all(&directory)?;
        let settings = serde_json::json!({
            "luau-lsp.platform.type": "standard",
            "luau-lsp.types.definitionFiles": [crate::typedefs::TYPES_FILE],
            "luau-lsp.sourcemap.enabled": false,
        });
        std::fs::write(path, serde_json::to_vec_pretty(&settings).map_err(io::Error::other)?)
    }

    pub fn open(root: impl Into<PathBuf>) -> Result<Self, ProjectError> {
        let root = root.into();
        let file: ProjectFile = serde_json::from_slice(&crate::pack::read(&root.join(PROJECT_FILE))?)?;
        if file.format > FORMAT_VERSION {
            return Err(ProjectError::Invalid(format!(
                "project format {} is newer than supported format {FORMAT_VERSION}",
                file.format
            )));
        }
        let mut settings = file.settings;
        if settings.game_name.trim().is_empty() {
            settings.game_name = file.name.clone();
        }
        let project = Self { root, name: file.name, start_scene: file.start_scene, settings };
        if crate::pack::is_packed(&project.root) {
            return Ok(project);
        }
        project.ensure_layout()?;
        if !project.scene_path(&project.start_scene).exists() {
            project.write_scene(&project.start_scene, &game::new_scene_game(None))?;
        }
        Ok(project)
    }

    fn write_project_file(&self) -> Result<(), ProjectError> {
        let file = ProjectFile {
            format: FORMAT_VERSION,
            name: self.name.clone(),
            start_scene: self.start_scene.clone(),
            settings: self.settings.clone(),
        };
        write_atomic(&self.file_path(), &serde_json::to_vec_pretty(&file)?)?;
        Ok(())
    }

    pub fn start_scene(&self) -> &str {
        &self.start_scene
    }

    pub fn settings(&self) -> &ProjectSettings {
        &self.settings
    }

    pub fn with_settings(mut self, settings: ProjectSettings) -> Self {
        self.settings = settings;
        self
    }

    pub fn set_settings(&mut self, settings: ProjectSettings) -> Result<(), ProjectError> {
        self.settings = settings;
        self.write_project_file()
    }

    pub fn set_name(&mut self, name: &str) -> Result<(), ProjectError> {
        if name.trim().is_empty() {
            return Err(ProjectError::Invalid("project names cannot be empty".into()));
        }
        self.name = name.trim().to_string();
        self.write_project_file()
    }

    pub fn extensions_dir(&self) -> PathBuf {
        self.root.join(EXTENSIONS_DIR)
    }

    pub fn extension_crates(&self) -> Vec<PathBuf> {
        let mut crates: Vec<PathBuf> = std::fs::read_dir(self.extensions_dir())
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| path.join("Cargo.toml").exists())
            .collect();
        crates.sort();
        crates
    }

    pub fn set_start_scene(&mut self, scene: &str) -> Result<(), ProjectError> {
        if !self.scene_path(scene).exists() {
            return Err(ProjectError::Invalid(format!("scene {scene} does not exist")));
        }
        self.start_scene = scene.to_string();
        self.write_project_file()
    }

    pub fn shared_path(&self) -> PathBuf {
        self.root.join(SHARED_FILE)
    }

    pub fn load_shared(&self) -> Result<Instance, ProjectError> {
        let path = self.shared_path();
        if !crate::pack::exists(&path) {
            return Ok(game::new_shared_tree());
        }
        decode_shared(&crate::pack::read(&path)?)
    }

    pub fn write_shared(&self, shared: &Instance) -> Result<(), ProjectError> {
        write_atomic(&self.shared_path(), &encode_scene(shared)?)?;
        Ok(())
    }

    pub fn custom_path(&self) -> PathBuf {
        self.root.join(CUSTOM_FILE)
    }

    pub fn load_custom(&self) -> Result<Instance, ProjectError> {
        let path = self.custom_path();
        if !crate::pack::exists(&path) {
            return Ok(game::new_custom_tree());
        }
        decode_custom(&crate::pack::read(&path)?)
    }

    pub fn write_custom(&self, custom: &Instance) -> Result<(), ProjectError> {
        write_atomic(&self.custom_path(), &encode_scene(custom)?)?;
        Ok(())
    }

    pub fn server_path(&self) -> PathBuf {
        self.root.join(SERVER_FILE)
    }

    pub fn load_server(&self) -> Result<Instance, ProjectError> {
        let path = self.server_path();
        if !crate::pack::exists(&path) {
            return Ok(game::new_server_game());
        }
        decode_server(&crate::pack::read(&path)?)
    }

    pub fn write_server(&self, server: &Instance) -> Result<(), ProjectError> {
        write_atomic(&self.server_path(), &encode_scene(server)?)?;
        Ok(())
    }

    pub fn scene_path(&self, scene: &str) -> PathBuf {
        self.scenes_dir().join(format!("{scene}.{SCENE_EXTENSION}"))
    }

    pub fn scene_names(&self) -> Vec<String> {
        if let Some(files) = crate::pack::files_under(&self.scenes_dir()) {
            let mut names: Vec<String> = files
                .iter()
                .filter_map(|file| file.strip_suffix(&format!(".{SCENE_EXTENSION}")).map(str::to_string))
                .filter(|name| !name.contains('/'))
                .collect();
            names.sort();
            return names;
        }
        let mut names: Vec<String> = std::fs::read_dir(self.scenes_dir())
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|entry| {
                let path = entry.path();
                if path.extension()? != SCENE_EXTENSION {
                    return None;
                }
                Some(path.file_stem()?.to_string_lossy().to_string())
            })
            .collect();
        names.sort();
        names
    }

    pub fn create_scene(&self, scene: &str) -> Result<(), ProjectError> {
        if !is_valid_scene_name(scene) {
            return Err(ProjectError::Invalid(format!("\"{scene}\" is not a valid scene name")));
        }
        if self.scene_path(scene).exists() {
            return Err(ProjectError::Invalid(format!("scene {scene} already exists")));
        }
        self.write_scene(scene, &game::new_scene_game(None))
    }

    pub fn load_scene(&self, scene: &str, vfs: Option<Vfs>) -> Result<Instance, ProjectError> {
        decode_scene(&crate::pack::read(&self.scene_path(scene))?, vfs)
    }

    pub fn write_scene(&self, scene: &str, game: &Instance) -> Result<(), ProjectError> {
        write_atomic(&self.scene_path(scene), &encode_scene(game)?)?;
        Ok(())
    }

    pub fn open_or_create(root: impl Into<PathBuf>) -> Result<Self, ProjectError> {
        let root = root.into();
        if root.join(PROJECT_FILE).exists() {
            return Self::open(root);
        }
        let name = root
            .file_name()
            .map(|name| name.to_string_lossy().to_string())
            .unwrap_or_else(|| "Untitled".to_string());
        Self::create(root, &name)
    }

    fn ensure_layout(&self) -> io::Result<()> {
        for directory in [ASSETS_DIR, SCENES_DIR, EXTENSIONS_DIR] {
            std::fs::create_dir_all(self.root.join(directory))?;
        }
        Ok(())
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn file_path(&self) -> PathBuf {
        self.root.join(PROJECT_FILE)
    }

    pub fn assets_dir(&self) -> PathBuf {
        self.root.join(ASSETS_DIR)
    }

    pub fn scripts_dir(&self) -> PathBuf {
        self.root.join(SCRIPTS_DIR)
    }

    pub fn scenes_dir(&self) -> PathBuf {
        self.root.join(SCENES_DIR)
    }

    pub fn vfs(&self) -> Vfs {
        Vfs::new(self.assets_dir())
    }

    pub fn resolve(&self, relative: &str) -> PathBuf {
        self.root.join(relative)
    }

    pub fn relative_path(&self, absolute: &Path) -> Option<String> {
        let relative = absolute.strip_prefix(&self.root).ok()?;
        Some(
            relative
                .components()
                .map(|component| component.as_os_str().to_string_lossy().to_string())
                .collect::<Vec<_>>()
                .join("/"),
        )
    }

    pub fn create_script_file(&self, base_name: &str, contents: &str) -> io::Result<String> {
        let directory = self.scripts_dir();
        std::fs::create_dir_all(&directory)?;
        let sanitized: String = base_name
            .chars()
            .map(|character| if character.is_alphanumeric() || character == '_' { character } else { '_' })
            .collect();
        let stem = if sanitized.is_empty() { "Script".to_string() } else { sanitized };
        let mut index = 0;
        loop {
            let file_name = if index == 0 {
                format!("{stem}.{SCRIPT_EXTENSION}")
            } else {
                format!("{stem}{index}.{SCRIPT_EXTENSION}")
            };
            let path = directory.join(&file_name);
            if !path.exists() {
                std::fs::write(&path, contents)?;
                return Ok(format!("{SCRIPTS_DIR}/{file_name}"));
            }
            index += 1;
        }
    }
}

pub fn is_valid_scene_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name.chars().all(|character| character.is_alphanumeric() || character == '_' || character == '-' || character == ' ')
}

pub fn encode_scene(game: &Instance) -> Result<Vec<u8>, ProjectError> {
    encode_snapshot(snapshot_scene(game)?)
}

pub fn snapshot_scene(game: &Instance) -> Result<SerializedInstance, ProjectError> {
    serialize_with(game, false).ok_or_else(|| ProjectError::Invalid("the game is not archivable".to_string()))
}

pub fn encode_snapshot(root: SerializedInstance) -> Result<Vec<u8>, ProjectError> {
    Ok(serde_json::to_vec_pretty(&SceneFile { format: FORMAT_VERSION, game: root })?)
}

pub fn parse_tree_file(bytes: &[u8]) -> Result<SerializedInstance, ProjectError> {
    read_tree(bytes)
}

pub fn parse_model_file(bytes: &[u8]) -> Result<SerializedInstance, ProjectError> {
    if crate::binary::is_binary(bytes) {
        return crate::binary::decode(bytes).map_err(|error| ProjectError::Invalid(error.to_string()));
    }
    Ok(serde_json::from_slice(bytes)?)
}

fn read_tree(bytes: &[u8]) -> Result<SerializedInstance, ProjectError> {
    if crate::binary::is_binary(bytes) {
        return crate::binary::decode(bytes).map_err(|error| ProjectError::Invalid(error.to_string()));
    }
    let file: SceneFile = serde_json::from_slice(bytes)?;
    if file.format > FORMAT_VERSION {
        return Err(ProjectError::Invalid(format!(
            "scene format {} is newer than supported format {FORMAT_VERSION}",
            file.format
        )));
    }
    Ok(file.game)
}

pub fn strip_server_only(tree: &mut SerializedInstance) {
    tree.children.retain(|child| !matches!(child.class.as_str(), "ServerScript" | "SpawnableScript"));
    for child in &mut tree.children {
        strip_server_only(child);
    }
}

pub fn compile_client_tree_file(bytes: &[u8]) -> Result<Vec<u8>, ProjectError> {
    let mut tree = match crate::binary::is_binary(bytes) {
        true => read_tree(bytes)?,
        false => match serde_json::from_slice::<SceneFile>(bytes) {
            Ok(file) => file.game,
            Err(_) => serde_json::from_slice::<SerializedInstance>(bytes)?,
        },
    };
    strip_server_only(&mut tree);
    Ok(crate::binary::encode(&tree))
}

pub fn compile_tree_file(bytes: &[u8]) -> Result<Vec<u8>, ProjectError> {
    if crate::binary::is_binary(bytes) {
        return Ok(bytes.to_vec());
    }
    let tree = match serde_json::from_slice::<SceneFile>(bytes) {
        Ok(file) => file.game,
        Err(_) => serde_json::from_slice::<SerializedInstance>(bytes)?,
    };
    Ok(crate::binary::encode(&tree))
}

pub fn decode_scene(bytes: &[u8], vfs: Option<Vfs>) -> Result<Instance, ProjectError> {
    let game = deserialize_game(&read_tree(bytes)?)?;
    game::remove_services(&game, |scope| !scope.in_scene() && !scope.in_custom());
    game::ensure_scene_services(&game, vfs);
    Ok(game)
}

pub fn decode_server(bytes: &[u8]) -> Result<Instance, ProjectError> {
    let server = deserialize_game(&read_tree(bytes)?)?;
    server.set_name_raw(game::SERVER_NAME.to_string());
    game::remove_services(&server, |scope| !scope.in_server() && !scope.in_custom());
    game::ensure_server_services(&server);
    Ok(server)
}

pub fn decode_shared(bytes: &[u8]) -> Result<Instance, ProjectError> {
    let shared = deserialize_game(&read_tree(bytes)?)?;
    shared.set_name_raw(game::SHARED_NAME.to_string());
    game::remove_services(&shared, |scope| !scope.in_shared() && !scope.in_custom());
    game::ensure_shared_services(&shared);
    Ok(shared)
}

pub fn decode_custom(bytes: &[u8]) -> Result<Instance, ProjectError> {
    let custom = deserialize_game(&read_tree(bytes)?)?;
    custom.set_name_raw(game::CUSTOM_NAME.to_string());
    game::ensure_custom_services(&custom);
    let leftovers = game::custom_leftovers(&custom);
    if !leftovers.is_empty() {
        let names: Vec<String> = leftovers.iter().map(Instance::name).collect();
        let (verb, pronoun) = if names.len() == 1 { ("is", "it") } else { ("are", "them") };
        crate::custom::report(crate::custom::Diagnostic::warning(
            CUSTOM_FILE,
            1,
            format!("{} {verb} in the Custom panel but not a `service custom` service, so games don't get {pronoun}; move what you need elsewhere", names.join(", ")),
        ));
    }
    Ok(custom)
}

fn filter_custom_tree(tree: &mut SerializedInstance, server: bool) {
    tree.children.retain(|child| {
        class_registry()
            .get(&child.class)
            .filter(|class| class.is_service())
            .and_then(|class| class.meta.scope.custom_reach())
            .is_some_and(|reach| if server { reach.server() } else { reach.client() })
    });
    if !server {
        strip_server_only(tree);
    }
}

pub fn compile_custom_tree_file(bytes: &[u8], server: bool) -> Result<Option<Vec<u8>>, ProjectError> {
    let mut tree = match crate::binary::is_binary(bytes) {
        true => read_tree(bytes)?,
        false => match serde_json::from_slice::<SceneFile>(bytes) {
            Ok(file) => file.game,
            Err(_) => serde_json::from_slice::<SerializedInstance>(bytes)?,
        },
    };
    filter_custom_tree(&mut tree, server);
    Ok((!tree.children.is_empty()).then(|| crate::binary::encode(&tree)))
}

pub fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let temporary = path.with_extension("tmp");
    std::fs::write(&temporary, bytes)?;
    std::fs::rename(&temporary, path)
}

pub fn serialize_instance(instance: &Instance) -> Option<SerializedInstance> {
    serialize_with(instance, true)
}

fn serialize_with(instance: &Instance, include_file_storage: bool) -> Option<SerializedInstance> {
    if !instance.archivable() {
        return None;
    }
    let skip_children = !include_file_storage && instance.class_name() == "FileStorage";
    let mut node = serialize_node(instance);
    if !skip_children {
        node.children = instance.children().iter().filter_map(|child| serialize_with(child, include_file_storage)).collect();
    }
    Some(node)
}

pub fn serialize_node(instance: &Instance) -> SerializedInstance {
    let properties = instance
        .class()
        .all_properties()
        .into_iter()
        .filter(|property| property.serialized)
        .filter_map(|property| {
            let value = (property.get)(instance);
            match (property.name, &value) {
                ("Behaviour", Variant::Instance(None)) | ("Awake", Variant::Bool(true)) => return None,
                ("BehaviourExpose", Variant::String(text)) if text.is_empty() => return None,
                ("DenyExternalEditing", Variant::Bool(true)) => return None,
                _ => {}
            }
            SerializedValue::from_variant(&value).map(|value| (property.name.to_string(), value))
        })
        .chain(crate::custom::extra_values(instance))
        .collect();
    SerializedInstance {
        class: instance.class_name().to_string(),
        uuid: instance.uuid(),
        name: instance.name(),
        properties,
        tags: instance.tags(),
        attributes: instance
            .attributes()
            .into_iter()
            .filter_map(|(name, value)| SerializedValue::from_variant(&value).map(|value| (name, value)))
            .collect(),
        shader_parameters: crate::shading::parameters::read_shader_data(instance, |parameters, _| {
            parameters.iter().filter_map(|(name, parameter)| SerializedValue::from_variant(&parameter.to_variant()).map(|value| (name.clone(), value))).collect()
        })
        .unwrap_or_default(),
        shader_textures: crate::shading::parameters::read_shader_data(instance, |_, textures| textures.clone()).unwrap_or_default(),
        children: Vec::new(),
    }
}

pub fn populate_file_storage(root: &Instance, project: &Project) {
    let Some(storage) = root.find_first_child_of_class("FileStorage") else {
        return;
    };
    let mut models: Vec<PathBuf> = std::fs::read_dir(project.assets_dir())
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|extension| extension == MODEL_EXTENSION))
        .collect();
    models.sort();
    for path in models {
        let loaded = std::fs::read(&path).map_err(ProjectError::Io).and_then(|bytes| load_model_bytes(&bytes));
        match loaded {
            Ok(model) => {
                if let Some(stem) = path.file_stem() {
                    model.set_name_raw(stem.to_string_lossy().to_string());
                }
                model.attach_unchecked(&storage);
            }
            Err(error) => bevy::log::warn!("could not load {}: {error}", path.display()),
        }
    }
}

pub fn encode_file_storage(root: &Instance) -> Result<Vec<(String, Vec<u8>)>, ProjectError> {
    let Some(storage) = root.find_first_child_of_class("FileStorage") else {
        return Ok(Vec::new());
    };
    storage
        .children()
        .into_iter()
        .filter(Instance::archivable)
        .map(|child| Ok((format!("{}.{MODEL_EXTENSION}", child.name()), encode_model(&child)?)))
        .collect()
}

pub(crate) enum ReferenceSlot {
    Property(&'static PropertyDescriptor),
    Raw(String),
}

pub(crate) struct PendingReference {
    instance: Instance,
    slot: ReferenceSlot,
    target: Option<Uuid>,
}

pub(crate) fn apply(instance: &Instance, property: &'static PropertyDescriptor, value: Variant) {
    let Some(setter) = property.set else {
        return;
    };
    match value.coerce(property.kind) {
        Ok(value) => {
            if let Err(error) = setter(instance, value) {
                bevy::log::warn!("could not restore {}.{}: {error}", instance.full_name(), property.name);
            }
        }
        Err(error) if instance.class().meta.custom.is_some() => crate::custom::report_restore_failure(instance, property.name, &error),
        Err(error) => bevy::log::warn!("could not restore {}.{}: {error}", instance.full_name(), property.name),
    }
}

fn build(
    data: &SerializedInstance,
    fresh_uuids: bool,
    by_uuid: &mut HashMap<Uuid, Instance>,
    references: &mut Vec<PendingReference>,
) -> Option<Instance> {
    let instance = build_node(data, fresh_uuids.then(Uuid::new_v4), by_uuid, references)?;
    for child in &data.children {
        if let Some(child) = build(child, fresh_uuids, by_uuid, references) {
            child.attach_unchecked(&instance);
        }
    }
    crate::instance::overlap::normalize(&instance);
    Some(instance)
}

pub(crate) fn resolve_class(data: &SerializedInstance) -> Option<&'static crate::instance::ClassDescriptor> {
    let class = match class_registry().get(&data.class) {
        Some(class) => class,
        None if crate::custom::parse::is_identifier(&data.class) => {
            bevy::log::warn!("{} \"{}\": class is not defined; keeping its data until the class exists", data.class, data.name);
            crate::custom::placeholder(&data.class)
        }
        None => {
            bevy::log::warn!("skipping {} \"{}\": class is not registered", data.class, data.name);
            return None;
        }
    };
    if class.is_abstract {
        bevy::log::warn!("skipping {} \"{}\": class is abstract", data.class, data.name);
        return None;
    }
    Some(class)
}

pub(crate) fn build_node(
    data: &SerializedInstance,
    uuid: Option<Uuid>,
    by_uuid: &mut HashMap<Uuid, Instance>,
    references: &mut Vec<PendingReference>,
) -> Option<Instance> {
    let class = resolve_class(data)?;
    let instance = Instance::with_uuid(class, uuid.unwrap_or(data.uuid));
    instance.set_name_raw(data.name.clone());
    by_uuid.insert(data.uuid, instance.clone());
    for (name, value) in &data.properties {
        let Some(property) = class.find_property(name) else {
            if class.meta.custom.is_some() {
                match value {
                    SerializedValue::Instance(target) => {
                        references.push(PendingReference { instance: instance.clone(), slot: ReferenceSlot::Raw(name.clone()), target: *target });
                    }
                    _ => crate::custom::store_serialized(&instance, name, value.clone()),
                }
            }
            continue;
        };
        match (property.kind, value) {
            (PropertyKind::Instance(_), SerializedValue::Instance(target)) => {
                references.push(PendingReference { instance: instance.clone(), slot: ReferenceSlot::Property(property), target: *target });
            }
            _ => apply(&instance, property, value.clone().into_variant(|_| None)),
        }
    }
    for tag in &data.tags {
        if let Err(error) = instance.add_tag(tag) {
            bevy::log::warn!("could not restore tag {tag} on {}: {error}", data.name);
        }
    }
    for (name, value) in &data.attributes {
        if let Err(error) = instance.set_attribute(name, value.clone().into_variant(|_| None)) {
            bevy::log::warn!("could not restore attribute {name} on {}: {error}", data.name);
        }
    }
    if !data.shader_parameters.is_empty() || !data.shader_textures.is_empty() {
        crate::shading::parameters::edit_shader_data(&instance, |parameters, textures| {
            for (name, value) in &data.shader_parameters {
                if let Some(parameter) = crate::shading::parameters::ShaderParameter::from_variant(&value.clone().into_variant(|_| None)) {
                    parameters.insert(name.clone(), parameter);
                }
            }
            textures.extend(data.shader_textures.iter().map(|(name, path)| (name.clone(), path.clone())));
        });
    }
    Some(instance)
}

pub(crate) fn resolve_references(by_uuid: &HashMap<Uuid, Instance>, references: Vec<PendingReference>) {
    for reference in references {
        let target = reference.target.and_then(|uuid| by_uuid.get(&uuid).cloned());
        let property = match reference.slot {
            ReferenceSlot::Property(property) => property,
            ReferenceSlot::Raw(name) => {
                crate::custom::store_raw(&reference.instance, &name, Variant::Instance(target));
                continue;
            }
        };
        if property.name == "Behaviour" {
            if target.as_ref().is_none_or(|target| target.class_name() == "BehaviourScript")
                && !reference.instance.is_a("BaseScript")
                && crate::custom::behaviour_allowed(&reference.instance)
            {
                reference.instance.restore_behaviour(target.as_ref());
            }
            continue;
        }
        apply(&reference.instance, property, Variant::Instance(target));
    }
}

fn deserialize_game(data: &SerializedInstance) -> Result<Instance, ProjectError> {
    if data.class != "DataModel" {
        return Err(ProjectError::Invalid(format!("project root must be a DataModel, found {}", data.class)));
    }
    let root = game::empty_game_with_uuid(data.uuid);
    let mut by_uuid = HashMap::new();
    let mut references = Vec::new();
    for child in &data.children {
        if let Some(child) = build(child, false, &mut by_uuid, &mut references) {
            if child.is_service() && root.find_first_child_of_class(child.class_name()).is_some() {
                continue;
            }
            child.attach_unchecked(&root);
        }
    }
    resolve_references(&by_uuid, references);
    crate::custom::report_hierarchy(&root);
    Ok(root)
}

pub fn deserialize_instance(data: &SerializedInstance, fresh_uuids: bool) -> Result<Instance, ProjectError> {
    let mut by_uuid = HashMap::new();
    let mut references = Vec::new();
    let instance = build(data, fresh_uuids, &mut by_uuid, &mut references)
        .ok_or_else(|| ProjectError::Invalid(format!("cannot load {} \"{}\"", data.class, data.name)))?;
    if instance.class().is_service() || instance.is_data_model() {
        return Err(ProjectError::Invalid("models cannot contain services".to_string()));
    }
    resolve_references(&by_uuid, references);
    crate::custom::report_hierarchy(&instance);
    if crate::instance::overlap::is_base_layer(&instance) {
        crate::instance::overlap::demote(&instance);
    }
    Ok(instance)
}

pub fn encode_model(instance: &Instance) -> Result<Vec<u8>, ProjectError> {
    let data = serialize_instance(instance)
        .ok_or_else(|| ProjectError::Invalid(format!("{} is not archivable", instance.full_name())))?;
    Ok(serde_json::to_vec_pretty(&data)?)
}

pub fn load_model_bytes(bytes: &[u8]) -> Result<Instance, ProjectError> {
    let data: SerializedInstance = if crate::binary::is_binary(bytes) {
        crate::binary::decode(bytes).map_err(|error| ProjectError::Invalid(error.to_string()))?
    } else {
        serde_json::from_slice(bytes)?
    };
    deserialize_instance(&data, true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::datatypes::CFrame;
    use crate::enums::{CameraType, LightingTechnology};
    use crate::instance::{ClassHandle, DataModel, Folder, Script};

    #[test]
    fn shader_textures_round_trip_for_every_shader_class() {
        let folder = Folder::new();
        for class in ["Material", "Shadable", "EffectMedium", "EffectMedium2D"] {
            let item = Instance::new(class).unwrap();
            item.set_name_raw(class.to_string());
            crate::shading::parameters::edit_shader_data(&item, |_, textures| {
                textures.insert(String::from("Pattern"), format!("textures/{class}.png"));
                textures.insert(String::from("Canvas"), String::from("textures/canvas.png"));
            })
            .unwrap();
            item.attach_unchecked(folder.instance());
        }
        let textures_of = |root: &Instance| -> Vec<(String, BTreeMap<String, String>)> {
            root.children()
                .into_iter()
                .map(|child| (child.class_name().to_string(), crate::shading::parameters::read_shader_data(&child, |_, textures| textures.clone()).unwrap()))
                .collect()
        };
        let expected = textures_of(folder.instance());
        assert_eq!(expected.len(), 4);
        let serialized = serialize_instance(folder.instance()).unwrap();
        let json = encode_model(folder.instance()).unwrap();
        assert!(String::from_utf8_lossy(&json).contains("\"shader_textures\""));
        assert_eq!(textures_of(&load_model_bytes(&json).unwrap()), expected);
        let binary = crate::binary::encode(&serialized);
        assert!(crate::binary::is_binary(&binary));
        assert_eq!(textures_of(&load_model_bytes(&binary).unwrap()), expected);
        assert_eq!(textures_of(&folder.instance().deep_clone()), expected);
    }

    #[test]
    fn splash_setting_round_trips_and_defaults_on() {
        let directory = std::env::temp_dir().join(format!("shade-splash-setting-{}", Uuid::new_v4()));
        let mut project = Project::create(&directory, "Splash").unwrap();
        assert!(project.settings().show_splash);
        project.set_settings(ProjectSettings { show_splash: false, ..project.settings().clone() }).unwrap();
        let saved: serde_json::Value = serde_json::from_slice(&std::fs::read(project.file_path()).unwrap()).unwrap();
        let reopened = Project::open(&directory).unwrap();
        std::fs::write(project.file_path(), br#"{"format": 1, "name": "Old", "start_scene": "Main", "settings": {"game_name": "Old"}}"#).unwrap();
        let old = Project::open(&directory).unwrap();
        let _ = std::fs::remove_dir_all(&directory);
        assert_eq!(saved["settings"]["show_splash"], serde_json::Value::Bool(false));
        assert!(!reopened.settings().show_splash);
        assert!(old.settings().show_splash);
    }

    #[test]
    fn project_round_trip_preserves_tree_and_references() {
        let directory = std::env::temp_dir().join(format!("shade-project-test-{}", Uuid::new_v4()));
        let project = Project::create(&directory, "RoundTrip").unwrap();
        let game = DataModel::wrap_unchecked(game::new_scene_game(None));
        let camera = game.current_camera().unwrap();
        camera.set_camera_type(CameraType::Scriptable);
        camera.set_cframe(CFrame::from_position(1.0, 2.0, 3.0));
        game.lighting().unwrap().set_technology(LightingTechnology::Soft);
        let folder = Folder::new();
        folder.set_name("Stuff").unwrap();
        folder.set_parent(Some(game.workspace().unwrap().instance())).unwrap();
        folder.instance().set_attribute("Health", Variant::Number(75.0)).unwrap();
        folder.instance().set_attribute("Team", Variant::String(String::from("Red"))).unwrap();
        folder.instance().add_tag("Loot").unwrap();
        folder.instance().add_tag("Red Team").unwrap();
        let brain = Instance::new("BehaviourScript").unwrap();
        brain.set_name("Brain").unwrap();
        brain.set_parent(Some(game.workspace().unwrap().instance())).unwrap();
        folder.instance().set_property("Behaviour", Variant::Instance(Some(brain.clone()))).unwrap();
        folder.instance().set_behaviour_expose(String::from(r#"{"Speed":"7"}"#));
        folder.instance().set_deny_external_editing(false);
        let script = Script::new();
        script.set_source_path("scripts\\Main.luau");
        script.set_parent(Some(game.script_service().unwrap().instance())).unwrap();
        let gui = Instance::new("ScreenGui").unwrap();
        gui.set_parent(Some(game.game_ui().unwrap().instance())).unwrap();
        let frame = Instance::new("ImageLabel").unwrap();
        frame.set_property("Size", Variant::UDim2(crate::datatypes::UDim2::from_components(0.5, 10.0, 0.0, 40.0))).unwrap();
        frame.set_property("SliceCenter", Variant::Rect(crate::datatypes::Rect::from_components(4.0, 4.0, 12.0, 12.0))).unwrap();
        frame.set_parent(Some(&gui)).unwrap();
        let gradient = Instance::new("UIGradient").unwrap();
        let colors = crate::datatypes::ColorSequence::between(crate::datatypes::Color3::new(1.0, 0.0, 0.0), crate::datatypes::Color3::new(0.0, 0.0, 1.0));
        gradient.set_property("Color", Variant::ColorSequence(colors.clone())).unwrap();
        gradient.set_property("Transparency", Variant::NumberSequence(crate::datatypes::NumberSequence::between(0.0, 0.5))).unwrap();
        gradient.set_parent(Some(&frame)).unwrap();
        let medium = Instance::new("EffectMedium2D").unwrap();
        medium.set_parent(Some(&gui)).unwrap();
        crate::shading::parameters::edit_shader_data(&medium, |parameters, textures| {
            parameters.insert(String::from("Glow"), crate::shading::parameters::ShaderParameter::from_variant(&Variant::Color3(crate::datatypes::Color3::new(1.0, 0.5, 0.0))).unwrap());
            parameters.insert(String::from("Speed"), crate::shading::parameters::ShaderParameter::from_variant(&Variant::Number(2.0)).unwrap());
            textures.insert(String::from("Flipbook"), String::from("textures/fire.png"));
        })
        .unwrap();
        let shader_data = |root: &Instance| {
            let medium = root.descendants().into_iter().find(|instance| instance.class_name() == "EffectMedium2D").unwrap();
            crate::shading::parameters::read_shader_data(&medium, |parameters, textures| {
                (parameters.iter().map(|(name, parameter)| (name.clone(), parameter.to_variant())).collect::<Vec<_>>(), textures.clone())
            })
            .unwrap()
        };
        let expected_shader_data = shader_data(game.instance());
        assert_eq!(expected_shader_data.0.len(), 2);
        let temporary = Folder::new();
        temporary.set_archivable(false).unwrap();
        temporary.set_parent(Some(folder.instance())).unwrap();
        project.write_scene("Main", &game).unwrap();
        project.create_scene("Second").unwrap();
        assert_eq!(project.scene_names(), ["Main", "Second"]);
        let reopened = Project::open(&directory).unwrap();
        let json = std::fs::read(reopened.scene_path("Main")).unwrap();
        let compiled = compile_tree_file(&json).unwrap();
        assert!(crate::binary::is_binary(&compiled));
        assert!(compiled.len() * 3 < json.len());
        let from_binary = decode_scene(&compiled, None).unwrap().cast::<DataModel>().unwrap();
        assert_eq!(from_binary.current_camera().unwrap().cframe(), camera.cframe());
        assert_eq!(from_binary.lighting().unwrap().technology(), LightingTechnology::Soft);
        assert_eq!(shader_data(from_binary.instance()), expected_shader_data);
        let binary_folder = from_binary.workspace().unwrap().find_first_child("Stuff", false).unwrap();
        assert_eq!(binary_folder.attribute("Team"), Some(Variant::String(String::from("Red"))));
        assert_eq!(binary_folder.tags(), vec![String::from("Loot"), String::from("Red Team")]);
        assert_eq!(binary_folder.behaviour().map(|behaviour| behaviour.name()), Some(String::from("Brain")));
        assert_eq!(binary_folder.behaviour_expose(), r#"{"Speed":"7"}"#);
        assert!(!binary_folder.deny_external_editing());
        let binary_gradient = from_binary.game_ui().unwrap().instance().descendants().into_iter().find(|instance| instance.class_name() == "UIGradient").unwrap();
        assert_eq!(binary_gradient.get_property("Color").unwrap(), Variant::ColorSequence(colors.clone()));
        assert_eq!(binary_gradient.get_property("Transparency").unwrap(), Variant::NumberSequence(crate::datatypes::NumberSequence::between(0.0, 0.5)));
        let binary_image = binary_gradient.parent().unwrap();
        assert_eq!(binary_image.get_property("SliceCenter").unwrap(), Variant::Rect(crate::datatypes::Rect::from_components(4.0, 4.0, 12.0, 12.0)));
        assert_eq!(reopened.start_scene(), "Main");

        let loaded = reopened.load_scene("Main", None).unwrap().cast::<DataModel>().unwrap();
        let loaded_camera = loaded.current_camera().unwrap();
        assert_eq!(loaded_camera.uuid(), camera.uuid());
        assert_eq!(loaded_camera.camera_type(), CameraType::Scriptable);
        assert!(loaded_camera.deny_external_editing());
        assert_eq!(loaded_camera.cframe(), camera.cframe());
        assert_eq!(loaded.lighting().unwrap().technology(), LightingTechnology::Soft);
        assert_eq!(shader_data(loaded.instance()), expected_shader_data);
        let loaded_folder = loaded.workspace().unwrap().find_first_child("Stuff", false).unwrap();
        assert!(loaded_folder.children().is_empty());
        assert_eq!(loaded_folder.tags(), vec![String::from("Loot"), String::from("Red Team")]);
        assert_eq!(loaded_folder.behaviour().map(|behaviour| behaviour.name()), Some(String::from("Brain")));
        assert_eq!(loaded_folder.behaviour_expose(), r#"{"Speed":"7"}"#);
        assert!(!loaded_folder.deny_external_editing());
        loaded_folder.set_deny_external_editing(false);
        loaded_folder.set_behaviour(None);
        assert!(loaded_folder.deny_external_editing() && loaded_folder.behaviour_expose().is_empty());
        assert_eq!(loaded_folder.attributes(), vec![(String::from("Health"), Variant::Number(75.0)), (String::from("Team"), Variant::String(String::from("Red")))]);
        let loaded_gradient = loaded.game_ui().unwrap().instance().descendants().into_iter().find(|instance| instance.class_name() == "UIGradient").unwrap();
        assert_eq!(loaded_gradient.get_property("Color").unwrap(), Variant::ColorSequence(colors));
        let loaded_script = loaded.script_service().unwrap().children()[0].cast::<Script>().unwrap();
        assert_eq!(loaded_script.source_path(), "scripts/Main.luau");
        assert!(loaded.module_service().is_none());
        let shared = reopened.load_shared().unwrap();
        let composed = game::compose_client_game(loaded.instance(), &shared, &game::new_custom_tree(), None).cast::<DataModel>().unwrap();
        assert!(composed.module_service().is_some());
        std::fs::remove_dir_all(directory).unwrap();
    }
}
