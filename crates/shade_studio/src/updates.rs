use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use bevy::prelude::Resource;
use bevy_egui::egui;
use crossbeam_channel::{Receiver, Sender, unbounded};
use shade_update::notes::{NoteLine, note_lines};
use shade_update::{Event, InstallDir, InstallOptions, Release, Repository, SarChange, ShortcutDirs, format_size};

use crate::settings::StudioSettings;

const CHECK_PERIOD: f32 = 4.0 * 60.0 * 60.0;
const PERIODIC_MAX_AGE: Duration = Duration::from_secs(3 * 60 * 60);
const CACHE_FILE: &str = "update-check.json";
const RUNNING: &str = env!("CARGO_PKG_VERSION");

struct Done {
    version: String,
    warnings: Vec<String>,
    sar: Option<SarChange>,
}

enum Message {
    Located(Result<InstallDir, String>, Option<String>, Option<String>),
    Checked(Result<Release, String>, bool),
    Progress(Event),
    Finished(Result<Done, shade_update::Error>),
    Sar(Result<Option<String>, String>, String),
}

#[derive(Clone)]
enum Phase {
    Idle,
    Checking,
    UpToDate,
    Available(Release),
    Updating { release: Release, stage: String, progress: Option<(u64, Option<u64>)> },
    Installed(Release),
    Failed { release: Option<Release>, error: String },
}

#[derive(Resource)]
pub struct Updates {
    tx: Sender<Message>,
    rx: Receiver<Message>,
    location: Option<Result<InstallDir, String>>,
    on_disk: Option<String>,
    release: Option<Release>,
    phase: Phase,
    check_error: Option<String>,
    window: bool,
    notes: bool,
    dismissed: bool,
    later: bool,
    started: bool,
    timer: f32,
    cancel: Arc<AtomicBool>,
    restart: Option<PathBuf>,
    repository: Repository,
    warnings: Vec<String>,
    sar: Option<String>,
    sar_busy: bool,
    sar_confirm: bool,
    sar_message: Option<Result<String, String>>,
}

impl Default for Updates {
    fn default() -> Self {
        let (tx, rx) = unbounded();
        Self {
            tx,
            rx,
            location: None,
            on_disk: None,
            release: None,
            phase: Phase::Idle,
            check_error: None,
            window: false,
            notes: false,
            dismissed: false,
            later: false,
            started: false,
            timer: 0.0,
            cancel: Arc::new(AtomicBool::new(false)),
            restart: None,
            repository: Repository::from_env(),
            warnings: Vec::new(),
            sar: None,
            sar_busy: false,
            sar_confirm: false,
            sar_message: None,
        }
    }
}

fn cache_file() -> Option<PathBuf> {
    crate::settings::config_directory().map(|directory| directory.join(CACHE_FILE))
}

impl Updates {
    pub fn tick(&mut self, settings: &mut StudioSettings, delta: f32) {
        if !self.started {
            self.started = true;
            let tx = self.tx.clone();
            shade_core::tasks::spawn_blocking(move || {
                let location = std::env::current_exe().map_err(|error| error.to_string()).and_then(|executable| InstallDir::from_executable(&executable));
                let on_disk = location.as_ref().ok().and_then(InstallDir::version);
                let sar = location.as_ref().ok().and_then(|install| install.components().sar);
                if let Ok(install) = &location {
                    install.clean_trash();
                }
                let _ = tx.send(Message::Located(location, on_disk, sar));
            });
        }
        while let Ok(message) = self.rx.try_recv() {
            self.receive(message, settings);
        }
        self.timer += delta;
        if self.timer >= CHECK_PERIOD {
            self.timer = 0.0;
            if settings.check_updates && self.installed() && matches!(self.phase, Phase::Idle | Phase::UpToDate | Phase::Available(_)) {
                self.check(false, PERIODIC_MAX_AGE);
            }
        }
    }

    fn installed(&self) -> bool {
        matches!(self.location, Some(Ok(_)))
    }

    fn on_disk(&self) -> String {
        self.on_disk.clone().unwrap_or_else(|| RUNNING.to_string())
    }

    pub fn check_now(&mut self) {
        self.window = true;
        if !matches!(self.phase, Phase::Updating { .. } | Phase::Checking | Phase::Installed(_)) {
            self.check(true, Duration::ZERO);
        }
    }

