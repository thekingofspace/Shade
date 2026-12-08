use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crossbeam_channel::Sender;
use shade_core::environment::{Environment, EnvironmentKey, EnvironmentScope, KEY_DIRECTORY, KEY_FILE};
use shade_core::layout::{SERVER_FOLDER, sanitize, sync_containers};
use shade_core::net::NetworkRole;
use shade_core::output::{OutputLevel, OutputLocation, OutputSink};
use shade_core::project::{
    ASSETS_DIR, BuildMethod, PROJECT_FILE, Project, SCENES_DIR, SCRIPTS_DIR, SERVER_FILE, SHARED_FILE, compile_tree_file,
};

use crate::state::StudioEvent;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Platform {
    Windows,
    Linux,
}

impl Platform {
    pub fn host() -> Self {
        if cfg!(windows) { Self::Windows } else { Self::Linux }
    }

    pub fn folder(self) -> &'static str {
        match self {
            Self::Windows => "windows",
            Self::Linux => "linux",
        }
    }

    pub fn triple(self) -> &'static str {
        match self {
            Self::Windows => "x86_64-pc-windows-gnu",
            Self::Linux => "x86_64-unknown-linux-gnu",
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Windows => "Windows",
            Self::Linux => "Linux",
        }
    }

    pub fn toolchain(self) -> shade_update::Platform {
        match self {
            Self::Windows => shade_update::Platform::Windows,
            Self::Linux => shade_update::Platform::Linux,
        }
    }

    pub fn executable(self, stem: &str) -> String {
        match self {
            Self::Windows => format!("{stem}.exe"),
            Self::Linux => stem.to_string(),
        }
    }

    fn library(self, stem: &str) -> String {
        match self {
            Self::Windows => format!("{stem}.dll"),
            Self::Linux => format!("lib{stem}.so"),
        }
    }
}

pub const CANCELLED: &str = "Compile cancelled";
const POLL: Duration = Duration::from_millis(50);
const GRACE: Duration = Duration::from_secs(3);
const DIAGNOSTIC_LIMIT: usize = 200;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CompilePhase {
    Preparing,
    Building,
    Packaging,
    Finished,
    Failed,
    Cancelled,
}

impl CompilePhase {
    pub fn label(self) -> &'static str {
        match self {
            Self::Preparing => "Preparing",
            Self::Building => "Building",
            Self::Packaging => "Packaging",
            Self::Finished => "Finished",
            Self::Failed => "Failed",
            Self::Cancelled => "Cancelled",
        }
    }

    pub fn running(self) -> bool {
        matches!(self, Self::Preparing | Self::Building | Self::Packaging)
    }
}

#[derive(Clone, Debug)]
pub struct CompileDiagnostic {
    pub level: OutputLevel,
    pub summary: String,
    pub file: Option<PathBuf>,
    pub shown: Option<String>,
    pub line: u32,
}

#[derive(Clone, Debug)]
pub struct CompileStatus {
    pub game: String,
    pub phase: CompilePhase,
    pub detail: String,
    pub step: usize,
    pub steps: usize,
    pub progress: Option<(u32, u32)>,
    pub crates: String,
    pub started: Instant,
    pub finished: Option<Instant>,
    pub diagnostics: Vec<CompileDiagnostic>,
    pub warnings: usize,
    pub errors: usize,
    pub message: Option<String>,
    pub folders: Vec<PathBuf>,
    pub output: PathBuf,
}

impl CompileStatus {
    pub fn elapsed(&self) -> Duration {
        self.finished.unwrap_or_else(Instant::now).duration_since(self.started)
    }

    pub fn fraction(&self) -> Option<f32> {
        let steps = self.steps.max(1) as f32;
        let within = match (self.phase, self.progress) {
            (CompilePhase::Building, Some((done, total))) if total > 0 => done as f32 / total as f32,
            (CompilePhase::Finished, _) => return Some(1.0),
            _ => return None,
        };
        Some(((self.step.saturating_sub(1)) as f32 + within) / steps)
    }
}

pub struct CompileJob {
    status: Mutex<CompileStatus>,
    cancelled: AtomicBool,
}

impl CompileJob {
    fn new(game: String, output: PathBuf) -> Self {
        Self {
            status: Mutex::new(CompileStatus {
                game,
                phase: CompilePhase::Preparing,
                detail: String::from("Generating the build crate"),
                step: 0,
                steps: 0,
                progress: None,
                crates: String::new(),
                started: Instant::now(),
                finished: None,
                diagnostics: Vec::new(),
                warnings: 0,
                errors: 0,
                message: None,
                folders: Vec::new(),
                output,
            }),
            cancelled: AtomicBool::new(false),
        }
    }

    pub fn snapshot(&self) -> CompileStatus {
        self.status.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone()
    }

    fn update(&self, change: impl FnOnce(&mut CompileStatus)) {
        change(&mut self.status.lock().unwrap_or_else(std::sync::PoisonError::into_inner));
    }

    pub fn cancel(&self) -> bool {
        let running = self.snapshot().phase.running();
        if running {
            self.cancelled.store(true, Ordering::Release);
        }
        running
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Acquire)
    }

    fn check(&self) -> Result<(), String> {
        if self.is_cancelled() { Err(CANCELLED.to_string()) } else { Ok(()) }
    }

    fn enter(&self, phase: CompilePhase, detail: String) {
        self.update(|status| {
            status.phase = phase;
            status.detail = detail;
            status.step += 1;
            status.progress = None;
            status.crates.clear();
        });
    }
}

pub fn start(project: Project, engine_root: PathBuf, output: OutputSink, sender: Sender<StudioEvent>) -> Arc<CompileJob> {
    let settings = project.settings().clone();
    let game = sanitize(if settings.game_name.trim().is_empty() { project.name() } else { &settings.game_name }).replace(' ', "");
    let job = Arc::new(CompileJob::new(game, project.root().join(&settings.compile.output_directory)));
    let worker = job.clone();
    std::thread::spawn(move || {
        let log = output.with_source("Compile");
        let result = compile(&project, &engine_root, &log, &worker);
        let cancelled = worker.is_cancelled() && result.is_err();
        match &result {
            Ok(folders) => {
                for folder in folders {
                    log.info(format!("Built {}", folder.display()));
                }
            }
            Err(_) if cancelled => log.warn(format!("{CANCELLED}; the previous build output was left as it was")),
            Err(message) => log.error(message.clone()),
        }
        worker.update(|status| {
            status.finished = Some(Instant::now());
            status.progress = None;
            status.crates.clear();
            match &result {
                Ok(folders) => {
                    status.phase = CompilePhase::Finished;
                    status.detail = format!("Built {} folder(s)", folders.len());
                    status.folders = folders.clone();
                }
                Err(_) if cancelled => {
                    status.phase = CompilePhase::Cancelled;
                    status.detail = String::from("Stopped before finishing; earlier builds were kept");
                }
                Err(message) => {
                    status.phase = CompilePhase::Failed;
                    status.detail = String::from("The build stopped with an error");
                    status.message = Some(message.clone());
                }
            }
        });
        let _ = sender.send(StudioEvent::Compiled(result.map(|folders| folders.len())));
    });
    job
}

pub fn missing_extensions(project: &Project) -> Vec<String> {
    let linked = crate::LINKED_EXTENSIONS.get().cloned().unwrap_or_default();
    project
        .extension_crates()
        .iter()
        .filter_map(|directory| crate_name(&directory.join("Cargo.toml")))
        .map(|name| name.replace('-', "_"))
        .filter(|name| !linked.contains(name))
        .collect()
}

