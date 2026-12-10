use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::path::{Path, PathBuf};

use bevy::prelude::Resource;
use crossbeam_channel::{Receiver, Sender, unbounded};
use shade_core::environment::Environment;
use shade_core::instance::{DataModel, Instance};
use shade_core::shading::CompiledShader;
use shade_core::layout::{apply_source_paths, execute_moves, plan_script_layout, template_map};
use shade_core::net::NetworkHub;
use shade_core::project::{MODEL_EXTENSION, Project, ProjectError, ProjectSettings, encode_file_storage, populate_file_storage, write_atomic};
use shade_core::scripting::ScriptRuntime;
use shade_core::tasks::spawn_blocking;
use shade_core::vfs::Vfs;

static EDIT_SERIAL: AtomicU64 = AtomicU64::new(1);

pub fn next_edit_serial() -> u64 {
    EDIT_SERIAL.fetch_add(1, Ordering::Relaxed)
}

#[derive(Clone, Debug, Default)]
pub struct AssetNode {
    pub name: String,
    pub path: PathBuf,
    pub is_dir: bool,
    pub children: Vec<AssetNode>,
}

#[derive(Clone, Debug, Default)]
pub struct AssetTree {
    pub scenes: Vec<String>,
    pub assets: AssetNode,
    pub scripts: AssetNode,
    pub classes: AssetNode,
    pub extensions: AssetNode,
    pub extension_assets: Vec<(String, AssetNode)>,
}

impl AssetNode {
    pub fn files_matching(&self, root: &Path, filter: shade_core::instance::AssetFilter) -> Vec<String> {
        let mut found = Vec::new();
        let mut stack = vec![self];
        while let Some(node) = stack.pop() {
            for child in &node.children {
                if child.is_dir {
                    stack.push(child);
                } else if let Ok(relative) = child.path.strip_prefix(root) {
                    let relative = relative.to_string_lossy().replace('\\', "/");
                    if filter.accepts(&relative) {
                        found.push(relative);
                    }
                }
            }
        }
        found.sort();
        found
    }
}

pub fn free_path(folder: &Path, name: &str) -> PathBuf {
    let candidate = folder.join(name);
    if !candidate.exists() {
        return candidate;
    }
    let (stem, extension) = match name.rsplit_once('.') {
        Some((stem, extension)) if !stem.is_empty() => (stem, format!(".{extension}")),
        _ => (name, String::new()),
    };
    (2..)
        .map(|index| folder.join(format!("{stem} ({index}){extension}")))
        .find(|candidate| !candidate.exists())
        .unwrap_or(candidate)
}

pub fn scan_directory(path: &Path) -> AssetNode {
    let mut children: Vec<AssetNode> = std::fs::read_dir(path)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| !entry.file_name().to_string_lossy().starts_with('.'))
        .map(|entry| {
            let path = entry.path();
            if path.is_dir() {
                scan_directory(&path)
            } else {
                AssetNode { name: entry.file_name().to_string_lossy().to_string(), path, is_dir: false, children: Vec::new() }
            }
        })
        .collect();
    children.sort_by(|a, b| b.is_dir.cmp(&a.is_dir).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
    AssetNode {
        name: path.file_name().map(|name| name.to_string_lossy().to_string()).unwrap_or_default(),
        path: path.to_path_buf(),
        is_dir: true,
        children,
    }
}

pub fn scan_project(project: &Project) -> AssetTree {
    AssetTree {
        scenes: project.scene_names(),
        assets: scan_directory(&project.assets_dir()),
        scripts: scan_directory(&project.scripts_dir()),
        classes: scan_directory(&project.root().join(shade_core::custom::CLASSES_DIR)),
        extensions: scan_directory(&project.extensions_dir()),
        extension_assets: shade_core::vfs::extension_asset_crates(&project.assets_dir())
            .into_iter()
            .map(|(name, directory)| (name, scan_directory(&directory)))
            .collect(),
    }
}

pub struct LoadedProject {
    pub project: Project,
    pub vfs: Vfs,
    pub scene: String,
    pub game: Instance,
    pub server: Instance,
    pub shared: Instance,
    pub custom: Instance,
    pub environment: Environment,
    pub models: HashSet<String>,
    pub assets: AssetTree,
    pub missing_extensions: Vec<String>,
}

