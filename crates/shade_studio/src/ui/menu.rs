use bevy_egui::egui;
use shade_core::CameraType;
use shade_core::enums::ShadeEnum;
use shade_core::instance::{ClassHandle, Variant};

use super::icons::Icon;
use super::{Action, insert_menu};
use crate::settings::StudioSettings;
use crate::state::{RibbonTab, StudioState};

const RIBBON_BUTTON: egui::Vec2 = egui::vec2(74.0, 60.0);
const RIBBON_BODY_HEIGHT: f32 = 74.0;

pub fn menu_bar(ui: &mut egui::Ui, state: &StudioState, settings: &StudioSettings, updates: &mut crate::updates::Updates, actions: &mut Vec<Action>) {
    egui::MenuBar::new().ui(ui, |ui| {
        ui.menu_button("File", |ui| {
            let item = |ui: &mut egui::Ui, actions: &mut Vec<Action>, label: &str, shortcut: &str, action: fn() -> Action| {
                if ui.add(egui::Button::new(label).shortcut_text(shortcut)).clicked() {
                    actions.push(action());
                    ui.close();
                }
            };
            item(ui, actions, "New Project…", "", || Action::NewProject);
            item(ui, actions, "Open Project…", "", || Action::OpenProject);
            item(ui, actions, "Close Project", "", || Action::CloseProject);
            ui.separator();
            item(ui, actions, "Save", "Ctrl+S", || Action::Save);
            item(ui, actions, "New Scene…", "", || Action::NewScene);
            ui.separator();
            item(ui, actions, "Settings…", "", || Action::OpenSettings);
            item(ui, actions, "Compile", "", || Action::Compile);
            ui.separator();
            if ui.button("Open Project Folder").clicked() {
                actions.push(Action::OpenPath(state.project.root().to_path_buf()));
                ui.close();
            }
            ui.separator();
            item(ui, actions, "Exit", "", || Action::Exit);
        });
        ui.menu_button("Edit", |ui| {
            if ui.add_enabled(state.history.can_undo(), egui::Button::new("Undo").shortcut_text("Ctrl+Z")).clicked() {
                actions.push(Action::Undo);
                ui.close();
            }
            if ui.add_enabled(state.history.can_redo(), egui::Button::new("Redo").shortcut_text("Ctrl+Y")).clicked() {
                actions.push(Action::Redo);
                ui.close();
            }
            ui.separator();
            let selection = state.selection.clone().filter(|selection| !selection.is_identity_locked());
            let enabled = selection.is_some();
            if ui.add_enabled(enabled, egui::Button::new("Rename").shortcut_text("F2")).clicked() {
                actions.extend(selection.clone().map(Action::BeginRename));
                ui.close();
            }
            if ui.add_enabled(enabled, egui::Button::new("Duplicate").shortcut_text("Ctrl+D")).clicked() {
                actions.extend(selection.clone().map(Action::Duplicate));
                ui.close();
            }
            if ui.add_enabled(enabled, egui::Button::new("Delete").shortcut_text("Del")).clicked() {
                actions.extend(selection.map(Action::Delete));
                ui.close();
            }
        });
        ui.menu_button("View", |ui| {
            let layout = &settings.layout;
            for (label, mut value) in [
                ("Asset Browser", layout.show_assets),
                ("Explorer", layout.show_explorer),
                ("Properties", layout.show_properties),
                ("Output", layout.show_output),
            ] {
                if ui.checkbox(&mut value, label).changed() {
                    actions.push(Action::TogglePanel(label));
                }
            }
        });
        ui.menu_button("Insert", |ui| insert_menu(ui, state.selection.clone(), actions));
        ui.menu_button("Project", |ui| {
            if ui.button("New Class…").on_hover_text("Add a custom instance class: a .class declaration and its Luau unit in classes/").clicked() {
                actions.push(Action::NewClass);
                ui.close();
            }
            if ui.button("New Trait…").on_hover_text("Add a trait (classes/<Name>.trait) whose members classes get with `implements <Name>`").clicked() {
                actions.push(Action::NewTrait);
                ui.close();
            }
            if ui.button("New Enum…").on_hover_text("Add a custom enum (classes/<Name>.enum) usable as Enum.<Name> and as a class property type").clicked() {
                actions.push(Action::NewEnum);
                ui.close();
            }
            if ui.button("New Global…").on_hover_text("Add a global (classes/<Name>.global) that every script, module and unit can use; its unit returns the value").clicked() {
                actions.push(Action::NewGlobal);
                ui.close();
            }
            if ui.button("New Extension…").clicked() {
                actions.push(Action::NewExtension);
                ui.close();
            }
            if ui.button("Packages…").on_hover_text("Browse, install, update and remove extension packages from the Shade package index").clicked() {
                actions.push(Action::OpenPackages);
                ui.close();
            }
            let busy = state.reload.busy() || state.is_playing();
            let label = match &state.reload.phase {
                crate::extension_reload::Phase::Building { .. } => "Building Extensions…",
                crate::extension_reload::Phase::Restarting { .. } => "Restarting Studio…",
                crate::extension_reload::Phase::Idle => "Reload Extensions",
            };
            if ui
                .add_enabled(!busy, egui::Button::new(label).shortcut_text("Ctrl+Shift+R"))
                .on_hover_text("Rebuild Studio with the crates in extensions/ and restart into it. Unsaved changes, camera, selection and layout are kept. Stop Play first.")
                .clicked()
            {
                actions.push(Action::ReloadExtensions { force: false });
                ui.close();
            }
            if ui
                .add_enabled(!busy, egui::Button::new("Rebuild and Reload Extensions"))
                .on_hover_text("Build and restart even when no extension source changed")
                .clicked()
            {
                actions.push(Action::ReloadExtensions { force: true });
                ui.close();
            }
            if !state.missing_extensions.is_empty() {
                ui.weak(format!("Not loaded in this Studio: {}", state.missing_extensions.join(", ")));
            }
            if ui.button("Open Extensions Folder").clicked() {
                actions.push(Action::OpenPath(state.project.extensions_dir()));
                ui.close();
            }
            if ui.button("Open Build Folder").clicked() {
                actions.push(Action::OpenPath(state.project.root().join(&state.project.settings().compile.output_directory)));
                ui.close();
            }
        });
        ui.menu_button("Help", |ui| {
            if ui.button("About Shade Studio").clicked() {
                actions.push(Action::About);
                ui.close();
            }
            if ui.button("Support Shade on Patreon").clicked() {
                actions.push(Action::OpenUrl(super::settings::SUPPORT_URL));
                ui.close();
            }
            ui.separator();
            updates.menu_items(ui);
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| updates.indicator(ui));
    });
}

fn ribbon_button(ui: &mut egui::Ui, icon: Icon, label: &str, enabled: bool, hint: &str) -> egui::Response {
    let sense = if enabled { egui::Sense::click() } else { egui::Sense::hover() };
    let (rect, response) = ui.allocate_exact_size(RIBBON_BUTTON, sense);
    let visuals = if enabled { ui.style().interact(&response) } else { &ui.visuals().widgets.noninteractive };
    if response.hovered() && enabled {
        ui.painter().rect_filled(rect, 6.0, visuals.weak_bg_fill);
    }
    let color = if enabled { visuals.text_color() } else { ui.visuals().weak_text_color() };
    let glyph = egui::Rect::from_center_size(rect.center_top() + egui::vec2(0.0, 20.0), egui::vec2(24.0, 24.0));
    super::icons::paint(ui.painter(), glyph, icon, color);
    ui.painter().text(rect.center_bottom() - egui::vec2(0.0, 6.0), egui::Align2::CENTER_BOTTOM, label, egui::FontId::proportional(12.5), color);
    response.on_hover_text(hint)
}

fn clicked(response: &egui::Response, enabled: bool) -> bool {
    enabled && response.clicked()
}

pub fn ribbon(ui: &mut egui::Ui, state: &StudioState, actions: &mut Vec<Action>) {
    ui.spacing_mut().item_spacing.y = 2.0;
    ui.horizontal(|ui| {
        let mut tab = state.ribbon;
        ui.selectable_value(&mut tab, RibbonTab::Home, "Home");
        ui.selectable_value(&mut tab, RibbonTab::Modelling, "Modelling");
        ui.selectable_value(&mut tab, RibbonTab::Plugins, "Plugins");
        for name in shade_core::plugin::ribbon_tabs() {
            ui.selectable_value(&mut tab, RibbonTab::Plugin(crate::plugins::ribbon_tab_id(&name)), name);
        }
        if tab != state.ribbon {
            actions.push(Action::SetRibbon(tab));
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let mode = if state.is_playing() { "Playing" } else if state.compiling { "Compiling" } else { "Editing" };
            ui.label(egui::RichText::new(format!("{mode} · {} · {}", state.scene, state.status)).small().weak());
        });
    });
    let size = egui::vec2(ui.available_width(), RIBBON_BODY_HEIGHT);
    ui.allocate_ui_with_layout(size, egui::Layout::left_to_right(egui::Align::Min), |ui| {
        ui.set_min_size(size);
        ui.set_max_size(size);
        let clip = ui.max_rect().intersect(ui.clip_rect());
        ui.set_clip_rect(clip);
        match state.ribbon {
            RibbonTab::Home => home_tab(ui, state, actions),
            RibbonTab::Modelling => modelling_tab(ui, state, actions),
            RibbonTab::Plugins => crate::plugins::plugins_tab(ui, state, actions, None),
            RibbonTab::Plugin(id) => match shade_core::plugin::ribbon_tabs().into_iter().find(|name| crate::plugins::ribbon_tab_id(name) == id) {
                Some(name) => crate::plugins::plugins_tab(ui, state, actions, Some(&name)),
                None => home_tab(ui, state, actions),
            },
        }
    });
}

