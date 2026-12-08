use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use crate::checksum;
use crate::error::{Error, Result};
use crate::github::{self, Asset, Release, Repository};
use crate::install::{Event, InstallOptions, Stage, format_size};
use crate::layout::{self, InstallDir, SAR};
use crate::platform::Platform;
use crate::shortcuts::ShortcutDirs;

pub const DESCRIPTION: &str = "the shade-sar command, which builds .sar mod archives from a folder";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SarChange {
    Installed { version: String, previous: Option<String> },
    Kept { version: String },
    Unavailable,
    Removed,
}

#[derive(Clone, Debug, Default)]
pub struct SarOutcome {
    pub version: String,
    pub previous: Option<String>,
    pub path: PathBuf,
    pub notes: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Exposed {
    pub added: Vec<PathBuf>,
    pub notes: Vec<String>,
}

fn check_cancel(cancel: &AtomicBool) -> Result<()> {
    if cancel.load(Ordering::Relaxed) { Err(Error::Cancelled) } else { Ok(()) }
}

pub fn missing_message(release: &Release, platform: Platform) -> String {
    format!("The Shade {} release has no shade-sar download ({}).", release.version, platform.sar_asset())
}

pub(crate) fn download(install: &InstallDir, platform: Platform, release: &Release, asset: &Asset, report: &mut dyn FnMut(Event), cancel: &AtomicBool) -> Result<PathBuf> {
    report(Event::Stage(Stage::Downloading, String::from("Reading the release checksums for shade-sar")));
    let expected = crate::install::expected_checksum(release, asset)?;
    let staging = install.staging().join("sar");
    crate::replace::remove_tree(&staging)?;
    fs::create_dir_all(&staging).map_err(|error| Error::new(format!("Could not create {}: {error}", staging.display())))?;
    let file = staging.join(&asset.name);
    report(Event::Stage(Stage::Downloading, format!("Downloading {} ({})", asset.name, format_size(asset.size))));
    let size = (asset.size > 0).then_some(asset.size);
    let actual = crate::http::download(&asset.url, &file, &mut |done, total| report(Event::Progress { done, total: total.or(size) }), cancel)?;
    report(Event::Stage(Stage::Verifying, format!("Checking the SHA-256 of {}", asset.name)));
    if let Err(error) = checksum::verify(&asset.name, &actual, &expected) {
        let _ = fs::remove_file(&file);
        return Err(error);
    }
    report(Event::Note(format!("{} matches the SHA-256 in {} ({}...).", asset.name, github::CHECKSUMS, &expected[..16])));
    check_cancel(cancel)?;
    let ready = staging.join(platform.executable(SAR));
    fs::rename(&file, &ready).map_err(|error| Error::new(format!("Could not prepare {}: {error}", ready.display())))?;
    mark_executable(&ready)?;
    Ok(ready)
}

pub(crate) fn copy_current(install: &InstallDir, platform: Platform) -> Result<PathBuf> {
    let staging = install.staging().join("sar");
    fs::create_dir_all(&staging).map_err(|error| Error::new(format!("Could not create {}: {error}", staging.display())))?;
    let copy = staging.join(platform.executable(SAR));
    fs::copy(install.sar(), &copy).map_err(|error| Error::new(format!("Could not keep {}: {error}", install.sar().display())))?;
    mark_executable(&copy)?;
    Ok(copy)
}

fn mark_executable(path: &Path) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).map_err(|error| Error::new(format!("Could not mark {} executable: {error}", path.display())))?;
    }
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}

#[cfg(unix)]
fn on_path(folder: &Path) -> bool {
    std::env::var_os("PATH").is_some_and(|path| std::env::split_paths(&path).any(|entry| entry == folder))
}

pub fn link_points_here(link: &Path, install: &InstallDir) -> bool {
    fs::read_link(link).is_ok_and(|target| target == install.sar())
}

pub fn expose(install: &InstallDir, dirs: &ShortcutDirs) -> Exposed {
    let mut exposed = Exposed::default();
    let sar = install.sar();
    if let Some(link) = dirs.sar_link() {
        expose_link(&link, install, &mut exposed);
    }
    match dirs.user_path.add(&install.sar_folder()) {
        Ok(true) => {
            exposed.added.push(install.sar_folder());
            exposed.notes.push(format!("Added {} to your user PATH. Open a new terminal to use the shade-sar command.", install.sar_folder().display()));
        }
        Ok(false) => {}
        Err(error) => exposed.notes.push(format!("Could not add {} to your user PATH ({error}). Add it yourself, or run {} directly.", install.sar_folder().display(), sar.display())),
    }
    exposed
}

#[cfg(unix)]
fn expose_link(link: &Path, install: &InstallDir, exposed: &mut Exposed) {
    let sar = install.sar();
    if link_points_here(link, install) {
        return;
    }
    if fs::symlink_metadata(link).is_ok() && fs::read_link(link).is_err() {
        exposed.notes.push(format!("{} already exists and isn't a link, so the shade-sar command was not added. Run {} directly.", link.display(), sar.display()));
        return;
    }
    let _ = fs::remove_file(link);
    let linked = link.parent().map_or(Ok(()), fs::create_dir_all).and_then(|()| std::os::unix::fs::symlink(&sar, link));
    match linked {
        Ok(()) => {
            exposed.added.push(link.to_path_buf());
            exposed.notes.push(format!("Added the shade-sar command ({}). Open a new terminal to use it.", link.display()));
            if let Some(folder) = link.parent()
                && !on_path(folder)
            {
                exposed.notes.push(format!("{} is not on your PATH, so add it there to run shade-sar by name.", folder.display()));
            }
        }
        Err(error) => exposed.notes.push(format!("Could not add {}: {error}", link.display())),
    }
}

