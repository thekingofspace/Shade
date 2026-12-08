use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use bevy_egui::egui;
use crossbeam_channel::Sender;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use shade_core::environment::KEY_DIRECTORY;
use shade_core::output::{OutputLevel, OutputLocation, OutputSink};
use shade_core::project::Project;

use crate::compile::{self, Platform};
use crate::state::StudioEvent;
use crate::ui::StudioContext;

pub const STUDIO_DIR: &str = "studio";
pub const RUN_DIR: &str = "run";
const BUILD_RECORD: &str = "build.json";
const PACKAGE: &str = "shade_studio_project";
const WATCH_INTERVAL: f32 = 2.0;
const DEBOUNCE: Duration = Duration::from_millis(1500);
const PROGRESS_INTERVAL: Duration = Duration::from_millis(200);
const START_TIMEOUT: Duration = Duration::from_secs(180);
const MARKER_FRAMES: u32 = 3;

pub struct ProjectBuild {
    pub fingerprint: String,
    pub project: PathBuf,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fingerprint {
    pub hash: String,
    pub crates: Vec<String>,
}

struct Fnv(u64);

impl Fnv {
    fn new() -> Self {
        Self(0xcbf2_9ce4_8422_2325)
    }

    fn write(&mut self, bytes: &[u8]) {
        for byte in bytes {
            self.0 ^= u64::from(*byte);
            self.0 = self.0.wrapping_mul(0x0100_0000_01b3);
        }
    }
}

fn skipped(top: bool, name: &str) -> bool {
    name.starts_with('.') || (top && (name == "target" || name == shade_core::custom::CLASSES_DIR || name == shade_core::vfs::EXTENSION_ASSETS_DIR))
}

fn source_files(directory: &Path, prefix: &str, files: &mut Vec<(String, PathBuf)>) {
    for entry in std::fs::read_dir(directory).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if skipped(prefix.is_empty(), &name) {
            continue;
        }
        let relative = if prefix.is_empty() { name } else { format!("{prefix}/{name}") };
        let path = entry.path();
        if path.is_dir() {
            source_files(&path, &relative, files);
        } else {
            files.push((relative, path));
        }
    }
}

pub fn fingerprint(project: &Project) -> Fingerprint {
    let mut hasher = Fnv::new();
    let mut crates = Vec::new();
    for directory in project.extension_crates() {
        let name = directory.file_name().map(|name| name.to_string_lossy().to_string()).unwrap_or_default();
        hasher.write(b"crate\0");
        hasher.write(name.as_bytes());
        hasher.write(&[0]);
        let mut files = Vec::new();
        source_files(&directory, "", &mut files);
        files.sort();
        for (relative, path) in files {
            hasher.write(relative.as_bytes());
            hasher.write(&[0]);
            match std::fs::read(&path) {
                Ok(bytes) => {
                    hasher.write(&(bytes.len() as u64).to_le_bytes());
                    hasher.write(&bytes);
                }
                Err(_) => hasher.write(b"unreadable"),
            }
        }
        crates.push(name);
    }
    Fingerprint { hash: format!("{:016x}", hasher.0), crates }
}

pub fn running_fingerprint(project: &Project) -> Option<&'static str> {
    let build = crate::PROJECT_BUILD.get()?;
    let same = build.project.canonicalize().ok() == project.root().canonicalize().ok() || build.project == project.root();
    same.then_some(build.fingerprint.as_str())
}

pub fn studio_dir(project: &Project) -> PathBuf {
    project.root().join(KEY_DIRECTORY).join(STUDIO_DIR)
}

#[derive(Debug, PartialEq)]
pub struct Diagnostic {
    pub level: OutputLevel,
    pub text: String,
    pub file: Option<PathBuf>,
    pub line: u32,
}

#[derive(Debug, PartialEq)]
pub enum CargoMessage {
    Diagnostic(Diagnostic),
    Finished(bool),
}

