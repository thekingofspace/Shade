use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use eframe::egui;
use shade_update::layout::{self, FolderCheck, FolderState, check_folder};
use shade_update::manage::{self, Available, Component};
use shade_update::notes::{NoteLine, note_lines};
use shade_update::toolchain::{Requirement, RustPlan, Toolchain};
use shade_update::{Components, Event, InstallDir, InstallOptions, Platform, Release, Repository, RustOptions, RustRecord, ShortcutChoice, ShortcutDirs, format_size};

use crate::cli::Options;

const CHECK_DELAY: Duration = Duration::from_millis(300);
const FIELD_WIDTH: f32 = 380.0;
const BUTTON_HEIGHT: f32 = 32.0;

enum Message {
    Release(Result<Release, String>),
    Dirs(ShortcutDirs),
    Folder { path: PathBuf, check: FolderCheck, present: ShortcutChoice, running: bool, components: Components },
    Event(Event),
    Finished { success: Option<String>, error: Option<String>, notes: Vec<String> },
    Toolchain(Box<Toolchain>, Option<RustRecord>),
    RustUpdate(Option<bool>),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Relocate {
    Move,
    Keep,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Confirm {
    Remove(Component),
    Everything,
}

struct Busy {
    title: String,
    stage: String,
    progress: Option<(u64, Option<u64>)>,
    cancel: Arc<AtomicBool>,
}

struct Inspected {
    path: PathBuf,
    check: FolderCheck,
    running: bool,
    present: ShortcutChoice,
    components: Components,
}

struct Finished {
    success: Option<String>,
    error: Option<String>,
    notes: Vec<String>,
}

impl Finished {
    fn ok(message: impl Into<String>) -> Self {
        Self { success: Some(message.into()), error: None, notes: Vec::new() }
    }

    fn failed(message: impl Into<String>) -> Self {
        Self { success: None, error: Some(message.into()), notes: Vec::new() }
    }
}

type Job = Box<dyn FnOnce(&mut dyn FnMut(Event), &AtomicBool) -> Finished + Send>;

pub struct InstallerApp {
    tx: Sender<Message>,
    rx: Receiver<Message>,
    ctx: egui::Context,
    repository: Repository,
    release: Option<Result<Release, String>>,
    dirs: Option<ShortcutDirs>,
    path_text: String,
    edited_at: Option<Instant>,
    inspected: Option<Inspected>,
    choice: ShortcutChoice,
    choice_touched: bool,
    confirm_unrelated: bool,
    existing: Option<InstallDir>,
    relocate: Relocate,
    busy: Option<Busy>,
    log: Vec<String>,
    error: Option<String>,
    success: Option<String>,
    confirm: Option<Confirm>,
    remove_rust: bool,
    show_notes: bool,
    icon: Option<egui::TextureHandle>,
    toolchain: Option<Toolchain>,
    rust_record: Option<RustRecord>,
    rust_update: Option<bool>,
    studio: bool,
    sar: bool,
    rust: bool,
    rust_touched: bool,
}

fn send(tx: &Sender<Message>, ctx: &egui::Context, message: Message) {
    let _ = tx.send(message);
    ctx.request_repaint();
}

fn detect_toolchain(tx: &Sender<Message>, ctx: &egui::Context) {
    let tx = tx.clone();
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        let toolchain = Toolchain::detect();
        let rustup = toolchain.rustup.as_ref().filter(|_| toolchain.rust.is_some()).map(|rustup| rustup.path.clone());
        let platform = toolchain.platform;
        send(&tx, &ctx, Message::Toolchain(Box::new(toolchain), shade_update::rustup::installed_by_shade()));
        let update = rustup.and_then(|rustup| shade_update::rustup::check_update(&rustup, platform));
        send(&tx, &ctx, Message::RustUpdate(update));
    });
}

fn setup_rust(plan: &RustPlan, report: &mut dyn FnMut(Event), cancel: &AtomicBool) -> Result<Vec<String>, String> {
    let options = RustOptions::new().map_err(|error| format!("Rust was not installed: {error}"))?;
    match shade_update::rustup::setup(plan, &options, report, cancel) {
        Ok(outcome) => Ok(outcome.notes),
        Err(error) if error.is_cancelled() => Err(String::from("Rust setup was cancelled. Everything it had added was removed.")),
        Err(error) => Err(format!("Rust was not installed: {error}")),
    }
}

fn icon_data() -> Option<egui::IconData> {
    eframe::icon_data::from_png_bytes(shade_update::shortcuts::ICON_PNG).ok()
}

const RENDERER: &str = "SHADE_INSTALLER_RENDERER";

fn renderer_name(renderer: eframe::Renderer) -> &'static str {
    match renderer {
        eframe::Renderer::Glow => "glow",
        _ => "wgpu",
    }
}

fn open_window(options: Options, renderer: eframe::Renderer) -> Result<(), String> {
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Shade Installer")
        .with_app_id("shade-installer")
        .with_inner_size([720.0, 760.0])
        .with_min_inner_size([560.0, 480.0]);
    if let Some(icon) = icon_data() {
        viewport = viewport.with_icon(icon);
    }
    let native = eframe::NativeOptions { viewport, renderer, ..Default::default() };
    let run = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
        eframe::run_native("Shade Installer", native, Box::new(move |creation| Ok(Box::new(InstallerApp::new(creation, options)))))
    }));
    match run {
        Ok(Ok(())) => Ok(()),
        Ok(Err(error)) => Err(format!("{} renderer: {error}", renderer_name(renderer))),
        Err(_) => Err(format!("{} renderer: it stopped while opening the window", renderer_name(renderer))),
    }
}

pub fn run(options: Options) -> Result<(), String> {
    let chosen = std::env::var(RENDERER).ok();
    let (first, second) = match chosen.as_deref() {
        Some("glow") => (eframe::Renderer::Glow, None),
        Some("wgpu") => (eframe::Renderer::Wgpu, None),
        _ if cfg!(windows) => (eframe::Renderer::Wgpu, Some(eframe::Renderer::Glow)),
        _ => (eframe::Renderer::Glow, Some(eframe::Renderer::Wgpu)),
    };
    let error = match open_window(options, first) {
        Ok(()) => return Ok(()),
        Err(error) => error,
    };
    let Some(second) = second else {
        return Err(error);
    };
    let executable = std::env::current_exe().map_err(|failure| format!("{error}; {failure}"))?;
    let status = std::process::Command::new(executable)
        .args(std::env::args_os().skip(1))
        .env(RENDERER, renderer_name(second))
        .status()
        .map_err(|failure| format!("{error}; {failure}"))?;
    std::process::exit(status.code().unwrap_or(1));
}

