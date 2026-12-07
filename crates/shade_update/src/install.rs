use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::archive::{self, ArchiveKind};
use crate::checksum;
use crate::error::{Error, Result};
use crate::github::{Asset, Release, Repository};
use crate::layout::{self, InstallDir, STUDIO};
use crate::platform::Platform;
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
    let source = if options.source { Some(source::stage(&options.install, &options.repository, &release.tag, options.git, report, cancel)?) } else { None };
    check_cancel(cancel)?;
    Ok(Staged { programs, source })
}

pub(crate) struct Applied {
    programs: crate::replace::Journal,
    source: Option<AppliedSource>,
}

impl Applied {
    fn rollback(self, install: &InstallDir) -> Result<()> {
        let source = self.source.map(|source| source.undo(install)).unwrap_or(Ok(()));
        let programs = self.programs.rollback();
        source.and(programs)
    }
}

pub(crate) fn apply(options: &InstallOptions, staged: Staged, release: &Release, report: &mut dyn FnMut(Event)) -> Result<Applied> {
    let install = &options.install;
    report(Event::Stage(Stage::Replacing, format!("Replacing the programs in {}", install.bin().display())));
    let programs = crate::replace::replace_tree(&staged.programs, &install.bin(), &install.trash())?;
    let Some(source) = staged.source else {
        return Ok(Applied { programs, source: None });
    };
    report(Event::Stage(Stage::Source, format!("Switching the engine source to {}", release.tag)));
    match source.apply(install, &release.tag) {
        Ok(source) => Ok(Applied { programs, source: Some(source) }),
        Err(error) => Err(match programs.rollback() {
            Ok(()) => Error::new(format!("{error} The previous programs were restored.")),
            Err(rollback) => Error::new(format!("{error} {rollback}")),
        }),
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
    let mut record = install.record().unwrap_or_default();
    if current && !options.force {
        report(Event::Note(format!("Shade {} is already installed in {}.", release.version, install.root.display())));
    } else {
        let staged = stage(options, release, report, cancel).inspect_err(|_| install.clean_staging())?;
        let method = staged.source.as_ref().map(StagedSource::method);
        let applied = apply(options, staged, release, report).inspect_err(|_| install.clean_staging())?;
        outcome.files = applied.programs.files().to_vec();
        outcome.replaced = true;
        outcome.source = method;
        record.version = release.version.clone();
        record.tag = release.tag.clone();
        record.installed_at = layout::now();
        if let Some(method) = method {
            record.source = method.label().to_string();
        }
        report(Event::Stage(Stage::Finishing, String::from("Recording the installed version")));
        if let Err(error) = install.write_record(&record) {
            let message = format!("Could not write {}: {error}", install.record_file().display());
            return Err(match applied.rollback(install) {
                Ok(()) => Error::new(format!("{message}. The previous version was restored.")),
                Err(rollback) => Error::new(format!("{message}. {rollback}")),
            });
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
    if let Err(error) = install.write_record(&record) {
        report(Event::Note(format!("Could not write {}: {error}", install.record_file().display())));
    }
    install.clean_leftovers();
    report(Event::Note(format!("Shade {} is installed in {}.", release.version, install.root.display())));
    Ok(outcome)
}

pub fn remove_install_files(install: &InstallDir) -> Result<Vec<PathBuf>> {
    let mut removed = Vec::new();
    for folder in [install.bin(), install.source(), install.staging(), install.trash()] {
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
    report(Event::Stage(Stage::Removing, format!("Removing {}", install.root.display())));
    let mut removed = shortcuts.removed;
    removed.extend(remove_install_files(install)?);
    if layout::remembered_root().as_deref() == Some(install.root.as_path()) {
        let _ = layout::remember_root(None);
    }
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
    removed.extend(remove_install_files(old)?);
    Ok(removed)
}