pub fn model_names(game: &Instance) -> HashSet<String> {
    game.find_first_child_of_class("FileStorage")
        .map(|storage| storage.children().iter().map(Instance::name).collect())
        .unwrap_or_default()
}

pub fn load_project(root: &Path, create: bool) -> Result<LoadedProject, ProjectError> {
    let project = if create {
        let name = root.file_name().map(|name| name.to_string_lossy().to_string()).unwrap_or_else(|| "Untitled".into());
        Project::create(root, &name)?
    } else {
        Project::open_or_create(root)?
    };
    shade_core::extension::set_host(shade_core::extension::HostInfo::new(shade_core::extension::HostKind::Studio).with_project(&project));
    let vfs = project.vfs();
    let scene = project.start_scene().to_string();
    shade_core::custom::load_project(project.root());
    let game = project.load_scene(&scene, Some(vfs.clone()))?;
    let server = project.load_server()?;
    let shared = project.load_shared()?;
    let custom = project.load_custom()?;
    let settled = shade_core::instance::game::settle_custom_services(&custom, &[shared.clone(), server.clone(), game.clone()]);
    for line in shade_core::instance::game::describe_settled(&settled) {
        shade_core::custom::report(shade_core::custom::Diagnostic::warning(shade_core::project::CUSTOM_FILE, 1, format!("{line}; save to keep the change")));
    }
    populate_file_storage(&game, &project);
    let environment = Environment::load(project.root()).map_err(ProjectError::Invalid)?;
    let assets = scan_project(&project);
    shade_core::typedefs::write_to(project.root()).map_err(ProjectError::Io)?;
    let models = model_names(&game);
    let missing_extensions = crate::compile::missing_extensions(&project);
    Ok(LoadedProject { project, vfs, scene, game, server, shared, custom, environment, models, assets, missing_extensions })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FolderPurpose {
    NewProject,
    OpenProject,
}

pub enum StudioEvent {
    FolderPicked { purpose: FolderPurpose, path: Option<PathBuf> },
    ProjectLoaded(Result<Box<LoadedProject>, String>),
    SceneLoaded { scene: String, result: Result<Instance, String> },
    Saved(Result<String, String>),
    AssetsScanned(AssetTree),
    FilesAdded { message: String, opened: Option<PathBuf> },
    Compiled(Result<usize, String>),
    ExtensionBuild(crate::extension_reload::BuildEvent),
    ExtensionsWatched(String),
    Restarted(Result<(), String>),
    Status(String),
    ShaderOpened { path: PathBuf, result: Result<shade_core::shading::ShaderGraph, String> },
    SoundGraphOpened { path: PathBuf, result: Result<shade_core::sound::graph::SoundGraph, String> },
    TerrainGraphOpened { path: PathBuf, result: Result<shade_core::voxel::terrain::TerrainGraph, String> },
    AssetsChanged(String),
    ScriptFolders(Vec<crate::script_sync::FolderScan>),
    ClassesScanned(crate::class_sync::ClassScan),
    ClassIcons(crate::class_sync::ClassIcons),
    FilesSynced(crate::file_sync::SyncScan),
    ModelLoaded { relative: String, mesh: Option<String>, result: Result<std::sync::Arc<shade_core::mesh::ModelData>, String> },
    AnimationOpened { name: String, result: Result<shade_core::animation::AnimationData, String> },
    AnimationSaved { relative: String, result: Result<(), String> },
    RobloxImported(Result<crate::roblox::Imported, String>),
    ExposeLoaded { source_path: String, result: Result<Option<Vec<shade_core::scripting::expose_source::ExposeField>>, String>, modified: Option<std::time::SystemTime> },
    ExposeChecked { source_path: String, modified: Option<std::time::SystemTime> },
    ExposeWritten { path: PathBuf, before: String, after: String, source_path: String, key: String, literal: String },
    RobloxExported(Result<(String, Vec<crate::roblox::Note>), String>),
}

pub struct ExposePanel {
    pub target: Instance,
    pub script: Instance,
    pub source_path: String,
    pub result: Result<Option<Vec<shade_core::scripting::expose_source::ExposeField>>, String>,
    pub checked: std::time::Instant,
    pub loading: bool,
    pub checking: bool,
    pub modified: Option<std::time::SystemTime>,
}

pub struct RobloxReport {
    pub title: String,
    pub summary: String,
    pub notes: Vec<crate::roblox::Note>,
}

pub fn pick_folder(sender: Sender<StudioEvent>, purpose: FolderPurpose, start: Option<PathBuf>) {
    std::thread::spawn(move || {
        let mut dialog = rfd::FileDialog::new().set_title(match purpose {
            FolderPurpose::NewProject => "Choose a folder for the new project",
            FolderPurpose::OpenProject => "Open a Shade project folder",
        });
        if let Some(start) = start {
            dialog = dialog.set_directory(start);
        }
        let _ = sender.send(StudioEvent::FolderPicked { purpose, path: dialog.pick_folder() });
    });
}

pub fn load_project_in_background(sender: Sender<StudioEvent>, path: PathBuf, create: bool) {
    spawn_blocking(move || {
        let result = load_project(&path, create).map(Box::new).map_err(|error| error.to_string());
        let _ = sender.send(StudioEvent::ProjectLoaded(result));
    });
}

pub enum Navigation {
    OpenScene(String),
    LoadProject { path: PathBuf, create: bool },
    Home,
    Exit,
    Restart(PathBuf),
}

pub enum StudioModal {
    UnsavedChanges(Navigation),
    NewScene { name: String, error: Option<String> },
    NewExtension { name: String, error: Option<String> },
    NewClass { name: String, error: Option<String> },
    NewEnum { name: String, error: Option<String> },
    NewTrait { name: String, error: Option<String> },
    NewGlobal { name: String, error: Option<String> },
    About,
    Error(String),
    DeleteAsset(PathBuf),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsTab {
    Studio,
    Appearance,
    Project,
    Compile,
    Environment,
    Plugins,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RibbonTab {
    Home,
    Modelling,
    Plugins,
    Plugin(u64),
}

pub struct EnvironmentDraft {
    pub name: String,
    pub value: String,
    pub scope: shade_core::environment::EnvironmentScope,
    pub error: Option<String>,
}

pub struct SettingsWindow {
    pub open: bool,
    pub tab: SettingsTab,
    pub draft: ProjectSettings,
    pub project_name: String,
    pub environment: EnvironmentDraft,
    pub support: bool,
    pub pack_secret: String,
    pub saved_pack_secret: String,
    pub show_pack_secret: bool,
}

pub struct PlaySession {
    pub game: Instance,
    pub server: Option<ScriptRuntime>,
    pub server_hub: Option<NetworkHub>,
    pub client_hub: Option<NetworkHub>,
    pub started: std::time::Instant,
}

pub struct OutputFilter {
    pub info: bool,
    pub warnings: bool,
    pub errors: bool,
    pub hidden_sources: std::collections::BTreeSet<String>,
    pub search: String,
}

impl Default for OutputFilter {
    fn default() -> Self {
        Self { info: true, warnings: true, errors: true, hidden_sources: Default::default(), search: String::new() }
    }
}

#[derive(Resource)]
pub struct StudioState {
    pub project: Project,
    pub vfs: Vfs,
    pub scene: String,
    pub edit_game: Instance,
    pub server_tree: Instance,
    pub shared_tree: Instance,
    pub custom_tree: Instance,
    pub environment: Environment,
    pub models: HashSet<String>,
    pub selection: Option<Instance>,
    selected: Vec<Instance>,
    selected_set: HashSet<Instance>,
    selection_memo: std::sync::Mutex<Option<SelectionMemo>>,
    pub modelling: crate::modelling::ModellingState,
    pub shader_editors: Vec<crate::shader_editor::ShaderEditor>,
    pub sound_graph_editors: Vec<crate::sound_graph_editor::SoundGraphEditor>,
    pub terrain_graph_editors: Vec<crate::terrain_graph_editor::TerrainGraphEditor>,
    pub animation_editor: crate::animation_editor::AnimationEditor,
    pub picking: Option<(Instance, &'static str)>,
    pub last_edit_serial: u64,
    pub ipc: Option<crate::ipc::IpcServer>,
    pub script_files: crate::script_files::ScriptFiles,
    pub script_trees: HashMap<usize, crate::script_files::ScriptTree>,
    pub sourcemap: std::sync::Arc<std::sync::Mutex<Option<String>>>,
    pub sourcemap_busy: std::sync::Arc<std::sync::atomic::AtomicBool>,
    pub geometry: crate::geometry::ModelGeometry,
    pub reload: crate::extension_reload::ExtensionReload,
    pub missing_extensions: Vec<String>,
    pub model_hashes: HashMap<String, u64>,
    pub assets_scanning: std::sync::Arc<std::sync::atomic::AtomicBool>,
    pub sourcemap_timer: f32,
    pub redo_in_animator: bool,
    pub asset_picking: Option<(Instance, PickTarget, shade_core::instance::AssetFilter)>,
    pub shader_panel: Option<ShaderPanel>,
    pub renaming: Option<(Instance, String)>,
    pub dirty: bool,
    pub history: crate::history::History,
    pub play: Option<PlaySession>,
    pub assets: AssetTree,
    pub modal: Option<StudioModal>,
    pub settings: SettingsWindow,
    pub ribbon: RibbonTab,
    pub compiling: bool,
    pub compile_job: Option<std::sync::Arc<crate::compile::CompileJob>>,
    pub compile_window: bool,
    pub status: String,
    pub output_log: crate::ui::output::LogCache,
    pub output_filter: OutputFilter,
    pub looking: bool,
    pub game_focus: bool,
    pub reveal: Option<Instance>,
    pub output_at_bottom: bool,
    pub output_open: std::collections::HashSet<(u64, Vec<u32>)>,
    pub command_bar: crate::command_bar::CommandBar,
    pub plugins: crate::plugins::PluginHost,
    pub gui_editor: crate::gui_editor::GuiEditor,
    pub screenshot_request: Option<(PathBuf, bool)>,
    pub relayout_due: Option<std::time::Instant>,
    pub collision_groups_open: bool,
    pub packages: crate::packages::Packages,
    pub roblox_report: Option<RobloxReport>,
    pub expose_panel: Option<ExposePanel>,
    pub expose_pick_key: Option<String>,
    pub expose_drafts: HashMap<String, shade_core::scripting::expose_source::ExposeValue>,
    pub script_sync: crate::script_sync::ScriptSync,
    pub class_sync: crate::class_sync::ClassSync,
    pub file_sync: crate::file_sync::FileSync,
    pub autoplay: bool,
    pub scan_cooldown: f32,
    pub events_tx: Sender<StudioEvent>,
    pub events_rx: Receiver<StudioEvent>,
}

pub struct SelectionMemo {
    structure: u64,
    selection: Option<Instance>,
    items: Vec<Instance>,
}

impl StudioState {
    fn set_selected(&mut self, items: Vec<Instance>) {
        self.selected_set = items.iter().cloned().collect();
        self.selected = items;
        if let Ok(memo) = self.selection_memo.get_mut() {
            *memo = None;
        }
    }

    pub fn select(&mut self, instance: Option<Instance>) {
        self.set_selected(instance.iter().cloned().collect());
        self.selection = instance;
    }

    pub fn toggle_selected(&mut self, instance: Instance) {
        let mut items = self.selected_instances();
        if let Some(index) = items.iter().position(|item| item == &instance) {
            items.remove(index);
            self.selection = items.last().cloned();
        } else {
            items.push(instance.clone());
            self.selection = Some(instance);
        }
        self.set_selected(items);
    }

    pub fn select_many(&mut self, instances: Vec<Instance>, additive: bool) {
        let mut items = if additive { self.selected_instances() } else { Vec::new() };
        let mut seen: HashSet<Instance> = items.iter().cloned().collect();
        for instance in instances {
            if seen.insert(instance.clone()) {
                items.push(instance);
            }
        }
        self.selection = items.last().cloned();
        self.set_selected(items);
    }

    pub fn selected_instances(&self) -> Vec<Instance> {
        let structure = shade_core::instance::structure_revision();
        if let Ok(memo) = self.selection_memo.lock()
            && let Some(memo) = memo.as_ref()
            && memo.structure == structure
            && memo.selection == self.selection
        {
            return memo.items.clone();
        }
        let live = |instance: &&Instance| !instance.is_destroyed() && (instance.parent().is_some() || instance.is_data_model());
        let mut items: Vec<Instance> = self.selected.iter().filter(live).cloned().collect();
        if let Some(primary) = self.selection.as_ref().filter(live)
            && !self.selected_set.contains(primary)
        {
            items.push(primary.clone());
        }
        if let Ok(mut memo) = self.selection_memo.lock() {
            *memo = Some(SelectionMemo { structure, selection: self.selection.clone(), items: items.clone() });
        }
        items
    }

    pub fn is_selected(&self, instance: &Instance) -> bool {
        self.selection.as_ref() == Some(instance) || self.selected_set.contains(instance)
    }

    pub fn new(loaded: LoadedProject) -> Self {
        let (events_tx, events_rx) = unbounded();
        let settings = SettingsWindow {
            open: false,
            tab: SettingsTab::Project,
            draft: loaded.project.settings().clone(),
            project_name: loaded.project.name().to_string(),
            environment: EnvironmentDraft {
                name: String::new(),
                value: String::new(),
                scope: shade_core::environment::EnvironmentScope::Server,
                error: None,
            },
            support: false,
            pack_secret: crate::compile::read_pack_secret(loaded.project.root()),
            saved_pack_secret: crate::compile::read_pack_secret(loaded.project.root()),
            show_pack_secret: false,
        };
        Self {
            project: loaded.project,
            vfs: loaded.vfs,
            scene: loaded.scene,
            edit_game: loaded.game,
            server_tree: loaded.server,
            shared_tree: loaded.shared,
            custom_tree: loaded.custom,
            environment: loaded.environment,
            models: loaded.models,
            selection: None,
            selected: Vec::new(),
            selected_set: HashSet::new(),
            selection_memo: Default::default(),
            modelling: crate::modelling::ModellingState::default(),
            shader_editors: Vec::new(),
            sound_graph_editors: Vec::new(),
            terrain_graph_editors: Vec::new(),
            animation_editor: crate::animation_editor::AnimationEditor::default(),
            picking: None,
            last_edit_serial: 0,
            ipc: None,
            script_files: crate::script_files::ScriptFiles::new(),
            script_trees: HashMap::new(),
            sourcemap: Default::default(),
            sourcemap_busy: Default::default(),
            geometry: Default::default(),
            reload: crate::extension_reload::ExtensionReload::default(),
            missing_extensions: loaded.missing_extensions.clone(),
            model_hashes: HashMap::new(),
            assets_scanning: Default::default(),
            sourcemap_timer: 0.0,
            redo_in_animator: false,
            asset_picking: None,
            shader_panel: None,
            renaming: None,
            dirty: false,
            history: crate::history::History::default(),
            play: None,
            assets: loaded.assets,
            modal: None,
            settings,
            ribbon: RibbonTab::Home,
            compiling: false,
            compile_job: None,
            compile_window: false,
            status: String::from("Ready"),
            output_log: Default::default(),
            output_filter: OutputFilter::default(),
            looking: false,
            game_focus: false,
            reveal: None,
            output_at_bottom: true,
            output_open: std::collections::HashSet::new(),
            command_bar: crate::command_bar::CommandBar::default(),
            plugins: crate::plugins::PluginHost::default(),
            gui_editor: crate::gui_editor::GuiEditor::default(),
            screenshot_request: None,
            relayout_due: None,
            collision_groups_open: false,
            packages: crate::packages::Packages::default(),
            roblox_report: None,
            expose_panel: None,
            expose_pick_key: None,
            expose_drafts: HashMap::new(),
            script_sync: crate::script_sync::ScriptSync::default(),
            class_sync: crate::class_sync::ClassSync::default(),
            file_sync: crate::file_sync::FileSync::default(),
            autoplay: false,
            scan_cooldown: 0.0,
            events_tx,
            events_rx,
        }
    }

    pub fn apply_project(&mut self, loaded: LoadedProject) {
        let events_tx = self.events_tx.clone();
        let events_rx = self.events_rx.clone();
        let output_filter = std::mem::take(&mut self.output_filter);
        *self = Self::new(loaded);
        self.events_tx = events_tx;
        self.events_rx = events_rx;
        self.output_filter = output_filter;
    }

    pub fn is_playing(&self) -> bool {
        self.play.is_some()
    }

    pub fn displayed_game(&self) -> Instance {
        self.play.as_ref().map(|play| play.game.clone()).unwrap_or_else(|| self.edit_game.clone())
    }

    pub fn displayed_server(&self) -> Option<Instance> {
        match &self.play {
            Some(play) => play.server.as_ref().map(|server| server.game().clone()),
            None => Some(self.server_tree.clone()),
        }
    }

    pub fn displayed_shared(&self) -> Instance {
        self.play.as_ref().map(|play| play.game.clone()).unwrap_or_else(|| self.shared_tree.clone())
    }

    pub fn displayed_custom(&self) -> Instance {
        self.play.as_ref().map(|play| play.game.clone()).unwrap_or_else(|| self.custom_tree.clone())
    }

    pub fn custom_panel(&self) -> Vec<Instance> {
        let Some(play) = &self.play else {
            return self.custom_tree.children();
        };
        let mut services: Vec<Instance> = play.game.children().into_iter().filter(shade_core::instance::game::is_custom_panel_service).collect();
        if let Some(server) = &play.server {
            services.extend(
                server
                    .game()
                    .children()
                    .into_iter()
                    .filter(|service| service.class().meta.scope == shade_core::instance::ServiceScope::Custom(shade_core::instance::CustomReach::Server)),
            );
        }
        services
    }

    pub fn trees(&self) -> [Instance; 4] {
        [self.edit_game.clone(), self.shared_tree.clone(), self.server_tree.clone(), self.custom_tree.clone()]
    }

    pub fn data_model(&self) -> Option<DataModel> {
        self.displayed_game().cast()
    }

    pub fn script_tree(&self, instance: &Instance) -> crate::script_files::ScriptTree {
        use crate::script_files::ScriptTree;
        let within = |tree: &Instance| instance == tree || instance.is_descendant_of(tree);
        if within(&self.shared_tree) {
            ScriptTree::Shared
        } else if within(&self.server_tree) {
            ScriptTree::Server
        } else if within(&self.custom_tree) {
            ScriptTree::Custom
        } else if within(&self.edit_game) {
            ScriptTree::Scene
        } else {
            self.script_trees.get(&instance.ptr_id()).copied().unwrap_or(ScriptTree::Scene)
        }
    }

    pub fn remember_script_tree(&mut self, instance: &Instance) {
        let tree = self.script_tree(instance);
        self.script_trees.insert(instance.ptr_id(), tree);
    }

    pub fn detach_script_files(&mut self, instance: &Instance) {
        if self.is_playing() {
            return;
        }
        let tree = self.script_tree(instance);
        let trees = self.trees();
        self.script_files.detach(self.project.root(), instance, &trees, tree);
    }

    pub fn attach_script_files(&mut self, instance: &Instance) {
        if !self.is_playing() {
            self.remember_script_tree(instance);
            let tree = self.script_tree(instance);
            self.script_files.attach(self.project.root(), instance, tree);
        }
    }

    pub fn record(&mut self, edit: crate::history::Edit) {
        if !self.is_playing() {
            self.history.record(edit);
            self.last_edit_serial = next_edit_serial();
            self.redo_in_animator = false;
        }
    }

    pub fn mark_dirty(&mut self) {
        if !self.is_playing() {
            self.dirty = true;
        }
    }

    pub fn emitter(&self) -> Sender<StudioEvent> {
        self.events_tx.clone()
    }

    pub fn refresh_assets(&self) {
        use std::sync::atomic::Ordering;
        if self.assets_scanning.swap(true, Ordering::AcqRel) {
            return;
        }
        let project = self.project.clone();
        let sender = self.emitter();
        let scanning = self.assets_scanning.clone();
        spawn_blocking(move || {
            let _ = sender.send(StudioEvent::AssetsScanned(scan_project(&project)));
            scanning.store(false, Ordering::Release);
        });
    }

    pub fn pick_folder(&self, purpose: FolderPurpose) {
        pick_folder(self.emitter(), purpose, self.project.root().parent().map(Path::to_path_buf));
    }

    pub fn load_project_in_background(&self, path: PathBuf, create: bool) {
        load_project_in_background(self.emitter(), path, create);
    }

    pub fn load_scene_in_background(&self, scene: String) {
        let sender = self.emitter();
        let project = self.project.clone();
        let vfs = self.vfs.clone();
        spawn_blocking(move || {
            let result = project
                .load_scene(&scene, Some(vfs))
                .inspect(|game| populate_file_storage(game, &project))
                .map_err(|error| error.to_string());
            let _ = sender.send(StudioEvent::SceneLoaded { scene, result });
        });
    }

    pub fn write_file_storage_now(&mut self) -> Result<(), String> {
        let models = encode_file_storage(&self.edit_game).map_err(|error| error.to_string())?;
        let assets = self.project.assets_dir();
        std::fs::create_dir_all(&assets).map_err(|error| error.to_string())?;
        let current: HashSet<String> = models.iter().map(|(file, _)| file.trim_end_matches(&format!(".{MODEL_EXTENSION}")).to_string()).collect();
        for (file, bytes) in &models {
            let hash = {
                use std::hash::{Hash, Hasher};
                let mut hasher = std::collections::hash_map::DefaultHasher::new();
                bytes.hash(&mut hasher);
                hasher.finish()
            };
            if self.model_hashes.get(file) == Some(&hash) && assets.join(file).exists() {
                continue;
            }
            self.file_sync.own.expect(&assets.join(file), bytes);
            write_atomic(&assets.join(file), bytes).map_err(|error| error.to_string())?;
            self.model_hashes.insert(file.clone(), hash);
        }
        for removed in self.models.difference(&current) {
            let _ = std::fs::remove_file(assets.join(format!("{removed}.{MODEL_EXTENSION}")));
            self.model_hashes.remove(&format!("{removed}.{MODEL_EXTENSION}"));
        }
        self.models = current;
        self.vfs.rescan_in_background();
        Ok(())
    }

    pub fn schedule_relayout(&mut self, delay: std::time::Duration) {
        let due = std::time::Instant::now() + delay;
        self.relayout_due = Some(self.relayout_due.map_or(due, |current| current.max(due)));
    }

    pub fn run_due_relayout_now(&mut self) {
        if self.relayout_due.take().is_some() {
            self.relayout_scripts();
        }
    }

    pub fn run_due_relayout(&mut self) {
        if self.relayout_due.is_some_and(|due| std::time::Instant::now() >= due) {
            self.relayout_due = None;
            self.relayout_scripts();
        }
    }

    pub fn relayout_scripts(&mut self) {
        if self.is_playing() {
            return;
        }
        let moves: Vec<_> = plan_script_layout(&[
            (self.edit_game.clone(), self.scene.as_str()),
            (self.shared_tree.clone(), self.scene.as_str()),
            (self.server_tree.clone(), self.scene.as_str()),
            (self.custom_tree.clone(), self.scene.as_str()),
        ])
        .into_iter()
        .filter(|planned| planned.from.is_some() && !planned.copy)
        .collect();
        if moves.is_empty() {
            return;
        }
        apply_source_paths(&moves);
        let sender = self.emitter();
        let moves = moves.into_iter().map(|planned| {
            let tree = self.script_tree(&planned.instance);
            (planned, tree)
        }).collect();
        self.script_files.relayout(self.project.clone(), moves, sender);
    }

    pub fn save_in_background(&mut self) {
        let started = std::time::Instant::now();
        let moves = plan_script_layout(&[
            (self.edit_game.clone(), self.scene.as_str()),
            (self.shared_tree.clone(), self.scene.as_str()),
            (self.server_tree.clone(), self.scene.as_str()),
            (self.custom_tree.clone(), self.scene.as_str()),
        ]);
        let templates = template_map(&moves);
        apply_source_paths(&moves);
        if let Err(error) = self.write_file_storage_now() {
            self.modal = Some(StudioModal::Error(format!("Could not save FileStorage: {error}")));
            return;
        }
        let snapshots = shade_core::project::snapshot_scene(&self.edit_game).and_then(|scene| {
            let server = shade_core::project::snapshot_scene(&self.server_tree)?;
            let shared = shade_core::project::snapshot_scene(&self.shared_tree)?;
            let custom = shade_core::project::snapshot_scene(&self.custom_tree)?;
            Ok((scene, server, shared, custom))
        });
        let (scene_snapshot, server_snapshot, shared_snapshot, custom_snapshot) = match snapshots {
            Ok(snapshots) => snapshots,
            Err(error) => {
                self.modal = Some(StudioModal::Error(format!("Could not save: {error}")));
                return;
            }
        };
        let project = self.project.clone();
        let label = self.scene.clone();
        let sender = self.emitter();
        let own = self.file_sync.own.clone();
        self.dirty = false;
        self.script_files.commit();
        spawn_blocking(move || {
            let problems = execute_moves(&project, &moves, &templates);
            let encode = |snapshot| shade_core::project::encode_snapshot(snapshot).map_err(|error| std::io::Error::other(error.to_string()));
            let write = |path: PathBuf, bytes: Vec<u8>| {
                own.expect(&path, &bytes);
                write_atomic(&path, &bytes)
            };
            let result = encode(scene_snapshot)
                .and_then(|bytes| write(project.scene_path(&label), bytes))
                .and_then(|_| encode(server_snapshot))
                .and_then(|bytes| write(project.server_path(), bytes))
                .and_then(|_| encode(shared_snapshot))
                .and_then(|bytes| write(project.shared_path(), bytes))
                .and_then(|_| match custom_snapshot.children.is_empty() && !project.custom_path().exists() {
                    true => Ok(()),
                    false => encode(custom_snapshot).and_then(|bytes| write(project.custom_path(), bytes)),
                })
                .map_err(|error| format!("Save failed: {error}"))
                .and_then(|_| {
                    if problems.is_empty() {
                        Ok(format!("Saved scene {label} in {} ms", started.elapsed().as_millis()))
                    } else {
                        Err(format!("Saved, but some script files could not be moved:\n{}", problems.join("\n")))
                    }
                });
            let _ = sender.send(StudioEvent::Saved(result));
        });
        self.refresh_assets();
    }

    pub fn save_environment(&self) {
        let environment = self.environment.clone();
        let root = self.project.root().to_path_buf();
        let sender = self.emitter();
        spawn_blocking(move || {
            let message = match environment.save(&root) {
                Ok(()) => String::from("Environment saved"),
                Err(error) => format!("Could not save environment: {error}"),
            };
            let _ = sender.send(StudioEvent::Status(message));
        });
    }

    pub fn open_in_editor(&self, command: &str, path: PathBuf, line: u32) {
        let file = path.display().to_string();
        let line = line.to_string();
        let mut words: Vec<String> = command.split_whitespace().map(|word| word.replace("{file}", &file).replace("{line}", &line)).collect();
        if words.is_empty() {
            return self.open_path(path);
        }
        if !command.contains("{file}") {
            words.push(file);
        }
        let program = words.remove(0);
        let sender = self.emitter();
        std::thread::spawn(move || match std::process::Command::new(&program).args(&words).spawn() {
            Ok(mut child) => {
                let _ = child.wait();
            }
            Err(error) => {
                let _ = sender.send(StudioEvent::Status(format!("Could not run {program}: {error}")));
            }
        });
    }

    pub fn open_settings(&mut self) {
        self.settings.draft = self.project.settings().clone();
        self.settings.project_name = self.project.name().to_string();
        self.settings.saved_pack_secret = crate::compile::read_pack_secret(self.project.root());
        self.settings.pack_secret = self.settings.saved_pack_secret.clone();
        self.settings.show_pack_secret = false;
        self.settings.open = true;
    }

    pub fn open_url(&self, url: &'static str) {
        let sender = self.emitter();
        std::thread::spawn(move || {
            if let Err(error) = open::that(url) {
                let _ = sender.send(StudioEvent::Status(format!("Could not open {url}: {error}")));
            }
        });
    }

    pub fn open_path(&self, path: PathBuf) {
        let sender = self.emitter();
        std::thread::spawn(move || {
            if let Err(error) = open::that(&path) {
                let _ = sender.send(StudioEvent::Status(format!("Could not open {}: {error}", path.display())));
            }
        });
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum PickTarget {
    Property(&'static str),
    ShaderTexture(String),
    ProjectIcon,
}

impl std::fmt::Display for PickTarget {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PickTarget::Property(name) => formatter.write_str(name),
            PickTarget::ShaderTexture(name) => write!(formatter, "shader texture {name}"),
            PickTarget::ProjectIcon => formatter.write_str("the game icon"),
        }
    }
}

pub struct ShaderPanel {
    pub instance: Instance,
    pub path: String,
    pub compiled: Option<std::sync::Arc<CompiledShader>>,
    pub error: Option<String>,
}
