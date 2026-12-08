use std::collections::HashSet;
use std::ffi::OsString;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::install::{Event, Stage};
use crate::platform::Platform;
use crate::toolchain::{self, RustPlan, Tool, host_target, stable_toolchain};

pub const DIST: &str = "https://static.rust-lang.org/rustup/dist";
const UNINSTALL_TIMEOUT: Duration = Duration::from_secs(180);

#[derive(Clone, Debug)]
pub struct RustOptions {
    pub platform: Platform,
    pub dist: String,
    pub cargo_home: PathBuf,
    pub rustup_home: PathBuf,
    pub set_homes: bool,
    pub modify_path: bool,
    pub work: PathBuf,
    pub record: Option<PathBuf>,
}

impl RustOptions {
    pub fn new() -> Result<Self> {
        let cargo_home = toolchain::cargo_home().ok_or_else(|| Error::new("Could not work out the home folder for Rust (set CARGO_HOME)."))?;
        let rustup_home = toolchain::rustup_home().ok_or_else(|| Error::new("Could not work out the home folder for rustup (set RUSTUP_HOME)."))?;
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|duration| duration.as_nanos()).unwrap_or_default();
        Ok(Self {
            platform: Platform::current(),
            dist: std::env::var("SHADE_RUSTUP_DIST").ok().filter(|dist| !dist.trim().is_empty()).unwrap_or_else(|| DIST.to_string()),
            cargo_home,
            rustup_home,
            set_homes: false,
            modify_path: true,
            work: std::env::temp_dir().join(format!("shade-rustup-{}-{nanos}", std::process::id())),
            record: record_file(),
        })
    }

    fn cargo_bin(&self) -> PathBuf {
        self.cargo_home.join("bin")
    }
}

#[derive(Clone, Debug, Default)]
pub struct RustOutcome {
    pub cargo: Option<Tool>,
    pub notes: Vec<String>,
    pub fresh: bool,
}

pub const RECORD_FILE: &str = "rust.json";

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct RustRecord {
    pub cargo_home: PathBuf,
    pub rustup_home: PathBuf,
    pub installed_at: u64,
}

pub fn record_file() -> Option<PathBuf> {
    crate::layout::installer_config_dir().map(|folder| folder.join(RECORD_FILE))
}

pub fn read_record(file: &Path) -> Option<RustRecord> {
    let record: RustRecord = serde_json::from_slice(&fs::read(file).ok()?).ok()?;
    (fs::symlink_metadata(&record.cargo_home).is_ok() || fs::symlink_metadata(&record.rustup_home).is_ok()).then_some(record)
}

pub fn installed_by_shade() -> Option<RustRecord> {
    read_record(&record_file()?)
}

fn remember_install(options: &RustOptions, outcome: &mut RustOutcome) {
    let Some(file) = options.record.as_ref().filter(|_| outcome.fresh) else {
        return;
    };
    let record = RustRecord { cargo_home: options.cargo_home.clone(), rustup_home: options.rustup_home.clone(), installed_at: crate::layout::now() };
    let written = serde_json::to_vec_pretty(&record).map_err(std::io::Error::other).and_then(|bytes| crate::layout::write_atomic(file, &bytes));
    if let Err(error) = written {
        outcome.notes.push(format!("Could not note that Shade installed this Rust ({}: {error}), so uninstalling Shade will leave it alone.", file.display()));
    }
}

pub fn update_args(platform: Platform) -> Vec<String> {
    vec![String::from("update"), stable_toolchain(platform).to_string()]
}

pub fn parse_check(text: &str, platform: Platform) -> Option<bool> {
    let toolchain = stable_toolchain(platform);
    text.lines()
        .map(str::trim)
        .find(|line| line.starts_with(toolchain) && !line.starts_with("rustup"))
        .map(|line| line.to_ascii_lowercase().contains("update available"))
}

pub fn check_update(rustup: &Path, platform: Platform) -> Option<bool> {
    let (_, text) = toolchain::probe_output(rustup, &["check"])?;
    parse_check(&text, platform)
}

pub fn update(rustup: &Path, report: &mut dyn FnMut(Event), cancel: &AtomicBool) -> Result<RustOutcome> {
    let options = RustOptions::new()?;
    let args = update_args(options.platform);
    report(Event::Stage(Stage::Rust, format!("Running rustup {}", args.join(" "))));
    run_logged(rustup, &args, &options, None, report, cancel)?;
    let cargo = verify_cargo(&options).ok();
    if let Some(cargo) = &cargo {
        report(Event::Note(format!("Rust is ready: {}.", cargo.version)));
    }
    Ok(RustOutcome { cargo, notes: Vec::new(), fresh: false })
}

