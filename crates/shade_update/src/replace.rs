use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::error::{Error, Result};

static COUNTER: AtomicU64 = AtomicU64::new(0);

fn files(root: &Path, relative: &Path, out: &mut Vec<PathBuf>) -> std::io::Result<()> {
    let folder = root.join(relative);
    if !folder.is_dir() {
        return Ok(());
    }
    for entry in fs::read_dir(&folder)? {
        let entry = entry?;
        let path = relative.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            files(root, &path, out)?;
        } else {
            out.push(path);
        }
    }
    Ok(())
}

pub(crate) fn list_files(root: &Path) -> Result<Vec<PathBuf>> {
    let mut out = Vec::new();
    files(root, Path::new(""), &mut out).map_err(|error| Error::new(format!("Could not read {}: {error}", root.display())))?;
    out.sort();
    Ok(out)
}

fn trash_name(trash: &Path, path: &Path) -> Result<PathBuf> {
    fs::create_dir_all(trash).map_err(|error| Error::new(format!("Could not create {}: {error}", trash.display())))?;
    let name = path.file_name().map(|name| name.to_string_lossy().to_string()).unwrap_or_default();
    Ok(trash.join(format!("{}-{}-{name}.old", crate::layout::now(), COUNTER.fetch_add(1, Ordering::Relaxed))))
}

pub(crate) fn move_aside(path: &Path, trash: &Path) -> Result<PathBuf> {
    let destination = trash_name(trash, path)?;
    fs::rename(path, &destination).map_err(|error| Error::new(format!("Could not move {} aside. Close any program using it and try again. ({error})", path.display())))?;
    Ok(destination)
}

struct Backup {
    path: PathBuf,
    moved: bool,
}

fn back_up(target: &Path, trash: &Path) -> Result<Backup> {
    let destination = trash_name(trash, target)?;
    #[cfg(unix)]
    if fs::symlink_metadata(target).is_ok_and(|metadata| metadata.is_file()) && fs::hard_link(target, &destination).is_ok() {
        return Ok(Backup { path: destination, moved: false });
    }
    fs::rename(target, &destination).map_err(|error| Error::new(format!("Could not replace {}. Close any program using it and try again. ({error})", target.display())))?;
    Ok(Backup { path: destination, moved: true })
}

enum Step {
    Placed { target: PathBuf, backup: Option<PathBuf> },
    Removed { target: PathBuf, backup: PathBuf },
}

pub struct Journal {
    steps: Vec<Step>,
    files: Vec<String>,
}

impl Journal {
    pub(crate) fn empty() -> Self {
        Self { steps: Vec::new(), files: Vec::new() }
    }

    pub fn files(&self) -> &[String] {
        &self.files
    }

    pub fn rollback(self) -> Result<()> {
        let mut failures = Vec::new();
        let restore = |backup: &Path, target: &Path| {
            if fs::symlink_metadata(target).is_ok_and(|metadata| metadata.is_dir()) {
                remove_empty_folders(target, Path::new(""));
            }
            if let Some(parent) = target.parent() {
                let _ = fs::create_dir_all(parent);
            }
            fs::rename(backup, target).map_err(|error| format!("{}: {error}", target.display()))
        };
        for step in self.steps.into_iter().rev() {
            let result = match step {
                Step::Placed { target, backup: Some(backup) } => {
                    let _ = fs::remove_file(&target);
                    restore(&backup, &target)
                }
                Step::Placed { target, backup: None } => fs::remove_file(&target).map_err(|error| format!("{}: {error}", target.display())),
                Step::Removed { target, backup } => restore(&backup, &target),
            };
            if let Err(failure) = result {
                failures.push(failure);
            }
        }
        if failures.is_empty() { Ok(()) } else { Err(Error::new(format!("Some files could not be put back: {}", failures.join("; ")))) }
    }
}

fn is_present(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok()
}