pub fn parse_message(line: &str, workspace: &Path, extension_dirs: &[PathBuf]) -> Option<CargoMessage> {
    let value: Value = serde_json::from_str(line.trim()).ok()?;
    match value["reason"].as_str()? {
        "build-finished" => Some(CargoMessage::Finished(value["success"].as_bool().unwrap_or(false))),
        "compiler-message" => {
            let message = &value["message"];
            let level = match message["level"].as_str()? {
                "error" | "error: internal compiler error" => OutputLevel::Error,
                "warning" => OutputLevel::Warning,
                _ => return None,
            };
            let summary = message["message"].as_str().unwrap_or_default();
            let text = message["rendered"].as_str().unwrap_or(summary).trim_end().to_string();
            let span = message["spans"].as_array().and_then(|spans| spans.iter().find(|span| span["is_primary"].as_bool() == Some(true)));
            let file = span.and_then(|span| span["file_name"].as_str()).map(|name| {
                let path = Path::new(name);
                if path.is_absolute() { path.to_path_buf() } else { workspace.join(path) }
            });
            let line = span.and_then(|span| span["line_start"].as_u64()).unwrap_or(0) as u32;
            if file.is_none() && (level == OutputLevel::Warning || summary.starts_with("aborting due to")) {
                return None;
            }
            if level == OutputLevel::Warning && !file.as_ref().is_some_and(|file| extension_dirs.iter().any(|directory| file.starts_with(directory))) {
                return None;
            }
            Some(CargoMessage::Diagnostic(Diagnostic { level, text, file, line }))
        }
        _ => None,
    }
}

pub fn parse_progress_counts(line: &str) -> Option<(u32, u32, String)> {
    let line = strip_ansi(line);
    let rest = line.trim().strip_prefix("Building")?;
    let after = rest.split_once(']')?.1.trim();
    let (count, names) = after.split_once(':').unwrap_or((after, ""));
    let (done, total) = count.trim().split_once('/')?;
    Some((done.trim().parse().ok()?, total.trim().parse().ok()?, names.trim().to_string()))
}

pub fn strip_ansi(text: &str) -> String {
    let mut result = String::with_capacity(text.len());
    let mut characters = text.chars().peekable();
    while let Some(character) = characters.next() {
        if character == '\u{1b}' {
            if characters.peek() == Some(&'[') {
                characters.next();
                for next in characters.by_ref() {
                    if next.is_ascii_alphabetic() {
                        break;
                    }
                }
            }
            continue;
        }
        result.push(character);
    }
    result
}

pub fn parse_progress(line: &str) -> Option<String> {
    let line = strip_ansi(line);
    let rest = line.trim().strip_prefix("Building")?;
    let after = rest.split_once(']')?.1.trim();
    let (count, names) = after.split_once(':').unwrap_or((after, ""));
    let count = count.trim();
    if !count.contains('/') {
        return None;
    }
    let names = names.trim();
    Some(if names.is_empty() { count.to_string() } else { format!("{count} ({names})") })
}

pub fn compiling_crate(line: &str) -> Option<&str> {
    line.trim().strip_prefix("Compiling ")?.split_whitespace().next()
}

pub fn generate(directory: &Path, engine_root: &Path, extensions: &[(String, PathBuf)], fingerprint: &str, project: &Path) -> Result<(), String> {
    let mut manifest = format!(
        "[package]\nname = \"{PACKAGE}\"\nversion = \"0.1.0\"\nedition = \"2024\"\npublish = false\n\n[workspace]\n\n\
         [[bin]]\nname = \"studio\"\npath = \"src/main.rs\"\n\n[dependencies]\nshade_studio = {{ path = {} }}\n",
        compile::toml_path(&engine_root.join("crates").join("shade_studio")),
    );
    for (name, directory) in extensions {
        manifest.push_str(&format!("{name} = {{ path = {} }}\n", compile::toml_path(directory)));
    }
    manifest.push_str("\n[profile.dev]\nopt-level = 1\ndebug = \"line-tables-only\"\n\n[profile.dev.package.\"*\"]\nopt-level = 3\ndebug = \"line-tables-only\"\n\n[profile.dev.package.rav1d]\ndebug-assertions = false\noverflow-checks = false\n");
    let uses: String = extensions.iter().map(|(name, _)| format!("use {} as _;\n", name.replace('-', "_"))).collect();
    let names: Vec<String> = extensions.iter().map(|(name, _)| format!("{:?}", name.replace('-', "_"))).collect();
    let main = format!(
        "#![cfg_attr(not(debug_assertions), windows_subsystem = \"windows\")]\n\n{uses}\nfn main() {{\n    shade_studio::run_project_build(&[{}], {fingerprint:?}, {:?});\n}}\n",
        names.join(", "),
        project.display().to_string(),
    );
    compile::write_if_changed(&directory.join("Cargo.toml"), &manifest)?;
    compile::write_if_changed(&directory.join("build.rs"), compile::RPATH_BUILD_SCRIPT)?;
    compile::write_if_changed(&directory.join("src").join("main.rs"), &main)?;
    compile::seed_lock(directory, engine_root);
    Ok(())
}

