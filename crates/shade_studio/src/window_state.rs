use std::path::{Path, PathBuf};

use bevy::ecs::system::NonSendMarker;
use bevy::prelude::*;
use bevy::window::{Monitor, MonitorSelection, PrimaryWindow, WindowMode, WindowPosition, WindowResolution};
use bevy::winit::WINIT_WINDOWS;

use crate::settings::{StudioSettings, WindowState};

pub const APP_ID: &str = "shade-studio";
const APP_TITLE: &str = "Shade Studio";
const ICON_PNG: &[u8] = include_bytes!("../assets/icon.png");
const MIN_SIZE: f32 = 320.0;
const WARMUP_SECONDS: f32 = 1.0;

pub fn primary_window(state: &WindowState) -> Window {
    let width = state.width.max(MIN_SIZE).round() as u32;
    let height = state.height.max(MIN_SIZE).round() as u32;
    let mut window = Window { title: APP_TITLE.into(), name: Some(APP_ID.into()), resolution: WindowResolution::new(width, height), ..default() };
    if state.fullscreen {
        window.mode = WindowMode::BorderlessFullscreen(MonitorSelection::Current);
    } else if state.maximized {
        window.set_maximized(true);
    }
    window
}

pub struct WindowStatePlugin {
    pub remember: bool,
    pub initial: WindowState,
}

#[derive(Resource)]
struct InitialWindow {
    state: WindowState,
    restored: bool,
}

impl Plugin for WindowStatePlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(InitialWindow { state: self.initial.clone(), restored: !self.remember })
            .add_systems(Startup, install_desktop_entry)
            .add_systems(Update, (apply_icon, toggle_fullscreen));
        if self.remember {
            app.add_systems(Update, (restore_position, track_window_state).chain());
        }
    }
}

struct NativeState {
    maximized: bool,
    fullscreen: bool,
    minimized: bool,
    position: Option<(i32, i32)>,
}

fn native_state(entity: Entity) -> Option<NativeState> {
    WINIT_WINDOWS.with_borrow(|windows| {
        windows.get_window(entity).map(|window| NativeState {
            maximized: window.is_maximized(),
            fullscreen: window.fullscreen().is_some(),
            minimized: window.is_minimized().unwrap_or(false),
            position: window.outer_position().ok().map(|position| (position.x, position.y)),
        })
    })
}

fn decode_icon() -> Option<winit::window::Icon> {
    let image = image::load_from_memory(ICON_PNG).ok()?.into_rgba8();
    let (width, height) = image.dimensions();
    winit::window::Icon::from_rgba(image.into_raw(), width, height).ok()
}

fn apply_icon(_main_thread: NonSendMarker, mut done: Local<bool>, windows: Query<Entity, With<PrimaryWindow>>) {
    if *done {
        return;
    }
    let Ok(entity) = windows.single() else {
        return;
    };
    let applied = WINIT_WINDOWS.with_borrow(|windows| match windows.get_window(entity) {
        Some(window) => {
            window.set_window_icon(decode_icon());
            true
        }
        None => false,
    });
    *done = applied;
}

fn restore_position(mut initial: ResMut<InitialWindow>, monitors: Query<&Monitor>, mut windows: Query<&mut Window, With<PrimaryWindow>>) {
    if initial.restored {
        return;
    }
    let Ok(mut window) = windows.single_mut() else {
        return;
    };
    if monitors.is_empty() {
        return;
    }
    initial.restored = true;
    let state = &initial.state;
    let Some((x, y)) = state.position.filter(|_| !state.maximized && !state.fullscreen) else {
        return;
    };
    let corner = IVec2::new(x, y);
    let visible = monitors.iter().any(|monitor| {
        let min = monitor.physical_position;
        let max = min + IVec2::new(monitor.physical_width as i32, monitor.physical_height as i32);
        corner.x >= min.x - 64 && corner.y >= min.y - 16 && corner.x < max.x - 64 && corner.y < max.y - 64
    });
    if visible {
        window.position = WindowPosition::At(corner);
    }
}

fn track_window_state(
    _main_thread: NonSendMarker,
    time: Res<Time>,
    mut warmup: Local<f32>,
    windows: Query<(Entity, &Window), With<PrimaryWindow>>,
    mut settings: ResMut<StudioSettings>,
) {
    if *warmup < WARMUP_SECONDS {
        *warmup += time.delta_secs();
        return;
    }
    let Ok((entity, window)) = windows.single() else {
        return;
    };
    let Some(native) = native_state(entity) else {
        return;
    };
    if native.minimized {
        return;
    }
    let mut next = settings.window.clone();
    next.maximized = native.maximized;
    next.fullscreen = native.fullscreen;
    if !native.maximized && !native.fullscreen && window.width() >= MIN_SIZE && window.height() >= MIN_SIZE {
        next.width = window.width().round();
        next.height = window.height().round();
        next.position = native.position.or(next.position);
    }
    if next != settings.window {
        settings.window = next;
    }
}

fn toggle_fullscreen(_main_thread: NonSendMarker, keys: Res<ButtonInput<KeyCode>>, mut windows: Query<(Entity, &mut Window), With<PrimaryWindow>>) {
    if !keys.just_pressed(KeyCode::F11) {
        return;
    }
    let Ok((entity, mut window)) = windows.single_mut() else {
        return;
    };
    let fullscreen = native_state(entity).map_or(!matches!(window.mode, WindowMode::Windowed), |native| native.fullscreen);
    window.mode = if fullscreen { WindowMode::Windowed } else { WindowMode::BorderlessFullscreen(MonitorSelection::Current) };
}

fn data_home() -> Option<PathBuf> {
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share")))
}

fn quote_exec(path: &Path) -> String {
    let mut quoted = String::from("\"");
    for character in path.to_string_lossy().chars() {
        if matches!(character, '"' | '`' | '$' | '\\') {
            quoted.push('\\');
        }
        quoted.push(character);
    }
    quoted.push('"');
    quoted.replace('%', "%%")
}

fn desktop_entry(executable: &Path) -> String {
    format!(
        "[Desktop Entry]\nType=Application\nName={APP_TITLE}\nComment=Shade game engine editor\nExec={}\nIcon={APP_ID}\nTerminal=false\nCategories=Development;IDE;\nStartupWMClass={APP_ID}\n",
        quote_exec(executable)
    )
}

fn write_if_changed(path: &Path, contents: &[u8]) {
    if std::fs::read(path).is_ok_and(|existing| existing == contents) {
        return;
    }
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Err(error) = shade_core::project::write_atomic(path, contents) {
        warn!("could not write {}: {error}", path.display());
    }
}

fn install_desktop_entry() {
    if !cfg!(target_os = "linux") || crate::PROJECT_BUILD.get().is_some() {
        return;
    }
    shade_core::tasks::spawn_blocking(|| {
        let (Some(data), Ok(executable)) = (data_home(), std::env::current_exe()) else {
            return;
        };
        write_if_changed(&data.join("icons/hicolor/256x256/apps").join(format!("{APP_ID}.png")), ICON_PNG);
        write_if_changed(&data.join("applications").join(format!("{APP_ID}.desktop")), desktop_entry(&executable).as_bytes());
    });
}
