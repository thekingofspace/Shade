use std::collections::HashMap;
use std::sync::Arc;

use bevy::prelude::*;
use bevy_egui::{EguiContexts, EguiTextureHandle, egui};
use shade_core::datatypes::Vector3;
use shade_core::enums::{KeyCode, UserInputState, UserInputType};
use shade_core::input::{InputMessage, InputObjectData, InputPhase};
use shade_core::instance::gui::LayerState;
use shade_core::instance::{Instance, Variant};
use shade_core::plugin::{LuaPlugin, PluginContext};
use shade_core::scripting::run_api::FrameEvent;
use shade_core::scripting::{RuntimeConfig, ScriptRuntime};

use crate::ui::StudioContext;

const WHEEL_POINTS: f32 = 40.0;

pub struct LoadedPlugin {
    pub name: String,
    pub description: String,
    root: Instance,
    context: Arc<PluginContext>,
    runtime: ScriptRuntime,
}

#[derive(Default)]
pub struct PluginHost {
    pub plugins: Vec<LoadedPlugin>,
    pub failures: Vec<String>,
    pub reload_requested: bool,
    game: Option<Instance>,
    folder_ready: bool,
    selection: Vec<Instance>,
    textures: HashMap<usize, AssetId<Image>>,
    icons: HashMap<String, IconSlot>,
    icon_channel: Option<(crossbeam_channel::Sender<(String, Option<egui::ColorImage>)>, crossbeam_channel::Receiver<(String, Option<egui::ColorImage>)>)>,
    loading: Option<crossbeam_channel::Receiver<Vec<Prepared>>>,
}

enum Prepared {
    Ready { manifest: shade_core::plugin::Manifest, tree: Instance, main: Instance, context: Arc<PluginContext> },
    Failed { label: String, message: String },
}

enum IconSlot {
    Loading,
    Ready(egui::TextureHandle),
    Failed,
}

fn decode_icon(path: &str) -> Option<egui::ColorImage> {
    let bytes = shade_core::pack::read(std::path::Path::new(path)).ok()?;
    let image = image::load_from_memory(&bytes).ok()?.to_rgba8();
    let size = [image.width() as usize, image.height() as usize];
    Some(egui::ColorImage::from_rgba_unmultiplied(size, image.as_raw()))
}

fn poll_icons(ctx: &egui::Context, host: &mut PluginHost) {
    let (sender, receiver) = host.icon_channel.get_or_insert_with(crossbeam_channel::unbounded).clone();
    for (path, image) in receiver.try_iter() {
        let slot = match image {
            Some(image) => IconSlot::Ready(ctx.load_texture(format!("plugin-icon:{path}"), image, egui::TextureOptions::LINEAR)),
            None => IconSlot::Failed,
        };
        host.icons.insert(path, slot);
    }
    for button in shade_core::plugin::buttons() {
        let path = button.icon.lock().clone();
        if path.is_empty() || host.icons.contains_key(&path) {
            continue;
        }
        host.icons.insert(path.clone(), IconSlot::Loading);
        let sender = sender.clone();
        shade_core::tasks::spawn_blocking(move || {
            let image = decode_icon(&path);
            let _ = sender.send((path, image));
        });
    }
}

impl PluginHost {
    pub fn request_reload(&mut self) {
        self.reload_requested = true;
    }

    fn unload_all(&mut self) {
        for plugin in self.plugins.drain(..) {
            plugin.context.unload();
            let _ = plugin.root.destroy();
            plugin.runtime.step();
        }
    }
}

fn reload(context: &mut StudioContext) {
    let root = context.state.project.root().to_path_buf();
    let game = context.state.edit_game.clone();
    let host = &mut context.state.plugins;
    host.unload_all();
    host.failures.clear();
    host.reload_requested = false;
    host.game = Some(game.clone());
    let (gui, _) = shade_core::instance::plugin::attach_studio_services(&game);
    gui.clear_all_children();
    let (sender, receiver) = crossbeam_channel::bounded(1);
    host.loading = Some(receiver);
    shade_core::tasks::spawn_blocking(move || {
        let _ = std::fs::create_dir_all(shade_core::plugin::plugins_dir(&root));
        let prepared = shade_core::plugin::discover(&root)
            .into_iter()
            .map(|discovered| {
                let label = discovered.directory.file_name().map(|name| name.to_string_lossy().to_string()).unwrap_or_default();
                match (shade_core::plugin::build_tree(&root, &discovered), discovered.manifest.clone()) {
                    (Ok((tree, main)), Ok(manifest)) => {
                        let context = PluginContext::new(&root, &manifest.name, discovered.directory.clone(), gui.clone());
                        Prepared::Ready { manifest, tree, main, context }
                    }
                    (Err(message), _) | (Ok(_), Err(message)) => Prepared::Failed { label, message },
                }
            })
            .collect();
        let _ = sender.send(prepared);
    });
}