pub fn extension_packages(project: &Project) -> Result<Vec<(String, PathBuf)>, String> {
    let mut extensions = Vec::new();
    for directory in project.extension_crates() {
        let name = crate_name(&directory.join("Cargo.toml")).ok_or_else(|| format!("{} has no package name", directory.display()))?;
        let directory = directory.canonicalize().unwrap_or(directory);
        extensions.push((name, directory));
    }
    Ok(extensions)
}

pub const RPATH_BUILD_SCRIPT: &str = "fn main() {\n    if std::env::var(\"CARGO_CFG_TARGET_OS\").as_deref() == Ok(\"linux\") {\n        println!(\"cargo:rustc-link-arg=-Wl,-rpath,$ORIGIN\");\n    }\n}\n";

pub fn seed_lock(build: &Path, engine_root: &Path) {
    let lock = build.join("Cargo.lock");
    let engine_lock = engine_root.join("Cargo.lock");
    if !lock.exists() && engine_lock.is_file() {
        let _ = std::fs::copy(engine_lock, lock);
    }
}

pub fn toml_path(path: &Path) -> String {
    format!("'{}'", path.display())
}

pub fn crate_name(manifest: &Path) -> Option<String> {
    let text = std::fs::read_to_string(manifest).ok()?;
    let mut in_package = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_package = line == "[package]";
            continue;
        }
        if in_package
            && let Some(value) = line.strip_prefix("name")
            && let Some(value) = value.trim().strip_prefix('=')
        {
            return Some(value.trim().trim_matches('"').to_string());
        }
    }
    None
}

const PACK_KEY_FILE: &str = "pack.key";

fn pack_key(project: &Project) -> Result<[u8; 32], String> {
    let path = project.root().join(KEY_DIRECTORY).join(PACK_KEY_FILE);
    if let Ok(text) = std::fs::read_to_string(&path)
        && let Ok(bytes) = hex::decode(text.trim())
        && let Ok(key) = <[u8; 32]>::try_from(bytes.as_slice())
    {
        return Ok(key);
    }
    let key = shade_core::pack::random_key();
    std::fs::create_dir_all(project.root().join(KEY_DIRECTORY)).map_err(|error| error.to_string())?;
    std::fs::write(&path, hex::encode(key)).map_err(|error| error.to_string())?;
    Ok(key)
}

fn key_parts(key: [u8; 32]) -> ([u8; 32], [u8; 32]) {
    let mask: [u8; 32] = std::array::from_fn(|index| key[(index * 7 + 3) % 32].rotate_left(3) ^ (index as u8).wrapping_mul(37));
    (mask, shade_core::pack::combine_key(key, mask))
}

fn array_literal(bytes: &[u8; 32]) -> String {
    format!("[{}]", bytes.iter().map(|byte| byte.to_string()).collect::<Vec<_>>().join(", "))
}

struct Generated {
    executables: PathBuf,
    game_library: PathBuf,
    server_library: PathBuf,
}

pub fn write_if_changed(path: &Path, contents: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    if std::fs::read_to_string(path).ok().as_deref() != Some(contents) {
        std::fs::write(path, contents).map_err(|error| error.to_string())?;
    }
    Ok(())
}

fn generate_crate(project: &Project, engine_root: &Path, key: [u8; 32]) -> Result<Generated, String> {
    let build = project.root().join(KEY_DIRECTORY).join("build");
    std::fs::create_dir_all(build.join("src")).map_err(|error| error.to_string())?;
    let extensions = extension_packages(project)?;
    let crates = engine_root.join("crates");
    let version = project.settings().version.trim().trim_start_matches('v').to_string();
    let dependencies = |extra: &str| {
        let mut list = format!(
            "[dependencies]\nshade_player = {{ path = {} }}\nshade_server = {{ path = {} }}\n{extra}",
            toml_path(&crates.join("shade_player")),
            toml_path(&crates.join("shade_server")),
        );
        for (name, directory) in &extensions {
            list.push_str(&format!("{name} = {{ path = {} }}\n", toml_path(directory)));
        }
        list.push_str("\n[profile.dev]\nopt-level = 1\n\n[profile.dev.package.\"*\"]\nopt-level = 3\n\n[profile.dev.package.rav1d]\ndebug-assertions = false\noverflow-checks = false\n\n[profile.release]\nlto = \"thin\"\n");
        list
    };
    let manifest = format!(
        "[package]\nname = \"shade_game_build\"\nversion = \"{version}\"\nedition = \"2024\"\npublish = false\n\n[workspace]\n\n\
         [[bin]]\nname = \"game\"\npath = \"src/game.rs\"\n\n[[bin]]\nname = \"server\"\npath = \"src/server.rs\"\n\n{}",
        dependencies("")
    );
    let uses: String = extensions.iter().map(|(name, _)| format!("use {} as _;\n", name.replace('-', "_"))).collect();
    let (first, second) = key_parts(key);
    let keys = format!("const FIRST: [u8; 32] = {};\nconst SECOND: [u8; 32] = {};\n", array_literal(&first), array_literal(&second));
    let game = format!(
        "#![cfg_attr(not(debug_assertions), windows_subsystem = \"windows\")]\n\n{uses}\n{keys}\nfn main() {{\n    shade_player::run_packed(FIRST, SECOND);\n}}\n"
    );
    let server = format!("{uses}\n{keys}\nfn main() {{\n    shade_server::run_packed(FIRST, SECOND);\n}}\n");
    for (file, contents) in [("Cargo.toml", manifest), ("build.rs", RPATH_BUILD_SCRIPT.to_string()), ("src/game.rs", game), ("src/server.rs", server)] {
        write_if_changed(&build.join(file), &contents)?;
    }
    seed_lock(&build, engine_root);
    let core = format!("shade_core = {{ path = {} }}\n", toml_path(&crates.join("shade_core")));
    let mut libraries = Vec::new();
    for (role, server) in [("game", false), ("server", true)] {
        let directory = project.root().join(KEY_DIRECTORY).join(format!("build-{role}-library"));
        let manifest = format!(
            "[package]\nname = \"shade_{role}_library\"\nversion = \"{version}\"\nedition = \"2024\"\npublish = false\n\n[workspace]\n\n\
             [lib]\nname = \"shade_{role}_library\"\npath = \"src/lib.rs\"\ncrate-type = [\"cdylib\"]\n\n{}",
            dependencies(&core)
        );
        write_if_changed(&directory.join("Cargo.toml"), &manifest)?;
        write_if_changed(&directory.join("build.rs"), RPATH_BUILD_SCRIPT)?;
        write_if_changed(&directory.join("src/lib.rs"), &crate::host_templates::library_source(&uses, &keys, server))?;
        seed_lock(&directory, engine_root);
        libraries.push(directory);
    }
    let server_library = libraries.pop().expect("two libraries");
    let game_library = libraries.pop().expect("two libraries");
    Ok(Generated { executables: build, game_library, server_library })
}

pub fn cargo_program() -> PathBuf {
    shade_update::toolchain::find_cargo().unwrap_or_else(|| PathBuf::from("cargo"))
}

pub fn cargo_base() -> Command {
    let program = cargo_program();
    let mut command = Command::new(&program);
    if let Some(path) = shade_update::toolchain::command_path(&program) {
        command.env("PATH", path);
    }
    command
}

pub fn cargo_spawn_error(error: std::io::Error) -> String {
    if error.kind() == std::io::ErrorKind::NotFound {
        shade_update::toolchain::no_cargo_message(Platform::host().toolchain())
    } else {
        format!("Could not start cargo: {error}")
    }
}

