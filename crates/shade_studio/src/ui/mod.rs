mod assets;
mod collision_groups;
mod compile_window;
mod expose_section;
mod roblox_report;
mod explorer;
pub mod icons;
mod menu;
pub mod output;
mod properties;
mod settings;

pub use settings::apply_appearance;

use std::path::{Path, PathBuf};

use bevy::camera::Viewport;
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use bevy_egui::{EguiContexts, egui};
use shade_core::environment::{EnvironmentKey, EnvironmentScope};
use shade_core::instance::{ClassDescriptor, ClassExt, ClassHandle, Instance, Variant};
use shade_core::layout::{desired_script_path, template_for};
use shade_core::output::OutputSink;
use shade_core::project::{MODEL_EXTENSION, ProjectSettings, encode_model, is_valid_scene_name};
use shade_core::scene::{ActiveProject, ClientNetwork, SceneDirector};
use shade_core::scripting::ScriptRuntimeSlot;
use shade_core::tasks::spawn_blocking;
use shade_core::{ActiveGame, CameraInputSettings, GameCamera};

use crate::history::Edit;
use crate::settings::StudioSettings;
use crate::state::{FolderPurpose, Navigation, StudioEvent, StudioModal, StudioState};
use crate::{compile, play};

const ASSET_SCAN_INTERVAL: f32 = 2.0;
const SCRIPT_RENAME_DELAY: std::time::Duration = std::time::Duration::from_millis(600);
const MIN_LAYOUT_HEIGHT: f32 = 400.0;

#[derive(SystemParam)]
pub struct StudioContext<'w> {
    pub state: ResMut<'w, StudioState>,
    pub settings: ResMut<'w, StudioSettings>,
    pub active: ResMut<'w, ActiveGame>,
    pub runtime: ResMut<'w, ScriptRuntimeSlot>,
    pub boot: ResMut<'w, shade_core::scripting::BootRuntimeSlot>,
    pub director: Res<'w, SceneDirector>,
    pub network: ResMut<'w, ClientNetwork>,
    pub output: Res<'w, OutputSink>,
    pub camera_input: ResMut<'w, CameraInputSettings>,
    pub project: ResMut<'w, ActiveProject>,
    pub simulation: ResMut<'w, shade_core::SimulationSettings>,
    pub keys: Res<'w, ButtonInput<KeyCode>>,
    pub input: ResMut<'w, shade_core::input::InputCapture>,
    pub graphs: ResMut<'w, shade_core::render::shad::ShaderGraphs>,
    pub appearance: ResMut<'w, crate::appearance::Appearance>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CodeTemplate {
    Surface,
    Medium,
    Post,
}

#[derive(Clone)]
pub struct DraggedInstance(pub Instance);

pub enum Action {
    Select(Option<Instance>),
    ToggleSelect(Instance),
    SelectMany(Vec<Instance>, bool),
    Modelling(crate::modelling::Command),
    Insert { class: &'static ClassDescriptor, parent: Option<Instance> },
    BeginPick(Instance, &'static str),
    BeginAssetPick(Instance, crate::state::PickTarget, shade_core::instance::AssetFilter),
    SetShaderParameter { instance: Instance, name: String, value: Option<shade_core::shading::parameters::ShaderParameter> },
    SetShaderTexture { instance: Instance, name: String, path: Option<String> },
    FinishAssetPick(String),
    OpenAnimationEditor(Option<PathBuf>),
    FinishPick(Instance),
    CancelPick,
    BeginRename(Instance),
    BeginRenameText(Instance, String),
    Rename(Instance, String),
    CancelRename,
    Duplicate(Instance),
    Delete(Instance),
    Reparent { child: Instance, parent: Instance },
    SetProperty { instance: Instance, property: &'static str, value: Variant },
    ExportModel(Instance),
    ExportSar(Instance),
    OpenScript(Instance),
    OpenPath(PathBuf),
    OpenSource { path: PathBuf, line: u32 },
    OpenUrl(&'static str),
    Save,
    Play,
    Stop,
    Compile,
    CancelCompile,
    ShowCompile(bool),
    ReloadExtensions { force: bool },
    QuitForRestart,
    CompileTo { windows: bool, linux: bool },
    NewProject,
    OpenProject,
    CloseProject,
    OpenScene(String),
    NewScene,
    CreateScene(String),
    SetStartScene(String),
    NewExtension,
    NewClass,
    CreateClass(String),
    NewEnum,
    CreateEnum(String),
    NewTrait,
    CreateTrait(String),
    NewGlobal,
    CreateGlobal(String),
    CreateExtension(String),
    RefreshAssets,
    OpenSettings,
    SaveProjectSettings(String, ProjectSettings),
    SavePackSecret(String),
    SetEnvironment { name: String, value: String, scope: EnvironmentScope },
    SetEnvironmentScope(String, EnvironmentScope),
    RemoveEnvironment(String),
    About,
    Exit,
    Navigate(Navigation),
    DiscardAndContinue,
    SaveAndContinue,
    CloseModal,
    TogglePanel(&'static str),
    SetRibbon(crate::state::RibbonTab),
    OpenShader(PathBuf),
    NewShader(PathBuf),
    OpenSoundGraph(PathBuf),
    NewSoundGraph(PathBuf),
    OpenTerrainGraph(PathBuf),
    NewTerrainGraph(PathBuf, String),
    NewDataFile { folder: PathBuf, extension: &'static str },
    ImportFiles(PathBuf),
    RequestDeleteAsset(PathBuf),
    SetAttribute { instance: Instance, name: String, value: Option<Variant> },
    SetTag { instance: Instance, tag: String, present: bool },
    ImportRoblox,
    ExportRoblox,
    CloseRobloxReport,
    SetExposeLiteral { script: Instance, key: String, value: shade_core::scripting::expose_source::ExposeValue },
    SetExposeOverride { instance: Instance, key: String, literal: Option<String> },
    BeginExposePick { target: Instance, key: String },
    ClearExposeInstance { target: Instance, key: String },
    ExposeDraft { key: String, value: Option<shade_core::scripting::expose_source::ExposeValue> },
    ToggleCollisionGroups,
    OpenPackages,
    EnsurePhysicsService,
    EditCollisionGroups { service: Instance, groups: shade_core::instance::collision::CollisionGroups, retag: Vec<(Instance, String)> },
    AssignCollisionGroup { parts: Vec<Instance>, group: String },
    DeleteAsset(PathBuf),
    NewCodeShader(PathBuf, CodeTemplate),
    InsertModel { path: PathBuf, mesh: Option<String> },
    Reveal(Instance),
    ClearReveal,
    Undo,
    Redo,
    ReloadPlugins,
}

pub fn studio_ui(
    mut contexts: EguiContexts,
    mut context: StudioContext,
    mut cameras: Query<&mut Camera, With<GameCamera>>,
    mut windows: Query<&mut Window, With<PrimaryWindow>>,
    mut commands: Commands,
    time: Res<Time>,
    mut updates: ResMut<crate::updates::Updates>,
) -> Result {
    let ctx = contexts.ctx_mut()?.clone();
    settings::apply_appearance(&ctx, &context.settings, &mut context.appearance, &context.output);
    updates.tick(&mut context.settings, time.delta_secs());
    if ctx.viewport_rect().height() < MIN_LAYOUT_HEIGHT {
        return Ok(());
    }
    let mut actions = Vec::new();
    if std::mem::take(&mut context.state.autoplay) {
        actions.push(Action::Play);
    }
    poll_events(&mut context, &mut actions);
    context.state.scan_cooldown -= time.delta_secs();
    if context.state.scan_cooldown <= 0.0 {
        context.state.scan_cooldown = ASSET_SCAN_INTERVAL;
        context.state.refresh_assets();
    }
    service_ipc(&mut context, &mut actions);
    context.state.sourcemap_timer -= time.delta_secs();
    if context.state.sourcemap_timer <= 0.0 {
        context.state.sourcemap_timer = SOURCEMAP_INTERVAL;
        crate::ipc::write_sourcemap(&mut context, false);
    }
    play::step_server(&mut context, time.delta_secs_f64());
    context.state.run_due_relayout();
    crate::script_sync::tick(&mut context, time.delta_secs());
    crate::class_sync::tick(&mut context, time.delta_secs());
    crate::file_sync::tick(&mut context, time.delta_secs());
    crate::extension_reload::tick(&ctx, &mut context, time.delta_secs(), &mut actions);
    if !context.state.is_playing() {
        let state = &mut *context.state;
        state.command_bar.step(time.delta_secs_f64(), [&state.edit_game, &state.shared_tree, &state.server_tree, &state.custom_tree]);
    }
    crate::plugins::tick(&mut context, time.delta_secs_f64());
    crate::packages::tick(&mut context);
    if play::shutdown_requested(&context) {
        actions.push(Action::Stop);
    }

    let mut root = egui::Ui::new(
        ctx.clone(),
        "studio".into(),
        egui::UiBuilder::new().layer_id(egui::LayerId::background()).max_rect(ctx.viewport_rect()),
    );
    let layout = context.settings.layout.clone();
    egui::Panel::top("menu_bar").show(&mut root, |ui| menu::menu_bar(ui, &context.state, &context.settings, &mut updates, &mut actions));
    egui::Panel::top("ribbon").show(&mut root, |ui| menu::ribbon(ui, &context.state, &mut actions));
    let mut measured = layout.clone();
    if layout.show_output {
        let response = egui::Panel::bottom("output")
            .resizable(true)
            .default_size(layout.output_height)
            .show(&mut root, |ui| output::output_panel(ui, &mut context));
        measured.output_height = response.response.rect.height();
    }
    if layout.show_assets {
        let response = egui::Panel::left("asset_browser")
            .resizable(true)
            .default_size(layout.assets_width)
            .show(&mut root, |ui| assets::asset_browser(ui, &context.state, &mut actions));
        measured.assets_width = response.response.rect.width();
    }
    if layout.show_properties {
        let root = context.project.vfs.root().to_path_buf();
        properties::refresh_shader_panel(&mut context.state, &mut context.graphs, &root);
        crate::expose_panel::refresh(&mut context);
    }
    if layout.show_explorer || layout.show_properties {
        let response = egui::Panel::right("inspector").resizable(true).default_size(layout.inspector_width).show(&mut root, |ui| {
            let mut properties_height = None;
            if layout.show_properties {
                let response = egui::Panel::bottom("properties")
                    .resizable(true)
                    .default_size(layout.properties_height)
                    .min_size(120.0)
                    .max_size((ui.available_height() - 140.0).max(120.0))
                    .show(ui, |ui| properties::properties_panel(ui, &context.state, &mut actions));
                properties_height = Some(response.response.rect.height());
            }
            if layout.show_explorer {
                explorer::explorer_panel(ui, &context.state, &mut actions);
            }
            properties_height
        });
        measured.inspector_width = response.response.rect.width();
        if let Some(height) = response.inner {
            measured.properties_height = height;
        }
    }
    if !layout.show_explorer {
        explorer::forget(&ctx);
    }
    store_layout(&mut context.settings, &layout, measured);
    let viewport = root.available_rect_before_wrap();
    viewport_area(&mut root, &mut context, viewport, &mut actions);
    settings::settings_window(&ctx, &mut context.state, &mut context.settings, &mut context.appearance, &mut actions);
    settings::support_window(&ctx, &mut context.state, &mut actions);
    shader_windows(&ctx, &mut context);
    sound_graph_windows(&ctx, &mut context);
    terrain_graph_windows(&ctx, &mut context, &mut actions);
    collision_groups::collision_groups_window(&ctx, &context.state, &mut actions);
    compile_window::compile_window(&ctx, &context.state, viewport, &mut actions);
    crate::packages::window(&ctx, &mut context, &mut actions);
    roblox_report::report_window(&ctx, &context.state, &mut actions);
    crate::plugins::widget_windows(&ctx, &mut contexts, &mut context);
    animation_window(&ctx, &mut context);
    if let Some(binary) = updates.show(&ctx, &mut context.settings) {
        actions.push(Action::Navigate(Navigation::Restart(binary)));
    }
    show_modal(&ctx, &mut context.state, &mut actions);
    restart_modal(&ctx, &context.state);
    let control = context.keys.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight, KeyCode::SuperLeft, KeyCode::SuperRight]);
    let save_pressed = control && context.keys.just_pressed(KeyCode::KeyS);
    shortcuts(&ctx, &context.state, save_pressed, &mut actions);

    if let Ok(mut window) = windows.single_mut() {
        let scale = window.scale_factor() * ctx.zoom_factor();
        let title = format!(
            "Shade Studio - {} - {}{}{}",
            context.state.project.name(),
            context.state.scene,
            if context.state.dirty { "*" } else { "" },
            if context.state.is_playing() { " [Playing]" } else { "" }
        );
        if window.title != title {
            window.title = title;
        }
        if let Ok(mut camera) = cameras.single_mut() {
            let position = UVec2::new((viewport.min.x * scale).max(0.0) as u32, (viewport.min.y * scale).max(0.0) as u32);
            let size = UVec2::new((viewport.width() * scale).max(1.0) as u32, (viewport.height() * scale).max(1.0) as u32);
            let limit = UVec2::new(window.physical_width(), window.physical_height());
            let size = size.min(limit.saturating_sub(position)).max(UVec2::ONE);
            camera.viewport = Some(Viewport { physical_position: position, physical_size: size, ..default() });
        }
    }

    for action in actions {
        apply(&mut context, action, &mut commands);
    }
    Ok(())
}

pub fn explorer_collapse_id(uuid: uuid::Uuid) -> egui::Id {
    egui::Id::new(("explorer", uuid))
}

fn restart_modal(ctx: &egui::Context, state: &StudioState) {
    let crate::extension_reload::Phase::Restarting { started } = &state.reload.phase else {
        return;
    };
    egui::Modal::new(egui::Id::new("extension_restart")).show(ctx, |ui| {
        ui.set_min_width(340.0);
        ui.heading("Reloading extensions");
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(format!("Starting the rebuilt Studio… {} s", started.elapsed().as_secs()));
        });
        ui.weak("Unsaved changes, the camera, selection and layout move over to it. This window closes once it is running.");
    });
    ctx.request_repaint_after(std::time::Duration::from_millis(250));
}

const SOURCEMAP_INTERVAL: f32 = 1.0;
const IPC_REQUESTS_PER_FRAME: usize = 64;

fn service_ipc(context: &mut StudioContext, actions: &mut Vec<Action>) {
    if context.state.ipc.is_none() {
        context.state.ipc = Some(crate::ipc::IpcServer::start(context.state.project.root()));
    }
    for _ in 0..IPC_REQUESTS_PER_FRAME {
        let Some(request) = context.state.ipc.as_ref().and_then(crate::ipc::IpcServer::next) else {
            break;
        };
        if request.action.starts_with("packages_") && !context.state.reload.restarting() {
            crate::packages::ipc(context, &request.action, &request.args, request.reply);
            continue;
        }
        let result = crate::ipc::handle(context, actions, &request.action, &request.args);
        let _ = request.reply.send(result);
    }
}

fn store_layout(settings: &mut StudioSettings, before: &crate::settings::PanelLayout, measured: crate::settings::PanelLayout) {
    let changed = |a: f32, b: f32| (a - b).abs() > 0.5;
    if changed(before.output_height, measured.output_height)
        || changed(before.assets_width, measured.assets_width)
        || changed(before.inspector_width, measured.inspector_width)
        || changed(before.properties_height, measured.properties_height)
    {
        settings.layout.output_height = measured.output_height;
        settings.layout.assets_width = measured.assets_width;
        settings.layout.inspector_width = measured.inspector_width;
        settings.layout.properties_height = measured.properties_height;
    }
}

fn viewport_area(ui: &mut egui::Ui, context: &mut StudioContext, rect: egui::Rect, actions: &mut Vec<Action>) {
    let response = ui.allocate_rect(rect, egui::Sense::click_and_drag());
    let secondary_down = ui.ctx().input(|input| input.pointer.secondary_down());
    if response.hovered() && secondary_down {
        context.state.looking = true;
    }
    if !secondary_down {
        context.state.looking = false;
    }
    let typing = ui.ctx().egui_wants_keyboard_input();
    context.camera_input.enabled = (response.hovered() || context.state.looking) && !typing;
    if std::mem::take(&mut context.camera_input.speed_changed) {
        context.state.status = format!("Camera speed: {:.1} studs/s", context.camera_input.move_speed);
    }
    let playing = context.state.is_playing();
    if playing && (response.clicked() || response.drag_started() || response.secondary_clicked()) {
        context.state.game_focus = true;
    }
    let released = ui.input(|input| input.key_pressed(egui::Key::Escape)) || (ui.input(|input| input.pointer.any_pressed()) && !response.hovered());
    if released || !playing {
        context.state.game_focus = false;
    }
    let zoom = ui.ctx().zoom_factor();
    context.input.enabled = playing && context.state.game_focus;
    context.input.gui = (response.hovered() || context.state.looking) && !typing;
    context.input.processed = typing;
    context.input.viewport = Some(Rect::from_corners(Vec2::new(rect.min.x, rect.min.y) * zoom, Vec2::new(rect.max.x, rect.max.y) * zoom));
    crate::gui_editor::viewport(ui, context, &response, zoom, actions);
    crate::modelling::viewport(ui, context, &response, actions);
    if context.state.data_model().and_then(|game| game.current_camera()).is_none() {
        ui.painter().text(
            rect.left_bottom() + egui::vec2(8.0, -8.0),
            egui::Align2::LEFT_BOTTOM,
            "No CurrentCamera in Workspace",
            egui::FontId::proportional(12.0),
            egui::Color32::from_white_alpha(160),
        );
    }
}

fn shortcuts(ctx: &egui::Context, state: &StudioState, save_pressed: bool, actions: &mut Vec<Action>) {
    use egui::{Key, KeyboardShortcut, Modifiers};
    if (state.picking.is_some() || state.asset_picking.is_some()) && ctx.input(|input| input.key_pressed(egui::Key::Escape)) {
        actions.push(Action::CancelPick);
    }
    ctx.input_mut(|input| input.consume_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND, Key::S)));
    if save_pressed && !matches!(state.modal, Some(crate::state::StudioModal::UnsavedChanges(_))) {
        actions.push(Action::Save);
    }
    if ctx.egui_wants_keyboard_input() || state.modal.is_some() {
        return;
    }
    crate::modelling::shortcuts(ctx, actions);
    let pressed = |modifiers: Modifiers, key: Key| ctx.input_mut(|input| input.consume_shortcut(&KeyboardShortcut::new(modifiers, key)));
    if pressed(Modifiers::COMMAND | Modifiers::SHIFT, Key::R) {
        actions.push(Action::ReloadExtensions { force: false });
    }
    if pressed(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z) || pressed(Modifiers::COMMAND, Key::Y) {
        actions.push(Action::Redo);
    } else if pressed(Modifiers::COMMAND, Key::Z) {
        actions.push(Action::Undo);
    }
    if pressed(Modifiers::SHIFT, Key::F5) {
        actions.push(Action::Stop);
    } else if pressed(Modifiers::NONE, Key::F5) {
        actions.push(if state.is_playing() { Action::Stop } else { Action::Play });
    }
    if let Some(selection) = state.selection.clone().filter(|selection| selection.is_identity_locked() && shade_core::custom::service_locked_reason(selection).is_some()) {
        if pressed(Modifiers::NONE, Key::Delete) {
            actions.push(Action::Delete(selection.clone()));
        }
        if pressed(Modifiers::NONE, Key::F2) || pressed(Modifiers::COMMAND, Key::R) {
            actions.push(Action::BeginRename(selection));
        }
    }
    if let Some(selection) = state.selection.clone().filter(|selection| !selection.is_identity_locked()) {
        if pressed(Modifiers::NONE, Key::Delete) {
            actions.push(Action::Delete(selection.clone()));
        }
        if pressed(Modifiers::COMMAND, Key::D) {
            actions.push(Action::Duplicate(selection.clone()));
        }
        if pressed(Modifiers::NONE, Key::F2) || pressed(Modifiers::COMMAND, Key::R) {
            actions.push(Action::BeginRename(selection));
        }
    }
}

