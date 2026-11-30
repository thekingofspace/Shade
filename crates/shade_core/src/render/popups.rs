use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};

use bevy::camera::{ClearColorConfig, RenderTarget};
use bevy::input::ButtonState;
use bevy::input::mouse::MouseButtonInput;
use bevy::prelude::*;
use bevy::window::{ClosingWindow, Monitor, PrimaryMonitor, WindowLevel, WindowPosition, WindowRef, WindowResolution};

use super::gui_world::{WorldGuiJobs, WorldJob};
use crate::datatypes::Vector3;
use crate::enums::{KeyCode, UserInputType};
use crate::input::{InputMessage, InputPhase};

const POPUP_ORDER: i32 = 100;
const MARGIN: f32 = 24.0;
const BOTTOM_MARGIN: f32 = 72.0;
const GAP: f32 = 12.0;

static HOVERED: AtomicBool = AtomicBool::new(false);

pub fn pointer_in_popup() -> bool {
    HOVERED.load(Ordering::Acquire)
}

struct PopupWindow {
    window: Entity,
    camera: Entity,
    gui: crate::instance::Instance,
}

const CLOSE_FRAMES: u32 = 3;

#[derive(Resource, Default)]
pub struct PopupWindows {
    windows: HashMap<u64, PopupWindow>,
    closing: Vec<(Entity, u32)>,
}

fn default_position(slot: usize, size: Vec2, monitor: Option<&Monitor>) -> WindowPosition {
    let Some(monitor) = monitor else {
        return WindowPosition::Automatic;
    };
    let scale = monitor.scale_factor as f32;
    let screen = Vec2::new(monitor.physical_width as f32, monitor.physical_height as f32) / scale;
    let x = screen.x - size.x - MARGIN;
    let y = screen.y - BOTTOM_MARGIN - (slot as f32 + 1.0) * (size.y + GAP);
    WindowPosition::At(monitor.physical_position + (Vec2::new(x, y.max(MARGIN)) * scale).as_ivec2())
}

fn button_type(button: MouseButton) -> Option<UserInputType> {
    match button {
        MouseButton::Left => Some(UserInputType::MouseButton1),
        MouseButton::Right => Some(UserInputType::MouseButton2),
        MouseButton::Middle => Some(UserInputType::MouseButton3),
        _ => None,
    }
}

#[allow(clippy::too_many_arguments)]
pub fn sync_popups(
    mut commands: Commands,
    mut state: ResMut<PopupWindows>,
    mut jobs: ResMut<WorldGuiJobs>,
    monitors: Query<&Monitor, With<PrimaryMonitor>>,
    windows: Query<&Window>,
    mut buttons: MessageReader<MouseButtonInput>,
) {
    let active = crate::popup::tick();
    let monitor = monitors.iter().next();
    let live: Vec<u64> = active.iter().map(|popup| popup.id).collect();
    state.closing.retain_mut(|(window, frames)| {
        *frames += 1;
        if *frames >= CLOSE_FRAMES {
            commands.entity(*window).try_despawn();
            false
        } else {
            true
        }
    });
    let mut closing = Vec::new();
    state.windows.retain(|id, popup| {
        let keep = live.contains(id) && windows.get(popup.window).is_ok();
        if !keep {
            commands.entity(popup.camera).try_despawn();
            if windows.get(popup.window).is_ok() {
                commands.entity(popup.window).try_insert(ClosingWindow);
                closing.push((popup.window, 0));
            }
            crate::gui::input::forget_widget(&popup.gui);
            if live.contains(id) {
                crate::popup::close(*id);
            }
        }
        keep
    });
    state.closing.extend(closing);
    for (slot, popup) in active.iter().enumerate() {
        if state.windows.contains_key(&popup.id) {
            continue;
        }
        let scale = monitor.map(|monitor| monitor.scale_factor as f32).unwrap_or(1.0);
        let position = match popup.position {
            Some(position) => WindowPosition::At(monitor.map(|monitor| monitor.physical_position).unwrap_or_default() + (position * scale).as_ivec2()),
            None => default_position(slot, popup.size, monitor),
        };
        let physical = (popup.size * scale).round().as_uvec2().max(UVec2::ONE);
        let window = commands
            .spawn(Window {
                title: popup.gui.name(),
                decorations: false,
                transparent: true,
                composite_alpha_mode: bevy::window::CompositeAlphaMode::PreMultiplied,
                resizable: false,
                focused: false,
                skip_taskbar: true,
                window_level: WindowLevel::AlwaysOnTop,
                position,
                resolution: WindowResolution::new(physical.x, physical.y),
                ..default()
            })
            .id();
        let camera = commands
            .spawn((Camera2d, Camera { order: 50 + slot as isize, clear_color: ClearColorConfig::Custom(Color::NONE), ..default() }, RenderTarget::Window(WindowRef::Entity(window))))
            .id();
        state.windows.insert(popup.id, PopupWindow { window, camera, gui: popup.gui.clone() });
    }
    let mut hovered = false;
    let clicks: Vec<MouseButtonInput> = buttons.read().cloned().collect();
    for popup in &active {
        let Some(entry) = state.windows.get(&popup.id) else {
            continue;
        };
        let Ok(window) = windows.get(entry.window) else {
            continue;
        };
        let size = Vec2::new(window.width(), window.height()).max(Vec2::ONE);
        jobs.0.push(WorldJob { layer: popup.gui.clone(), size, camera: Some(entry.camera), origin: Vec2::ZERO, order: POPUP_ORDER, widget: true, scale: Vec2::ONE });
        let cursor = window.cursor_position();
        hovered |= cursor.is_some();
        let position = cursor.map(|point| Vector3::new(point.x, point.y, 0.0)).unwrap_or(Vector3::ZERO);
        let messages: Vec<InputMessage> = clicks
            .iter()
            .filter(|click| click.window == entry.window)
            .filter_map(|click| {
                let kind = button_type(click.button)?;
                let phase = if click.state == ButtonState::Pressed { InputPhase::Began } else { InputPhase::Ended };
                Some(crate::input::input_message(kind, KeyCode::Unknown, phase, position, Vector3::ZERO))
            })
            .collect();
        let (events, _) = crate::gui::input::process_widget_input(&popup.gui, cursor, messages, String::new());
        for event in events {
            crate::scripting::input_api::fire_gui(event);
        }
    }
    HOVERED.store(hovered, Ordering::Release);
}

