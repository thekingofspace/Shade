use std::path::PathBuf;

use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use bevy_egui::{EguiContexts, egui};
use crossbeam_channel::{Receiver, Sender, unbounded};
use shade_core::ActiveGame;
use shade_core::scene::ActiveProject;

use crate::settings::{StudioSettings, describe_age};
use crate::state::{FolderPurpose, LoadedProject, StudioEvent, StudioState, load_project_in_background, pick_folder};
use crate::templates::{NewProject, Template};

struct NewProjectForm {
    name: String,
    author: String,
    version: String,
    icon: Option<PathBuf>,
    location: PathBuf,
    template: Template,
    error: Option<String>,
}

impl Default for NewProjectForm {
    fn default() -> Self {
        Self {
            name: String::new(),
            author: String::new(),
            version: String::from("0.1.0"),
            icon: None,
            location: crate::templates::default_location(),
            template: Template::Blank,
            error: None,
        }
    }
}

enum FormEvent {
    Icon(PathBuf),
    Location(PathBuf),
    Created(Result<PathBuf, String>),
}

type IconImage = Option<egui::ColorImage>;

#[derive(Resource)]
pub struct HomeState {
    events_tx: Sender<StudioEvent>,
    events_rx: Receiver<StudioEvent>,
    form_tx: Sender<FormEvent>,
    form_rx: Receiver<FormEvent>,
    icon_tx: Sender<(PathBuf, IconImage)>,
    icon_rx: Receiver<(PathBuf, IconImage)>,
    icons: std::collections::HashMap<PathBuf, Option<egui::TextureHandle>>,
    form: Option<NewProjectForm>,
    creating: bool,
    status: String,
    loading: bool,
    filter: String,
}

impl Default for HomeState {
    fn default() -> Self {
        let (events_tx, events_rx) = unbounded();
        let (form_tx, form_rx) = unbounded();
        let (icon_tx, icon_rx) = unbounded();
        Self {
            events_tx,
            events_rx,
            form_tx,
            form_rx,
            icon_tx,
            icon_rx,
            icons: Default::default(),
            form: None,
            creating: false,
            status: String::new(),
            loading: false,
            filter: String::new(),
        }
    }
}

fn load_icon(path: &std::path::Path) -> IconImage {
    let project = shade_core::project::Project::open(path).ok()?;
    let relative = project.settings().icon.clone();
    if relative.is_empty() {
        return None;
    }
    let bytes = std::fs::read(project.assets_dir().join(relative)).ok()?;
    let image = image::load_from_memory(&bytes).ok()?.thumbnail(88, 88).into_rgba8();
    let size = [image.width() as usize, image.height() as usize];
    Some(egui::ColorImage::from_rgba_unmultiplied(size, image.as_raw()))
}

fn request_icon(home: &mut HomeState, path: &std::path::Path) {
    if home.icons.contains_key(path) {
        return;
    }
    home.icons.insert(path.to_path_buf(), None);
    let sender = home.icon_tx.clone();
    let path = path.to_path_buf();
    shade_core::tasks::spawn_blocking(move || {
        let image = load_icon(&path);
        let _ = sender.send((path, image));
    });
}

enum CardAction {
    None,
    Open,
    Reveal,
    Remove,
}

const CARD_PADDING: f32 = 12.0;

type ExistsCache = std::collections::HashMap<PathBuf, (bool, std::time::Instant, bool)>;

static EXISTS: std::sync::LazyLock<std::sync::Mutex<ExistsCache>> = std::sync::LazyLock::new(Default::default);

fn exists_cached(path: PathBuf) -> bool {
    let Ok(mut cache) = EXISTS.lock() else {
        return true;
    };
    let stale = std::time::Instant::now().checked_sub(std::time::Duration::from_secs(60)).unwrap_or_else(std::time::Instant::now);
    let entry = cache.entry(path.clone()).or_insert((true, stale, false));
    if entry.1.elapsed() > std::time::Duration::from_secs(3) && !entry.2 {
        entry.2 = true;
        shade_core::tasks::spawn_blocking(move || {
            let exists = path.exists();
            if let Ok(mut cache) = EXISTS.lock() {
                cache.insert(path, (exists, std::time::Instant::now(), false));
            }
        });
    }
    entry.0
}