fn name_prompt(ui: &mut egui::Ui, title: &str, name: &mut String, error: &Option<String>, submit: impl FnOnce(String) -> Action, actions: &mut Vec<Action>) {
    ui.heading(title);
    let field = ui.text_edit_singleline(name);
    field.request_focus();
    if let Some(error) = error {
        ui.colored_label(crate::appearance::palette(ui.ctx()).error, error.as_str());
    }
    ui.horizontal(|ui| {
        let entered = field.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
        if ui.button("Create").clicked() || entered {
            actions.push(submit(name.trim().to_string()));
        }
        if ui.button("Cancel").clicked() {
            actions.push(Action::CloseModal);
        }
    });
}

fn show_modal(ctx: &egui::Context, state: &mut StudioState, actions: &mut Vec<Action>) {
    let Some(modal) = &mut state.modal else {
        return;
    };
    let response = egui::Modal::new(egui::Id::new("studio_modal")).show(ctx, |ui| {
        ui.set_min_width(340.0);
        match modal {
            StudioModal::UnsavedChanges(_) => {
                ui.heading("Unsaved changes");
                ui.label("Save the current scene before continuing?");
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button("Save").clicked() {
                        actions.push(Action::SaveAndContinue);
                    }
                    if ui.button("Don't Save").clicked() {
                        actions.push(Action::DiscardAndContinue);
                    }
                    if ui.button("Cancel").clicked() {
                        actions.push(Action::CloseModal);
                    }
                });
            }
            StudioModal::NewScene { name, error } => name_prompt(ui, "New Scene", name, error, Action::CreateScene, actions),
            StudioModal::NewExtension { name, error } => {
                ui.label("Creates a Rust crate in the project's extensions folder. It is compiled into the game and server.");
                name_prompt(ui, "New Extension", name, error, Action::CreateExtension, actions);
            }
            StudioModal::NewClass { name, error } => {
                ui.label("Creates classes/<Name>.class and classes/<Name>/unit.luau. The class shows up in Insert once it loads.");
                name_prompt(ui, "New Class", name, error, Action::CreateClass, actions);
            }
            StudioModal::NewTrait { name, error } => {
                ui.label("Creates classes/<Name>.trait and a classes/<Name>/unit.luau with default methods. Classes use it with `implements <Name>`.");
                name_prompt(ui, "New Trait", name, error, Action::CreateTrait, actions);
            }
            StudioModal::NewEnum { name, error } => {
                ui.label("Creates classes/<Name>.enum. Scripts use it as Enum.<Name> and .class files as a property type.");
                name_prompt(ui, "New Enum", name, error, Action::CreateEnum, actions);
            }
            StudioModal::NewGlobal { name, error } => {
                ui.label("Creates classes/<Name>.global and classes/<Name>/unit.luau. Every script, module and unit can then use <Name>; the unit returns its value.");
                name_prompt(ui, "New Global", name, error, Action::CreateGlobal, actions);
            }
            StudioModal::About => {
                ui.heading("Shade Studio");
                ui.label(format!("Version {}", env!("CARGO_PKG_VERSION")));
                ui.label("Luau scripting with mlua, rendering with Bevy.");
                if ui.button("Close").clicked() {
                    actions.push(Action::CloseModal);
                }
            }
            StudioModal::Error(message) => {
                ui.heading("Something went wrong");
                ui.label(message.as_str());
                if ui.button("OK").clicked() {
                    actions.push(Action::CloseModal);
                }
            }
            StudioModal::DeleteAsset(path) => {
                let name = path.file_name().map(|name| name.to_string_lossy().to_string()).unwrap_or_default();
                ui.heading(format!("Delete {name}?"));
                ui.label(if path.is_dir() { "The folder and everything in it" } else { "The file" });
                ui.label("moves to .shade/trash in the project, so it can still be recovered by hand.");
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button("Delete").clicked() {
                        actions.push(Action::DeleteAsset(path.clone()));
                    }
                    if ui.button("Cancel").clicked() {
                        actions.push(Action::CloseModal);
                    }
                });
            }
        }
    });
    if response.should_close() && !matches!(modal, StudioModal::UnsavedChanges(_)) {
        actions.push(Action::CloseModal);
    }
}

