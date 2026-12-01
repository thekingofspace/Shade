use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

use shade_update::layout::{self, check_folder};
use shade_update::{Event, InstallDir, InstallOptions, Platform, Release, Repository, ShortcutChoice, ShortcutDirs, format_size};

pub const USAGE: &str = "usage: shade_installer [--dir <folder>] [--install | --update | --uninstall | --check] [--no-desktop] [--no-menu] [--no-command] [--keep-old] [--force] [--yes] [--launch]

Without --install, --update, --uninstall or --check it opens the installer window.
  --dir <folder>   install folder (default: the existing install, else ~/.local/share/shade or %LOCALAPPDATA%\\Shade)
  --install        install or update the latest release into the folder
  --update         update an existing install when a newer release exists
  --uninstall      remove the install in the folder and its shortcuts
  --check          print the latest release and the installed version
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
}

pub fn parse(arguments: &[String]) -> Result<Options, String> {
    let mut options = Options { mode: Mode::Window, dir: None, choice: ShortcutChoice::default(), keep_old: false, force: false, yes: false, launch: false };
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
                return Ok(());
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
            if options.launch {
                shade_update::launch(&install.studio(), &[]).map_err(|error| format!("Could not open Shade Studio: {error}"))?;
            }
            Ok(())
        }
    }
}
