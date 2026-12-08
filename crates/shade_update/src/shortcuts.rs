use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::layout::InstallDir;
use crate::user_path::UserPath;

pub const APP_ID: &str = "shade-studio";
pub const DESKTOP_ENTRY: &str = "shade-studio.desktop";
pub const ICON_PNG_NAME: &str = "shade-studio.png";
pub const COMMAND: &str = "shade-studio";
pub const WINDOWS_LINK: &str = "Shade Studio.lnk";
const DESCRIPTION: &str = "Shade game engine editor";
pub const ICON_PNG: &[u8] = include_bytes!("../../shade_studio/assets/icon.png");
pub const ICON_ICO: &[u8] = include_bytes!("../../../install/shade-studio.ico");

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShortcutChoice {
    pub desktop: bool,
    pub menu: bool,
    pub command: bool,
}

impl Default for ShortcutChoice {
    fn default() -> Self {
        Self { desktop: true, menu: true, command: supports_command() }
    }
}

impl ShortcutChoice {
    pub const NONE: Self = Self { desktop: false, menu: false, command: false };
}

pub fn supports_command() -> bool {
    !cfg!(windows)
}

pub fn menu_label() -> &'static str {
    if cfg!(windows) { "Start menu" } else { "App menu" }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ShortcutDirs {
    pub desktop: Option<PathBuf>,
    pub menu: Option<PathBuf>,
    pub icons: Option<PathBuf>,
    pub command: Option<PathBuf>,
    pub create_desktop: bool,
    pub user_path: UserPath,
}

fn env_path(name: &str) -> Option<PathBuf> {
    std::env::var_os(name).filter(|value| !value.is_empty()).map(PathBuf::from)
}

pub fn command_dir() -> Option<PathBuf> {
    if cfg!(windows) {
        return None;
    }
    env_path("SHADE_COMMAND_DIR").or_else(|| crate::layout::home().map(|home| home.join(".local").join("bin")))
}

#[cfg(not(windows))]
fn xdg_desktop() -> Option<PathBuf> {
    let home = crate::layout::home()?;
    let reported = std::process::Command::new("xdg-user-dir")
        .arg("DESKTOP")
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()
        .filter(|output| output.status.success())
        .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_string())
        .filter(|path| !path.is_empty())
        .map(PathBuf::from);
    match reported {
        Some(path) if path != home => Some(path),
        _ => Some(home.join("Desktop")),
    }
}

#[cfg(windows)]
mod known_folders {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStringExt;
    use std::path::PathBuf;

    #[repr(C)]
    pub struct Guid {
        data1: u32,
        data2: u16,
        data3: u16,
        data4: [u8; 8],
    }

    pub const DESKTOP: Guid = Guid { data1: 0xB4BF_CC3A, data2: 0xDB2C, data3: 0x424C, data4: [0xB0, 0x29, 0x7F, 0xE9, 0x9A, 0x87, 0xC6, 0x41] };
    pub const PROGRAMS: Guid = Guid { data1: 0xA77F_5D77, data2: 0x2E2B, data3: 0x44C3, data4: [0xA6, 0xA2, 0xAB, 0xA6, 0x01, 0x05, 0x4A, 0x51] };

    #[link(name = "shell32")]
    unsafe extern "system" {
        fn SHGetKnownFolderPath(id: *const Guid, flags: u32, token: *mut c_void, path: *mut *mut u16) -> i32;
    }

    #[link(name = "ole32")]
    unsafe extern "system" {
        fn CoTaskMemFree(memory: *mut c_void);
    }

    pub fn path(id: &Guid) -> Option<PathBuf> {
        let mut path: *mut u16 = std::ptr::null_mut();
        let result = unsafe { SHGetKnownFolderPath(id, 0, std::ptr::null_mut(), &mut path) };
        if path.is_null() {
            return None;
        }
        let text = (result == 0).then(|| {
            let length = (0..).take_while(|&index| unsafe { *path.add(index) } != 0).count();
            std::ffi::OsString::from_wide(unsafe { std::slice::from_raw_parts(path, length) })
        });
        unsafe { CoTaskMemFree(path.cast()) };
        text.map(PathBuf::from)
    }
}