fn poll_events(context: &mut StudioContext, actions: &mut Vec<Action>) {
    let events: Vec<StudioEvent> = context.state.events_rx.try_iter().collect();
    for event in events {
        match event {
            StudioEvent::FolderPicked { purpose, path: Some(path) } => actions.push(Action::Navigate(Navigation::LoadProject {
                path,
                create: purpose == FolderPurpose::NewProject,
            })),
            StudioEvent::FolderPicked { path: None, .. } => {}
            StudioEvent::ProjectLoaded(Ok(loaded)) => {
                play::stop(context);
                context.output.info(format!("Opened project {}", loaded.project.root().display()));
                context.settings.remember(&loaded.project);
                *context.project = ActiveProject {
                    project: loaded.project.clone(),
                    vfs: loaded.vfs.clone(),
                    shared: loaded.shared.clone(),
                    custom: loaded.custom.clone(),
                    environment: Some(loaded.environment.clone()),
                };
                context.active.0 = Some(loaded.game.clone());
                context.state.apply_project(*loaded);
                context.state.status = String::from("Project opened");
            }
            StudioEvent::ProjectLoaded(Err(message)) => context.state.modal = Some(StudioModal::Error(message)),
            StudioEvent::SceneLoaded { scene, result: Ok(game) } => {
                context.state.history.clear();
                context.state.models = crate::state::model_names(&game);
                context.state.scene = scene.clone();
                context.state.edit_game = game.clone();
                context.state.select(None);
                context.state.dirty = false;
                if !crate::class_sync::settle_into_custom(context, &[game.clone()]).is_empty() {
                    context.state.mark_dirty();
                }
                if !context.state.is_playing() {
                    context.active.0 = Some(game);
                }
                context.state.status = format!("Opened scene {scene}");
            }
            StudioEvent::SceneLoaded { result: Err(message), .. } => context.state.modal = Some(StudioModal::Error(message)),
            StudioEvent::Saved(Ok(message)) => {
                if context.settings.output.log_saves {
                    output::studio_note(&context.output, &format!("<font color=\"{}\">{}</font>", crate::appearance::hex(context.appearance.palette().saved), output::escape(&message)));
                }
                context.state.status = message;
            }
            StudioEvent::Saved(Err(message)) => {
                if context.settings.output.log_saves {
                    context.output.error(message.clone());
                }
                context.state.modal = Some(StudioModal::Error(message));
            }
            StudioEvent::AssetsScanned(tree) => context.state.assets = tree,
            StudioEvent::FilesAdded { opened, message } => {
                context.state.status = message;
                context.state.refresh_assets();
                if let Some(path) = opened {
                    context.state.open_path(path);
                }
            }
            StudioEvent::Compiled(result) => {
                context.state.compiling = false;
                let cancelled = context.state.compile_job.as_ref().is_some_and(|job| job.is_cancelled());
                context.state.status = match result {
                    Ok(count) => format!("Compiled {count} build(s)"),
                    Err(_) if cancelled => String::from(crate::compile::CANCELLED),
                    Err(_) => String::from("Compile failed (see the Compile window and the Output)"),
                };
                context.state.compile_window = true;
                context.state.refresh_assets();
            }
            StudioEvent::ExtensionBuild(event) => crate::extension_reload::event(context, event),
            StudioEvent::ExtensionsWatched(hash) => crate::extension_reload::watched(context, hash),
            StudioEvent::Restarted(result) => crate::extension_reload::restart_result(context, result, actions),
            StudioEvent::Status(message) => context.state.status = message,
            StudioEvent::RobloxImported(result) => crate::roblox_studio::finish_import(context, result),
            StudioEvent::ExposeLoaded { source_path, result, modified } => crate::expose_panel::loaded(context, source_path, result, modified),
            StudioEvent::ExposeChecked { source_path, modified } => crate::expose_panel::checked(context, source_path, modified),
            StudioEvent::ExposeWritten { path, before, after, source_path, key, literal } => crate::expose_panel::written(context, path, before, after, source_path, key, literal),
            StudioEvent::RobloxExported(result) => crate::roblox_studio::finish_export(context, result),
            StudioEvent::ScriptFolders(scans) => crate::script_sync::apply(context, scans),
            StudioEvent::ClassesScanned(scan) => crate::class_sync::apply(context, scan),
            StudioEvent::ClassIcons(images) => icons::set_class_icons(images),
            StudioEvent::FilesSynced(scan) => crate::file_sync::apply(context, scan),
            StudioEvent::AssetsChanged(message) => {
                context.state.status = message;
                context.state.refresh_assets();
            }
            StudioEvent::ShaderOpened { path, result: Ok(graph) } => {
                context.state.shader_editors.retain(|editor| editor.path != path);
                let root = context.state.vfs.root().to_path_buf();
                context.state.shader_editors.push(crate::shader_editor::ShaderEditor::open(path, Some(&root), graph));
            }
            StudioEvent::ShaderOpened { result: Err(message), .. } => context.state.modal = Some(StudioModal::Error(message)),
            StudioEvent::SoundGraphOpened { path, result: Ok(graph) } => {
                context.state.sound_graph_editors.retain(|editor| editor.path != path);
                let root = context.state.vfs.root().to_path_buf();
                context.state.sound_graph_editors.push(crate::sound_graph_editor::SoundGraphEditor::open(path, root, graph));
            }
            StudioEvent::SoundGraphOpened { result: Err(message), .. } => context.state.modal = Some(StudioModal::Error(message)),
            StudioEvent::TerrainGraphOpened { path, result: Ok(graph) } => {
                if let Some(mut previous) = context.state.terrain_graph_editors.iter().position(|editor| editor.path == path).map(|index| context.state.terrain_graph_editors.remove(index)) {
                    previous.close();
                }
                context.state.terrain_graph_editors.push(crate::terrain_graph_editor::TerrainGraphEditor::open(path, graph));
            }
            StudioEvent::TerrainGraphOpened { result: Err(message), .. } => context.state.modal = Some(StudioModal::Error(message)),
            StudioEvent::ModelLoaded { relative, mesh, result: Ok(model) } => insert_model(context, &relative, mesh.as_deref(), &model),
            StudioEvent::ModelLoaded { result: Err(message), .. } => context.state.modal = Some(StudioModal::Error(message)),
            StudioEvent::AnimationOpened { name, result: Ok(data) } => {
                let editor = &mut context.state.animation_editor;
                editor.load(name, data);
                editor.open = true;
            }
            StudioEvent::AnimationOpened { result: Err(message), .. } => context.state.modal = Some(StudioModal::Error(message)),
            StudioEvent::AnimationSaved { relative, result } => {
                context.state.status = match result {
                    Ok(()) => {
                        shade_core::animation::invalidate(&context.state.project.assets_dir(), &relative);
                        format!("Saved animation {relative}")
                    }
                    Err(message) => message,
                };
                context.state.refresh_assets();
            }
        }
    }
}

pub(crate) fn default_parent(state: &StudioState, class: &'static ClassDescriptor) -> Option<Instance> {
    let game = state.data_model()?;
    let required = class.required_parents();
    if required.contains(&"Skybox") {
        return game.lighting().and_then(|lighting| lighting.skybox()).map(ClassHandle::into_instance);
    }
    if required.contains(&"LightingService") {
        return game.lighting().map(ClassHandle::into_instance);
    }
    if !required.is_empty() {
        return None;
    }
    match class.name {
        "Script" => game.script_service().map(ClassHandle::into_instance),
        "ModuleScript" => state.displayed_shared().find_first_child_of_class("GameModuleService"),
        "ServerScript" | "SpawnableScript" => state.displayed_server().and_then(|server| server.find_first_child_of_class("ServerScriptService")),
        "Skybox" => game.lighting().map(ClassHandle::into_instance),
        _ => game.workspace().map(ClassHandle::into_instance),
    }
}

fn navigate(context: &mut StudioContext, navigation: Navigation, commands: &mut Commands) {
    context.state.modal = None;
    match navigation {
        Navigation::OpenScene(scene) => context.state.load_scene_in_background(scene),
        Navigation::LoadProject { path, create } => context.state.load_project_in_background(path, create),
        Navigation::Home => {
            play::stop(context);
            crate::plugins::shutdown(&mut context.state.plugins);
            context.active.0 = None;
            commands.remove_resource::<StudioState>();
            commands.remove_resource::<ActiveProject>();
        }
        Navigation::Exit => {
            play::stop(context);
            crate::plugins::shutdown(&mut context.state.plugins);
            commands.write_message(AppExit::Success);
        }
        Navigation::Restart(binary) => {
            match std::process::Command::new(&binary).arg(context.state.project.root()).spawn() {
                Ok(_) => {
                    play::stop(context);
                    crate::plugins::shutdown(&mut context.state.plugins);
                    commands.write_message(AppExit::Success);
                }
                Err(error) => context.state.modal = Some(StudioModal::Error(format!("Could not start {}: {error}", binary.display()))),
            }
        }
    }
}

fn guarded(context: &mut StudioContext, navigation: Navigation, commands: &mut Commands) {
    if context.state.dirty {
        context.state.modal = Some(StudioModal::UnsavedChanges(navigation));
    } else {
        navigate(context, navigation, commands);
    }
}

fn take_pending(context: &mut StudioContext) -> Option<Navigation> {
    match context.state.modal.take() {
        Some(StudioModal::UnsavedChanges(navigation)) => Some(navigation),
        other => {
            context.state.modal = other;
            None
        }
    }
}

pub(crate) fn create_script_file(state: &mut StudioState, instance: &Instance) {
    let Some(path) = desired_script_path(instance, &state.scene) else {
        return;
    };
    let _ = instance.set_property("SourcePath", Variant::String(path.clone()));
    state.remember_script_tree(instance);
    let tree = state.script_tree(instance);
    let sender = state.emitter();
    state.script_files.create(state.project.root(), &path, template_for(instance), tree, sender);
}

pub(crate) fn record(context: &mut StudioContext, edit: Edit) {
    context.state.record(edit);
}

pub(crate) enum InsertFailure {
    NeedsParent(String),
    Refused(String),
}