fn start_prepared(context: &mut StudioContext, prepared: Vec<Prepared>) {
    let root = context.state.project.root().to_path_buf();
    let output = context.output.clone();
    let director = context.director.clone();
    let Some(game) = context.state.plugins.game.clone() else {
        return;
    };
    let host = &mut context.state.plugins;
    for item in prepared {
        let (manifest, tree, main, plugin) = match item {
            Prepared::Ready { manifest, tree, main, context } => (manifest, tree, main, context),
            Prepared::Failed { label, message } => {
                output.error(format!("Plugin {label} failed to load: {message}"));
                host.failures.push(format!("{label}: {message}"));
                continue;
            }
        };
        let config = RuntimeConfig::new(root.clone(), output.with_source(&format!("Plugin {}", manifest.name)), director.clone()).in_studio(true).without_behaviours();
        let runtime = match ScriptRuntime::new(game.clone(), config) {
            Ok(runtime) => runtime,
            Err(error) => {
                output.error(format!("Plugin {} could not start: {error}", manifest.name));
                host.failures.push(format!("{}: {error}", manifest.name));
                continue;
            }
        };
        if let Err(error) = runtime.define_global("plugin", LuaPlugin(plugin.clone())) {
            output.error(format!("Plugin {} could not start: {error}", manifest.name));
            continue;
        }
        runtime.run_script(&main);
        output.info(format!("Loaded plugin {}", manifest.name));
        host.plugins.push(LoadedPlugin { name: manifest.name.clone(), description: manifest.description.clone(), root: tree, context: plugin, runtime });
    }
}

pub fn tick(context: &mut StudioContext, delta: f64) {
    context.state.plugins.folder_ready = true;
    let attached = context.state.plugins.game.as_ref() == Some(&context.state.edit_game);
    if !attached || context.state.plugins.reload_requested {
        reload(context);
    }
    let finished = context.state.plugins.loading.as_ref().and_then(|receiver| receiver.try_recv().ok());
    if let Some(prepared) = finished {
        context.state.plugins.loading = None;
        start_prepared(context, prepared);
    }
    for plugin in &context.state.plugins.plugins {
        plugin.runtime.step();
        plugin.runtime.fire_frame_event(FrameEvent::Heartbeat, delta);
    }
    let selected = context.state.selected_instances();
    if selected != context.state.plugins.selection {
        shade_core::plugin::sync_selection_from_studio(selected.clone());
        context.state.plugins.selection = selected;
    }
    if let Some(items) = shade_core::plugin::take_script_selection() {
        let items: Vec<Instance> = items.into_iter().filter(|instance| !instance.is_destroyed()).collect();
        context.state.select_many(items.clone(), false);
        context.state.plugins.selection = items;
    }
}

pub fn shutdown(host: &mut PluginHost) {
    host.unload_all();
}

fn object(input_type: UserInputType, key: KeyCode, state: UserInputState, position: Vec2) -> InputObjectData {
    InputObjectData { input_type, key_code: key, state, position: Vector3::new(position.x, position.y, 0.0), delta: Vector3::ZERO }
}

fn message(phase: InputPhase, object: InputObjectData) -> InputMessage {
    InputMessage::Input { phase, object, processed: false }
}

