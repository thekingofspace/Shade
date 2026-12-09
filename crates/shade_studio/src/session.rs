use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

use bevy_egui::egui;
use serde::{Deserialize, Serialize};
use shade_core::environment::Environment;
use shade_core::instance::Instance;
use shade_core::output::{OutputEntry, OutputLevel, OutputLocation};
use shade_core::project::{Project, SerializedInstance, decode_custom, decode_scene, decode_server, decode_shared, encode_snapshot, serialize_instance, snapshot_scene, write_atomic};
use uuid::Uuid;

use crate::settings::{PanelLayout, WindowState};
use crate::state::{LoadedProject, RibbonTab, SettingsTab, StudioState};
use crate::ui::StudioContext;

pub const RELOAD_DIR: &str = "reload";
const SESSION_FILE: &str = "session.json";
const TREE_FILES: [&str; 4] = ["scene.json", "shared.json", "server.json", "custom.json"];
const OUTPUT_LINES: usize = 2000;
const FORMAT: u32 = 1;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct OutputLine {
    pub level: String,
    pub message: String,
    pub plain: Option<String>,
    pub rich: bool,
    pub source: Option<String>,
    pub chunk: Option<String>,
    pub line: u32,
    pub path: Option<String>,
    pub time: u64,
}

impl OutputLine {
    pub fn from_entry(entry: &OutputEntry) -> Self {
        Self {
            level: String::from(match entry.level {
                OutputLevel::Info => "info",
                OutputLevel::Warning => "warning",
                OutputLevel::Error => "error",
            }),
            message: entry.message.clone(),
            plain: entry.plain.as_deref().map(str::to_string),
            rich: entry.rich,
            source: entry.source.as_deref().map(str::to_string),
            chunk: entry.location.as_ref().map(|location| location.chunk.to_string()),
            line: entry.location.as_ref().map_or(0, |location| location.line),
            path: entry.location.as_ref().and_then(|location| location.path.as_deref().map(str::to_string)),
            time: entry.time.duration_since(UNIX_EPOCH).map(|time| time.as_millis() as u64).unwrap_or_default(),
        }
    }

