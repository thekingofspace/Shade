use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

use shade_update::layout::{self, check_folder};
use shade_update::manage::{self, Component};
use shade_update::toolchain::Requirement;
use shade_update::{Event, InstallDir, InstallOptions, Platform, Release, Repository, RustOptions, RustPlan, ShortcutChoice, ShortcutDirs, Toolchain, format_size};

pub const USAGE: &str = "usage: shade_installer [--dir <folder>] [<action>] [--components <list>] [options]

Components: studio (Shade Studio, the player, the server and the engine source), sar (the shade-sar
command that builds .sar mod archives) and rust (rustup + cargo, which Studio compiles games with).
Without an action it opens the installer window.

Actions:
  --install                  install the chosen components into the folder; installed ones are updated
  --update [<component>|all] update what is installed (all when no component is given)
  --remove <component>       remove studio, sar or rust (Rust only when Shade installed it)
  --uninstall                remove everything Shade installed: Studio, shade-sar and a Rust that Shade installed
  --check                    print the latest release, each component's state and what compiling games needs
  --install-sar              add shade-sar, matching the installed Studio (same as --install --components sar)
  --uninstall-sar            same as --remove sar

Choosing components for --install (default: studio, plus rust when no working cargo is found):
  --components <list>        comma-separated, for example studio,sar or sar
  --with-sar, --no-sar       add or leave out shade-sar
  --install-rust             also set up Rust; with --update it runs even when Shade is up to date
  --no-install-rust          don't set up Rust

Options:
  --dir <folder>   install folder (default: the existing install, else ~/.local/share/shade or %LOCALAPPDATA%\\Shade)
  --keep-rust      with --uninstall, keep the Rust that Shade installed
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
    Remove,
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
    pub studio: Option<bool>,
    pub sar: Option<bool>,
    pub target: Option<Component>,
    pub keep_rust: bool,
}

impl Options {
    fn new() -> Self {
        Self {
            mode: Mode::Window,
            dir: None,
            choice: ShortcutChoice::default(),
            keep_old: false,
            force: false,
            yes: false,
            launch: false,
            rust: None,
            studio: None,
            sar: None,
            target: None,
            keep_rust: false,
        }
    }

    fn set_mode(&mut self, mode: Mode) -> Result<(), String> {
        if self.mode != Mode::Window && self.mode != mode {
            return Err(String::from("Pick one of --install, --update, --remove, --uninstall and --check."));
        }
        self.mode = mode;
        Ok(())
    }

    fn set_flag(slot: &mut Option<bool>, value: bool, names: &str) -> Result<(), String> {
        if *slot == Some(!value) {
            return Err(format!("Pick one of {names}."));
        }
        *slot = Some(value);
        Ok(())
    }

    fn set_target(&mut self, target: Option<Component>) -> Result<(), String> {
        if self.target.is_some() && target.is_some() && self.target != target {
            return Err(String::from("Name one component."));
        }
        self.target = self.target.or(target);
        Ok(())
    }
}

