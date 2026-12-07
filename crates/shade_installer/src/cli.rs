use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

use shade_update::layout::{self, check_folder};
use shade_update::toolchain::Requirement;
use shade_update::{Event, InstallDir, InstallOptions, Platform, Release, Repository, RustOptions, RustPlan, ShortcutChoice, ShortcutDirs, Toolchain, format_size};

pub const USAGE: &str = "usage: shade_installer [--dir <folder>] [--install | --update | --uninstall | --check] [--install-rust | --no-install-rust] [--no-desktop] [--no-menu] [--no-command] [--keep-old] [--force] [--yes] [--launch]

Without --install, --update, --uninstall or --check it opens the installer window.
  --dir <folder>   install folder (default: the existing install, else ~/.local/share/shade or %LOCALAPPDATA%\\Shade)
  --install        install or update the latest release into the folder
  --update         update an existing install when a newer release exists
  --uninstall      remove the install in the folder and its shortcuts
  --check          print the latest release, the installed version and what compiling games needs
  --install-rust   also install Rust (rustup + cargo), which Studio compiles games with; with --update it runs even when Shade is up to date
  --no-install-rust  don't install Rust (--install installs it when no working cargo is found)
  --no-desktop     no desktop shortcut
  --no-menu        no app menu or Start menu shortcut
  --no-command     no shade-studio command (Linux)
  --keep-old       when installing into a new folder, keep the previous install
  --force          reinstall even when the version is current
  --yes            install into a folder that isn't empty
  --launch         open Shade Studio afterwards";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Window,
    Install,
    Update,
    Uninstall,
    Check,
}

#[derive(Clone, Debug)]
pub struct Options {
    pub mode: Mode,
    pub dir: Option<PathBuf>,
    pub choice: ShortcutChoice,
    pub keep_old: bool,
    pub force: bool,
    pub yes: bool,
    pub launch: bool,
    pub rust: Option<bool>,
}

pub fn parse(arguments: &[String]) -> Result<Options, String> {
    let mut options = Options { mode: Mode::Window, dir: None, choice: ShortcutChoice::default(), keep_old: false, force: false, yes: false, launch: false, rust: None };
    let mut arguments = arguments.iter();
    while let Some(argument) = arguments.next() {
        let mut set_mode = |mode: Mode| {
            if options.mode != Mode::Window && options.mode != mode {
                return Err(String::from("Pick one of --install, --update, --uninstall and --check."));
            }
            options.mode = mode;
            Ok(())
        };
        match argument.as_str() {
            "--dir" => options.dir = Some(PathBuf::from(arguments.next().ok_or("--dir needs a folder")?)),
            "--install" => set_mode(Mode::Install)?,
            "--update" => set_mode(Mode::Update)?,
            "--uninstall" => set_mode(Mode::Uninstall)?,
            "--check" => set_mode(Mode::Check)?,
            "--no-desktop" => options.choice.desktop = false,
            "--no-menu" => options.choice.menu = false,
            "--no-command" => options.choice.command = false,
            "--keep-old" => options.keep_old = true,
            "--force" => options.force = true,
            "--yes" => options.yes = true,
            "--launch" => options.launch = true,
            "--install-rust" | "--no-install-rust" => {
                let wanted = argument == "--install-rust";
                if options.rust == Some(!wanted) {
                    return Err(String::from("Pick one of --install-rust and --no-install-rust."));
                }
                options.rust = Some(wanted);
            }
            "-h" | "--help" => return Err(String::from("Shade installer")),
            other => match other.strip_prefix("--dir=") {
                Some(folder) => options.dir = Some(PathBuf::from(folder)),
                None => return Err(format!("Unknown option {other}")),
            },
        }
    }
    if let Some(dir) = &options.dir {
        options.dir = Some(std::path::absolute(dir).map_err(|error| format!("{}: {error}", dir.display()))?);
    }
    Ok(options)
}

#[cfg(windows)]
pub fn attach_console() {
    const ATTACH_PARENT_PROCESS: u32 = u32::MAX;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn AttachConsole(process: u32) -> i32;
    }
    unsafe {
        AttachConsole(ATTACH_PARENT_PROCESS);
    }
}

#[cfg(not(windows))]
pub fn attach_console() {}

#[derive(Default)]
struct Printer {
    percent: Option<u64>,
}