pub fn check_toolchain(platforms: &[Platform], log: &OutputSink) -> Result<(), String> {
    for platform in platforms {
        for issue in shade_update::toolchain::compile_preflight(Platform::host().toolchain(), platform.toolchain()) {
            match issue {
                shade_update::toolchain::Preflight::Error(message) => return Err(message),
                shade_update::toolchain::Preflight::Warning(message) => log.warn(message),
            }
        }
    }
    Ok(())
}

pub fn build_target_dir(engine_root: &Path) -> PathBuf {
    engine_root.join("target").join("shade-build")
}

pub const CACHE_STAMP: &str = "shade-version";

static ACTIVE_BUILDS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
static CACHE_LOCK: Mutex<()> = Mutex::new(());

pub struct BuildClaim;

impl Drop for BuildClaim {
    fn drop(&mut self) {
        ACTIVE_BUILDS.fetch_sub(1, Ordering::SeqCst);
    }
}

pub fn engine_version(engine_root: &Path) -> String {
    let manifest = std::fs::read_to_string(engine_root.join("Cargo.toml")).unwrap_or_default();
    let mut in_package = false;
    for line in manifest.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_package = line == "[workspace.package]";
            continue;
        }
        if in_package
            && let Some(value) = line.strip_prefix("version").map(str::trim_start).and_then(|rest| rest.strip_prefix('='))
        {
            let value = value.trim().trim_matches('"');
            if !value.is_empty() {
                return value.to_string();
            }
        }
    }
    String::from(env!("CARGO_PKG_VERSION"))
}

pub fn claim_build_cache(engine_root: &Path, log: &OutputSink) -> BuildClaim {
    let _lock = CACHE_LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let others = ACTIVE_BUILDS.fetch_add(1, Ordering::SeqCst);
    let claim = BuildClaim;
    let cache = build_target_dir(engine_root);
    let version = engine_version(engine_root);
    match clear_stale_cache(&cache, &version, others == 0) {
        CacheState::Current => {}
        CacheState::Cleared { previous, bytes } => log.info(format!(
            "Cleared the build cache left by {} ({}). The first build for Shade {version} compiles everything again.",
            previous.map_or_else(|| String::from("an older Shade version"), |previous| format!("Shade {previous}")),
            size_label(bytes)
        )),
        CacheState::Busy => {}
        CacheState::Failed(error) => log.warn(format!("Could not clear the old build cache in {}: {error}", cache.display())),
    }
    claim
}

#[derive(Debug, PartialEq)]
pub enum CacheState {
    Current,
    Cleared { previous: Option<String>, bytes: u64 },
    Busy,
    Failed(String),
}

pub fn clear_stale_cache(cache: &Path, version: &str, idle: bool) -> CacheState {
    let stamp = cache.join(CACHE_STAMP);
    let previous = std::fs::read_to_string(&stamp).ok().map(|text| text.trim().to_string()).filter(|text| !text.is_empty());
    if previous.as_deref() == Some(version) {
        return CacheState::Current;
    }
    let holds_files = std::fs::read_dir(cache).map(|mut entries| entries.any(|entry| entry.is_ok_and(|entry| entry.file_name() != CACHE_STAMP))).unwrap_or(false);
    let mut state = CacheState::Current;
    if holds_files {
        if !idle {
            return CacheState::Busy;
        }
        let bytes = tree_size(cache);
        if let Err(error) = std::fs::remove_dir_all(cache) {
            return CacheState::Failed(error.to_string());
        }
        state = CacheState::Cleared { previous, bytes };
    }
    if let Err(error) = std::fs::create_dir_all(cache).and_then(|()| std::fs::write(&stamp, format!("{version}\n"))) {
        return CacheState::Failed(error.to_string());
    }
    state
}

fn tree_size(path: &Path) -> u64 {
    let Ok(metadata) = std::fs::symlink_metadata(path) else {
        return 0;
    };
    if !metadata.is_dir() {
        return metadata.len();
    }
    std::fs::read_dir(path).into_iter().flatten().flatten().map(|entry| tree_size(&entry.path())).sum()
}

pub fn size_label(bytes: u64) -> String {
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;
    const MB: f64 = 1024.0 * 1024.0;
    if bytes as f64 >= GB { format!("{:.1} GB", bytes as f64 / GB) } else { format!("{:.0} MB", bytes as f64 / MB) }
}

pub fn cargo_command(build: &Path, engine_root: &Path, platform: Platform, release: bool, library: bool) -> Command {
    let mut command = cargo_base();
    command
        .arg("build")
        .arg("--manifest-path")
        .arg(build.join("Cargo.toml"))
        .arg("--target")
        .arg(platform.triple())
        .arg(if library { "--lib" } else { "--bins" })
        .env("CARGO_TARGET_DIR", build_target_dir(engine_root))
        .env("CXXSTDLIB_x86_64_pc_windows_gnu", "static:-bundle=stdc++")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if release {
        command.arg("--release");
    }
    command
}

pub fn output_folder(engine_root: &Path, platform: Platform, release: bool) -> PathBuf {
    build_target_dir(engine_root).join(platform.triple()).join(if release { "release" } else { "debug" })
}

pub fn isolate(command: &mut Command) {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(CREATE_NO_WINDOW);
    }
}

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn signal_tree(child: &Child, force: bool) {
    let pid = child.id().to_string();
    #[cfg(unix)]
    let mut command = {
        let mut command = Command::new("kill");
        command.arg(if force { "-KILL" } else { "-INT" }).arg("--").arg(format!("-{pid}"));
        command
    };
    #[cfg(windows)]
    let mut command = {
        use std::os::windows::process::CommandExt;
        let mut command = Command::new("taskkill");
        command.args(["/PID", &pid, "/T"]);
        if force {
            command.arg("/F");
        }
        command.creation_flags(CREATE_NO_WINDOW);
        command
    };
    let _ = command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();
}

pub fn stop_tree(child: &mut Child) -> std::io::Result<std::process::ExitStatus> {
    if cfg!(unix) {
        signal_tree(child, false);
        let deadline = Instant::now() + GRACE;
        while Instant::now() < deadline {
            if let Some(status) = child.try_wait()? {
                signal_tree(child, true);
                return Ok(status);
            }
            std::thread::sleep(POLL);
        }
    }
    signal_tree(child, true);
    let _ = child.kill();
    child.wait()
}

fn summary(text: &str) -> String {
    text.lines().next().unwrap_or_default().trim().to_string()
}