pub fn remove(report: &mut dyn FnMut(Event), cancel: &AtomicBool) -> Result<Vec<PathBuf>> {
    let file = record_file().ok_or_else(|| Error::new("Could not work out where the installer keeps its settings."))?;
    remove_recorded(&file, report, cancel)
}

pub fn remove_recorded(file: &Path, report: &mut dyn FnMut(Event), cancel: &AtomicBool) -> Result<Vec<PathBuf>> {
    let Some(record) = read_record(file) else {
        let _ = fs::remove_file(file);
        return Err(Error::new("Rust wasn't installed by Shade, so the installer leaves it alone. Remove it yourself with rustup self uninstall."));
    };
    let mut options = RustOptions::new().unwrap_or_else(|_| RustOptions {
        platform: Platform::current(),
        dist: DIST.to_string(),
        cargo_home: record.cargo_home.clone(),
        rustup_home: record.rustup_home.clone(),
        set_homes: true,
        modify_path: false,
        work: std::env::temp_dir(),
        record: None,
    });
    options.cargo_home = record.cargo_home.clone();
    options.rustup_home = record.rustup_home.clone();
    options.set_homes = true;
    let rustup = options.cargo_bin().join(options.platform.executable("rustup"));
    report(Event::Stage(Stage::Removing, format!("Removing Rust from {} and {}", record.cargo_home.display(), record.rustup_home.display())));
    if rustup.is_file() {
        let args = [String::from("self"), String::from("uninstall"), String::from("-y")];
        run_logged(&rustup, &args, &options, Some(UNINSTALL_TIMEOUT), report, cancel)?;
    } else {
        report(Event::Note(format!("{} is gone, so only the leftover folders are removed.", rustup.display())));
    }
    let mut removed = Vec::new();
    for folder in [&record.cargo_home, &record.rustup_home] {
        if fs::symlink_metadata(folder).is_ok() {
            crate::replace::remove_tree(folder)?;
        }
        removed.push(folder.clone());
    }
    let _ = fs::remove_file(file);
    Ok(removed)
}

pub fn init_name(platform: Platform) -> String {
    platform.executable("rustup-init")
}

pub fn init_url(dist: &str, platform: Platform) -> String {
    format!("{}/{}/{}", dist.trim_end_matches('/'), host_target(platform), init_name(platform))
}

pub fn check_url(url: &str) -> Result<()> {
    let lower = url.to_ascii_lowercase();
    if lower.starts_with("https://") {
        return Ok(());
    }
    let local = ["http://127.0.0.1:", "http://127.0.0.1/", "http://localhost:", "http://localhost/", "http://[::1]:"];
    if local.iter().any(|prefix| lower.starts_with(prefix)) {
        return Ok(());
    }
    Err(Error::new(format!("Refusing to download rustup-init without HTTPS: {url}")))
}

pub fn parse_checksum(text: &str, file: &str) -> Option<String> {
    let mut words = text.split_whitespace();
    let hash = words.next()?;
    if hash.len() != 64 || !hash.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    if let Some(name) = words.next() {
        let name = name.trim_start_matches('*');
        let name = name.rsplit(['/', '\\']).next().unwrap_or(name);
        if name != file {
            return None;
        }
    }
    Some(hash.to_ascii_lowercase())
}

pub fn init_args(platform: Platform, modify_path: bool) -> Vec<String> {
    let mut args: Vec<String> = vec![String::from("-y")];
    if platform == Platform::Windows {
        args.extend([String::from("--default-host"), String::from(toolchain::WINDOWS_TARGET)]);
    }
    args.extend(["--profile", "minimal", "--default-toolchain", "stable"].map(String::from));
    if !modify_path {
        args.push(String::from("--no-modify-path"));
    }
    args
}

pub fn toolchain_commands(platform: Platform) -> Vec<Vec<String>> {
    let name = stable_toolchain(platform).to_string();
    vec![
        vec![String::from("toolchain"), String::from("install"), name.clone(), String::from("--profile"), String::from("minimal")],
        vec![String::from("default"), name],
    ]
}

pub fn target_command(targets: &[String]) -> Vec<String> {
    let mut args = vec![String::from("target"), String::from("add")];
    args.extend(targets.iter().cloned());
    args
}

struct Snapshot {
    dir: PathBuf,
    names: Option<HashSet<OsString>>,
}

