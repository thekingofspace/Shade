mod luau;
mod model;
mod nav;
mod notes;
mod pages;
mod site;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use notes::{Notes, Section};

fn write_if_changed(path: &Path, contents: &str) -> std::io::Result<bool> {
    if std::fs::read_to_string(path).ok().as_deref() == Some(contents) {
        return Ok(false);
    }
    std::fs::write(path, contents)?;
    Ok(true)
}

fn check_notes(world: &model::World, notes: &HashMap<&'static str, Notes>, directory: &Path) -> Vec<String> {
    let mut warnings = Vec::new();
    if let Ok(entries) = std::fs::read_dir(directory) {
        let mut names: Vec<String> = entries
            .flatten()
            .filter_map(|entry| entry.path().file_stem().map(|stem| stem.to_string_lossy().into_owned()).filter(|_| entry.path().extension().is_some_and(|extension| extension == "md")))
            .collect();
        names.sort();
        for name in names {
            if !world.contains(&name) {
                warnings.push(format!("class-notes/{name}.md: there is no class called {name}"));
            }
        }
    }
    for info in &world.classes {
        let Some(class_notes) = notes.get(info.name()) else { continue };
        for member in &class_notes.members {
            let exists = match member.section {
                Section::Properties => info.properties.iter().any(|property| property.descriptor.name == member.name) || info.fields.iter().any(|field| field.name == member.name),
                Section::Methods => info.methods.iter().any(|method| method.name == member.name),
                Section::Events => info.events.iter().any(|event| event.name == member.name),
            };
            if !exists {
                warnings.push(format!("class-notes/{}.md: {} has no own {} member called {}", info.name(), info.name(), member.section.title().to_lowercase(), member.name));
            }
        }
    }
    warnings
}

fn run(docs: &Path) -> Result<(), String> {
    let pages_dir = docs.join("pages");
    let notes_dir = docs.join("class-notes");
    let out_dir = pages_dir.join(site::CLASSES_DIR);
    std::fs::create_dir_all(&out_dir).map_err(|error| format!("could not create {}: {error}", out_dir.display()))?;
    let world = model::build();
    let site = site::Site::load(&pages_dir);
    let notes: HashMap<&'static str, Notes> = world.classes.iter().filter_map(|info| notes::load(&notes_dir, info.name()).map(|loaded| (info.name(), loaded))).collect();
    let renderer = pages::Renderer { world: &world, site: &site, notes: &notes };
    let mut changed = 0;
    let mut expected: HashSet<String> = HashSet::new();
    let mut outputs: Vec<(String, String)> = world.classes.iter().map(|info| (format!("{}.md", info.name()), renderer.class_page(info))).collect();
    outputs.push((String::from("index.md"), renderer.index_page()));
    for (file, contents) in &outputs {
        expected.insert(file.clone());
        if write_if_changed(&out_dir.join(file), contents).map_err(|error| format!("could not write {file}: {error}"))? {
            changed += 1;
        }
    }
    let mut removed = Vec::new();
    if let Ok(entries) = std::fs::read_dir(&out_dir) {
        for entry in entries.flatten() {
            let file = entry.file_name().to_string_lossy().into_owned();
            if file.ends_with(".md") && !expected.contains(&file) {
                std::fs::remove_file(entry.path()).map_err(|error| format!("could not remove {file}: {error}"))?;
                removed.push(file);
            }
        }
    }
    let nav_pages = vec![(format!("{}/index", site::CLASSES_DIR), String::from("Class index"))];
    let nav_groups: Vec<(String, Vec<(String, String)>)> = model::GROUPS
        .iter()
        .map(|group| {
            let pages: Vec<(String, String)> = world
                .classes
                .iter()
                .filter(|info| info.group == *group)
                .map(|info| (format!("{}/{}", site::CLASSES_DIR, info.name()), info.name().to_string()))
                .collect();
            (group.to_string(), pages)
        })
        .filter(|(_, pages)| !pages.is_empty())
        .collect();
    let nav_changed = nav::update(&pages_dir.join("nav.json"), &nav_pages, &nav_groups)?;
    let mut scopes = serde_json::to_string_pretty(&world.service_scopes()).map_err(|error| error.to_string())?;
    scopes.push('\n');
    if write_if_changed(&pages_dir.join("scopes.json"), &scopes).map_err(|error| format!("could not write scopes.json: {error}"))? {
        println!("scopes.json updated");
    }
    for warning in check_notes(&world, &notes, &notes_dir) {
        eprintln!("warning: {warning}");
    }
    let without: Vec<&str> = world.classes.iter().map(|info| info.name()).filter(|name| !notes.contains_key(name)).collect();
    println!("{} classes, {} pages written or updated, {} removed{}", world.classes.len(), changed, removed.len(), if nav_changed { ", nav.json updated" } else { "" });
    for file in removed {
        println!("removed {file}");
    }
    println!("{} classes have notes in {}", notes.len(), notes_dir.display());
    if !without.is_empty() {
        println!("{} classes have no notes: {}", without.len(), without.join(", "));
    }
    Ok(())
}

fn main() {
    shade_extensions::install_headless();
    let docs = std::env::args().nth(1).map(PathBuf::from).unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs"));
    let docs = docs.canonicalize().unwrap_or(docs);
    if let Err(error) = run(&docs) {
        eprintln!("error: {error}");
        std::process::exit(1);
    }
}