fn fetch_release(tx: &Sender<Message>, ctx: &egui::Context, repository: &Repository) {
    let tx = tx.clone();
    let ctx = ctx.clone();
    let repository = repository.clone();
    std::thread::spawn(move || {
        let release = shade_update::github::fetch_latest(&repository).map_err(|error| error.to_string());
        send(&tx, &ctx, Message::Release(release));
    });
}

fn shown(version: &str) -> &str {
    if version.is_empty() { "unknown version" } else { version }
}

fn primary(ui: &mut egui::Ui, enabled: bool, label: impl Into<String>) -> egui::Response {
    let button = egui::Button::new(egui::RichText::new(label.into()).strong().color(egui::Color32::WHITE)).fill(ui.visuals().selection.bg_fill).min_size(egui::vec2(150.0, BUTTON_HEIGHT));
    ui.add_enabled(enabled, button)
}

fn button(ui: &mut egui::Ui, enabled: bool, label: impl Into<String>) -> egui::Response {
    ui.add_enabled(enabled, egui::Button::new(label.into()).min_size(egui::vec2(0.0, 24.0)))
}

impl InstallerApp {
    fn new(creation: &eframe::CreationContext, options: Options) -> Self {
        let ctx = creation.egui_ctx.clone();
        ctx.set_theme(egui::Theme::Dark);
        let (tx, rx) = channel();
        let repository = Repository::from_env();
        fetch_release(&tx, &ctx, &repository);
        {
            let tx = tx.clone();
            let ctx = ctx.clone();
            std::thread::spawn(move || send(&tx, &ctx, Message::Dirs(ShortcutDirs::detect())));
        }
        detect_toolchain(&tx, &ctx);
        let root = options.dir.clone().or_else(InstallDir::preferred_root).unwrap_or_default();
        let existing = layout::remembered_root().map(InstallDir::new).filter(InstallDir::is_installed);
        let existing_sar = existing.as_ref().is_some_and(|existing| {
            let components = existing.components();
            components.studio.is_some() && components.sar.is_some()
        });
        let icon = icon_data().map(|icon| {
            let image = egui::ColorImage::from_rgba_unmultiplied([icon.width as usize, icon.height as usize], &icon.rgba);
            ctx.load_texture("shade-icon", image, egui::TextureOptions::LINEAR)
        });
        Self {
            tx,
            rx,
            ctx,
            repository,
            release: None,
            dirs: None,
            path_text: root.display().to_string(),
            edited_at: Some(Instant::now() - CHECK_DELAY),
            inspected: None,
            choice: options.choice,
            choice_touched: options.choice != ShortcutChoice::default(),
            confirm_unrelated: false,
            existing,
            relocate: if options.keep_old { Relocate::Keep } else { Relocate::Move },
            busy: None,
            log: Vec::new(),
            error: None,
            success: None,
            confirm: None,
            remove_rust: true,
            show_notes: false,
            icon,
            toolchain: None,
            rust_record: None,
            rust_update: None,
            studio: options.studio.unwrap_or(true),
            sar: options.sar.unwrap_or(existing_sar),
            rust: options.rust.unwrap_or(false),
            rust_touched: options.rust.is_some(),
        }
    }

    fn rust_plan(&self) -> Option<RustPlan> {
        let plan = self.toolchain.as_ref()?.rust_plan();
        plan.needs_action().then_some(plan)
    }

    fn chosen_path(&self) -> Option<PathBuf> {
        let text = self.path_text.trim();
        if text.is_empty() {
            return None;
        }
        let path = PathBuf::from(text);
        path.is_absolute().then_some(path)
    }