fn map_key(key: egui::Key) -> Option<KeyCode> {
    use egui::Key as K;
    Some(match key {
        K::Enter => KeyCode::Return,
        K::Escape => KeyCode::Escape,
        K::Backspace => KeyCode::Backspace,
        K::Delete => KeyCode::Delete,
        K::Tab => KeyCode::Tab,
        K::Space => KeyCode::Space,
        K::ArrowUp => KeyCode::Up,
        K::ArrowDown => KeyCode::Down,
        K::ArrowLeft => KeyCode::Left,
        K::ArrowRight => KeyCode::Right,
        K::Home => KeyCode::Home,
        K::End => KeyCode::End,
        K::PageUp => KeyCode::PageUp,
        K::PageDown => KeyCode::PageDown,
        _ => return None,
    })
}

fn widget_messages(ui: &egui::Ui, response: &egui::Response, local: Option<Vec2>, focused: bool) -> (Vec<InputMessage>, String) {
    let position = local.unwrap_or(Vec2::splat(-1.0e6));
    let hovered = response.hovered() || response.dragged();
    ui.input(|input| {
        let mut messages = Vec::new();
        let mut typed = String::new();
        if hovered && input.pointer.delta() != egui::Vec2::ZERO {
            messages.push(message(InputPhase::Changed, object(UserInputType::MouseMovement, KeyCode::Unknown, UserInputState::Change, position)));
        }
        for (button, kind) in [
            (egui::PointerButton::Primary, UserInputType::MouseButton1),
            (egui::PointerButton::Secondary, UserInputType::MouseButton2),
            (egui::PointerButton::Middle, UserInputType::MouseButton3),
        ] {
            if hovered && input.pointer.button_pressed(button) {
                messages.push(message(InputPhase::Began, object(kind, KeyCode::Unknown, UserInputState::Begin, position)));
            }
            if input.pointer.button_released(button) {
                messages.push(message(InputPhase::Ended, object(kind, KeyCode::Unknown, UserInputState::End, position)));
            }
        }
        if hovered && input.smooth_scroll_delta.y != 0.0 {
            let mut wheel = object(UserInputType::MouseWheel, KeyCode::Unknown, UserInputState::Change, position);
            wheel.delta = Vector3::new(0.0, 0.0, input.smooth_scroll_delta.y / WHEEL_POINTS);
            messages.push(message(InputPhase::Changed, wheel));
        }
        if focused {
            for event in &input.events {
                match event {
                    egui::Event::Text(text) => typed.push_str(text),
                    egui::Event::Key { key, pressed, .. } => {
                        if let Some(code) = map_key(*key) {
                            let (phase, state) = if *pressed { (InputPhase::Began, UserInputState::Begin) } else { (InputPhase::Ended, UserInputState::End) };
                            messages.push(message(phase, object(UserInputType::Keyboard, code, state, position)));
                        }
                    }
                    _ => {}
                }
            }
        }
        (messages, typed)
    })
}