impl Snapshot {
    fn take(dir: &Path) -> Self {
        let names = fs::read_dir(dir).ok().map(|entries| entries.flatten().map(|entry| entry.file_name()).collect());
        Self { dir: dir.to_path_buf(), names }
    }

    fn restore(&self) -> bool {
        match &self.names {
            None => crate::replace::remove_tree(&self.dir).is_ok() && fs::symlink_metadata(&self.dir).is_err(),
            Some(names) => {
                let Ok(entries) = fs::read_dir(&self.dir) else {
                    return true;
                };
                let mut clean = true;
                for entry in entries.flatten() {
                    if names.contains(&entry.file_name()) {
                        continue;
                    }
                    let path = entry.path();
                    let removed = if entry.file_type().is_ok_and(|kind| kind.is_dir()) { crate::replace::remove_tree(&path).is_ok() } else { fs::remove_file(&path).is_ok() };
                    clean &= removed;
                }
                clean
            }
        }
    }
}

fn check_cancel(cancel: &AtomicBool) -> Result<()> {
    if cancel.load(Ordering::Relaxed) { Err(Error::Cancelled) } else { Ok(()) }
}

pub fn fetch_init(options: &RustOptions, report: &mut dyn FnMut(Event), cancel: &AtomicBool) -> Result<PathBuf> {
    let name = init_name(options.platform);
    let url = init_url(&options.dist, options.platform);
    let sums = format!("{url}.sha256");
    check_url(&url)?;
    check_url(&sums)?;
    report(Event::Stage(Stage::Rust, String::from("Reading the rustup-init checksum")));
    let text = crate::http::get_text(&sums)?;
    let expected = parse_checksum(&text, &name).ok_or_else(|| Error::new(format!("{sums} doesn't hold a SHA-256 for {name}.")))?;
    check_cancel(cancel)?;
    fs::create_dir_all(&options.work).map_err(|error| Error::new(format!("Could not create {}: {error}", options.work.display())))?;
    let file = options.work.join(&name);
    report(Event::Stage(Stage::Rust, format!("Downloading {name} for {}", host_target(options.platform))));
    let actual = crate::http::download(&url, &file, &mut |done, total| report(Event::Progress { done, total }), cancel)?;
    report(Event::Stage(Stage::Rust, format!("Checking the SHA-256 of {name}")));
    if !actual.eq_ignore_ascii_case(&expected) {
        let _ = fs::remove_file(&file);
        return Err(Error::new(format!("{name} is damaged or was tampered with: its SHA-256 is {actual}, but {sums} lists {expected}. It was not run and nothing was changed.")));
    }
    report(Event::Note(format!("{name} matches its published SHA-256 ({}...).", &expected[..16])));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).map_err(|error| Error::new(format!("Could not mark {} executable: {error}", file.display())))?;
    }
    Ok(file)
}

fn strip_ansi(line: &str) -> String {
    let mut text = String::with_capacity(line.len());
    let mut characters = line.chars().peekable();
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
        if !character.is_control() {
            text.push(character);
        }
    }
    text.trim().to_string()
}

fn pump(mut reader: impl Read + Send + 'static, sender: std::sync::mpsc::Sender<String>) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        let mut buffer = [0u8; 4096];
        let mut pending: Vec<u8> = Vec::new();
        loop {
            let read = match reader.read(&mut buffer) {
                Ok(0) | Err(_) => break,
                Ok(read) => read,
            };
            for byte in &buffer[..read] {
                if matches!(byte, b'\n' | b'\r') {
                    let line = strip_ansi(&String::from_utf8_lossy(&pending));
                    pending.clear();
                    if !line.is_empty() && sender.send(line).is_err() {
                        return;
                    }
                } else {
                    pending.push(*byte);
                }
            }
        }
        let line = strip_ansi(&String::from_utf8_lossy(&pending));
        if !line.is_empty() {
            let _ = sender.send(line);
        }
    })
}

fn drain(lines: &Receiver<String>, last: &mut Option<String>, report: &mut dyn FnMut(Event)) {
    while let Ok(line) = lines.try_recv() {
        if last.as_deref() != Some(line.as_str()) {
            report(Event::Note(line.clone()));
        }
        *last = Some(line);
    }
}