fn shorten(path: &std::path::Path, limit: usize) -> String {
    let text = path.display().to_string();
    let home = std::env::var("HOME").or_else(|_| std::env::var("USERPROFILE")).unwrap_or_default();
    let text = if !home.is_empty() && text.starts_with(&home) { format!("~{}", &text[home.len()..]) } else { text };
    let characters: Vec<char> = text.chars().collect();
    if characters.len() <= limit {
        return text;
    }
    let tail: String = characters[characters.len() - (limit - 1)..].iter().collect();
    format!("…{tail}")
}

fn recent_card(ui: &mut egui::Ui, recent: &crate::settings::RecentProject, width: f32, loading: bool, icon: Option<&egui::TextureHandle>) -> CardAction {
    use crate::ui::icons::{Icon, icon_button};
    let exists = exists_cached(recent.path.join(shade_core::project::PROJECT_FILE));
    let id = ui.make_persistent_id(("recent_card", &recent.path));
    let hovered = ui.data(|data| data.get_temp::<bool>(id).unwrap_or(false));
    let visuals = ui.visuals().clone();
    let fill = if hovered && exists { visuals.widgets.hovered.weak_bg_fill } else { visuals.faint_bg_color };
    let mut action = CardAction::None;
    let frame = egui::Frame::new()
        .fill(fill)
        .stroke(visuals.widgets.noninteractive.bg_stroke)
        .corner_radius(8.0)
        .inner_margin(egui::Margin::same(CARD_PADDING as i8));
    let card = egui::UiBuilder::new().id_salt(id.with("card")).sense(egui::Sense::click());
    let shown = ui.scope_builder(card, |ui| frame.show(ui, |ui| {
        ui.set_width(width - CARD_PADDING * 2.0 - 4.0);
        ui.horizontal(|ui| {
            let (badge, _) = ui.allocate_exact_size(egui::vec2(44.0, 44.0), egui::Sense::hover());
            match icon {
                Some(texture) => {
                    ui.painter().rect_filled(badge, 8.0, visuals.extreme_bg_color);
                    egui::Image::new(texture).corner_radius(8.0).fit_to_exact_size(badge.size()).paint_at(ui, badge);
                }
                None => {
                    ui.painter().rect_filled(badge, 8.0, if exists { visuals.selection.bg_fill } else { visuals.widgets.inactive.bg_fill });
                    let initial = recent.name.chars().next().map(|character| character.to_uppercase().to_string()).unwrap_or_default();
                    ui.painter().text(badge.center(), egui::Align2::CENTER_CENTER, initial, egui::FontId::proportional(22.0), egui::Color32::WHITE);
                }
            }
            ui.add_space(6.0);
            let buttons_width = 3.0 * 34.0;
            ui.vertical(|ui| {
                ui.set_width((ui.available_width() - buttons_width).max(80.0));
                ui.spacing_mut().item_spacing.y = 3.0;
                ui.add(egui::Label::new(egui::RichText::new(&recent.name).size(16.0).strong()).truncate());
                ui.add(egui::Label::new(egui::RichText::new(shorten(&recent.path, 72)).size(12.0).weak()).truncate());
                let detail = if exists { format!("Opened {}", describe_age(recent.opened)) } else { String::from("Folder not found") };
                let color = if exists { visuals.weak_text_color() } else { visuals.warn_fg_color };
                ui.label(egui::RichText::new(detail).size(11.0).color(color));
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                if icon_button(ui, Icon::Trash, 16.0, "Remove from recent projects", true).clicked() {
                    action = CardAction::Remove;
                }
                if icon_button(ui, Icon::FolderOpen, 16.0, "Show in folder", exists).clicked() && exists {
                    action = CardAction::Reveal;
                }
                if icon_button(ui, Icon::Play, 16.0, "Open project", exists && !loading).clicked() && exists && !loading {
                    action = CardAction::Open;
                }
            });
        });
    }));
    let response = shown.response;
    ui.data_mut(|data| data.insert_temp(id, response.contains_pointer()));
    if matches!(action, CardAction::None) && response.clicked() && exists && !loading {
        action = CardAction::Open;
    }
    response.on_hover_text(recent.path.display().to_string()).context_menu(|ui| {
        if ui.add_enabled(exists && !loading, egui::Button::new("Open")).clicked() {
            action = CardAction::Open;
            ui.close();
        }
        if ui.add_enabled(exists, egui::Button::new("Show in Folder")).clicked() {
            action = CardAction::Reveal;
            ui.close();
        }
        if ui.button("Copy Path").clicked() {
            ui.ctx().copy_text(recent.path.display().to_string());
            ui.close();
        }
        if ui.button("Remove from List").clicked() {
            action = CardAction::Remove;
            ui.close();
        }
    });
    action
}

