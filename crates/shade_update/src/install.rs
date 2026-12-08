use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use crate::archive::{self, ArchiveKind};
use crate::checksum;
use crate::error::{Error, Result};
use crate::github::{Asset, Release, Repository};
use crate::layout::{self, InstallDir, STUDIO};
use crate::platform::Platform;
use crate::sar::{self, SarChange};
use crate::shortcuts::{self, ShortcutChoice, ShortcutDirs};
use crate::source::{self, AppliedSource, SourceMethod, StagedSource};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Preparing,
    Downloading,
    Verifying,
    Unpacking,
    Replacing,
    Source,
    Shortcuts,
    Finishing,
    Removing,
    Rust,
}

impl Stage {
    pub fn label(self) -> &'static str {
        match self {
            Self::Preparing => "Preparing",
            Self::Downloading => "Downloading",
            Self::Verifying => "Verifying",
            Self::Unpacking => "Unpacking",
            Self::Replacing => "Replacing programs",
            Self::Source => "Engine source",
            Self::Shortcuts => "Shortcuts",
            Self::Finishing => "Finishing",
            Self::Removing => "Removing",
            Self::Rust => "Rust",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    Stage(Stage, String),
    Progress { done: u64, total: Option<u64> },
    Note(String),
}

#[derive(Clone, Debug)]
pub struct InstallOptions {
    pub install: InstallDir,
    pub repository: Repository,
    pub platform: Platform,
    pub shortcuts: Option<(ShortcutChoice, ShortcutDirs)>,
    pub source: bool,
    pub git: bool,
    pub force: bool,
    pub sar: bool,
    pub commands: ShortcutDirs,
}

impl InstallOptions {
    pub fn new(install: InstallDir) -> Self {
        Self {
            install,
            repository: Repository::from_env(),
            platform: Platform::current(),
            shortcuts: None,
            source: true,
            git: std::env::var_os("SHADE_UPDATE_NO_GIT").is_none(),
            force: false,
            sar: false,
            commands: ShortcutDirs::commands(),
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Outcome {
    pub version: String,
    pub previous: Option<String>,
    pub replaced: bool,
    pub files: Vec<String>,
    pub source: Option<SourceMethod>,
    pub shortcuts: Vec<PathBuf>,
    pub notes: Vec<String>,
    pub warnings: Vec<String>,
    pub sar: Option<SarChange>,
    pub studio: PathBuf,
}

pub fn format_size(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["B", "KB", "MB", "GB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 { format!("{bytes} B") } else { format!("{value:.1} {}", UNITS[unit]) }
}

fn check_cancel(cancel: &AtomicBool) -> Result<()> {
    if cancel.load(Ordering::Relaxed) { Err(Error::Cancelled) } else { Ok(()) }
}

pub fn expected_checksum(release: &Release, asset: &Asset) -> Result<String> {
    let listed = match release.checksums() {
        Some(sums) => {
            let text = crate::http::get_text(&sums.url)?;
            Some(checksum::expected(&text, &asset.name).ok_or_else(|| Error::new(format!("{} doesn't list {}.", crate::github::CHECKSUMS, asset.name)))?)
        }
        None => None,
    };
    let reported = asset.digest.as_deref().and_then(checksum::digest_hex);
    match (listed, reported) {
        (Some(listed), Some(reported)) if !listed.eq_ignore_ascii_case(&reported) => {
            Err(Error::new(format!("{} and GitHub disagree about the checksum of {}, so it was not installed.", crate::github::CHECKSUMS, asset.name)))
        }
        (Some(listed), _) => Ok(listed),
        (None, Some(reported)) => Ok(reported),
        (None, None) => Err(Error::new(format!("The {} release has no {}, so its download can't be checked.", release.tag, crate::github::CHECKSUMS))),
    }
}

pub(crate) struct Staged {
    programs: PathBuf,
    source: Option<StagedSource>,
    sar: StagedSar,
}

#[derive(Default)]
pub(crate) struct StagedSar {
    file: Option<PathBuf>,
    version: Option<String>,
    change: Option<SarChange>,
    warning: Option<String>,
}

fn stage_sar(options: &InstallOptions, release: &Release, report: &mut dyn FnMut(Event), cancel: &AtomicBool) -> Result<StagedSar> {
    let install = &options.install;
    let record = install.current_record();
    let installed = record.sar.then(|| record.sar_version.clone());
    if !options.sar && installed.is_none() {
        return Ok(StagedSar::default());
    }
    if let Some(asset) = release.sar(options.platform) {
        let file = sar::download(install, options.platform, release, asset, report, cancel)?;
        return Ok(StagedSar {
            file: Some(file),
            version: Some(release.version.clone()),
            change: Some(SarChange::Installed { version: release.version.clone(), previous: installed }),
            warning: None,
        });
    }
    let missing = sar::missing_message(release, options.platform);
    match installed {
        Some(version) if install.sar().is_file() => {
            let file = if options.platform.sar_folder() == layout::BIN { Some(sar::copy_current(install, options.platform)?) } else { None };
            let shown = if version.is_empty() { String::new() } else { format!(" ({version})") };
            Ok(StagedSar {
                file,
                version: Some(version.clone()),
                change: Some(SarChange::Kept { version }),
                warning: Some(format!("{missing} The installed shade-sar{shown} was kept.")),
            })
        }
        _ => Ok(StagedSar { file: None, version: None, change: Some(SarChange::Unavailable), warning: Some(format!("{missing} shade-sar was not installed.")) }),
    }
}

fn stage_programs(options: &InstallOptions, release: &Release, report: &mut dyn FnMut(Event), cancel: &AtomicBool) -> Result<PathBuf> {
    let install = &options.install;
    let asset = release
        .archive(options.platform)
        .ok_or_else(|| Error::new(format!("The {} release has no {} download ({}).", release.tag, options.platform.label(), options.platform.archive_name(&release.version))))?;
    report(Event::Stage(Stage::Downloading, String::from("Reading the release checksums")));
    let expected = expected_checksum(release, asset)?;
    let staging = install.staging();
    fs::create_dir_all(&staging).map_err(|error| Error::new(format!("Could not create {}: {error}", staging.display())))?;
    let archive = staging.join(&asset.name);
    report(Event::Stage(Stage::Downloading, format!("Downloading {} ({})", asset.name, format_size(asset.size))));
    let size = (asset.size > 0).then_some(asset.size);
    let actual = crate::http::download(&asset.url, &archive, &mut |done, total| report(Event::Progress { done, total: total.or(size) }), cancel)?;
    report(Event::Stage(Stage::Verifying, format!("Checking the SHA-256 of {}", asset.name)));
    if let Err(error) = checksum::verify(&asset.name, &actual, &expected) {
        let _ = fs::remove_file(&archive);
        return Err(error);
    }
    report(Event::Note(format!("{} matches the SHA-256 in {} ({}...).", asset.name, crate::github::CHECKSUMS, &expected[..16])));
    check_cancel(cancel)?;
    report(Event::Stage(Stage::Unpacking, format!("Unpacking {}", asset.name)));
    let unpacked = staging.join("bin");
    crate::replace::remove_tree(&unpacked)?;
    let kind = ArchiveKind::from_name(&asset.name).unwrap_or(options.platform.archive_kind());
    archive::extract(&archive, kind, &unpacked, 0)?;
    let _ = fs::remove_file(&archive);
    let studio = options.platform.executable(STUDIO);
    if !unpacked.join(&studio).is_file() {
        return Err(Error::new(format!("The {} download has no {studio} in it.", release.tag)));
    }
    Ok(unpacked)
}

pub(crate) fn stage(options: &InstallOptions, release: &Release, report: &mut dyn FnMut(Event), cancel: &AtomicBool) -> Result<Staged> {
    let programs = stage_programs(options, release, report, cancel)?;
    check_cancel(cancel)?;
    let sar = stage_sar(options, release, report, cancel)?;
    check_cancel(cancel)?;
    let source = if options.source { Some(source::stage(&options.install, &options.repository, &release.tag, options.git, report, cancel)?) } else { None };
    check_cancel(cancel)?;
    Ok(Staged { programs, source, sar })
}

pub(crate) struct Applied {
    programs: crate::replace::Journal,
    source: Option<AppliedSource>,
    sar: Option<crate::replace::Journal>,
}

impl Applied {
    fn rollback(self, install: &InstallDir) -> Result<()> {
        let sar = self.sar.map(crate::replace::Journal::rollback).unwrap_or(Ok(()));
        let source = self.source.map(|source| source.undo(install)).unwrap_or(Ok(()));
        let programs = self.programs.rollback();
        sar.and(source).and(programs)
    }
}

pub(crate) fn apply(options: &InstallOptions, staged: Staged, release: &Release, report: &mut dyn FnMut(Event)) -> Result<Applied> {
    let install = &options.install;
    report(Event::Stage(Stage::Replacing, format!("Replacing the programs in {}", install.bin().display())));
    let programs = crate::replace::replace_tree(&staged.programs, &install.bin(), &install.trash())?;
    let mut applied = Applied { programs, source: None, sar: None };
    if let Some(source) = staged.source {
        report(Event::Stage(Stage::Source, format!("Switching the engine source to {}", release.tag)));
        match source.apply(install, &release.tag) {
            Ok(source) => applied.source = Some(source),
            Err(error) => {
                return Err(match applied.rollback(install) {
                    Ok(()) => Error::new(format!("{error} The previous programs were restored.")),
                    Err(rollback) => Error::new(format!("{error} {rollback}")),
                });
            }
        }
    }
    if let Some(file) = &staged.sar.file {
        report(Event::Stage(Stage::Replacing, format!("Putting shade-sar in {}", install.sar_folder().display())));
        match crate::replace::replace_file(file, &install.sar(), &install.trash()) {
            Ok(journal) => applied.sar = Some(journal),
            Err(error) => {
                return Err(match applied.rollback(install) {
                    Ok(()) => Error::new(format!("{error} The previous programs were restored.")),
                    Err(rollback) => Error::new(format!("{error} {rollback}")),
                });
            }
        }
    }
    Ok(applied)
}

fn report_exposed(exposed: sar::Exposed, outcome: &mut Outcome, report: &mut dyn FnMut(Event)) {
    for note in exposed.notes {
        report(Event::Note(note.clone()));
        outcome.notes.push(note);
    }
}

pub fn install(options: &InstallOptions, release: &Release, report: &mut dyn FnMut(Event), cancel: &AtomicBool) -> Result<Outcome> {
    let install = &options.install;
    report(Event::Stage(Stage::Preparing, format!("Preparing {}", install.root.display())));
    layout::ensure_writable(&install.root)?;
    install.clean_leftovers();
    let previous = install.version();
    let current = previous.as_deref().is_some_and(|version| crate::version::same(version, &release.version))
        && install.has_studio()
        && (!options.source || install.source().join("crates").is_dir());
    let mut outcome = Outcome { version: release.version.clone(), previous, studio: install.studio(), ..Default::default() };
    let mut record = install.current_record();
    if current && !options.force {
        report(Event::Note(format!("Shade {} is already installed in {}.", release.version, install.root.display())));
        let missing = (options.sar && !record.sar) || (record.sar && !install.sar().is_file());
        if missing && release.sar(options.platform).is_some() {
            let done = sar::install(options, release, report, cancel)?;
            outcome.sar = Some(SarChange::Installed { version: done.version, previous: done.previous });
            outcome.notes.extend(done.notes);
            record = install.current_record();
        } else if missing {
            let warning = format!("{} shade-sar was not installed.", sar::missing_message(release, options.platform));
            report(Event::Note(warning.clone()));
            outcome.warnings.push(warning);
            outcome.sar = Some(SarChange::Unavailable);
        } else if record.sar {
            report_exposed(sar::expose(install, &options.commands), &mut outcome, report);
        }
    } else {
        let staged = stage(options, release, report, cancel).inspect_err(|_| install.clean_staging())?;
        let method = staged.source.as_ref().map(StagedSource::method);
        let sar_version = staged.sar.version.clone();
        outcome.sar = staged.sar.change.clone();
        if let Some(warning) = &staged.sar.warning {
            report(Event::Note(warning.clone()));
            outcome.warnings.push(warning.clone());
        }
        let applied = apply(options, staged, release, report).inspect_err(|_| install.clean_staging())?;
        outcome.files = applied.programs.files().to_vec();
        outcome.replaced = true;
        outcome.source = method;
        record.studio = Some(true);
        record.version = release.version.clone();
        record.tag = release.tag.clone();
        record.installed_at = layout::now();
        if let Some(method) = method {
            record.source = method.label().to_string();
        }
        record.sar = sar_version.is_some();
        record.sar_version = sar_version.unwrap_or_default();
        report(Event::Stage(Stage::Finishing, String::from("Recording the installed version")));
        if let Err(error) = install.write_record(&record) {
            let message = format!("Could not write {}: {error}", install.record_file().display());
            return Err(match applied.rollback(install) {
                Ok(()) => Error::new(format!("{message}. The previous version was restored.")),
                Err(rollback) => Error::new(format!("{message}. {rollback}")),
            });
        }
        if record.sar {
            report_exposed(sar::expose(install, &options.commands), &mut outcome, report);
        }
    }
    if let Some((choice, dirs)) = &options.shortcuts {
        report(Event::Stage(Stage::Shortcuts, String::from("Updating shortcuts")));
        let made = shortcuts::create(install, *choice, dirs);
        for note in &made.notes {
            report(Event::Note(note.clone()));
        }
        record.shortcuts = made.created.clone();
        outcome.shortcuts = made.created;
        outcome.notes.extend(made.notes);
    }
    if record.version.is_empty() {
        record.version = release.version.clone();
        record.tag = release.tag.clone();
    }
    record.studio = Some(true);
    if let Err(error) = install.write_record(&record) {
        report(Event::Note(format!("Could not write {}: {error}", install.record_file().display())));
    }
    install.clean_leftovers();
    report(Event::Note(format!("Shade {} is installed in {}.", release.version, install.root.display())));
    Ok(outcome)
}

pub fn remove_install_files(install: &InstallDir) -> Result<Vec<PathBuf>> {
    let mut removed = Vec::new();
    for folder in [install.bin(), install.cli(), install.source(), install.staging(), install.trash()] {
        if fs::symlink_metadata(&folder).is_ok() {
            crate::replace::remove_tree(&folder)?;
            removed.push(folder);
        }
    }
    for file in [install.version_file(), install.record_file(), install.icon()] {
        if fs::remove_file(&file).is_ok() {
            removed.push(file);
        }
    }
    if fs::remove_dir(&install.root).is_ok() {
        removed.push(install.root.clone());
    }
    Ok(removed)
}

pub(crate) fn forget_root(install: &InstallDir) {
    if layout::remembered_root().as_deref() == Some(install.root.as_path()) {
        let _ = layout::remember_root(None);
    }
}

fn hide_sar(install: &InstallDir, dirs: &ShortcutDirs, report: &mut dyn FnMut(Event)) -> Vec<PathBuf> {
    let hidden = sar::hide(install, dirs);
    for note in &hidden.notes {
        report(Event::Note(note.clone()));
    }
    hidden.added
}

pub fn uninstall(install: &InstallDir, dirs: &ShortcutDirs, report: &mut dyn FnMut(Event)) -> Result<Vec<PathBuf>> {
    if !install.is_installed() {
        return Err(Error::new(format!("There is no Shade install in {}.", install.root.display())));
    }
    report(Event::Stage(Stage::Removing, String::from("Removing shortcuts")));
    let recorded = install.record().map(|record| record.shortcuts).unwrap_or_default();
    let shortcuts = shortcuts::remove(install, dirs, &recorded);
    for note in &shortcuts.notes {
        report(Event::Note(note.clone()));
    }
    let mut removed = shortcuts.removed;
    removed.extend(hide_sar(install, dirs, report));
    report(Event::Stage(Stage::Removing, format!("Removing {}", install.root.display())));
    removed.extend(remove_install_files(install)?);
    forget_root(install);
    Ok(removed)
}

fn remove_entry(path: &Path, trash: &Path) -> Result<()> {
    let result = if fs::symlink_metadata(path).is_ok_and(|metadata| metadata.is_dir()) { crate::replace::remove_tree(path) } else { fs::remove_file(path).map_err(Error::from) };
    match result {
        Ok(()) => Ok(()),
        Err(error) => crate::replace::move_aside(path, trash).map(drop).map_err(|_| Error::new(format!("Could not remove {}: {error}", path.display()))),
    }
}

pub fn remove_studio(install: &InstallDir, dirs: &ShortcutDirs, report: &mut dyn FnMut(Event)) -> Result<Vec<PathBuf>> {
    let mut record = install.current_record();
    if !record.has_studio() {
        return Err(Error::new(format!("Shade Studio isn't installed in {}.", install.root.display())));
    }
    if !record.sar {
        return uninstall(install, dirs, report);
    }
    report(Event::Stage(Stage::Removing, String::from("Removing shortcuts")));
    let shortcuts = shortcuts::remove(install, dirs, &record.shortcuts);
    for note in &shortcuts.notes {
        report(Event::Note(note.clone()));
    }
    let mut removed = shortcuts.removed;
    report(Event::Stage(Stage::Removing, format!("Removing Shade Studio from {}", install.root.display())));
    let keep = install.sar();
    if let Ok(entries) = fs::read_dir(install.bin()) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path != keep {
                remove_entry(&path, &install.trash())?;
                removed.push(path);
            }
        }
    }
    let _ = fs::remove_dir(install.bin());
    if fs::symlink_metadata(install.source()).is_ok() {
        crate::replace::remove_tree(&install.source())?;
        removed.push(install.source());
    }
    for file in [install.version_file(), install.icon()] {
        if fs::remove_file(&file).is_ok() {
            removed.push(file);
        }
    }
    record.clear_studio();
    install.write_record(&record).map_err(|error| Error::new(format!("Shade Studio was removed, but {} could not be written: {error}", install.record_file().display())))?;
    install.clean_leftovers();
    report(Event::Note(format!("Shade Studio was removed. shade-sar {} stays in {}.", record.sar_version, install.sar().display())));
    Ok(removed)
}

pub fn retire(old: &InstallDir, new: &InstallDir, dirs: &ShortcutDirs, report: &mut dyn FnMut(Event)) -> Result<Vec<PathBuf>> {
    if old.root == new.root {
        return Ok(Vec::new());
    }
    report(Event::Stage(Stage::Removing, format!("Removing the old install in {}", old.root.display())));
    let cache = old.source().join("target");
    let destination = new.source().join("target");
    if cache.is_dir() && !destination.exists() && fs::rename(&cache, &destination).is_ok() {
        report(Event::Note(String::from("Kept the engine's build cache.")));
    }
    let recorded = old.record().map(|record| record.shortcuts).unwrap_or_default();
    let mut removed = shortcuts::remove(old, dirs, &recorded).removed;
    removed.extend(hide_sar(old, dirs, report));
    removed.extend(remove_install_files(old)?);
    Ok(removed)
}