pub fn widget_windows(ctx: &egui::Context, contexts: &mut EguiContexts, context: &mut StudioContext) {
    poll_icons(ctx, &mut context.state.plugins);
    if context.state.is_playing() {
        return;
    }
    let Some(gui) = shade_core::instance::game::get_service(&context.state.edit_game, "PluginGUI") else {
        return;
    };
    let widgets: Vec<Instance> = gui.children().into_iter().filter(|child| child.class_name() == "PluginWidget").collect();
    let live: Vec<usize> = widgets.iter().map(Instance::ptr_id).collect();
    let stale: Vec<usize> = context.state.plugins.textures.keys().filter(|key| !live.contains(key)).copied().collect();
    for key in stale {
        if let Some(id) = context.state.plugins.textures.remove(&key) {
            contexts.remove_image(id);
        }
    }
    for widget in widgets {
        let Some(state) = widget.with_state(|state: &LayerState| state.clone()) else {
            continue;
        };
        if !state.enabled {
            shade_core::gui::input::forget_widget(&widget);
            continue;
        }
        let title = if state.title.trim().is_empty() { widget.name() } else { state.title.clone() };
        let mut open = true;
        let texture = shade_core::render::gui_world::widget_texture(&widget);
        let texture_id = texture.as_ref().map(|(handle, _)| {
            let key = widget.ptr_id();
            if let Some(previous) = context.state.plugins.textures.get(&key).copied()
                && previous != handle.id()
            {
                contexts.remove_image(previous);
            }
            context.state.plugins.textures.insert(key, handle.id());
            contexts.add_image(EguiTextureHandle::Weak(handle.id()))
        });
        egui::Window::new(title)
            .id(egui::Id::new(("plugin_widget", widget.uuid())))
            .open(&mut open)
            .default_size([state.floating_size.x.max(60.0), state.floating_size.y.max(40.0)])
            .min_size([state.minimum_size.x.max(40.0), state.minimum_size.y.max(30.0)])
            .resizable(state.resizable)
            .collapsible(true)
            .show(ctx, |ui| {
                let available = ui.available_size().max(egui::vec2(1.0, 1.0));
                shade_core::plugin::set_widget_size(&widget, Vec2::new(available.x, available.y));
                let (rect, response) = ui.allocate_exact_size(available, egui::Sense::click_and_drag());
                if let (Some(id), Some((_, uv))) = (texture_id, texture.as_ref()) {
                    ui.painter().image(id, rect, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(uv.x, uv.y)), egui::Color32::WHITE);
                }
                let local = response.hover_pos().or_else(|| response.dragged().then(|| ui.input(|input| input.pointer.interact_pos())).flatten()).map(|pointer| Vec2::new(pointer.x - rect.min.x, pointer.y - rect.min.y));
                let focused = shade_core::gui::input::widget_focused(&widget);
                let (messages, typed) = widget_messages(ui, &response, local, focused);
                let (events, _) = shade_core::gui::input::process_widget_input(&widget, local.filter(|_| response.hovered() || response.dragged()), messages, typed);
                for event in events {
                    shade_core::scripting::input_api::fire_gui(event);
                }
            });
        if !open {
            let _ = widget.set_property("Enabled", Variant::Bool(false));
            shade_core::gui::input::forget_widget(&widget);
        }
    }
}

const PLUGIN_BUTTON: egui::Vec2 = egui::vec2(74.0, 60.0);

pub(crate) fn plugin_button(ui: &mut egui::Ui, icon: Option<&egui::TextureHandle>, label: &str, active: bool, enabled: bool, hint: &str) -> egui::Response {
    let sense = if enabled { egui::Sense::click() } else { egui::Sense::hover() };
    let (rect, response) = ui.allocate_exact_size(PLUGIN_BUTTON, sense);
    let visuals = if enabled { ui.style().interact(&response) } else { &ui.visuals().widgets.noninteractive };
    if response.hovered() && enabled {
        ui.painter().rect_filled(rect, 6.0, visuals.weak_bg_fill);
    }
    if active {
        let stroke = egui::Stroke::new(1.5, ui.visuals().selection.stroke.color);
        ui.painter().rect(rect, 6.0, ui.visuals().selection.bg_fill.gamma_multiply(0.35), stroke, egui::StrokeKind::Inside);
    }
    let color = if enabled { visuals.text_color() } else { ui.visuals().weak_text_color() };
    let glyph = egui::Rect::from_center_size(rect.center_top() + egui::vec2(0.0, 20.0), egui::vec2(24.0, 24.0));
    match icon {
        Some(texture) => {
            let tint = if enabled { egui::Color32::WHITE } else { egui::Color32::from_white_alpha(110) };
            ui.painter().image(texture.id(), glyph, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), tint);
        }
        None => crate::ui::icons::paint(ui.painter(), glyph, crate::ui::icons::Icon::Generic, color),
    }
    let label = if label.chars().count() > 12 { format!("{}…", label.chars().take(11).collect::<String>()) } else { label.to_string() };
    ui.painter().text(rect.center_bottom() - egui::vec2(0.0, 6.0), egui::Align2::CENTER_BOTTOM, label, egui::FontId::proportional(12.5), color);
    if hint.is_empty() { response } else { response.on_hover_text(hint) }
}