#[allow(clippy::too_many_arguments)]
fn run_cargo(project: &Project, build: &Path, engine_root: &Path, platform: Platform, release: bool, library: bool, log: &OutputSink, job: &Arc<CompileJob>) -> Result<PathBuf, String> {
    job.check()?;
    let _claim = claim_build_cache(engine_root, log);
    let extension_dirs: Vec<PathBuf> = extension_packages(project)?.into_iter().map(|(_, directory)| directory).collect();
    let mut watched: Vec<String> = extension_packages(project)?.into_iter().map(|(name, _)| name.replace('-', "_")).collect();
    watched.extend(["shade_game_build", "shade_game_library", "shade_server_library"].map(String::from));
    let mut command = cargo_command(build, engine_root, platform, release, library);
    command
        .arg("--message-format=json")
        .args(["--color", "never", "--config", "term.progress.when=\"always\"", "--config", "term.progress.width=100"]);
    isolate(&mut command);
    let mut child = command.spawn().map_err(cargo_spawn_error)?;
    let stderr = child.stderr.take();
    let stdout = child.stdout.take();
    let failures = Arc::new(Mutex::new(Vec::<String>::new()));
    let progress = {
        let failures = failures.clone();
        let log = log.clone();
        let shared = job.clone();
        std::thread::spawn(move || {
            let Some(mut pipe) = stderr else {
                return;
            };
            let mut pending = Vec::new();
            let mut buffer = [0u8; 4096];
            let handle = |piece: &[u8]| {
                let text = crate::extension_reload::strip_ansi(&String::from_utf8_lossy(piece));
                let text = text.trim();
                if text.is_empty() {
                    return;
                }
                if let Some((done, total, names)) = crate::extension_reload::parse_progress_counts(text) {
                    shared.update(|status| {
                        status.progress = Some((done, total));
                        if !names.is_empty() {
                            status.crates = names;
                        }
                    });
                } else if let Some(name) = crate::extension_reload::compiling_crate(text) {
                    if watched.iter().any(|watched| watched == name) {
                        log.info(text.to_string());
                    }
                    let name = name.to_string();
                    shared.update(|status| status.crates = name);
                } else if text.starts_with("error")
                    && let Ok(mut failures) = failures.lock()
                {
                    failures.push(text.to_string());
                }
            };
            loop {
                let read = match pipe.read(&mut buffer) {
                    Ok(0) | Err(_) => break,
                    Ok(read) => read,
                };
                for byte in &buffer[..read] {
                    if *byte == b'\n' || *byte == b'\r' {
                        handle(&pending);
                        pending.clear();
                    } else {
                        pending.push(*byte);
                    }
                }
            }
            handle(&pending);
        })
    };
    let messages = {
        let log = log.clone();
        let shared = job.clone();
        let workspace = build.to_path_buf();
        let project = project.clone();
        std::thread::spawn(move || {
            let Some(pipe) = stdout else {
                return;
            };
            for line in BufReader::new(pipe).lines().map_while(Result::ok) {
                if shared.is_cancelled() {
                    continue;
                }
                let Some(crate::extension_reload::CargoMessage::Diagnostic(diagnostic)) = crate::extension_reload::parse_message(&line, &workspace, &extension_dirs) else {
                    continue;
                };
                let shown = diagnostic.file.as_ref().map(|file| project.relative_path(file).unwrap_or_else(|| file.display().to_string()));
                let place = shown.as_ref().map(|shown| OutputLocation::new(shown, diagnostic.line, Some(shown)));
                log.write(diagnostic.level, diagnostic.text.clone(), false, place);
                shared.update(|status| {
                    match diagnostic.level {
                        OutputLevel::Error => status.errors += 1,
                        _ => status.warnings += 1,
                    }
                    if status.diagnostics.len() < DIAGNOSTIC_LIMIT {
                        status.diagnostics.push(CompileDiagnostic { level: diagnostic.level, summary: summary(&diagnostic.text), file: diagnostic.file.clone(), shown, line: diagnostic.line });
                    }
                });
            }
        })
    };
    let status = loop {
        if job.is_cancelled() {
            break stop_tree(&mut child).map_err(|error| error.to_string())?;
        }
        if let Some(status) = child.try_wait().map_err(|error| error.to_string())? {
            break status;
        }
        std::thread::sleep(POLL);
    };
    let _ = progress.join();
    let _ = messages.join();
    job.check()?;
    if !status.success() {
        if job.snapshot().errors == 0 {
            for failure in failures.lock().map(|failures| failures.clone()).unwrap_or_default() {
                log.error(failure);
            }
        }
        return Err(format!("cargo failed while building for {}", platform.name()));
    }
    Ok(output_folder(engine_root, platform, release))
}

fn write_environment(project: &Project, data: &Path, role: NetworkRole, include_key: bool) -> Result<(), String> {
    let environment = Environment::load(project.root())?;
    let visible = environment.filtered(|scope: EnvironmentScope| scope.visible_to(role));
    if visible.entries().is_empty() {
        return Ok(());
    }
    std::fs::write(data.join(shade_core::environment::ENVIRONMENT_FILE), visible.encode()?).map_err(|error| error.to_string())?;
    let key = EnvironmentKey::key_path(project.root());
    if include_key && key.exists() {
        let destination = data.join(KEY_DIRECTORY);
        std::fs::create_dir_all(&destination).map_err(|error| error.to_string())?;
        std::fs::copy(key, destination.join(KEY_FILE)).map_err(|error| error.to_string())?;
    }
    Ok(())
}

#[derive(Default)]
struct LoadingSources {
    scripts: std::collections::HashSet<String>,
    modules: std::collections::HashSet<String>,
}

impl LoadingSources {
    fn read(project: &Project) -> Self {
        let mut sources = Self::default();
        let Ok(shared) = project.load_shared() else {
            return sources;
        };
        let paths = |service: &str, modules_only: bool| -> std::collections::HashSet<String> {
            shade_core::instance::game::get_service(&shared, service)
                .map(|service| service.descendants())
                .unwrap_or_default()
                .into_iter()
                .filter(|instance| if modules_only { instance.class_name() == "ModuleScript" } else { instance.is_a("BaseScript") })
                .filter_map(|instance| instance.with_state(|state: &shade_core::instance::classes::ScriptState| state.source_path.clone()))
                .filter(|path| !path.is_empty())
                .collect()
        };
        sources.scripts = paths("LoadingService", false);
        if !sources.scripts.is_empty() {
            sources.modules = paths("GameModuleService", true);
        }
        sources
    }
}

fn collect_scripts(root: &Path, prefix: &str, skip: &dyn Fn(&Path) -> bool, loading: &LoadingSources, files: &mut std::collections::BTreeMap<String, Vec<u8>>) -> Result<(), String> {
    let mut collected = std::collections::BTreeMap::new();
    collect_tree(root, prefix, skip, &mut collected)?;
    for (key, bytes) in collected {
        let script = loading.scripts.contains(&key);
        if !script && !loading.modules.contains(&key) {
            files.insert(key, bytes);
            continue;
        }
        let source = std::fs::read(project_file(root, prefix, &key)).map_err(|error| format!("{key}: {error}"))?;
        if script {
            files.insert(key.clone(), shade_core::scripting::compile_bytecode_with(&source, true).map_err(|error| format!("{key}: {error}"))?);
        } else {
            files.insert(key.clone(), bytes);
        }
        files.insert(format!("{key}{}", shade_core::scripting::SOURCE_SUFFIX), source);
    }
    Ok(())
}

fn project_file(root: &Path, prefix: &str, key: &str) -> PathBuf {
    let relative = key.strip_prefix(prefix).unwrap_or(key).trim_start_matches('/');
    relative.split('/').fold(root.to_path_buf(), |path, part| path.join(part))
}

fn collect_tree(root: &Path, prefix: &str, skip: &dyn Fn(&Path) -> bool, files: &mut std::collections::BTreeMap<String, Vec<u8>>) -> Result<(), String> {
    let Ok(entries) = std::fs::read_dir(root) else {
        return Ok(());
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with('.') || skip(&path) {
            continue;
        }
        let key = format!("{prefix}/{name}");
        if path.is_dir() {
            collect_tree(&path, &key, skip, files)?;
            continue;
        }
        let bytes = std::fs::read(&path).map_err(|error| format!("{}: {error}", path.display()))?;
        let bytes = if path.extension().and_then(|extension| extension.to_str()) == Some("luau") {
            shade_core::scripting::compile_bytecode(&bytes).map_err(|error| format!("{key}: {error}"))?
        } else {
            bytes
        };
        files.insert(key, bytes);
    }
    Ok(())
}

fn compiled_tree(source: &Path) -> Result<Vec<u8>, String> {
    let bytes = std::fs::read(source).map_err(|error| format!("{}: {error}", source.display()))?;
    compile_tree_file(&bytes).map_err(|error| format!("{}: {error}", source.display()))
}

