use std::collections::{HashMap, HashSet};
use std::path::Path;

use shade_core::instance::{Instance, Variant};
use shade_core::layout::{INIT_FILE, default_path_of, sync_containers};
use shade_core::tasks::spawn_blocking;

use crate::state::StudioEvent;
use crate::ui::StudioContext;

const INTERVAL: f32 = 1.5;
const MAX_FILES: usize = 5000;

#[derive(Default)]
pub struct ScriptSync {
    timer: f32,
    scanning: bool,
    seen: HashMap<Instance, HashSet<String>>,
}

pub struct FolderScan {
    service: Instance,
    base: String,
    files: Vec<String>,
}

fn source_path(instance: &Instance) -> Option<String> {
    match instance.get_property("SourcePath").ok()? {
        Variant::String(path) if !path.is_empty() => Some(path.replace('\\', "/")),
        _ => None,
    }
}

fn scan(root: &Path, base: &str) -> Vec<String> {
    let mut files = Vec::new();
    let mut stack = vec![root.join(base)];
    while let Some(directory) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&directory) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().is_some_and(|extension| extension == "luau")
                && let Ok(relative) = path.strip_prefix(root)
            {
                files.push(relative.to_string_lossy().replace('\\', "/"));
                if files.len() >= MAX_FILES {
                    return files;
                }
            }
        }
    }
    files
}

pub fn tick(context: &mut StudioContext, delta: f32) {
    if context.state.is_playing() {
        return;
    }
    let sync = &mut context.state.script_sync;
    sync.timer -= delta;
    if sync.timer > 0.0 || sync.scanning {
        return;
    }
    sync.timer = INTERVAL;
    let trees = [context.state.edit_game.clone(), context.state.shared_tree.clone(), context.state.server_tree.clone()];
    let services: Vec<(Instance, String)> = trees.iter().flat_map(sync_containers).collect();
    if services.is_empty() {
        return;
    }
    context.state.script_sync.scanning = true;
    let root = context.state.project.root().to_path_buf();
    let sender = context.state.emitter();
    spawn_blocking(move || {
        let scans = services.into_iter().map(|(service, base)| FolderScan { files: scan(&root, &base), service, base }).collect();
        let _ = sender.send(StudioEvent::ScriptFolders(scans));
    });
}

fn split(base: &str, file: &str) -> Option<(Vec<String>, String, &'static str)> {
    let relative = file.strip_prefix(base)?.strip_prefix('/')?;
    let mut segments: Vec<String> = relative.split('/').map(String::from).collect();
    let file_name = segments.pop()?;
    let (stem, class) = shade_core::layout::class_for_file(&file_name).map(|(stem, class)| (stem.to_string(), class))?;
    if stem == INIT_FILE {
        let name = segments.pop()?;
        Some((segments, name, class))
    } else {
        Some((segments, stem, class))
    }
}

fn create_from_file(service: &Instance, base: &str, file: &str) -> bool {
    let Some((parents, name, class)) = split(base, file) else {
        return false;
    };
    let mut parent = service.clone();
    for segment in parents {
        parent = match parent.find_first_child(&segment, false) {
            Some(child) => child,
            None => {
                let Ok(folder) = Instance::new("Folder") else {
                    return false;
                };
                let _ = folder.set_property("Name", Variant::String(segment));
                if folder.set_parent(Some(&parent)).is_err() {
                    return false;
                }
                folder
            }
        };
    }
    let existing = parent.find_first_child(&name, false);
    if existing.as_ref().is_some_and(|existing| existing.is_a("BaseScript")) {
        return false;
    }
    let Ok(script) = Instance::new(class) else {
        return false;
    };
    let _ = script.set_property("Name", Variant::String(name));
    let _ = script.set_property("SourcePath", Variant::String(file.to_string()));
    if script.set_parent(Some(&parent)).is_err() {
        return false;
    }
    if let Some(folder) = existing.filter(|existing| existing.class_name() == "Folder") {
        for child in folder.children() {
            let _ = child.set_parent(Some(&script));
        }
        let _ = folder.set_parent(None);
    }
    true
}

fn depth(base: &str, file: &str) -> usize {
    split(base, file).map(|(parents, _, _)| parents.len()).unwrap_or(usize::MAX)
}

pub fn apply(context: &mut StudioContext, scans: Vec<FolderScan>) {
    context.state.script_sync.scanning = false;
    if context.state.is_playing() {
        return;
    }
    let (mut added, mut removed) = (0, 0);
    for FolderScan { service, base, files } in scans {
        if service.is_destroyed() || service.parent().is_none() || default_path_of(&service).as_deref() != Some(base.as_str()) {
            continue;
        }
        let nested: Vec<String> = service
            .descendants()
            .into_iter()
            .filter(|descendant| descendant.class_name() == "SyncFolder")
            .filter_map(|descendant| default_path_of(&descendant))
            .filter(|nested| nested != &base)
            .map(|nested| format!("{nested}/"))
            .collect();
        let files: HashSet<String> = files.into_iter().filter(|file| !nested.iter().any(|nested| file.starts_with(nested))).collect();
        let prefix = format!("{base}/");
        let scripts: Vec<(Instance, String)> =
            service.descendants().into_iter().filter(|instance| instance.is_a("BaseScript")).filter_map(|instance| source_path(&instance).map(|path| (instance, path))).collect();
        let known: HashSet<&String> = scripts.iter().map(|(_, path)| path).collect();
        let previous = context.state.script_sync.seen.get(&service).cloned().unwrap_or_default();
        for (instance, path) in &scripts {
            if path.starts_with(&prefix) && !files.contains(path) && previous.contains(path) && !instance.is_destroyed() && instance.set_parent(None).is_ok() {
                removed += 1;
            }
        }
        let mut fresh: Vec<&String> = files.iter().filter(|file| !known.contains(file)).collect();
        fresh.sort_by_key(|file| (depth(&base, file), file.to_string()));
        for file in fresh {
            if create_from_file(&service, &base, file) {
                added += 1;
            }
        }
        context.state.script_sync.seen.insert(service, files);
    }
    if added + removed > 0 {
        context.state.mark_dirty();
        context.state.status = format!("Synced folder scripts: {added} added, {removed} removed");
    }
}