fn toolbar_group(ui: &mut egui::Ui, state: &crate::state::StudioState, toolbar: &shade_core::plugin::PluginToolbar, buttons: &[Arc<shade_core::plugin::PluginButton>]) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            for button in buttons.iter().filter(|button| button.toolbar == toolbar.id) {
                let enabled = button.enabled.load(std::sync::atomic::Ordering::Relaxed);
                let active = button.active.load(std::sync::atomic::Ordering::Relaxed);
                let text = button.text.lock().clone();
                let tooltip = button.tooltip.lock().clone();
                let path = button.icon.lock().clone();
                let icon = match state.plugins.icons.get(&path) {
                    Some(IconSlot::Ready(texture)) => Some(texture),
                    _ => None,
                };
                let response = plugin_button(ui, icon, &text, active, enabled, &tooltip);
                if enabled && response.clicked() && button.click.has_bindings() {
                    button.click.fire(Vec::new());
                }
            }
        });
        ui.add_sized([ui.min_rect().width().max(60.0), 12.0], egui::Label::new(egui::RichText::new(&toolbar.name).small().weak()));
    });
}

pub fn ribbon_tab_id(name: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    name.hash(&mut hasher);
    hasher.finish()
}

fn extensions_group(ui: &mut egui::Ui, state: &crate::state::StudioState, actions: &mut Vec<crate::ui::Action>) {
    let idle = !state.reload.busy() && !state.is_playing();
    let hint = match &state.reload.phase {
        crate::extension_reload::Phase::Idle if state.is_playing() => String::from("Stop Play to reload extensions"),
        crate::extension_reload::Phase::Idle => String::from("Rebuild Studio with the crates in extensions/ and restart into it, keeping unsaved changes (Ctrl+Shift+R)"),
        _ => format!("Extensions: {}", state.reload.describe()),
    };
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            let label = if matches!(state.reload.phase, crate::extension_reload::Phase::Idle) { "Reload" } else { "Building" };
            if plugin_button(ui, None, label, !idle, idle, &hint).clicked() {
                actions.push(crate::ui::Action::ReloadExtensions { force: false });
            }
            if plugin_button(ui, None, "Packages", state.packages.open, true, "Browse, install, update and remove extension packages").clicked() {
                actions.push(crate::ui::Action::OpenPackages);
            }
            let folder = state.project.extensions_dir();
            if plugin_button(ui, None, "Folder", false, true, &folder.display().to_string()).clicked() {
                actions.push(crate::ui::Action::OpenPath(folder));
            }
        });
        ui.add_sized([ui.min_rect().width().max(60.0), 12.0], egui::Label::new(egui::RichText::new("Extensions").small().weak()));
    });
}

pub fn plugins_tab(ui: &mut egui::Ui, state: &crate::state::StudioState, actions: &mut Vec<crate::ui::Action>, tab: Option<&str>) {
    let tab_name = tab.unwrap_or(shade_core::plugin::DEFAULT_TAB);
    let toolbars: Vec<Arc<shade_core::plugin::PluginToolbar>> = shade_core::plugin::toolbars().into_iter().filter(|toolbar| toolbar.tab == tab_name).collect();
    let buttons = shade_core::plugin::buttons();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        if tab.is_none() {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    if plugin_button(ui, None, "Reload", false, true, "Unload every plugin and load the plugins folder again").clicked() {
                        actions.push(crate::ui::Action::ReloadPlugins);
                    }
                    let folder = shade_core::plugin::plugins_dir(state.project.root());
                    if plugin_button(ui, None, "Folder", false, true, &folder.display().to_string()).clicked() {
                        actions.push(crate::ui::Action::OpenPath(folder));
                    }
                });
                ui.add_sized([ui.min_rect().width().max(60.0), 12.0], egui::Label::new(egui::RichText::new("Plugins").small().weak()));
            });
            ui.separator();
            extensions_group(ui, state, actions);
        }
        for (index, toolbar) in toolbars.iter().enumerate() {
            if tab.is_none() || index > 0 {
                ui.separator();
            }
            toolbar_group(ui, state, toolbar, &buttons);
        }
        if tab.is_none() && toolbars.is_empty() {
            ui.separator();
            let message = if state.plugins.plugins.is_empty() { "No plugins loaded" } else { "No plugin toolbars on this tab" };
            ui.label(egui::RichText::new(message).weak());
        }
        if tab.is_none() && !state.plugins.failures.is_empty() {
            ui.separator();
            ui.label(egui::RichText::new(format!("{} failed", state.plugins.failures.len())).color(crate::appearance::palette(ui.ctx()).error))
                .on_hover_text(state.plugins.failures.join("\n"));
        }
    });
}