fn supported_alpha(wanted: bevy::window::CompositeAlphaMode, supported: &[wgpu::CompositeAlphaMode]) -> bevy::window::CompositeAlphaMode {
    use wgpu::CompositeAlphaMode as Gpu;
    use bevy::window::CompositeAlphaMode as Mode;
    let gpu = |mode: Mode| match mode {
        Mode::Auto => Gpu::Auto,
        Mode::Opaque => Gpu::Opaque,
        Mode::PreMultiplied => Gpu::PreMultiplied,
        Mode::PostMultiplied => Gpu::PostMultiplied,
        Mode::Inherit => Gpu::Inherit,
    };
    [wanted, Mode::PreMultiplied, Mode::PostMultiplied, Mode::Inherit]
        .into_iter()
        .find(|mode| supported.contains(&gpu(*mode)))
        .unwrap_or(Mode::Auto)
}

fn fit_alpha_modes(
    mut windows: Query<(&mut bevy::render::view::window::ExtractedWindow, &bevy::window::RawHandleWrapper), Without<bevy::render::view::window::SurfaceData>>,
    instance: Res<bevy::render::renderer::RenderInstance>,
    adapter: Res<bevy::render::renderer::RenderAdapter>,
) {
    use bevy::window::CompositeAlphaMode as Mode;
    for (mut window, handle) in &mut windows {
        if matches!(window.alpha_mode, Mode::Auto | Mode::Opaque) {
            continue;
        }
        let target = wgpu::SurfaceTargetUnsafe::RawHandle {
            raw_display_handle: Some(handle.get_display_handle()),
            raw_window_handle: handle.get_window_handle(),
        };
        let Ok(surface) = (unsafe { instance.create_surface_unsafe(target) }) else {
            window.alpha_mode = Mode::Auto;
            continue;
        };
        let modes = surface.get_capabilities(&adapter).alpha_modes;
        window.alpha_mode = supported_alpha(window.alpha_mode, &modes);
    }
}

pub struct PopupPlugin;

impl Plugin for PopupPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<PopupWindows>();
    }

    fn finish(&self, app: &mut App) {
        if let Some(render) = app.get_sub_app_mut(bevy::render::RenderApp) {
            render.add_systems(bevy::render::Render, fit_alpha_modes.after(bevy::render::RenderSystems::ExtractCommands).before(bevy::render::view::window::create_surfaces));
        }
    }
}
