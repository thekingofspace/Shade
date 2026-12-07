use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use eframe::egui;
use shade_update::layout::{self, FolderCheck, FolderState, check_folder};
use shade_update::notes::{NoteLine, note_lines};
use shade_update::toolchain::{Requirement, RustPlan, Toolchain};
use shade_update::{Event, InstallDir, InstallOptions, Outcome, Platform, Release, Repository, RustOptions, ShortcutChoice, ShortcutDirs, format_size};

use crate::cli::Options;

const CHECK_DELAY: Duration = Duration::from_millis(300);
const FIELD_WIDTH: f32 = 380.0;

enum Message {
    Release(Result<Release, String>),
    Dirs(ShortcutDirs),
    Folder { path: PathBuf, check: FolderCheck, present: ShortcutChoice, running: bool },
    Event(Event),
    Finished(Result<Done, String>),
    Toolchain(Box<Toolchain>),
}

type RustResult = Option<Result<Vec<String>, String>>;

enum Done {
    Installed { outcome: Outcome, moved_from: Option<PathBuf>, rust: RustResult },
    Rust(Result<Vec<String>, String>),
    Uninstalled(PathBuf),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Relocate {
    Move,
    Keep,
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
}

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
    confirm_uninstall: bool,
    show_notes: bool,
    icon: Option<egui::TextureHandle>,
    toolchain: Option<Toolchain>,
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
    std::thread::spawn(move || send(&tx, &ctx, Message::Toolchain(Box::new(Toolchain::detect()))));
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
        .with_inner_size([680.0, 720.0])
        .with_min_inner_size([520.0, 460.0]);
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

impl InstallerApp {
    fn new(creation: &eframe::CreationContext, options: Options) -> Self {
        let ctx = creation.egui_ctx.clone();
        ctx.set_theme(egui::Theme::Dark);
        let (tx, rx) = channel();
        let repository = Repository::from_env();
        {
            let tx = tx.clone();
            let ctx = ctx.clone();
            let repository = repository.clone();
            std::thread::spawn(move || {
                let release = shade_update::github::fetch_latest(&repository).map_err(|error| error.to_string());
                send(&tx, &ctx, Message::Release(release));
            });
        }
        {
            let tx = tx.clone();
            let ctx = ctx.clone();
            std::thread::spawn(move || send(&tx, &ctx, Message::Dirs(ShortcutDirs::detect())));
        }
        detect_toolchain(&tx, &ctx);
        let root = options.dir.clone().or_else(InstallDir::preferred_root).unwrap_or_default();
        let existing = layout::remembered_root().map(InstallDir::new).filter(InstallDir::is_installed);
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
            confirm_uninstall: false,
            show_notes: false,
            icon,
            toolchain: None,
            rust: options.rust.unwrap_or(false),
            rust_touched: options.rust.is_some(),
        }
    }

