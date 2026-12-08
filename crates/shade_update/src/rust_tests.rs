use std::path::{Path, PathBuf};

use crate::platform::Platform;
use crate::rustup::{check_url, init_args, init_name, init_url, parse_checksum, target_command, toolchain_commands};
use crate::tests::Scratch;
use crate::toolchain::{PackageManager, Rust, RustPlan, Tool, Toolchain, installed_targets, joined_path, locate_in, parse_os_release};

const HASH: &str = "b1c8cb14e30889e7e2999e6b69e62d9e9b9ffc0f4df8180564d306d9680e6c55";

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|item| item.to_string()).collect()
}

fn tool(path: &str, version: &str) -> Tool {
    Tool { path: PathBuf::from(path), version: version.to_string(), on_path: true }
}

fn rust(targets: &[&str]) -> Rust {
    Rust {
        cargo: tool("/home/user/.cargo/bin/cargo", "cargo 1.99.0"),
        rustc: tool("/home/user/.cargo/bin/rustc", "rustc 1.99.0"),
        sysroot: Some(PathBuf::from("/home/user/.rustup/toolchains/stable")),
        targets: strings(targets),
    }
}

fn toolchain(platform: Platform) -> Toolchain {
    Toolchain {
        platform,
        rust: None,
        rustup: None,
        c_compiler: Some(tool("/usr/bin/cc", "cc (GCC) 15.2.1")),
        cxx_compiler: Some(tool("/usr/bin/c++", "c++ (GCC) 15.2.1")),
        cross_compiler: None,
        missing_libraries: Vec::new(),
        package_manager: Some(PackageManager::Pacman),
    }
}

#[test]
fn parses_rustup_checksums() {
    assert_eq!(parse_checksum(&format!("{HASH} *./rustup-init\n"), "rustup-init").as_deref(), Some(HASH));
    assert_eq!(parse_checksum(&format!("{HASH}\n"), "rustup-init.exe").as_deref(), Some(HASH));
    assert_eq!(parse_checksum(&format!("{}  rustup-init\n", HASH.to_ascii_uppercase()), "rustup-init").as_deref(), Some(HASH));
    assert_eq!(parse_checksum(&format!("{HASH} *./rustup-init"), "rustup-init.exe"), None);
    assert_eq!(parse_checksum("not-a-hash *./rustup-init", "rustup-init"), None);
    assert_eq!(parse_checksum(&HASH[..60], "rustup-init"), None);
    assert_eq!(parse_checksum("", "rustup-init"), None);
}

#[test]
fn builds_rustup_init_arguments() {
    assert_eq!(init_args(Platform::Linux, true), strings(&["-y", "--profile", "minimal", "--default-toolchain", "stable"]));
    assert_eq!(init_args(Platform::Linux, false), strings(&["-y", "--profile", "minimal", "--default-toolchain", "stable", "--no-modify-path"]));
    assert_eq!(init_args(Platform::Windows, true), strings(&["-y", "--default-host", "x86_64-pc-windows-gnu", "--profile", "minimal", "--default-toolchain", "stable"]));
    assert_eq!(init_name(Platform::Linux), "rustup-init");
    assert_eq!(init_name(Platform::Windows), "rustup-init.exe");
    assert_eq!(init_url("https://static.rust-lang.org/rustup/dist/", Platform::Linux), "https://static.rust-lang.org/rustup/dist/x86_64-unknown-linux-gnu/rustup-init");
    assert_eq!(init_url("https://static.rust-lang.org/rustup/dist", Platform::Windows), "https://static.rust-lang.org/rustup/dist/x86_64-pc-windows-gnu/rustup-init.exe");
    assert_eq!(
        toolchain_commands(Platform::Windows),
        vec![strings(&["toolchain", "install", "stable-x86_64-pc-windows-gnu", "--profile", "minimal"]), strings(&["default", "stable-x86_64-pc-windows-gnu"])]
    );
    assert_eq!(toolchain_commands(Platform::Linux)[1], strings(&["default", "stable"]));
    assert_eq!(target_command(&strings(&["x86_64-pc-windows-gnu"])), strings(&["target", "add", "x86_64-pc-windows-gnu"]));
}

