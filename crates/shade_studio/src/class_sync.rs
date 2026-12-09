use std::path::{Path, PathBuf};

use bevy_egui::egui;
use shade_core::custom::{self, Built, Diagnostic, Severity};
use shade_core::tasks::spawn_blocking;

use crate::state::StudioEvent;
use crate::ui::StudioContext;

const INTERVAL: f32 = 1.5;
const ICON_SIDE: u32 = 64;

#[derive(Default)]
pub struct ClassSync {
    timer: f32,
    scanning: bool,
    fingerprint: Option<u64>,
}

impl ClassSync {
    pub fn rescan_now(&mut self) {
        self.timer = 0.0;
    }
}

pub struct ClassScan {
    fingerprint: u64,
    built: Option<Built>,
    files: Vec<String>,
}

pub type ClassIcons = Vec<(String, Option<egui::ColorImage>)>;

pub fn tick(context: &mut StudioContext, delta: f32) {
    if context.state.is_playing() {
        return;
    }
    let sync = &mut context.state.class_sync;
    sync.timer -= delta;
    if sync.timer > 0.0 || sync.scanning {
        return;
    }
    sync.timer = INTERVAL;
    sync.scanning = true;
    let known = sync.fingerprint;
    let root = context.state.project.root().to_path_buf();
    let sender = context.state.emitter();
    spawn_blocking(move || {
        let fingerprint = custom::fingerprint(&root);
        let built = (known.is_some() && known != Some(fingerprint)).then(|| custom::build(custom::read_sources(&root)));
        let files = if built.is_some() { custom::class_files(&root) } else { Vec::new() };
        let _ = sender.send(StudioEvent::ClassesScanned(ClassScan { fingerprint, built, files }));
    });
}

pub fn apply(context: &mut StudioContext, scan: ClassScan) {
    context.state.class_sync.scanning = false;
    let first = context.state.class_sync.fingerprint.is_none();
    let Some(built) = scan.built else {
        context.state.class_sync.fingerprint = Some(scan.fingerprint);
        if first {
            load_icons(context);
        }
        return;
    };
    if context.state.is_playing() {
        return;
    }
    context.state.class_sync.fingerprint = Some(scan.fingerprint);
    let previous = custom::current();
    let deleted = deleted_classes(&previous.classes.iter().map(|class| (class.name.to_string(), class.class_path.clone())).collect::<Vec<_>>(), &scan.files);
    let orphans: Vec<(String, String, String)> = previous
        .classes
        .iter()
        .filter(|class| scan.files.contains(&class.class_path))
        .filter_map(|class| {
            let parent = class.parent?;
            let (_, path) = deleted.iter().find(|(name, _)| name == parent)?;
            Some((class.name.to_string(), class.class_path.clone(), format!("{parent} ({path})")))
        })
        .collect();
    let count = built.classes.len();
    let diagnostics = custom::install(built);
    adopt_custom_services(context);
    shade_core::instance::game::ensure_scene_services(&context.state.edit_game, None);
    shade_core::instance::game::ensure_shared_services(&context.state.shared_tree);
    shade_core::instance::game::ensure_server_services(&context.state.server_tree);
    shade_core::instance::game::ensure_custom_services(&context.state.custom_tree);
    if !deleted.is_empty() {
        remove_deleted(context, &deleted);
    }
    for (child, path, parent) in &orphans {
        context.output.error(format!("{path}: {child} inherits {parent}, whose class file was deleted; change or remove its `inherits` line"));
    }
    let errors = diagnostics.iter().filter(|diagnostic| diagnostic.severity == Severity::Error).count();
    context.state.status = match errors {
        0 => format!("Reloaded {count} custom class{}", if count == 1 { "" } else { "es" }),
        _ => format!("Reloaded {count} custom class{}, {errors} error(s) in the Output", if count == 1 { "" } else { "es" }),
    };
    shade_core::typedefs::write_in_background(context.state.project.root().to_path_buf());
    context.state.refresh_assets();
    load_icons(context);
}

