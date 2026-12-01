#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod cli;

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let options = match cli::parse(&arguments) {
        Ok(options) => options,
        Err(message) => {
            cli::attach_console();
            eprintln!("{message}");
            eprintln!("{}", cli::USAGE);
            std::process::exit(2);
        }
    };
    if options.mode != cli::Mode::Window {
        cli::attach_console();
        std::process::exit(cli::run(options));
    }
    if let Err(error) = app::run(options) {
        cli::attach_console();
        eprintln!("Could not open the installer window: {error}");
        eprintln!("Run it with --install, --update, --uninstall or --check to use it without a window.");
        std::process::exit(1);
    }
}