impl Printer {
    fn event(&mut self, event: Event) {
        match event {
            Event::Stage(_, message) => {
                self.percent = None;
                println!("{message}...");
            }
            Event::Note(note) => println!("  {note}"),
            Event::Progress { done, total } => match total.filter(|total| *total > 0) {
                Some(total) => {
                    let percent = done * 100 / total / 10 * 10;
                    if self.percent != Some(percent) {
                        self.percent = Some(percent);
                        println!("  {percent}% ({} of {})", format_size(done), format_size(total));
                    }
                }
                None => {
                    let step = done / (16 * 1024 * 1024);
                    if self.percent != Some(step) {
                        self.percent = Some(step);
                        println!("  {}", format_size(done));
                    }
                }
            },
        }
    }
}

fn latest(repository: &Repository) -> Result<Release, String> {
    let release = shade_update::github::fetch_latest(repository).map_err(|error| error.to_string())?;
    if !release.is_stable() {
        return Err(format!("The latest release ({}) is a prerelease, so it is not installed.", release.tag));
    }
    Ok(release)
}

fn newer_installer(release: &Release) {
    if release.offers_update(shade_update::VERSION)
        && let Some(asset) = release.installer(Platform::current())
    {
        println!("A newer installer ({}) is available: {}", release.version, asset.url);
    }
}

pub fn run(options: Options) -> i32 {
    match run_mode(options) {
        Ok(()) => 0,
        Err(message) => {
            eprintln!("{message}");
            1
        }
    }
}

fn run_mode(options: Options) -> Result<(), String> {
    let repository = Repository::from_env();
    let root = options.dir.clone().or_else(InstallDir::preferred_root).ok_or("Could not work out where to install Shade. Pass --dir <folder>.")?;
    let install = InstallDir::new(&root);
    if install.is_installed() {
        install.clean_trash();
    }
    match options.mode {
        Mode::Window => Ok(()),
        Mode::Check => {
            let release = latest(&repository)?;
            println!("Latest release: Shade {} ({}, published {})", release.version, release.tag, release.published_date());
            match install.version() {
                Some(version) if release.offers_update(&version) => println!("Installed in {}: {version} (Shade {} is available)", root.display(), release.version),
                Some(version) => println!("Installed in {}: {version} (up to date)", root.display()),
                None => println!("Not installed in {}", root.display()),
            }
            newer_installer(&release);
            print_requirements(&Toolchain::detect(), false);
            Ok(())
        }
        Mode::Uninstall => {
            let dirs = ShortcutDirs::detect();
            let mut printer = Printer::default();
            let removed = shade_update::uninstall(&install, &dirs, &mut |event| printer.event(event)).map_err(|error| error.to_string())?;
            for path in removed {
                println!("Removed {}", path.display());
            }
            println!("Shade was removed from {}. Projects and Studio settings were kept.", root.display());
            Ok(())
        }
        Mode::Install | Mode::Update => {
            let check = check_folder(&root);
            if let Some(reason) = check.blocked() {
                return Err(reason);
            }
            if check.needs_confirmation() && !options.yes {
                return Err(format!("{} isn't empty and doesn't hold a Shade install. Pass --yes to install into it anyway.", root.display()));
            }
            if options.mode == Mode::Update && !install.is_installed() {
                return Err(format!("There is no Shade install in {}. Use --install.", root.display()));
            }
            let release = latest(&repository)?;
            newer_installer(&release);
            if options.mode == Mode::Update
                && !options.force
                && let Some(installed) = install.version()
                && !release.offers_update(&installed)
            {
                println!("Shade {installed} in {} is up to date.", root.display());
                return finish_rust(&options);
            }
            let previous = layout::remembered_root().filter(|old| old != &root && InstallDir::new(old).is_installed());
            let mut install_options = InstallOptions::new(install.clone());
            install_options.force = options.force;
            if options.mode == Mode::Install {
                install_options.shortcuts = Some((options.choice, ShortcutDirs::detect()));
            }
            let mut printer = Printer::default();
            let outcome = shade_update::install(&install_options, &release, &mut |event| printer.event(event), &AtomicBool::new(false)).map_err(|error| error.to_string())?;
            if let Some(old) = previous
                && !options.keep_old
            {
                let removed = shade_update::install::retire(&InstallDir::new(&old), &install, &ShortcutDirs::detect(), &mut |event| printer.event(event)).map_err(|error| error.to_string())?;
                if !removed.is_empty() {
                    println!("Moved the install from {} to {}.", old.display(), root.display());
                }
            }
            if let Err(error) = layout::remember_root(Some(&root)) {
                println!("  Could not remember the install folder: {error}");
            }
            if outcome.replaced {
                println!("Installed Shade {} in {} ({} files).", outcome.version, root.display(), outcome.files.len());
                if let Some(method) = outcome.source {
                    println!("Engine source: {} (fetched with {}).", install.source().display(), method.label());
                }
            }
            for shortcut in &outcome.shortcuts {
                println!("Shortcut: {}", shortcut.display());
            }
            if shade_update::running::studio_running(&install) {
                println!("Shade Studio is running from this folder. Restart it to load Shade {}.", outcome.version);
            }
            let rust = finish_rust(&options);
            if options.launch {
                shade_update::launch(&install.studio(), &[]).map_err(|error| format!("Could not open Shade Studio: {error}"))?;
            }
            rust
        }
    }
}

