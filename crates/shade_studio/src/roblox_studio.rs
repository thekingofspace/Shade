use std::collections::{HashMap, HashSet};

use shade_core::instance::game::get_service;
use shade_core::instance::{Instance, Variant};
use shade_core::layout::desired_script_path;
use shade_core::tasks::spawn_blocking;

use crate::history::Edit;
use crate::roblox::{Destination, Imported, Note, NoteKind};
use crate::state::{RobloxReport, StudioEvent};
use crate::ui::{StudioContext, record};

pub fn begin_import(context: &mut StudioContext) {
    if context.state.is_playing() {
        context.state.status = String::from("Stop playing before importing");
        return;
    }
    let sender = context.state.emitter();
    let project = context.state.project.clone();
    std::thread::spawn(move || {
        let Some(path) = rfd::FileDialog::new()
            .set_title("Import a model")
            .add_filter("Models", &["ssmf", "rbxm", "rbxmx", "rbxl", "rbxlx"])
            .add_filter("Shade model", &["ssmf"])
            .add_filter("Roblox model or place", &["rbxm", "rbxmx", "rbxl", "rbxlx"])
            .set_directory(project.root())
            .pick_file()
        else {
            return;
        };
        let _ = sender.send(StudioEvent::Status(format!("Importing {}…", path.display())));
        let _ = sender.send(StudioEvent::RobloxImported(import_file(&project, &path)));
    });
}

pub fn import_file(project: &shade_core::project::Project, path: &std::path::Path) -> Result<Imported, String> {
    let file = path.file_name().map(|name| name.to_string_lossy().to_string()).unwrap_or_default();
    let bytes = std::fs::read(path).map_err(|error| format!("could not read {file}: {error}"))?;
    if shade_core::ssmf::is_package(&bytes) {
        import_package(project, &bytes, file)
    } else {
        crate::roblox::import(&bytes, file)
    }
}

fn rename_free(directory: &std::path::Path, relative: &str, bytes: &[u8]) -> Result<(String, bool), String> {
    let (stem, extension) = match relative.rsplit_once('.') {
        Some((stem, extension)) if !stem.ends_with('/') => (stem.to_string(), format!(".{extension}")),
        _ => (relative.to_string(), String::new()),
    };
    for number in 1.. {
        let candidate = if number == 1 { format!("{stem} (imported){extension}") } else { format!("{stem} (imported {number}){extension}") };
        let target = directory.join(&candidate);
        match std::fs::read(&target) {
            Ok(existing) if existing == bytes => return Ok((candidate, false)),
            Ok(_) => continue,
            Err(_) => return Ok((candidate, true)),
        }
    }
    unreachable!("a free name always exists")
}

fn rewrite(text: &str, renamed: &HashMap<String, String>) -> String {
    let mut text = text.to_string();
    for (old, new) in renamed {
        for quote in ['"', '\'', '`'] {
            text = text.replace(&format!("{quote}{old}{quote}"), &format!("{quote}{new}{quote}"));
            let old_name = old.rsplit('/').next().unwrap_or(old);
            let new_name = new.rsplit('/').next().unwrap_or(new);
            if old.rsplit_once('/').map(|(directory, _)| directory) == new.rsplit_once('/').map(|(directory, _)| directory) && old_name != new_name {
                text = text.replace(&format!("{quote}{old_name}{quote}"), &format!("{quote}{new_name}{quote}"));
            }
        }
    }
    text
}

