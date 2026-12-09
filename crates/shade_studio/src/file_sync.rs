use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use shade_core::instance::Instance;
use shade_core::output::{OutputLevel, OutputLocation};
use shade_core::project::{MODEL_EXTENSION, Project, ProjectError, SerializedInstance, parse_model_file, parse_tree_file};
use shade_core::tasks::spawn_blocking;
use shade_core::tree_sync::{Merged, TreeChange, TreeKind, align_uuids, merge, remap_uuids};
use uuid::Uuid;

use crate::history::Edit;
use crate::script_files::ScriptTree;
use crate::state::StudioEvent;
use crate::ui::StudioContext;

const INTERVAL: f32 = 0.75;
const OWN_HISTORY: usize = 6;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Target {
    Scene(String),
    Shared,
    Server,
    Custom,
    Model(String),
}

impl Target {
    pub fn path(&self, project: &Project) -> PathBuf {
        match self {
            Self::Scene(scene) => project.scene_path(scene),
            Self::Shared => project.shared_path(),
            Self::Server => project.server_path(),
            Self::Custom => project.custom_path(),
            Self::Model(name) => project.assets_dir().join(format!("{name}.{MODEL_EXTENSION}")),
        }
    }

    pub fn label(&self, project: &Project) -> String {
        let path = self.path(project);
        project.relative_path(&path).unwrap_or_else(|| path.display().to_string())
    }

    fn kind(&self) -> TreeKind {
        match self {
            Self::Scene(_) => TreeKind::Scene,
            Self::Shared => TreeKind::Shared,
            Self::Server => TreeKind::Server,
            Self::Custom => TreeKind::Custom,
            Self::Model(_) => TreeKind::Model,
        }
    }

    fn script_tree(&self) -> ScriptTree {
        match self {
            Self::Shared => ScriptTree::Shared,
            Self::Server => ScriptTree::Server,
            Self::Custom => ScriptTree::Custom,
            Self::Scene(_) | Self::Model(_) => ScriptTree::Scene,
        }
    }
}

pub fn content_hash(bytes: &[u8]) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    bytes.hash(&mut hasher);
    hasher.finish()
}

#[derive(Clone, Default)]
pub struct OwnWrites(Arc<Mutex<HashMap<PathBuf, Vec<u64>>>>);

impl OwnWrites {
    pub fn expect(&self, path: &Path, bytes: &[u8]) {
        let hash = content_hash(bytes);
        let mut writes = self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let list = writes.entry(path.to_path_buf()).or_default();
        list.retain(|known| *known != hash);
        list.push(hash);
        if list.len() > OWN_HISTORY {
            list.remove(0);
        }
    }