fn tool_buttons(ui: &mut egui::Ui, state: &StudioState, actions: &mut Vec<Action>) {
    use crate::modelling::{Command, Tool};
    let editing = !state.is_playing();
    for (tool, icon) in Tool::ALL.into_iter().zip([Icon::Cursor, Icon::Move, Icon::Scale, Icon::Rotate]) {
        let response = ribbon_toggle(ui, icon, tool.label(), state.modelling.tool == tool, editing, &format!("{} tool ({})", tool.label(), tool.shortcut()));
        if clicked(&response, editing) {
            actions.push(Action::Modelling(Command::SetTool(tool)));
        }
    }
}

fn home_tab(ui: &mut egui::Ui, state: &StudioState, actions: &mut Vec<Action>) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        let playing = state.is_playing();
        if clicked(&ribbon_button(ui, Icon::Play, "Play", !playing, "Play the current scene (F5)"), !playing) {
            actions.push(Action::Play);
        }
        if clicked(&ribbon_button(ui, Icon::Stop, "Stop", playing, "Stop playing (Shift+F5)"), playing) {
            actions.push(Action::Stop);
        }
        ui.separator();
        if clicked(&ribbon_button(ui, Icon::Save, "Save", true, "Save scene, shared, server and FileStorage (Ctrl+S)"), true) {
            actions.push(Action::Save);
        }
        let can_compile = !state.compiling && !playing;
        if state.compiling {
            if clicked(&ribbon_button(ui, Icon::Package, "Building…", true, "Show the compile progress"), true) {
                actions.push(Action::ShowCompile(true));
            }
        } else if clicked(&ribbon_button(ui, Icon::Package, "Compile", can_compile, "Build for the platforms selected in Settings > Compile"), can_compile) {
            actions.push(Action::Compile);
        }
        let compile_to = ribbon_button(ui, Icon::Target, "Compile To…", can_compile, "Build for a specific platform");
        if can_compile {
            egui::Popup::menu(&compile_to).show(|ui| {
                for (label, windows, linux) in [("Windows", true, false), ("Linux", false, true), ("Windows + Linux", true, true)] {
                    if ui.button(label).clicked() {
                        actions.push(Action::CompileTo { windows, linux });
                    }
                }
            });
        }
        if clicked(&ribbon_button(ui, Icon::Gear, "Settings", true, "Studio, project, compile and environment settings"), true) {
            actions.push(Action::OpenSettings);
        }
        ui.separator();
        tool_buttons(ui, state, actions);
        ui.separator();
        let editable = state.selection.clone().filter(|selection| !selection.is_identity_locked());
        let enabled = editable.is_some();
        if clicked(&ribbon_button(ui, Icon::Duplicate, "Duplicate", enabled, "Duplicate the selection (Ctrl+D)"), enabled) {
            actions.extend(editable.clone().map(Action::Duplicate));
        }
        if clicked(&ribbon_button(ui, Icon::Trash, "Delete", enabled, "Delete the selection (Del)"), enabled) {
            actions.extend(editable.map(Action::Delete));
        }
        ui.separator();
        let can_edit = !playing;
        if clicked(&ribbon_button(ui, Icon::Model, "Import", can_edit, "Import a Shade model (.ssmf) or a Roblox model or place (.rbxm, .rbxmx, .rbxl, .rbxlx)"), can_edit) {
            actions.push(Action::ImportRoblox);
        }
        let can_export = !state.selected_instances().iter().all(|instance| instance.is_service() || instance.is_data_model());
        if clicked(&ribbon_button(ui, Icon::Package, "Export", can_export, "Export the selection as a Shade model (.ssmf, with its scripts and assets) or a Roblox model (.rbxm, .rbxmx)"), can_export) {
            actions.push(Action::ExportRoblox);
        }
        if let Some(camera) = state.data_model().and_then(|game| game.current_camera()) {
            ui.separator();
            let (icon, label, next) = match camera.camera_type() {
                CameraType::Freecam => (Icon::Camera, "Freecam", CameraType::Scriptable),
                CameraType::Scriptable => (Icon::Lock, "Scriptable", CameraType::Freecam),
            };
            if clicked(&ribbon_button(ui, icon, label, true, "Toggle the current camera between Freecam and Scriptable"), true) {
                actions.push(Action::SetProperty {
                    instance: camera.instance().clone(),
                    property: "CameraType",
                    value: Variant::Enum(next.to_item()),
                });
            }
        }
    });
}