    fn check(&mut self, manual: bool, max_age: Duration) {
        self.phase = Phase::Checking;
        let tx = self.tx.clone();
        let repository = self.repository.clone();
        shade_core::tasks::spawn_blocking(move || {
            let result = shade_update::check::latest_release(cache_file().as_deref(), &repository, max_age, manual).map_err(|error| error.to_string());
            let _ = tx.send(Message::Checked(result, manual));
        });
    }

    fn receive(&mut self, message: Message, settings: &mut StudioSettings) {
        match message {
            Message::Located(location, on_disk, sar) => {
                let installed = location.is_ok();
                self.location = Some(location);
                self.on_disk = on_disk;
                self.sar = sar;
                if installed && shade_update::version::is_newer(&self.on_disk(), RUNNING) {
                    self.phase = Phase::Installed(Release { version: self.on_disk(), ..Default::default() });
                } else if installed && settings.check_updates {
                    self.check(false, shade_update::check::DEFAULT_MAX_AGE);
                }
            }
            Message::Checked(result, manual) => match result {
                Ok(release) => {
                    self.check_error = None;
                    self.release = Some(release.clone());
                    if matches!(self.phase, Phase::Installed(_) | Phase::Updating { .. }) {
                        return;
                    }
                    let on_disk = self.on_disk();
                    self.phase = if release.offers_update(&on_disk) {
                        if !manual && settings.skipped_version == release.version {
                            Phase::UpToDate
                        } else {
                            if manual {
                                self.dismissed = false;
                            }
                            Phase::Available(release)
                        }
                    } else if shade_update::version::is_newer(&on_disk, RUNNING) {
                        Phase::Installed(release)
                    } else {
                        Phase::UpToDate
                    };
                }
                Err(error) => {
                    if matches!(self.phase, Phase::Checking) {
                        self.phase = if manual { Phase::Failed { release: None, error: format!("Couldn't check for updates: {error}") } } else { Phase::Idle };
                    }
                    self.check_error = Some(error);
                }
            },
            Message::Progress(event) => {
                if let Phase::Updating { stage, progress, .. } = &mut self.phase {
                    match event {
                        Event::Stage(_, message) => {
                            *stage = message;
                            *progress = None;
                        }
                        Event::Progress { done, total } => *progress = Some((done, total)),
                        Event::Note(_) => {}
                    }
                }
            }
            Message::Sar(result, message) => {
                self.sar_busy = false;
                match result {
                    Ok(sar) => {
                        self.sar = sar;
                        self.sar_message = Some(Ok(message));
                    }
                    Err(error) => self.sar_message = Some(Err(error)),
                }
            }
            Message::Finished(result) => {
                let Phase::Updating { release, .. } = self.phase.clone() else {
                    return;
                };
                match result {
                    Ok(done) => {
                        self.on_disk = Some(done.version);
                        self.warnings = done.warnings;
                        match done.sar {
                            Some(SarChange::Installed { version, .. }) => self.sar = Some(version),
                            Some(SarChange::Removed | SarChange::Unavailable) => self.sar = None,
                            Some(SarChange::Kept { .. }) | None => {}
                        }
                        self.later = false;
                        self.phase = Phase::Installed(release);
                    }
                    Err(shade_update::Error::Cancelled) => self.phase = Phase::Available(release),
                    Err(error) => {
                        self.window = true;
                        self.phase = Phase::Failed { release: Some(release), error: error.to_string() };
                    }
                }
            }
        }
    }

    fn update(&mut self, release: Release) {
        let Some(Ok(install)) = self.location.clone() else {
            return;
        };
        self.cancel = Arc::new(AtomicBool::new(false));
        self.phase = Phase::Updating { release: release.clone(), stage: String::from("Starting"), progress: None };
        let tx = self.tx.clone();
        let cancel = self.cancel.clone();
        let mut options = InstallOptions::new(install);
        options.repository = self.repository.clone();
        shade_core::tasks::spawn_blocking(move || {
            let progress = tx.clone();
            let mut report = move |event: Event| {
                let _ = progress.send(Message::Progress(event));
            };
            let result = shade_update::install(&options, &release, &mut report, &cancel).map(|outcome| Done { version: outcome.version, warnings: outcome.warnings, sar: outcome.sar });
            let _ = tx.send(Message::Finished(result));
        });
    }