pub(crate) fn insert_instance(state: &mut StudioState, class: &'static ClassDescriptor, parent: Option<Instance>) -> Result<Instance, InsertFailure> {
    let parent = parent.filter(|parent| class.accepts_parent(parent)).or_else(|| default_parent(state, class));
    let Some(parent) = parent else {
        return Err(InsertFailure::NeedsParent(format!("{} must be inserted into a {}", class.name, class.required_parents().join(" or "))));
    };
    let instance = Instance::new(class.name).map_err(|error| InsertFailure::Refused(error.to_string()))?;
    instance.set_parent(Some(&parent)).map_err(|error| InsertFailure::Refused(error.to_string()))?;
    if instance.is_a("BaseScript") {
        create_script_file(state, &instance);
    }
    if let Some(camera) = state.data_model().and_then(|game| game.current_camera()) {
        let cframe = camera.cframe();
        if let Some(part) = instance.cast::<shade_core::instance::BasePart>() {
            part.set_position(cframe.position() + cframe.look_vector() * 12.0);
        }
        use shade_core::instance::overlap;
        let target = (cframe.position() + cframe.look_vector() * 24.0).to_vec3();
        let layers = if overlap::is_layer(&instance) { vec![instance.clone()] } else { overlap::layers(&instance) };
        for layer in layers.iter().filter(|layer| !overlap::is_base_layer(layer)) {
            overlap::set_region(layer, shade_core::datatypes::CFrame::from_parts(target, bevy::math::Mat3::IDENTITY));
        }
    }
    state.record(Edit::parent(&instance, None, None));
    state.mark_dirty();
    Ok(instance)
}

pub(crate) fn record_group(context: &mut StudioContext, label: &str, mut edits: Vec<Edit>) {
    match edits.len() {
        0 => {}
        1 => record(context, edits.remove(0)),
        _ => record(context, Edit::Group { label: label.to_string(), edits }),
    }
}

fn selection_targets(context: &StudioContext, instance: Instance) -> Vec<Instance> {
    if !context.state.is_selected(&instance) {
        return vec![instance];
    }
    let selected = context.state.selected_instances();
    selected
        .iter()
        .filter(|item| !selected.iter().any(|other| other != *item && item.is_descendant_of(other)))
        .cloned()
        .collect()
}

fn set_shader_texture(context: &mut StudioContext, instance: Instance, name: String, path: Option<String>) {
    let path = path.filter(|path| !path.trim().is_empty());
    let previous = shade_core::shading::parameters::read_shader_data(&instance, |_, textures| textures.get(&name).cloned()).flatten();
    if previous == path {
        return;
    }
    let applied = shade_core::shading::parameters::edit_shader_data(&instance, |_, textures| match &path {
        Some(path) => {
            textures.insert(name.clone(), path.clone());
        }
        None => {
            textures.remove(&name);
        }
    });
    if applied.is_some() {
        record(context, Edit::ShaderTexture { instance, name, from: previous, to: path });
        context.state.mark_dirty();
    }
}

pub(crate) fn set_property_recorded(context: &mut StudioContext, instance: Instance, property: &'static str, value: Variant) {
    let previous = instance.get_property(property).ok();
    let renames_scripts = (property == "Name" && (instance.is_a("BaseScript") || instance.descendants().iter().any(|descendant| descendant.is_a("BaseScript"))))
        || property == "DefaultPath";
    match instance.set_property(property, value) {
        Ok(()) => {
            if renames_scripts {
                context.state.schedule_relayout(SCRIPT_RENAME_DELAY);
            }
            if let (Some(from), Ok(to)) = (previous, instance.get_property(property))
                && from != to
            {
                record(context, Edit::Property { instance: instance.clone(), property, from, to });
            }
            context.state.mark_dirty();
        }
        Err(error) => context.state.status = error.to_string(),
    }
}

pub(crate) fn start_compile(context: &mut StudioContext, platforms: Option<(bool, bool)>) {
    if context.state.compiling || context.state.is_playing() {
        return;
    }
    context.state.save_in_background();
    context.state.compiling = true;
    context.state.compile_window = true;
    context.state.status = String::from("Compiling…");
    let mut project = context.state.project.clone();
    if let Some((windows, linux)) = platforms {
        let mut settings = project.settings().clone();
        settings.compile.windows = windows;
        settings.compile.linux = linux;
        project = project.with_settings(settings);
    }
    context.state.compile_job = Some(compile::start(project, context.settings.engine_root(), context.output.clone(), context.state.emitter()));
}

pub(crate) fn cancel_compile(context: &mut StudioContext) -> bool {
    let cancelled = context.state.compile_job.as_ref().is_some_and(|job| job.cancel());
    if cancelled {
        context.state.status = String::from("Cancelling the compile…");
    }
    cancelled
}