impl ShortcutDirs {
    pub fn detect() -> Self {
        let desktop_override = env_path("SHADE_DESKTOP_DIR");
        let create_desktop = desktop_override.is_some();
        #[cfg(windows)]
        {
            Self {
                desktop: desktop_override.or_else(|| known_folders::path(&known_folders::DESKTOP)),
                menu: env_path("SHADE_MENU_DIR").or_else(|| known_folders::path(&known_folders::PROGRAMS)),
                icons: None,
                command: None,
                create_desktop,
                user_path: UserPath::detect(),
            }
        }
        #[cfg(not(windows))]
        {
            let data = crate::layout::data_home();
            Self {
                desktop: desktop_override.or_else(xdg_desktop),
                menu: env_path("SHADE_MENU_DIR").or_else(|| data.as_ref().map(|data| data.join("applications"))),
                icons: env_path("SHADE_ICONS_DIR").or_else(|| data.as_ref().map(|data| data.join("icons").join("hicolor").join("256x256").join("apps"))),
                command: command_dir(),
                create_desktop,
                user_path: UserPath::detect(),
            }
        }
    }

    pub fn commands() -> Self {
        Self { command: command_dir(), user_path: UserPath::detect(), ..Default::default() }
    }

    pub fn sar_link(&self) -> Option<PathBuf> {
        self.command.as_ref().map(|folder| folder.join(crate::layout::SAR))
    }

    fn link_name() -> &'static str {
        if cfg!(windows) { WINDOWS_LINK } else { DESKTOP_ENTRY }
    }

    pub fn desktop_file(&self) -> Option<PathBuf> {
        self.desktop.as_ref().map(|folder| folder.join(Self::link_name()))
    }

    pub fn menu_file(&self) -> Option<PathBuf> {
        self.menu.as_ref().map(|folder| folder.join(Self::link_name()))
    }

    pub fn command_file(&self) -> Option<PathBuf> {
        self.command.as_ref().map(|folder| folder.join(COMMAND))
    }

    pub fn icon_file(&self) -> Option<PathBuf> {
        self.icons.as_ref().map(|folder| folder.join(ICON_PNG_NAME))
    }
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

pub fn desktop_entry(executable: &Path) -> String {
    format!(
        "[Desktop Entry]\nType=Application\nName=Shade Studio\nComment={DESCRIPTION}\nExec={}\nIcon={APP_ID}\nTerminal=false\nCategories=Development;IDE;\nStartupWMClass={APP_ID}\n",
        quote_exec(executable)
    )
}

pub fn windows_link(install: &InstallDir) -> Vec<u8> {
    crate::lnk::build(&crate::lnk::ShellLink {
        target: &install.studio(),
        working_dir: Some(&install.bin()),
        description: DESCRIPTION,
        icon: Some(&install.icon()),
    })
}

pub fn points_here(path: &Path, install: &InstallDir) -> bool {
    let studio = install.studio();
    if let Ok(target) = fs::read_link(path) {
        return target == studio || target.canonicalize().ok() == studio.canonicalize().ok() && target.exists();
    }
    let Ok(bytes) = fs::read(path) else {
        return false;
    };
    if path.extension().and_then(|extension| extension.to_str()).is_some_and(|extension| extension.eq_ignore_ascii_case("lnk")) {
        crate::lnk::mentions(&bytes, &studio)
    } else {
        String::from_utf8_lossy(&bytes).contains(&format!("Exec={}", quote_exec(&studio)))
    }
}

fn exists(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok()
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ShortcutReport {
    pub created: Vec<PathBuf>,
    pub removed: Vec<PathBuf>,
    pub notes: Vec<String>,
}

fn write_file(path: &Path, contents: &[u8], report: &mut ShortcutReport) -> bool {
    let result = path.parent().map_or(Ok(()), fs::create_dir_all).and_then(|()| crate::layout::write_atomic(path, contents));
    match result {
        Ok(()) => {
            report.created.push(path.to_path_buf());
            true
        }
        Err(error) => {
            report.notes.push(format!("Could not write {}: {error}", path.display()));
            false
        }
    }
}

fn remove_if_ours(path: Option<PathBuf>, install: &InstallDir, report: &mut ShortcutReport) {
    if let Some(path) = path
        && exists(&path)
        && points_here(&path, install)
    {
        match fs::remove_file(&path) {
            Ok(()) => report.removed.push(path),
            Err(error) => report.notes.push(format!("Could not remove {}: {error}", path.display())),
        }
    }
}

#[cfg(not(windows))]
fn mark_executable(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o755));
}

#[cfg(not(windows))]
fn quiet(program: &str, args: &[&std::ffi::OsStr]) {
    let _ = std::process::Command::new(program)
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
}