    fn rust_plan(&self) -> Option<RustPlan> {
        let plan = self.toolchain.as_ref()?.rust_plan();
        (self.rust && plan.needs_action()).then_some(plan)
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
            send(&tx, &ctx, Message::Folder { path, check, present, running });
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
                Message::Folder { path, check, present, running } => {
                    if self.chosen_path().as_ref() != Some(&path) {
                        continue;
                    }
                    if !self.choice_touched {
                        self.choice = if matches!(check.state, FolderState::Installed { .. }) { present } else { ShortcutChoice::default() };
                    }
                    self.inspected = Some(Inspected { path, check, running });
                }
                Message::Event(event) => self.event(event),
                Message::Toolchain(toolchain) => {
                    if !self.rust_touched {
                        self.rust = toolchain.rust_plan().needs_action();
                    }
                    self.toolchain = Some(*toolchain);
                }
                Message::Finished(result) => {
                    self.busy = None;
                    match result {
                        Ok(Done::Installed { outcome, moved_from, rust }) => {
                            let root = self.chosen_path().unwrap_or_default();
                            let mut message = if outcome.replaced {
                                format!("Shade {} is installed in {}.", outcome.version, root.display())
                            } else {
                                format!("Shade {} was already installed in {}. Shortcuts were updated.", outcome.version, root.display())
                            };
                            if let Some(old) = moved_from {
                                message.push_str(&format!(" The old install in {} was removed.", old.display()));
                            }
                            match rust {
                                Some(Ok(notes)) => {
                                    message.push_str(" Rust is installed.");
                                    self.log.extend(notes);
                                }
                                Some(Err(error)) => self.error = Some(error),
                                None => {}
                            }
                            self.success = Some(message);
                            self.existing = Some(InstallDir::new(root));
                        }
                        Ok(Done::Rust(Ok(notes))) => {
                            self.success = Some(notes.first().cloned().map_or_else(|| String::from("Rust is installed."), |note| format!("Rust is installed. {note}")));
                            self.log.extend(notes);
                        }
                        Ok(Done::Rust(Err(error))) => self.error = Some(error),
                        Ok(Done::Uninstalled(root)) => {
                            self.success = Some(format!("Shade was removed from {}. Projects and Studio settings were kept.", root.display()));
                            if self.existing.as_ref().is_some_and(|existing| existing.root == root) {
                                self.existing = None;
                            }
                        }
                        Err(error) => self.error = Some(error),
                    }
                    self.edited_at = Some(Instant::now() - CHECK_DELAY);
                    self.toolchain = None;
                    self.rust_touched = false;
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

    fn installed_here(&self) -> Option<Option<String>> {
        match &self.inspected.as_ref()?.check.state {
            FolderState::Installed { version } => Some(version.clone()),
            _ => None,
        }
    }

    fn moving_from(&self) -> Option<InstallDir> {
        let path = self.chosen_path()?;
        self.existing.clone().filter(|existing| existing.root != path && existing.is_installed())
    }

    fn start_install(&mut self) {
        let (Some(path), Some(release), Some(dirs)) = (self.chosen_path(), self.release().cloned(), self.dirs.clone()) else {
            return;
        };
        let install = InstallDir::new(&path);
        let mut options = InstallOptions::new(install.clone());
        options.repository = self.repository.clone();
        let shortcut_dirs = dirs.clone();
        options.shortcuts = Some((self.choice, dirs));
        options.force = self.installed_here().flatten().is_some_and(|version| !release.offers_update(&version));
        let retire = (self.relocate == Relocate::Move).then(|| self.moving_from()).flatten();
        let rust_plan = self.rust_plan();
        let cancel = Arc::new(AtomicBool::new(false));
        self.busy = Some(Busy { title: format!("Installing Shade {}", release.version), stage: String::from("Starting"), progress: None, cancel: cancel.clone() });
        self.log.clear();
        self.error = None;
        self.success = None;
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let mut report = |event: Event| send(&tx, &ctx, Message::Event(event));
            let result = shade_update::install(&options, &release, &mut report, &cancel).map_err(|error| error.to_string()).and_then(|outcome| {
                let moved_from = match retire {
                    Some(old) => {
                        shade_update::install::retire(&old, &install, &shortcut_dirs, &mut report).map_err(|error| format!("Shade was installed, but the old install could not be removed: {error}"))?;
                        Some(old.root)
                    }
                    None => None,
                };
                if let Err(error) = layout::remember_root(Some(&install.root)) {
                    report(Event::Note(format!("Could not remember the install folder: {error}")));
                }
                let rust = rust_plan.map(|plan| setup_rust(&plan, &mut report, &cancel));
                Ok(Done::Installed { outcome, moved_from, rust })
            });
            send(&tx, &ctx, Message::Finished(result));
        });
    }