fn apply(context: &mut StudioContext, action: Action, commands: &mut Commands) {
    match action {
        Action::Select(instance) => context.state.select(instance),
        Action::SetRibbon(tab) => context.state.ribbon = tab,
        Action::Reveal(instance) => context.state.reveal = Some(instance),
        Action::ClearReveal => context.state.reveal = None,
        Action::OpenShader(path) => {
            if let Some(editor) = context.state.shader_editors.iter_mut().find(|editor| editor.path == path) {
                editor.open = true;
                return;
            }
            let sender = context.state.emitter();
            spawn_blocking(move || {
                let result = std::fs::read(&path).map_err(|error| format!("{}: {error}", path.display())).and_then(|bytes| shade_core::shading::ShaderGraph::parse(&bytes));
                let _ = sender.send(StudioEvent::ShaderOpened { path, result });
            });
        }
        Action::RequestDeleteAsset(path) => context.state.modal = Some(StudioModal::DeleteAsset(path)),
        Action::ReloadPlugins => context.state.plugins.request_reload(),
        Action::DeleteAsset(path) => {
            context.state.modal = None;
            let root = context.state.project.root().to_path_buf();
            let assets = context.state.project.assets_dir();
            let Some(relative) = path.strip_prefix(&assets).ok().filter(|relative| !relative.as_os_str().is_empty()).map(Path::to_path_buf) else {
                context.state.status = String::from("Only files inside assets can be deleted here");
                return;
            };
            context.state.shader_editors.retain(|editor| !editor.path.starts_with(&path));
            context.state.sound_graph_editors.retain(|editor| !editor.path.starts_with(&path));
            for editor in context.state.terrain_graph_editors.iter_mut().filter(|editor| editor.path.starts_with(&path)) {
                editor.close();
            }
            context.state.terrain_graph_editors.retain(|editor| !editor.path.starts_with(&path));
            let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|elapsed| elapsed.as_secs()).unwrap_or_default();
            let trash = root.join(crate::script_files::TRASH_DIR).join("assets").join(stamp.to_string()).join(&relative);
            let sender = context.state.emitter();
            spawn_blocking(move || {
                let moved = trash
                    .parent()
                    .map_or(Ok(()), std::fs::create_dir_all)
                    .and_then(|_| std::fs::rename(&path, &trash))
                    .or_else(|error| if path.is_file() { std::fs::copy(&path, &trash).and_then(|_| std::fs::remove_file(&path)) } else { Err(error) });
                let message = match moved {
                    Ok(()) => format!("Deleted {} (moved to {})", relative.display(), trash.display()),
                    Err(error) => format!("Could not delete {}: {error}", relative.display()),
                };
                let _ = sender.send(StudioEvent::AssetsChanged(message));
            });
        }
        Action::OpenSoundGraph(path) => {
            if let Some(editor) = context.state.sound_graph_editors.iter_mut().find(|editor| editor.path == path) {
                editor.open = true;
                return;
            }
            let sender = context.state.emitter();
            spawn_blocking(move || {
                let result = std::fs::read(&path)
                    .map_err(|error| format!("{}: {error}", path.display()))
                    .and_then(|bytes| shade_core::sound::graph::SoundGraph::parse(&bytes));
                let _ = sender.send(StudioEvent::SoundGraphOpened { path, result });
            });
        }
        Action::NewDataFile { folder, extension } => {
            let sender = context.state.emitter();
            spawn_blocking(move || {
                let stem = if extension == "json" { "NewData" } else { "NewFile" };
                let mut index = 0;
                let path = loop {
                    let name = if index == 0 { format!("{stem}.{extension}") } else { format!("{stem}{index}.{extension}") };
                    let candidate = folder.join(name);
                    if !candidate.exists() {
                        break candidate;
                    }
                    index += 1;
                };
                let contents: &[u8] = if extension == "json" { b"{}\n" } else { b"" };
                let event = match std::fs::create_dir_all(&folder).and_then(|_| shade_core::project::write_atomic(&path, contents)) {
                    Ok(()) => StudioEvent::FilesAdded { message: format!("Created {}", path.display()), opened: Some(path) },
                    Err(error) => StudioEvent::FilesAdded { message: format!("Could not create {}: {error}", path.display()), opened: None },
                };
                let _ = sender.send(event);
            });
        }
        Action::ImportFiles(folder) => {
            let sender = context.state.emitter();
            std::thread::spawn(move || {
                let Some(files) = rfd::FileDialog::new().set_title("Add files to assets").set_directory(&folder).pick_files() else {
                    return;
                };
                let mut added = 0;
                let mut failed = Vec::new();
                for file in files {
                    let Some(name) = file.file_name() else {
                        continue;
                    };
                    let target = crate::state::free_path(&folder, &name.to_string_lossy());
                    match std::fs::create_dir_all(&folder).and_then(|_| std::fs::copy(&file, &target)) {
                        Ok(_) => added += 1,
                        Err(error) => failed.push(format!("{}: {error}", file.display())),
                    }
                }
                let message = if failed.is_empty() {
                    format!("Added {added} file(s) to {}", folder.display())
                } else {
                    format!("Added {added} file(s); could not copy {}", failed.join(", "))
                };
                let _ = sender.send(StudioEvent::FilesAdded { message, opened: None });
            });
        }
        Action::OpenTerrainGraph(path) => {
            if let Some(editor) = context.state.terrain_graph_editors.iter_mut().find(|editor| editor.path == path) {
                editor.open = true;
                return;
            }
            let sender = context.state.emitter();
            spawn_blocking(move || {
                let result = std::fs::read(&path)
                    .map_err(|error| format!("{}: {error}", path.display()))
                    .and_then(|bytes| shade_core::voxel::terrain::TerrainGraph::parse(&bytes));
                let _ = sender.send(StudioEvent::TerrainGraphOpened { path, result });
            });
        }
        Action::NewTerrainGraph(folder, template) => {
            let sender = context.state.emitter();
            spawn_blocking(move || {
                let extension = shade_core::voxel::terrain::TERRAIN_GRAPH_EXTENSION;
                let stem: String = if template == "Blank" { String::from("NewTerrain") } else { template.chars().filter(|character| character.is_alphanumeric()).collect() };
                let mut index = 0;
                let path = loop {
                    let name = if index == 0 { format!("{stem}.{extension}") } else { format!("{stem}{index}.{extension}") };
                    let candidate = folder.join(name);
                    if !candidate.exists() {
                        break candidate;
                    }
                    index += 1;
                };
                let graph = shade_core::voxel::terrain::templates::template(&template);
                let result = std::fs::create_dir_all(&folder)
                    .and_then(|_| shade_core::project::write_atomic(&path, graph.to_json().as_bytes()))
                    .map(|_| graph)
                    .map_err(|error| format!("{}: {error}", path.display()));
                let _ = sender.send(StudioEvent::TerrainGraphOpened { path, result });
            });
            context.state.refresh_assets();
        }
        Action::NewSoundGraph(folder) => {
            let sender = context.state.emitter();
            spawn_blocking(move || {
                let extension = shade_core::sound::graph::SOUND_GRAPH_EXTENSION;
                let mut index = 0;
                let path = loop {
                    let name = if index == 0 { format!("NewSound.{extension}") } else { format!("NewSound{index}.{extension}") };
                    let candidate = folder.join(name);
                    if !candidate.exists() {
                        break candidate;
                    }
                    index += 1;
                };
                let graph = shade_core::sound::graph::SoundGraph::new();
                let result = std::fs::create_dir_all(&folder)
                    .and_then(|_| shade_core::project::write_atomic(&path, graph.to_json().as_bytes()))
                    .map(|_| graph)
                    .map_err(|error| format!("{}: {error}", path.display()));
                let _ = sender.send(StudioEvent::SoundGraphOpened { path, result });
            });
            context.state.refresh_assets();
        }
        Action::InsertModel { path, mesh } => {
            let root = context.state.project.assets_dir();
            let relative = path.strip_prefix(&root).unwrap_or(&path).to_string_lossy().replace('\\', "/");
            let sender = context.state.emitter();
            context.state.status = format!("Importing {relative}…");
            spawn_blocking(move || {
                let result = shade_core::mesh::load_blocking(&path);
                let _ = sender.send(StudioEvent::ModelLoaded { relative, mesh, result });
            });
        }
        Action::NewCodeShader(folder, kind) => {
            let sender = context.state.emitter();
            let (stem, template) = match kind {
                CodeTemplate::Surface => ("NewShader", shade_core::shading::CODE_TEMPLATE),
                CodeTemplate::Medium => ("NewMedium", shade_core::shading::MEDIUM_TEMPLATE),
                CodeTemplate::Post => ("NewPostShader", shade_core::shading::post::TEMPLATE),
            };
            spawn_blocking(move || {
                let mut index = 0;
                let path = loop {
                    let name = if index == 0 { format!("{stem}.shadcode") } else { format!("{stem}{index}.shadcode") };
                    let candidate = folder.join(name);
                    if !candidate.exists() {
                        break candidate;
                    }
                    index += 1;
                };
                let message = std::fs::create_dir_all(&folder)
                    .and_then(|_| shade_core::project::write_atomic(&path, template.as_bytes()))
                    .map(|_| format!("Created {}", path.display()))
                    .unwrap_or_else(|error| format!("Could not create {}: {error}", path.display()));
                let _ = sender.send(StudioEvent::Status(message));
                let _ = open::that(&path);
            });
            context.state.refresh_assets();
        }
        Action::NewShader(folder) => {
            let sender = context.state.emitter();
            spawn_blocking(move || {
                let mut index = 0;
                let path = loop {
                    let name = if index == 0 { String::from("NewShader.shad") } else { format!("NewShader{index}.shad") };
                    let candidate = folder.join(name);
                    if !candidate.exists() {
                        break candidate;
                    }
                    index += 1;
                };
                let graph = shade_core::shading::ShaderGraph::new();
                let result = std::fs::create_dir_all(&folder)
                    .and_then(|_| shade_core::project::write_atomic(&path, graph.to_json().as_bytes()))
                    .map(|_| graph)
                    .map_err(|error| format!("{}: {error}", path.display()));
                let _ = sender.send(StudioEvent::ShaderOpened { path, result });
            });
            context.state.refresh_assets();
        }
        Action::OpenAnimationEditor(path) => {
            let editor = &mut context.state.animation_editor;
            editor.open = true;
            if editor.rig_name().is_none() {
                let model = context.state.selection.as_ref().and_then(|instance| {
                    instance.cast::<shade_core::instance::Model>().or_else(|| instance.ancestors().find_map(|ancestor| ancestor.cast::<shade_core::instance::Model>()))
                });
                if model.is_some() {
                    context.state.animation_editor.set_rig(model);
                }
            }
            if let Some(path) = path {
                open_animation(context, path);
            }
        }
        Action::ToggleSelect(instance) => context.state.toggle_selected(instance),
        Action::SelectMany(instances, additive) => context.state.select_many(instances, additive),
        Action::Modelling(command) => crate::modelling::apply_command(context, command),
        Action::BeginPick(instance, property) => {
            context.state.asset_picking = None;
            context.state.status = format!("Click the instance to use as {property} for {}", instance.name());
            context.state.picking = Some((instance, property));
        }
        Action::BeginAssetPick(instance, property, filter) => {
            context.state.picking = None;
            context.state.status = format!("Click a {} asset in the Assets panel to use as {property} for {}", filter.name().to_lowercase(), instance.name());
            context.state.asset_picking = Some((instance, property, filter));
        }
        Action::FinishAssetPick(path) => {
            if let Some((instance, target, _)) = context.state.asset_picking.take() {
                match target {
                    crate::state::PickTarget::Property(property) => set_property_recorded(context, instance, property, Variant::String(path)),
                    crate::state::PickTarget::ShaderTexture(name) => set_shader_texture(context, instance, name, Some(path)),
                    crate::state::PickTarget::ProjectIcon => context.state.settings.draft.icon = path,
                }
                context.state.status = String::from("Ready");
            }
        }
        Action::CancelPick => {
            context.state.expose_pick_key = None;
            let picking = context.state.picking.take().is_some();
            if context.state.asset_picking.take().is_some() || picking {
                context.state.status = String::from("Ready");
            }
        }
        Action::FinishPick(target) => {
            if let Some((instance, property)) = context.state.picking.take() {
                match context.state.expose_pick_key.take() {
                    Some(key) => crate::expose_panel::set_instance(context, instance, key, Some(target)),
                    None => set_property_recorded(context, instance, property, Variant::Instance(Some(target))),
                }
                context.state.status = String::from("Ready");
            }
        }
        Action::Insert { class, parent } => match insert_instance(&mut context.state, class, parent) {
            Ok(instance) => context.state.status = format!("Inserted {} into {}", instance.name(), instance.parent().map(|parent| parent.name()).unwrap_or_default()),
            Err(InsertFailure::NeedsParent(message)) => context.state.status = message,
            Err(InsertFailure::Refused(message)) => context.state.modal = Some(StudioModal::Error(message)),
        },
        Action::BeginRename(instance) => {
            if let Some(reason) = shade_core::instance::overlap::locked_reason(&instance).or_else(|| shade_core::custom::service_locked_reason(&instance)) {
                context.state.status = reason.clone();
                context.output.warn(reason);
                return;
            }
            let name = instance.name();
            context.state.renaming = Some((instance, name));
        }
        Action::BeginRenameText(instance, name) => context.state.renaming = Some((instance, name)),
        Action::Rename(instance, name) => {
            context.state.renaming = None;
            if !name.trim().is_empty() && name != instance.name() {
                set_property_recorded(context, instance, "Name", Variant::String(name.trim().to_string()));
                context.state.run_due_relayout_now();
            }
        }
        Action::CancelRename => context.state.renaming = None,
        Action::Duplicate(instance) => {
            let targets = selection_targets(context, instance);
            let mut edits = Vec::new();
            let mut copies = Vec::new();
            for instance in targets {
                let parent = instance.parent();
                if let Ok(copy) = instance.clone_instance()
                    && copy.set_parent(parent.as_ref()).is_ok()
                {
                    edits.push(Edit::parent(&copy, None, None));
                    copies.push(copy);
                }
            }
            if !copies.is_empty() {
                context.state.status = format!("Duplicated {} instance(s)", copies.len());
                record_group(context, "duplicate", edits);
                context.state.select_many(copies, false);
                context.state.mark_dirty();
            }
        }
        Action::Delete(instance) => {
            let targets = selection_targets(context, instance);
            let mut edits = Vec::new();
            for instance in targets {
                let parent = instance.parent();
                if instance.is_identity_locked() || parent.is_none() {
                    if let Some(reason) = shade_core::custom::service_locked_reason(&instance) {
                        context.state.status = reason.clone();
                        context.output.warn(reason);
                    }
                    continue;
                }
                if let Some(reason) = shade_core::instance::overlap::locked_reason(&instance) {
                    context.state.status = reason.clone();
                    context.output.warn(reason);
                    continue;
                }
                context.state.remember_script_tree(&instance);
                let index = instance.child_index();
                if instance.set_parent(None).is_ok() {
                    context.state.detach_script_files(&instance);
                    edits.push(Edit::parent(&instance, parent, index));
                }
            }
            if !edits.is_empty() {
                context.state.status = format!("Deleted {} instance(s) (Ctrl+Z to undo)", edits.len());
                record_group(context, "delete", edits);
                let remaining: Vec<Instance> = context.state.selected_instances();
                context.state.select_many(remaining, false);
                context.state.mark_dirty();
            }
        }
        Action::Reparent { child, parent } => {
            let targets: Vec<Instance> = selection_targets(context, child)
                .into_iter()
                .filter(|target| !target.is_service() && !target.is_data_model() && !target.is_identity_locked())
                .filter(|target| target != &parent && !parent.is_descendant_of(target))
                .collect();
            let mut edits = Vec::new();
            let mut failures = Vec::new();
            for target in &targets {
                let previous = target.parent();
                if previous.as_ref() == Some(&parent) {
                    continue;
                }
                let index = target.child_index();
                match target.set_parent(Some(&parent)) {
                    Ok(()) => edits.push(Edit::parent(target, previous, index)),
                    Err(error) => failures.push(error.to_string()),
                }
            }
            let moved = edits.len();
            if moved > 0 {
                record_group(context, "reparent", edits);
                context.state.mark_dirty();
                context.state.status = if moved == 1 { format!("Moved into {}", parent.name()) } else { format!("Moved {moved} instances into {}", parent.name()) };
            }
            if let Some(error) = failures.first() {
                context.state.status = error.clone();
                context.output.warn(format!("Could not move into {}: {error}", parent.full_name()));
            }
        }
        Action::SetProperty { instance, property, value } => set_property_recorded(context, instance, property, value),
        Action::ToggleCollisionGroups => context.state.collision_groups_open = !context.state.collision_groups_open,
        Action::OpenPackages => {
            let state = &mut *context.state;
            state.packages.open_window(&context.settings, &state.project);
        }
        Action::ImportRoblox => crate::roblox_studio::begin_import(context),
        Action::ExportRoblox => crate::roblox_studio::begin_export(context),
        Action::CloseRobloxReport => context.state.roblox_report = None,
        Action::SetExposeLiteral { script, key, value } => crate::expose_panel::set_literal(context, script, key, value),
        Action::SetExposeOverride { instance, key, literal } => crate::expose_panel::set_override(context, instance, key, literal),
        Action::BeginExposePick { target, key } => {
            let property = if target.is_a("BaseScript") { "ExposeInstances" } else { "BehaviourExpose" };
            context.state.asset_picking = None;
            context.state.status = format!("Click the instance to use for {key}");
            context.state.picking = Some((target, property));
            context.state.expose_pick_key = Some(key);
        }
        Action::ClearExposeInstance { target, key } => crate::expose_panel::set_instance(context, target, key, None),
        Action::ExposeDraft { key, value } => match value {
            Some(value) => {
                context.state.expose_drafts.insert(key, value);
            }
            None => {
                context.state.expose_drafts.remove(&key);
            }
        },
        Action::EnsurePhysicsService => {
            let game = context.state.edit_game.clone();
            if shade_core::instance::game::get_service(&game, "PhysicsService").is_none() {
                shade_core::instance::game::ensure_scene_services(&game, None);
                context.state.mark_dirty();
            }
        }
        Action::EditCollisionGroups { service, groups, retag } => {
            let mut edits = Vec::new();
            let property = shade_core::instance::collision::GROUP_DATA_PROPERTY;
            let encoded = Variant::String(groups.encode());
            if let Ok(from) = service.get_property(property)
                && from != encoded
                && service.set_property(property, encoded.clone()).is_ok()
            {
                edits.push(Edit::Property { instance: service.clone(), property, from, to: encoded });
            }
            for (part, group) in retag {
                let to = Variant::String(group);
                if let Ok(from) = part.get_property("CollisionGroup")
                    && from != to
                    && part.set_property("CollisionGroup", to.clone()).is_ok()
                {
                    edits.push(Edit::Property { instance: part, property: "CollisionGroup", from, to });
                }
            }
            if !edits.is_empty() {
                record_group(context, "Collision groups", edits);
                context.state.mark_dirty();
            }
        }
        Action::AssignCollisionGroup { parts, group } => {
            let to = Variant::String(group.clone());
            let mut edits = Vec::new();
            for part in parts {
                if let Ok(from) = part.get_property("CollisionGroup")
                    && from != to
                    && part.set_property("CollisionGroup", to.clone()).is_ok()
                {
                    edits.push(Edit::Property { instance: part, property: "CollisionGroup", from, to: to.clone() });
                }
            }
            if !edits.is_empty() {
                context.state.status = format!("Moved {} part(s) to {group}", edits.len());
                record_group(context, "Assign collision group", edits);
                context.state.mark_dirty();
            }
        }
        Action::SetShaderParameter { instance, name, value } => {
            let previous = shade_core::shading::parameters::read_shader_data(&instance, |parameters, _| parameters.get(&name).copied()).flatten();
            if previous != value {
                let applied = shade_core::shading::parameters::edit_shader_data(&instance, |parameters, _| match value {
                    Some(value) => {
                        parameters.insert(name.clone(), value);
                    }
                    None => {
                        parameters.remove(&name);
                    }
                });
                if applied.is_some() {
                    record(context, Edit::ShaderParameter { instance, name, from: previous, to: value });
                    context.state.mark_dirty();
                }
            }
        }
        Action::SetShaderTexture { instance, name, path } => set_shader_texture(context, instance, name, path),
        Action::SetAttribute { instance, name, value } => {
            let previous = instance.attribute(&name);
            match instance.set_attribute(&name, value.clone().unwrap_or(Variant::Nil)) {
                Ok(()) => {
                    if previous != value {
                        record(context, Edit::Attribute { instance, name, from: previous, to: value });
                        context.state.mark_dirty();
                    }
                }
                Err(error) => context.state.status = error.to_string(),
            }
        }
        Action::SetTag { instance, tag, present } => {
            let changed = if present { instance.add_tag(&tag) } else { Ok(instance.remove_tag(&tag)) };
            match changed {
                Ok(true) => {
                    record(context, Edit::Tag { instance, tag, added: present });
                    context.state.mark_dirty();
                }
                Ok(false) => {}
                Err(error) => context.state.status = error.to_string(),
            }
        }
        Action::Undo | Action::Redo => {
            let undo = matches!(action, Action::Undo);
            let animator_newer = context.state.animation_editor.last_edit_serial().is_some_and(|serial| serial > context.state.last_edit_serial);
            if undo && animator_newer && context.state.animation_editor.undo() {
                context.state.redo_in_animator = true;
                context.state.status = String::from("Undid animation change");
                return;
            }
            if !undo && context.state.redo_in_animator && context.state.animation_editor.redo() {
                context.state.status = String::from("Redid animation change");
                return;
            }
            if undo {
                context.state.redo_in_animator = false;
            }
            let result = if undo { context.state.history.undo() } else { context.state.history.redo() };
            if let Some((_, attachments)) = &result {
                for (instance, attached) in attachments {
                    if *attached {
                        context.state.attach_script_files(instance);
                    } else {
                        context.state.detach_script_files(instance);
                    }
                }
            }
            match result.map(|(result, _)| result) {
                Some(Ok(message)) => {
                    context.state.status = message;
                    context.state.mark_dirty();
                    context.state.relayout_scripts();
                    let remaining = context.state.selected_instances();
                    context.state.select_many(remaining, false);
                }
                Some(Err(message)) => context.state.status = message,
                None => context.state.status = String::from(if undo { "Nothing to undo" } else { "Nothing to redo" }),
            }
        }
        Action::ExportModel(instance) => match encode_model(&instance) {
            Ok(bytes) => {
                let path = context.state.project.assets_dir().join(format!("{}.{MODEL_EXTENSION}", instance.name()));
                context.state.file_sync.own.expect(&path, &bytes);
                let sender = context.state.emitter();
                spawn_blocking(move || {
                    let message = match shade_core::project::write_atomic(&path, &bytes) {
                        Ok(()) => format!("Exported {}", path.display()),
                        Err(error) => format!("Export failed: {error}"),
                    };
                    let _ = sender.send(StudioEvent::Status(message));
                });
                context.state.refresh_assets();
            }
            Err(error) => context.state.modal = Some(StudioModal::Error(error.to_string())),
        },
        Action::ExportSar(instance) => crate::sar_export::begin_export(context, instance),
        Action::OpenScript(instance) => {
            let path = instance.get_property("SourcePath").ok().map(|value| value.display()).filter(|path| !path.trim().is_empty());
            match path {
                Some(path) => {
                    let absolute = context.state.project.resolve(&path);
                    context.state.open_path(absolute);
                }
                None => context.state.status = format!("{} has no SourcePath", instance.full_name()),
            }
        }
        Action::OpenPath(path) => context.state.open_path(path),
        Action::OpenSource { path, line } => {
            let command = context.settings.output.editor_command.trim().to_string();
            context.state.open_in_editor(&command, path, line);
        }
        Action::OpenUrl(url) => context.state.open_url(url),
        Action::Save => {
            context.state.animation_editor.restore();
            context.state.save_in_background();
            context.state.animation_editor.reapply();
        }
        Action::Play => play::start(context),
        Action::Stop => play::stop(context),
        Action::Compile => start_compile(context, None),
        Action::CancelCompile => {
            cancel_compile(context);
        }
        Action::ShowCompile(open) => context.state.compile_window = open,
        Action::ReloadExtensions { force } => {
            if let Err(message) = crate::extension_reload::request(context, force, false) {
                context.state.status = message;
            }
        }
        Action::QuitForRestart => navigate(context, Navigation::Exit, commands),
        Action::CompileTo { windows, linux } => start_compile(context, Some((windows, linux))),
        Action::NewProject => context.state.pick_folder(FolderPurpose::NewProject),
        Action::OpenProject => context.state.pick_folder(FolderPurpose::OpenProject),
        Action::CloseProject => guarded(context, Navigation::Home, commands),
        Action::OpenScene(scene) => {
            if scene != context.state.scene && !context.state.is_playing() {
                guarded(context, Navigation::OpenScene(scene), commands);
            }
        }
        Action::NewScene => context.state.modal = Some(StudioModal::NewScene { name: String::new(), error: None }),
        Action::CreateScene(name) => {
            let failure = if !is_valid_scene_name(&name) {
                Some(String::from("Use letters, numbers, spaces, - or _"))
            } else {
                context.state.project.create_scene(&name).err().map(|error| error.to_string())
            };
            match failure {
                Some(error) => context.state.modal = Some(StudioModal::NewScene { name, error: Some(error) }),
                None => {
                    context.state.modal = None;
                    context.state.refresh_assets();
                    context.state.assets.scenes.push(name.clone());
                    guarded(context, Navigation::OpenScene(name), commands);
                }
            }
        }
        Action::SetStartScene(scene) => match context.state.project.set_start_scene(&scene) {
            Ok(()) => {
                context.project.project = context.state.project.clone();
                context.state.status = format!("{scene} is now the start scene");
            }
            Err(error) => context.state.modal = Some(StudioModal::Error(error.to_string())),
        },
        Action::NewExtension => context.state.modal = Some(StudioModal::NewExtension { name: String::new(), error: None }),
        Action::NewClass => context.state.modal = Some(StudioModal::NewClass { name: String::new(), error: None }),
        Action::NewEnum => context.state.modal = Some(StudioModal::NewEnum { name: String::new(), error: None }),
        Action::NewTrait => context.state.modal = Some(StudioModal::NewTrait { name: String::new(), error: None }),
        Action::NewGlobal => context.state.modal = Some(StudioModal::NewGlobal { name: String::new(), error: None }),
        Action::CreateGlobal(name) => match shade_core::custom::create_global_files(context.state.project.root(), name.trim()) {
            Ok(path) => {
                context.state.modal = None;
                context.state.status = format!("Created {path}");
                context.state.class_sync.rescan_now();
                context.state.refresh_assets();
                context.state.open_path(context.state.project.root().join(&path));
            }
            Err(error) => context.state.modal = Some(StudioModal::NewGlobal { name, error: Some(error) }),
        },
        Action::CreateTrait(name) => match shade_core::custom::create_trait_files(context.state.project.root(), name.trim()) {
            Ok(path) => {
                context.state.modal = None;
                context.state.status = format!("Created {path}");
                context.state.class_sync.rescan_now();
                context.state.refresh_assets();
                context.state.open_path(context.state.project.root().join(&path));
            }
            Err(error) => context.state.modal = Some(StudioModal::NewTrait { name, error: Some(error) }),
        },
        Action::CreateEnum(name) => match shade_core::custom::create_enum_file(context.state.project.root(), name.trim()) {
            Ok(path) => {
                context.state.modal = None;
                context.state.status = format!("Created {path}");
                context.state.class_sync.rescan_now();
                context.state.refresh_assets();
                context.state.open_path(context.state.project.root().join(&path));
            }
            Err(error) => context.state.modal = Some(StudioModal::NewEnum { name, error: Some(error) }),
        },
        Action::CreateClass(name) => match shade_core::custom::create_files(context.state.project.root(), name.trim()) {
            Ok(class_path) => {
                context.state.modal = None;
                context.state.status = format!("Created {class_path}");
                context.state.class_sync.rescan_now();
                context.state.refresh_assets();
                context.state.open_path(context.state.project.root().join(&class_path));
            }
            Err(error) => context.state.modal = Some(StudioModal::NewClass { name, error: Some(error) }),
        },
        Action::CreateExtension(name) => match compile::create_extension(&context.state.project, &context.settings.engine_root(), &name) {
            Ok(directory) => {
                context.state.modal = None;
                context.state.status = format!("Created extension at {}", directory.display());
                context.state.refresh_assets();
                context.state.open_path(directory.join("src").join("lib.rs"));
            }
            Err(error) => context.state.modal = Some(StudioModal::NewExtension { name, error: Some(error) }),
        },
        Action::RefreshAssets => context.state.refresh_assets(),
        Action::OpenSettings => context.state.open_settings(),
        Action::SaveProjectSettings(name, settings) => {
            let splash_switched_off = context.state.project.settings().show_splash && !settings.show_splash;
            let result = context
                .state
                .project
                .set_settings(settings)
                .and_then(|_| if name != context.state.project.name() { context.state.project.set_name(&name) } else { Ok(()) });
            match result {
                Ok(()) => {
                    context.project.project = context.state.project.clone();
                    context.settings.remember(&context.state.project);
                    context.state.status = String::from("Project settings saved");
                    if splash_switched_off {
                        context.state.settings.support = true;
                    }
                }
                Err(error) => context.state.modal = Some(StudioModal::Error(error.to_string())),
            }
        }
        Action::SavePackSecret(secret) => {
            let secret = secret.trim().to_string();
            if secret == context.state.settings.saved_pack_secret {
                return;
            }
            match crate::compile::save_pack_secret(context.state.project.root(), &secret) {
                Ok(()) => {
                    context.state.settings.saved_pack_secret = secret.clone();
                    context.state.settings.pack_secret = secret;
                    context.state.status = String::from("Encryption key saved. The next compile encrypts all game data again, so players download it all.");
                }
                Err(error) => context.state.modal = Some(StudioModal::Error(error)),
            }
        }
        Action::SetEnvironment { name, value, scope } => {
            if !context.state.environment.has_key() {
                match EnvironmentKey::load_or_create(context.state.project.root()) {
                    Ok(key) => context.state.environment.set_key(key),
                    Err(error) => {
                        context.state.settings.environment.error = Some(format!("Could not create the environment key: {error}"));
                        return;
                    }
                }
            }
            match context.state.environment.set(&name, &value, scope) {
                Ok(()) => {
                    context.state.settings.environment.name.clear();
                    context.state.settings.environment.value.clear();
                    context.state.settings.environment.error = None;
                    context.state.save_environment();
                }
                Err(error) => context.state.settings.environment.error = Some(error),
            }
        }
        Action::SetEnvironmentScope(name, scope) => {
            context.state.environment.set_scope(&name, scope);
            context.state.save_environment();
        }
        Action::RemoveEnvironment(name) => {
            context.state.environment.remove(&name);
            context.state.save_environment();
        }
        Action::About => context.state.modal = Some(StudioModal::About),
        Action::Exit => guarded(context, Navigation::Exit, commands),
        Action::Navigate(navigation) => guarded(context, navigation, commands),
        Action::DiscardAndContinue => {
            if let Some(navigation) = take_pending(context) {
                use crate::script_files::ScriptTree;
                let keep = if matches!(navigation, Navigation::OpenScene(_)) { vec![ScriptTree::Shared, ScriptTree::Server, ScriptTree::Custom] } else { Vec::new() };
                let wait = matches!(navigation, Navigation::Exit | Navigation::Restart(_));
                context.state.script_files.discard(keep, wait);
                context.state.dirty = false;
                navigate(context, navigation, commands);
            }
        }
        Action::SaveAndContinue => {
            if let Some(navigation) = take_pending(context) {
                context.state.save_in_background();
                navigate(context, navigation, commands);
            }
        }
        Action::CloseModal => context.state.modal = None,
        Action::TogglePanel(panel) => {
            let layout = &mut context.settings.layout;
            match panel {
                "Asset Browser" => layout.show_assets = !layout.show_assets,
                "Explorer" => layout.show_explorer = !layout.show_explorer,
                "Properties" => layout.show_properties = !layout.show_properties,
                "Output" => layout.show_output = !layout.show_output,
                _ => {}
            }
        }
    }
}