pub fn staging_folder(folder: &Path) -> PathBuf {
    let name = folder.file_name().map(|name| name.to_string_lossy().to_string()).unwrap_or_default();
    folder.with_file_name(format!(".{name}.partial"))
}

pub fn publish_staged(staging: &Path, folder: &Path) -> Result<(), String> {
    if folder.exists() {
        std::fs::remove_dir_all(folder).map_err(|error| format!("Could not replace {}: {error}", folder.display()))?;
    }
    std::fs::rename(staging, folder).map_err(|error| format!("Could not move the new build into {}: {error}", folder.display()))
}

fn compiled_client_tree(source: &Path) -> Result<Vec<u8>, String> {
    let bytes = std::fs::read(source).map_err(|error| format!("{}: {error}", source.display()))?;
    shade_core::project::compile_client_tree_file(&bytes).map_err(|error| format!("{}: {error}", source.display()))
}

#[allow(clippy::too_many_arguments)]
fn package(
    project: &Project,
    binaries: &Path,
    platform: Platform,
    game_name: &str,
    server: bool,
    method: BuildMethod,
    key: [u8; 32],
    runtime: &[crate::runtime_files::RuntimeFile],
    job: &CompileJob,
) -> Result<PathBuf, String> {
    let settings = &project.settings().compile;
    let output = project.root().join(&settings.output_directory).join(platform.name());
    let folder_name = if server { format!("{game_name}Server") } else { game_name.to_string() };
    let folder = output.join(&folder_name);
    let staging = staging_folder(&folder);
    if staging.exists() {
        std::fs::remove_dir_all(&staging).map_err(|error| format!("Could not clear {}: {error}", staging.display()))?;
    }
    let filled = fill_package(project, binaries, platform, &folder_name, &staging, server, method, key, runtime, job);
    let published = filled.and_then(|_| job.check()).and_then(|_| publish_staged(&staging, &folder));
    if published.is_err() {
        let _ = std::fs::remove_dir_all(&staging);
    }
    published.map(|_| folder)
}