    pub fn wrote(&self, path: &Path, hash: u64) -> bool {
        self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(path).is_some_and(|list| list.contains(&hash))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stamp {
    length: u64,
    modified: Option<SystemTime>,
}

fn stamp(path: &Path) -> Option<Stamp> {
    let metadata = std::fs::metadata(path).ok().filter(|metadata| metadata.is_file())?;
    Some(Stamp { length: metadata.len(), modified: metadata.modified().ok() })
}

#[derive(Default)]
struct Entry {
    stamp: Option<Stamp>,
    settling: Option<Stamp>,
    hash: Option<u64>,
    base: Option<Arc<SerializedInstance>>,
    uuids: HashMap<Uuid, Uuid>,
    reported: Option<u64>,
    missing: bool,
}

pub struct Parsed {
    tree: Result<SerializedInstance, (String, u32)>,
    hash: u64,
    own: bool,
}

pub enum Observed {
    Settling(Target, Stamp),
    Unchanged(Target, Stamp),
    Read(Target, Stamp, Parsed),
    Missing(Target),
}

pub struct SyncScan {
    generation: u64,
    observed: Vec<Observed>,
}

enum Deferred {
    Read(Parsed, Stamp),
    Missing,
}

#[derive(Default)]
pub struct FileSync {
    timer: f32,
    scanning: bool,
    primed: bool,
    generation: u64,
    scene: Option<String>,
    entries: HashMap<Target, Entry>,
    pending: HashMap<Target, Deferred>,
    pub own: OwnWrites,
}

impl FileSync {
    pub fn reset(&mut self) {
        let own = self.own.clone();
        let generation = self.generation + 1;
        *self = Self { own, generation, ..Self::default() };
    }

    pub fn pending_targets(&self) -> usize {
        self.pending.len()
    }
}

struct Probe {
    target: Target,
    path: PathBuf,
    known: Option<Stamp>,
    settling: Option<Stamp>,
    hash: Option<u64>,
    immediate: bool,
}

fn parse(target: &Target, bytes: &[u8]) -> Result<SerializedInstance, (String, u32)> {
    let parsed = match target {
        Target::Model(_) => parse_model_file(bytes),
        _ => parse_tree_file(bytes),
    };
    parsed.map_err(|error| {
        let line = match &error {
            ProjectError::Format(json) => json.line() as u32,
            _ => 0,
        };
        (error.to_string(), line)
    })
}

fn observe(probe: Probe, own: &OwnWrites) -> Option<Observed> {
    let Some(current) = stamp(&probe.path) else {
        return probe.known.is_some().then_some(Observed::Missing(probe.target));
    };
    if Some(current) == probe.known {
        return None;
    }
    if !probe.immediate && Some(current) != probe.settling {
        return Some(Observed::Settling(probe.target, current));
    }
    let bytes = std::fs::read(&probe.path).ok()?;
    if stamp(&probe.path) != Some(current) {
        return Some(Observed::Settling(probe.target, current));
    }
    let hash = content_hash(&bytes);
    if Some(hash) == probe.hash {
        return Some(Observed::Unchanged(probe.target, current));
    }
    let own = own.wrote(&probe.path, hash);
    let tree = parse(&probe.target, &bytes);
    Some(Observed::Read(probe.target, current, Parsed { tree, hash, own }))
}

fn model_names_on_disk(assets: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(assets)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_file() && path.extension().is_some_and(|extension| extension == MODEL_EXTENSION))
        .filter_map(|path| path.file_stem().map(|stem| stem.to_string_lossy().to_string()))
        .collect();
    names.sort();
    names
}

pub fn tick(context: &mut StudioContext, delta: f32) {
    let scene = context.state.scene.clone();
    if context.state.file_sync.scene.as_ref() != Some(&scene) {
        context.state.file_sync.reset();
        context.state.file_sync.scene = Some(scene.clone());
    }
    if !context.state.is_playing() && !context.state.file_sync.pending.is_empty() {
        let pending: Vec<(Target, Deferred)> = context.state.file_sync.pending.drain().collect();
        for (target, deferred) in pending {
            match deferred {
                Deferred::Read(parsed, stamp) => received(context, target, stamp, parsed),
                Deferred::Missing => missing(context, target),
            }
        }
    }
    let state = &mut *context.state;
    let project = state.project.clone();
    let sender = state.events_tx.clone();
    let sync = &mut state.file_sync;
    sync.timer -= delta;
    if sync.timer > 0.0 || sync.scanning {
        return;
    }
    sync.timer = INTERVAL;
    sync.scanning = true;
    let known_models: Vec<Target> = sync.entries.keys().filter(|target| matches!(target, Target::Model(_))).cloned().collect();
    let primed = sync.primed;
    let probes: Vec<Probe> = [Target::Scene(scene), Target::Shared, Target::Server, Target::Custom]
        .into_iter()
        .chain(known_models)
        .map(|target| {
            let entry = sync.entries.get(&target);
            Probe {
                path: target.path(&project),
                known: entry.and_then(|entry| entry.stamp),
                settling: entry.and_then(|entry| entry.settling),
                hash: entry.and_then(|entry| entry.hash),
                immediate: !primed,
                target,
            }
        })
        .collect();
    let mut seen: std::collections::HashSet<Target> = probes.iter().map(|probe| probe.target.clone()).collect();
    let own = sync.own.clone();
    let generation = sync.generation;
    spawn_blocking(move || {
        let mut observed: Vec<Observed> = Vec::new();
        for probe in probes {
            observed.extend(observe(probe, &own));
        }
        for name in model_names_on_disk(&project.assets_dir()) {
            let target = Target::Model(name);
            if !seen.insert(target.clone()) {
                continue;
            }
            let probe = Probe { path: target.path(&project), known: None, settling: None, hash: None, immediate: !primed, target };
            observed.extend(observe(probe, &own));
        }
        let _ = sender.send(StudioEvent::FilesSynced(SyncScan { generation, observed }));
    });
}

pub fn apply(context: &mut StudioContext, scan: SyncScan) {
    if scan.generation != context.state.file_sync.generation {
        return;
    }
    context.state.file_sync.scanning = false;
    for observed in scan.observed {
        match observed {
            Observed::Settling(target, stamp) => context.state.file_sync.entries.entry(target).or_default().settling = Some(stamp),
            Observed::Unchanged(target, stamp) => {
                let entry = context.state.file_sync.entries.entry(target).or_default();
                entry.stamp = Some(stamp);
                entry.settling = None;
            }
            Observed::Missing(target) if context.state.is_playing() => {
                defer(context, &target);
                let entry = context.state.file_sync.entries.entry(target.clone()).or_default();
                entry.stamp = None;
                entry.settling = None;
                context.state.file_sync.pending.insert(target, Deferred::Missing);
            }
            Observed::Missing(target) => missing(context, target),
            Observed::Read(target, stamp, parsed) if context.state.is_playing() && !parsed.own && context.state.file_sync.primed => {
                defer(context, &target);
                let entry = context.state.file_sync.entries.entry(target.clone()).or_default();
                entry.stamp = Some(stamp);
                entry.settling = None;
                context.state.file_sync.pending.insert(target, Deferred::Read(parsed, stamp));
            }
            Observed::Read(target, stamp, parsed) => received(context, target, stamp, parsed),
        }
    }
    context.state.file_sync.primed = true;
}

fn defer(context: &StudioContext, target: &Target) {
    if !context.state.file_sync.pending.contains_key(target) {
        let label = target.label(&context.state.project);
        context.output.info(format!("{label} changed on disk during Play; Studio applies it to the edit tree when Play stops"));
    }
}

fn root_of(context: &StudioContext, target: &Target) -> Option<Instance> {
    match target {
        Target::Scene(_) => Some(context.state.edit_game.clone()),
        Target::Shared => Some(context.state.shared_tree.clone()),
        Target::Server => Some(context.state.server_tree.clone()),
        Target::Custom => Some(context.state.custom_tree.clone()),
        Target::Model(name) => storage(context).and_then(|storage| storage.children().into_iter().find(|child| child.archivable() && &child.name() == name)),
    }
}

fn storage(context: &StudioContext) -> Option<Instance> {
    context.state.edit_game.find_first_child_of_class("FileStorage")
}

fn received(context: &mut StudioContext, target: Target, stamp: Stamp, parsed: Parsed) {
    let label = target.label(&context.state.project);
    let primed = context.state.file_sync.primed;
    let entry = context.state.file_sync.entries.entry(target.clone()).or_default();
    entry.stamp = Some(stamp);
    entry.settling = None;
    entry.missing = false;
    let hash = parsed.hash;
    let tree = match parsed.tree {
        Ok(tree) => tree,
        Err((message, line)) => {
            entry.hash = Some(hash);
            if entry.reported != Some(hash) {
                entry.reported = Some(hash);
                let path = target.path(&context.state.project).display().to_string();
                let location = OutputLocation::new(&label, line.max(1), Some(&path));
                context.output.write(OutputLevel::Error, format!("{label} could not be read, so Studio kept the open tree: {message}"), false, Some(location));
            }
            return;
        }
    };
    entry.hash = Some(hash);
    entry.reported = None;
    let base = entry.base.clone();
    let new_model = matches!(target, Target::Model(_)) && base.is_none() && primed;
    if parsed.own || (base.is_none() && !new_model) {
        baseline(context, &target, tree, parsed.own);
        return;
    }
    if new_model {
        add_model(context, &target, tree, &label);
        return;
    }
    let Some(base) = base else {
        return;
    };
    let Some(root) = root_of(context, &target) else {
        baseline(context, &target, tree, false);
        return;
    };
    let mut theirs = tree;
    if let Some(entry) = context.state.file_sync.entries.get(&target) {
        remap_uuids(&mut theirs, &entry.uuids);
    }
    let was_dirty = context.state.dirty;
    let merged = merge(&root, &base, &theirs, target.kind());
    if let Some(entry) = context.state.file_sync.entries.get_mut(&target) {
        entry.base = Some(Arc::new(theirs));
    }
    finish(context, &target, &label, merged, was_dirty);
}

fn baseline(context: &mut StudioContext, target: &Target, mut tree: SerializedInstance, own: bool) {
    let uuids = match (target, own) {
        (Target::Model(_), false) => root_of(context, target).map(|root| align_uuids(&tree, &root)).unwrap_or_default(),
        _ => HashMap::new(),
    };
    remap_uuids(&mut tree, &uuids);
    let entry = context.state.file_sync.entries.entry(target.clone()).or_default();
    entry.base = Some(Arc::new(tree));
    if own {
        entry.uuids.clear();
    } else if !uuids.is_empty() {
        entry.uuids = uuids;
    }
}

fn add_model(context: &mut StudioContext, target: &Target, tree: SerializedInstance, label: &str) {
    let Target::Model(name) = target else {
        return;
    };
    let Some(storage) = storage(context) else {
        baseline(context, target, tree, false);
        return;
    };
    if root_of(context, target).is_some() {
        baseline(context, target, tree, false);
        return;
    }
    let model = match shade_core::project::deserialize_instance(&tree, true) {
        Ok(model) => model,
        Err(error) => {
            context.output.error(format!("{label} could not be loaded into FileStorage: {error}"));
            baseline(context, target, tree, false);
            return;
        }
    };
    let _ = model.set_name(name.as_str());
    if let Err(error) = model.set_parent(Some(&storage)) {
        context.output.error(format!("{label} could not be added to FileStorage: {error}"));
        return;
    }
    baseline(context, target, tree, false);
    context.state.models.insert(name.clone());
    crate::ui::record(context, Edit::parent(&model, None, None));
    context.output.info(format!("{label} appeared on disk and was added to FileStorage (Ctrl+Z removes it)"));
    context.state.status = format!("Added {name} from {label}");
}

fn missing(context: &mut StudioContext, target: Target) {
    let label = target.label(&context.state.project);
    let entry = context.state.file_sync.entries.entry(target.clone()).or_default();
    entry.stamp = None;
    entry.settling = None;
    entry.hash = None;
    if entry.missing {
        return;
    }
    entry.missing = true;
    if !matches!(target, Target::Model(_)) {
        context.output.warn(format!("{label} was deleted on disk; Studio keeps the open tree and writes the file again on the next save"));
        return;
    }
    context.state.file_sync.entries.remove(&target);
    let Some(model) = root_of(context, &target) else {
        return;
    };
    let parent = model.parent();
    let index = model.child_index();
    context.state.script_trees.insert(model.ptr_id(), ScriptTree::Scene);
    if model.set_parent(None).is_ok() {
        context.state.detach_script_files(&model);
        if let Target::Model(name) = &target {
            context.state.models.remove(name);
        }
        crate::ui::record(context, Edit::parent(&model, parent, index));
        let remaining = context.state.selected_instances();
        context.state.select_many(remaining, false);
        context.output.info(format!("{label} was deleted on disk, so {} left FileStorage (Ctrl+Z brings it back)", model.name()));
    }
}

fn to_edit(change: TreeChange) -> Edit {
    match change {
        TreeChange::Parent { instance, from, from_index, to, to_index } => Edit::Parent { instance, from, to, from_index, to_index },
        TreeChange::Order { parent, from, to } => Edit::Order { parent, from, to },
        TreeChange::Property { instance, property, from, to } => Edit::Property { instance, property, from, to },
        TreeChange::Attribute { instance, name, from, to } => Edit::Attribute { instance, name, from, to },
        TreeChange::Tag { instance, tag, added } => Edit::Tag { instance, tag, added },
        TreeChange::ShaderParameter { instance, name, from, to } => Edit::ShaderParameter { instance, name, from, to },
        TreeChange::ShaderTexture { instance, name, from, to } => Edit::ShaderTexture { instance, name, from, to },
    }
}

fn finish(context: &mut StudioContext, target: &Target, label: &str, merged: Merged, was_dirty: bool) {
    for conflict in &merged.conflicts {
        context.output.warn(format!("{label}: {conflict}"));
    }
    if merged.is_empty() {
        return;
    }
    let tree = target.script_tree();
    let removed: Vec<Instance> = merged.removed().cloned().collect();
    for instance in &removed {
        context.state.script_trees.insert(instance.ptr_id(), tree);
        context.state.detach_script_files(instance);
    }
    let count = merged.changes.len();
    let edits: Vec<Edit> = merged.changes.into_iter().map(to_edit).collect();
    crate::ui::record_group(context, &format!("external change to {label}"), edits);
    match target {
        Target::Scene(_) => shade_core::instance::game::ensure_scene_services(&context.state.edit_game, None),
        Target::Shared => shade_core::instance::game::ensure_shared_services(&context.state.shared_tree),
        Target::Server => shade_core::instance::game::ensure_server_services(&context.state.server_tree),
        Target::Custom => shade_core::instance::game::ensure_custom_services(&context.state.custom_tree),
        Target::Model(_) => {}
    }
    if was_dirty || !merged.conflicts.is_empty() {
        context.state.mark_dirty();
    }
    let remaining = context.state.selected_instances();
    context.state.select_many(remaining, false);
    let conflicts = merged.conflicts.len();
    let note = if conflicts > 0 { format!(", {conflicts} conflict(s) (the file won; see the warnings above)") } else { String::new() };
    context.output.info(format!("Reloaded {label} from disk: {count} change(s){note}. Ctrl+Z undoes it."));
    context.state.status = format!("Reloaded {label} from disk");
}


#[cfg(test)]
mod tests {
    use super::*;
    use shade_core::instance::{Variant, game};
    use shade_core::project::snapshot_scene;