fn print_requirement(requirement: &Requirement) {
    match &requirement.found {
        Some(found) => println!("  {}: {found}", requirement.name),
        None => {
            println!("  {}: missing. {}", requirement.name, requirement.missing);
            for hint in &requirement.hints {
                println!("      {}: {}", hint.label, hint.command);
            }
            if let Some((_, url)) = requirement.link {
                println!("      See {url}");
            }
        }
    }
}

fn print_requirements(toolchain: &Toolchain, missing_only: bool) {
    let requirements: Vec<Requirement> = toolchain.requirements().into_iter().filter(|requirement| !missing_only || (requirement.required && !requirement.ok())).collect();
    if requirements.is_empty() {
        return;
    }
    println!("{}", if missing_only { "Compiling games in Studio still needs:" } else { "Compiling games needs:" });
    for requirement in &requirements {
        print_requirement(requirement);
    }
    if !missing_only && toolchain.rust_plan().needs_action() {
        println!("  To set up Rust: shade_installer --update --install-rust");
    }
}

fn finish_rust(options: &Options) -> Result<(), String> {
    let toolchain = Toolchain::detect();
    let plan = toolchain.rust_plan();
    let wanted = options.rust.unwrap_or(options.mode == Mode::Install && plan.needs_action());
    let result = if wanted { install_rust(&plan, options.rust.is_none()) } else { Ok(()) };
    let toolchain = if wanted { Toolchain::detect() } else { toolchain };
    if !wanted && toolchain.rust.is_none() {
        println!("Rust (cargo) was not found. Studio needs it to compile games: run shade_installer --update --install-rust, or see {}.", shade_update::toolchain::RUSTUP_SITE);
    }
    print_requirements(&toolchain, true);
    result
}

fn install_rust(plan: &RustPlan, automatic: bool) -> Result<(), String> {
    let platform = Platform::current();
    match plan {
        RustPlan::Ready => {
            println!("Rust is already installed.");
            return Ok(());
        }
        RustPlan::Manual(message) => return Err(message.clone()),
        _ => {}
    }
    if automatic {
        println!("Rust (cargo) is needed to compile games. {} Pass --no-install-rust to skip this.", plan.describe(platform));
    } else {
        println!("{}", plan.describe(platform));
    }
    let rust_options = RustOptions::new().map_err(|error| error.to_string())?;
    let mut printer = Printer::default();
    match shade_update::rustup::setup(plan, &rust_options, &mut |event| printer.event(event), &AtomicBool::new(false)) {
        Ok(outcome) => {
            for note in &outcome.notes {
                println!("  {note}");
            }
            Ok(())
        }
        Err(error) => Err(format!("Rust could not be installed: {error}")),
    }
}

#[cfg(test)]
mod tests {
    use super::{Mode, parse};

    fn arguments(list: &[&str]) -> Vec<String> {
        list.iter().map(|item| item.to_string()).collect()
    }

    #[test]
    fn parses_the_rust_options() {
        assert_eq!(parse(&arguments(&["--install"])).unwrap().rust, None);
        let options = parse(&arguments(&["--update", "--install-rust"])).unwrap();
        assert_eq!((options.mode, options.rust), (Mode::Update, Some(true)));
        let options = parse(&arguments(&["--no-install-rust", "--install"])).unwrap();
        assert_eq!((options.mode, options.rust), (Mode::Install, Some(false)));
        assert_eq!(parse(&arguments(&["--install-rust"])).unwrap().mode, Mode::Window);
        assert_eq!(parse(&arguments(&["--install-rust", "--install-rust"])).unwrap().rust, Some(true));
        assert!(parse(&arguments(&["--install-rust", "--no-install-rust"])).is_err());
        assert!(parse(&arguments(&["--rust"])).is_err());
    }
}