#[test]
fn only_downloads_rustup_over_https() {
    assert!(check_url("https://static.rust-lang.org/rustup/dist/x86_64-unknown-linux-gnu/rustup-init").is_ok());
    assert!(check_url("HTTPS://static.rust-lang.org/x").is_ok());
    assert!(check_url("http://127.0.0.1:4000/dist/rustup-init").is_ok());
    assert!(check_url("http://localhost:4000/dist/rustup-init").is_ok());
    assert!(check_url("http://static.rust-lang.org/rustup/dist/rustup-init").is_err());
    assert!(check_url("http://127.0.0.1.example.com/rustup-init").is_err());
    assert!(check_url("ftp://example.com/rustup-init").is_err());
    assert!(check_url("file:///tmp/rustup-init").is_err());
}

#[test]
fn reads_distributions() {
    assert_eq!(parse_os_release("NAME=\"Ubuntu\"\nID=ubuntu\nID_LIKE=debian\n"), Some(PackageManager::Apt));
    assert_eq!(parse_os_release("NAME=\"CachyOS Linux\"\nID=cachyos\nID_LIKE=arch\n"), Some(PackageManager::Pacman));
    assert_eq!(parse_os_release("ID=fedora\nVERSION_ID=41\n"), Some(PackageManager::Dnf));
    assert_eq!(parse_os_release("ID=\"opensuse-tumbleweed\"\nID_LIKE=\"opensuse suse\"\n"), Some(PackageManager::Zypper));
    assert_eq!(parse_os_release("ID=somethingnew\nID_LIKE=\"ubuntu debian\"\n"), Some(PackageManager::Apt));
    assert_eq!(parse_os_release("ID=nixos\n"), None);
    assert_eq!(parse_os_release(""), None);
    assert!(PackageManager::ALL.iter().all(|manager| manager.build_tools().starts_with("sudo ") && manager.mingw().starts_with("sudo ")));
}

#[cfg(unix)]
fn write_script(path: &Path, body: &str) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, format!("#!/bin/sh\n{body}\n")).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

#[cfg(unix)]
#[test]
fn locates_programs_on_path_and_in_cargo_home() {
    use std::os::unix::fs::PermissionsExt;
    let scratch = Scratch::new("locate");
    let first = scratch.path().join("first");
    let second = scratch.path().join("second");
    let cargo_bin = scratch.path().join("cargo-home").join("bin");
    write_script(&second.join("cc"), "true");
    write_script(&cargo_bin.join("cargo"), "true");
    write_script(&cargo_bin.join("cc"), "true");
    std::fs::create_dir_all(&first).unwrap();
    std::fs::write(first.join("cc"), "not executable").unwrap();
    std::fs::set_permissions(first.join("cc"), std::fs::Permissions::from_mode(0o644)).unwrap();
    let path = vec![first.clone(), second.clone()];
    let extra = vec![cargo_bin.clone()];
    assert_eq!(locate_in("cc", &path, &extra), Some((second.join("cc"), true)));
    assert_eq!(locate_in("cargo", &path, &extra), Some((cargo_bin.join("cargo"), false)));
    assert_eq!(locate_in("rustc", &path, &extra), None);
    assert_eq!(joined_path(std::slice::from_ref(&second), &path), None);
    let joined = joined_path(std::slice::from_ref(&cargo_bin), &path).unwrap();
    assert_eq!(std::env::split_paths(&joined).collect::<Vec<_>>(), vec![cargo_bin, first, second]);
}

#[test]
fn finds_installed_targets() {
    let scratch = Scratch::new("sysroot");
    let rustlib = scratch.path().join("lib").join("rustlib");
    for target in ["x86_64-unknown-linux-gnu", "x86_64-pc-windows-gnu"] {
        std::fs::create_dir_all(rustlib.join(target).join("lib")).unwrap();
    }
    std::fs::create_dir_all(rustlib.join("etc")).unwrap();
    std::fs::create_dir_all(rustlib.join("aarch64-apple-darwin")).unwrap();
    std::fs::write(rustlib.join("components"), "rustc\n").unwrap();
    assert_eq!(installed_targets(scratch.path()), strings(&["x86_64-pc-windows-gnu", "x86_64-unknown-linux-gnu"]));
    assert!(installed_targets(&scratch.path().join("missing")).is_empty());
}