fn deleted_classes(previous: &[(String, String)], files: &[String]) -> Vec<(String, String)> {
    let file_name = |name: &str| format!("{name}.{}", custom::CLASS_EXTENSION);
    previous
        .iter()
        .filter(|(name, path)| !files.contains(path) && !files.iter().any(|file| file.rsplit('/').next() == Some(file_name(name).as_str())))
        .cloned()
        .collect()
}

fn adopt_custom_services(context: &mut StudioContext) {
    let others = [context.state.shared_tree.clone(), context.state.server_tree.clone(), context.state.edit_game.clone()];
    let edits = settle_into_custom(context, &others);
    if !edits.is_empty() {
        crate::ui::record_group(context, "move services into the Custom panel", edits);
        context.state.mark_dirty();
    }
}

pub fn settle_into_custom(context: &mut StudioContext, others: &[shade_core::instance::Instance]) -> Vec<crate::history::Edit> {
    let moves = shade_core::instance::game::settle_custom_services(&context.state.custom_tree, others);
    for line in shade_core::instance::game::describe_settled(&moves) {
        context.output.info(line);
    }
    let mut edits = Vec::new();
    for moved in moves {
        if !moved.adopted {
            let tree = context.state.script_tree(&moved.from);
            context.state.script_trees.insert(moved.instance.ptr_id(), tree);
            context.state.detach_script_files(&moved.instance);
        }
        edits.push(crate::history::Edit::parent(&moved.instance, Some(moved.from), moved.index));
    }
    edits
}

fn doomed_instances(trees: &[shade_core::instance::Instance], custom: &shade_core::instance::Instance, names: &[&str]) -> Vec<shade_core::instance::Instance> {
    let doomed: Vec<shade_core::instance::Instance> = trees
        .iter()
        .flat_map(|root| root.descendants())
        .filter(|instance| names.contains(&instance.class_name()))
        .collect();
    doomed
        .iter()
        .filter(|instance| !instance.ancestors().any(|ancestor| doomed.contains(&ancestor)))
        .filter(|instance| !instance.is_identity_locked() || (instance.is_service() && instance.parent().as_ref() == Some(custom)))
        .filter(|instance| instance.parent().is_some())
        .cloned()
        .collect()
}

fn detach(instance: &shade_core::instance::Instance) -> Option<crate::history::Edit> {
    let parent = instance.parent();
    let index = instance.child_index();
    let detached = if instance.is_service() { instance.move_service(None, None) } else { instance.set_parent(None) };
    detached.ok().map(|_| crate::history::Edit::parent(instance, parent, index))
}

fn remove_deleted(context: &mut StudioContext, deleted: &[(String, String)]) {
    let names: Vec<&str> = deleted.iter().map(|(name, _)| name.as_str()).collect();
    let doomed = doomed_instances(&context.state.trees(), &context.state.custom_tree, &names);
    let mut edits = Vec::new();
    for instance in &doomed {
        context.state.remember_script_tree(instance);
        if let Some(edit) = detach(instance) {
            context.state.detach_script_files(instance);
            edits.push(edit);
        }
    }
    for (name, path) in deleted {
        let removed = edits.iter().filter(|edit| matches!(edit, crate::history::Edit::Parent { instance, .. } if instance.class_name() == name)).count();
        context.output.warn(format!("{path} was deleted: removed {removed} {name} instance(s) from the open trees (Ctrl+Z restores them)"));
    }
    if !edits.is_empty() {
        crate::ui::record_group(context, "delete class instances", edits);
        let remaining = context.state.selected_instances();
        context.state.select_many(remaining, false);
        context.state.mark_dirty();
    }
}

pub fn extension_icon_path(declared: &str, engine_root: &Path) -> PathBuf {
    let path = PathBuf::from(declared);
    if path.is_file() {
        return path;
    }
    let normalized = declared.replace('\\', "/");
    match normalized.rfind("/crates/") {
        Some(index) => engine_root.join(&normalized[index + 1..]),
        None => path,
    }
}