pub struct Built {
    pub binary: PathBuf,
    pub fingerprint: Fingerprint,
    pub runtime_files: usize,
    pub seconds: f32,
}

pub enum BuildEvent {
    Progress(String),
    Unchanged(String),
    Finished { fingerprint: String, result: Result<Built, String> },
}

pub fn start(force: bool, project: Project, engine_root: PathBuf, output: OutputSink, sender: Sender<StudioEvent>) {
    std::thread::spawn(move || {
        let log = output.with_source("Extensions");
        let started = Instant::now();
        let fingerprint = fingerprint(&project);
        let running = running_fingerprint(&project);
        let unchanged = match running {
            Some(current) => current == fingerprint.hash,
            None => fingerprint.crates.is_empty(),
        };
        if unchanged && !force {
            let message = if fingerprint.crates.is_empty() {
                String::from("There are no extension crates in extensions/, so there is nothing to build.")
            } else {
                String::from("No extension Rust source changed since this Studio was built, so there is nothing to rebuild. Shade Script under extensions/<crate>/classes and extension assets reload on their own.")
            };
            let _ = sender.send(StudioEvent::ExtensionBuild(BuildEvent::Unchanged(message)));
            return;
        }
        let hash = fingerprint.hash.clone();
        let result = build(&project, &engine_root, fingerprint, &log, &sender, started);
        let _ = sender.send(StudioEvent::ExtensionBuild(BuildEvent::Finished { fingerprint: hash, result }));
    });
}

fn build(project: &Project, engine_root: &Path, fingerprint: Fingerprint, log: &OutputSink, sender: &Sender<StudioEvent>, started: Instant) -> Result<Built, String> {
    if !engine_root.join("crates").join("shade_studio").join("Cargo.toml").is_file() {
        return Err(format!("The Shade engine source was not found at {}. Set it in Settings > Studio.", engine_root.display()));
    }
    let directory = studio_dir(project);
    let extensions = compile::extension_packages(project)?;
    let platform = Platform::host();
    compile::check_toolchain(&[platform], log)?;
    let first = !compile::output_folder(engine_root, platform, false).join(platform.executable("studio")).is_file();
    generate(&directory, engine_root, &extensions, &fingerprint.hash, project.root())?;
    let runtime = crate::runtime_files::resolve(project, &directory.join("Cargo.toml"), platform)?;
    let names: Vec<&str> = extensions.iter().map(|(name, _)| name.as_str()).collect();
    log.info(format!(
        "Building Studio with {} extension crate(s){}{}",
        extensions.len(),
        if names.is_empty() { String::new() } else { format!(": {}", names.join(", ")) },
        if first { " (the first build compiles Studio itself and takes a few minutes)" } else { "" }
    ));
    let mut watched: Vec<String> = extensions.iter().map(|(name, _)| name.replace('-', "_")).collect();
    watched.push(PACKAGE.to_string());
    let extension_dirs: Vec<PathBuf> = extensions.iter().map(|(_, directory)| directory.clone()).collect();
    run_cargo(&directory, engine_root, platform, project, &extension_dirs, &watched, log, sender)?;
    let binary = compile::output_folder(engine_root, platform, false).join(platform.executable("studio"));
    if !binary.is_file() {
        return Err(format!("cargo finished but {} is missing", binary.display()));
    }
    let launch = prepare_run_dir(&directory, &binary, &runtime, platform)?;
    let record = serde_json::json!({
        "fingerprint": fingerprint.hash,
        "crates": fingerprint.crates,
        "binary": launch,
        "runtime_files": runtime.iter().map(|file| file.target.clone()).collect::<Vec<_>>(),
        "built": SystemTime::now().duration_since(UNIX_EPOCH).map(|time| time.as_secs()).unwrap_or_default(),
    });
    let _ = std::fs::write(directory.join(BUILD_RECORD), serde_json::to_vec_pretty(&record).unwrap_or_default());
    Ok(Built { binary: launch, fingerprint, runtime_files: runtime.len(), seconds: started.elapsed().as_secs_f32() })
}

fn location(project: &Project, file: &Path, line: u32) -> OutputLocation {
    let shown = project.relative_path(file).unwrap_or_else(|| file.display().to_string());
    OutputLocation::new(&shown, line, Some(&shown))
}