#[test]
fn plans_the_rust_setup() {
    let mut linux = toolchain(Platform::Linux);
    assert_eq!(linux.rust_plan(), RustPlan::Install);
    assert!(linux.rust_plan().needs_action());
    linux.rustup = Some(tool("/home/user/.cargo/bin/rustup", "rustup 1.29.1"));
    assert_eq!(linux.rust_plan(), RustPlan::Toolchain { rustup: PathBuf::from("/home/user/.cargo/bin/rustup") });
    linux.rust = Some(rust(&["x86_64-unknown-linux-gnu"]));
    assert_eq!(linux.rust_plan(), RustPlan::Ready);
    assert!(!linux.rust_plan().needs_action());
    let mut unknown_sysroot = rust(&[]);
    unknown_sysroot.sysroot = None;
    linux.rust = Some(unknown_sysroot);
    assert_eq!(linux.rust_plan(), RustPlan::Ready);

    let mut windows = toolchain(Platform::Windows);
    windows.rust = Some(rust(&["x86_64-pc-windows-msvc"]));
    windows.rustup = Some(tool("C:\\Users\\me\\.cargo\\bin\\rustup.exe", "rustup 1.29.1"));
    assert_eq!(windows.rust_plan(), RustPlan::Targets { rustup: PathBuf::from("C:\\Users\\me\\.cargo\\bin\\rustup.exe"), targets: strings(&["x86_64-pc-windows-gnu"]) });
    windows.rustup = None;
    assert!(matches!(windows.rust_plan(), RustPlan::Manual(message) if message.contains("x86_64-pc-windows-gnu")));
    windows.rust = Some(rust(&["x86_64-pc-windows-gnu", "x86_64-pc-windows-msvc"]));
    assert_eq!(windows.rust_plan(), RustPlan::Ready);
    assert!(RustPlan::Install.describe(Platform::Windows).contains("x86_64-pc-windows-gnu"));
}

#[test]
fn lists_requirements_with_fixes() {
    let mut linux = toolchain(Platform::Linux);
    let requirements = linux.requirements();
    assert_eq!(requirements.len(), 3);
    assert!(!requirements[0].ok() && requirements[0].required && requirements[0].link.is_some());
    assert!(requirements[1].ok());
    assert!(!requirements[2].required);
    assert_eq!(linux.missing_required().len(), 1);

    linux.rust = Some(rust(&["x86_64-unknown-linux-gnu"]));
    linux.cxx_compiler = None;
    linux.missing_libraries = strings(&["ALSA (alsa)"]);
    let requirements = linux.requirements();
    let system = &requirements[1];
    assert!(!system.ok());
    assert!(system.missing.contains("C++ compiler") && system.missing.contains("ALSA"));
    assert_eq!(system.hints.len(), 1);
    assert!(system.hints[0].command.starts_with("sudo pacman -S"));
    let cross = &requirements[2];
    assert_eq!(cross.hints.len(), 2);
    assert_eq!(cross.hints[0].command, "rustup target add x86_64-pc-windows-gnu");
    assert_eq!(cross.hints[1].command, PackageManager::Pacman.mingw());

    linux.package_manager = None;
    assert_eq!(linux.requirements()[1].hints.len(), PackageManager::ALL.len());

    let mut windows = toolchain(Platform::Windows);
    windows.rust = Some(rust(&["x86_64-pc-windows-msvc"]));
    windows.c_compiler = None;
    let requirements = windows.requirements();
    assert!(requirements[0].ok());
    assert_eq!(requirements[1].name, "Rust target x86_64-pc-windows-gnu");
    assert_eq!(requirements[1].hints[0].command, "rustup target add x86_64-pc-windows-gnu");
    assert_eq!(requirements[2].name, "MinGW-w64 (gcc, g++)");
    assert!(!requirements[2].ok());
    assert_eq!(requirements[2].link, Some(("msys2.org", "https://www.msys2.org")));
}

#[test]
fn explains_how_to_get_cargo() {
    let linux = crate::toolchain::no_cargo_message(Platform::Linux);
    assert!(linux.contains("~/.cargo/bin") && linux.contains("Install Rust (rustup + cargo)") && linux.contains("--install-rust") && linux.contains("https://rustup.rs"));
    assert!(crate::toolchain::no_cargo_message(Platform::Windows).contains("%USERPROFILE%\\.cargo\\bin"));
}

