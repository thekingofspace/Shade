use std::path::Path;

use shade_core::instance::Instance;
use shade_core::project::Project;

use crate::roblox::{Note, NoteKind};
use crate::state::StudioEvent;
use crate::ui::StudioContext;

pub fn export_file(project: &Project, folder: &Instance, path: &Path) -> Result<(String, Vec<Note>), String> {
    if folder.class_name() != "SarFolder" {
        return Err(format!("{} is a {}; only a SarFolder can be exported as a SAR", folder.full_name(), folder.class_name()));
    }
    let assets = project.assets_dir();
    let read_script = |relative: &str| std::fs::read_to_string(project.resolve(relative)).ok();
    let read_asset = |relative: &str| shade_core::pack::read(&assets.join(relative)).ok();
    let exported = shade_core::sar::export(folder, &read_script, &read_asset)?;
    if let Some(parent) = path.parent().filter(|parent| !parent.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent).map_err(|error| format!("could not create {}: {error}", parent.display()))?;
    }
    shade_core::project::write_atomic(path, &exported.bytes).map_err(|error| format!("could not write {}: {error}", path.display()))?;
    let mut notes: Vec<Note> = exported
        .missing
        .iter()
        .map(|missing| Note { kind: NoteKind::Emptied, path: missing.clone(), message: String::from("the file was not found and isn't in the SAR") })
        .collect();
    notes.extend(exported.warnings.iter().map(|warning| Note { kind: NoteKind::Warning, path: folder.name(), message: warning.clone() }));
    let manifest = &exported.manifest;
    let summary = format!(
        "Exported {}{} as a SAR: {} instance(s), {} script(s) and {} asset file(s) to {} ({:.1} KB).",
        manifest.name,
        if manifest.version.is_empty() { String::new() } else { format!(" {}", manifest.version) },
        exported.instances,
        exported.scripts,
        exported.assets,
        path.display(),
        exported.bytes.len() as f64 / 1024.0
    );
    Ok((summary, notes))
}

pub fn begin_export(context: &mut StudioContext, folder: Instance) {
    if folder.class_name() != "SarFolder" {
        context.state.status = String::from("Only a SarFolder can be exported as a SAR");
        return;
    }
    let sender = context.state.emitter();
    let project = context.state.project.clone();
    let name = shade_core::sar::file_name(&folder.name());
    std::thread::spawn(move || {
        let directory = project.root().join(shade_core::sar::DEFAULT_FOLDER);
        let mut dialog = rfd::FileDialog::new().set_title("Export the mod as a SAR").add_filter("Shade mod archive", &[shade_core::sar::EXTENSION]).set_file_name(name);
        dialog = dialog.set_directory(if directory.is_dir() { directory } else { project.root().to_path_buf() });
        let Some(path) = dialog.save_file() else {
            return;
        };
        let _ = sender.send(StudioEvent::RobloxExported(export_file(&project, &folder, &path)));
    });
}