fn import_package(project: &shade_core::project::Project, bytes: &[u8], file: String) -> Result<Imported, String> {
    let package = shade_core::ssmf::decode(bytes)?;
    let assets = project.assets_dir();
    let mut notes = Vec::new();
    let mut renamed: HashMap<String, String> = HashMap::new();
    let mut targets = Vec::new();
    for (relative, content) in &package.assets {
        let target = assets.join(relative);
        match std::fs::read(&target) {
            Err(_) => targets.push((relative.clone(), relative.clone(), true)),
            Ok(existing) if &existing == content => targets.push((relative.clone(), relative.clone(), false)),
            Ok(_) => {
                let (name, write) = rename_free(&assets, relative, content)?;
                notes.push(Note { kind: NoteKind::Replaced, path: relative.clone(), message: format!("a different file already had this name; the model's copy is {name}") });
                renamed.insert(relative.clone(), name.clone());
                targets.push((relative.clone(), name, write));
            }
        }
    }
    let mut written = 0;
    for (original, target, write) in targets {
        if !write {
            continue;
        }
        let content = &package.assets[&original];
        let content = match std::str::from_utf8(content) {
            Ok(text) if !renamed.is_empty() => rewrite(text, &renamed).into_bytes(),
            _ => content.clone(),
        };
        let path = assets.join(&target);
        path.parent().map(std::fs::create_dir_all).unwrap_or(Ok(())).and_then(|_| std::fs::write(&path, content)).map_err(|error| format!("could not write {}: {error}", path.display()))?;
        written += 1;
    }
    let roots = shade_core::ssmf::instantiate(&package)?;
    shade_core::ssmf::remap_assets(&roots, &renamed);
    let mut sources = Vec::new();
    let mut count = 0;
    for root in &roots {
        for instance in shade_core::ssmf::subtree(root) {
            count += 1;
            if let Some(path) = shade_core::ssmf::script_path(&instance)
                && let Some(source) = package.scripts.get(&path)
            {
                sources.push((instance.clone(), if renamed.is_empty() { source.clone() } else { rewrite(source, &renamed) }));
            }
        }
    }
    if written > 0 {
        notes.push(Note { kind: NoteKind::Replaced, path: String::from("assets"), message: format!("added {written} asset file(s) to the project") });
    }
    let roots = roots.into_iter().map(|instance| crate::roblox::ImportedRoot { destination: crate::roblox::destination_for(&instance), instance }).collect();
    Ok(Imported { title: String::from("Model import"), file, roots, sources, notes, count })
}

fn target_for(context: &StudioContext, destination: Destination) -> Option<Instance> {
    let scene = &context.state.edit_game;
    let found = match destination {
        Destination::Workspace => get_service(scene, "Workspace"),
        Destination::GameUI => get_service(scene, "GameUI"),
        Destination::Scripts => get_service(scene, "GameScriptService"),
        Destination::Modules => get_service(&context.state.shared_tree, "GameModuleService"),
        Destination::ServerScripts => get_service(&context.state.server_tree, "ServerScriptService"),
        Destination::Sounds => get_service(scene, "SoundService"),
        Destination::Storage => get_service(scene, "RenderedStorage"),
    };
    found.or_else(|| get_service(scene, "Workspace"))
}

fn used_paths(context: &StudioContext) -> HashSet<String> {
    [&context.state.edit_game, &context.state.shared_tree, &context.state.server_tree]
        .into_iter()
        .flat_map(|tree| tree.descendants())
        .filter_map(|instance| match instance.get_property("SourcePath") {
            Ok(Variant::String(path)) if !path.is_empty() => Some(path),
            _ => None,
        })
        .collect()
}

fn unique_path(path: String, used: &mut HashSet<String>) -> String {
    if used.insert(path.clone()) {
        return path;
    }
    let (stem, extension) = match path.find(".script.luau").or_else(|| path.rfind(".luau")) {
        Some(at) => (path[..at].to_string(), path[at..].to_string()),
        None => (path.clone(), String::new()),
    };
    for number in 2.. {
        let candidate = format!("{stem} ({number}){extension}");
        if used.insert(candidate.clone()) {
            return candidate;
        }
    }
    unreachable!("an unused path always exists")
}

pub fn finish_import(context: &mut StudioContext, result: Result<Imported, String>) {
    let imported = match result {
        Ok(imported) => imported,
        Err(message) => {
            context.state.status = String::from("Import failed");
            context.state.modal = Some(crate::state::StudioModal::Error(message));
            return;
        }
    };
    if imported.roots.is_empty() {
        context.state.roblox_report = Some(RobloxReport { title: imported.title, summary: format!("Nothing in {} could be imported.", imported.file), notes: imported.notes });
        return;
    }
    let mut edits = Vec::new();
    let mut placed = Vec::new();
    for root in &imported.roots {
        let Some(target) = target_for(context, root.destination) else {
            continue;
        };
        if root.instance.set_parent(Some(&target)).is_ok() {
            edits.push(Edit::Parent { instance: root.instance.clone(), from: None, to: Some(target) });
            placed.push(root.instance.clone());
        }
    }
    let mut used = used_paths(context);
    let root = context.state.project.root().to_path_buf();
    let mut files = Vec::new();
    for (script, source) in &imported.sources {
        if script.parent().is_none() && !placed.contains(script) {
            continue;
        }
        let Some(path) = desired_script_path(script, &context.state.scene) else {
            continue;
        };
        let path = unique_path(path, &mut used);
        let _ = script.set_property("SourcePath", Variant::String(path.clone()));
        files.push((root.join(&path), source.clone()));
    }
    if !files.is_empty() {
        let sender = context.state.emitter();
        spawn_blocking(move || {
            let mut failed = Vec::new();
            for (path, source) in files {
                if path.exists() {
                    continue;
                }
                let written = path.parent().map(std::fs::create_dir_all).unwrap_or(Ok(())).and_then(|_| std::fs::write(&path, source));
                if let Err(error) = written {
                    failed.push(format!("{}: {error}", path.display()));
                }
            }
            if !failed.is_empty() {
                let _ = sender.send(StudioEvent::Status(format!("Could not write {} script file(s): {}", failed.len(), failed.join("; "))));
            }
        });
    }
    let label = format!("Import {}", imported.file);
    match edits.len() {
        0 => {}
        1 => record(context, edits.remove(0)),
        _ => record(context, Edit::Group { label, edits }),
    }
    context.state.select_many(placed.clone(), false);
    context.state.mark_dirty();
    let scripts = imported.notes.iter().filter(|note| note.kind == NoteKind::Script).count();
    let summary = format!(
        "Imported {} instance(s) from {}{}.",
        imported.count,
        imported.file,
        if scripts > 0 { format!(", including {scripts} script(s) that may not function") } else { String::new() }
    );
    context.state.status = summary.clone();
    context.state.roblox_report = Some(RobloxReport { title: imported.title, summary, notes: imported.notes });
    context.state.refresh_assets();
}