impl HomeState {
    pub fn open(&mut self, path: PathBuf, create: bool) {
        self.loading = true;
        self.status = format!("Opening {}…", path.display());
        load_project_in_background(self.events_tx.clone(), path, create);
    }
}

pub fn enter_project(commands: &mut Commands, settings: &mut StudioSettings, loaded: LoadedProject, autoplay: bool) {
    settings.remember(&loaded.project);
    commands.insert_resource(ActiveProject {
        project: loaded.project.clone(),
        vfs: loaded.vfs.clone(),
        shared: loaded.shared.clone(),
        custom: loaded.custom.clone(),
        environment: Some(loaded.environment.clone()),
    });
    commands.insert_resource(ActiveGame(Some(loaded.game.clone())));
    let mut state = StudioState::new(loaded);
    state.autoplay = autoplay;
    commands.insert_resource(state);
}

fn new_project_window(ctx: &egui::Context, home: &mut HomeState) {
    let creating = home.creating;
    let form_tx = home.form_tx.clone();
    let Some(form) = home.form.as_mut() else {
        return;
    };
    let mut open = true;
    let mut create = false;
    let mut cancel = false;
    egui::Window::new("New Project").collapsible(false).resizable(false).default_width(520.0).anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0)).open(&mut open).show(ctx, |ui| {
        egui::Grid::new("new_project").num_columns(2).spacing([14.0, 10.0]).show(ui, |ui| {
            ui.label("Name");
            ui.add(egui::TextEdit::singleline(&mut form.name).hint_text("My Game").desired_width(320.0));
            ui.end_row();
            ui.label("Author");
            ui.add(egui::TextEdit::singleline(&mut form.author).hint_text("Who made it").desired_width(320.0));
            ui.end_row();
            ui.label("Version");
            ui.add(egui::TextEdit::singleline(&mut form.version).desired_width(120.0));
            ui.end_row();
            ui.label("Icon");
            ui.horizontal(|ui| {
                let label = form.icon.as_ref().and_then(|path| path.file_name()).map(|name| name.to_string_lossy().to_string()).unwrap_or_else(|| String::from("None"));
                ui.add(egui::Label::new(label).truncate());
                if ui.button("Choose…").clicked() {
                    let sender = form_tx.clone();
                    std::thread::spawn(move || {
                        if let Some(path) = rfd::FileDialog::new().set_title("Choose an icon").add_filter("Images", &["png", "jpg", "jpeg", "ico"]).pick_file() {
                            let _ = sender.send(FormEvent::Icon(path));
                        }
                    });
                }
                if form.icon.is_some() && ui.small_button("×").on_hover_text("No icon").clicked() {
                    form.icon = None;
                }
            });
            ui.end_row();
            ui.label("Location");
            ui.horizontal(|ui| {
                ui.add(egui::Label::new(form.location.display().to_string()).truncate());
                if ui.button("Browse…").clicked() {
                    let sender = form_tx.clone();
                    let start = form.location.clone();
                    std::thread::spawn(move || {
                        if let Some(path) = rfd::FileDialog::new().set_title("Where to create the project").set_directory(start).pick_folder() {
                            let _ = sender.send(FormEvent::Location(path));
                        }
                    });
                }
            });
            ui.end_row();
        });
        ui.add_space(8.0);
        ui.label(egui::RichText::new("Template").strong());
        for template in Template::ALL {
            ui.radio_value(&mut form.template, template, template.title()).on_hover_text(template.description());
            if form.template == template {
                ui.indent(template.title(), |ui| ui.weak(template.description()));
            }
        }
        ui.add_space(8.0);
        let name = form.name.trim().to_string();
        if !name.is_empty() {
            let options = NewProject { name: name.clone(), author: String::new(), version: String::new(), icon: None, location: form.location.clone(), template: form.template };
            ui.weak(format!("Creates {}", options.folder().display()));
        }
        if let Some(error) = &form.error {
            ui.colored_label(ui.visuals().error_fg_color, error);
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if ui.add_enabled(!name.is_empty() && !creating, egui::Button::new(if creating { "Creating…" } else { "Create" })).clicked() {
                create = true;
            }
            if ui.button("Cancel").clicked() {
                cancel = true;
            }
        });
    });
    if create {
        let options = NewProject {
            name: form.name.trim().to_string(),
            author: form.author.clone(),
            version: form.version.clone(),
            icon: form.icon.clone(),
            location: form.location.clone(),
            template: form.template,
        };
        form.error = None;
        home.creating = true;
        shade_core::tasks::spawn_blocking(move || {
            let _ = form_tx.send(FormEvent::Created(crate::templates::create(&options)));
        });
    }
    if (cancel || !open) && !creating {
        home.form = None;
    }
}