fn place(source: &Path, target: &Path, trash: &Path, journal: &mut Journal) -> Result<()> {
    if let Some(parent) = target.parent() {
        for ancestor in parent.ancestors() {
            match fs::symlink_metadata(ancestor) {
                Ok(metadata) if metadata.is_dir() => break,
                Ok(_) => {
                    let backup = move_aside(ancestor, trash)?;
                    journal.steps.push(Step::Removed { target: ancestor.to_path_buf(), backup });
                }
                Err(_) => {}
            }
        }
        fs::create_dir_all(parent).map_err(|error| Error::new(format!("Could not create {}: {error}", parent.display())))?;
    }
    let backup = if is_present(target) {
        if fs::symlink_metadata(target).is_ok_and(|metadata| metadata.is_dir()) {
            let backup = move_aside(target, trash)?;
            journal.steps.push(Step::Removed { target: target.to_path_buf(), backup });
            None
        } else {
            Some(back_up(target, trash)?)
        }
    } else {
        None
    };
    if let Err(error) = fs::rename(source, target) {
        if let Some(backup) = backup.as_ref().filter(|backup| backup.moved) {
            let _ = fs::rename(&backup.path, target);
        }
        return Err(Error::new(format!("Could not move {} into place: {error}", target.display())));
    }
    journal.steps.push(Step::Placed { target: target.to_path_buf(), backup: backup.map(|backup| backup.path) });
    Ok(())
}

fn replace_inner(new_root: &Path, target_root: &Path, trash: &Path, journal: &mut Journal) -> Result<()> {
    let incoming = list_files(new_root)?;
    fs::create_dir_all(target_root).map_err(|error| Error::new(format!("Could not create {}: {error}", target_root.display())))?;
    for relative in &incoming {
        place(&new_root.join(relative), &target_root.join(relative), trash, journal)?;
        journal.files.push(relative.to_string_lossy().replace('\\', "/"));
    }
    let keep: HashSet<&PathBuf> = incoming.iter().collect();
    for relative in list_files(target_root)? {
        if !keep.contains(&relative) {
            let target = target_root.join(&relative);
            let backup = move_aside(&target, trash)?;
            journal.steps.push(Step::Removed { target, backup });
        }
    }
    Ok(())
}

fn remove_empty_folders(folder: &Path, keep: &Path) {
    let Ok(entries) = fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            remove_empty_folders(&entry.path(), keep);
        }
    }
    if folder != keep {
        let _ = fs::remove_dir(folder);
    }
}

pub fn replace_tree(new_root: &Path, target_root: &Path, trash: &Path) -> Result<Journal> {
    let mut journal = Journal { steps: Vec::new(), files: Vec::new() };
    if let Err(error) = replace_inner(new_root, target_root, trash, &mut journal) {
        return Err(match journal.rollback() {
            Ok(()) => Error::new(format!("{error} The previous files were restored.")),
            Err(rollback) => Error::new(format!("{error} {rollback}")),
        });
    }
    remove_empty_folders(target_root, target_root);
    Ok(journal)
}

pub(crate) fn replace_file(source: &Path, target: &Path, trash: &Path) -> Result<Journal> {
    let mut journal = Journal::empty();
    if let Err(error) = place(source, target, trash, &mut journal) {
        return Err(match journal.rollback() {
            Ok(()) => Error::new(format!("{error} The previous file was restored.")),
            Err(rollback) => Error::new(format!("{error} {rollback}")),
        });
    }
    journal.files.push(target.file_name().map(|name| name.to_string_lossy().to_string()).unwrap_or_default());
    Ok(journal)
}

pub(crate) fn take_file(target: &Path, trash: &Path) -> Result<Journal> {
    let mut journal = Journal::empty();
    if is_present(target) {
        let backup = move_aside(target, trash)?;
        journal.steps.push(Step::Removed { target: target.to_path_buf(), backup });
    }
    Ok(journal)
}

pub(crate) fn remove_tree(path: &Path) -> Result<()> {
    if fs::symlink_metadata(path).is_err() {
        return Ok(());
    }
    if fs::remove_dir_all(path).is_ok() {
        return Ok(());
    }
    let parked = std::env::temp_dir().join(format!("shade-removed-{}-{}", crate::layout::now(), COUNTER.fetch_add(1, Ordering::Relaxed)));
    for relative in list_files(path).unwrap_or_default() {
        let file = path.join(&relative);
        if fs::remove_file(&file).is_err() {
            let _ = fs::create_dir_all(&parked);
            let name = relative.file_name().map(|name| name.to_string_lossy().to_string()).unwrap_or_default();
            let _ = fs::rename(&file, parked.join(format!("{}-{name}", COUNTER.fetch_add(1, Ordering::Relaxed))));
        }
    }
    fs::remove_dir_all(path).map_err(|error| Error::new(format!("Could not remove {}. Close Shade Studio and anything else using it, then try again. ({error})", path.display())))
}