#[allow(clippy::too_many_arguments)]
fn fill_package(
    project: &Project,
    binaries: &Path,
    platform: Platform,
    folder_name: &str,
    folder: &Path,
    server: bool,
    method: BuildMethod,
    key: [u8; 32],
    runtime: &[crate::runtime_files::RuntimeFile],
    job: &CompileJob,
) -> Result<(), String> {
    let settings = &project.settings().compile;
    let folder_name = folder_name.to_string();
    let (data_folder, binary) = if server { ("server", "server") } else { ("game", "game") };
    let data = folder.join(data_folder);
    std::fs::create_dir_all(&data).map_err(|error| error.to_string())?;
    match method {
        BuildMethod::Executable => {
            std::fs::copy(binaries.join(platform.executable(binary)), folder.join(platform.executable(&folder_name)))
                .map_err(|error| format!("Could not copy the {binary} executable: {error}"))?;
        }
        BuildMethod::SharedLibrary => {
            let built = platform.library(&format!("shade_{binary}_library"));
            std::fs::copy(binaries.join(&built), folder.join(platform.library(&folder_name))).map_err(|error| format!("Could not copy the {binary} library: {error}"))?;
            let host = folder.join("host");
            std::fs::create_dir_all(&host).map_err(|error| error.to_string())?;
            for (name, contents) in [
                ("shade.h", crate::host_templates::HEADER.to_string()),
                ("ShadeHost.cs", crate::host_templates::csharp(&folder_name, data_folder)),
                ("shade_host.py", crate::host_templates::python(&folder_name, data_folder)),
                ("shade_host.mjs", crate::host_templates::javascript(&folder_name, data_folder)),
            ] {
                std::fs::write(host.join(name), contents).map_err(|error| error.to_string())?;
            }
        }
    }
    job.check()?;
    crate::runtime_files::install(runtime, folder)?;
    std::fs::copy(project.file_path(), data.join(PROJECT_FILE)).map_err(|error| error.to_string())?;
    job.check()?;
    let files = pack_files(project, server)?;
    job.check()?;
    if server {
        write_environment(project, &data, NetworkRole::Server, settings.include_environment_key)?;
    } else {
        write_environment(project, &data, NetworkRole::Client, true)?;
    }
    shade_core::pack::write_pack(&data.join(shade_core::pack::PACK_FILE), &files, key).map_err(|error| format!("Could not write the game data: {error}"))?;
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Reach {
    Client,
    Server,
    Both,
}

fn default_paths(project: &Project) -> Result<Vec<(String, Reach)>, String> {
    let mut found = Vec::new();
    let mut add = |tree: &shade_core::instance::Instance, fallback: Reach| {
        for (container, base) in sync_containers(tree) {
            let service = std::iter::once(container.clone()).chain(container.ancestors()).find(|instance| instance.is_service());
            let reach = match service.as_ref().map(|service| service.class_name()) {
                Some("ServerScriptService") => Reach::Server,
                Some("LoadingService") => Reach::Client,
                _ => fallback,
            };
            found.push((base, reach));
        }
    };
    add(&project.load_shared().map_err(|error| format!("{SHARED_FILE}: {error}"))?, Reach::Both);
    add(&project.load_server().map_err(|error| format!("{SERVER_FILE}: {error}"))?, Reach::Server);
    for scene in project.scene_names() {
        add(&project.load_scene(&scene, None).map_err(|error| format!("{scene}: {error}"))?, Reach::Client);
    }
    Ok(found)
}

fn pack_files(project: &Project, server: bool) -> Result<std::collections::BTreeMap<String, Vec<u8>>, String> {
    let mut files = std::collections::BTreeMap::new();
    files.insert(PROJECT_FILE.to_string(), std::fs::read(project.file_path()).map_err(|error| format!("{PROJECT_FILE}: {error}"))?);
    if project.shared_path().exists() {
        let shared = if server { compiled_tree(&project.shared_path())? } else { compiled_client_tree(&project.shared_path())? };
        files.insert(SHARED_FILE.to_string(), shared);
    }
    collect_tree(&project.assets_dir(), ASSETS_DIR, &|_| false, &mut files)?;
    let scripts = project.scripts_dir();
    let server_scripts = scripts.join(SERVER_FOLDER);
    let loading = if server { LoadingSources::default() } else { LoadingSources::read(project) };
    let wanted = |reach: Reach| reach == Reach::Both || reach == if server { Reach::Server } else { Reach::Client };
    let paths = default_paths(project)?;
    let own: std::collections::BTreeSet<&str> = paths.iter().filter(|(_, reach)| wanted(*reach)).map(|(base, _)| base.as_str()).collect();
    let foreign: Vec<PathBuf> = paths.iter().filter(|(base, reach)| !wanted(*reach) && !own.contains(base.as_str())).map(|(base, _)| project.resolve(base)).collect();
    let excluded = |path: &Path| foreign.iter().any(|foreign| foreign == path) || (!server && path == server_scripts);
    if server {
        if project.server_path().exists() {
            files.insert(SERVER_FILE.to_string(), compiled_tree(&project.server_path())?);
        }
        collect_scripts(
            &scripts,
            SCRIPTS_DIR,
            &|path| {
                excluded(path)
                    || (path.parent() == Some(scripts.as_path()) && path.is_dir() && path != server_scripts && path.file_name().is_some_and(|name| name != "Shared"))
            },
            &loading,
            &mut files,
        )?;
    } else {
        for scene in project.scene_names() {
            let name = format!("{SCENES_DIR}/{scene}.{}", shade_core::project::SCENE_EXTENSION);
            files.insert(name, compiled_client_tree(&project.scene_path(&scene))?);
        }
        collect_scripts(&scripts, SCRIPTS_DIR, &excluded, &loading, &mut files)?;
    }
    let skip = |path: &Path| excluded(path) || (path.is_file() && path.extension().is_none_or(|extension| extension != "luau"));
    for base in own {
        collect_scripts(&project.resolve(base), base, &skip, &loading, &mut files)?;
    }
    collect_tree(&project.root().join(shade_core::custom::CLASSES_DIR), shade_core::custom::CLASSES_DIR, &|path| path.is_file() && !is_class_file(path), &mut files)?;
    for crate_dir in project.extension_crates() {
        let Some(name) = crate_dir.file_name().map(|name| name.to_string_lossy().to_string()) else {
            continue;
        };
        let prefix = format!("{}/{name}/{}", shade_core::project::EXTENSIONS_DIR, shade_core::custom::CLASSES_DIR);
        collect_tree(&crate_dir.join(shade_core::custom::CLASSES_DIR), &prefix, &|path| path.is_file() && !is_class_file(path), &mut files)?;
    }
    for (name, directory) in shade_core::vfs::extension_asset_crates(&project.assets_dir()) {
        let prefix = format!("{ASSETS_DIR}/{}/{name}", shade_core::project::EXTENSIONS_DIR);
        let other = directory.join(if server { CLIENT_ASSETS } else { SERVER_ASSETS });
        let mut shipped = std::collections::BTreeMap::new();
        collect_tree(&directory, &prefix, &|path| path == other, &mut shipped)?;
        for (key, bytes) in shipped {
            files.entry(key).or_insert(bytes);
        }
    }
    if !server {
        files.retain(|key, _| !shade_core::layout::is_server_only_file(key));
    }
    Ok(files)
}

pub const CLIENT_ASSETS: &str = "client";
pub const SERVER_ASSETS: &str = "server";

fn is_class_file(path: &Path) -> bool {
    path.extension().is_some_and(|extension| {
        extension == shade_core::custom::CLASS_EXTENSION || extension == shade_core::custom::ENUM_EXTENSION || extension == shade_core::custom::TRAIT_EXTENSION
    })
        || path.file_name().is_some_and(|name| name == shade_core::custom::UNIT_FILE)
}

fn compile(project: &Project, engine_root: &Path, log: &OutputSink, job: &Arc<CompileJob>) -> Result<Vec<PathBuf>, String> {
    let settings = project.settings().clone();
    let mut platforms = Vec::new();
    if settings.compile.windows {
        platforms.push(Platform::Windows);
    }
    if settings.compile.linux {
        platforms.push(Platform::Linux);
    }
    if platforms.is_empty() {
        return Err(String::from("Select at least one platform to compile for in Settings > Compile"));
    }
    if !engine_root.join("crates").join("shade_player").exists() {
        return Err(format!("The Shade engine source was not found at {}. Set it in Settings > Studio.", engine_root.display()));
    }
    check_toolchain(&platforms, log)?;
    let game_name = sanitize(if settings.game_name.trim().is_empty() { project.name() } else { &settings.game_name }).replace(' ', "");
    let compile = &settings.compile;
    let roles: Vec<(bool, BuildMethod)> = std::iter::once((false, compile.game_build)).chain(compile.include_server.then_some((true, compile.server_build))).collect();
    let builds = roles.iter().filter(|(_, method)| *method == BuildMethod::SharedLibrary).count() + usize::from(roles.iter().any(|(_, method)| *method == BuildMethod::Executable));
    job.update(|status| status.steps = 1 + platforms.len() * (builds + roles.len()));
    job.enter(CompilePhase::Preparing, String::from("Generating the build crate"));
    let key = pack_key(project)?;
    let generated = generate_crate(project, engine_root, key)?;
    job.check()?;
    log.info(format!("Compiling {game_name} with {} extension crate(s)", project.extension_crates().len()));
    let mode = if compile.release { "release" } else { "debug" };
    let mut folders = Vec::new();
    for platform in platforms {
        let runtime = crate::runtime_files::resolve(project, &generated.executables.join("Cargo.toml"), platform)?;
        if !runtime.is_empty() {
            log.info(format!("{} runtime file(s) for {}", runtime.len(), platform.name()));
        }
        let mut executables = None;
        for (server, method) in &roles {
            let role = if *server { "server" } else { "game" };
            let binaries = match method {
                BuildMethod::Executable => match &executables {
                    Some(path) => PathBuf::clone(path),
                    None => {
                        job.enter(CompilePhase::Building, format!("{} executables ({mode})", platform.name()));
                        log.info(format!("Building {} ({mode})…", platform.name()));
                        let path = run_cargo(project, &generated.executables, engine_root, platform, compile.release, false, log, job)?;
                        executables = Some(path.clone());
                        path
                    }
                },
                BuildMethod::SharedLibrary => {
                    job.enter(CompilePhase::Building, format!("{} {role} library ({mode})", platform.name()));
                    log.info(format!("Building the {} {role} library ({mode})…", platform.name()));
                    let crate_dir = if *server { &generated.server_library } else { &generated.game_library };
                    run_cargo(project, crate_dir, engine_root, platform, compile.release, true, log, job)?
                }
            };
            job.enter(CompilePhase::Packaging, format!("{} {role}: packing scripts, scenes and assets", platform.name()));
            folders.push(package(project, &binaries, platform, &game_name, *server, *method, key, &runtime, job)?);
        }
    }
    Ok(folders)
}

pub fn create_extension(project: &Project, engine_root: &Path, name: &str) -> Result<PathBuf, String> {
    let crate_name: String = name
        .trim()
        .chars()
        .map(|character| if character.is_ascii_alphanumeric() { character.to_ascii_lowercase() } else { '_' })
        .collect();
    let type_name: String = name.split(|character: char| !character.is_ascii_alphanumeric()).filter(|part| !part.is_empty()).map(|part| {
        let mut characters = part.chars();
        characters.next().map(|first| first.to_ascii_uppercase().to_string() + characters.as_str()).unwrap_or_default()
    }).collect();
    if crate_name.is_empty() || type_name.is_empty() || !crate_name.starts_with(|character: char| character.is_ascii_alphabetic()) {
        return Err(String::from("Extension names must start with a letter"));
    }
    let directory = project.extensions_dir().join(&crate_name);
    if directory.exists() {
        return Err(format!("{} already exists", directory.display()));
    }
    std::fs::create_dir_all(directory.join("src")).map_err(|error| error.to_string())?;
    let manifest = format!(
        "[package]\nname = \"{crate_name}\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n[dependencies]\nshade_core = {{ path = {} }}\n",
        toml_path(&engine_root.join("crates").join("shade_core"))
    );
    let constant = format!("{}_SERVICE", crate_name.to_ascii_uppercase());
    let source = format!(
        r##"use shade_core::extension::ShadeExtension;
use shade_core::instance::classes::{{SERVICE_INSTANCE, no_state_box}};
use shade_core::instance::{{ClassDescriptor, ClassMeta, Instance, ServiceScope}};
use shade_core::mlua::{{Function, Lua}};

pub static {constant}: ClassDescriptor = ClassDescriptor {{
    name: "{type_name}Service",
    superclass: Some(&SERVICE_INSTANCE),
    is_abstract: false,
    meta: ClassMeta::new("🧩").scope(ServiceScope::Both).hidden(),
    properties: &[],
    new_state: no_state_box,
}};

pub struct {type_name}Extension;

impl ShadeExtension for {type_name}Extension {{
    fn name(&self) -> &'static str {{
        "{crate_name}"
    }}

    fn classes(&self) -> Vec<&'static ClassDescriptor> {{
        vec![&{constant}]
    }}

    fn lua_methods(&self, lua: &Lua, class: &'static ClassDescriptor) -> shade_core::mlua::Result<Vec<(&'static str, Function)>> {{
        if !std::ptr::eq(class, &{constant}) {{
            return Ok(Vec::new());
        }}
        let hello = lua.create_function(|_, (_, name): (Instance, String)| Ok(format!("Hello, {{name}}!")))?;
        Ok(vec![("Hello", hello)])
    }}
}}