    fn inspect(&mut self) {
        let Some(path) = self.chosen_path() else {
            self.edited_at = None;
            self.inspected = Some(Inspected {
                path: PathBuf::from(self.path_text.trim()),
                check: check_folder(Path::new(self.path_text.trim())),
                running: false,
                present: ShortcutChoice::NONE,
                components: Components::default(),
            });
            return;
        };
        let Some(dirs) = self.dirs.clone() else {
            return;
        };
        self.edited_at = None;
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let check = check_folder(&path);
            let install = InstallDir::new(&path);
            if matches!(check.state, FolderState::Installed { .. }) {
                install.clean_trash();
            }
            let present = shade_update::shortcuts::present(&install, &dirs);
            let running = shade_update::running::studio_running(&install);
            let components = install.components();
            send(&tx, &ctx, Message::Folder { path, check, present, running, components });
        });
    }

    fn receive(&mut self) {
        while let Ok(message) = self.rx.try_recv() {
            match message {
                Message::Release(release) => self.release = Some(release),
                Message::Dirs(dirs) => {
                    self.dirs = Some(dirs);
                    self.edited_at = Some(Instant::now() - CHECK_DELAY);
                }
                Message::Folder { path, check, present, running, components } => {
                    if self.chosen_path().as_ref() != Some(&path) {
                        continue;
                    }
                    if !self.choice_touched {
                        self.choice = if components.studio.is_some() { present } else { ShortcutChoice::default() };
                    }
                    self.inspected = Some(Inspected { path, check, running, present, components });
                }
                Message::Event(event) => self.event(event),
                Message::Toolchain(toolchain, record) => {
                    if !self.rust_touched {
                        self.rust = self.studio && toolchain.rust_plan().needs_action();
                    }
                    self.toolchain = Some(*toolchain);
                    self.rust_record = record;
                }
                Message::RustUpdate(update) => self.rust_update = update,
                Message::Finished { success, error, notes } => {
                    self.busy = None;
                    self.success = success;
                    self.error = error;
                    self.log.extend(notes);
                    self.existing = layout::remembered_root().map(InstallDir::new).filter(InstallDir::is_installed);
                    self.edited_at = Some(Instant::now() - CHECK_DELAY);
                    self.toolchain = None;
                    self.rust_update = None;
                    self.rust_touched = false;
                    self.choice_touched = false;
                    detect_toolchain(&self.tx, &self.ctx);
                }
            }
        }
    }

    fn event(&mut self, event: Event) {
        let Some(busy) = self.busy.as_mut() else {
            return;
        };
        match event {
            Event::Stage(_, message) => {
                self.log.push(message.clone());
                busy.stage = message;
                busy.progress = None;
            }
            Event::Progress { done, total } => busy.progress = Some((done, total)),
            Event::Note(note) => self.log.push(note),
        }
    }

    fn release(&self) -> Option<&Release> {
        self.release.as_ref().and_then(|release| release.as_ref().ok())
    }

    fn components(&self) -> Option<&Components> {
        let inspected = self.inspected.as_ref()?;
        (matches!(inspected.check.state, FolderState::Installed { .. }) && Some(&inspected.path) == self.chosen_path().as_ref()).then_some(&inspected.components)
    }

    fn managing(&self) -> bool {
        self.components().is_some_and(Components::any)
    }

    fn available(&self) -> Available {
        match (self.components(), self.release()) {
            (Some(components), Some(release)) => manage::available(components, release, Platform::current()),
            _ => Available::default(),
        }
    }

    fn rust_updates_with_all(&self) -> bool {
        self.rust_update == Some(true) && self.rust_record.is_some()
    }

    fn moving_from(&self) -> Option<InstallDir> {
        let path = self.chosen_path()?;
        self.existing.clone().filter(|existing| existing.root != path && existing.components().studio.is_some())
    }

    fn start(&mut self, title: impl Into<String>, job: Job) {
        let cancel = Arc::new(AtomicBool::new(false));
        self.busy = Some(Busy { title: title.into(), stage: String::from("Starting"), progress: None, cancel: cancel.clone() });
        self.log.clear();
        self.error = None;
        self.success = None;
        self.confirm = None;
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let progress = tx.clone();
            let repaint = ctx.clone();
            let mut report = move |event: Event| send(&progress, &repaint, Message::Event(event));
            let finished = job(&mut report, &cancel);
            send(&tx, &ctx, Message::Finished { success: finished.success, error: finished.error, notes: finished.notes });
        });
    }

    fn options(&self, install: &InstallDir) -> InstallOptions {
        let mut options = InstallOptions::new(install.clone());
        options.repository = self.repository.clone();
        options
    }

    fn start_install(&mut self) {
        let (Some(path), Some(release), Some(dirs)) = (self.chosen_path(), self.release().cloned(), self.dirs.clone()) else {
            return;
        };
        let install = InstallDir::new(&path);
        let (studio, sar) = (self.studio, self.sar && release.sar(Platform::current()).is_some());
        let rust_plan = self.rust_plan().filter(|_| self.rust);
        let mut options = self.options(&install);
        options.sar = sar;
        options.shortcuts = Some((self.choice, dirs.clone()));
        let retire = (studio && self.relocate == Relocate::Move).then(|| self.moving_from()).flatten();
        let title = match (studio, sar) {
            (true, _) => format!("Installing Shade {}", release.version),
            (false, true) => String::from("Installing shade-sar"),
            (false, false) => String::from("Installing Rust"),
        };
        self.start(
            title,
            Box::new(move |report, cancel| {
                let mut parts = Vec::new();
                let mut notes = Vec::new();
                if studio {
                    let outcome = match shade_update::install(&options, &release, report, cancel) {
                        Ok(outcome) => outcome,
                        Err(error) => return Finished::failed(error.to_string()),
                    };
                    parts.push(format!("Shade {} is installed in {}.", outcome.version, install.root.display()));
                    if install.components().sar.is_some() {
                        parts.push(format!("shade-sar is in {}.", install.sar().display()));
                    }
                    notes.extend(outcome.warnings);
                    if let Some(old) = retire {
                        match shade_update::install::retire(&old, &install, &dirs, report) {
                            Ok(_) => parts.push(format!("The old install in {} was removed.", old.root.display())),
                            Err(error) => return Finished::failed(format!("Shade was installed, but the old install could not be removed: {error}")),
                        }
                    }
                } else if sar {
                    match manage::install_sar(&options, Some(&release), report, cancel) {
                        Ok(outcome) => parts.push(format!("shade-sar {} is installed in {}. Open a new terminal to use the shade-sar command.", outcome.version, outcome.path.display())),
                        Err(error) => return Finished::failed(error.to_string()),
                    }
                }
                if (studio || sar)
                    && let Err(error) = layout::remember_root(Some(&install.root))
                {
                    report(Event::Note(format!("Could not remember the install folder: {error}")));
                }
                let mut error = None;
                if let Some(plan) = rust_plan {
                    match setup_rust(&plan, report, cancel) {
                        Ok(rust_notes) => {
                            parts.push(String::from("Rust is installed."));
                            notes.extend(rust_notes);
                        }
                        Err(failure) => error = Some(failure),
                    }
                }
                Finished { success: (!parts.is_empty()).then(|| parts.join(" ")), error, notes }
            }),
        );
    }

    fn start_component(&mut self, component: Component, action: &'static str) {
        let (Some(path), Some(dirs)) = (self.chosen_path(), self.dirs.clone()) else {
            return;
        };
        let install = InstallDir::new(&path);
        let release = self.release().cloned();
        let mut options = self.options(&install);
        let choice = self.choice;
        let rust_plan = self.rust_plan();
        let rustup = self.toolchain.as_ref().and_then(|toolchain| toolchain.rustup.as_ref()).map(|rustup| rustup.path.clone());
        let title = format!("{action} {}", component.label());
        self.start(
            title,
            Box::new(move |report, cancel| {
                let result: Result<String, String> = match (component, action) {
                    (Component::Rust, "Install") => match rust_plan {
                        Some(plan) => setup_rust(&plan, report, cancel).map(|_| String::from("Rust is installed.")),
                        None => Ok(String::from("Rust is already set up.")),
                    },
                    (Component::Rust, "Update") => match rustup {
                        Some(rustup) => shade_update::rustup::update(&rustup, report, cancel).map(|_| String::from("Rust is up to date.")).map_err(|error| error.to_string()),
                        None => Err(String::from("Rust isn't managed by rustup, so the installer can't update it.")),
                    },
                    (_, "Remove") => manage::remove(component, &install, &dirs, report).map(|_| format!("{} was removed.", component.label())).map_err(|error| error.to_string()),
                    (Component::Studio, _) => {
                        let Some(release) = release else {
                            return Finished::failed("The latest release isn't known yet.");
                        };
                        options.shortcuts = Some((choice, dirs));
                        options.force = action == "Reinstall";
                        shade_update::install(&options, &release, report, cancel).map(|outcome| format!("Shade {} is installed in {}.", outcome.version, install.root.display())).map_err(|error| error.to_string())
                    }
                    (Component::Sar, "Install") => manage::install_sar(&options, release.as_ref(), report, cancel)
                        .map(|outcome| format!("shade-sar {} is installed in {}. Open a new terminal to use the shade-sar command.", outcome.version, outcome.path.display()))
                        .map_err(|error| error.to_string()),
                    (Component::Sar, _) => {
                        let Some(release) = release else {
                            return Finished::failed("The latest release isn't known yet.");
                        };
                        options.force = action == "Reinstall";
                        manage::update(&options, &release, Some(Component::Sar), report, cancel)
                            .map(|updated| match updated.sar {
                                Some(outcome) => format!("shade-sar {} is installed.", outcome.version),
                                None => updated.notes.first().cloned().unwrap_or_else(|| String::from("shade-sar is up to date.")),
                            })
                            .map_err(|error| error.to_string())
                    }
                    (Component::Rust, _) => Err(String::from("Rust can't do that here.")),
                };
                if result.is_ok()
                    && component != Component::Rust
                    && action != "Remove"
                    && let Err(error) = layout::remember_root(Some(&install.root))
                {
                    report(Event::Note(format!("Could not remember the install folder: {error}")));
                }
                match result {
                    Ok(message) => Finished::ok(message),
                    Err(error) if error == shade_update::Error::Cancelled.to_string() => Finished::failed("Cancelled. Nothing was changed."),
                    Err(error) => Finished::failed(error),
                }
            }),
        );
    }

    fn start_update_all(&mut self) {
        let (Some(path), Some(release)) = (self.chosen_path(), self.release().cloned()) else {
            return;
        };
        let install = InstallDir::new(&path);
        let options = self.options(&install);
        let rustup = self.rust_updates_with_all().then(|| self.toolchain.as_ref().and_then(|toolchain| toolchain.rustup.as_ref()).map(|rustup| rustup.path.clone())).flatten();
        self.start(
            "Updating everything",
            Box::new(move |report, cancel| {
                let mut parts = Vec::new();
                let mut notes = Vec::new();
                if install.components().any() {
                    match manage::update(&options, &release, None, report, cancel) {
                        Ok(updated) => {
                            if let Some(outcome) = &updated.studio {
                                parts.push(format!("Shade Studio {} is installed.", outcome.version));
                                notes.extend(outcome.warnings.clone());
                            }
                            if let Some(outcome) = &updated.sar {
                                parts.push(format!("shade-sar {} is installed.", outcome.version));
                            }
                            notes.extend(updated.notes);
                        }
                        Err(error) => return Finished::failed(error.to_string()),
                    }
                }
                let mut error = None;
                if let Some(rustup) = rustup {
                    match shade_update::rustup::update(&rustup, report, cancel) {
                        Ok(_) => parts.push(String::from("Rust is up to date.")),
                        Err(failure) => error = Some(format!("Rust could not be updated: {failure}")),
                    }
                }
                let success = if parts.is_empty() { String::from("Everything is up to date.") } else { parts.join(" ") };
                Finished { success: Some(success), error, notes }
            }),
        );
    }

    fn start_uninstall(&mut self) {
        let (Some(path), Some(dirs)) = (self.chosen_path(), self.dirs.clone()) else {
            return;
        };
        let rust = self.remove_rust && self.rust_record.is_some();
        self.start(
            "Removing Shade",
            Box::new(move |report, cancel| {
                let install = InstallDir::new(&path);
                let mut parts = Vec::new();
                if install.is_installed() {
                    if let Err(error) = shade_update::uninstall(&install, &dirs, report) {
                        return Finished::failed(error.to_string());
                    }
                    parts.push(format!("Shade was removed from {}. Projects and Studio settings were kept.", path.display()));
                }
                let mut error = None;
                if rust {
                    match shade_update::rustup::remove(report, cancel) {
                        Ok(_) => parts.push(String::from("The Rust that Shade installed was removed.")),
                        Err(failure) => error = Some(format!("Rust could not be removed: {failure}")),
                    }
                }
                Finished { success: (!parts.is_empty()).then(|| parts.join(" ")), error, notes: Vec::new() }
            }),
        );
    }

    fn apply_shortcuts(&mut self) {
        let (Some(path), Some(dirs)) = (self.chosen_path(), self.dirs.clone()) else {
            return;
        };
        let choice = self.choice;
        self.start(
            "Updating shortcuts",
            Box::new(move |report, _| {
                let install = InstallDir::new(&path);
                let made = shade_update::shortcuts::create(&install, choice, &dirs);
                for note in &made.notes {
                    report(Event::Note(note.clone()));
                }
                let mut record = install.current_record();
                record.shortcuts = made.created;
                match install.write_record(&record) {
                    Ok(()) => Finished::ok("The shortcuts were updated."),
                    Err(error) => Finished::failed(format!("Could not write {}: {error}", install.record_file().display())),
                }
            }),
        );
    }

    fn header(&self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            if let Some(icon) = &self.icon {
                ui.add(egui::Image::new(icon).fit_to_exact_size(egui::vec2(56.0, 56.0)).corner_radius(10.0));
            }
            ui.add_space(6.0);
            ui.vertical(|ui| {
                ui.add_space(4.0);
                ui.label(egui::RichText::new("Shade Installer").size(24.0).strong());
                ui.weak(format!("Installs, updates and removes Shade Studio, shade-sar and Rust ({}).", self.repository.slug));
            });
        });
    }

    fn release_row(&mut self, ui: &mut egui::Ui) {
        ui.label("Latest release");
        ui.horizontal(|ui| match &self.release {
            None => {
                ui.spinner();
                ui.label("Checking GitHub...");
            }
            Some(Err(error)) => {
                ui.colored_label(ui.visuals().error_fg_color, error.as_str());
                if ui.button("Retry").clicked() {
                    self.release = None;
                    fetch_release(&self.tx, &self.ctx, &self.repository);
                }
            }
            Some(Ok(release)) => {
                ui.label(egui::RichText::new(format!("Shade {}", release.version)).strong());
                ui.weak(format!("published {}", release.published_date()));
                let label = if self.show_notes { "Hide release notes" } else { "Release notes" };
                if ui.small_button(label).clicked() {
                    self.show_notes = !self.show_notes;
                }
            }
        });
        ui.end_row();
    }

    fn folder_row(&mut self, ui: &mut egui::Ui, busy: bool) {
        ui.label("Install folder");
        ui.vertical(|ui| {
            ui.horizontal(|ui| {
                let response = ui.add_enabled(!busy, egui::TextEdit::singleline(&mut self.path_text).desired_width(FIELD_WIDTH));
                if response.changed() {
                    self.edited_at = Some(Instant::now());
                    self.confirm_unrelated = false;
                    self.confirm = None;
                    self.success = None;
                    self.error = None;
                }
                if ui.add_enabled(!busy, egui::Button::new("Browse...")).clicked() {
                    let start = self.chosen_path().and_then(|path| path.ancestors().find(|folder| folder.is_dir()).map(Path::to_path_buf));
                    let mut dialog = rfd::FileDialog::new().set_title("Choose where to install Shade");
                    if let Some(start) = start {
                        dialog = dialog.set_directory(start);
                    }
                    if let Some(folder) = dialog.pick_folder() {
                        self.path_text = folder.display().to_string();
                        self.edited_at = Some(Instant::now() - CHECK_DELAY);
                        self.confirm_unrelated = false;
                    }
                }
                if let Some(default) = InstallDir::platform_default_root()
                    && self.chosen_path().as_ref() != Some(&default)
                    && ui.add_enabled(!busy, egui::Button::new("Default")).on_hover_text(default.display().to_string()).clicked()
                {
                    self.path_text = default.display().to_string();
                    self.edited_at = Some(Instant::now() - CHECK_DELAY);
                    self.confirm_unrelated = false;
                }
            });
            self.folder_status(ui, busy);
        });
        ui.end_row();
    }

    fn folder_status(&mut self, ui: &mut egui::Ui, busy: bool) {
        let warn = ui.visuals().warn_fg_color;
        let error = ui.visuals().error_fg_color;
        let current = self.chosen_path();
        let Some(inspected) = &self.inspected else {
            ui.weak("Checking the folder...");
            return;
        };
        if inspected.path != Path::new(self.path_text.trim()) || self.edited_at.is_some() {
            ui.weak("Checking the folder...");
            return;
        }
        if let Some(reason) = inspected.check.blocked() {
            ui.colored_label(error, reason);
            return;
        }
        match &inspected.check.state {
            FolderState::Missing => {
                ui.weak("A new folder. Programs go in bin/ and the engine source in source/.");
            }
            FolderState::Empty => {
                ui.weak("An empty folder. Programs go in bin/ and the engine source in source/.");
            }
            FolderState::Installed { .. } => {
                let installed: Vec<String> = [
                    inspected.components.studio.as_ref().map(|version| format!("Shade Studio {}", shown(version))),
                    inspected.components.sar.as_ref().map(|version| format!("shade-sar {}", shown(version))),
                ]
                .into_iter()
                .flatten()
                .collect();
                if installed.is_empty() {
                    ui.weak("A Shade install folder with nothing left in it.");
                } else {
                    ui.weak(format!("{} installed here.", installed.join(" and ")));
                }
            }
            FolderState::Occupied { .. } => {
                ui.colored_label(warn, "This folder isn't empty and doesn't hold a Shade install. Shade adds bin/, source/ and a few files next to what is there.");
                ui.horizontal(|ui| {
                    ui.add_enabled(!busy, egui::Checkbox::new(&mut self.confirm_unrelated, "Install into this folder anyway"));
                    if let Some(path) = &current {
                        let suggestion = path.join("Shade");
                        if ui.add_enabled(!busy, egui::Button::new("Use a Shade subfolder")).on_hover_text(suggestion.display().to_string()).clicked() {
                            self.path_text = suggestion.display().to_string();
                            self.edited_at = Some(Instant::now() - CHECK_DELAY);
                        }
                    }
                });
            }
            FolderState::NotDirectory | FolderState::Unreadable(_) => {}
        }
        if inspected.running {
            ui.colored_label(warn, "Shade Studio is running from this folder. It keeps working and loads the new version when you restart it.");
        }
    }

    fn relocate_row(&mut self, ui: &mut egui::Ui, busy: bool) {
        let Some(old) = self.moving_from().filter(|_| self.studio) else {
            return;
        };
        ui.label("Existing install");
        ui.vertical(|ui| {
            ui.label(format!("Shade {} is installed in {}.", old.version().unwrap_or_default(), old.root.display()));
            ui.add_enabled_ui(!busy, |ui| {
                ui.radio_value(&mut self.relocate, Relocate::Move, "Move it to the new folder (the old folder is removed after installing)");
                ui.radio_value(&mut self.relocate, Relocate::Keep, "Keep it and install a second copy (shortcuts point to the new one)");
            });
        });
        ui.end_row();
    }

    fn shortcut_row(&mut self, ui: &mut egui::Ui, busy: bool, managing: bool) {
        ui.label("Shortcuts");
        ui.add_enabled_ui(!busy, |ui| {
            ui.horizontal_wrapped(|ui| {
                let before = self.choice;
                ui.checkbox(&mut self.choice.desktop, "Desktop");
                ui.checkbox(&mut self.choice.menu, shade_update::shortcuts::menu_label());
                if shade_update::shortcuts::supports_command() {
                    ui.checkbox(&mut self.choice.command, "shade-studio command");
                }
                if self.choice != before {
                    self.choice_touched = true;
                }
                let present = self.inspected.as_ref().map(|inspected| inspected.present);
                if managing && present.is_some_and(|present| present != self.choice) && ui.button("Apply").clicked() {
                    self.apply_shortcuts();
                }
            });
        });
        ui.end_row();
    }

    fn rust_details(&self, ui: &mut egui::Ui) {
        let Some(toolchain) = &self.toolchain else {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.weak("Looking for Rust and a C compiler...");
            });
            return;
        };
        let plan = toolchain.rust_plan();
        let platform = toolchain.platform;
        let good = egui::Color32::from_rgb(110, 200, 120);
        let warn = ui.visuals().warn_fg_color;
        match (&plan, &toolchain.rust) {
            (RustPlan::Ready, Some(rust)) => {
                let place = if rust.cargo.on_path { String::new() } else { format!(" in {}", rust.cargo.folder()) };
                let origin = if self.rust_record.is_some() { ", installed by Shade" } else { "" };
                let update = match self.rust_update {
                    Some(true) => ", rustup has an update",
                    Some(false) => ", up to date",
                    None => "",
                };
                ui.colored_label(good, format!("{}{place}{origin}{update}", rust.cargo.version));
            }
            (RustPlan::Manual(message), _) => {
                ui.colored_label(warn, message);
                link(ui, "rustup.rs", shade_update::toolchain::RUSTUP_SITE);
            }
            (_, Some(rust)) => {
                ui.weak(format!("Detected: {}.", rust.cargo.version));
                ui.weak(plan.describe(platform));
            }
            (_, None) => {
                ui.colored_label(warn, "Not found. Studio can't compile games until Rust is installed.");
                ui.weak(format!("Shade compiles games with cargo. {}", plan.describe(platform)));
            }
        }
        let requirements: Vec<Requirement> = toolchain.requirements().into_iter().skip(1).filter(|requirement| !requirement.name.starts_with("Rust target")).collect();
        let missing = requirements.iter().filter(|requirement| requirement.required && !requirement.ok()).count();
        let title = if missing == 0 { String::from("Also needed to compile games: all found") } else { format!("Also needed to compile games: {missing} missing") };
        egui::CollapsingHeader::new(title).id_salt(("requirements", missing)).default_open(missing > 0).show(ui, |ui| {
            for requirement in &requirements {
                requirement_view(ui, requirement, good, warn);
            }
        });
    }

    fn picker_row(&mut self, ui: &mut egui::Ui, busy: bool) {
        ui.label("Components");
        ui.vertical(|ui| {
            ui.add_enabled_ui(!busy, |ui| {
                if ui.checkbox(&mut self.studio, egui::RichText::new(Component::Studio.label()).strong()).changed() && !self.rust_touched {
                    self.rust = self.studio && self.rust_plan().is_some();
                }
            });
            ui.indent("studio_pick", |ui| {
                ui.weak(Component::Studio.describe());
            });
            ui.add_space(4.0);
            let sar_available = self.release().is_none_or(|release| release.sar(Platform::current()).is_some());
            ui.add_enabled_ui(!busy && sar_available, |ui| {
                let mut wanted = self.sar && sar_available;
                let response = ui.checkbox(&mut wanted, egui::RichText::new("Also install shade-sar (mod builder for the command line)").strong());
                if sar_available && wanted != self.sar {
                    self.sar = wanted;
                }
                let _ = response.on_disabled_hover_text("The latest release has no shade-sar download yet.");
            });
            ui.indent("sar_pick", |ui| {
                ui.weak(Component::Sar.describe());
                if !sar_available {
                    ui.weak("The latest release has no shade-sar download yet.");
                }
            });
            ui.add_space(4.0);
            let actionable = self.rust_plan().is_some();
            ui.add_enabled_ui(!busy && actionable, |ui| {
                let mut wanted = self.rust && actionable;
                let toggle = ui.checkbox(&mut wanted, egui::RichText::new("Install Rust (rustup + cargo)").strong());
                if actionable && wanted != self.rust {
                    self.rust = wanted;
                    self.rust_touched = true;
                }
                let _ = toggle.on_disabled_hover_text("Rust is already set up, or isn't managed by rustup.");
            });
            ui.indent("rust_pick", |ui| self.rust_details(ui));
        });
        ui.end_row();
    }

    fn manage_row(&mut self, ui: &mut egui::Ui, busy: bool) {
        let Some(components) = self.components().cloned() else {
            return;
        };
        let available = self.available();
        let release = self.release().cloned();
        let sar_in_release = release.as_ref().is_some_and(|release| release.sar(Platform::current()).is_some());
        let mut action: Option<(Component, &'static str)> = None;
        ui.label("Components");
        egui::Grid::new("components").num_columns(3).spacing([12.0, 10.0]).min_col_width(90.0).show(ui, |ui| {
            ui.label(egui::RichText::new(Component::Studio.label()).strong());
            ui.vertical(|ui| {
                match (&components.studio, &available.studio) {
                    (Some(version), Some(next)) => ui.colored_label(ui.visuals().warn_fg_color, format!("{} installed, {next} is available", shown(version))),
                    (Some(version), None) => ui.label(format!("{} installed, up to date", shown(version))),
                    (None, _) => ui.weak("Not installed"),
                };
            });
            ui.horizontal(|ui| match (&components.studio, &available.studio) {
                (Some(_), Some(next)) => {
                    if button(ui, !busy, format!("Update to {next}")).clicked() {
                        action = Some((Component::Studio, "Update"));
                    }
                    if button(ui, !busy, "Remove...").clicked() {
                        self.confirm = Some(Confirm::Remove(Component::Studio));
                    }
                }
                (Some(_), None) => {
                    if button(ui, !busy && release.is_some(), "Reinstall").clicked() {
                        action = Some((Component::Studio, "Reinstall"));
                    }
                    if button(ui, !busy, "Remove...").clicked() {
                        self.confirm = Some(Confirm::Remove(Component::Studio));
                    }
                }
                (None, _) => {
                    if button(ui, !busy && release.is_some(), "Install").clicked() {
                        action = Some((Component::Studio, "Install"));
                    }
                }
            });
            ui.end_row();

            ui.label(egui::RichText::new(Component::Sar.label()).strong());
            ui.vertical(|ui| {
                match (&components.sar, &available.sar) {
                    (Some(version), Some(next)) => {
                        ui.colored_label(ui.visuals().warn_fg_color, format!("{} installed, {next} is available", shown(version)));
                    }
                    (Some(version), None) => {
                        ui.label(format!("{} installed, up to date", shown(version)));
                    }
                    (None, _) if sar_in_release || components.studio.is_some() => {
                        ui.weak("Not installed. Builds .sar mod archives from the command line.");
                    }
                    (None, _) => {
                        ui.weak("Not installed. The latest release has no shade-sar download yet.");
                    }
                }
            });
            ui.horizontal(|ui| match (&components.sar, &available.sar) {
                (Some(_), next) => {
                    let label = next.as_ref().map_or_else(|| String::from("Reinstall"), |next| format!("Update to {next}"));
                    if button(ui, !busy && release.is_some(), label).clicked() {
                        action = Some((Component::Sar, if next.is_some() { "Update" } else { "Reinstall" }));
                    }
                    if button(ui, !busy, "Remove...").clicked() {
                        self.confirm = Some(Confirm::Remove(Component::Sar));
                    }
                }
                (None, _) => {
                    if button(ui, !busy && release.is_some(), "Install").on_hover_text("Installs the shade-sar that matches the installed Shade Studio.").clicked() {
                        action = Some((Component::Sar, "Install"));
                    }
                }
            });
            ui.end_row();

            ui.label(egui::RichText::new(Component::Rust.label()).strong());
            ui.vertical(|ui| self.rust_details(ui));
            ui.horizontal(|ui| {
                if self.rust_plan().is_some() && button(ui, !busy, "Install").clicked() {
                    action = Some((Component::Rust, "Install"));
                }
                let rustup = self.toolchain.as_ref().is_some_and(|toolchain| toolchain.rustup.is_some() && toolchain.rust.is_some());
                if rustup && button(ui, !busy, if self.rust_update == Some(true) { "Update" } else { "Check for updates" }).on_hover_text("Runs rustup update for the stable toolchain.").clicked() {
                    action = Some((Component::Rust, "Update"));
                }
                if self.rust_record.is_some() && button(ui, !busy, "Remove...").clicked() {
                    self.confirm = Some(Confirm::Remove(Component::Rust));
                }
            });
            ui.end_row();
        });
        ui.end_row();
        if let Some((component, verb)) = action {
            self.start_component(component, verb);
        }
    }

    fn notes(&self, ui: &mut egui::Ui) {
        let Some(release) = self.release().filter(|_| self.show_notes) else {
            return;
        };
        egui::Frame::group(ui.style()).show(ui, |ui| {
            egui::ScrollArea::vertical().id_salt("notes").max_height(170.0).auto_shrink([false, true]).show(ui, |ui| {
                render_notes(ui, &release.notes);
                if !release.page.is_empty() && ui.link("Open the release on GitHub").clicked() {
                    let _ = open::that_detached(&release.page);
                }
            });
        });
    }

    fn newer_installer(&self, ui: &mut egui::Ui) {
        let Some(release) = self.release() else {
            return;
        };
        if !release.offers_update(shade_update::VERSION) {
            return;
        }
        let Some(asset) = release.installer(Platform::current()) else {
            return;
        };
        ui.horizontal(|ui| {
            ui.colored_label(ui.visuals().warn_fg_color, format!("A newer installer ({}) is available. This one is {}.", release.version, shade_update::VERSION));
            if ui.link("Download it").clicked() {
                let _ = open::that_detached(&asset.url);
            }
        });
    }

    fn progress(&self, ui: &mut egui::Ui) {
        if let Some(busy) = &self.busy {
            ui.label(egui::RichText::new(&busy.title).strong());
            ui.label(&busy.stage);
            let bar = match busy.progress {
                Some((done, Some(total))) if total > 0 => {
                    egui::ProgressBar::new(done as f32 / total as f32).text(format!("{} of {}", format_size(done), format_size(total)))
                }
                Some((done, _)) => egui::ProgressBar::new(0.0).animate(true).text(format_size(done)),
                None => egui::ProgressBar::new(0.0).animate(true),
            };
            ui.add(bar.desired_width(ui.available_width()));
        }
        if let Some(error) = &self.error {
            ui.colored_label(ui.visuals().error_fg_color, error);
        }
        if let Some(success) = &self.success {
            ui.colored_label(egui::Color32::from_rgb(110, 200, 120), success);
        }
        if !self.log.is_empty() {
            egui::CollapsingHeader::new(format!("Details ({})", self.log.len())).id_salt("details").show(ui, |ui| {
                egui::ScrollArea::vertical().id_salt("log").max_height(120.0).stick_to_bottom(true).auto_shrink([false, true]).show(ui, |ui| {
                    for line in &self.log {
                        ui.add(egui::Label::new(egui::RichText::new(line).size(12.0)).wrap());
                    }
                });
            });
        }
    }

    fn checked(&self) -> bool {
        self.edited_at.is_none() && self.inspected.as_ref().is_some_and(|inspected| Some(&inspected.path) == self.chosen_path().as_ref())
    }

    fn install_buttons(&mut self, ui: &mut egui::Ui) {
        let blocked = self.inspected.as_ref().and_then(|inspected| inspected.check.blocked());
        let unconfirmed = self.inspected.as_ref().is_some_and(|inspected| inspected.check.needs_confirmation()) && !self.confirm_unrelated;
        let sar = self.sar && self.release().is_some_and(|release| release.sar(Platform::current()).is_some());
        let rust = self.rust && self.rust_plan().is_some();
        let label = match (self.studio, sar, rust, self.release()) {
            (false, false, false, _) => String::from("Nothing selected"),
            (true, _, _, Some(release)) => format!("Install Shade {}", release.version),
            (false, true, _, _) => String::from("Install shade-sar"),
            (false, false, true, _) => String::from("Install Rust"),
            _ => String::from("Install"),
        };
        let needs_folder = self.studio || sar;
        let folder_ready = !needs_folder || (self.dirs.is_some() && self.checked() && blocked.is_none() && !unconfirmed);
        let ready = (self.studio || sar || rust) && (self.release().is_some() || !needs_folder) && folder_ready;
        let response = primary(ui, ready, label);
        let response = if unconfirmed { response.on_disabled_hover_text("Confirm installing into a folder that isn't empty first.") } else { response };
        if response.clicked() {
            self.start_install();
        }
    }

    fn manage_buttons(&mut self, ui: &mut egui::Ui) {
        let available = self.available();
        let any = available.any() || self.rust_updates_with_all();
        if primary(ui, any, if any { "Update all" } else { "Everything is up to date" }).clicked() {
            self.start_update_all();
        }
        let studio = self.chosen_path().map(|path| InstallDir::new(path).studio());
        if let Some(studio) = studio.filter(|studio| studio.is_file())
            && ui.add(egui::Button::new("Launch Studio").min_size(egui::vec2(120.0, BUTTON_HEIGHT))).clicked()
        {
            match shade_update::launch(&studio, &[]) {
                Ok(()) => ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close),
                Err(error) => self.error = Some(format!("Could not open Shade Studio: {error}")),
            }
        }
        if ui.add(egui::Button::new("Uninstall everything...").min_size(egui::vec2(100.0, BUTTON_HEIGHT))).clicked() {
            self.confirm = Some(Confirm::Everything);
            self.remove_rust = true;
        }
    }

    fn buttons(&mut self, ui: &mut egui::Ui) {
        let busy = self.busy.is_some();
        ui.horizontal(|ui| {
            if let Some(busy) = &self.busy {
                if ui.button("Cancel").clicked() {
                    busy.cancel.store(true, Ordering::Relaxed);
                }
                return;
            }
            if self.managing() {
                self.manage_buttons(ui);
            } else {
                self.install_buttons(ui);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add(egui::Button::new("Close").min_size(egui::vec2(80.0, BUTTON_HEIGHT))).clicked() {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                }
            });
        });
        if !busy && let Some(confirm) = self.confirm {
            self.confirmation(ui, confirm);
        }
    }

    fn confirmation(&mut self, ui: &mut egui::Ui, confirm: Confirm) {
        let root = self.path_text.trim().to_string();
        let components = self.components().cloned().unwrap_or_default();
        egui::Frame::group(ui.style()).show(ui, |ui| {
            let question = match confirm {
                Confirm::Remove(Component::Studio) if components.sar.is_some() => {
                    format!("Remove Shade Studio, the engine source and the shortcuts from {root}? shade-sar stays installed. Projects and Studio settings are kept.")
                }
                Confirm::Remove(Component::Studio) => format!("Remove Shade Studio from {root} and its shortcuts? Nothing else is installed there, so the folder goes too. Projects and Studio settings are kept."),
                Confirm::Remove(Component::Sar) => format!("Remove shade-sar from {root} and the shade-sar command?"),
                Confirm::Remove(Component::Rust) => {
                    let homes = self.rust_record.as_ref().map(|record| format!("{} and {}", record.cargo_home.display(), record.rustup_home.display())).unwrap_or_default();
                    format!("Remove the Rust that Shade installed ({homes}) with rustup self uninstall? Everything in those folders goes, including tools you added with cargo install.")
                }
                Confirm::Everything => format!("Remove everything Shade installed in {root}: Shade Studio, the engine source, shade-sar, the shortcuts and the commands? Projects and Studio settings are kept."),
            };
            ui.label(question);
            if confirm == Confirm::Everything {
                match &self.rust_record {
                    Some(record) => {
                        ui.checkbox(&mut self.remove_rust, format!("Also remove the Rust that Shade installed ({})", record.cargo_home.display()));
                    }
                    None => {
                        ui.weak("Rust stays: Shade didn't install it.");
                    }
                }
            }
            ui.horizontal(|ui| {
                let label = match confirm {
                    Confirm::Everything => String::from("Remove everything"),
                    Confirm::Remove(component) => format!("Remove {}", component.label()),
                };
                if ui.button(label).clicked() {
                    self.confirm = None;
                    match confirm {
                        Confirm::Everything => self.start_uninstall(),
                        Confirm::Remove(component) => self.start_component(component, "Remove"),
                    }
                }
                if ui.button("Keep it").clicked() {
                    self.confirm = None;
                }
            });
        });
    }
}