pub fn parse(arguments: &[String]) -> Result<Options, String> {
    let mut options = Options::new();
    let mut arguments = arguments.iter().peekable();
    while let Some(argument) = arguments.next() {
        match argument.as_str() {
            "--dir" => options.dir = Some(PathBuf::from(arguments.next().ok_or("--dir needs a folder")?)),
            "--install" => options.set_mode(Mode::Install)?,
            "--update" => {
                options.set_mode(Mode::Update)?;
                if let Some(next) = arguments.next_if(|next| !next.starts_with('-')) {
                    let target = if next.eq_ignore_ascii_case("all") { None } else { Some(Component::parse(next).ok_or_else(|| format!("Unknown component {next}. Use studio, sar, rust or all."))?) };
                    options.set_target(target)?;
                }
            }
            "--remove" => {
                options.set_mode(Mode::Remove)?;
                let name = arguments.next().ok_or("--remove needs a component: studio, sar or rust")?;
                options.set_target(Some(Component::parse(name).ok_or_else(|| format!("Unknown component {name}. Use studio, sar or rust."))?))?;
            }
            "--uninstall" => options.set_mode(Mode::Uninstall)?,
            "--check" => options.set_mode(Mode::Check)?,
            "--install-sar" => {
                options.set_mode(Mode::Install)?;
                Options::set_flag(&mut options.sar, true, "--with-sar and --no-sar")?;
                if options.studio.is_none() {
                    options.studio = Some(false);
                }
            }
            "--uninstall-sar" => {
                options.set_mode(Mode::Remove)?;
                options.set_target(Some(Component::Sar))?;
            }
            "--components" => {
                let list = Component::parse_list(arguments.next().ok_or("--components needs a list such as studio,sar")?)?;
                options.studio = Some(list.contains(&Component::Studio));
                Options::set_flag(&mut options.sar, list.contains(&Component::Sar), "--with-sar and --no-sar")?;
                Options::set_flag(&mut options.rust, list.contains(&Component::Rust), "--install-rust and --no-install-rust")?;
            }
            "--with-sar" | "--no-sar" => Options::set_flag(&mut options.sar, argument == "--with-sar", "--with-sar and --no-sar")?,
            "--install-rust" | "--no-install-rust" => Options::set_flag(&mut options.rust, argument == "--install-rust", "--install-rust and --no-install-rust")?,
            "--keep-rust" => options.keep_rust = true,
            "--no-desktop" => options.choice.desktop = false,
            "--no-menu" => options.choice.menu = false,
            "--no-command" => options.choice.command = false,
            "--keep-old" => options.keep_old = true,
            "--force" => options.force = true,
            "--yes" => options.yes = true,
            "--launch" => options.launch = true,
            "-h" | "--help" => return Err(String::from("Shade installer")),
            other => match other.strip_prefix("--dir=").map(|folder| ("dir", folder)).or_else(|| other.strip_prefix("--components=").map(|list| ("components", list))) {
                Some(("dir", folder)) => options.dir = Some(PathBuf::from(folder)),
                Some((_, list)) => {
                    let list = Component::parse_list(list)?;
                    options.studio = Some(list.contains(&Component::Studio));
                    Options::set_flag(&mut options.sar, list.contains(&Component::Sar), "--with-sar and --no-sar")?;
                    Options::set_flag(&mut options.rust, list.contains(&Component::Rust), "--install-rust and --no-install-rust")?;
                }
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

fn shown(version: &str) -> String {
    if version.is_empty() { String::from("(unknown version)") } else { version.to_string() }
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
        Mode::Check => check(&install, &repository),
        Mode::Uninstall => uninstall_all(&options, &install),
        Mode::Remove => remove(&options, &install),
        Mode::Update => update(&options, &install, &repository),
        Mode::Install => install_components(&options, &install, &repository),
    }
}

fn check(install: &InstallDir, repository: &Repository) -> Result<(), String> {
    let release = latest(repository)?;
    let platform = Platform::current();
    let has_sar = release.sar(platform).is_some();
    println!("Latest release: Shade {} ({}, published {}){}", release.version, release.tag, release.published_date(), if has_sar { ", with shade-sar" } else { ", without shade-sar" });
    println!("Install folder: {}", install.root.display());
    let components = install.components();
    let available = manage::available(&components, &release, platform);
    match &components.studio {
        Some(version) if available.studio.is_some() => println!("  Shade Studio: {} (Shade {} is available)", shown(version), release.version),
        Some(version) => println!("  Shade Studio: {} (up to date)", shown(version)),
        None => println!("  Shade Studio: not installed"),
    }
    match (&components.sar, &available.sar) {
        (Some(version), Some(next)) => println!("  shade-sar: {} ({next} is available) at {}", shown(version), install.sar().display()),
        (Some(version), None) => println!("  shade-sar: {} (up to date) at {}", shown(version), install.sar().display()),
        (None, _) if has_sar => println!("  shade-sar: not installed (add it with --install-sar)"),
        (None, _) => println!("  shade-sar: not installed (the latest release has no shade-sar download)"),
    }
    let toolchain = Toolchain::detect();
    let by_shade = shade_update::rustup::installed_by_shade();
    match &toolchain.rust {
        Some(rust) => {
            let origin = if by_shade.is_some() { "installed by Shade" } else { "not installed by Shade" };
            let update = match toolchain.rustup.as_ref().and_then(|rustup| shade_update::rustup::check_update(&rustup.path, platform)) {
                Some(true) => ", rustup reports an update (--update rust)",
                Some(false) => ", up to date",
                None => "",
            };
            println!("  Rust: {} ({origin}{update})", rust.cargo.version);
        }
        None => println!("  Rust: not found (set it up with --update --install-rust)"),
    }
    newer_installer(&release);
    print_requirements(&toolchain, false);
    Ok(())
}

fn running_note(install: &InstallDir) {
    if shade_update::running::studio_running(install) {
        println!("Shade Studio is running from this folder. Restart it to load the new version.");
    }
}

fn install_components(options: &Options, install: &InstallDir, repository: &Repository) -> Result<(), String> {
    let root = &install.root;
    let studio = options.studio.unwrap_or(true);
    let sar = options.sar.unwrap_or(false);
    let rust_chosen = options.rust.unwrap_or(false);
    if !studio && !sar && !rust_chosen {
        println!("Nothing to install: no component was chosen. Pick some with --components studio,sar,rust.");
        return Ok(());
    }
    if studio || sar {
        let check = check_folder(root);
        if let Some(reason) = check.blocked() {
            return Err(reason);
        }
        if check.needs_confirmation() && !options.yes {
            return Err(format!("{} isn't empty and doesn't hold a Shade install. Pass --yes to install into it anyway.", root.display()));
        }
        let release = latest(repository)?;
        newer_installer(&release);
        let mut printer = Printer::default();
        let mut install_options = InstallOptions::new(install.clone());
        install_options.force = options.force;
        install_options.sar = sar;
        if studio {
            let previous = layout::remembered_root().filter(|old| old != root && InstallDir::new(old).components().studio.is_some());
            if options.sar.is_none() && !options.keep_old && previous.as_ref().is_some_and(|old| InstallDir::new(old).components().sar.is_some()) {
                install_options.sar = true;
            }
            install_options.shortcuts = Some((options.choice, ShortcutDirs::detect()));
            let outcome = shade_update::install(&install_options, &release, &mut |event| printer.event(event), &AtomicBool::new(false)).map_err(|error| error.to_string())?;
            if let Some(old) = previous
                && !options.keep_old
            {
                let removed = shade_update::install::retire(&InstallDir::new(&old), install, &ShortcutDirs::detect(), &mut |event| printer.event(event)).map_err(|error| error.to_string())?;
                if !removed.is_empty() {
                    println!("Moved the install from {} to {}.", old.display(), root.display());
                }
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
            for warning in &outcome.warnings {
                println!("Warning: {warning}");
            }
            if install.components().sar.is_some() {
                println!("shade-sar: {}", install.sar().display());
            } else if !sar && options.sar.is_none() && release.sar(Platform::current()).is_some() {
                println!("shade-sar (the mod builder command) was not installed. Add it any time with shade_installer --install-sar.");
            }
            running_note(install);
        } else {
            let outcome = manage::install_sar(&install_options, Some(&release), &mut |event| printer.event(event), &AtomicBool::new(false)).map_err(|error| error.to_string())?;
            let verb = if outcome.previous.is_some() { "Updated" } else { "Installed" };
            println!("{verb} shade-sar {} in {}.", outcome.version, outcome.path.display());
        }
        if let Err(error) = layout::remember_root(Some(root)) {
            println!("  Could not remember the install folder: {error}");
        }
    }
    let rust = finish_rust(options, install, studio);
    if options.launch && install.studio().is_file() {
        shade_update::launch(&install.studio(), &[]).map_err(|error| format!("Could not open Shade Studio: {error}"))?;
    }
    rust
}

fn update(options: &Options, install: &InstallDir, repository: &Repository) -> Result<(), String> {
    let root = &install.root;
    let mut printer = Printer::default();
    if options.target != Some(Component::Rust) {
        let components = install.components();
        if !components.any() {
            if options.target.is_none() && options.rust == Some(true) {
                return finish_rust(options, install, false);
            }
            return Err(format!("There is no Shade install in {}. Use --install.", root.display()));
        }
        let release = latest(repository)?;
        newer_installer(&release);
        let mut install_options = InstallOptions::new(install.clone());
        install_options.force = options.force;
        let updated = manage::update(&install_options, &release, options.target, &mut |event| printer.event(event), &AtomicBool::new(false)).map_err(|error| error.to_string())?;
        if let Some(outcome) = &updated.studio {
            if outcome.replaced {
                println!("Updated Shade Studio to {} in {} ({} files).", outcome.version, root.display(), outcome.files.len());
            }
            for warning in &outcome.warnings {
                println!("Warning: {warning}");
            }
            running_note(install);
        }
        if let Some(outcome) = &updated.sar {
            println!("Updated shade-sar to {} ({}).", outcome.version, outcome.path.display());
        }
        if updated.is_empty() {
            let now = install.components();
            let mut parts = Vec::new();
            if let Some(version) = &now.studio {
                parts.push(format!("Shade Studio {}", shown(version)));
            }
            if let Some(version) = &now.sar {
                parts.push(format!("shade-sar {}", shown(version)));
            }
            println!("{} in {} {} up to date.", parts.join(" and "), root.display(), if parts.len() > 1 { "are" } else { "is" });
        }
        if let Err(error) = layout::remember_root(Some(root)) {
            println!("  Could not remember the install folder: {error}");
        }
    }
    if options.target.is_none_or(|target| target == Component::Rust) {
        update_rust(options.target == Some(Component::Rust), &mut printer)?;
    }
    finish_rust(options, install, false)
}

fn update_rust(explicit: bool, printer: &mut Printer) -> Result<(), String> {
    if !explicit && shade_update::rustup::installed_by_shade().is_none() {
        return Ok(());
    }
    let toolchain = Toolchain::detect();
    let Some(rustup) = toolchain.rustup.as_ref().filter(|_| toolchain.rust.is_some()) else {
        if explicit {
            return Err(String::from("Rust isn't set up with rustup, so there is nothing to update. Set it up with --update --install-rust."));
        }
        return Ok(());
    };
    let pending = shade_update::rustup::check_update(&rustup.path, Platform::current());
    if !explicit && pending != Some(true) {
        return Ok(());
    }
    if pending == Some(false) {
        println!("Rust is up to date.");
        return Ok(());
    }
    shade_update::rustup::update(&rustup.path, &mut |event| printer.event(event), &AtomicBool::new(false)).map(drop).map_err(|error| format!("Rust could not be updated: {error}"))
}

fn remove(options: &Options, install: &InstallDir) -> Result<(), String> {
    let target = options.target.ok_or("--remove needs a component: studio, sar or rust")?;
    let mut printer = Printer::default();
    if target == Component::Studio && shade_update::running::studio_running(install) {
        println!("Shade Studio is running from this folder. Close it so every file can be removed.");
    }
    let removed = manage::remove(target, install, &ShortcutDirs::detect(), &mut |event| printer.event(event)).map_err(|error| error.to_string())?;
    for path in removed {
        println!("Removed {}", path.display());
    }
    match target {
        Component::Studio if install.components().sar.is_some() => println!("Shade Studio was removed from {}. shade-sar is still installed.", install.root.display()),
        Component::Studio => println!("Shade Studio was removed from {}. Projects and Studio settings were kept.", install.root.display()),
        Component::Sar => println!("shade-sar was removed from {}.", install.root.display()),
        Component::Rust => println!("Rust was removed."),
    }
    Ok(())
}

fn uninstall_all(options: &Options, install: &InstallDir) -> Result<(), String> {
    let rust = shade_update::rustup::installed_by_shade().filter(|_| !options.keep_rust);
    if !install.is_installed() && rust.is_none() {
        return Err(format!("There is no Shade install in {}.", install.root.display()));
    }
    let mut printer = Printer::default();
    if install.is_installed() {
        let removed = shade_update::uninstall(install, &ShortcutDirs::detect(), &mut |event| printer.event(event)).map_err(|error| error.to_string())?;
        for path in removed {
            println!("Removed {}", path.display());
        }
        println!("Shade was removed from {}. Projects and Studio settings were kept.", install.root.display());
    }
    match rust {
        Some(_) => {
            let removed = shade_update::rustup::remove(&mut |event| printer.event(event), &AtomicBool::new(false)).map_err(|error| format!("Rust could not be removed: {error}"))?;
            for path in removed {
                println!("Removed {}", path.display());
            }
            println!("The Rust that Shade installed was removed.");
        }
        None if options.keep_rust && shade_update::rustup::installed_by_shade().is_some() => println!("The Rust that Shade installed was kept."),
        None => {}
    }
    Ok(())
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

fn finish_rust(options: &Options, install: &InstallDir, studio: bool) -> Result<(), String> {
    let toolchain = Toolchain::detect();
    let plan = toolchain.rust_plan();
    let wanted = options.rust.unwrap_or(options.mode == Mode::Install && studio && plan.needs_action());
    let result = if wanted { install_rust(&plan, options.rust.is_none()) } else { Ok(()) };
    let toolchain = if wanted { Toolchain::detect() } else { toolchain };
    if !studio && install.components().studio.is_none() {
        return result;
    }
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
    use shade_update::Component;

    fn arguments(list: &[&str]) -> Vec<String> {
        list.iter().map(|item| item.to_string()).collect()
    }

    #[test]
    fn parses_the_rust_options() {
        assert_eq!(parse(&arguments(&["--install"])).unwrap().rust, None);
        let options = parse(&arguments(&["--update", "--install-rust"])).unwrap();
        assert_eq!((options.mode, options.rust, options.target), (Mode::Update, Some(true), None));
        let options = parse(&arguments(&["--no-install-rust", "--install"])).unwrap();
        assert_eq!((options.mode, options.rust), (Mode::Install, Some(false)));
        assert_eq!(parse(&arguments(&["--install-rust"])).unwrap().mode, Mode::Window);
        assert_eq!(parse(&arguments(&["--install-rust", "--install-rust"])).unwrap().rust, Some(true));
        assert!(parse(&arguments(&["--install-rust", "--no-install-rust"])).is_err());
        assert!(parse(&arguments(&["--rust"])).is_err());
    }

    #[test]
    fn parses_components_and_actions() {
        let options = parse(&arguments(&["--install", "--components", "studio,sar"])).unwrap();
        assert_eq!((options.studio, options.sar, options.rust), (Some(true), Some(true), Some(false)));
        let options = parse(&arguments(&["--install", "--components=sar"])).unwrap();
        assert_eq!((options.studio, options.sar, options.rust), (Some(false), Some(true), Some(false)));
        let options = parse(&arguments(&["--install", "--with-sar"])).unwrap();
        assert_eq!((options.studio, options.sar), (None, Some(true)));
        assert!(parse(&arguments(&["--with-sar", "--no-sar"])).is_err());
        assert!(parse(&arguments(&["--install", "--components", "studio,editor"])).is_err());
        let options = parse(&arguments(&["--install-sar"])).unwrap();
        assert_eq!((options.mode, options.studio, options.sar), (Mode::Install, Some(false), Some(true)));
        let options = parse(&arguments(&["--update", "sar", "--dir", "/tmp/x"])).unwrap();
        assert_eq!((options.mode, options.target), (Mode::Update, Some(Component::Sar)));
        let options = parse(&arguments(&["--update", "all"])).unwrap();
        assert_eq!((options.mode, options.target), (Mode::Update, None));
        let options = parse(&arguments(&["--update", "--force"])).unwrap();
        assert_eq!((options.mode, options.target, options.force), (Mode::Update, None, true));
        assert!(parse(&arguments(&["--update", "editor"])).is_err());
        let options = parse(&arguments(&["--remove", "studio"])).unwrap();
        assert_eq!((options.mode, options.target), (Mode::Remove, Some(Component::Studio)));
        assert!(parse(&arguments(&["--remove"])).is_err());
        let options = parse(&arguments(&["--uninstall-sar"])).unwrap();
        assert_eq!((options.mode, options.target), (Mode::Remove, Some(Component::Sar)));
        let options = parse(&arguments(&["--uninstall", "--keep-rust"])).unwrap();
        assert_eq!((options.mode, options.keep_rust), (Mode::Uninstall, true));
        assert!(parse(&arguments(&["--install", "--uninstall"])).is_err());
    }
}
