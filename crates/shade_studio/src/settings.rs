use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use bevy::prelude::{Local, Res, Resource, Time};
use serde::{Deserialize, Serialize};
use shade_core::project::Project;
use shade_core::tasks::spawn_blocking;

use crate::appearance::{AppearanceSettings, ThemePreset};

const MAX_RECENT: usize = 20;
const SAVE_DELAY: f32 = 1.0;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RecentProject {
    pub path: PathBuf,
    pub name: String,
    pub opened: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PanelLayout {
    pub assets_width: f32,
    pub inspector_width: f32,
    pub properties_height: f32,
    pub output_height: f32,
    pub show_assets: bool,
    pub show_explorer: bool,
    pub show_properties: bool,
    pub show_output: bool,
}

impl Default for PanelLayout {
    fn default() -> Self {
        Self {
            assets_width: 230.0,
            inspector_width: 340.0,
            properties_height: 360.0,
            output_height: 170.0,
            show_assets: true,
            show_explorer: true,
            show_properties: true,
            show_output: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WindowState {
    pub width: f32,
    pub height: f32,
    pub position: Option<(i32, i32)>,
    pub maximized: bool,
    pub fullscreen: bool,
}

impl Default for WindowState {
    fn default() -> Self {
        Self { width: 1600.0, height: 900.0, position: None, maximized: false, fullscreen: false }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Resource)]
#[serde(default)]
pub struct StudioSettings {
    pub recent: Vec<RecentProject>,
    pub layout: PanelLayout,
    pub ui_scale: f32,
    pub appearance: AppearanceSettings,
    pub engine_path: String,
    pub window: WindowState,
    pub output: OutputSettings,
    pub check_updates: bool,
    pub skipped_version: String,
    pub reload_extensions_on_change: bool,
    pub packages_index: String,
    pub trusted_packages: Vec<String>,
}

impl Default for StudioSettings {
    fn default() -> Self {
        Self {
            recent: Vec::new(),
            layout: PanelLayout::default(),
            ui_scale: 1.0,
            appearance: AppearanceSettings::default(),
            engine_path: String::new(),
            window: WindowState::default(),
            output: OutputSettings::default(),
            check_updates: true,
            skipped_version: String::new(),
            reload_extensions_on_change: false,
            packages_index: String::new(),
            trusted_packages: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct OutputSettings {
    pub clear_on_play: bool,
    pub log_saves: bool,
    pub timestamps: bool,
    pub sources: bool,
    pub locations: bool,
    pub collapse: bool,
    pub editor_command: String,
}

impl Default for OutputSettings {
    fn default() -> Self {
        Self { clear_on_play: true, log_saves: true, timestamps: true, sources: true, locations: true, collapse: true, editor_command: String::new() }
    }
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|duration| duration.as_secs()).unwrap_or_default()
}

pub fn config_directory() -> Option<PathBuf> {
    if cfg!(windows) {
        std::env::var_os("APPDATA").map(|path| PathBuf::from(path).join("ShadeStudio"))
    } else {
        std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
            .map(|path| path.join("shade-studio"))
    }
}

impl StudioSettings {
    pub fn path() -> Option<PathBuf> {
        config_directory().map(|directory| directory.join("settings.json"))
    }

    pub fn load() -> Self {
        Self::path().and_then(|path| std::fs::read(path).ok()).and_then(|bytes| Self::from_json(&bytes)).unwrap_or_default()
    }

    pub fn from_json(bytes: &[u8]) -> Option<Self> {
        let mut value: serde_json::Value = serde_json::from_slice(bytes).ok()?;
        let object = value.as_object_mut()?;
        let legacy_light = !object.contains_key("appearance") && object.get("dark_mode").and_then(serde_json::Value::as_bool) == Some(false);
        let mut settings = match serde_json::from_value::<Self>(value.clone()) {
            Ok(settings) => settings,
            Err(_) => {
                value.as_object_mut()?.remove("appearance");
                serde_json::from_value(value).ok()?
            }
        };
        if legacy_light {
            settings.appearance.theme = ThemePreset::Light;
        }
        Some(settings)
    }

    pub fn save_now(&self) -> std::io::Result<()> {
        let Some(path) = Self::path() else {
            return Ok(());
        };
        let bytes = serde_json::to_vec_pretty(self).map_err(std::io::Error::other)?;
        if let Some(directory) = path.parent() {
            std::fs::create_dir_all(directory)?;
        }
        shade_core::project::write_atomic(&path, &bytes)
    }

    pub fn save_in_background(&self) {
        let Some(path) = Self::path() else {
            return;
        };
        let Ok(bytes) = serde_json::to_vec_pretty(self) else {
            return;
        };
        spawn_blocking(move || {
            if let Some(directory) = path.parent() {
                let _ = std::fs::create_dir_all(directory);
            }
            if let Err(error) = shade_core::project::write_atomic(&path, &bytes) {
                bevy::log::warn!("could not save studio settings: {error}");
            }
        });
    }

    pub fn remember(&mut self, project: &Project) {
        let path = project.root().canonicalize().unwrap_or_else(|_| project.root().to_path_buf());
        self.recent.retain(|recent| recent.path != path);
        self.recent.insert(0, RecentProject { path, name: project.name().to_string(), opened: now() });
        self.recent.truncate(MAX_RECENT);
    }

    pub fn forget(&mut self, path: &Path) {
        self.recent.retain(|recent| recent.path != path);
    }

    pub fn engine_root(&self) -> PathBuf {
        if !self.engine_path.trim().is_empty() {
            return PathBuf::from(self.engine_path.trim());
        }
        static BUILT_IN: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
        BUILT_IN
            .get_or_init(|| {
                if let Some(installed) = installed_source() {
                    return installed;
                }
                let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
                let root = manifest.parent().and_then(Path::parent).map(Path::to_path_buf).unwrap_or(manifest);
                root.canonicalize().unwrap_or(root)
            })
            .clone()
    }
}

fn installed_source() -> Option<PathBuf> {
    let executable = std::env::current_exe().ok()?.canonicalize().ok()?;
    let bin = executable.parent()?;
    [bin.join("source"), bin.parent()?.join("source")].into_iter().find(|candidate| candidate.join("crates").join("shade_core").join("Cargo.toml").is_file())
}

pub fn describe_age(opened: u64) -> String {
    let seconds = now().saturating_sub(opened);
    match seconds {
        0..=59 => String::from("just now"),
        60..=3599 => format!("{} min ago", seconds / 60),
        3600..=86_399 => format!("{} h ago", seconds / 3600),
        _ => format!("{} days ago", seconds / 86_400),
    }
}

pub fn persist_settings(settings: Res<StudioSettings>, time: Res<Time>, mut saved: Local<Option<StudioSettings>>, mut pending: Local<f32>) {
    let Some(previous) = saved.as_ref() else {
        *saved = Some(settings.clone());
        return;
    };
    if previous == &*settings {
        *pending = 0.0;
        return;
    }
    *pending += time.delta_secs();
    if *pending >= SAVE_DELAY {
        settings.save_in_background();
        *saved = Some(settings.clone());
        *pending = 0.0;
    }
}