fn run_logged(program: &Path, args: &[String], options: &RustOptions, timeout: Option<Duration>, report: &mut dyn FnMut(Event), cancel: &AtomicBool) -> Result<()> {
    let stem = program.file_stem().map(|stem| stem.to_string_lossy().to_string()).unwrap_or_else(|| String::from("rustup"));
    let label = match args.first().filter(|first| !first.starts_with('-')) {
        Some(first) => format!("{stem} {first}"),
        None => stem,
    };
    let mut command = toolchain::quiet_command(program);
    command.args(args).stdout(Stdio::piped()).stderr(Stdio::piped()).env("RUSTUP_INIT_SKIP_PATH_CHECK", "yes").env("RUSTUP_TERM_COLOR", "never");
    if options.set_homes {
        command.env("CARGO_HOME", &options.cargo_home).env("RUSTUP_HOME", &options.rustup_home);
    }
    if let Some(path) = toolchain::joined_path(&[options.cargo_bin()], &toolchain::path_dirs()) {
        command.env("PATH", path);
    }
    let mut child = toolchain::spawn(&mut command).map_err(|error| Error::new(format!("Could not run {label}: {error}")))?;
    let (sender, lines) = channel();
    let readers: Vec<_> = [child.stdout.take().map(|pipe| pump(pipe, sender.clone())), child.stderr.take().map(|pipe| pump(pipe, sender.clone()))].into_iter().flatten().collect();
    drop(sender);
    let started = Instant::now();
    let mut last = None;
    let status = loop {
        drain(&lines, &mut last, report);
        let expired = timeout.is_some_and(|timeout| started.elapsed() > timeout);
        if cancel.load(Ordering::Relaxed) || expired {
            let _ = child.kill();
            let _ = child.wait();
            return Err(if expired { Error::new(format!("{label} took too long and was stopped.")) } else { Error::Cancelled });
        }
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => std::thread::sleep(Duration::from_millis(50)),
            Err(error) => return Err(Error::new(format!("{label} stopped unexpectedly: {error}"))),
        }
    };
    for reader in readers {
        let _ = reader.join();
    }
    drain(&lines, &mut last, report);
    if status.success() {
        return Ok(());
    }
    let code = status.code().map(|code| format!(" (exit code {code})")).unwrap_or_default();
    let detail = last.filter(|line| !line.is_empty()).map(|line| format!(": {line}")).unwrap_or_default();
    Err(Error::new(format!("{label} failed{code}{detail}")))
}

fn verify_cargo(options: &RustOptions) -> Result<Tool> {
    let cargo = options.cargo_bin().join(options.platform.executable("cargo"));
    let mut command = toolchain::quiet_command(&cargo);
    command.arg("--version").stdout(Stdio::piped()).stderr(Stdio::piped());
    if options.set_homes {
        command.env("CARGO_HOME", &options.cargo_home).env("RUSTUP_HOME", &options.rustup_home);
    }
    let output = toolchain::spawn(&mut command).and_then(|child| child.wait_with_output()).map_err(|error| Error::new(format!("rustup finished, but {} can't run: {error}", cargo.display())))?;
    if !output.status.success() {
        let detail = String::from_utf8_lossy(&output.stderr).lines().map(strip_ansi).rfind(|line| !line.is_empty()).unwrap_or_default();
        return Err(Error::new(format!("rustup finished, but {} doesn't work: {detail}", cargo.display())));
    }
    let version = String::from_utf8_lossy(&output.stdout).lines().next().unwrap_or_default().trim().to_string();
    let on_path = toolchain::path_dirs().contains(&options.cargo_bin());
    Ok(Tool { path: cargo, version, on_path })
}

struct Rollback {
    snapshots: Vec<Snapshot>,
    fresh: bool,
}

impl Rollback {
    fn undo(&self, options: &RustOptions, report: &mut dyn FnMut(Event)) {
        report(Event::Stage(Stage::Rust, String::from("Undoing the unfinished Rust install")));
        let rustup = options.cargo_bin().join(options.platform.executable("rustup"));
        if self.fresh && rustup.is_file() {
            let args = [String::from("self"), String::from("uninstall"), String::from("-y")];
            if let Err(error) = run_logged(&rustup, &args, options, Some(UNINSTALL_TIMEOUT), &mut |_| {}, &AtomicBool::new(false)) {
                report(Event::Note(format!("{error}. Removing the files directly.")));
            }
        }
        let restored: Vec<bool> = self.snapshots.iter().rev().map(Snapshot::restore).collect();
        if restored.iter().all(|clean| *clean) {
            report(Event::Note(String::from("Removed everything the unfinished Rust install added.")));
        } else {
            report(Event::Note(String::from("Some files the unfinished Rust install added could not be removed.")));
        }
    }
}