#[derive(Clone, Default)]
struct InsertMenuState {
    search: String,
    highlight: Option<usize>,
}

const INSERT_MENU_WIDTH: f32 = 180.0;
const INSERT_MENU_HEIGHT: f32 = 320.0;
const INSERT_ROW_HEIGHT: f32 = 18.0;
const INSERT_ICON_SIZE: f32 = 14.0;

fn insert_placeable(class: &'static ClassDescriptor, parent: Option<&Instance>) -> bool {
    let required = class.required_parents();
    let parent_ok = required.is_empty() || required.iter().any(|name| matches!(*name, "Skybox" | "LightingService")) || parent.is_some_and(|parent| class.accepts_parent(parent));
    parent_ok && rule_blocker(class, parent).is_none()
}

fn rule_blocker(class: &'static ClassDescriptor, parent: Option<&Instance>) -> Option<String> {
    let parent = parent?;
    shade_core::custom::rules_active().then(|| shade_core::custom::check_parent_class(class, parent).err()).flatten()
}

fn step_highlight(entries: &[(&'static ClassDescriptor, bool)], current: Option<usize>, forward: bool) -> Option<usize> {
    let count = entries.len();
    if count == 0 {
        return None;
    }
    let start = current.unwrap_or(if forward { count - 1 } else { 0 });
    (1..=count)
        .map(|offset| if forward { (start + offset) % count } else { (start + count - offset % count) % count })
        .find(|index| entries[*index].1)
}

fn insert_row(ui: &mut egui::Ui, class: &ClassDescriptor, placeable: bool, highlighted: bool) -> egui::Response {
    let sense = if placeable { egui::Sense::click() } else { egui::Sense::hover() };
    let (rect, response) = ui.allocate_exact_size(egui::vec2(ui.available_width(), INSERT_ROW_HEIGHT), sense);
    let visuals = ui.visuals();
    if highlighted {
        ui.painter().rect_filled(rect, 3.0, visuals.selection.bg_fill);
    }
    let icon = icons::for_class(class.name);
    let icon_rect = egui::Rect::from_center_size(egui::pos2(rect.left() + 4.0 + INSERT_ICON_SIZE * 0.5, rect.center().y), egui::Vec2::splat(INSERT_ICON_SIZE));
    let icon_color = if placeable { icons::color_for(ui, icon) } else { visuals.weak_text_color() };
    icons::paint_class(ui.painter(), icon_rect, class.name, icon_color);
    let text_color = if !placeable {
        visuals.weak_text_color()
    } else if highlighted {
        visuals.selection.stroke.color
    } else {
        visuals.text_color()
    };
    ui.painter().text(
        egui::pos2(icon_rect.right() + 6.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        class.name,
        egui::TextStyle::Body.resolve(ui.style()),
        text_color,
    );
    response
}

pub fn insert_menu(ui: &mut egui::Ui, parent: Option<Instance>, actions: &mut Vec<Action>) {
    let state_id = ui.id().with("insert_menu");
    let mut menu: InsertMenuState = ui.data_mut(|data| data.get_temp(state_id).unwrap_or_default());
    ui.set_width(INSERT_MENU_WIDTH);
    let (down, up, enter) = ui.input_mut(|input| {
        (
            input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown),
            input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp),
            input.consume_key(egui::Modifiers::NONE, egui::Key::Enter),
        )
    });
    let previous = menu.search.clone();
    let field = ui.add(
        egui::TextEdit::singleline(&mut menu.search)
            .hint_text("🔍 Search objects")
            .desired_width(f32::INFINITY)
            .event_filter(egui::EventFilter { horizontal_arrows: true, vertical_arrows: true, ..Default::default() }),
    );
    if !field.has_focus() {
        field.request_focus();
    }
    ui.separator();
    let query = menu.search.trim().to_lowercase();
    let mut classes = shade_core::instance::creatable_classes();
    classes.sort_by_key(|class| (class.category(), class.name));
    let entries: Vec<(&'static ClassDescriptor, bool)> = classes
        .into_iter()
        .filter(|class| query.is_empty() || class.name.to_lowercase().contains(&query) || class.category().to_lowercase().contains(&query))
        .map(|class| (class, insert_placeable(class, parent.as_ref())))
        .collect();
    let valid = menu.highlight.is_some_and(|index| entries.get(index).is_some_and(|entry| entry.1));
    let mut scroll = false;
    if menu.search != previous || !valid {
        let exact = entries.iter().position(|(class, placeable)| *placeable && !query.is_empty() && class.name.eq_ignore_ascii_case(&query));
        scroll = exact.is_some();
        menu.highlight = exact.or_else(|| step_highlight(&entries, None, true));
    }
    if down {
        menu.highlight = step_highlight(&entries, menu.highlight, true);
        scroll = true;
    }
    if up {
        menu.highlight = step_highlight(&entries, menu.highlight, false);
        scroll = true;
    }
    let mut chosen = None;
    if enter && let Some(index) = menu.highlight {
        chosen = Some(entries[index].0);
    }
    let pointer_moved = ui.input(|input| input.pointer.delta() != egui::Vec2::ZERO);
    egui::ScrollArea::vertical().max_height(INSERT_MENU_HEIGHT).auto_shrink([false, true]).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 1.0;
        let mut category = "";
        for (index, (class, placeable)) in entries.iter().enumerate() {
            if class.category() != category {
                category = class.category();
                ui.add_space(3.0);
                ui.label(egui::RichText::new(category).small().weak());
            }
            let highlighted = menu.highlight == Some(index);
            let row = insert_row(ui, class, *placeable, highlighted);
            if highlighted && scroll {
                row.scroll_to_me(None);
            }
            if *placeable && row.hovered() && pointer_moved {
                menu.highlight = Some(index);
            }
            if row.clicked() {
                chosen = Some(*class);
            }
            if !placeable {
                let hint = rule_blocker(class, parent.as_ref()).unwrap_or_else(|| format!("Select a {} first", class.required_parents().join(" or ")));
                row.on_hover_text(hint);
            }
        }
        if entries.is_empty() {
            ui.weak("No matching objects");
        }
    });
    if let Some(class) = chosen {
        actions.push(Action::Insert { class, parent: parent.clone() });
        menu = InsertMenuState::default();
        ui.close();
    }
    ui.data_mut(|data| data.insert_temp(state_id, menu));
}

