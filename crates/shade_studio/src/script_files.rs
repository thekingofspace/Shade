use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use crossbeam_channel::{Sender, unbounded};
use shade_core::instance::{Instance, Variant};
use shade_core::layout::{ScriptMove, execute_moves};
use shade_core::project::Project;

use crate::state::StudioEvent;

pub const TRASH_DIR: &str = ".shade/trash";
const SCRIPTS_DIR: &str = "scripts";

enum FileOp {
    Trash { path: PathBuf, trash: PathBuf, stop: PathBuf },
    Restore { path: PathBuf, trash: PathBuf },
    Layout { project: Project, moves: Vec<ScriptMove>, done: Sender<StudioEvent> },
}

impl FileOp {
    fn run(self) {
        match self {
            FileOp::Trash { path, trash, stop } => {
                if !path.is_file() {
                    return;
                }
                if let Some(parent) = trash.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                let _ = std::fs::remove_file(&trash);
                if std::fs::rename(&path, &trash).is_err() && std::fs::copy(&path, &trash).is_ok() {
                    let _ = std::fs::remove_file(&path);
                }
                remove_empty_parents(&path, &stop);
            }
            FileOp::Layout { project, moves, done } => {
                let problems = execute_moves(&project, &moves, &HashMap::new());
                let message = if problems.is_empty() {
                    let names: Vec<String> = moves.iter().map(|planned| planned.to.rsplit('/').next().unwrap_or(&planned.to).to_string()).collect();
                    format!("Renamed script file{} to {}", if names.len() == 1 { "" } else { "s" }, names.join(", "))
                } else {
                    format!("Some script files could not be renamed: {}", problems.join("; "))
                };
                let _ = done.send(StudioEvent::AssetsChanged(message));
            }
            FileOp::Restore { path, trash } => {
                if path.exists() || !trash.is_file() {
                    return;
                }
                if let Some(parent) = path.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                if std::fs::rename(&trash, &path).is_err() && std::fs::copy(&trash, &path).is_ok() {
                    let _ = std::fs::remove_file(&trash);
                }
            }
        }
    }
}

fn remove_empty_parents(path: &Path, stop: &Path) {
    let mut current = path.parent();
    while let Some(directory) = current {
        if directory == stop || !directory.starts_with(stop) {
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
            for operation in receiver {
                operation.run();
            }
        });
        Self { sender }
    }

    pub fn detach(&self, root: &Path, instance: &Instance, live_trees: &[Instance]) {
        let paths = script_paths(instance);
        if paths.is_empty() {
            return;
        }
        let live: HashSet<String> = live_trees.iter().flat_map(|tree| tree.descendants()).filter_map(|item| source_path(&item)).collect();
        for relative in paths.into_iter().filter(|relative| !live.contains(relative)) {
            let _ = self.sender.send(FileOp::Trash {
                path: root.join(&relative),
                trash: root.join(TRASH_DIR).join(&relative),
                stop: root.join(SCRIPTS_DIR),
            });
        }
    }

    pub fn relayout(&self, project: Project, moves: Vec<ScriptMove>, done: Sender<StudioEvent>) {
        if !moves.is_empty() {
            let _ = self.sender.send(FileOp::Layout { project, moves, done });
        }
    }

    pub fn attach(&self, root: &Path, instance: &Instance) {
        for relative in script_paths(instance) {
            let _ = self.sender.send(FileOp::Restore { path: root.join(&relative), trash: root.join(TRASH_DIR).join(&relative) });
        }
    }
}

impl Default for ScriptFiles {
    fn default() -> Self {
        Self::new()
    }
}
