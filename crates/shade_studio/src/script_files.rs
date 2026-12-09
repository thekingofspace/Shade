use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use crossbeam_channel::{Sender, unbounded};
use serde::{Deserialize, Serialize};
use shade_core::instance::{Instance, Variant};
use shade_core::layout::{ScriptMove, execute_moves};
use shade_core::project::Project;

use crate::state::StudioEvent;

pub const TRASH_DIR: &str = ".shade/trash";
const SCRIPTS_DIR: &str = "scripts";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ScriptTree {
    Scene,
    Shared,
    Server,
    Custom,
}

#[derive(Serialize, Deserialize)]
struct Location {
    path: PathBuf,
    trash: PathBuf,
    stop: PathBuf,
}

#[derive(Serialize, Deserialize)]
enum Change {
    Created(Location),
    Trashed(Location),
    Restored(Location),
    Moved { from: PathBuf, to: PathBuf, stop: PathBuf },
}

enum FileOp {
    Create { location: Location, template: String, tree: ScriptTree, done: Sender<StudioEvent>, label: String },
    Trash { location: Location, tree: ScriptTree },
    Restore { location: Location, tree: ScriptTree },
    Layout { project: Project, moves: Vec<(ScriptMove, ScriptTree)>, done: Sender<StudioEvent> },
    Commit,
    Discard { keep: Vec<ScriptTree>, done: Option<Sender<()>> },
    Export(Sender<JournalSnapshot>),
    Import(JournalSnapshot),
}

#[derive(Default, Serialize, Deserialize)]
#[serde(transparent)]
pub struct JournalSnapshot(serde_json::Value);

impl JournalSnapshot {
    pub fn len(&self) -> usize {
        self.0.as_array().map_or(0, Vec::len)
    }
}

fn trash_file(location: &Location) -> bool {
    if !location.path.is_file() {
        return false;
    }
    if let Some(parent) = location.trash.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::remove_file(&location.trash);
    let moved = std::fs::rename(&location.path, &location.trash).is_ok()
        || (std::fs::copy(&location.path, &location.trash).is_ok() && std::fs::remove_file(&location.path).is_ok());
    remove_empty_parents(&location.path, &location.stop);
    moved
}

fn restore_file(location: &Location) -> bool {
    if location.path.exists() || !location.trash.is_file() {
        return false;
    }
    if let Some(parent) = location.path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    std::fs::rename(&location.trash, &location.path).is_ok()
        || (std::fs::copy(&location.trash, &location.path).is_ok() && std::fs::remove_file(&location.trash).is_ok())
}

fn undo(change: Change) {
    match change {
        Change::Created(location) | Change::Restored(location) => {
            trash_file(&location);
        }
        Change::Trashed(location) => {
            restore_file(&location);
        }
        Change::Moved { from, to, stop } => {
            if !to.is_file() || from.exists() {
                return;
            }
            if let Some(parent) = from.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            if std::fs::rename(&to, &from).is_ok() {
                remove_empty_parents(&to, &stop);
            }
        }
    }
}

#[derive(Default)]
struct Journal {
    changes: Vec<(ScriptTree, Change)>,
}