pub fn load_icons(context: &mut StudioContext) {
    let root = context.state.project.root().to_path_buf();
    let engine_root = context.settings.engine_root();
    let mut icons: Vec<(String, PathBuf)> = shade_core::extension::class_icons()
        .into_iter()
        .map(|(class, path)| (class.to_string(), extension_icon_path(path, &engine_root)))
        .collect();
    icons.extend(custom::current().classes.iter().filter_map(|class| class.icon_path.as_ref().map(|path| (class.name.to_string(), root.join(path)))));
    let sender = context.state.emitter();
    spawn_blocking(move || {
        let images: ClassIcons = icons
            .into_iter()
            .map(|(name, path)| {
                let image = rasterize(&path);
                if let Err(message) = &image {
                    let relative = path.strip_prefix(&root).unwrap_or(&path).to_string_lossy().replace('\\', "/");
                    custom::report(Diagnostic::warning(&relative, 1, format!("could not draw the class icon: {message}")));
                }
                (name, image.ok())
            })
            .collect();
        let _ = sender.send(StudioEvent::ClassIcons(images));
    });
}

pub fn rasterize(path: &Path) -> Result<egui::ColorImage, String> {
    let data = std::fs::read(path).map_err(|error| error.to_string())?;
    let tree = resvg::usvg::Tree::from_data(&data, &resvg::usvg::Options::default()).map_err(|error| error.to_string())?;
    let size = tree.size();
    let longest = size.width().max(size.height()).max(1.0);
    let scale = ICON_SIDE as f32 / longest;
    let offset_x = (ICON_SIDE as f32 - size.width() * scale) / 2.0;
    let offset_y = (ICON_SIDE as f32 - size.height() * scale) / 2.0;
    let mut pixmap = resvg::tiny_skia::Pixmap::new(ICON_SIDE, ICON_SIDE).ok_or_else(|| String::from("could not allocate the icon"))?;
    resvg::render(&tree, resvg::tiny_skia::Transform::from_scale(scale, scale).post_translate(offset_x, offset_y), &mut pixmap.as_mut());
    Ok(egui::ColorImage::from_rgba_premultiplied([ICON_SIDE as usize, ICON_SIDE as usize], pixmap.data()))
}

#[cfg(test)]
pub(crate) static CUSTOM_CLASSES: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(test)]
pub(crate) fn install_classes(declarations: &[(&str, &str)]) {
    let classes = declarations
        .iter()
        .map(|(name, text)| custom::ClassSource {
            name: name.to_string(),
            class_path: format!("classes/{name}.{}", custom::CLASS_EXTENSION),
            declaration: Ok(text.to_string()),
            unit_path: format!("classes/{name}/{}", custom::UNIT_FILE),
            unit: None,
            icon_path: None,
        })
        .collect::<Vec<_>>();
    custom::install(custom::build(custom::Sources::from(classes)));
}

#[cfg(test)]
mod tests {
    use super::*;
    use shade_core::instance::{CustomReach, Instance, ServiceScope, Variant, game};