fn desktop_target(dirs: &ShortcutDirs, report: &mut ShortcutReport) -> Option<PathBuf> {
    let folder = dirs.desktop.as_ref()?;
    if !folder.is_dir() {
        if dirs.create_desktop {
            let _ = fs::create_dir_all(folder);
        } else {
            report.notes.push(format!("There is no desktop folder at {}, so no desktop shortcut was added.", folder.display()));
            return None;
        }
    }
    dirs.desktop_file()
}

#[cfg(windows)]
pub fn create(install: &InstallDir, choice: ShortcutChoice, dirs: &ShortcutDirs) -> ShortcutReport {
    let mut report = ShortcutReport::default();
    if (choice.desktop || choice.menu)
        && let Err(error) = crate::layout::write_atomic(&install.icon(), ICON_ICO)
    {
        report.notes.push(format!("Could not write the icon {}: {error}", install.icon().display()));
    }
    let link = windows_link(install);
    if choice.desktop {
        if let Some(path) = desktop_target(dirs, &mut report) {
            write_file(&path, &link, &mut report);
        }
    } else {
        remove_if_ours(dirs.desktop_file(), install, &mut report);
    }
    if choice.menu {
        if let Some(path) = dirs.menu_file() {
            write_file(&path, &link, &mut report);
        }
    } else {
        remove_if_ours(dirs.menu_file(), install, &mut report);
    }
    report
}

#[cfg(not(windows))]
pub fn create(install: &InstallDir, choice: ShortcutChoice, dirs: &ShortcutDirs) -> ShortcutReport {
    let mut report = ShortcutReport::default();
    let entry = desktop_entry(&install.studio());
    if (choice.desktop || choice.menu)
        && let Some(icon) = dirs.icon_file()
    {
        write_file(&icon, ICON_PNG, &mut report);
    }
    if choice.menu {
        if let Some(path) = dirs.menu_file()
            && write_file(&path, entry.as_bytes(), &mut report)
            && let Some(folder) = &dirs.menu
        {
            quiet("update-desktop-database", &[folder.as_os_str()]);
        }
    } else {
        remove_if_ours(dirs.menu_file(), install, &mut report);
    }
    if choice.desktop {
        if let Some(path) = desktop_target(dirs, &mut report)
            && write_file(&path, entry.as_bytes(), &mut report)
        {
            mark_executable(&path);
            quiet("gio", &["set".as_ref(), path.as_os_str(), "metadata::trusted".as_ref(), "true".as_ref()]);
        }
    } else {
        remove_if_ours(dirs.desktop_file(), install, &mut report);
    }
    if choice.command {
        if let Some(path) = dirs.command_file() {
            if exists(&path) && fs::read_link(&path).is_err() {
                report.notes.push(format!("{} already exists and isn't a link, so the shade-studio command was not added.", path.display()));
            } else {
                let _ = fs::remove_file(&path);
                let linked = path.parent().map_or(Ok(()), fs::create_dir_all).and_then(|()| std::os::unix::fs::symlink(install.studio(), &path));
                match linked {
                    Ok(()) => report.created.push(path),
                    Err(error) => report.notes.push(format!("Could not add {}: {error}", path.display())),
                }
            }
        }
    } else {
        remove_if_ours(dirs.command_file(), install, &mut report);
    }
    report
}

pub fn remove(install: &InstallDir, dirs: &ShortcutDirs, recorded: &[PathBuf]) -> ShortcutReport {
    let mut report = ShortcutReport::default();
    let mut candidates: Vec<PathBuf> = recorded.to_vec();
    candidates.extend([dirs.desktop_file(), dirs.menu_file(), dirs.command_file()].into_iter().flatten());
    candidates.sort();
    candidates.dedup();
    for path in candidates {
        remove_if_ours(Some(path), install, &mut report);
    }
    if let Some(menu) = dirs.menu_file()
        && report.removed.contains(&menu)
        && let Some(icon) = dirs.icon_file()
        && fs::remove_file(&icon).is_ok()
    {
        report.removed.push(icon);
    }
    report
}

pub fn present(install: &InstallDir, dirs: &ShortcutDirs) -> ShortcutChoice {
    let here = |path: Option<PathBuf>| path.is_some_and(|path| exists(&path) && points_here(&path, install));
    ShortcutChoice { desktop: here(dirs.desktop_file()), menu: here(dirs.menu_file()), command: here(dirs.command_file()) }
}