#[cfg(not(unix))]
fn expose_link(_link: &Path, _install: &InstallDir, _exposed: &mut Exposed) {}

pub fn hide(install: &InstallDir, dirs: &ShortcutDirs) -> Exposed {
    let mut hidden = Exposed::default();
    if let Some(link) = dirs.sar_link()
        && link_points_here(&link, install)
    {
        match fs::remove_file(&link) {
            Ok(()) => hidden.added.push(link),
            Err(error) => hidden.notes.push(format!("Could not remove {}: {error}", link.display())),
        }
    }
    if dirs.user_path.is_active() {
        match dirs.user_path.remove(&install.sar_folder()) {
            Ok(true) => {
                hidden.added.push(install.sar_folder());
                hidden.notes.push(format!("Removed {} from your user PATH.", install.sar_folder().display()));
            }
            Ok(false) => {}
            Err(error) => hidden.notes.push(format!("Could not remove {} from your user PATH: {error}", install.sar_folder().display())),
        }
    }
    hidden
}

pub fn install(options: &InstallOptions, release: &Release, report: &mut dyn FnMut(Event), cancel: &AtomicBool) -> Result<SarOutcome> {
    let install = &options.install;
    let asset = release.sar(options.platform).ok_or_else(|| Error::new(missing_message(release, options.platform)))?;
    report(Event::Stage(Stage::Preparing, format!("Preparing {}", install.root.display())));
    layout::ensure_writable(&install.root)?;
    install.clean_leftovers();
    let mut record = install.current_record();
    let previous = record.sar.then(|| record.sar_version.clone());
    let staged = download(install, options.platform, release, asset, report, cancel).inspect_err(|_| install.clean_staging())?;
    check_cancel(cancel).inspect_err(|_| install.clean_staging())?;
    report(Event::Stage(Stage::Replacing, format!("Putting shade-sar in {}", install.sar_folder().display())));
    let journal = crate::replace::replace_file(&staged, &install.sar(), &install.trash()).inspect_err(|_| install.clean_staging())?;
    record.sar = true;
    record.sar_version = release.version.clone();
    report(Event::Stage(Stage::Finishing, String::from("Recording the installed version")));
    if let Err(error) = install.write_record(&record) {
        let message = format!("Could not write {}: {error}", install.record_file().display());
        install.clean_staging();
        return Err(match journal.rollback() {
            Ok(()) => Error::new(format!("{message}. The previous shade-sar was restored.")),
            Err(rollback) => Error::new(format!("{message}. {rollback}")),
        });
    }
    install.clean_leftovers();
    let exposed = expose(install, &options.commands);
    for note in &exposed.notes {
        report(Event::Note(note.clone()));
    }
    report(Event::Note(format!("shade-sar {} is installed in {}.", release.version, install.sar().display())));
    Ok(SarOutcome { version: release.version.clone(), previous, path: install.sar(), notes: exposed.notes })
}

pub fn target_release(install: &InstallDir, repository: &Repository, latest: Option<&Release>) -> Result<(Release, Option<String>)> {
    let platform = Platform::current();
    let fetch_latest = || -> Result<Release> {
        match latest {
            Some(latest) => Ok(latest.clone()),
            None => github::fetch_latest(repository),
        }
    };
    let engine = install.components().studio.filter(|version| !version.is_empty());
    let Some(engine) = engine else {
        let latest = fetch_latest()?;
        if latest.sar(platform).is_none() {
            return Err(Error::new(missing_message(&latest, platform)));
        }
        return Ok((latest, None));
    };
    let pinned = match latest {
        Some(latest) if crate::version::same(&latest.version, &engine) => Ok(latest.clone()),
        _ => github::fetch_tag(repository, &format!("v{}", crate::version::normalize(&engine))),
    };
    let reason = match pinned {
        Ok(release) if release.sar(platform).is_some() => return Ok((release, None)),
        Ok(_) => format!("The Shade {engine} release has no shade-sar download"),
        Err(error) => format!("The Shade {engine} release could not be read ({error})"),
    };
    let latest = fetch_latest()?;
    if latest.sar(platform).is_none() {
        return Err(Error::new(format!("{reason}, and neither does the latest release ({}).", latest.version)));
    }
    Ok((latest.clone(), Some(format!("{reason}, so shade-sar comes from the latest release ({}).", latest.version))))
}

pub fn remove(install: &InstallDir, dirs: &ShortcutDirs, report: &mut dyn FnMut(Event)) -> Result<Vec<PathBuf>> {
    let mut record = install.current_record();
    if !record.sar && !install.sar().is_file() {
        return Err(Error::new(format!("shade-sar isn't installed in {}.", install.root.display())));
    }
    report(Event::Stage(Stage::Removing, String::from("Removing the shade-sar command")));
    let hidden = hide(install, dirs);
    for note in &hidden.notes {
        report(Event::Note(note.clone()));
    }
    let mut removed = hidden.added;
    report(Event::Stage(Stage::Removing, format!("Removing {}", install.sar().display())));
    let journal = crate::replace::take_file(&install.sar(), &install.trash())?;
    removed.push(install.sar());
    record.clear_sar();
    if !record.has_studio() {
        removed.extend(crate::install::remove_install_files(install)?);
        crate::install::forget_root(install);
        return Ok(removed);
    }
    if let Err(error) = install.write_record(&record) {
        let message = format!("Could not write {}: {error}", install.record_file().display());
        return Err(match journal.rollback() {
            Ok(()) => Error::new(format!("{message}. shade-sar was put back.")),
            Err(rollback) => Error::new(format!("{message}. {rollback}")),
        });
    }
    if install.cli() == install.sar_folder() {
        let _ = fs::remove_dir(install.cli());
    }
    install.clean_leftovers();
    Ok(removed)
}