    pub fn into_entry(self) -> OutputEntry {
        OutputEntry {
            id: 0,
            level: match self.level.as_str() {
                "error" => OutputLevel::Error,
                "warning" => OutputLevel::Warning,
                _ => OutputLevel::Info,
            },
            message: self.message,
            rich: self.rich,
            plain: self.plain.map(String::into_boxed_str),
            parts: None,
            source: self.source.map(Into::into),
            location: self.chunk.map(|chunk| OutputLocation::new(&chunk, self.line, self.path.as_deref())),
            time: UNIX_EPOCH + Duration::from_millis(self.time),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Filter {
    pub info: bool,
    pub warnings: bool,
    pub errors: bool,
    pub hidden_sources: Vec<String>,
    pub search: String,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Session {
    pub format: u32,
    pub project: PathBuf,
    pub scene: String,
    pub dirty: bool,
    pub models: Vec<String>,
    pub selected: Vec<Uuid>,
    pub primary: Option<Uuid>,
    pub expanded: Vec<(Uuid, bool)>,
    pub ribbon: String,
    pub layout: Option<PanelLayout>,
    pub window: Option<WindowState>,
    pub settings_open: bool,
    pub settings_tab: String,
    pub collision_groups_open: bool,
    #[serde(default)]
    pub packages_open: bool,
    pub shader_editors: Vec<PathBuf>,
    pub sound_graph_editors: Vec<PathBuf>,
    #[serde(default)]
    pub terrain_graph_editors: Vec<PathBuf>,
    pub output: Vec<OutputLine>,
    pub output_filter: Option<Filter>,
    pub status: String,
    pub camera_speed: Option<f32>,
    pub undo_steps: usize,
    pub extensions: Vec<String>,
    pub script_journal: crate::script_files::JournalSnapshot,
}

pub struct Captured {
    pub session: Session,
    pub trees: [SerializedInstance; 4],
}

pub struct Resumed {
    pub directory: PathBuf,
    pub session: Session,
    pub trees: [Vec<u8>; 3],
    pub custom: Option<Vec<u8>>,
}

fn ribbon_name(tab: RibbonTab) -> String {
    match tab {
        RibbonTab::Home => String::from("Home"),
        RibbonTab::Modelling => String::from("Modelling"),
        RibbonTab::Plugins => String::from("Plugins"),
        RibbonTab::Plugin(id) => format!("Plugin:{id}"),
    }
}

fn ribbon_tab(name: &str) -> RibbonTab {
    match name {
        "Modelling" => RibbonTab::Modelling,
        "Plugins" => RibbonTab::Plugins,
        other => other.strip_prefix("Plugin:").and_then(|id| id.parse().ok()).map(RibbonTab::Plugin).unwrap_or(RibbonTab::Home),
    }
}

fn settings_tab(name: &str) -> SettingsTab {
    match name {
        "Studio" => SettingsTab::Studio,
        "Appearance" => SettingsTab::Appearance,
        "Compile" => SettingsTab::Compile,
        "Environment" => SettingsTab::Environment,
        "Plugins" => SettingsTab::Plugins,
        _ => SettingsTab::Project,
    }
}

pub fn capture_trees(scene: &Instance, shared: &Instance, server: &Instance, custom: &Instance) -> Result<[SerializedInstance; 4], String> {
    let scene = serialize_instance(scene).ok_or("the scene is not archivable")?;
    let shared = snapshot_scene(shared).map_err(|error| format!("shared tree: {error}"))?;
    let server = snapshot_scene(server).map_err(|error| format!("server tree: {error}"))?;
    let custom = snapshot_scene(custom).map_err(|error| format!("custom tree: {error}"))?;
    Ok([scene, shared, server, custom])
}

pub fn capture(ctx: &egui::Context, context: &StudioContext, fingerprint: &crate::extension_reload::Fingerprint) -> Result<Captured, String> {
    let state = &context.state;
    let trees = capture_trees(&state.edit_game, &state.shared_tree, &state.server_tree, &state.custom_tree)?;
    let mut expanded = Vec::new();
    for tree in &state.trees() {
        for instance in std::iter::once(tree.clone()).chain(tree.descendants()) {
            if let Some(collapsing) = egui::collapsing_header::CollapsingState::load(ctx, crate::ui::explorer_collapse_id(instance.uuid())) {
                expanded.push((instance.uuid(), collapsing.is_open()));
            }
        }
    }
    let entries = context.output.snapshot();
    let skip = entries.len().saturating_sub(OUTPUT_LINES);
    let filter = &state.output_filter;
    let mut models: Vec<String> = state.models.iter().cloned().collect();
    models.sort();
    let session = Session {
        format: FORMAT,
        project: state.project.root().to_path_buf(),
        scene: state.scene.clone(),
        dirty: state.dirty,
        models,
        selected: state.selected_instances().iter().map(Instance::uuid).collect(),
        primary: state.selection.as_ref().map(Instance::uuid),
        expanded,
        ribbon: ribbon_name(state.ribbon),
        layout: Some(context.settings.layout.clone()),
        window: Some(context.settings.window.clone()),
        settings_open: state.settings.open,
        settings_tab: format!("{:?}", state.settings.tab),
        collision_groups_open: state.collision_groups_open,
        packages_open: state.packages.open,
        shader_editors: state.shader_editors.iter().filter(|editor| editor.open).map(|editor| editor.path.clone()).collect(),
        sound_graph_editors: state.sound_graph_editors.iter().filter(|editor| editor.open).map(|editor| editor.path.clone()).collect(),
        terrain_graph_editors: state.terrain_graph_editors.iter().filter(|editor| editor.open).map(|editor| editor.path.clone()).collect(),
        output: entries[skip..].iter().map(OutputLine::from_entry).collect(),
        output_filter: Some(Filter {
            info: filter.info,
            warnings: filter.warnings,
            errors: filter.errors,
            hidden_sources: filter.hidden_sources.iter().cloned().collect(),
            search: filter.search.clone(),
        }),
        status: state.status.clone(),
        camera_speed: Some(context.camera_input.move_speed),
        undo_steps: state.history.steps(),
        extensions: fingerprint.crates.clone(),
        script_journal: Default::default(),
    };
    Ok(Captured { session, trees })
}

pub fn write(directory: &Path, captured: Captured, journal: crate::script_files::JournalSnapshot) -> Result<(), String> {
    std::fs::create_dir_all(directory).map_err(|error| format!("{}: {error}", directory.display()))?;
    let Captured { mut session, trees } = captured;
    for (file, tree) in TREE_FILES.iter().zip(trees) {
        let bytes = encode_snapshot(tree).map_err(|error| format!("{file}: {error}"))?;
        write_atomic(&directory.join(file), &bytes).map_err(|error| format!("{file}: {error}"))?;
    }
    session.script_journal = journal;
    let bytes = serde_json::to_vec_pretty(&session).map_err(|error| error.to_string())?;
    write_atomic(&directory.join(SESSION_FILE), &bytes).map_err(|error| format!("{SESSION_FILE}: {error}"))
}

pub fn read(directory: &Path) -> Result<Resumed, String> {
    let bytes = std::fs::read(directory.join(SESSION_FILE)).map_err(|error| format!("{}: {error}", directory.join(SESSION_FILE).display()))?;
    let session: Session = serde_json::from_slice(&bytes).map_err(|error| format!("{SESSION_FILE}: {error}"))?;
    if session.format > FORMAT {
        return Err(format!("the session snapshot has format {}, newer than this Studio's {FORMAT}", session.format));
    }
    let tree = |file: &str| std::fs::read(directory.join(file)).map_err(|error| format!("{file}: {error}"));
    let trees = [tree(TREE_FILES[0])?, tree(TREE_FILES[1])?, tree(TREE_FILES[2])?];
    let custom = directory.join(TREE_FILES[3]).is_file().then(|| tree(TREE_FILES[3])).transpose()?;
    Ok(Resumed { directory: directory.to_path_buf(), session, trees, custom })
}

pub fn load_project(resumed: &Resumed) -> Result<LoadedProject, String> {
    let session = &resumed.session;
    let project = Project::open(&session.project).map_err(|error| error.to_string())?;
    shade_core::extension::set_host(shade_core::extension::HostInfo::new(shade_core::extension::HostKind::Studio).with_project(&project));
    let vfs = project.vfs();
    shade_core::custom::load_project(project.root());
    let game = decode_scene(&resumed.trees[0], Some(vfs.clone())).map_err(|error| format!("scene: {error}"))?;
    let shared = decode_shared(&resumed.trees[1]).map_err(|error| format!("shared tree: {error}"))?;
    let server = decode_server(&resumed.trees[2]).map_err(|error| format!("server tree: {error}"))?;
    let custom = match &resumed.custom {
        Some(bytes) => decode_custom(bytes),
        None => project.load_custom(),
    }
    .map_err(|error| format!("custom tree: {error}"))?;
    let environment = Environment::load(project.root())?;
    let assets = crate::state::scan_project(&project);
    shade_core::typedefs::write_to(project.root()).map_err(|error| error.to_string())?;
    let missing_extensions = crate::compile::missing_extensions(&project);
    Ok(LoadedProject {
        project,
        vfs,
        scene: session.scene.clone(),
        game,
        server,
        shared,
        custom,
        environment,
        models: session.models.iter().cloned().collect(),
        assets,
        missing_extensions,
    })
}

pub fn apply(state: &mut StudioState, resumed: Resumed) -> Vec<String> {
    let Resumed { directory, session, .. } = resumed;
    let mut notes = Vec::new();
    state.dirty = session.dirty;
    let mut by_uuid: HashMap<Uuid, Instance> = HashMap::new();
    for tree in &state.trees() {
        for instance in tree.descendants() {
            by_uuid.insert(instance.uuid(), instance);
        }
    }
    let selected: Vec<Instance> = session.selected.iter().filter_map(|uuid| by_uuid.get(uuid).cloned()).collect();
    state.select_many(selected, false);
    if let Some(primary) = session.primary.and_then(|uuid| by_uuid.get(&uuid).cloned()) {
        state.selection = Some(primary);
    }
    state.reveal = state.selection.clone();
    state.ribbon = ribbon_tab(&session.ribbon);
    state.settings.open = session.settings_open;
    state.settings.tab = settings_tab(&session.settings_tab);
    state.collision_groups_open = session.collision_groups_open;
    state.packages.open = session.packages_open;
    if let Some(filter) = session.output_filter {
        state.output_filter.info = filter.info;
        state.output_filter.warnings = filter.warnings;
        state.output_filter.errors = filter.errors;
        state.output_filter.hidden_sources = filter.hidden_sources.into_iter().collect();
        state.output_filter.search = filter.search;
    }
    state.script_files.import(session.script_journal);
    let mut editors: Vec<crate::ui::Action> = session.shader_editors.into_iter().filter(|path| path.is_file()).map(crate::ui::Action::OpenShader).collect();
    editors.extend(session.sound_graph_editors.into_iter().filter(|path| path.is_file()).map(crate::ui::Action::OpenSoundGraph));
    editors.extend(session.terrain_graph_editors.into_iter().filter(|path| path.is_file()).map(crate::ui::Action::OpenTerrainGraph));
    state.reload.resume = Some(crate::extension_reload::Resume {
        marker: crate::extension_reload::marker_path(&directory),
        directory: Some(directory),
        expanded: session.expanded,
        editors,
        frames: 0,
    });
    state.status = String::from("Extensions reloaded");
    let crates = if session.extensions.is_empty() { String::from("no extension crates") } else { session.extensions.join(", ") };
    notes.push(format!(
        "Reloaded extensions ({crates}). Unsaved changes{}, selection, camera and layout were kept.",
        if session.dirty { " (not saved yet)" } else { "" }
    ));
    if session.undo_steps > 0 {
        notes.push(format!("Undo history was reset by the restart: the {} step(s) from before it can't be undone.", session.undo_steps));
    }
    notes
}

pub fn fallback(directory: &Path) -> crate::extension_reload::Resume {
    crate::extension_reload::Resume {
        marker: crate::extension_reload::marker_path(directory),
        directory: None,
        expanded: Vec::new(),
        editors: Vec::new(),
        frames: 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shade_core::instance::{Variant, game};

    #[test]
    fn a_session_round_trips_unsaved_trees() {
        let _classes = crate::class_sync::CUSTOM_CLASSES.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let root = std::env::temp_dir().join(format!("shade-session-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let project = Project::create(root.join("Game"), "Game").unwrap();
        let scene = project.load_scene(project.start_scene(), Some(project.vfs())).unwrap();
        let shared = project.load_shared().unwrap();
        let server = project.load_server().unwrap();
        let workspace = game::get_service(&scene, "Workspace").unwrap();
        let part = Instance::new("Part").unwrap();
        part.set_name("Unsaved").unwrap();
        part.set_parent(Some(&workspace)).unwrap();
        part.set_attribute("Speed", Variant::Number(4.0)).unwrap();
        let storage = scene.find_first_child_of_class("FileStorage").unwrap();
        let stored = Instance::new("Folder").unwrap();
        stored.set_name("Prefab").unwrap();
        stored.set_parent(Some(&storage)).unwrap();
        let module = Instance::new("ModuleScript").unwrap();
        module.set_name("Util").unwrap();
        module.set_parent(Some(&game::get_service(&shared, "GameModuleService").unwrap())).unwrap();

        let entry = OutputEntry {
            id: 9,
            level: OutputLevel::Error,
            message: String::from("<b>boom</b>"),
            rich: true,
            plain: Some("boom".into()),
            parts: None,
            source: Some("Extensions".into()),
            location: Some(OutputLocation::new("extensions/radar/src/lib.rs", 4, Some("extensions/radar/src/lib.rs"))),
            time: UNIX_EPOCH + Duration::from_millis(1_700_000_000_123),
        };
        let line = OutputLine::from_entry(&entry);
        let back = line.clone().into_entry();
        assert_eq!(OutputLine::from_entry(&back), line);
        assert_eq!(back.text(), "boom");

        let session = Session {
            format: FORMAT,
            project: project.root().to_path_buf(),
            scene: project.start_scene().to_string(),
            dirty: true,
            models: vec![String::from("Prefab")],
            selected: vec![part.uuid()],
            primary: Some(part.uuid()),
            expanded: vec![(workspace.uuid(), true)],
            ribbon: ribbon_name(RibbonTab::Plugin(7)),
            output: vec![line],
            undo_steps: 3,
            extensions: vec![String::from("radar")],
            ..Default::default()
        };
        let directory = project.root().join(".shade").join(RELOAD_DIR).join("1");
        let trees = capture_trees(&scene, &shared, &server, &game::new_custom_tree()).unwrap();
        write(&directory, Captured { session, trees }, Default::default()).unwrap();
        let resumed = read(&directory).unwrap();
        assert!(resumed.session.dirty);
        assert_eq!(ribbon_tab(&resumed.session.ribbon), RibbonTab::Plugin(7));
        assert_eq!(resumed.session.expanded, [(workspace.uuid(), true)]);
        let loaded = load_project(&resumed).unwrap();
        let restored = loaded.game.descendants().into_iter().find(|instance| instance.name() == "Unsaved").expect("the unsaved part");
        assert_eq!(restored.uuid(), part.uuid(), "uuids survive, so selection and Explorer state can be matched");
        assert_eq!(restored.attribute("Speed"), Some(Variant::Number(4.0)));
        let storage = loaded.game.find_first_child_of_class("FileStorage").unwrap();
        assert_eq!(storage.children().iter().map(Instance::name).collect::<Vec<_>>(), ["Prefab"], "FileStorage edits are kept too");
        assert!(loaded.shared.descendants().iter().any(|instance| instance.name() == "Util" && instance.uuid() == module.uuid()));
        assert!(loaded.models.contains("Prefab"));
        let mut broken = read(&directory).unwrap();
        broken.trees[0] = b"{ not json".to_vec();
        assert!(load_project(&broken).is_err(), "a damaged snapshot reports an error so Studio can fall back");
        let _ = std::fs::remove_dir_all(&root);
    }
}
