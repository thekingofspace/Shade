use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crossbeam_channel::Sender;
use shade_core::environment::{Environment, EnvironmentKey, EnvironmentScope, KEY_DIRECTORY, KEY_FILE};
use shade_core::layout::{CUSTOM_FOLDER, SERVER_FOLDER, sanitize, sync_containers};
use shade_core::net::NetworkRole;
use shade_core::output::{OutputLevel, OutputLocation, OutputSink};
use shade_core::pack::{MetaError, MetaSource, PackBuild, PackReport, PackSource, PakGroups};
use shade_core::project::{
    ASSETS_DIR, BuildMethod, CUSTOM_FILE, PROJECT_FILE, Project, SCENES_DIR, SCRIPTS_DIR, SERVER_FILE, SHARED_FILE, compile_tree_file,
};

use crate::state::StudioEvent;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Platform {
    Windows,
    Linux,
}

impl Platform {
    pub const ALL: [Platform; 2] = [Platform::Windows, Platform::Linux];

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
pub const PACK_SECRET_FILE: &str = "pack-key.txt";
pub const PACK_SECRET_VARIABLE: &str = "SHADE_PACK_KEY";
pub const LAYOUT_DIRECTORY: &str = "pak-layout";
const PACK_SECRET_SALT: &[u8] = b"shade-pack-key-v1";
const PACK_SECRET_MEMORY_KIB: u32 = 64 * 1024;
const PACK_SECRET_PASSES: u32 = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeySource {
    Variable,
    Setting,
    Random,
}

impl KeySource {
    fn describe(self) -> &'static str {
        match self {
            Self::Variable => "the SHADE_PACK_KEY environment variable",
            Self::Setting => "the encryption key in Settings > Compile",
            Self::Random => "the project's random key in .shade/pack.key",
        }
    }
}

pub fn pack_secret_path(root: &Path) -> PathBuf {
    root.join(KEY_DIRECTORY).join(PACK_SECRET_FILE)
}

pub fn read_pack_secret(root: &Path) -> String {
    std::fs::read_to_string(pack_secret_path(root)).map(|text| text.trim().to_string()).unwrap_or_default()
}

pub fn save_pack_secret(root: &Path, secret: &str) -> Result<(), String> {
    let path = pack_secret_path(root);
    let secret = secret.trim();
    if secret.is_empty() {
        return match std::fs::remove_file(&path) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(format!("Could not remove {}: {error}", path.display())),
            _ => Ok(()),
        };
    }
    std::fs::create_dir_all(root.join(KEY_DIRECTORY)).map_err(|error| error.to_string())?;
    shade_core::project::write_atomic(&path, secret.as_bytes()).map_err(|error| format!("Could not save {}: {error}", path.display()))?;
    shade_core::environment::ensure_ignored(root).map_err(|error| format!("Could not update .gitignore: {error}"))
}

pub fn pack_secret_variable() -> Option<String> {
    std::env::var(PACK_SECRET_VARIABLE).ok().map(|value| value.trim().to_string()).filter(|value| !value.is_empty())
}

pub fn derive_pack_key(secret: &str) -> Result<[u8; 32], String> {
    let params = argon2::Params::new(PACK_SECRET_MEMORY_KIB, PACK_SECRET_PASSES, 1, Some(32)).map_err(|error| error.to_string())?;
    let mut key = [0u8; 32];
    argon2::Argon2::new(argon2::Algorithm::Argon2id, argon2::Version::V0x13, params)
        .hash_password_into(secret.trim().as_bytes(), PACK_SECRET_SALT, &mut key)
        .map_err(|error| format!("Could not derive the encryption key: {error}"))?;
    Ok(key)
}

fn pack_key(project: &Project) -> Result<([u8; 32], KeySource), String> {
    if let Some(secret) = pack_secret_variable() {
        return Ok((derive_pack_key(&secret)?, KeySource::Variable));
    }
    let secret = read_pack_secret(project.root());
    if !secret.is_empty() {
        return Ok((derive_pack_key(&secret)?, KeySource::Setting));
    }
    let path = project.root().join(KEY_DIRECTORY).join(PACK_KEY_FILE);
    if let Ok(text) = std::fs::read_to_string(&path)
        && let Ok(bytes) = hex::decode(text.trim())
        && let Ok(key) = <[u8; 32]>::try_from(bytes.as_slice())
    {
        return Ok((key, KeySource::Random));
    }
    let key = shade_core::pack::random_key();
    std::fs::create_dir_all(project.root().join(KEY_DIRECTORY)).map_err(|error| error.to_string())?;
    std::fs::write(&path, hex::encode(key)).map_err(|error| error.to_string())?;
    Ok((key, KeySource::Random))
}