    #[test]
    fn custom_panel_services_survive_updates_and_leave_only_with_their_class_file() {
        let _classes = CUSTOM_CLASSES.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        install_classes(&[("StudioRoster", "class StudioRoster\nservice custom\nproperty Size: number = 1\n")]);
        let custom = game::new_custom_tree();
        let roster = game::get_service(&custom, "StudioRoster").unwrap();
        roster.set_property("Size", Variant::Number(5.0)).unwrap();
        let teams = Instance::new("Folder").unwrap();
        teams.set_name("Teams").unwrap();
        teams.set_parent(Some(&roster)).unwrap();
        let part = Instance::new("Part").unwrap();
        part.set_parent(Some(&teams)).unwrap();
        let path = String::from("classes/StudioRoster.class");
        let previous = [(String::from("StudioRoster"), path.clone())];
        let intact = |scope: ServiceScope| {
            assert_eq!(custom.children(), [roster.clone()]);
            assert_eq!(roster.class().meta.scope, scope);
            assert_eq!(roster.get_property("Size").unwrap(), Variant::Number(5.0));
            assert_eq!(part.parent().as_ref(), Some(&teams));
            assert_eq!(teams.parent().as_ref(), Some(&roster));
        };

        install_classes(&[("StudioRoster", "class StudioRoster\nservice custom server\nproperty Size: number = 1\nproperty Label: string\n")]);
        game::ensure_custom_services(&custom);
        intact(ServiceScope::Custom(CustomReach::Server));
        assert!(roster.get_property("Label").is_ok(), "a changed class migrates the instance in place");
        assert!(deleted_classes(&previous, std::slice::from_ref(&path)).is_empty());

        install_classes(&[("StudioRoster", "class StudioRoster\nservice custom server\nproperty Size: nonsense\n")]);
        game::ensure_custom_services(&custom);
        intact(ServiceScope::Custom(CustomReach::Server));
        assert!(deleted_classes(&previous, std::slice::from_ref(&path)).is_empty(), "a class file with an error is not deleted");
        assert!(deleted_classes(&previous, &[String::from("classes/People/StudioRoster.class")]).is_empty(), "a class file moved to another folder is not deleted");

        let deleted = deleted_classes(&previous, &[]);
        assert_eq!(deleted, previous);
        install_classes(&[]);
        let scene = game::new_scene_game(None);
        let trees = [scene, game::new_shared_tree(), game::new_server_game(), custom.clone()];
        let doomed = doomed_instances(&trees, &custom, &["StudioRoster"]);
        assert_eq!(doomed, [roster.clone()]);
        let edit = detach(&roster).expect("the service leaves the Custom tree");
        assert!(custom.children().is_empty() && roster.parent().is_none());
        assert_eq!(part.parent().as_ref(), Some(&teams), "children go with the service");
        let mut history = crate::history::History::default();
        history.record(crate::history::Edit::Group { label: String::from("delete class instances"), edits: vec![edit] });
        let (undone, attached) = history.undo().unwrap();
        assert!(undone.is_ok(), "{undone:?}");
        assert_eq!(attached.len(), 1);
        assert_eq!(roster.parent().as_ref(), Some(&custom));
        assert_eq!(teams.parent().as_ref(), Some(&roster));
        let (redone, _) = history.redo().unwrap();
        assert!(redone.is_ok(), "{redone:?}");
        assert!(custom.children().is_empty());
    }

    #[test]
    fn extension_icons_fall_back_to_the_engine_source() {
        let folder = std::env::temp_dir().join(format!("shade-extension-icon-{}", std::process::id()));
        let icon = folder.join("crates/shade_radar/icons/Radar.svg");
        std::fs::create_dir_all(icon.parent().unwrap()).unwrap();
        std::fs::write(&icon, "<svg/>").unwrap();
        assert_eq!(extension_icon_path(&icon.to_string_lossy(), Path::new("/elsewhere")), icon);
        assert_eq!(extension_icon_path("/build/machine/shade/crates/shade_radar/icons/Radar.svg", &folder), icon);
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn rasterizes_svg_icons_to_square_images() {
        let folder = std::env::temp_dir().join(format!("shade-class-icon-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("icon.svg");
        std::fs::write(&path, r##"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="10"><rect width="20" height="10" fill="#ff0000"/></svg>"##).unwrap();
        let image = rasterize(&path).unwrap();
        assert_eq!(image.size, [64, 64]);
        let center = image.pixels[32 * 64 + 32];
        assert_eq!((center.r(), center.g(), center.b(), center.a()), (255, 0, 0, 255));
        assert_eq!(image.pixels[2 * 64 + 32].a(), 0, "the wide icon is letterboxed");
        std::fs::write(&path, "not svg").unwrap();
        assert!(rasterize(&path).is_err());
        let _ = std::fs::remove_dir_all(&folder);
    }
}