    fn start_rust(&mut self) {
        let Some(plan) = self.rust_plan() else {
            return;
        };
        let cancel = Arc::new(AtomicBool::new(false));
        self.busy = Some(Busy { title: String::from("Installing Rust"), stage: String::from("Starting"), progress: None, cancel: cancel.clone() });
        self.log.clear();
        self.error = None;
        self.success = None;
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let mut report = |event: Event| send(&tx, &ctx, Message::Event(event));
            let result = setup_rust(&plan, &mut report, &cancel);
            send(&tx, &ctx, Message::Finished(Ok(Done::Rust(result))));
        });
    }

    fn start_uninstall(&mut self) {
        let (Some(path), Some(dirs)) = (self.chosen_path(), self.dirs.clone()) else {
            return;
        };
        self.busy = Some(Busy { title: String::from("Removing Shade"), stage: String::from("Starting"), progress: None, cancel: Arc::new(AtomicBool::new(false)) });
        self.log.clear();
        self.error = None;
        self.success = None;
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let install = InstallDir::new(&path);
            let mut report = |event: Event| send(&tx, &ctx, Message::Event(event));
            let result = shade_update::uninstall(&install, &dirs, &mut report).map(|_| Done::Uninstalled(path)).map_err(|error| error.to_string());
            send(&tx, &ctx, Message::Finished(result));
        });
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
                ui.weak(format!("Installs Shade Studio, the player, the server and the engine source from GitHub ({}).", self.repository.slug));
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
                    let tx = self.tx.clone();
                    let ctx = self.ctx.clone();
                    let repository = self.repository.clone();
                    std::thread::spawn(move || {
                        let release = shade_update::github::fetch_latest(&repository).map_err(|error| error.to_string());
                        send(&tx, &ctx, Message::Release(release));
                    });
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
            FolderState::Installed { version } => {
                ui.weak(format!("Shade {} is installed here.", version.as_deref().unwrap_or("(unknown version)")));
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
        let Some(old) = self.moving_from() else {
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

    fn shortcut_row(&mut self, ui: &mut egui::Ui, busy: bool) {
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
            });
        });
        ui.end_row();
    }

    fn rust_row(&mut self, ui: &mut egui::Ui, busy: bool) {
        ui.label("Rust");
        ui.vertical(|ui| {
            let Some(toolchain) = &self.toolchain else {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.weak("Looking for Rust and a C compiler...");
                });
                return;
            };
            let plan = toolchain.rust_plan();
            let platform = toolchain.platform;
            let actionable = plan.needs_action();
            let mut wanted = self.rust && actionable;
            let toggle = ui.add_enabled(!busy && actionable, egui::Checkbox::new(&mut wanted, "Install Rust (rustup + cargo)"));
            let reason = match &plan {
                RustPlan::Ready => Some("Rust is already set up."),
                RustPlan::Manual(_) => Some("This Rust isn't managed by rustup, so the installer can't change it."),
                _ => None,
            };
            if let Some(reason) = reason {
                let _ = toggle.on_disabled_hover_text(reason);
            }
            if actionable && wanted != self.rust {
                self.rust = wanted;
                self.rust_touched = true;
            }
            let good = egui::Color32::from_rgb(110, 200, 120);
            let warn = ui.visuals().warn_fg_color;
            match (&plan, &toolchain.rust) {
                (RustPlan::Ready, Some(rust)) => {
                    let place = if rust.cargo.on_path { String::new() } else { format!(" in {}", rust.cargo.folder()) };
                    ui.colored_label(good, format!("Detected: {}{place}", rust.cargo.version));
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
                    let text = if self.rust { "Not found." } else { "Not found. Studio can't compile games until Rust is installed." };
                    ui.colored_label(warn, text);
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
        });
        ui.end_row();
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

    fn buttons(&mut self, ui: &mut egui::Ui) {
        let busy = self.busy.is_some();
        let installed = self.installed_here();
        let checked = self.edited_at.is_none() && self.inspected.as_ref().is_some_and(|inspected| Some(&inspected.path) == self.chosen_path().as_ref());
        let blocked = self.inspected.as_ref().and_then(|inspected| inspected.check.blocked());
        let unconfirmed = self.inspected.as_ref().is_some_and(|inspected| inspected.check.needs_confirmation()) && !self.confirm_unrelated;
        ui.horizontal(|ui| {
            if let Some(busy) = &self.busy {
                if ui.button("Cancel").clicked() {
                    busy.cancel.store(true, Ordering::Relaxed);
                }
                return;
            }
            let label = match (self.release(), &installed) {
                (None, _) => String::from("Install"),
                (Some(release), Some(Some(version))) if release.offers_update(version) => format!("Update to {}", release.version),
                (Some(release), Some(_)) => format!("Reinstall {}", release.version),
                (Some(release), None) => format!("Install Shade {}", release.version),
            };
            let ready = self.release().is_some() && self.dirs.is_some() && checked && blocked.is_none() && !unconfirmed;
            let primary = egui::Button::new(egui::RichText::new(label).strong().color(egui::Color32::WHITE)).fill(ui.visuals().selection.bg_fill).min_size(egui::vec2(150.0, 32.0));
            let install = ui.add_enabled(ready && !busy, primary);
            let install = if unconfirmed { install.on_disabled_hover_text("Confirm installing into a folder that isn't empty first.") } else { install };
            if install.clicked() {
                self.start_install();
            }
            if installed.is_some() && self.rust_plan().is_some() && ui.add_enabled(!busy, egui::Button::new("Install Rust only").min_size(egui::vec2(120.0, 32.0))).clicked() {
                self.start_rust();
            }
            if installed.is_some() {
                let studio = self.chosen_path().map(|path| InstallDir::new(path).studio());
                if let Some(studio) = studio.filter(|studio| studio.is_file())
                    && ui.add(egui::Button::new("Launch Studio").min_size(egui::vec2(120.0, 32.0))).clicked()
                {
                    match shade_update::launch(&studio, &[]) {
                        Ok(()) => ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close),
                        Err(error) => self.error = Some(format!("Could not open Shade Studio: {error}")),
                    }
                }
                if ui.add(egui::Button::new("Uninstall...").min_size(egui::vec2(100.0, 32.0))).clicked() {
                    self.confirm_uninstall = true;
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add(egui::Button::new("Close").min_size(egui::vec2(80.0, 32.0))).clicked() {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                }
            });
        });
        if self.confirm_uninstall && !busy {
            egui::Frame::group(ui.style()).show(ui, |ui| {
                let root = self.path_text.trim().to_string();
                ui.label(format!("Remove Shade from {root} and its shortcuts? Projects and Studio settings are kept."));
                ui.horizontal(|ui| {
                    if ui.button("Remove Shade").clicked() {
                        self.confirm_uninstall = false;
                        self.start_uninstall();
                    }
                    if ui.button("Keep it").clicked() {
                        self.confirm_uninstall = false;
                    }
                });
            });
        }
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
        egui::CentralPanel::default_margins().show(ui, |ui| {
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                self.header(ui);
                ui.add_space(12.0);
                egui::Grid::new("installer").num_columns(2).spacing([16.0, 12.0]).show(ui, |ui| {
                    self.release_row(ui);
                    self.folder_row(ui, busy);
                    self.relocate_row(ui, busy);
                    self.shortcut_row(ui, busy);
                    self.rust_row(ui, busy);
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