pub fn home_ui(
    mut contexts: EguiContexts,
    mut home: ResMut<HomeState>,
    mut settings: ResMut<StudioSettings>,
    mut windows: Query<&mut Window, With<PrimaryWindow>>,
    mut commands: Commands,
    mut updates: ResMut<crate::updates::Updates>,
    time: Res<Time>,
    mut appearance: ResMut<crate::appearance::Appearance>,
    output: Res<shade_core::output::OutputSink>,
) -> Result {
    let ctx = contexts.ctx_mut()?.clone();
    crate::ui::apply_appearance(&ctx, &settings, &mut appearance, &output);
    updates.tick(&mut settings, time.delta_secs());
    for event in home.events_rx.try_iter().collect::<Vec<_>>() {
        match event {
            StudioEvent::FolderPicked { purpose, path: Some(path) } => home.open(path, purpose == FolderPurpose::NewProject),
            StudioEvent::ProjectLoaded(Ok(loaded)) => {
                home.loading = false;
                home.status.clear();
                home.icons.clear();
                enter_project(&mut commands, &mut settings, *loaded, false);
                return Ok(());
            }
            StudioEvent::ProjectLoaded(Err(message)) => {
                home.loading = false;
                home.status = message;
            }
            _ => {}
        }
    }
    for event in home.form_rx.try_iter().collect::<Vec<_>>() {
        match event {
            FormEvent::Icon(path) => {
                if let Some(form) = home.form.as_mut() {
                    form.icon = Some(path);
                }
            }
            FormEvent::Location(path) => {
                if let Some(form) = home.form.as_mut() {
                    form.location = path;
                }
            }
            FormEvent::Created(Ok(path)) => {
                home.creating = false;
                home.form = None;
                home.open(path, false);
            }
            FormEvent::Created(Err(message)) => {
                home.creating = false;
                if let Some(form) = home.form.as_mut() {
                    form.error = Some(message);
                }
            }
        }
    }
    for (path, image) in home.icon_rx.try_iter().collect::<Vec<_>>() {
        let texture = image.map(|image| ctx.load_texture(format!("project-icon-{}", path.display()), image, egui::TextureOptions::LINEAR));
        home.icons.insert(path, texture);
    }
    let paths: Vec<PathBuf> = settings.recent.iter().map(|recent| recent.path.clone()).collect();
    for path in &paths {
        request_icon(&mut home, path);
    }
    if let Ok(mut window) = windows.single_mut()
        && window.title != "Shade Studio"
    {
        window.title = String::from("Shade Studio");
    }
    let mut open: Option<PathBuf> = None;
    let mut forget: Option<PathBuf> = None;
    let mut reveal: Option<PathBuf> = None;
    egui::CentralPanel::default_margins().show(&mut egui::Ui::new(
        ctx.clone(),
        "home".into(),
        egui::UiBuilder::new().max_rect(ctx.viewport_rect()),
    ), |ui| {
        ui.vertical_centered(|ui| {
            ui.add_space(48.0);
            ui.heading(egui::RichText::new("Shade Studio").size(34.0).strong());
            ui.weak(format!("Version {}", env!("CARGO_PKG_VERSION")));
            updates.home_status(ui);
            ui.add_space(18.0);
            ui.horizontal(|ui| {
                ui.add_space((ui.available_width() - 280.0).max(0.0) / 2.0);
                let enabled = !home.loading;
                if ui.add_enabled(enabled, egui::Button::new("📄 New Project…").min_size(egui::vec2(130.0, 36.0))).clicked() {
                    home.form = Some(NewProjectForm::default());
                }
                if ui.add_enabled(enabled, egui::Button::new("📂 Open Project…").min_size(egui::vec2(130.0, 36.0))).clicked() {
                    pick_folder(home.events_tx.clone(), FolderPurpose::OpenProject, None);
                }
            });
            if !home.status.is_empty() {
                ui.add_space(8.0);
                ui.label(&home.status);
            }
            ui.add_space(28.0);
        });
        let width = 680.0_f32.min(ui.available_width() - 32.0);
        let available = ui.available_rect_before_wrap();
        let column = egui::Rect::from_min_size(
            egui::pos2(available.center().x - width / 2.0, available.top()),
            egui::vec2(width, available.height()),
        );
        ui.scope_builder(egui::UiBuilder::new().max_rect(column), |ui| {
            {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("Recent Projects").size(18.0).strong());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.add(egui::TextEdit::singleline(&mut home.filter).hint_text("🔍 Filter").desired_width(180.0));
                    });
                });
                ui.add_space(6.0);
                if settings.recent.is_empty() {
                    ui.add_space(12.0);
                    ui.vertical_centered(|ui| ui.weak("Projects you open will appear here."));
                }
                let query = home.filter.trim().to_lowercase();
                let loading = home.loading;
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    ui.add_space(2.0);
                    for recent in settings.recent.iter().filter(|recent| {
                        query.is_empty()
                            || recent.name.to_lowercase().contains(&query)
                            || recent.path.to_string_lossy().to_lowercase().contains(&query)
                    }) {
                        let icon = home.icons.get(&recent.path).and_then(Option::as_ref);
                        match recent_card(ui, recent, width, loading, icon) {
                            CardAction::Open => open = Some(recent.path.clone()),
                            CardAction::Reveal => reveal = Some(recent.path.clone()),
                            CardAction::Remove => forget = Some(recent.path.clone()),
                            CardAction::None => {}
                        }
                        ui.add_space(8.0);
                    }
                });
            }
        });
    });
    new_project_window(&ctx, &mut home);
    if let Some(binary) = updates.show(&ctx, &mut settings) {
        match shade_update::launch(&binary, &[]) {
            Ok(()) => {
                settings.save_in_background();
                commands.write_message(AppExit::Success);
            }
            Err(error) => home.status = format!("Could not start {}: {error}", binary.display()),
        }
    }
    if let Some(path) = forget {
        settings.forget(&path);
    }
    if let Some(path) = reveal {
        std::thread::spawn(move || {
            let _ = open::that(path);
        });
    }
    if let Some(path) = open {
        home.open(path, false);
    }
    Ok(())
}