shade_core::shade_extension!({type_name}Extension);

shade_core::luau_types!(shade_core::typedefs::TypeSection::ClassMembers("{type_name}Service"), 0, r#"
function Hello(self, name: string): string
"#);
"##
    );
    std::fs::write(directory.join("Cargo.toml"), manifest).map_err(|error| error.to_string())?;
    std::fs::write(directory.join("src").join("lib.rs"), source).map_err(|error| error.to_string())?;
    Ok(directory)
}

#[cfg(test)]
mod tests {
    use super::*;
    use shade_core::instance::{Instance, Variant, game};
    use shade_core::layout::{apply_source_paths, execute_moves, plan_script_layout, template_map};

    fn listing(root: &Path) -> Vec<String> {
        let mut entries = Vec::new();
        let mut stack = vec![root.to_path_buf()];
        while let Some(directory) = stack.pop() {
            for entry in std::fs::read_dir(&directory).unwrap().flatten() {
                let path = entry.path();
                let relative = path.strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/");
                if path.is_dir() {
                    entries.push(format!("{relative}/"));
                    stack.push(path);
                } else {
                    entries.push(relative);
                }
            }
        }
        entries.sort();
        entries
    }

    fn add(class: &str, name: &str, parent: &Instance) -> Instance {
        let instance = Instance::new(class).unwrap();
        instance.set_name(name).unwrap();
        instance.set_parent(Some(parent)).unwrap();
        instance
    }

    fn service(tree: &Instance, class: &str, default_path: &str) -> Instance {
        let service = game::get_service(tree, class).unwrap();
        service.set_property("DefaultPath", Variant::String(default_path.to_string())).unwrap();
        service
    }

