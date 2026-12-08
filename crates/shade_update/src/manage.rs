use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

use crate::error::{Error, Result};
use crate::github::Release;
use crate::install::{Event, InstallOptions, Outcome};
use crate::layout::{Components, InstallDir};
use crate::platform::Platform;
use crate::sar::{self, SarOutcome};
use crate::shortcuts::ShortcutDirs;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Component {
    Studio,
    Sar,
    Rust,
}

impl Component {
    pub const ALL: [Self; 3] = [Self::Studio, Self::Sar, Self::Rust];

    pub fn name(self) -> &'static str {
        match self {
            Self::Studio => "studio",
            Self::Sar => "sar",
            Self::Rust => "rust",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Studio => "Shade Studio",
            Self::Sar => "shade-sar",
            Self::Rust => "Rust",
        }
    }

    pub fn describe(self) -> &'static str {
        match self {
            Self::Studio => "Studio, the player, the server and the engine source that Studio compiles games from.",
            Self::Sar => "The shade-sar command, which builds .sar mod archives from a folder without Studio.",
            Self::Rust => "rustup and cargo, which Studio needs to compile games.",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text.trim().to_ascii_lowercase().as_str() {
            "studio" | "shade" | "engine" => Some(Self::Studio),
            "sar" | "shade-sar" => Some(Self::Sar),
            "rust" | "rustup" | "cargo" => Some(Self::Rust),
            _ => None,
        }
    }

    pub fn parse_list(text: &str) -> std::result::Result<Vec<Self>, String> {
        let mut list = Vec::new();
        for item in text.split(',').map(str::trim).filter(|item| !item.is_empty()) {
            let component = Self::parse(item).ok_or_else(|| format!("Unknown component {item}. Use studio, sar or rust."))?;
            if !list.contains(&component) {
                list.push(component);
            }
        }
        Ok(list)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Available {
    pub studio: Option<String>,
    pub sar: Option<String>,
}

impl Available {
    pub fn any(&self) -> bool {
        self.studio.is_some() || self.sar.is_some()
    }
}

pub fn available(components: &Components, latest: &Release, platform: Platform) -> Available {
    let studio = components.studio.as_ref().filter(|version| latest.offers_update(version)).map(|_| latest.version.clone());
    let sar = components.sar.as_ref().and_then(|installed| match &components.studio {
        Some(_) if studio.is_some() => latest.sar(platform).map(|_| latest.version.clone()),
        Some(engine) => {
            let known_missing = crate::version::same(engine, &latest.version) && latest.sar(platform).is_none();
            (!engine.is_empty() && !known_missing && crate::version::is_newer(engine, installed)).then(|| engine.clone())
        }
        None => (latest.sar(platform).is_some() && latest.offers_update(installed)).then(|| latest.version.clone()),
    });
    Available { studio, sar }
}

#[derive(Clone, Debug, Default)]
pub struct Updated {
    pub studio: Option<Outcome>,
    pub sar: Option<SarOutcome>,
    pub notes: Vec<String>,
}

impl Updated {
    pub fn is_empty(&self) -> bool {
        self.studio.is_none() && self.sar.is_none()
    }
}

pub fn update(options: &InstallOptions, latest: &Release, only: Option<Component>, report: &mut dyn FnMut(Event), cancel: &AtomicBool) -> Result<Updated> {
    let install = &options.install;
    let components = install.components();
    if !components.any() {
        return Err(Error::new(format!("Nothing from Shade is installed in {}.", install.root.display())));
    }
    let wanted = |component: Component| only.is_none_or(|only| only == component);
    let available = available(&components, latest, options.platform);
    let mut updated = Updated::default();
    if wanted(Component::Studio) {
        if components.studio.is_none() && only == Some(Component::Studio) {
            return Err(Error::new(format!("Shade Studio isn't installed in {}.", install.root.display())));
        }
        if components.studio.is_some() && (available.studio.is_some() || (only == Some(Component::Studio) && options.force)) {
            let mut studio = options.clone();
            studio.sar = false;
            updated.studio = Some(crate::install::install(&studio, latest, report, cancel)?);
        }
    }
    if wanted(Component::Sar) {
        if components.sar.is_none() && only == Some(Component::Sar) {
            return Err(Error::new(format!("shade-sar isn't installed in {}.", install.root.display())));
        }
        let follows_studio = updated.studio.as_ref().is_some_and(|outcome| outcome.replaced);
        let forced = only == Some(Component::Sar) && options.force;
        if let Some(installed) = components.sar.as_ref().filter(|_| !follows_studio && (available.sar.is_some() || forced)) {
            let (release, note) = sar::target_release(install, &options.repository, Some(latest))?;
            if forced || crate::version::is_newer(&release.version, installed) {
                if let Some(note) = note {
                    report(Event::Note(note.clone()));
                    updated.notes.push(note);
                }
                updated.sar = Some(sar::install(options, &release, report, cancel)?);
            } else if let Some(engine) = &components.studio {
                let note = format!("shade-sar follows Shade Studio ({engine}), so it updates when Studio does.");
                report(Event::Note(note.clone()));
                updated.notes.push(note);
            }
        }
    }
    Ok(updated)
}

pub fn install_sar(options: &InstallOptions, latest: Option<&Release>, report: &mut dyn FnMut(Event), cancel: &AtomicBool) -> Result<SarOutcome> {
    let (release, note) = sar::target_release(&options.install, &options.repository, latest)?;
    if let Some(note) = &note {
        report(Event::Note(note.clone()));
    }
    let mut outcome = sar::install(options, &release, report, cancel)?;
    outcome.notes.extend(note);
    Ok(outcome)
}

pub fn remove(component: Component, install: &InstallDir, dirs: &ShortcutDirs, report: &mut dyn FnMut(Event)) -> Result<Vec<PathBuf>> {
    match component {
        Component::Studio => crate::install::remove_studio(install, dirs, report),
        Component::Sar => sar::remove(install, dirs, report),
        Component::Rust => crate::rustup::remove(report, &AtomicBool::new(false)),
    }
}