    fn change_sar(&mut self, install: bool) {
        let Some(Ok(location)) = self.location.clone() else {
            return;
        };
        self.sar_busy = true;
        self.sar_confirm = false;
        self.sar_message = None;
        let tx = self.tx.clone();
        let mut options = InstallOptions::new(location.clone());
        options.repository = self.repository.clone();
        let release = self.release.clone();
        shade_core::tasks::spawn_blocking(move || {
            let message = if install {
                match shade_update::manage::install_sar(&options, release.as_ref(), &mut |_| {}, &AtomicBool::new(false)) {
                    Ok(outcome) => Message::Sar(Ok(Some(outcome.version.clone())), format!("shade-sar {} is installed in {}. Open a new terminal to use the shade-sar command.", outcome.version, outcome.path.display())),
                    Err(error) => Message::Sar(Err(format!("shade-sar was not installed: {error}")), String::new()),
                }
            } else {
                match shade_update::sar::remove(&location, &ShortcutDirs::commands(), &mut |_| {}) {
                    Ok(_) => Message::Sar(Ok(None), String::from("shade-sar was removed.")),
                    Err(error) => Message::Sar(Err(format!("shade-sar was not removed: {error}")), String::new()),
                }
            };
            let _ = tx.send(message);
        });
    }

    fn sar_row(&mut self, ui: &mut egui::Ui) {
        ui.label("shade-sar");
        ui.vertical(|ui| {
            ui.horizontal_wrapped(|ui| {
                match &self.sar {
                    Some(version) => ui.label(format!("{version} (the shade-sar command for building .sar mods)")),
                    None => ui.weak("Not installed"),
                };
                let busy = self.sar_busy || matches!(self.phase, Phase::Updating { .. });
                if self.sar_busy {
                    ui.spinner();
                } else if self.sar.is_some() {
                    if ui.add_enabled(!busy, egui::Button::new("Remove").small()).clicked() {
                        self.sar_confirm = true;
                    }
                } else if ui
                    .add_enabled(!busy, egui::Button::new("Install").small())
                    .on_hover_text("Installs the shade-sar that matches this Studio, so .sar mods can be built from a terminal.")
                    .clicked()
                {
                    self.change_sar(true);
                }
            });
            if self.sar_confirm {
                ui.horizontal_wrapped(|ui| {
                    ui.label("Remove shade-sar and its command?");
                    if ui.small_button("Remove").clicked() {
                        self.change_sar(false);
                    }
                    if ui.small_button("Keep it").clicked() {
                        self.sar_confirm = false;
                    }
                });
            }
            match &self.sar_message {
                Some(Ok(message)) => {
                    ui.weak(message);
                }
                Some(Err(error)) => {
                    ui.colored_label(ui.visuals().error_fg_color, error);
                }
                None => {}
            }
        });
        ui.end_row();
    }

    fn request_restart(&mut self) {
        if let Some(Ok(install)) = &self.location {
            self.restart = Some(install.studio());
        }
    }

    pub fn take_restart(&mut self) -> Option<PathBuf> {
        self.restart.take()
    }

    pub fn menu_items(&mut self, ui: &mut egui::Ui) {
        if ui.button("Check for Updates…").clicked() {
            self.check_now();
            ui.close();
        }
        if self.release.is_some() && ui.button("Release Notes").clicked() {
            self.window = true;
            self.notes = true;
            ui.close();
        }
    }

    pub fn indicator(&mut self, ui: &mut egui::Ui) {
        let accent = ui.visuals().selection.bg_fill;
        let label = match &self.phase {
            Phase::Installed(_) => String::from("Restart to update"),
            Phase::Updating { progress: Some((done, Some(total))), .. } if *total > 0 => format!("Updating {}%", done * 100 / total),
            Phase::Updating { .. } => String::from("Updating…"),
            Phase::Available(release) if self.dismissed => format!("Shade {} available", release.version),
            _ => return,
        };
        if ui.add(egui::Button::new(egui::RichText::new(label).color(crate::appearance::palette(ui.ctx()).on_accent)).fill(accent).small()).clicked() {
            self.dismissed = false;
            self.later = false;
        }
    }