#[cfg(unix)]
mod install {
    use std::collections::HashMap;
    use std::path::Path;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::{Duration, Instant};

    use super::write_script;
    use crate::checksum::hex;
    use crate::install::{Event, Stage};
    use crate::platform::Platform;
    use crate::rustup::{RustOptions, setup};
    use crate::tests::{Scratch, Server, serve};
    use crate::toolchain::RustPlan;

    const STUB_TOOLS: &str = r#"mkdir -p "$CARGO_HOME/bin" "$RUSTUP_HOME/toolchains/stable-x86_64-unknown-linux-gnu"
printf '#!/bin/sh\necho "cargo 1.99.0 (stub)"\n' > "$CARGO_HOME/bin/cargo"
printf '#!/bin/sh\necho "rustc 1.99.0 (stub)"\n' > "$CARGO_HOME/bin/rustc"
chmod +x "$CARGO_HOME/bin/cargo" "$CARGO_HOME/bin/rustc"
echo "export PATH" > "$CARGO_HOME/env""#;

    fn sha256(bytes: &[u8]) -> String {
        use sha2::{Digest, Sha256};
        hex(&Sha256::digest(bytes))
    }

    fn rustup_server(script: &str, listed: Option<String>) -> Server {
        let script = format!("#!/bin/sh\n{script}\n").into_bytes();
        let hash = listed.unwrap_or_else(|| sha256(&script));
        serve(move |_| {
            HashMap::from([
                (String::from("/dist/x86_64-unknown-linux-gnu/rustup-init"), script),
                (String::from("/dist/x86_64-unknown-linux-gnu/rustup-init.sha256"), format!("{hash} *./rustup-init\n").into_bytes()),
            ])
        })
    }

    fn options(scratch: &Path, server: &Server) -> RustOptions {
        RustOptions {
            platform: Platform::Linux,
            dist: format!("{}/dist", server.base),
            cargo_home: scratch.join("cargo"),
            rustup_home: scratch.join("rustup"),
            set_homes: true,
            modify_path: true,
            work: scratch.join("work"),
            record: Some(scratch.join("rust.json")),
        }
    }

    fn run(plan: &RustPlan, options: &RustOptions) -> (crate::Result<crate::RustOutcome>, Vec<Event>) {
        let mut events = Vec::new();
        let result = setup(plan, options, &mut |event| events.push(event), &AtomicBool::new(false));
        (result, events)
    }

    fn notes(events: &[Event]) -> Vec<String> {
        events.iter().filter_map(|event| if let Event::Note(note) = event { Some(note.clone()) } else { None }).collect()
    }