fn shader_windows(ctx: &egui::Context, context: &mut StudioContext) {
    let mut saves = Vec::new();
    for editor in &mut context.state.shader_editors {
        if let Some(save) = editor.show(ctx) {
            saves.push(save);
        }
    }
    context.state.shader_editors.retain(|editor| editor.open || editor.dirty);
    for (path, json) in saves {
        let sender = context.state.emitter();
        spawn_blocking(move || {
            let message = match shade_core::project::write_atomic(&path, json.as_bytes()) {
                Ok(()) => format!("Saved {}", path.display()),
                Err(error) => format!("Could not save {}: {error}", path.display()),
            };
            let _ = sender.send(StudioEvent::Status(message));
        });
    }
}

fn sound_graph_windows(ctx: &egui::Context, context: &mut StudioContext) {
    if context.state.sound_graph_editors.is_empty() {
        return;
    }
    let root = context.state.vfs.root().to_path_buf();
    let audio = context.state.assets.assets.files_matching(&root, shade_core::instance::AssetFilter::Audio);
    let mut saves = Vec::new();
    for editor in &mut context.state.sound_graph_editors {
        if let Some(save) = editor.show(ctx, &audio) {
            saves.push(save);
        }
    }
    context.state.sound_graph_editors.retain(|editor| editor.open || editor.dirty);
    for (path, json) in saves {
        let sender = context.state.emitter();
        spawn_blocking(move || {
            let message = match shade_core::project::write_atomic(&path, json.as_bytes()) {
                Ok(()) => {
                    shade_core::sound::wired::reload_graphs();
                    format!("Saved {}", path.display())
                }
                Err(error) => format!("Could not save {}: {error}", path.display()),
            };
            let _ = sender.send(StudioEvent::Status(message));
        });
    }
}

fn terrain_generators(game: &Instance, root: &Path, path: &Path) -> Vec<Instance> {
    game.cached_descendants()
        .iter()
        .filter(|instance| instance.class_name() == "TerrainGenerator")
        .filter(|instance| instance.with_state(|state: &shade_core::instance::voxel::TerrainGeneratorState| !state.graph.is_empty() && root.join(&state.graph) == path).unwrap_or(false))
        .cloned()
        .collect()
}