impl FileOp {
    fn run(self, journal: &mut Journal) {
        match self {
            FileOp::Create { location, template, tree, done, label } => {
                let created = !location.path.exists()
                    && location.path.parent().map(std::fs::create_dir_all).unwrap_or(Ok(())).is_ok()
                    && std::fs::write(&location.path, template).is_ok();
                let message = if created || location.path.exists() { format!("Created {label}") } else { format!("Could not create {label}") };
                if created {
                    journal.changes.push((tree, Change::Created(location)));
                }
                let _ = done.send(StudioEvent::Status(message));
            }
            FileOp::Trash { location, tree } => {
                if trash_file(&location) {
                    journal.changes.push((tree, Change::Trashed(location)));
                }
            }
            FileOp::Restore { location, tree } => {
                if restore_file(&location) {
                    journal.changes.push((tree, Change::Restored(location)));
                }
            }
            FileOp::Commit => journal.changes.clear(),
            FileOp::Export(reply) => {
                let _ = reply.send(JournalSnapshot(serde_json::to_value(&journal.changes).unwrap_or_default()));
            }
            FileOp::Import(snapshot) => {
                if let Ok(changes) = serde_json::from_value::<Vec<(ScriptTree, Change)>>(snapshot.0) {
                    journal.changes.extend(changes);
                }
            }
            FileOp::Discard { keep, done } => {
                let changes = std::mem::take(&mut journal.changes);
                let (kept, undone): (Vec<_>, Vec<_>) = changes.into_iter().partition(|(tree, _)| keep.contains(tree));
                journal.changes = kept;
                for (_, change) in undone.into_iter().rev() {
                    undo(change);
                }
                if let Some(done) = done {
                    let _ = done.send(());
                }
            }
            FileOp::Layout { project, moves, done } => {
                let stop = project.scripts_dir();
                let before: Vec<bool> = moves.iter().map(|(planned, _)| planned.from.as_ref().is_some_and(|from| project.resolve(from).is_file()) && !project.resolve(&planned.to).exists()).collect();
                let (moves, trees): (Vec<ScriptMove>, Vec<ScriptTree>) = moves.into_iter().unzip();
                let problems = execute_moves(&project, &moves, &HashMap::new());
                for ((planned, tree), movable) in moves.iter().zip(trees).zip(before) {
                    let Some(from) = planned.from.as_ref().map(|from| project.resolve(from)) else {
                        continue;
                    };
                    let to = project.resolve(&planned.to);
                    if movable && to.is_file() && !from.exists() {
                        journal.changes.push((tree, Change::Moved { from, to, stop: stop.clone() }));
                    }
                }
                let message = if problems.is_empty() {
                    let names: Vec<String> = moves.iter().map(|planned| planned.to.rsplit('/').next().unwrap_or(&planned.to).to_string()).collect();
                    format!("Renamed script file{} to {}", if names.len() == 1 { "" } else { "s" }, names.join(", "))
                } else {
                    format!("Some script files could not be renamed: {}", problems.join("; "))
                };
                let _ = done.send(StudioEvent::AssetsChanged(message));
            }
        }
    }
}

fn remove_empty_parents(path: &Path, stop: &Path) {
    let mut current = path.parent();
    while let Some(directory) = current {
        if !directory.starts_with(stop) {
            break;
        }
        if std::fs::remove_dir(directory).is_err() {
            break;
        }
        current = directory.parent();
    }
}

fn source_path(instance: &Instance) -> Option<String> {
    if !instance.is_a("BaseScript") {
        return None;
    }
    instance.get_property("SourcePath").ok().and_then(|value| match value {
        Variant::String(path) if !path.is_empty() => Some(path.replace('\\', "/")),
        _ => None,
    })
}

fn script_paths(instance: &Instance) -> Vec<String> {
    std::iter::once(instance.clone()).chain(instance.descendants()).filter_map(|item| source_path(&item)).collect()
}

pub struct ScriptFiles {
    sender: Sender<FileOp>,
}

impl ScriptFiles {
    pub fn new() -> Self {
        let (sender, receiver) = unbounded::<FileOp>();
        shade_core::tasks::spawn_blocking(move || {
            let mut journal = Journal::default();
            for operation in receiver {
                operation.run(&mut journal);
            }
        });
        Self { sender }
    }

    fn location(root: &Path, relative: &str) -> Location {
        Location { path: root.join(relative), trash: root.join(TRASH_DIR).join(relative), stop: root.join(SCRIPTS_DIR) }
    }

    pub fn create(&self, root: &Path, relative: &str, template: String, tree: ScriptTree, done: Sender<StudioEvent>) {
        let _ = self.sender.send(FileOp::Create { location: Self::location(root, relative), template, tree, done, label: relative.to_string() });
    }

    pub fn detach(&self, root: &Path, instance: &Instance, live_trees: &[Instance], tree: ScriptTree) {
        let paths = script_paths(instance);
        if paths.is_empty() {
            return;
        }
        let live: HashSet<String> = live_trees.iter().flat_map(|tree| tree.descendants()).filter_map(|item| source_path(&item)).collect();
        for relative in paths.into_iter().filter(|relative| !live.contains(relative)) {
            let _ = self.sender.send(FileOp::Trash { location: Self::location(root, &relative), tree });
        }
    }

