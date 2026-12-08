use std::ffi::OsString;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::platform::Platform;

pub const LINUX_TARGET: &str = "x86_64-unknown-linux-gnu";
pub const WINDOWS_TARGET: &str = "x86_64-pc-windows-gnu";
pub const RUSTUP_SITE: &str = "https://rustup.rs";
pub const MSYS2_SITE: &str = "https://www.msys2.org";
pub const MSYS2_GCC: &str = "pacman -S --needed mingw-w64-x86_64-gcc";
pub const MSYS2_BIN: &str = "C:\\msys64\\mingw64\\bin";
const PROBE_TIMEOUT: Duration = Duration::from_secs(20);
const MINGW_DIRS: [&str; 2] = [MSYS2_BIN, "C:\\mingw64\\bin"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tool {
    pub path: PathBuf,
    pub version: String,
    pub on_path: bool,
}

impl Tool {
    pub fn folder(&self) -> String {
        self.path.parent().map(|folder| folder.display().to_string()).unwrap_or_default()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rust {
    pub cargo: Tool,
    pub rustc: Tool,
    pub sysroot: Option<PathBuf>,
    pub targets: Vec<String>,
}

impl Rust {
    pub fn has_target(&self, target: &str) -> bool {
        self.sysroot.is_none() || self.targets.iter().any(|installed| installed == target)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PackageManager {
    Apt,
    Pacman,
    Dnf,
    Zypper,
}

impl PackageManager {
    pub const ALL: [Self; 4] = [Self::Apt, Self::Pacman, Self::Dnf, Self::Zypper];

    pub fn label(self) -> &'static str {
        match self {
            Self::Apt => "Debian, Ubuntu, Mint (apt)",
            Self::Pacman => "Arch, Manjaro, CachyOS (pacman)",
            Self::Dnf => "Fedora (dnf)",
            Self::Zypper => "openSUSE (zypper)",
        }
    }

    pub fn build_tools(self) -> &'static str {
        match self {
            Self::Apt => "sudo apt install build-essential pkg-config libx11-dev libasound2-dev libudev-dev libxkbcommon-x11-0 libwayland-dev libxkbcommon-dev",
            Self::Pacman => "sudo pacman -S --needed base-devel pkgconf libx11 alsa-lib systemd-libs libxcursor libxrandr libxi wayland libxkbcommon",
            Self::Dnf => "sudo dnf install gcc gcc-c++ pkgconf-pkg-config libX11-devel alsa-lib-devel systemd-devel wayland-devel libxkbcommon-devel",
            Self::Zypper => "sudo zypper install gcc gcc-c++ pkg-config libX11-devel alsa-lib-devel libudev-devel wayland-devel libxkbcommon-devel",
        }
    }

    pub fn mingw(self) -> &'static str {
        match self {
            Self::Apt => "sudo apt install mingw-w64",
            Self::Pacman => "sudo pacman -S --needed mingw-w64-gcc",
            Self::Dnf => "sudo dnf install mingw64-gcc mingw64-gcc-c++ mingw64-winpthreads-static",
            Self::Zypper => "sudo zypper install mingw64-cross-gcc mingw64-cross-gcc-c++",
        }
    }

    fn from_id(id: &str) -> Option<Self> {
        match id {
            "debian" | "ubuntu" | "linuxmint" | "pop" | "elementary" | "zorin" | "kali" | "raspbian" | "neon" => Some(Self::Apt),
            "arch" | "archlinux" | "manjaro" | "endeavouros" | "cachyos" | "garuda" | "artix" => Some(Self::Pacman),
            "fedora" | "rhel" | "centos" | "rocky" | "almalinux" | "nobara" => Some(Self::Dnf),
            "opensuse" | "suse" | "sles" | "opensuse-tumbleweed" | "opensuse-leap" => Some(Self::Zypper),
            _ => None,
        }
    }
}

pub fn parse_os_release(text: &str) -> Option<PackageManager> {
    let value = |key: &str| {
        text.lines().find_map(|line| line.trim().strip_prefix(key)?.strip_prefix('=').map(|value| value.trim().trim_matches(['"', '\'']).to_ascii_lowercase()))
    };
    let id = value("ID").unwrap_or_default();
    let like = value("ID_LIKE").unwrap_or_default();
    std::iter::once(id.as_str()).chain(like.split_whitespace()).find_map(PackageManager::from_id)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hint {
    pub label: String,
    pub command: String,
}

impl Hint {
    fn new(label: impl Into<String>, command: impl Into<String>) -> Self {
        Self { label: label.into(), command: command.into() }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Requirement {
    pub name: String,
    pub found: Option<String>,
    pub required: bool,
    pub missing: String,
    pub hints: Vec<Hint>,
    pub link: Option<(&'static str, &'static str)>,
}

impl Requirement {
    pub fn ok(&self) -> bool {
        self.found.is_some()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RustPlan {
    Ready,
    Install,
    Toolchain { rustup: PathBuf },
    Targets { rustup: PathBuf, targets: Vec<String> },
    Manual(String),
}

impl RustPlan {
    pub fn needs_action(&self) -> bool {
        matches!(self, Self::Install | Self::Toolchain { .. } | Self::Targets { .. })
    }

    pub fn describe(&self, platform: Platform) -> String {
        match self {
            Self::Ready => String::from("Rust is installed."),
            Self::Install => format!(
                "rustup-init comes from static.rust-lang.org and runs only if it matches its published SHA-256. It installs the stable toolchain{} (minimal profile, a few hundred MB) into {}.",
                if platform == Platform::Windows { " for x86_64-pc-windows-gnu" } else { "" },
                home_label(platform)
            ),
            Self::Toolchain { .. } => format!("rustup is installed but has no working toolchain, so rustup installs {}.", stable_toolchain(platform)),
            Self::Targets { targets, .. } => format!("rustup adds the {} target.", targets.join(", ")),
            Self::Manual(message) => message.clone(),
        }
    }
}

pub fn stable_toolchain(platform: Platform) -> &'static str {
    match platform {
        Platform::Linux => "stable",
        Platform::Windows => "stable-x86_64-pc-windows-gnu",
    }
}

pub fn host_target(platform: Platform) -> &'static str {
    match platform {
        Platform::Linux => LINUX_TARGET,
        Platform::Windows => WINDOWS_TARGET,
    }
}

fn home_label(platform: Platform) -> String {
    if env_path("CARGO_HOME").is_some() || env_path("RUSTUP_HOME").is_some() {
        let shown = |path: Option<PathBuf>| path.map(|path| path.display().to_string()).unwrap_or_default();
        return format!("{} and {}", shown(cargo_home()), shown(rustup_home()));
    }
    match platform {
        Platform::Linux => String::from("~/.cargo and ~/.rustup"),
        Platform::Windows => String::from("%USERPROFILE%\\.cargo and %USERPROFILE%\\.rustup"),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Toolchain {
    pub platform: Platform,
    pub rust: Option<Rust>,
    pub rustup: Option<Tool>,
    pub c_compiler: Option<Tool>,
    pub cxx_compiler: Option<Tool>,
    pub cross_compiler: Option<Tool>,
    pub missing_libraries: Vec<String>,
    pub package_manager: Option<PackageManager>,
}

fn env_path(name: &str) -> Option<PathBuf> {
    std::env::var_os(name).filter(|value| !value.is_empty()).map(PathBuf::from)
}

pub fn user_home() -> Option<PathBuf> {
    if cfg!(windows) { env_path("USERPROFILE").or_else(|| env_path("HOME")) } else { env_path("HOME").or_else(|| env_path("USERPROFILE")) }
}

pub fn cargo_home() -> Option<PathBuf> {
    env_path("CARGO_HOME").or_else(|| user_home().map(|home| home.join(".cargo")))
}

pub fn rustup_home() -> Option<PathBuf> {
    env_path("RUSTUP_HOME").or_else(|| user_home().map(|home| home.join(".rustup")))
}

pub fn cargo_dirs() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = cargo_home().into_iter().map(|home| home.join("bin")).collect();
    if let Some(home) = user_home().map(|home| home.join(".cargo").join("bin"))
        && !dirs.contains(&home)
    {
        dirs.push(home);
    }
    dirs
}

pub fn mingw_dirs() -> Vec<PathBuf> {
    if cfg!(windows) { MINGW_DIRS.iter().map(PathBuf::from).collect() } else { Vec::new() }
}

pub fn path_dirs() -> Vec<PathBuf> {
    std::env::var_os("PATH").map(|path| std::env::split_paths(&path).filter(|dir| !dir.as_os_str().is_empty()).collect()).unwrap_or_default()
}

#[cfg(unix)]
fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path).is_ok_and(|metadata| metadata.is_file() && metadata.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn is_executable(path: &Path) -> bool {
    path.is_file()
}

pub fn locate_in(file: &str, path: &[PathBuf], extra: &[PathBuf]) -> Option<(PathBuf, bool)> {
    let find = |dirs: &[PathBuf]| dirs.iter().map(|dir| dir.join(file)).find(|candidate| is_executable(candidate));
    find(path).map(|found| (found, true)).or_else(|| find(extra).map(|found| (found, false)))
}

pub fn locate(name: &str, extra: &[PathBuf]) -> Option<(PathBuf, bool)> {
    locate_in(&Platform::current().executable(name), &path_dirs(), extra)
}

pub fn find_cargo() -> Option<PathBuf> {
    if let Some(cargo) = env_path("CARGO").filter(|cargo| cargo.is_file()) {
        return Some(cargo);
    }
    locate("cargo", &cargo_dirs()).map(|(path, _)| path)
}

pub fn command_path(program: &Path) -> Option<OsString> {
    let mut extra = Vec::new();
    if let Some(folder) = program.parent().filter(|folder| !folder.as_os_str().is_empty()) {
        extra.push(folder.to_path_buf());
    }
    if cfg!(windows) && locate("gcc", &[]).is_none() {
        extra.extend(mingw_dirs().into_iter().filter(|dir| dir.join("gcc.exe").is_file()));
    }
    joined_path(&extra, &path_dirs())
}

pub fn joined_path(extra: &[PathBuf], path: &[PathBuf]) -> Option<OsString> {
    let missing: Vec<&PathBuf> = extra.iter().filter(|dir| !path.contains(dir)).collect();
    if missing.is_empty() {
        return None;
    }
    std::env::join_paths(missing.into_iter().chain(path.iter())).ok()
}

pub fn quiet_command(program: &Path) -> Command {
    let mut command = Command::new(program);
    command.stdin(Stdio::null()).env("RUSTUP_AUTO_INSTALL", "0");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    command
}

pub fn spawn(command: &mut Command) -> std::io::Result<std::process::Child> {
    const TEXT_FILE_BUSY: i32 = 26;
    let mut tries = 0;
    loop {
        match command.spawn() {
            Err(error) if cfg!(unix) && error.raw_os_error() == Some(TEXT_FILE_BUSY) && tries < 20 => {
                tries += 1;
                std::thread::sleep(Duration::from_millis(25));
            }
            result => return result,
        }
    }
}

pub fn probe(program: &Path, args: &[&str]) -> Option<String> {
    probe_output(program, args).filter(|(success, _)| *success).map(|(_, text)| text)
}

pub fn probe_output(program: &Path, args: &[&str]) -> Option<(bool, String)> {
    let mut command = quiet_command(program);
    command.args(args).stdout(Stdio::piped()).stderr(Stdio::null());
    if let Some(path) = command_path(program) {
        command.env("PATH", path);
    }
    let mut child = spawn(&mut command).ok()?;
    let mut stdout = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut text = String::new();
        let _ = stdout.read_to_string(&mut text);
        text
    });
    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if started.elapsed() < PROBE_TIMEOUT => std::thread::sleep(Duration::from_millis(15)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    };
    let text = reader.join().ok()?;
    Some((status.success(), text.trim().to_string()))
}

fn first_line(text: &str) -> String {
    text.lines().next().unwrap_or_default().trim().chars().take(80).collect()
}

fn tool(name: &str, extra: &[PathBuf], args: &[&str]) -> Option<Tool> {
    let (path, on_path) = locate(name, extra)?;
    let version = probe(&path, args)?;
    Some(Tool { path, version: first_line(&version), on_path })
}

fn tool_at(path: PathBuf, on_path: bool, args: &[&str]) -> Option<Tool> {
    let version = probe(&path, args)?;
    Some(Tool { path, version: first_line(&version), on_path })
}

pub fn installed_targets(sysroot: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(sysroot.join("lib").join("rustlib")) else {
        return Vec::new();
    };
    let mut targets: Vec<String> = entries
        .flatten()
        .filter(|entry| entry.path().join("lib").is_dir())
        .map(|entry| entry.file_name().to_string_lossy().to_string())
        .filter(|name| name.matches('-').count() >= 2)
        .collect();
    targets.sort();
    targets
}

fn detect_rust() -> Option<Rust> {
    let platform = Platform::current();
    let dirs = cargo_dirs();
    let cargo = tool("cargo", &dirs, &["--version"])?;
    let sibling = cargo.path.with_file_name(platform.executable("rustc"));
    let rustc = if is_executable(&sibling) { tool_at(sibling, cargo.on_path, &["--version"]) } else { tool("rustc", &dirs, &["--version"]) }?;
    let sysroot = probe(&rustc.path, &["--print", "sysroot"]).map(PathBuf::from).filter(|sysroot| sysroot.join("lib").join("rustlib").is_dir());
    let targets = sysroot.as_deref().map(installed_targets).unwrap_or_default();
    Some(Rust { cargo, rustc, sysroot, targets })
}

fn compiler(platform: Platform, names: &[&str], variable: &str) -> Option<Tool> {
    if platform == Platform::Linux
        && let Some(program) = env_path(variable).filter(|path| path.is_absolute())
    {
        return tool_at(program, true, &["--version"]);
    }
    let extra = mingw_dirs();
    names.iter().find_map(|name| {
        let found = tool(name, &extra, &["--version"])?;
        if platform == Platform::Windows && !probe(&found.path, &["-dumpmachine"]).is_some_and(|machine| machine.starts_with("x86_64") && machine.contains("mingw")) {
            return None;
        }
        Some(found)
    })
}

fn missing_libraries() -> Vec<String> {
    let Some((pkg_config, _)) = locate("pkg-config", &[]).or_else(|| locate("pkgconf", &[])) else {
        return vec![String::from("pkg-config")];
    };
    [("alsa", "ALSA (alsa)"), ("libudev", "udev (libudev)")]
        .into_iter()
        .filter(|(module, _)| probe(&pkg_config, &["--exists", module]).is_none())
        .map(|(_, label)| label.to_string())
        .collect()
}

impl Toolchain {
    pub fn detect() -> Self {
        let platform = Platform::current();
        let rust = detect_rust();
        let rustup = tool("rustup", &cargo_dirs(), &["--version"]);
        let (c_compiler, cxx_compiler) = match platform {
            Platform::Linux => (compiler(platform, &["cc", "gcc", "clang"], "CC"), compiler(platform, &["c++", "g++", "clang++"], "CXX")),
            Platform::Windows => (compiler(platform, &["x86_64-w64-mingw32-gcc", "gcc"], "CC"), compiler(platform, &["x86_64-w64-mingw32-g++", "g++"], "CXX")),
        };
        let cross_compiler = (platform == Platform::Linux).then(|| tool("x86_64-w64-mingw32-g++", &[], &["--version"])).flatten();
        let missing_libraries = if platform == Platform::Linux { missing_libraries() } else { Vec::new() };
        let package_manager = if platform == Platform::Linux {
            std::fs::read_to_string("/etc/os-release").ok().as_deref().and_then(parse_os_release)
        } else {
            None
        };
        Self { platform, rust, rustup, c_compiler, cxx_compiler, cross_compiler, missing_libraries, package_manager }
    }

    pub fn rust_plan(&self) -> RustPlan {
        let required = host_target(self.platform);
        match (&self.rust, &self.rustup) {
            (None, Some(rustup)) => RustPlan::Toolchain { rustup: rustup.path.clone() },
            (None, None) => RustPlan::Install,
            (Some(rust), _) if rust.has_target(required) => RustPlan::Ready,
            (Some(_), Some(rustup)) => RustPlan::Targets { rustup: rustup.path.clone(), targets: vec![required.to_string()] },
            (Some(rust), None) => RustPlan::Manual(format!(
                "The Rust in {} has no {required} target and isn't managed by rustup. Install Rust with rustup ({RUSTUP_SITE}) or add that target to it.",
                rust.cargo.folder()
            )),
        }
    }

    fn system_hints(&self, choose: fn(PackageManager) -> &'static str) -> Vec<Hint> {
        match self.package_manager {
            Some(manager) => vec![Hint::new(manager.label(), choose(manager))],
            None => PackageManager::ALL.into_iter().map(|manager| Hint::new(manager.label(), choose(manager))).collect(),
        }
    }

    pub fn requirements(&self) -> Vec<Requirement> {
        let mut list = Vec::new();
        let required = host_target(self.platform);
        list.push(Requirement {
            name: String::from("Rust (cargo, rustc)"),
            found: self.rust.as_ref().map(|rust| {
                let place = if rust.cargo.on_path { String::new() } else { format!(" in {} (not on PATH yet)", rust.cargo.folder()) };
                format!("{}{place}", rust.cargo.version)
            }),
            required: true,
            missing: match &self.rustup {
                Some(_) => String::from("rustup is installed but no toolchain works. Studio compiles games and extensions with cargo."),
                None => String::from("Studio compiles games and extensions with cargo."),
            },
            hints: match &self.rustup {
                Some(_) => vec![Hint::new("With rustup", format!("rustup default {}", stable_toolchain(self.platform)))],
                None => Vec::new(),
            },
            link: Some(("rustup.rs", RUSTUP_SITE)),
        });
        if let Some(rust) = &self.rust
            && !rust.has_target(required)
        {
            list.push(Requirement {
                name: format!("Rust target {required}"),
                found: None,
                required: true,
                missing: String::from("Studio builds games for this target."),
                hints: vec![Hint::new("With rustup", format!("rustup target add {required}"))],
                link: None,
            });
        }
        match self.platform {
            Platform::Linux => {
                let mut missing: Vec<String> = Vec::new();
                if self.c_compiler.is_none() {
                    missing.push(String::from("C compiler (cc)"));
                }
                if self.cxx_compiler.is_none() {
                    missing.push(String::from("C++ compiler (c++)"));
                }
                missing.extend(self.missing_libraries.iter().cloned());
                list.push(Requirement {
                    name: String::from("C compiler and system libraries"),
                    found: missing.is_empty().then(|| match &self.cxx_compiler {
                        Some(compiler) => format!("{}, pkg-config, ALSA, udev", compiler.version),
                        None => String::from("found"),
                    }),
                    required: true,
                    missing: format!("Missing: {}. Building the engine compiles C/C++ code and links ALSA and udev.", missing.join(", ")),
                    hints: self.system_hints(PackageManager::build_tools),
                    link: None,
                });
                let target = self.rust.as_ref().is_some_and(|rust| rust.has_target(WINDOWS_TARGET) && rust.sysroot.is_some());
                let mut hints = Vec::new();
                if !target {
                    hints.push(Hint::new("Rust target", format!("rustup target add {WINDOWS_TARGET}")));
                }
                if self.cross_compiler.is_none() {
                    hints.extend(self.system_hints(PackageManager::mingw));
                }
                list.push(Requirement {
                    name: String::from("Windows builds (optional)"),
                    found: (target && self.cross_compiler.is_some()).then(|| format!("{WINDOWS_TARGET} target and MinGW-w64")),
                    required: false,
                    missing: String::from("Only needed to compile Windows games on Linux: the Windows Rust target and the MinGW-w64 cross compiler."),
                    hints,
                    link: None,
                });
            }
            Platform::Windows => {
                let found = match (&self.c_compiler, &self.cxx_compiler) {
                    (Some(_), Some(cxx)) if cxx.on_path => Some(cxx.version.clone()),
                    (Some(_), Some(cxx)) => Some(format!("{} in {} (Studio adds it to PATH)", cxx.version, cxx.folder())),
                    _ => None,
                };
                list.push(Requirement {
                    name: String::from("MinGW-w64 (gcc, g++)"),
                    found,
                    required: true,
                    missing: format!(
                        "Shade builds Windows games with the {WINDOWS_TARGET} toolchain, which needs MinGW-w64's gcc and g++. Install MSYS2, run this in its MINGW64 shell, then add {MSYS2_BIN} to PATH."
                    ),
                    hints: vec![Hint::new("MSYS2 MINGW64 shell", MSYS2_GCC)],
                    link: Some(("msys2.org", MSYS2_SITE)),
                });
            }
        }
        list
    }

    pub fn missing_required(&self) -> Vec<Requirement> {
        self.requirements().into_iter().filter(|requirement| requirement.required && !requirement.ok()).collect()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Preflight {
    Error(String),
    Warning(String),
}

pub fn compile_preflight(host: Platform, target: Platform) -> Vec<Preflight> {
    let mut found = Vec::new();
    let Some(cargo) = find_cargo() else {
        found.push(Preflight::Error(no_cargo_message(host)));
        return found;
    };
    let rustc = cargo.with_file_name(host.executable("rustc"));
    let rustc = if is_executable(&rustc) { Some(rustc) } else { locate("rustc", &cargo_dirs()).map(|(path, _)| path) };
    let triple = host_target(target);
    if let Some(sysroot) = rustc.and_then(|rustc| probe(&rustc, &["--print", "sysroot"])).map(PathBuf::from).filter(|sysroot| sysroot.join("lib").join("rustlib").is_dir())
        && !installed_targets(&sysroot).iter().any(|installed| installed == triple)
    {
        found.push(Preflight::Error(format!("The Rust target {triple} is not installed, so Studio can't build for {}. Run: rustup target add {triple}", target.label())));
    }
    let manager = if host == Platform::Linux { std::fs::read_to_string("/etc/os-release").ok().as_deref().and_then(parse_os_release) } else { None };
    let commands = |choose: fn(PackageManager) -> &'static str| match manager {
        Some(manager) => choose(manager).to_string(),
        None => PackageManager::ALL.iter().map(|manager| format!("{}: {}", manager.label(), choose(*manager))).collect::<Vec<_>>().join("\n"),
    };
    match (host, target) {
        (Platform::Linux, Platform::Windows) if locate("x86_64-w64-mingw32-g++", &[]).is_none() => found.push(Preflight::Warning(format!(
            "Windows builds need the MinGW-w64 cross compiler (x86_64-w64-mingw32-gcc and g++), which was not found. Install it:\n{}",
            commands(PackageManager::mingw)
        ))),
        (Platform::Linux, Platform::Linux) if locate("cc", &[]).is_none() || locate("c++", &[]).is_none() => found.push(Preflight::Warning(format!(
            "No C/C++ compiler (cc, c++) was found; building the engine needs one, plus pkg-config and the ALSA and udev headers. Install them:\n{}",
            commands(PackageManager::build_tools)
        ))),
        (Platform::Windows, _) if locate("g++", &mingw_dirs()).is_none() && locate("x86_64-w64-mingw32-g++", &mingw_dirs()).is_none() => found.push(Preflight::Warning(format!(
            "MinGW-w64 (gcc, g++) was not found. Shade builds Windows games with the {WINDOWS_TARGET} toolchain, which needs it: install MSYS2 from {MSYS2_SITE}, run `{MSYS2_GCC}` in its MINGW64 shell and add {MSYS2_BIN} to PATH."
        ))),
        _ => {}
    }
    found
}

pub fn no_cargo_message(host: Platform) -> String {
    let place = match host {
        Platform::Linux => "~/.cargo/bin",
        Platform::Windows => "%USERPROFILE%\\.cargo\\bin",
    };
    format!(
        "Compiling needs Rust, but cargo was not found on PATH or in {place}.\n\nInstall it with the Shade installer: tick \"Install Rust (rustup + cargo)\" and press Install (or Install Rust only), or run `shade_installer --update --install-rust`. You can also install it from {RUSTUP_SITE}. Then compile again."
    )
}