#[allow(clippy::too_many_arguments)]
fn run_cargo(
    directory: &Path,
    engine_root: &Path,
    platform: Platform,
    project: &Project,
    extension_dirs: &[PathBuf],
    watched: &[String],
    log: &OutputSink,
    sender: &Sender<StudioEvent>,
) -> Result<(), String> {
    let _claim = compile::claim_build_cache(engine_root, log);
    let mut command = compile::cargo_command(directory, engine_root, platform, false, false);
    command
        .arg("--message-format=json")
        .args(["--color", "never", "--config", "term.progress.when=\"always\"", "--config", "term.progress.width=100"]);
    let mut child = command.spawn().map_err(compile::cargo_spawn_error)?;
    let stderr = child.stderr.take();
    let stdout = child.stdout.take();
    let failures = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let reader = {
        let failures = failures.clone();
        let log = log.clone();
        let sender = sender.clone();
        let watched = watched.to_vec();
        std::thread::spawn(move || {
            let Some(mut pipe) = stderr else {
                return;
            };
            let mut pending = Vec::new();
            let mut buffer = [0u8; 4096];
            let mut last = Instant::now().checked_sub(PROGRESS_INTERVAL).unwrap_or_else(Instant::now);
            let mut bar = false;
            let mut handle = |piece: &[u8]| {
                let text = strip_ansi(&String::from_utf8_lossy(piece));
                let text = text.trim();
                if text.is_empty() {
                    return;
                }
                if let Some(progress) = parse_progress(text) {
                    bar = true;
                    if last.elapsed() >= PROGRESS_INTERVAL {
                        last = Instant::now();
                        let _ = sender.send(StudioEvent::ExtensionBuild(BuildEvent::Progress(progress)));
                    }
                } else if let Some(name) = compiling_crate(text) {
                    if watched.iter().any(|watched| watched == name) {
                        log.info(text.to_string());
                    }
                    if !bar {
                        let _ = sender.send(StudioEvent::ExtensionBuild(BuildEvent::Progress(format!("compiling {name}"))));
                    }
                } else if text.starts_with("error") {
                    if let Ok(mut failures) = failures.lock() {
                        failures.push(text.to_string());
                    }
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
    let mut errors = 0;
    let mut warnings = 0;
    if let Some(pipe) = stdout {
        for line in BufReader::new(pipe).lines().map_while(Result::ok) {
            if let Some(CargoMessage::Diagnostic(diagnostic)) = parse_message(&line, directory, extension_dirs) {
                match diagnostic.level {
                    OutputLevel::Error => errors += 1,
                    _ => warnings += 1,
                }
                let place = diagnostic.file.as_ref().map(|file| location(project, file, diagnostic.line));
                log.write(diagnostic.level, diagnostic.text, false, place);
            }
        }
    }
    let status = child.wait().map_err(|error| error.to_string())?;
    let _ = reader.join();
    if warnings > 0 {
        log.warn(format!("{warnings} warning(s) in extension crates"));
    }
    if status.success() {
        return Ok(());
    }
    if errors == 0 {
        for failure in failures.lock().map(|failures| failures.clone()).unwrap_or_default() {
            log.error(failure);
        }
    }
    Err(format!("The extension build failed{}. Studio keeps running with the extensions it already had.", if errors > 0 { format!(" with {errors} error(s)") } else { String::new() }))
}

fn stamp() -> u128 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|time| time.as_millis()).unwrap_or_default()
}

fn prepare_run_dir(studio: &Path, binary: &Path, runtime: &[crate::runtime_files::RuntimeFile], platform: Platform) -> Result<PathBuf, String> {
    let folder = studio.join(RUN_DIR).join(stamp().to_string());
    std::fs::create_dir_all(&folder).map_err(|error| format!("{}: {error}", folder.display()))?;
    let target = folder.join(platform.executable("studio"));
    let linked = !cfg!(windows) && std::fs::hard_link(binary, &target).is_ok();
    if !linked {
        std::fs::copy(binary, &target).map_err(|error| format!("Could not copy {}: {error}", binary.display()))?;
    }
    crate::runtime_files::install(runtime, &folder)?;
    Ok(target)
}

pub fn clean_run_dirs() {
    let Ok(executable) = std::env::current_exe() else {
        return;
    };
    let Some(current) = executable.parent().map(Path::to_path_buf) else {
        return;
    };
    let Some(runs) = current.parent().filter(|parent| parent.file_name().is_some_and(|name| name == RUN_DIR)).map(Path::to_path_buf) else {
        return;
    };
    shade_core::tasks::spawn_blocking(move || {
        for entry in std::fs::read_dir(&runs).into_iter().flatten().flatten() {
            let path = entry.path();
            if path != current && path.is_dir() {
                let _ = std::fs::remove_dir_all(&path);
            }
        }
        crate::runtime_files::remove_stale(&current);
    });
}

#[derive(Default)]
pub enum Phase {
    #[default]
    Idle,
    Building { progress: String, started: Instant },
    Restarting { started: Instant },
}

pub struct Resume {
    pub marker: PathBuf,
    pub directory: Option<PathBuf>,
    pub expanded: Vec<(uuid::Uuid, bool)>,
    pub editors: Vec<crate::ui::Action>,
    pub frames: u32,
}

#[derive(Default)]
pub struct ExtensionReload {
    pub phase: Phase,
    ready: Option<Built>,
    announced: bool,
    watch_timer: f32,
    watching: Arc<AtomicBool>,
    seen: Option<String>,
    changed_at: Option<Instant>,
    attempted: Option<String>,
    pub resume: Option<Resume>,
}

impl ExtensionReload {
    pub fn busy(&self) -> bool {
        !matches!(self.phase, Phase::Idle) || self.ready.is_some()
    }

    pub fn restarting(&self) -> bool {
        matches!(self.phase, Phase::Restarting { .. })
    }

    pub fn describe(&self) -> String {
        match &self.phase {
            Phase::Idle if self.ready.is_some() => String::from("built, restarts when Play is stopped"),
            Phase::Idle => String::from("idle"),
            Phase::Building { progress, started } => format!("building {}s {progress}", started.elapsed().as_secs()),
            Phase::Restarting { started } => format!("restarting {}s", started.elapsed().as_secs()),
        }
    }
}

pub fn request(context: &mut StudioContext, force: bool, automatic: bool) -> Result<String, String> {
    let reload = &context.state.reload;
    if reload.restarting() {
        return Err(String::from("Studio is already restarting"));
    }
    if matches!(reload.phase, Phase::Building { .. }) {
        return Err(String::from("an extension build is already running"));
    }
    if context.state.is_playing() {
        let message = String::from("Stop Play before reloading extensions");
        context.output.warn(message.clone());
        return Err(message);
    }
    context.state.reload.phase = Phase::Building { progress: String::new(), started: Instant::now() };
    context.state.reload.ready = None;
    context.state.status = String::from(if automatic { "Extension source changed: rebuilding…" } else { "Reloading extensions…" });
    start(force, context.state.project.clone(), context.settings.engine_root(), context.output.clone(), context.state.emitter());
    Ok(String::from("building in the background; Studio restarts when the build succeeds (watch the Output)"))
}

pub fn event(context: &mut StudioContext, event: BuildEvent) {
    match event {
        BuildEvent::Progress(progress) => {
            if matches!(context.state.reload.phase, Phase::Building { .. }) {
                context.state.status = format!("Building extensions {progress}");
                if let Phase::Building { progress: current, .. } = &mut context.state.reload.phase {
                    *current = progress;
                }
            }
        }
        BuildEvent::Unchanged(message) => {
            context.state.reload.phase = Phase::Idle;
            context.output.with_source("Extensions").info(message);
            context.state.status = String::from("Extensions are up to date");
        }
        BuildEvent::Finished { fingerprint, result } => {
            context.state.reload.phase = Phase::Idle;
            context.state.reload.attempted = Some(fingerprint);
            match result {
                Ok(built) => {
                    let log = context.output.with_source("Extensions");
                    log.info(format!(
                        "Built in {:.1} s{}",
                        built.seconds,
                        if built.runtime_files > 0 { format!(", {} runtime file(s) next to the binary", built.runtime_files) } else { String::new() }
                    ));
                    context.state.reload.ready = Some(built);
                    context.state.reload.announced = false;
                }
                Err(message) => {
                    context.output.with_source("Extensions").error(message);
                    context.state.status = String::from("Extension build failed");
                }
            }
        }
    }
}

pub fn watched(context: &mut StudioContext, hash: String) {
    let reload = &mut context.state.reload;
    match &reload.seen {
        Some(seen) if *seen != hash => {
            reload.seen = Some(hash);
            reload.changed_at = Some(Instant::now());
        }
        Some(_) => {}
        None => reload.seen = Some(hash),
    }
}

pub fn restart_result(context: &mut StudioContext, result: Result<(), String>, actions: &mut Vec<crate::ui::Action>) {
    match result {
        Ok(()) => actions.push(crate::ui::Action::QuitForRestart),
        Err(message) => {
            context.state.reload.phase = Phase::Idle;
            context.output.with_source("Extensions").error(message);
            context.state.status = String::from("Restart failed; this Studio keeps running");
        }
    }
}

pub fn tick(ctx: &egui::Context, context: &mut StudioContext, delta: f32, actions: &mut Vec<crate::ui::Action>) {
    resume_tick(ctx, context, actions);
    if context.state.reload.ready.is_some() {
        if context.state.is_playing() {
            if !context.state.reload.announced {
                context.state.reload.announced = true;
                context.output.with_source("Extensions").info("Extensions are built. Studio restarts with them when Play stops.");
                context.state.status = String::from("Extensions built: stop Play to restart");
            }
        } else if let Some(built) = context.state.reload.ready.take() {
            begin_restart(ctx, context, built);
        }
        return;
    }
    if !context.settings.reload_extensions_on_change || !matches!(context.state.reload.phase, Phase::Idle) || context.state.is_playing() {
        return;
    }
    if let Some(changed) = context.state.reload.changed_at
        && changed.elapsed() >= DEBOUNCE
    {
        context.state.reload.changed_at = None;
        let seen = context.state.reload.seen.clone();
        let running = running_fingerprint(&context.state.project);
        if seen.is_some() && seen.as_deref() != running && seen != context.state.reload.attempted {
            let _ = request(context, false, true);
            return;
        }
    }
    context.state.reload.watch_timer -= delta;
    if context.state.reload.watch_timer > 0.0 || context.state.reload.watching.swap(true, Ordering::AcqRel) {
        return;
    }
    context.state.reload.watch_timer = WATCH_INTERVAL;
    let project = context.state.project.clone();
    let sender = context.state.emitter();
    let watching = context.state.reload.watching.clone();
    shade_core::tasks::spawn_blocking(move || {
        let _ = sender.send(StudioEvent::ExtensionsWatched(fingerprint(&project).hash));
        watching.store(false, Ordering::Release);
    });
}

fn begin_restart(ctx: &egui::Context, context: &mut StudioContext, built: Built) {
    let directory = context.state.project.root().join(KEY_DIRECTORY).join(crate::session::RELOAD_DIR).join(stamp().to_string());
    let captured = match crate::session::capture(ctx, context, &built.fingerprint) {
        Ok(captured) => captured,
        Err(message) => {
            context.output.with_source("Extensions").error(format!("Could not snapshot the session, so Studio was not restarted: {message}"));
            return;
        }
    };
    let journal = context.state.script_files.export();
    let settings = context.settings.clone();
    let sender = context.state.emitter();
    let root = context.state.project.root().to_path_buf();
    context.state.reload.phase = Phase::Restarting { started: Instant::now() };
    context.state.status = String::from("Restarting Studio with the new extensions…");
    context.output.with_source("Extensions").info(format!("Restarting Studio from {}", built.binary.display()));
    std::thread::spawn(move || {
        let result = launch(&directory, captured, journal, &settings, &root, &built.binary);
        if result.is_err() {
            let _ = std::fs::remove_dir_all(&directory);
        }
        let _ = sender.send(StudioEvent::Restarted(result));
    });
}

pub fn marker_path(directory: &Path) -> PathBuf {
    directory.with_extension("started")
}

fn launch(
    directory: &Path,
    captured: crate::session::Captured,
    journal: crossbeam_channel::Receiver<crate::script_files::JournalSnapshot>,
    settings: &crate::settings::StudioSettings,
    root: &Path,
    binary: &Path,
) -> Result<(), String> {
    let journal = journal.recv_timeout(Duration::from_secs(5)).unwrap_or_default();
    crate::session::write(directory, captured, journal)?;
    settings.save_now().map_err(|error| format!("Could not save Studio settings: {error}"))?;
    let marker = marker_path(directory);
    let _ = std::fs::remove_file(&marker);
    let mut child = std::process::Command::new(binary)
        .arg(root)
        .arg("--resume")
        .arg(directory)
        .spawn()
        .map_err(|error| format!("Could not start {}: {error}", binary.display()))?;
    let started = Instant::now();
    loop {
        if marker.is_file() {
            let _ = std::fs::remove_file(&marker);
            return Ok(());
        }
        if let Ok(Some(status)) = child.try_wait() {
            return Err(format!("The rebuilt Studio exited during startup ({status}); this Studio keeps running with your changes"));
        }
        if started.elapsed() > START_TIMEOUT {
            let _ = child.kill();
            return Err(String::from("The rebuilt Studio did not start within 3 minutes; this Studio keeps running with your changes"));
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn resume_tick(ctx: &egui::Context, context: &mut StudioContext, actions: &mut Vec<crate::ui::Action>) {
    let Some(resume) = context.state.reload.resume.as_mut() else {
        return;
    };
    if resume.frames == 0 {
        for (uuid, open) in std::mem::take(&mut resume.expanded) {
            let id = crate::ui::explorer_collapse_id(uuid);
            let mut state = egui::collapsing_header::CollapsingState::load_with_default_open(ctx, id, open);
            state.set_open(open);
            state.store(ctx);
        }
        actions.append(&mut resume.editors);
    }
    resume.frames += 1;
    let frames = resume.frames;
    if frames < MARKER_FRAMES {
        return;
    }
    let ready = context.state.ipc.as_ref().is_some_and(crate::ipc::IpcServer::published);
    if !ready && frames < MARKER_FRAMES * 100 {
        return;
    }
    let resume = context.state.reload.resume.take().expect("resume state");
    let marker = resume.marker;
    let directory = resume.directory;
    shade_core::tasks::spawn_blocking(move || {
        let _ = std::fs::write(&marker, std::process::id().to_string());
        if let Some(directory) = directory {
            let _ = std::fs::remove_dir_all(directory);
        }
    });
    clean_run_dirs();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project(name: &str) -> (PathBuf, Project) {
        let root = std::env::temp_dir().join(format!("shade-reload-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let project = Project::create(root.join("Game"), "Game").unwrap();
        (root, project)
    }

    fn write(path: &Path, contents: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, contents).unwrap();
    }

    #[test]
    fn fingerprints_follow_rust_sources_only() {
        let (root, project) = project("fingerprint");
        let empty = fingerprint(&project);
        assert!(empty.crates.is_empty());
        let radar = project.extensions_dir().join("radar");
        write(&radar.join("Cargo.toml"), "[package]\nname = \"radar\"\n");
        write(&radar.join("src/lib.rs"), "pub fn a() {}\n");
        let first = fingerprint(&project);
        assert_eq!(first.crates, ["radar"]);
        assert_ne!(first.hash, empty.hash);
        assert_eq!(fingerprint(&project), first, "the hash is stable");
        for (file, contents) in [("classes/Blip.class", "class Blip\n"), ("assets/icon.png", "png"), ("target/debug/out", "x"), (".git/HEAD", "ref"), ("src/.swp", "x")] {
            write(&radar.join(file), contents);
        }
        assert_eq!(fingerprint(&project), first, "Shade Script, assets, build output and hidden files do not count");
        write(&radar.join("src/lib.rs"), "pub fn b() {}\n");
        let edited = fingerprint(&project);
        assert_ne!(edited.hash, first.hash);
        write(&radar.join("runtime/linux/libradar.so"), "elf");
        let runtime = fingerprint(&project);
        assert_ne!(runtime.hash, edited.hash, "runtime files restart Studio too");
        write(&project.extensions_dir().join("sonar/Cargo.toml"), "[package]\nname = \"sonar\"\n");
        assert_eq!(fingerprint(&project).crates, ["radar", "sonar"]);
        std::fs::remove_dir_all(project.extensions_dir().join("sonar")).unwrap();
        std::fs::remove_dir_all(&radar).unwrap();
        assert_eq!(fingerprint(&project), empty, "removing every crate goes back to the stock fingerprint");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn cargo_messages_become_output_lines() {
        let workspace = Path::new("/project/.shade/studio");
        let extensions = [PathBuf::from("/project/extensions/radar")];
        let error = r#"{"reason":"compiler-message","package_id":"path+file:///project/extensions/radar#0.1.0","manifest_path":"/project/extensions/radar/Cargo.toml","target":{"name":"radar"},"message":{"rendered":"error[E0425]: cannot find value `x` in this scope\n --> /project/extensions/radar/src/lib.rs:4:5\n  |\n4 |     x\n  |     ^ not found in this scope\n\n","$message_type":"diagnostic","children":[],"code":{"code":"E0425","explanation":null},"level":"error","message":"cannot find value `x` in this scope","spans":[{"byte_end":40,"byte_start":39,"column_end":6,"column_start":5,"expansion":null,"file_name":"/project/extensions/radar/src/lib.rs","is_primary":true,"label":"not found in this scope","line_end":4,"line_start":4,"suggested_replacement":null,"suggestion_applicability":null,"text":[]}]}}"#;
        let Some(CargoMessage::Diagnostic(diagnostic)) = parse_message(error, workspace, &extensions) else {
            panic!("an error diagnostic");
        };
        assert_eq!(diagnostic.level, OutputLevel::Error);
        assert_eq!(diagnostic.file.as_deref(), Some(Path::new("/project/extensions/radar/src/lib.rs")));
        assert_eq!(diagnostic.line, 4);
        assert!(diagnostic.text.starts_with("error[E0425]: cannot find value `x`") && !diagnostic.text.ends_with('\n'));
        let relative = error.replace("\"file_name\":\"/project/extensions/radar/src/lib.rs\"", "\"file_name\":\"src/main.rs\"");
        let Some(CargoMessage::Diagnostic(diagnostic)) = parse_message(&relative, workspace, &extensions) else {
            panic!("a relative diagnostic");
        };
        assert_eq!(diagnostic.file.as_deref(), Some(Path::new("/project/.shade/studio/src/main.rs")));
        let engine_warning = error.replace("\"level\":\"error\"", "\"level\":\"warning\"").replace("/project/extensions/radar/src/lib.rs", "/engine/crates/shade_core/src/lib.rs");
        assert_eq!(parse_message(&engine_warning, workspace, &extensions), None, "engine warnings stay out of the Output");
        let own_warning = error.replace("\"level\":\"error\"", "\"level\":\"warning\"");
        assert!(matches!(parse_message(&own_warning, workspace, &extensions), Some(CargoMessage::Diagnostic(Diagnostic { level: OutputLevel::Warning, .. }))));
        let aborting = r#"{"reason":"compiler-message","manifest_path":"/project/extensions/radar/Cargo.toml","message":{"rendered":"error: aborting due to 1 previous error\n\n","level":"error","message":"aborting due to 1 previous error","spans":[]}}"#;
        assert_eq!(parse_message(aborting, workspace, &extensions), None);
        assert_eq!(parse_message(r#"{"reason":"build-finished","success":false}"#, workspace, &extensions), Some(CargoMessage::Finished(false)));
        assert_eq!(parse_message(r#"{"reason":"compiler-artifact","fresh":true}"#, workspace, &extensions), None);
        assert_eq!(parse_message("Compiling radar", workspace, &extensions), None);
        assert_eq!(parse_progress("    Building [=======>          ] 212/431: shade_core, bevy_pbr"), Some(String::from("212/431 (shade_core, bevy_pbr)")));
        assert_eq!(parse_progress("\u{1b}[1m    Building\u{1b}[0m [===>   ] 3/9"), Some(String::from("3/9")));
        assert_eq!(parse_progress("Building Studio"), None);
        assert_eq!(compiling_crate("   Compiling radar v0.1.0 (/project/extensions/radar)"), Some("radar"));
    }

    #[test]
    fn the_generated_crate_bakes_in_the_fingerprint() {
        let (root, project) = project("generate");
        let directory = studio_dir(&project);
        let extension = project.extensions_dir().join("radar-kit");
        write(&extension.join("Cargo.toml"), "[package]\nname = \"radar-kit\"\n");
        let engine = root.join("engine");
        write(&engine.join("Cargo.lock"), "# lock\n");
        generate(&directory, &engine, &[(String::from("radar-kit"), extension.clone())], "00ff", project.root()).unwrap();
        let main = std::fs::read_to_string(directory.join("src/main.rs")).unwrap();
        assert!(main.contains("use radar_kit as _;"), "{main}");
        assert!(main.contains(&format!("shade_studio::run_project_build(&[\"radar_kit\"], \"00ff\", {:?});", project.root().display().to_string())), "{main}");
        let manifest = std::fs::read_to_string(directory.join("Cargo.toml")).unwrap();
        assert!(manifest.contains("radar-kit = { path = ") && manifest.contains("[workspace]"), "{manifest}");
        assert_eq!(manifest.matches("debug = \"line-tables-only\"").count(), 2, "{manifest}");
        assert_eq!(std::fs::read_to_string(directory.join("build.rs")).unwrap(), compile::RPATH_BUILD_SCRIPT);
        assert_eq!(std::fs::read_to_string(directory.join("Cargo.lock")).unwrap(), "# lock\n");
        let _ = std::fs::remove_dir_all(&root);
    }
}