fn install_rustup(options: &RustOptions, report: &mut dyn FnMut(Event), cancel: &AtomicBool) -> Result<RustOutcome> {
    let mut outcome = RustOutcome::default();
    let fresh = fs::symlink_metadata(&options.cargo_home).is_err() && fs::symlink_metadata(&options.rustup_home).is_err();
    let modify_path = options.modify_path && fresh;
    let init = fetch_init(options, report, cancel)?;
    check_cancel(cancel)?;
    let rollback = Rollback { snapshots: vec![Snapshot::take(&options.cargo_home), Snapshot::take(&options.cargo_bin()), Snapshot::take(&options.rustup_home)], fresh };
    let args = init_args(options.platform, modify_path);
    report(Event::Stage(Stage::Rust, format!("Installing Rust with rustup-init {}", args.join(" "))));
    let result = run_logged(&init, &args, options, None, report, cancel).and_then(|()| verify_cargo(options));
    let _ = fs::remove_file(&init);
    match result {
        Ok(cargo) => {
            if !modify_path && options.modify_path {
                outcome.notes.push(format!(
                    "{} was not added to PATH because {} already existed. Studio finds cargo there; to use it in a terminal, add that folder to PATH.",
                    options.cargo_bin().display(),
                    options.cargo_home.display()
                ));
            } else if modify_path && !cargo.on_path {
                outcome.notes.push(format!("rustup added {} to PATH. Open a new terminal (or sign in again) to use cargo there; Studio finds it either way.", options.cargo_bin().display()));
            }
            outcome.cargo = Some(cargo);
            outcome.fresh = fresh;
            Ok(outcome)
        }
        Err(error) => {
            rollback.undo(options, report);
            Err(error)
        }
    }
}

fn run_rustup(rustup: &Path, commands: &[Vec<String>], snapshots: Vec<Snapshot>, options: &RustOptions, report: &mut dyn FnMut(Event), cancel: &AtomicBool) -> Result<RustOutcome> {
    let rollback = Rollback { snapshots, fresh: false };
    for args in commands {
        report(Event::Stage(Stage::Rust, format!("Running rustup {}", args.join(" "))));
        if let Err(error) = run_logged(rustup, args, options, None, report, cancel) {
            rollback.undo(options, report);
            return Err(error);
        }
    }
    let cargo = verify_cargo(options).ok();
    Ok(RustOutcome { cargo, notes: Vec::new(), fresh: false })
}

fn sysroot(options: &RustOptions) -> Option<PathBuf> {
    let rustc = options.cargo_bin().join(options.platform.executable("rustc"));
    let mut command = toolchain::quiet_command(&rustc);
    command.args(["--print", "sysroot"]).stdout(Stdio::piped()).stderr(Stdio::null());
    if options.set_homes {
        command.env("CARGO_HOME", &options.cargo_home).env("RUSTUP_HOME", &options.rustup_home);
    }
    let output = toolchain::spawn(&mut command).and_then(|child| child.wait_with_output()).ok().filter(|output| output.status.success())?;
    Some(PathBuf::from(String::from_utf8_lossy(&output.stdout).trim()))
}

pub fn setup(plan: &RustPlan, options: &RustOptions, report: &mut dyn FnMut(Event), cancel: &AtomicBool) -> Result<RustOutcome> {
    let result = match plan {
        RustPlan::Ready => Ok(RustOutcome { cargo: None, notes: vec![String::from("Rust is already installed.")], fresh: false }),
        RustPlan::Manual(message) => Err(Error::new(message.clone())),
        RustPlan::Install => install_rustup(options, report, cancel),
        RustPlan::Toolchain { rustup } => {
            let toolchains = options.rustup_home.join("toolchains");
            let snapshots = vec![Snapshot::take(&toolchains), Snapshot::take(&options.rustup_home.join("update-hashes"))];
            run_rustup(rustup, &toolchain_commands(options.platform), snapshots, options, report, cancel)
        }
        RustPlan::Targets { rustup, targets } => {
            let snapshots = sysroot(options).map(|sysroot| vec![Snapshot::take(&sysroot.join("lib").join("rustlib"))]).unwrap_or_default();
            run_rustup(rustup, &[target_command(targets)], snapshots, options, report, cancel)
        }
    };
    let _ = crate::replace::remove_tree(&options.work);
    let mut result = result;
    if let Ok(outcome) = &mut result {
        remember_install(options, outcome);
        if let Some(cargo) = &outcome.cargo {
            report(Event::Note(format!("Rust is ready: {}.", cargo.version)));
        }
    }
    result
}