pub fn layout_cache(project: &Project, server: bool) -> PathBuf {
    project.root().join(KEY_DIRECTORY).join(LAYOUT_DIRECTORY).join(if server { "server.shadecache" } else { "game.shadecache" })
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

type PackFiles = std::collections::BTreeMap<String, PackSource>;

fn collect_scripts(root: &Path, prefix: &str, skip: &dyn Fn(&Path) -> bool, loading: &LoadingSources, files: &mut PackFiles) -> Result<(), String> {
    let mut collected = PackFiles::new();
    collect_tree(root, prefix, skip, &mut collected)?;
    for (key, packed) in collected {
        let script = loading.scripts.contains(&key);
        if !script && !loading.modules.contains(&key) {
            files.insert(key, packed);
            continue;
        }
        let path = project_file(root, prefix, &key);
        if script {
            let source = std::fs::read(&path).map_err(|error| format!("{key}: {error}"))?;
            files.insert(key.clone(), PackSource::Bytes(shade_core::scripting::compile_bytecode_with(&source, true).map_err(|error| format!("{key}: {error}"))?));
        } else {
            files.insert(key.clone(), packed);
        }
        files.insert(format!("{key}{}", shade_core::scripting::SOURCE_SUFFIX), PackSource::File(path));
    }
    Ok(())
}

fn project_file(root: &Path, prefix: &str, key: &str) -> PathBuf {
    let relative = key.strip_prefix(prefix).unwrap_or(key).trim_start_matches('/');
    relative.split('/').fold(root.to_path_buf(), |path, part| path.join(part))
}

fn collect_tree(root: &Path, prefix: &str, skip: &dyn Fn(&Path) -> bool, files: &mut PackFiles) -> Result<(), String> {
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
        let packed = if path.extension().and_then(|extension| extension.to_str()) == Some("luau") {
            let source = std::fs::read(&path).map_err(|error| format!("{}: {error}", path.display()))?;
            PackSource::Bytes(shade_core::scripting::compile_bytecode(&source).map_err(|error| format!("{key}: {error}"))?)
        } else {
            PackSource::File(path)
        };
        files.insert(key, packed);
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

fn compiled_custom_tree(source: &Path, server: bool) -> Result<Option<Vec<u8>>, String> {
    let bytes = std::fs::read(source).map_err(|error| format!("{}: {error}", source.display()))?;
    shade_core::project::compile_custom_tree_file(&bytes, server).map_err(|error| format!("{}: {error}", source.display()))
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
) -> Result<(PathBuf, PackReport), String> {
    let settings = &project.settings().compile;
    let builds = project.root().join(&settings.output_directory);
    let folder_name = if server { format!("{game_name}Server") } else { game_name.to_string() };
    let folder = builds.join(platform.name()).join(&folder_name);
    let staging = staging_folder(&folder);
    if staging.exists() {
        std::fs::remove_dir_all(&staging).map_err(|error| format!("Could not clear {}: {error}", staging.display()))?;
    }
    let data_folder = data_folder(server);
    let reuse: Vec<PathBuf> = std::iter::once(folder.join(data_folder))
        .chain(Platform::ALL.into_iter().filter(|other| *other != platform).map(|other| builds.join(other.name()).join(&folder_name).join(data_folder)))
        .filter(|data| data.join(shade_core::pack::PAK_DIRECTORY).is_dir())
        .collect();
    let filled = fill_package(project, binaries, platform, &folder_name, &staging, server, method, key, runtime, &reuse, job);
    let published = filled.and_then(|report| job.check().and_then(|_| publish_staged(&staging, &folder)).map(|_| report));
    if published.is_err() {
        let _ = std::fs::remove_dir_all(&staging);
    }
    published.map(|report| (folder, report))
}

fn data_folder(server: bool) -> &'static str {
    if server { "server" } else { "game" }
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
    reuse: &[PathBuf],
    job: &CompileJob,
) -> Result<PackReport, String> {
    let settings = &project.settings().compile;
    let folder_name = folder_name.to_string();
    let data_folder = data_folder(server);
    let binary = data_folder;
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
    let groups = pak_groups(project, server).map_err(|errors| errors.iter().map(ToString::to_string).collect::<Vec<_>>().join("\n"))?;
    let cache = layout_cache(project, server);
    let build = PackBuild { data: &data, key, cache: Some(&cache), reuse, groups: &groups };
    shade_core::pack::build_packs(&build, &files, &|| job.is_cancelled()).map_err(|error| {
        if job.is_cancelled() { CANCELLED.to_string() } else { format!("Could not write the game data: {error}") }
    })
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Reach {
    Client,
    Server,
    Both,
}

fn custom_reach(service: &shade_core::instance::Instance) -> Option<Reach> {
    let reach = service.is_service().then(|| service.class().meta.scope.custom_reach()).flatten()?;
    Some(match reach {
        shade_core::instance::CustomReach::Client => Reach::Client,
        shade_core::instance::CustomReach::Server => Reach::Server,
        shade_core::instance::CustomReach::Both => Reach::Both,
    })
}

fn default_paths(project: &Project, custom: &shade_core::instance::Instance) -> Result<Vec<(String, Reach)>, String> {
    let mut found = Vec::new();
    let mut add = |tree: &shade_core::instance::Instance, fallback: Option<Reach>| {
        for (container, base) in sync_containers(tree) {
            let service = std::iter::once(container.clone()).chain(container.ancestors()).find(|instance| instance.is_service());
            let reach = match service.as_ref().map(|service| service.class_name()) {
                Some("ServerScriptService") => Some(Reach::Server),
                Some("LoadingService") => Some(Reach::Client),
                _ => service.as_ref().and_then(custom_reach).or(fallback),
            };
            if let Some(reach) = reach {
                found.push((base, reach));
            }
        }
    };
    add(&project.load_shared().map_err(|error| format!("{SHARED_FILE}: {error}"))?, Some(Reach::Both));
    add(&project.load_server().map_err(|error| format!("{SERVER_FILE}: {error}"))?, Some(Reach::Server));
    add(custom, None);
    for scene in project.scene_names() {
        add(&project.load_scene(&scene, None).map_err(|error| format!("{scene}: {error}"))?, Some(Reach::Client));
    }
    Ok(found)
}

fn pack_files(project: &Project, server: bool) -> Result<PackFiles, String> {
    let mut files = PackFiles::new();
    files.insert(PROJECT_FILE.to_string(), PackSource::File(project.file_path()));
    if project.shared_path().exists() {
        let shared = if server { compiled_tree(&project.shared_path())? } else { compiled_client_tree(&project.shared_path())? };
        files.insert(SHARED_FILE.to_string(), PackSource::Bytes(shared));
    }
    if project.custom_path().exists()
        && let Some(custom) = compiled_custom_tree(&project.custom_path(), server)?
    {
        files.insert(CUSTOM_FILE.to_string(), PackSource::Bytes(custom));
    }
    collect_tree(&project.assets_dir(), ASSETS_DIR, &|_| false, &mut files)?;
    let scripts = project.scripts_dir();
    let server_scripts = scripts.join(SERVER_FOLDER);
    let custom_scripts = scripts.join(CUSTOM_FOLDER);
    let loading = if server { LoadingSources::default() } else { LoadingSources::read(project) };
    let wanted = |reach: Reach| reach == Reach::Both || reach == if server { Reach::Server } else { Reach::Client };
    let custom = project.load_custom().map_err(|error| format!("{CUSTOM_FILE}: {error}"))?;
    let custom_folders: Vec<(String, bool)> = custom.children().iter().map(|service| (sanitize(&service.name()), custom_reach(service).is_some_and(wanted))).collect();
    let custom_folder = |path: &Path, reached: bool| path.file_name().is_some_and(|name| custom_folders.iter().any(|(folder, reach)| *reach == reached && name == folder.as_str()));
    let paths = default_paths(project, &custom)?;
    let own: std::collections::BTreeSet<&str> = paths.iter().filter(|(_, reach)| wanted(*reach)).map(|(base, _)| base.as_str()).collect();
    let foreign: Vec<PathBuf> = paths.iter().filter(|(base, reach)| !wanted(*reach) && !own.contains(base.as_str())).map(|(base, _)| project.resolve(base)).collect();
    let foreign_custom = |path: &Path| path.parent() == Some(custom_scripts.as_path()) && if server { !custom_folder(path, true) } else { custom_folder(path, false) && !custom_folder(path, true) };
    let excluded = |path: &Path| foreign.iter().any(|foreign| foreign == path) || (!server && path == server_scripts) || foreign_custom(path);
    if server {
        if project.server_path().exists() {
            files.insert(SERVER_FILE.to_string(), PackSource::Bytes(compiled_tree(&project.server_path())?));
        }
        collect_scripts(
            &scripts,
            SCRIPTS_DIR,
            &|path| {
                excluded(path)
                    || (path.parent() == Some(scripts.as_path()) && path.is_dir() && path != server_scripts && path.file_name().is_some_and(|name| name != "Shared" && name != CUSTOM_FOLDER))
            },
            &loading,
            &mut files,
        )?;
    } else {
        for scene in project.scene_names() {
            let name = format!("{SCENES_DIR}/{scene}.{}", shade_core::project::SCENE_EXTENSION);
            files.insert(name, PackSource::Bytes(compiled_client_tree(&project.scene_path(&scene))?));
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
        let mut shipped = PackFiles::new();
        collect_tree(&directory, &prefix, &|path| path == other, &mut shipped)?;
        for (key, packed) in shipped {
            files.entry(key).or_insert(packed);
        }
    }
    if !server {
        files.retain(|key, _| !shade_core::layout::is_server_only_file(key));
    }
    Ok(files)
}

pub const CLIENT_ASSETS: &str = "client";
pub const SERVER_ASSETS: &str = "server";

pub fn pak_groups(project: &Project, server: bool) -> Result<PakGroups, Vec<MetaError>> {
    let assets = project.assets_dir();
    let mut found = shade_core::pack::find_meta_files(&assets, ASSETS_DIR, &|_| false);
    let known: std::collections::HashSet<String> = found.iter().map(|(folder, _)| folder.clone()).collect();
    for (name, directory) in shade_core::vfs::extension_asset_crates(&assets) {
        let prefix = format!("{ASSETS_DIR}/{}/{name}", shade_core::project::EXTENSIONS_DIR);
        let other = directory.join(if server { CLIENT_ASSETS } else { SERVER_ASSETS });
        let shipped = shade_core::pack::find_meta_files(&directory, &prefix, &|path| path == other);
        found.extend(shipped.into_iter().filter(|(folder, _)| !known.contains(folder)));
    }
    let mut sources = Vec::new();
    let mut errors = Vec::new();
    for (folder, file) in found {
        let shown = project.relative_path(&file).unwrap_or_else(|| file.display().to_string());
        match std::fs::read_to_string(&file) {
            Ok(text) => sources.push(MetaSource { folder, file, shown, text }),
            Err(error) => errors.push(MetaError { file, shown, line: 1, message: format!("could not read the .meta file: {error}") }),
        }
    }
    if !errors.is_empty() {
        return Err(errors);
    }
    PakGroups::resolve(sources)
}

fn check_pak_groups(project: &Project, roles: &[(bool, BuildMethod)], log: &OutputSink) -> Result<(), String> {
    let mut errors: Vec<MetaError> = Vec::new();
    for (server, _) in roles {
        for error in pak_groups(project, *server).err().unwrap_or_default() {
            if !errors.contains(&error) {
                errors.push(error);
            }
        }
    }
    if errors.is_empty() {
        return Ok(());
    }
    for error in &errors {
        log.write(OutputLevel::Error, error.to_string(), false, Some(OutputLocation::new(&error.shown, error.line, Some(&error.shown))));
    }
    Err(format!("{} .meta file error(s); see the Output", errors.len()))
}

fn is_class_file(path: &Path) -> bool {
    path.extension().is_some_and(|extension| {
        extension == shade_core::custom::CLASS_EXTENSION || extension == shade_core::custom::ENUM_EXTENSION || extension == shade_core::custom::TRAIT_EXTENSION || extension == shade_core::custom::GLOBAL_EXTENSION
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
    check_pak_groups(project, &roles, log)?;
    let (key, key_source) = pack_key(project)?;
    log.info(format!("Encrypting the game data with {}", key_source.describe()));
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
            let (folder, report) = package(project, &binaries, platform, &game_name, *server, *method, key, &runtime, job)?;
            let fresh = if report.fresh_layout { "; no layout cache, so the paks were laid out from scratch" } else { "" };
            log.info(format!("{} {role} data: {report}{fresh}", platform.name()));
            folders.push(folder);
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

    fn bytes(source: &PackSource) -> Vec<u8> {
        source.read().unwrap().into_owned()
    }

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
    fn custom_tree_is_packed_for_the_runtimes_it_reaches() {
        let _classes = crate::class_sync::CUSTOM_CLASSES.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        crate::class_sync::install_classes(&[
            ("PackPlayers", "class PackPlayers\nservice custom\n"),
            ("PackLedger", "class PackLedger\nservice custom server\n"),
            ("PackHud", "class PackHud\nservice custom client\n"),
        ]);
        let root = std::env::temp_dir().join(format!("shade-custom-pack-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let project = Project::create(root.join("Game"), "Game").unwrap();
        for server in [false, true] {
            assert!(!pack_files(&project, server).unwrap().contains_key(CUSTOM_FILE), "no custom file, nothing packed");
        }
        let custom = project.load_custom().unwrap();
        add("ModuleScript", "Roster", &game::get_service(&custom, "PackPlayers").unwrap());
        add("ServerScript", "Tick", &game::get_service(&custom, "PackPlayers").unwrap());
        add("ModuleScript", "Secrets", &game::get_service(&custom, "PackLedger").unwrap());
        add("ModuleScript", "Layout", &game::get_service(&custom, "PackHud").unwrap());
        project.create_scene("Custom").unwrap();
        let scene = project.load_scene("Custom", None).unwrap();
        add("Script", "Intro", &game::get_service(&scene, "GameScriptService").unwrap());
        let moves = plan_script_layout(&[(custom.clone(), project.start_scene()), (scene.clone(), "Custom")]);
        apply_source_paths(&moves);
        assert!(execute_moves(&project, &moves, &template_map(&moves)).is_empty());
        project.write_custom(&custom).unwrap();
        project.write_scene("Custom", &scene).unwrap();

        let client = pack_files(&project, false).unwrap();
        let server = pack_files(&project, true).unwrap();
        let scripts = |packed: &PackFiles| packed.keys().filter(|file| file.starts_with("scripts/Custom/")).cloned().collect::<Vec<_>>();
        assert_eq!(scripts(&client), ["scripts/Custom/Intro.luau", "scripts/Custom/PackHud/Layout.luau", "scripts/Custom/PackPlayers/Roster.luau"], "a scene named Custom keeps its scripts");
        assert_eq!(scripts(&server), ["scripts/Custom/PackLedger/Secrets.luau", "scripts/Custom/PackPlayers/Roster.luau", "scripts/Custom/PackPlayers/Tick.Server.luau"]);
        for (packed, expected, tick) in [(&client, ["PackHud", "PackPlayers"], false), (&server, ["PackLedger", "PackPlayers"], true)] {
            let bytes = bytes(&packed[CUSTOM_FILE]);
            assert!(shade_core::binary::is_binary(&bytes));
            let tree = shade_core::project::parse_tree_file(&bytes).unwrap();
            let mut classes: Vec<&str> = tree.children.iter().map(|child| child.class.as_str()).collect();
            classes.sort();
            assert_eq!(classes, expected);
            let players = tree.children.iter().find(|child| child.class == "PackPlayers").unwrap();
            assert_eq!(players.children.iter().any(|child| child.name == "Tick"), tick);
        }
        let _ = std::fs::remove_dir_all(&root);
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
        shade_core::custom::create_global_files(project.root(), "Settings").unwrap();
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
            let settings: serde_json::Value = serde_json::from_slice(&bytes(&packed[PROJECT_FILE])).unwrap();
            assert_eq!(settings["settings"]["show_splash"], serde_json::Value::Bool(false), "server: {server}");
            let classes: Vec<&String> = packed.keys().filter(|file| file.starts_with("classes/")).collect();
            assert_eq!(classes, ["classes/Crate.class", "classes/Crate/unit.luau", "classes/Grade.enum", "classes/Loot/Gem.class", "classes/Settings.global", "classes/Settings/unit.luau"], "server: {server}");
            assert!(bytes(&packed["classes/Settings/unit.luau"]).starts_with(shade_core::scripting::BYTECODE_MAGIC));
            let shipped: Vec<&String> = packed.keys().filter(|file| file.starts_with("extensions/")).collect();
            assert_eq!(shipped, ["extensions/radar/classes/Blip.class", "extensions/radar/classes/Blip/unit.luau", "extensions/radar/classes/Pinging.trait"], "server: {server}");
            assert!(bytes(&packed["classes/Crate/unit.luau"]).starts_with(shade_core::scripting::BYTECODE_MAGIC));
            let assets: Vec<&String> = packed.keys().filter(|file| file.starts_with("assets/extensions/")).collect();
            let side = if server { "assets/extensions/radar/server/table.json" } else { "assets/extensions/radar/client/hud.png" };
            let mut expected = vec!["assets/extensions/radar/icons/blip.png", "assets/extensions/radar/init.luau", side];
            expected.sort();
            assert_eq!(assets, expected, "server: {server}");
            assert_eq!(bytes(&packed["assets/extensions/radar/icons/blip.png"]), b"project wins");
            assert!(bytes(&packed["assets/extensions/radar/init.luau"]).starts_with(shade_core::scripting::BYTECODE_MAGIC));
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
        let data = |folder: &str| {
            ["/", "/data.shadepak", "/paks/", "/paks/0001.shadepak", "/paks/0002.shadepak", "/project.shade"].map(|file| format!("{folder}{file}")).into_iter().chain([String::from("libradar.so")]).collect::<Vec<_>>()
        };
        let host = ["host/", "host/ShadeHost.cs", "host/shade.h", "host/shade_host.mjs", "host/shade_host.py"].map(String::from);
        let cases = [
            (false, BuildMethod::Executable, [vec![String::from("Game")], data("game")].concat()),
            (true, BuildMethod::Executable, [vec![String::from("GameServer")], data("server")].concat()),
            (false, BuildMethod::SharedLibrary, [data("game"), host.to_vec(), vec![String::from("libGame.so")]].concat()),
            (true, BuildMethod::SharedLibrary, [data("server"), host.to_vec(), vec![String::from("libGameServer.so")]].concat()),
        ];
        let job = CompileJob::new(String::from("Game"), root.join("Builds"));
        for (server, method, mut expected) in cases {
            let (folder, _) = package(&project, &binaries, Platform::Linux, "Game", server, method, key, &runtime, &job).unwrap();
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

    fn noise(seed: u64, size: usize) -> Vec<u8> {
        let mut state = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
        (0..size)
            .map(|_| {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                state as u8
            })
            .collect()
    }

    fn game_data(folder: &Path) -> std::collections::BTreeMap<String, (Vec<u8>, u64)> {
        let data = folder.join("game");
        let mut files = std::collections::BTreeMap::new();
        for name in listing(&data).into_iter().filter(|name| name == shade_core::pack::PACK_FILE || (name.starts_with("paks/") && !name.ends_with('/'))) {
            let path = data.join(&name);
            #[cfg(unix)]
            let inode = std::os::unix::fs::MetadataExt::ino(&std::fs::metadata(&path).unwrap());
            #[cfg(not(unix))]
            let inode = 0;
            files.insert(name, (std::fs::read(&path).unwrap(), inode));
        }
        files
    }

    fn differing(before: &std::collections::BTreeMap<String, (Vec<u8>, u64)>, after: &std::collections::BTreeMap<String, (Vec<u8>, u64)>) -> Vec<String> {
        let names: std::collections::BTreeSet<String> = before.keys().chain(after.keys()).filter(|name| before.get(*name).map(|file| &file.0) != after.get(*name).map(|file| &file.0)).cloned().collect();
        names.into_iter().collect()
    }

    fn shared_inodes(before: &std::collections::BTreeMap<String, (Vec<u8>, u64)>, after: &std::collections::BTreeMap<String, (Vec<u8>, u64)>) -> Vec<String> {
        before.iter().filter(|(name, file)| cfg!(unix) && after.get(*name).is_some_and(|other| other.1 == file.1)).map(|(name, _)| name.clone()).collect()
    }

    #[test]
    fn meta_files_make_named_pak_groups_and_are_never_packed() {
        let root = std::env::temp_dir().join(format!("shade-pak-groups-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let mut project = Project::create(root.join("Game"), "Game").unwrap();
        project.set_settings(shade_core::project::ProjectSettings { show_splash: false, ..project.settings().clone() }).unwrap();
        for (file, contents) in [
            ("assets/dlc/forest/.meta", String::from(r#"{"name": "forest_dlc", "required": false}"#)),
            ("assets/dlc/forest/forest.json", String::from("{}")),
            ("assets/dlc/forest/trees/oak.png", String::from("oak")),
            ("assets/levels/one/.meta", String::new()),
            ("assets/levels/one/map.json", String::from("[]")),
            ("assets/ui/icon.png", String::from("icon")),
        ] {
            let path = project.resolve(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, contents).unwrap();
        }
        let extension = project.resolve("extensions/radar");
        std::fs::create_dir_all(extension.join("src")).unwrap();
        std::fs::write(extension.join("Cargo.toml"), "[package]\nname = \"radar\"\n").unwrap();
        for (file, contents) in [("server/.meta", r#"{"name": "radar-server"}"#), ("server/table.json", "{}"), ("icons/.meta", r#"{"name": "radar-icons"}"#), ("icons/blip.png", "blip")] {
            let path = extension.join("assets").join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, contents).unwrap();
        }
        for server in [false, true] {
            let files = pack_files(&project, server).unwrap();
            assert!(files.keys().all(|key| !key.ends_with(shade_core::pack::META_FILE)), "{:?}", files.keys().collect::<Vec<_>>());
            let groups = pak_groups(&project, server).unwrap();
            let mut names: Vec<(String, bool)> = groups.groups().map(|group| (group.name.clone(), group.required)).collect();
            names.sort();
            let side = if server { "radar-server" } else { "radar-icons" };
            let mut expected = vec![(String::from("assets-levels-one"), true), (String::from("forest_dlc"), false), (String::from("radar-icons"), true)];
            if server {
                expected.push((String::from(side), true));
            }
            assert_eq!(names, expected, "server: {server}");
        }
        let binaries = root.join("binaries");
        std::fs::create_dir_all(&binaries).unwrap();
        std::fs::write(binaries.join("game"), "game").unwrap();
        let job = CompileJob::new(String::from("Game"), root.join("Builds"));
        let (folder, report) = package(&project, &binaries, Platform::Linux, "Game", false, BuildMethod::Executable, shade_core::pack::random_key(), &[], &job).unwrap();
        let paks: Vec<String> = listing(&folder.join("game").join("paks"));
        assert_eq!(paks, ["0004.shadepak", "0005.shadepak", "assets-levels-one.shadepak", "forest_dlc.shadepak", "radar-icons.shadepak"]);
        assert_eq!(report.paks, 5);

        std::fs::write(project.resolve("assets/dlc/forest/.meta"), "{\n  \"name\": \"forest_dlc\",\n  \"requred\": false\n}").unwrap();
        std::fs::create_dir_all(project.resolve("assets/more")).unwrap();
        std::fs::write(project.resolve("assets/more/.meta"), r#"{"name": "Forest_DLC"}"#).unwrap();
        let errors = pak_groups(&project, false).unwrap_err();
        let places: Vec<(&str, u32)> = errors.iter().map(|error| (error.shown.as_str(), error.line)).collect();
        assert_eq!(places, [("assets/dlc/forest/.meta", 3)]);
        std::fs::write(project.resolve("assets/dlc/forest/.meta"), r#"{"name": "forest_dlc"}"#).unwrap();
        let errors = pak_groups(&project, false).unwrap_err();
        assert_eq!(errors.iter().map(ToString::to_string).collect::<Vec<_>>(), [
            "assets/more/.meta:1: pak name \"Forest_DLC\" is already used by assets/dlc/forest/.meta; give one of the folders its own \"name\""
        ]);
        let log = OutputSink::compact();
        let roles = [(false, BuildMethod::Executable), (true, BuildMethod::Executable)];
        assert_eq!(check_pak_groups(&project, &roles, &log), Err(String::from("1 .meta file error(s); see the Output")));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn repackaging_rewrites_only_the_paks_that_changed() {
        let root = std::env::temp_dir().join(format!("shade-repack-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let mut project = Project::create(root.join("Game"), "Game").unwrap();
        project.set_settings(shade_core::project::ProjectSettings { show_splash: false, ..project.settings().clone() }).unwrap();
        let scene = project.load_scene(project.start_scene(), None).unwrap();
        add("Script", "Hello", &game::get_service(&scene, "Workspace").unwrap());
        let moves = plan_script_layout(&[(scene.clone(), project.start_scene())]);
        apply_source_paths(&moves);
        assert!(execute_moves(&project, &moves, &template_map(&moves)).is_empty());
        project.write_scene(project.start_scene(), &scene).unwrap();
        std::fs::create_dir_all(project.resolve("assets/ui")).unwrap();
        std::fs::create_dir_all(project.resolve("assets/textures")).unwrap();
        for index in 0..40u64 {
            std::fs::write(project.resolve(&format!("assets/ui/icon_{index:02}.png")), noise(index, 250 * 1024)).unwrap();
        }
        std::fs::write(project.resolve("assets/textures/rock.png"), noise(99, 1024 * 1024)).unwrap();

        for server in [false, true] {
            let first = pack_files(&project, server).unwrap();
            let second = pack_files(&project, server).unwrap();
            assert_eq!(first.keys().collect::<Vec<_>>(), second.keys().collect::<Vec<_>>());
            for (path, source) in &first {
                assert_eq!(bytes(source), bytes(&second[path]), "{path} compiles to the same bytes every time (server: {server})");
            }
        }

        let binaries = root.join("binaries");
        std::fs::create_dir_all(&binaries).unwrap();
        for file in ["game", "game.exe"] {
            std::fs::write(binaries.join(file), file).unwrap();
        }
        let key = shade_core::pack::random_key();
        let job = CompileJob::new(String::from("Game"), root.join("Builds"));
        let linux = |job: &CompileJob| package(&project, &binaries, Platform::Linux, "Game", false, BuildMethod::Executable, key, &[], job).unwrap();
        let (folder, report) = linux(&job);
        assert!(report.fresh_layout);
        assert_eq!((report.paks, report.written, report.reused), (4, 4, 0));
        assert!(layout_cache(&project, false).is_file());
        let original = game_data(&folder);
        let paks: Vec<String> = (1..=4).map(|id| format!("paks/{}", shade_core::pack::pak_file_name(id, None))).collect();
        assert_eq!(original.keys().cloned().collect::<Vec<_>>(), [vec![String::from(shade_core::pack::PACK_FILE)], paks.clone()].concat());

        let (folder, report) = linux(&job);
        assert_eq!((report.written, report.reused, report.fresh_layout), (0, 4, false));
        let unchanged = game_data(&folder);
        assert!(differing(&original, &unchanged).is_empty(), "an unchanged project packs to identical bytes");
        if cfg!(unix) {
            assert_eq!(shared_inodes(&original, &unchanged), paks, "clean paks are hard-linked from the previous build");
        }

        std::fs::write(project.resolve("assets/ui/icon_05.png"), noise(1005, 250 * 1024)).unwrap();
        let (folder, report) = linux(&job);
        assert_eq!((report.written, report.reused), (1, 3));
        let changed = game_data(&folder);
        assert_eq!(differing(&unchanged, &changed), [shade_core::pack::PACK_FILE, "paks/0002.shadepak"]);
        if cfg!(unix) {
            assert_eq!(shared_inodes(&unchanged, &changed), ["paks/0001.shadepak", "paks/0003.shadepak", "paks/0004.shadepak"]);
        }

        let (windows, report) = package(&project, &binaries, Platform::Windows, "Game", false, BuildMethod::Executable, key, &[], &job).unwrap();
        assert_eq!((report.written, report.reused), (0, 4), "the Windows build reuses the paks the Linux build just wrote");
        let mirrored = game_data(&windows);
        assert!(differing(&changed, &mirrored).is_empty());
        assert!(windows.join("Game.exe").is_file());
        if cfg!(unix) {
            assert_eq!(shared_inodes(&changed, &mirrored), paks);
        }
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