    fn folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("shade-file-sync-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    fn probe(path: &Path, immediate: bool, settling: Option<Stamp>, hash: Option<u64>) -> Probe {
        Probe { target: Target::Shared, path: path.to_path_buf(), known: None, settling, hash, immediate }
    }

    fn scene_bytes() -> Vec<u8> {
        shade_core::project::encode_scene(&game::new_scene_game(None)).unwrap()
    }

    #[test]
    fn studio_writes_are_recognised_and_other_writes_are_not() {
        let root = folder("own");
        let path = root.join("shared.shadeshared");
        let own = OwnWrites::default();
        let bytes = scene_bytes();
        own.expect(&path, &bytes);
        std::fs::write(&path, &bytes).unwrap();
        let Some(Observed::Read(_, _, parsed)) = observe(probe(&path, true, None, None), &own) else {
            panic!("the file is read");
        };
        assert!(parsed.own, "the bytes Studio wrote count as its own");
        assert!(parsed.tree.is_ok());
        let mut edited = bytes.clone();
        edited.extend_from_slice(b"\n");
        std::fs::write(&path, &edited).unwrap();
        let Some(Observed::Read(_, _, parsed)) = observe(probe(&path, true, None, Some(parsed.hash)), &own) else {
            panic!("the edited file is read");
        };
        assert!(!parsed.own, "a write by another program is not Studio's");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_changing_file_settles_before_it_is_read() {
        let root = folder("settle");
        let path = root.join("shared.shadeshared");
        std::fs::write(&path, scene_bytes()).unwrap();
        let own = OwnWrites::default();
        let Some(Observed::Settling(_, first)) = observe(probe(&path, false, None, None), &own) else {
            panic!("a new stamp waits one scan");
        };
        assert!(matches!(observe(probe(&path, false, Some(first), None), &own), Some(Observed::Read(..))), "an unchanged stamp is read on the next scan");
        std::fs::write(&path, b"{ broken").unwrap();
        let Some(Observed::Settling(_, second)) = observe(probe(&path, false, Some(first), None), &own) else {
            panic!("a rewrite restarts the wait");
        };
        let Some(Observed::Read(_, _, parsed)) = observe(probe(&path, false, Some(second), None), &own) else {
            panic!("the broken file is read");
        };
        let Err((message, line)) = parsed.tree else {
            panic!("a broken file does not parse");
        };
        assert!(!message.is_empty());
        assert_eq!(line, 1, "parse errors carry their line");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn an_external_change_is_one_undo_step() {
        let game = game::new_scene_game(None);
        let workspace = game::get_service(&game, "Workspace").unwrap();
        let parts: Vec<Instance> = ["A", "B", "C"]
            .iter()
            .map(|name| {
                let part = Instance::new("Part").unwrap();
                part.set_name(*name).unwrap();
                part.set_parent(Some(&workspace)).unwrap();
                part
            })
            .collect();
        let base = snapshot_scene(&game).unwrap();
        let mut theirs = base.clone();
        let space = theirs.children.iter_mut().find(|child| child.class == "Workspace").unwrap();
        space.children.retain(|child| child.name != "B");
        space.children.reverse();
        space.children[0].properties.insert(String::from("Transparency"), shade_core::instance::SerializedValue::Number(0.5));
        let merged = merge(&game, &base, &theirs, TreeKind::Scene);
        assert!(merged.conflicts.is_empty());
        let mut history = crate::history::History::default();
        history.record(Edit::Group { label: String::from("external change to scenes/Main.shadescene"), edits: merged.changes.into_iter().map(to_edit).collect() });
        assert_eq!(snapshot_scene(&game).unwrap(), theirs);
        assert!(parts[1].parent().is_none());
        assert_eq!(parts[2].get_property("Transparency").unwrap(), Variant::Number(0.5));
        let (result, _) = history.undo().unwrap();
        assert_eq!(result.unwrap(), "Undid external change to scenes/Main.shadescene");
        assert_eq!(snapshot_scene(&game).unwrap(), base, "undo restores the tree, its order and the removed part");
        assert_eq!(parts[1].parent().as_ref(), Some(&workspace));
        history.redo().unwrap().0.unwrap();
        assert_eq!(snapshot_scene(&game).unwrap(), theirs, "redo applies it again");
        assert_eq!(parts[0].get_property("Transparency").unwrap(), Variant::Number(0.0));
    }
}