    pub fn home_status(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.add_space((ui.available_width() - 260.0).max(0.0) / 2.0);
            match &self.phase {
                Phase::Checking => {
                    ui.spinner();
                    ui.weak("Checking for updates…");
                }
                Phase::UpToDate => match &self.release {
                    Some(release) if release.offers_update(&self.on_disk()) => {
                        ui.weak(format!("Shade {} is available (skipped).", release.version));
                    }
                    _ => {
                        ui.weak("Shade is up to date.");
                    }
                },
                _ => {}
            }
            self.indicator(ui);
            if !matches!(self.phase, Phase::Checking | Phase::Updating { .. }) && ui.small_button("Check for updates").clicked() {
                self.check_now();
            }
        });
    }

    pub fn show(&mut self, ctx: &egui::Context, settings: &mut StudioSettings) -> Option<PathBuf> {
        self.notice(ctx, settings);
        self.updates_window(ctx, settings);
        self.take_restart()
    }

    fn notice(&mut self, ctx: &egui::Context, settings: &mut StudioSettings) {
        let visible = match &self.phase {
            Phase::Available(_) => !self.dismissed,
            Phase::Updating { .. } => true,
            Phase::Installed(_) => !self.later,
            _ => false,
        };
        if !visible || self.window {
            return;
        }
        egui::Window::new("Shade update")
            .id(egui::Id::new("update_notice"))
            .title_bar(false)
            .resizable(false)
            .collapsible(false)
            .anchor(egui::Align2::RIGHT_BOTTOM, egui::vec2(-20.0, -20.0))
            .default_width(340.0)
            .show(ctx, |ui| {
                ui.set_max_width(340.0);
                self.phase_body(ui, settings, true);
            });
    }

    fn phase_body(&mut self, ui: &mut egui::Ui, settings: &mut StudioSettings, notice: bool) {
        let installed = self.installed();
        match self.phase.clone() {
            Phase::Available(release) => {
                ui.label(egui::RichText::new(format!("Shade {} is available", release.version)).strong().size(15.0));
                ui.weak(format!("You have {RUNNING}. Published {}.", release.published_date()));
                if !installed {
                    ui.weak(self.location_reason());
                }
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    if installed && ui.button(egui::RichText::new("Update").strong()).clicked() {
                        self.update(release.clone());
                    }
                    if notice && ui.button("Not now").clicked() {
                        self.dismissed = true;
                    }
                    if ui.button("Skip this version").on_hover_text("Don't mention this version again. Help > Check for Updates still shows it.").clicked() {
                        settings.skipped_version = release.version.clone();
                        self.dismissed = true;
                        self.phase = Phase::UpToDate;
                    }
                    self.notes_link(ui);
                });
            }
            Phase::Updating { release, stage, progress } => {
                ui.label(egui::RichText::new(format!("Updating to Shade {}", release.version)).strong().size(15.0));
                ui.label(stage);
                let bar = match progress {
                    Some((done, Some(total))) if total > 0 => egui::ProgressBar::new(done as f32 / total as f32).text(format!("{} of {}", format_size(done), format_size(total))),
                    Some((done, _)) => egui::ProgressBar::new(0.0).animate(true).text(format_size(done)),
                    None => egui::ProgressBar::new(0.0).animate(true),
                };
                ui.add(bar.desired_width(ui.available_width().min(320.0)));
                ui.weak("You can keep working. Nothing changes until the download is verified.");
                if ui.button("Cancel").clicked() {
                    self.cancel.store(true, Ordering::Relaxed);
                }
            }
            Phase::Installed(release) => {
                ui.label(egui::RichText::new(format!("Shade {} is installed. Restart to load it?", release.version)).strong().size(15.0));
                ui.weak("Studio asks to save unsaved changes first and reopens this project.");
                for warning in &self.warnings {
                    ui.colored_label(ui.visuals().warn_fg_color, warning);
                }
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    if ui.button(egui::RichText::new("Restart now").strong()).clicked() {
                        self.request_restart();
                    }
                    if notice && ui.button("Later").on_hover_text("The new version loads the next time Studio starts.").clicked() {
                        self.later = true;
                    }
                    if !release.notes.is_empty() || !release.page.is_empty() {
                        self.notes_link(ui);
                    }
                });
            }
            Phase::Failed { release, error } => {
                ui.label(egui::RichText::new(if release.is_some() { "The update didn't finish" } else { "Couldn't check for updates" }).strong().size(15.0));
                ui.colored_label(ui.visuals().error_fg_color, error);
                if release.is_some() {
                    ui.weak(format!("Shade {RUNNING} was kept."));
                }
                ui.horizontal(|ui| {
                    if let Some(release) = release
                        && installed
                        && ui.button("Try again").clicked()
                    {
                        self.update(release);
                    }
                    if ui.button("Check again").clicked() {
                        self.check(true, Duration::ZERO);
                    }
                });
            }
            Phase::Checking => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Checking GitHub for a newer Shade…");
                });
            }
            Phase::UpToDate => {
                let latest = self.release.as_ref().map(|release| release.version.clone()).unwrap_or_else(|| RUNNING.to_string());
                ui.label(egui::RichText::new(format!("Shade {RUNNING} is up to date.")).strong());
                if latest != RUNNING {
                    ui.weak(format!("The latest release is {latest}."));
                }
                if !settings.skipped_version.is_empty()
                    && self.release.as_ref().is_some_and(|release| release.version == settings.skipped_version && release.offers_update(&self.on_disk()))
                    && ui.button(format!("Show Shade {} again", settings.skipped_version)).clicked()
                {
                    settings.skipped_version.clear();
                    if let Some(release) = self.release.clone() {
                        self.dismissed = false;
                        self.phase = Phase::Available(release);
                    }
                }
            }
            Phase::Idle => {
                if let Some(error) = &self.check_error {
                    ui.weak(format!("The last check failed: {error}"));
                }
            }
        }
    }

    fn location_reason(&self) -> String {
        match &self.location {
            Some(Err(reason)) => reason.clone(),
            None => String::from("Finding where Studio is installed…"),
            Some(Ok(install)) => format!("Installed in {}", install.root.display()),
        }
    }

    fn notes_link(&mut self, ui: &mut egui::Ui) {
        if ui.link("Release notes").clicked() {
            self.window = true;
            self.notes = true;
        }
    }

    fn updates_window(&mut self, ctx: &egui::Context, settings: &mut StudioSettings) {
        if !self.window {
            return;
        }
        let mut open = true;
        egui::Window::new("Updates").id(egui::Id::new("updates_window")).open(&mut open).collapsible(false).default_width(460.0).show(ctx, |ui| {
            egui::Grid::new("update_versions").num_columns(2).spacing([16.0, 4.0]).show(ui, |ui| {
                ui.label("This Studio");
                ui.label(RUNNING);
                ui.end_row();
                if let Some(on_disk) = &self.on_disk
                    && on_disk != RUNNING
                {
                    ui.label("Installed");
                    ui.label(on_disk);
                    ui.end_row();
                }
                ui.label("Latest release");
                ui.label(self.release.as_ref().map(|release| format!("{} ({})", release.version, release.published_date())).unwrap_or_else(|| String::from("not checked yet")));
                ui.end_row();
                ui.label("Location");
                ui.add(egui::Label::new(self.location_reason()).wrap());
                ui.end_row();
                if self.installed() {
                    self.sar_row(ui);
                }
            });
            ui.separator();
            self.phase_body(ui, settings, false);
            ui.separator();
            ui.checkbox(&mut settings.check_updates, "Check for updates on startup").on_hover_text("Only checks and tells you. Nothing is downloaded until you choose Update.");
            if let Some(release) = self.release.clone() {
                egui::CollapsingHeader::new(format!("Release notes for Shade {}", release.version)).id_salt("update_notes").open(self.notes.then_some(true)).show(ui, |ui| {
                    egui::ScrollArea::vertical().max_height(260.0).auto_shrink([false, true]).show(ui, |ui| render_notes(ui, &release.notes));
                    if !release.page.is_empty() && ui.link("Open on GitHub").clicked() {
                        let page = release.page.clone();
                        std::thread::spawn(move || {
                            let _ = open::that(page);
                        });
                    }
                });
                self.notes = false;
            }
        });
        if !open {
            self.window = false;
            if matches!(self.phase, Phase::Failed { .. }) {
                self.phase = Phase::Idle;
            }
        }
    }
}

fn render_notes(ui: &mut egui::Ui, notes: &str) {
    if notes.trim().is_empty() {
        ui.weak("This release has no notes.");
        return;
    }
    for line in note_lines(notes) {
        match line {
            NoteLine::Heading(text) => {
                ui.add_space(2.0);
                ui.label(egui::RichText::new(text).strong());
            }
            NoteLine::Bullet(text) => {
                ui.horizontal_wrapped(|ui| {
                    ui.label("•");
                    ui.add(egui::Label::new(text).wrap());
                });
            }
            NoteLine::Code(text) => {
                ui.monospace(text);
            }
            NoteLine::Text(text) => {
                ui.add(egui::Label::new(text).wrap());
            }
            NoteLine::Gap => ui.add_space(4.0),
        }
    }
}