    #[test]
    fn packages_hold_only_what_the_game_needs() {
        let root = std::env::temp_dir().join(format!("shade-package-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let mut project = Project::create(root.join("Game"), "Game").unwrap();
        project.set_settings(shade_core::project::ProjectSettings { show_splash: false, ..project.settings().clone() }).unwrap();
        let scene = project.load_scene(project.start_scene(), None).unwrap();
        let shared = project.load_shared().unwrap();
        let server = project.load_server().unwrap();
        add("Script", "Hello", &game::get_service(&scene, "Workspace").unwrap());
        add("Script", "Client", &service(&scene, "GameScriptService", "src"));
        add("ModuleScript", "Util", &service(&shared, "GameModuleService", "src/shared"));
        let server_service = service(&server, "ServerScriptService", "src/server");
        add("Script", "Boot", &server_service);
        let secret = add("SyncFolder", "Secret", &server_service);
        secret.set_property("DefaultPath", Variant::String(String::from("scripts/secret"))).unwrap();
        add("Script", "Key", &secret);
        let moves = plan_script_layout(&[(scene.clone(), project.start_scene()), (shared.clone(), project.start_scene()), (server.clone(), project.start_scene())]);
        apply_source_paths(&moves);
        assert!(execute_moves(&project, &moves, &template_map(&moves)).is_empty());
        std::fs::write(project.resolve("src/notes.txt"), "not a script").unwrap();
        shade_core::custom::create_files(project.root(), "Crate").unwrap();
        std::fs::create_dir_all(project.resolve("classes/Loot")).unwrap();
        std::fs::write(project.resolve("classes/Loot/Gem.class"), "class Gem\n").unwrap();
        shade_core::custom::create_enum_file(project.root(), "Grade").unwrap();
        let extension = project.resolve("extensions/radar");
        std::fs::create_dir_all(extension.join("src")).unwrap();
        std::fs::write(extension.join("Cargo.toml"), "[package]\nname = \"radar\"\n").unwrap();
        std::fs::create_dir_all(extension.join("classes/Blip")).unwrap();
        std::fs::write(extension.join("classes/Blip.class"), "class Blip\nmethod Ping()\n").unwrap();
        std::fs::write(extension.join("classes/Blip/unit.luau"), "function class.Ping(self) end").unwrap();
        std::fs::write(extension.join("classes/Blip/icon.svg"), "<svg/>").unwrap();
        std::fs::write(extension.join("classes/Pinging.trait"), "trait Pinging\nmethod Pong()\n").unwrap();
        std::fs::write(extension.join("src/lib.rs"), "").unwrap();
        for (file, contents) in [("icons/blip.png", "png"), ("client/hud.png", "hud"), ("server/table.json", "{}"), ("init.luau", "return 1")] {
            let path = extension.join("assets").join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, contents).unwrap();
        }
        std::fs::create_dir_all(project.resolve("assets/extensions/radar/icons")).unwrap();
        std::fs::write(project.resolve("assets/extensions/radar/icons/blip.png"), "project wins").unwrap();
        std::fs::write(project.resolve("classes/Crate/icon.svg"), "<svg/>").unwrap();
        std::fs::write(project.resolve("classes/Crate/notes.md"), "notes").unwrap();
        project.write_scene(project.start_scene(), &scene).unwrap();
        project.write_shared(&shared).unwrap();
        project.write_server(&server).unwrap();

        let client_files: Vec<String> = pack_files(&project, false).unwrap().into_keys().collect();
        for expected in ["scripts/Main/Workspace/Hello.luau", "src/Client.script.luau", "src/shared/Util.luau", "scenes/Main.shadescene", "shared.shadeshared"] {
            assert!(client_files.iter().any(|file| file == expected), "client pack is missing {expected}: {client_files:?}");
        }
        assert!(!client_files.iter().any(|file| file.starts_with("src/server/") || file.starts_with("scripts/secret/") || file == "src/notes.txt" || file == "server.shadeserver"), "{client_files:?}");
        for server in [false, true] {
            let packed = pack_files(&project, server).unwrap();
            let settings: serde_json::Value = serde_json::from_slice(&packed[PROJECT_FILE]).unwrap();
            assert_eq!(settings["settings"]["show_splash"], serde_json::Value::Bool(false), "server: {server}");
            let classes: Vec<&String> = packed.keys().filter(|file| file.starts_with("classes/")).collect();
            assert_eq!(classes, ["classes/Crate.class", "classes/Crate/unit.luau", "classes/Grade.enum", "classes/Loot/Gem.class"], "server: {server}");
            let shipped: Vec<&String> = packed.keys().filter(|file| file.starts_with("extensions/")).collect();
            assert_eq!(shipped, ["extensions/radar/classes/Blip.class", "extensions/radar/classes/Blip/unit.luau", "extensions/radar/classes/Pinging.trait"], "server: {server}");
            assert!(packed["classes/Crate/unit.luau"].starts_with(shade_core::scripting::BYTECODE_MAGIC));
            let assets: Vec<&String> = packed.keys().filter(|file| file.starts_with("assets/extensions/")).collect();
            let side = if server { "assets/extensions/radar/server/table.json" } else { "assets/extensions/radar/client/hud.png" };
            let mut expected = vec!["assets/extensions/radar/icons/blip.png", "assets/extensions/radar/init.luau", side];
            expected.sort();
            assert_eq!(assets, expected, "server: {server}");
            assert_eq!(packed["assets/extensions/radar/icons/blip.png"], b"project wins");
            assert!(packed["assets/extensions/radar/init.luau"].starts_with(shade_core::scripting::BYTECODE_MAGIC));
        }
        let server_files: Vec<String> = pack_files(&project, true).unwrap().into_keys().collect();
        for expected in ["src/server/Boot.script.luau", "scripts/secret/Key.script.luau", "src/shared/Util.luau", "server.shadeserver", "shared.shadeshared"] {
            assert!(server_files.iter().any(|file| file == expected), "server pack is missing {expected}: {server_files:?}");
        }
        assert!(!server_files.iter().any(|file| file == "src/Client.script.luau" || file.starts_with("scenes/") || file.starts_with("scripts/Main/")), "{server_files:?}");

        let binaries = root.join("binaries");
        std::fs::create_dir_all(&binaries).unwrap();
        for file in ["game", "server", "libshade_game_library.so", "libshade_server_library.so"] {
            std::fs::write(binaries.join(file), file).unwrap();
        }
        let key = shade_core::pack::random_key();
        std::fs::create_dir_all(root.join("native")).unwrap();
        std::fs::write(root.join("native/libradar.so"), "elf").unwrap();
        let runtime = [crate::runtime_files::RuntimeFile { source: root.join("native/libradar.so"), target: String::from("libradar.so") }];
        let data = |folder: &str| vec![format!("{folder}/"), format!("{folder}/data.shadepak"), format!("{folder}/project.shade"), String::from("libradar.so")];
        let host = ["host/", "host/ShadeHost.cs", "host/shade.h", "host/shade_host.mjs", "host/shade_host.py"].map(String::from);
        let cases = [
            (false, BuildMethod::Executable, [vec![String::from("Game")], data("game")].concat()),
            (true, BuildMethod::Executable, [vec![String::from("GameServer")], data("server")].concat()),
            (false, BuildMethod::SharedLibrary, [data("game"), host.to_vec(), vec![String::from("libGame.so")]].concat()),
            (true, BuildMethod::SharedLibrary, [data("server"), host.to_vec(), vec![String::from("libGameServer.so")]].concat()),
        ];
        let job = CompileJob::new(String::from("Game"), root.join("Builds"));
        for (server, method, mut expected) in cases {
            let folder = package(&project, &binaries, Platform::Linux, "Game", server, method, key, &runtime, &job).unwrap();
            expected.sort();
            assert_eq!(listing(&folder), expected, "server: {server}");
            assert!(!staging_folder(&folder).exists(), "the staging folder is moved into place");
        }
        let folder = project.root().join(&project.settings().compile.output_directory).join("Linux").join("Game");
        let before = listing(&folder);
        assert!(job.cancel());
        let cancelled = package(&project, &binaries, Platform::Linux, "Game", false, BuildMethod::Executable, key, &runtime, &job);
        assert_eq!(cancelled, Err(String::from(CANCELLED)));
        assert_eq!(listing(&folder), before, "a cancelled compile leaves the previous build untouched");
        assert!(!staging_folder(&folder).exists(), "a cancelled compile leaves no half-written folder");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[cfg(unix)]
    #[test]
    fn stopping_a_build_kills_its_whole_process_tree() {
        let marker = std::env::temp_dir().join(format!("shade-cancel-{}", std::process::id()));
        let _ = std::fs::remove_file(&marker);
        let script = format!("sleep 30 & echo $! > '{}'; wait", marker.display());
        let mut command = Command::new("sh");
        command.args(["-c", &script]).stdout(Stdio::null()).stderr(Stdio::null());
        isolate(&mut command);
        let mut child = command.spawn().unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        let grandchild = loop {
            if let Some(pid) = std::fs::read_to_string(&marker).ok().and_then(|text| text.trim().parse::<u32>().ok()) {
                break pid;
            }
            assert!(Instant::now() < deadline, "the shell never started its child");
            std::thread::sleep(POLL);
        };
        let started = Instant::now();
        let status = stop_tree(&mut child).unwrap();
        assert!(!status.success());
        assert!(started.elapsed() < GRACE + Duration::from_secs(2));
        let deadline = Instant::now() + Duration::from_secs(5);
        while std::path::Path::new(&format!("/proc/{grandchild}")).exists() && std::fs::read_to_string(format!("/proc/{grandchild}/stat")).is_ok_and(|stat| !stat.contains(") Z ")) {
            assert!(Instant::now() < deadline, "the grandchild {grandchild} outlived the cancel");
            std::thread::sleep(POLL);
        }
        let _ = std::fs::remove_file(&marker);
    }

    #[test]
    fn cancelling_a_finished_job_does_nothing() {
        let job = CompileJob::new(String::from("Game"), PathBuf::from("Builds"));
        job.update(|status| status.phase = CompilePhase::Finished);
        assert!(!job.cancel());
        assert!(!job.is_cancelled());
        let running = CompileJob::new(String::from("Game"), PathBuf::from("Builds"));
        assert!(running.cancel());
        assert_eq!(running.check(), Err(String::from(CANCELLED)));
    }

    #[test]
    fn build_cache_is_cleared_when_the_shade_version_changes() {
        let root = std::env::temp_dir().join(format!("shade-cache-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let cache = root.join("target").join("shade-build");
        assert_eq!(clear_stale_cache(&cache, "0.2.4", true), CacheState::Current);
        assert_eq!(std::fs::read_to_string(cache.join(CACHE_STAMP)).unwrap().trim(), "0.2.4");
        std::fs::create_dir_all(cache.join("debug").join("deps")).unwrap();
        std::fs::write(cache.join("debug").join("deps").join("libbevy.rlib"), vec![0u8; 4096]).unwrap();
        assert_eq!(clear_stale_cache(&cache, "0.2.4", true), CacheState::Current);
        assert!(cache.join("debug").join("deps").join("libbevy.rlib").is_file());
        assert_eq!(clear_stale_cache(&cache, "0.2.5", false), CacheState::Busy);
        assert!(cache.join("debug").join("deps").join("libbevy.rlib").is_file());
        assert_eq!(std::fs::read_to_string(cache.join(CACHE_STAMP)).unwrap().trim(), "0.2.4");
        match clear_stale_cache(&cache, "0.2.5", true) {
            CacheState::Cleared { previous, bytes } => {
                assert_eq!(previous.as_deref(), Some("0.2.4"));
                assert!(bytes >= 4096);
            }
            other => panic!("expected a cleared cache, got {other:?}"),
        }
        assert!(!cache.join("debug").exists());
        assert_eq!(std::fs::read_to_string(cache.join(CACHE_STAMP)).unwrap().trim(), "0.2.5");
        std::fs::remove_file(cache.join(CACHE_STAMP)).unwrap();
        std::fs::create_dir_all(cache.join("release")).unwrap();
        match clear_stale_cache(&cache, "0.2.5", true) {
            CacheState::Cleared { previous, .. } => assert_eq!(previous, None),
            other => panic!("expected a cleared cache, got {other:?}"),
        }
        assert!(!cache.join("release").exists());
        std::fs::write(root.join("Cargo.toml"), "[workspace]\nmembers = []\n\n[workspace.package]\nedition = \"2024\"\nversion = \"9.8.7\"\n\n[package]\nversion = \"1.0.0\"\n").unwrap();
        assert_eq!(engine_version(&root), "9.8.7");
        std::fs::write(root.join("Cargo.toml"), "[package]\nversion = \"1.0.0\"\n").unwrap();
        assert_eq!(engine_version(&root), env!("CARGO_PKG_VERSION"));
        assert_eq!(size_label(3 * 1024 * 1024 * 1024 / 2), "1.5 GB");
        assert_eq!(size_label(200 * 1024 * 1024), "200 MB");
        let _ = std::fs::remove_dir_all(&root);
    }
}