fn modelling_tab(ui: &mut egui::Ui, state: &StudioState, actions: &mut Vec<Action>) {
    use crate::modelling::{Command, Space};
    let modelling = &state.modelling;
    let editing = !state.is_playing();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        tool_buttons(ui, state, actions);
        ui.separator();
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            ui.horizontal(|ui| {
                let mut snap = modelling.snap_move;
                if ui.checkbox(&mut snap, "Move").on_hover_text("Snap moves and resizes to this many studs").changed() {
                    actions.push(Action::Modelling(Command::SetSnapMove(snap)));
                }
                let mut step = modelling.move_snap;
                if ui.add_enabled(snap, egui::DragValue::new(&mut step).speed(0.05).range(0.001..=1000.0).suffix(" studs")).changed() {
                    actions.push(Action::Modelling(Command::SetMoveSnap(step)));
                }
            });
            ui.horizontal(|ui| {
                let mut snap = modelling.snap_rotate;
                if ui.checkbox(&mut snap, "Rotate").on_hover_text("Snap rotations to this many degrees").changed() {
                    actions.push(Action::Modelling(Command::SetSnapRotate(snap)));
                }
                let mut step = modelling.rotate_snap;
                if ui.add_enabled(snap, egui::DragValue::new(&mut step).speed(0.5).range(0.01..=180.0).suffix("°")).changed() {
                    actions.push(Action::Modelling(Command::SetRotateSnap(step)));
                }
            });
            ui.horizontal(|ui| {
                let mut snap = modelling.snap_parts;
                if ui.checkbox(&mut snap, "Snap to Parts").on_hover_text("Moved parts line up flush with nearby part faces").changed() {
                    actions.push(Action::Modelling(Command::SetSnapParts(snap)));
                }
                let mut space = modelling.space;
                ui.selectable_value(&mut space, Space::World, "World");
                ui.selectable_value(&mut space, Space::Local, "Local").on_hover_text("Toggle with Ctrl+L");
                if space != modelling.space {
                    actions.push(Action::Modelling(Command::SetSpace(space)));
                }
            });
        });
        ui.separator();
        let has_parts = state.selected_instances().iter().any(|instance| instance.is_a("BasePart"));
        let pivot = ribbon_toggle(ui, Icon::Pivot, "Edit Pivot", modelling.edit_pivot, editing, "Move and rotate the Pivot instead of the part");
        if clicked(&pivot, editing) {
            actions.push(Action::Modelling(Command::SetEditPivot(!modelling.edit_pivot)));
        }
        if clicked(&ribbon_button(ui, Icon::ResetPivot, "Reset Pivot", editing && has_parts, "Put the Pivot back at the part centre"), editing && has_parts) {
            actions.push(Action::Modelling(Command::ResetPivot));
        }
        ui.separator();
        let parts = state.selected_instances().iter().filter(|instance| instance.is_a("BasePart")).count();
        let can_union = editing && parts >= 2;
        if clicked(&ribbon_button(ui, Icon::Union, "Union", can_union, "Combine the selected parts into one Union"), can_union) {
            actions.push(Action::Modelling(Command::Union));
        }
        let can_separate = editing && state.selected_instances().iter().any(|instance| instance.class_name() == "Union");
        if clicked(&ribbon_button(ui, Icon::Separate, "Separate", can_separate, "Split the selected Unions back into parts"), can_separate) {
            actions.push(Action::Modelling(Command::Ununion));
        }
        ui.separator();
        if clicked(&ribbon_button(ui, Icon::Animation, "Animate", editing, "Open the Animation Editor for the selected Model"), editing) {
            actions.push(Action::OpenAnimationEditor(None));
        }
        let groups = ribbon_toggle(ui, Icon::Collision, "Collisions", state.collision_groups_open, true, "Choose which collision groups interact");
        if clicked(&groups, true) {
            actions.push(Action::ToggleCollisionGroups);
        }
    });
}

fn ribbon_toggle(ui: &mut egui::Ui, icon: Icon, label: &str, active: bool, enabled: bool, hint: &str) -> egui::Response {
    let response = ribbon_button(ui, icon, label, enabled, hint);
    if active {
        let stroke = egui::Stroke::new(1.5, ui.visuals().selection.stroke.color);
        ui.painter().rect(response.rect, 6.0, ui.visuals().selection.bg_fill.gamma_multiply(0.35), stroke, egui::StrokeKind::Inside);
    }
    response
}