    #[test]
    fn installs_rust_with_a_verified_rustup_init() {
        let scratch = Scratch::new("rust-install");
        let server = rustup_server(&format!("echo \"$@\" > \"$CARGO_HOME.args\"\n{STUB_TOOLS}\necho \"info: downloading component 'cargo'\"\necho \"info: default toolchain set to 'stable'\" >&2"), None);
        let options = options(scratch.path(), &server);
        let (result, events) = run(&RustPlan::Install, &options);
        let outcome = result.unwrap();
        assert_eq!(outcome.cargo.unwrap().version, "cargo 1.99.0 (stub)");
        assert_eq!(std::fs::read_to_string(scratch.path().join("cargo.args")).unwrap().trim(), "-y --profile minimal --default-toolchain stable");
        let notes = notes(&events);
        assert!(notes.iter().any(|note| note.starts_with("rustup-init matches its published SHA-256")));
        assert!(notes.contains(&String::from("info: downloading component 'cargo'")));
        assert!(notes.contains(&String::from("info: default toolchain set to 'stable'")));
        assert!(notes.iter().any(|note| note == "Rust is ready: cargo 1.99.0 (stub)."));
        assert!(events.iter().any(|event| matches!(event, Event::Stage(Stage::Rust, message) if message.starts_with("Downloading rustup-init"))));
        assert!(events.iter().any(|event| matches!(event, Event::Progress { .. })));
        assert!(!options.work.exists());
        let record_file = options.record.clone().unwrap();
        let record = crate::rustup::read_record(&record_file).unwrap();
        assert_eq!((record.cargo_home.as_path(), record.rustup_home.as_path()), (options.cargo_home.as_path(), options.rustup_home.as_path()));

        let uninstalled = scratch.path().join("uninstalled");
        std::fs::write(options.cargo_home.join("bin").join("rustup"), format!("#!/bin/sh\necho \"$@\" > '{}'\n", uninstalled.display())).unwrap();
        std::fs::set_permissions(options.cargo_home.join("bin").join("rustup"), std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        let removed = crate::rustup::remove_recorded(&record_file, &mut |_| {}, &AtomicBool::new(false)).unwrap();
        assert_eq!(std::fs::read_to_string(&uninstalled).unwrap().trim(), "self uninstall -y");
        assert!(removed.contains(&options.cargo_home));
        assert!(!options.cargo_home.exists() && !options.rustup_home.exists() && !record_file.exists());

        let (result, _) = run(&RustPlan::Install, &options);
        result.unwrap();
        std::fs::remove_file(&record_file).unwrap();
        std::fs::create_dir_all(&options.cargo_home).unwrap();
        let existing = super::install::options(scratch.path(), &server);
        let (result, _) = run(&RustPlan::Install, &existing);
        assert!(!result.unwrap().fresh);
        assert!(!record_file.exists());
    }

    #[test]
    fn refuses_a_tampered_rustup_init() {
        let scratch = Scratch::new("rust-tampered");
        let marker = scratch.path().join("ran");
        let server = rustup_server(&format!("touch '{}'\n{STUB_TOOLS}", marker.display()), Some("f".repeat(64)));
        let options = options(scratch.path(), &server);
        let (result, _) = run(&RustPlan::Install, &options);
        let error = result.unwrap_err().to_string();
        assert!(error.contains("tampered"), "{error}");
        assert!(!marker.exists());
        assert!(!options.cargo_home.exists() && !options.rustup_home.exists());
        assert!(!options.work.exists());

        let missing = serve(|_| HashMap::new());
        let (result, _) = run(&RustPlan::Install, &super::install::options(scratch.path(), &missing));
        assert!(result.unwrap_err().to_string().contains("Not found"));
        assert!(!marker.exists());
    }

    #[test]
    fn rolls_back_a_failed_fresh_install() {
        let scratch = Scratch::new("rust-failed");
        let uninstalled = scratch.path().join("uninstalled");
        let script = format!(
            "{STUB_TOOLS}\nprintf '#!/bin/sh\\necho \"$@\" > \"{}\"\\n' > \"$CARGO_HOME/bin/rustup\"\nchmod +x \"$CARGO_HOME/bin/rustup\"\necho 'error: could not download component rustc' >&2\nexit 3",
            uninstalled.display()
        );
        let server = rustup_server(&script, None);
        let options = options(scratch.path(), &server);
        let (result, events) = run(&RustPlan::Install, &options);
        let error = result.unwrap_err().to_string();
        assert!(error.contains("exit code 3") && error.contains("could not download component rustc"), "{error}");
        assert_eq!(std::fs::read_to_string(&uninstalled).unwrap().trim(), "self uninstall -y");
        assert!(!options.cargo_home.exists() && !options.rustup_home.exists());
        assert!(notes(&events).iter().any(|note| note.starts_with("Removed everything")));
    }

    #[test]
    fn cancelling_keeps_files_that_were_there_before() {
        let scratch = Scratch::new("rust-cancel");
        let args = scratch.path().join("args");
        let uninstalled = scratch.path().join("uninstalled");
        let script = format!(
            "echo \"$@\" > '{}'\n{STUB_TOOLS}\nprintf '#!/bin/sh\\ntouch \"{}\"\\n' > \"$CARGO_HOME/bin/rustup\"\nchmod +x \"$CARGO_HOME/bin/rustup\"\necho 'info: installing component rustc'\nexec sleep 30",
            args.display(),
            uninstalled.display()
        );
        let server = rustup_server(&script, None);
        let options = options(scratch.path(), &server);
        std::fs::create_dir_all(options.cargo_home.join("registry")).unwrap();
        std::fs::write(options.cargo_home.join("registry").join("keep.txt"), "cache").unwrap();
        write_script(&options.cargo_home.join("bin").join("user-tool"), "true");
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        let started = Instant::now();
        let result = setup(
            &RustPlan::Install,
            &options,
            &mut |event| {
                if matches!(&event, Event::Note(note) if note == "info: installing component rustc") {
                    flag.store(true, Ordering::Relaxed);
                }
            },
            &cancel,
        );
        assert!(result.unwrap_err().is_cancelled());
        assert!(started.elapsed() < Duration::from_secs(20));
        assert!(std::fs::read_to_string(&args).unwrap().contains("--no-modify-path"));
        assert!(!uninstalled.exists());
        let cargo = &options.cargo_home;
        assert!(cargo.join("registry").join("keep.txt").is_file());
        assert!(cargo.join("bin").join("user-tool").is_file());
        assert!(!cargo.join("bin").join("cargo").exists() && !cargo.join("bin").join("rustup").exists() && !cargo.join("env").exists());
        assert!(!options.rustup_home.exists());
        assert!(!options.work.exists());
    }

    #[test]
    fn installs_toolchains_and_targets_with_an_existing_rustup() {
        let scratch = Scratch::new("rust-rustup");
        let server = serve(|_| HashMap::new());
        let options = options(scratch.path(), &server);
        let log = scratch.path().join("rustup.log");
        let sysroot = options.rustup_home.join("toolchains").join("stable-x86_64-unknown-linux-gnu");
        let rustlib = sysroot.join("lib").join("rustlib");
        std::fs::create_dir_all(rustlib.join("x86_64-unknown-linux-gnu").join("lib")).unwrap();
        let bin = options.cargo_home.join("bin");
        write_script(&bin.join("cargo"), "echo 'cargo 1.99.0 (stub)'");
        write_script(&bin.join("rustc"), &format!("echo '{}'", sysroot.display()));
        let rustup = bin.join("rustup");
        write_script(
            &rustup,
            &format!(
                "echo \"$@\" >> '{}'\nif [ \"$1\" = target ]; then mkdir -p '{}/x86_64-pc-windows-gnu/lib'; touch '{}/manifest-rust-std-x86_64-pc-windows-gnu'; echo 'error: component download failed' >&2; exit 1; fi",
                log.display(),
                rustlib.display(),
                rustlib.display()
            ),
        );
        let (result, _) = run(&RustPlan::Toolchain { rustup: rustup.clone() }, &options);
        assert_eq!(result.unwrap().cargo.unwrap().version, "cargo 1.99.0 (stub)");
        assert_eq!(std::fs::read_to_string(&log).unwrap(), "toolchain install stable --profile minimal\ndefault stable\n");

        let plan = RustPlan::Targets { rustup: rustup.clone(), targets: vec![String::from("x86_64-pc-windows-gnu")] };
        let (result, _) = run(&plan, &options);
        let error = result.unwrap_err().to_string();
        assert!(error.contains("rustup target failed") && error.contains("component download failed"), "{error}");
        assert!(std::fs::read_to_string(&log).unwrap().ends_with("target add x86_64-pc-windows-gnu\n"));
        assert!(rustlib.join("x86_64-unknown-linux-gnu").join("lib").is_dir());
        assert!(!rustlib.join("x86_64-pc-windows-gnu").exists());
        assert!(!rustlib.join("manifest-rust-std-x86_64-pc-windows-gnu").exists());
    }

    #[test]
    #[ignore]
    fn downloads_the_real_rustup_init() {
        let scratch = Scratch::new("rust-real");
        let mut options = RustOptions::new().unwrap();
        options.work = scratch.path().join("work");
        let mut events = Vec::new();
        let init = crate::rustup::fetch_init(&options, &mut |event| events.push(event), &AtomicBool::new(false)).unwrap();
        let output = std::process::Command::new(&init).arg("--help").output().unwrap();
        let help = String::from_utf8_lossy(&output.stdout);
        println!("{}", notes(&events).join("\n"));
        println!("{}", help.lines().take(30).collect::<Vec<_>>().join("\n"));
        assert!(output.status.success());
        for flag in ["--default-host", "--default-toolchain", "--profile", "--no-modify-path", "-y"] {
            assert!(help.contains(flag), "{flag}");
        }
    }
}