pub fn export_roots(context: &StudioContext) -> Vec<Instance> {
    let selection: Vec<Instance> = context.state.selected_instances().into_iter().filter(|instance| !instance.is_service() && !instance.is_data_model()).collect();
    selection.iter().filter(|instance| !selection.iter().any(|other| other != *instance && instance.is_descendant_of(other))).cloned().collect()
}

pub fn export_file(project: &shade_core::project::Project, roots: &[Instance], path: &std::path::Path) -> Result<(String, Vec<Note>), String> {
    let extension = path.extension().map(|extension| extension.to_string_lossy().to_lowercase()).unwrap_or_default();
    let read_script = |relative: &str| std::fs::read_to_string(project.resolve(relative)).ok();
    if extension == shade_core::ssmf::EXTENSION {
        let assets = project.assets_dir();
        let read_asset = |relative: &str| std::fs::read(assets.join(relative)).ok();
        let collected = shade_core::ssmf::collect(roots, &read_script, &read_asset);
        let notes: Vec<Note> = collected.missing.iter().map(|missing| Note { kind: NoteKind::Emptied, path: missing.clone(), message: String::from("the file was not found and isn't in the model") }).collect();
        let bytes = shade_core::ssmf::encode(&collected.package);
        std::fs::write(path, &bytes).map_err(|error| format!("could not write {}: {error}", path.display()))?;
        let summary = format!(
            "Exported {} instance(s) with {} script(s) and {} asset file(s) to {} ({:.1} KB).",
            collected.count,
            collected.package.scripts.len(),
            collected.package.assets.len(),
            path.display(),
            bytes.len() as f64 / 1024.0
        );
        return Ok((summary, notes));
    }
    let read = |instance: &Instance| shade_core::ssmf::script_path(instance).and_then(|relative| read_script(&relative));
    let exported = crate::roblox::export(roots, &read, extension == "rbxmx")?;
    std::fs::write(path, &exported.bytes).map_err(|error| format!("could not write {}: {error}", path.display()))?;
    Ok((format!("Exported {} instance(s) to {}.", exported.count, path.display()), exported.notes))
}

pub fn begin_export(context: &mut StudioContext) {
    let roots = export_roots(context);
    if roots.is_empty() {
        context.state.status = String::from("Select what to export first");
        return;
    }
    let name = roots.first().map(Instance::name).unwrap_or_else(|| String::from("Model"));
    let sender = context.state.emitter();
    let project = context.state.project.clone();
    std::thread::spawn(move || {
        let Some(path) = rfd::FileDialog::new()
            .set_title("Export the selection")
            .add_filter("Shade model", &["ssmf"])
            .add_filter("Roblox binary model", &["rbxm"])
            .add_filter("Roblox XML model", &["rbxmx"])
            .set_file_name(format!("{name}.ssmf"))
            .save_file()
        else {
            return;
        };
        let _ = sender.send(StudioEvent::RobloxExported(export_file(&project, &roots, &path)));
    });
}

pub fn finish_export(context: &mut StudioContext, result: Result<(String, Vec<Note>), String>) {
    match result {
        Ok((summary, notes)) => {
            context.state.status = summary.clone();
            if !notes.is_empty() {
                context.state.roblox_report = Some(RobloxReport { title: String::from("Export"), summary, notes });
            }
        }
        Err(message) => {
            context.state.status = String::from("Export failed");
            context.state.modal = Some(crate::state::StudioModal::Error(message));
        }
    }
}