fn terrain_graph_windows(ctx: &egui::Context, context: &mut StudioContext, actions: &mut Vec<Action>) {
    use crate::terrain_graph_editor::EditorRequest;
    use shade_core::voxel::terrain::eval::ParamValue;
    if context.state.terrain_graph_editors.is_empty() {
        return;
    }
    let root = context.state.vfs.root().to_path_buf();
    let images = context.state.assets.assets.files_matching(&root, shade_core::instance::AssetFilter::Image);
    let mut materials: Vec<String> = context.state.edit_game.cached_descendants().iter().filter(|instance| instance.class_name() == "Material").map(|instance| instance.name()).collect();
    materials.sort();
    materials.dedup();
    let game = context.state.edit_game.clone();
    let mut requests = Vec::new();
    for editor in &mut context.state.terrain_graph_editors {
        editor.root = Some(root.clone());
        if let Some(first) = terrain_generators(&game, &root, &editor.path).first()
            && let Some(state) = first.with_state(|state: &shade_core::instance::voxel::TerrainGeneratorState| state.clone())
        {
            editor.region = (state.seed, state.size.to_vec3());
            editor.set_parameter_values(shade_core::scripting::terrain_api::parameter_values(&state));
        }
        requests.extend(editor.show(ctx, &images, &materials));
    }
    for editor in context.state.terrain_graph_editors.iter_mut().filter(|editor| !editor.open && !editor.dirty) {
        editor.close();
    }
    context.state.terrain_graph_editors.retain(|editor| editor.open || editor.dirty);
    for request in requests {
        match request {
            EditorRequest::Save(path, json) => {
                let sender = context.state.emitter();
                spawn_blocking(move || {
                    let message = match shade_core::project::write_atomic(&path, json.as_bytes()) {
                        Ok(()) => {
                            shade_core::voxel::terrain::plans::reload(&path);
                            format!("Saved {}", path.display())
                        }
                        Err(error) => format!("Could not save {}: {error}", path.display()),
                    };
                    let _ = sender.send(StudioEvent::Status(message));
                });
            }
            EditorRequest::Generate(path) => {
                let generators = terrain_generators(&game, &root, &path);
                context.state.status = if generators.is_empty() { String::from("No TerrainGenerator uses this graph yet; set one's Graph property to it") } else { format!("Regenerating {} terrain generator(s)", generators.len()) };
                for generator in generators {
                    shade_core::render::terrain::request_regenerate(&generator);
                }
            }
            EditorRequest::Clear(path) => {
                for generator in terrain_generators(&game, &root, &path) {
                    shade_core::render::terrain::clear_generator(&generator);
                }
            }
            EditorRequest::SetParameter(path, name, kind, value) => {
                for generator in terrain_generators(&game, &root, &path) {
                    match &value {
                        ParamValue::Unset => {
                            actions.push(Action::SetShaderParameter { instance: generator.clone(), name: name.clone(), value: None });
                            actions.push(Action::SetShaderTexture { instance: generator.clone(), name: name.clone(), path: None });
                        }
                        ParamValue::Material(material) => {
                            actions.push(Action::SetShaderTexture { instance: generator.clone(), name: name.clone(), path: Some(format!("{}{material}", shade_core::scripting::terrain_api::MATERIAL_PREFIX)) });
                        }
                        ParamValue::Values(values) => {
                            let kind = match kind {
                                shade_core::voxel::terrain::plan::ParamKind::Bool => shade_core::shading::parameters::ParameterKind::Bool,
                                shade_core::voxel::terrain::plan::ParamKind::Vector => shade_core::shading::parameters::ParameterKind::Vector3,
                                shade_core::voxel::terrain::plan::ParamKind::Color => shade_core::shading::parameters::ParameterKind::Color3,
                                _ => shade_core::shading::parameters::ParameterKind::Number,
                            };
                            let parameter = shade_core::shading::parameters::ShaderParameter::new(kind, [values[0], values[1], values[2], 0.0]);
                            actions.push(Action::SetShaderParameter { instance: generator.clone(), name: name.clone(), value: Some(parameter) });
                        }
                    }
                }
            }
        }
    }
}

fn open_animation(context: &mut StudioContext, path: PathBuf) {
    let sender = context.state.emitter();
    spawn_blocking(move || {
        let name = path.file_stem().map(|stem| stem.to_string_lossy().to_string()).unwrap_or_default();
        let result = std::fs::read(&path)
            .map_err(|error| format!("{}: {error}", path.display()))
            .and_then(|bytes| shade_core::animation::AnimationData::parse(&bytes));
        let _ = sender.send(StudioEvent::AnimationOpened { name, result });
    });
}

fn animation_files(node: &crate::state::AssetNode, root: &std::path::Path, found: &mut Vec<String>) {
    for child in &node.children {
        if child.is_dir {
            animation_files(child, root, found);
        } else if child.name.ends_with(&format!(".{}", shade_core::animation::ANIMATION_EXTENSION)) {
            found.push(child.path.strip_prefix(root).unwrap_or(&child.path).to_string_lossy().replace('\\', "/"));
        }
    }
}

fn animation_window(ctx: &egui::Context, context: &mut StudioContext) {
    if !context.state.animation_editor.open {
        return;
    }
    if context.state.is_playing() {
        context.state.animation_editor.close();
        return;
    }
    let assets_dir = context.state.project.assets_dir();
    let mut files = Vec::new();
    animation_files(&context.state.assets.assets, &assets_dir, &mut files);
    let selected = context.state.selection.clone();
    let request = context.state.animation_editor.show(ctx, selected, &files, &assets_dir);
    if let Some(instance) = context.state.animation_editor.take_select() {
        context.state.select(Some(instance.clone()));
        context.state.reveal = Some(instance);
    }
    if let Some((_, path)) = request {
        open_animation(context, path);
    }
    if let Some((path, json)) = context.state.animation_editor.take_save() {
        let relative = path.strip_prefix(&assets_dir).unwrap_or(&path).to_string_lossy().replace('\\', "/");
        let sender = context.state.emitter();
        spawn_blocking(move || {
            let result = path
                .parent()
                .map(std::fs::create_dir_all)
                .transpose()
                .and_then(|_| shade_core::project::write_atomic(&path, json.as_bytes()))
                .map_err(|error| format!("Could not save {}: {error}", path.display()));
            let _ = sender.send(StudioEvent::AnimationSaved { relative, result });
        });
    }
}

fn insert_model(context: &mut StudioContext, relative: &str, mesh: Option<&str>, model: &std::sync::Arc<shade_core::mesh::ModelData>) {
    let Some(workspace) = context.state.data_model().and_then(|game| game.workspace()) else {
        return;
    };
    let name = std::path::Path::new(relative).file_stem().map(|stem| stem.to_string_lossy().to_string()).unwrap_or_default();
    let target = context
        .state
        .data_model()
        .and_then(|game| game.current_camera())
        .map(|camera| {
            let cframe = camera.cframe();
            cframe.position() + cframe.look_vector() * 16.0
        })
        .unwrap_or_default();
    let instance = match mesh {
        Some(mesh) => {
            let asset = shade_core::mesh::import::build_asset(relative, &name, model);
            let Some(piece) = asset.find_first_child(mesh, false) else {
                context.state.status = format!("{mesh} was not found in {relative}");
                return;
            };
            piece.reparent_detached();
            if let Some(part) = piece.cast::<shade_core::instance::BasePart>() {
                part.set_position(target);
            }
            piece
        }
        None => {
            let built = shade_core::mesh::import::build_model(relative, &name, model);
            let pivot = built.pivot();
            built.pivot_to(shade_core::datatypes::CFrame::new(target).to_world_space(&pivot.rotation_only()));
            built.into_instance()
        }
    };
    if let Err(error) = instance.set_parent(Some(workspace.instance())) {
        context.state.modal = Some(StudioModal::Error(error.to_string()));
        return;
    }
    record(context, Edit::parent(&instance, None, None));
    context.state.status = format!("Inserted {}", instance.name());
    context.state.mark_dirty();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(key: egui::Key) -> egui::Event {
        egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE }
    }

    fn frame(ctx: &egui::Context, events: Vec<egui::Event>, actions: &mut Vec<Action>) {
        let input = egui::RawInput {
            events,
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 600.0))),
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| insert_menu(ui, None, actions));
        output.textures_delta.clear();
    }

    fn inserted(actions: &[Action]) -> Vec<&'static str> {
        actions
            .iter()
            .filter_map(|action| match action {
                Action::Insert { class, .. } => Some(class.name),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn inserting_keeps_the_selection_and_the_explorer_as_they_were() {
        let _classes = crate::class_sync::CUSTOM_CLASSES.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let root = std::env::temp_dir().join(format!("shade-insert-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let mut state = StudioState::new(crate::state::load_project(&root.join("Game"), true).unwrap());
        let workspace = state.edit_game.find_first_child_of_class("Workspace").unwrap();
        let part = Instance::new("Part").unwrap();
        part.set_parent(Some(&workspace)).unwrap();
        state.select(Some(part.clone()));
        let folder = shade_core::instance::class_registry().get("Folder").unwrap();
        let inserted = insert_instance(&mut state, folder, Some(part.clone())).ok().expect("the folder is inserted");
        assert_eq!(inserted.parent().as_ref(), Some(&part));
        assert_eq!(state.selected_instances(), vec![part.clone()], "the selection stays on what the user picked");
        assert!(state.reveal.is_none(), "nothing asks the Explorer to expand the parent");
        assert!(state.dirty);
        let current = state.selection.clone();
        let second = insert_instance(&mut state, folder, current).ok().expect("a second insert goes into the same parent");
        assert_eq!(second.parent().as_ref(), Some(&part));
        state.history.undo().unwrap().0.unwrap();
        assert!(second.parent().is_none(), "each insert is its own undo step");
        assert_eq!(inserted.parent().as_ref(), Some(&part));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn insert_menu_navigates_with_arrow_keys_and_enter() {
        let mut classes = shade_core::instance::creatable_classes();
        classes.sort_by_key(|class| (class.category(), class.name));
        let placeable: Vec<&'static str> = classes.iter().filter(|class| insert_placeable(class, None)).map(|class| class.name).collect();
        assert!(placeable.len() > 3);

        let ctx = egui::Context::default();
        let mut actions = Vec::new();
        frame(&ctx, Vec::new(), &mut actions);
        frame(&ctx, Vec::new(), &mut actions);
        frame(&ctx, vec![key(egui::Key::ArrowDown)], &mut actions);
        frame(&ctx, vec![key(egui::Key::ArrowDown)], &mut actions);
        frame(&ctx, vec![key(egui::Key::ArrowDown), key(egui::Key::ArrowUp)], &mut actions);
        assert!(inserted(&actions).is_empty());
        frame(&ctx, vec![key(egui::Key::Enter)], &mut actions);
        assert_eq!(inserted(&actions), vec![placeable[2]]);

        let ctx = egui::Context::default();
        let mut actions = Vec::new();
        frame(&ctx, Vec::new(), &mut actions);
        frame(&ctx, Vec::new(), &mut actions);
        frame(&ctx, vec![egui::Event::Text("pointlight".into())], &mut actions);
        frame(&ctx, vec![key(egui::Key::Enter)], &mut actions);
        assert!(inserted(&actions).is_empty());

        let ctx = egui::Context::default();
        let mut actions = Vec::new();
        frame(&ctx, Vec::new(), &mut actions);
        frame(&ctx, Vec::new(), &mut actions);
        frame(&ctx, vec![key(egui::Key::ArrowDown)], &mut actions);
        frame(&ctx, vec![key(egui::Key::ArrowDown)], &mut actions);
        frame(&ctx, vec![egui::Event::Text("folder".into())], &mut actions);
        frame(&ctx, vec![key(egui::Key::Enter)], &mut actions);
        assert_eq!(inserted(&actions), vec!["Folder"]);
    }
}