    pub fn relayout(&self, project: Project, moves: Vec<(ScriptMove, ScriptTree)>, done: Sender<StudioEvent>) {
        if !moves.is_empty() {
            let _ = self.sender.send(FileOp::Layout { project, moves, done });
        }
    }

    pub fn attach(&self, root: &Path, instance: &Instance, tree: ScriptTree) {
        for relative in script_paths(instance) {
            let _ = self.sender.send(FileOp::Restore { location: Self::location(root, &relative), tree });
        }
    }

    pub fn commit(&self) {
        let _ = self.sender.send(FileOp::Commit);
    }

    pub fn export(&self) -> crossbeam_channel::Receiver<JournalSnapshot> {
        let (reply, receiver) = crossbeam_channel::bounded(1);
        let _ = self.sender.send(FileOp::Export(reply));
        receiver
    }

    pub fn import(&self, snapshot: JournalSnapshot) {
        if snapshot.len() > 0 {
            let _ = self.sender.send(FileOp::Import(snapshot));
        }
    }

    pub fn discard(&self, keep: Vec<ScriptTree>, wait: bool) {
        if !wait {
            let _ = self.sender.send(FileOp::Discard { keep, done: None });
            return;
        }
        let (done, finished) = crossbeam_channel::bounded(1);
        if self.sender.send(FileOp::Discard { keep, done: Some(done) }).is_ok() {
            let _ = finished.recv_timeout(std::time::Duration::from_secs(3));
        }
    }
}

impl Default for ScriptFiles {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discarding_undoes_script_files_created_since_the_last_save() {
        let root = std::env::temp_dir().join(format!("shade-script-files-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("scripts/Main")).unwrap();
        std::fs::write(root.join("scripts/Main/Existing.luau"), "existing").unwrap();
        let files = ScriptFiles::new();
        let (sender, _events) = unbounded();
        files.create(&root, "scripts/Main/Existing.luau", String::from("template"), ScriptTree::Scene, sender.clone());
        files.create(&root, "scripts/Main/New.luau", String::from("new"), ScriptTree::Scene, sender.clone());
        files.create(&root, "scripts/Shared/Module.luau", String::from("module"), ScriptTree::Shared, sender.clone());
        files.discard(vec![ScriptTree::Shared, ScriptTree::Server], true);
        assert_eq!(std::fs::read_to_string(root.join("scripts/Main/Existing.luau")).unwrap(), "existing");
        assert!(!root.join("scripts/Main/New.luau").exists());
        assert_eq!(std::fs::read_to_string(root.join(".shade/trash/scripts/Main/New.luau")).unwrap(), "new");
        assert!(root.join("scripts/Shared/Module.luau").is_file());
        files.create(&root, "scripts/Main/Saved.luau", String::from("saved"), ScriptTree::Scene, sender.clone());
        files.commit();
        files.create(&root, "scripts/Main/Late.luau", String::from("late"), ScriptTree::Scene, sender);
        files.discard(Vec::new(), true);
        assert!(root.join("scripts/Main/Saved.luau").is_file());
        assert!(root.join("scripts/Shared/Module.luau").is_file());
        assert!(!root.join("scripts/Main/Late.luau").exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn script_folders_only_exist_while_they_hold_scripts() {
        let root = std::env::temp_dir().join(format!("shade-script-folders-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let files = ScriptFiles::new();
        let (sender, _events) = unbounded();
        files.create(&root, "src/Synced.script.luau", String::from("synced"), ScriptTree::Scene, sender.clone());
        files.discard(vec![ScriptTree::Scene], true);
        assert!(root.join("src/Synced.script.luau").is_file());
        assert!(!root.join(SCRIPTS_DIR).exists());
        files.create(&root, "scripts/Main/Workspace/Loose.luau", String::from("loose"), ScriptTree::Scene, sender);
        files.discard(vec![ScriptTree::Scene], true);
        assert!(root.join("scripts/Main/Workspace/Loose.luau").is_file());
        files.discard(Vec::new(), true);
        assert!(!root.join(SCRIPTS_DIR).exists());
        assert!(root.join(".shade/trash/scripts/Main/Workspace/Loose.luau").is_file());
        let _ = std::fs::remove_dir_all(&root);
    }
}