fn link(ui: &mut egui::Ui, label: &str, url: &str) {
    if ui.link(label).on_hover_text(url).clicked() {
        let _ = open::that_detached(url);
    }
}

fn requirement_view(ui: &mut egui::Ui, requirement: &Requirement, good: egui::Color32, warn: egui::Color32) {
    ui.horizontal_wrapped(|ui| {
        ui.label(egui::RichText::new(&requirement.name).strong());
        match &requirement.found {
            Some(found) => {
                ui.colored_label(good, found);
            }
            None if requirement.required => {
                ui.colored_label(warn, "missing");
            }
            None => {
                ui.weak("not set up");
            }
        }
    });
    if requirement.ok() {
        return;
    }
    ui.indent(("requirement", &requirement.name), |ui| {
        ui.add(egui::Label::new(egui::RichText::new(&requirement.missing).weak()).wrap());
        for hint in &requirement.hints {
            ui.horizontal(|ui| {
                if ui.small_button("Copy").on_hover_text("Copy the command").clicked() {
                    ui.ctx().copy_text(hint.command.clone());
                }
                ui.add(egui::Label::new(egui::RichText::new(&hint.command).monospace().size(12.0)).wrap()).on_hover_text(&hint.label);
            });
        }
        if let Some((label, url)) = requirement.link {
            link(ui, label, url);
        }
    });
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
                    ui.label("  -");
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

impl eframe::App for InstallerApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.receive();
        if let Some(edited) = self.edited_at {
            if edited.elapsed() >= CHECK_DELAY {
                self.inspect();
            } else {
                ui.ctx().request_repaint_after(CHECK_DELAY);
            }
        }
        let busy = self.busy.is_some();
        let managing = self.managing();
        egui::CentralPanel::default_margins().show(ui, |ui| {
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                self.header(ui);
                ui.add_space(12.0);
                egui::Grid::new("installer").num_columns(2).spacing([16.0, 12.0]).show(ui, |ui| {
                    self.release_row(ui);
                    self.folder_row(ui, busy);
                    if managing {
                        self.manage_row(ui, busy);
                        if self.components().is_some_and(|components| components.studio.is_some()) {
                            self.shortcut_row(ui, busy, true);
                        }
                    } else {
                        self.relocate_row(ui, busy);
                        self.picker_row(ui, busy);
                        if self.studio {
                            self.shortcut_row(ui, busy, false);
                        }
                    }
                });
                self.notes(ui);
                ui.add_space(6.0);
                self.newer_installer(ui);
                ui.separator();
                self.progress(ui);
                ui.add_space(8.0);
                self.buttons(ui);
            });
        });
    }
}
