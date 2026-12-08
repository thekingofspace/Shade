use std::path::{Path, PathBuf};
use std::process::ExitCode;

use shade_sar::folder;

const USAGE: &str = "shade-sar: build Shade mod archives (.sar) without the engine

Usage:
  shade-sar new <name> [--dir <parent>]      make a mod folder with sar.json, Main.script.luau and assets/
  shade-sar build <folder> [-o <out.sar>]    check a mod folder and write the .sar (default: <name>.sar next to the folder)
  shade-sar check <folder>                   check a mod folder without writing anything
  shade-sar info <file.sar>                  show the manifest
  shade-sar list <file.sar>                  list every file in the archive
  shade-sar extract <file.sar> <folder>      unpack manifest.json, tree.shademodel, scripts/ and assets/
  shade-sar --version";

fn fail(message: impl std::fmt::Display) -> ExitCode {
    eprintln!("error: {message}");
    ExitCode::FAILURE
}

fn usage(message: &str) -> ExitCode {
    eprintln!("error: {message}\n\n{USAGE}");
    ExitCode::from(2)
}

fn plain(path: PathBuf) -> PathBuf {
    match path.to_str().and_then(|text| text.strip_prefix(r"\\?\")) {
        Some(rest) if !rest.starts_with("UNC") => PathBuf::from(rest),
        _ => path,
    }
}

fn kilobytes(bytes: u64) -> String {
    format!("{:.1} KB", bytes as f64 / 1024.0)
}

fn new(arguments: &[String]) -> ExitCode {
    let mut name = None;
    let mut parent = PathBuf::from(".");
    let mut iter = arguments.iter();
    while let Some(argument) = iter.next() {
        match argument.as_str() {
            "--dir" => match iter.next() {
                Some(directory) => parent = PathBuf::from(directory),
                None => return usage("--dir needs a folder"),
            },
            other if name.is_none() && !other.starts_with('-') => name = Some(other.to_string()),
            other => return usage(&format!("unexpected argument {other}")),
        }
    }
    let Some(name) = name else {
        return usage("new needs a mod name");
    };
    match folder::scaffold(&parent, &name) {
        Ok(created) => {
            println!("Created {}", created.display());
            println!("Build it with: shade-sar build {}", created.display());
            ExitCode::SUCCESS
        }
        Err(message) => fail(message),
    }
}

fn report(source: &Path, built: &Result<folder::Built, Vec<folder::Diagnostic>>) -> bool {
    match built {
        Ok(built) => {
            for warning in &built.warnings {
                eprintln!("warning: {}", warning.located(source));
            }
            true
        }
        Err(errors) => {
            for error in errors {
                eprintln!("error: {}", error.located(source));
            }
            eprintln!("{} error(s); nothing was written", errors.len());
            false
        }
    }
}

fn build(arguments: &[String], write: bool) -> ExitCode {
    let mut source = None;
    let mut output = None;
    let mut iter = arguments.iter();
    while let Some(argument) = iter.next() {
        match argument.as_str() {
            "-o" | "--output" if write => match iter.next() {
                Some(path) => output = Some(PathBuf::from(path)),
                None => return usage("-o needs a file name"),
            },
            other if source.is_none() && !other.starts_with('-') => source = Some(PathBuf::from(other)),
            other => return usage(&format!("unexpected argument {other}")),
        }
    }
    let Some(source) = source else {
        return usage("needs a mod folder");
    };
    let built = folder::build(&source);
    if !report(&source, &built) {
        return ExitCode::FAILURE;
    }
    let Ok(built) = built else {
        return ExitCode::FAILURE;
    };
    let manifest = &built.contents.manifest;
    let summary = format!(
        "{} {}: {} instance(s), {} script(s), {} asset(s), entry point {}",
        manifest.name,
        if manifest.version.is_empty() { "(no version)" } else { &manifest.version },
        built.instances,
        built.contents.scripts.len(),
        built.contents.assets.len(),
        manifest.entry_point_path()
    );
    if !write {
        println!("OK {summary}");
        return ExitCode::SUCCESS;
    }
    let output = output.unwrap_or_else(|| {
        let absolute = std::fs::canonicalize(&source).map(plain).unwrap_or_else(|_| source.clone());
        absolute.parent().unwrap_or(Path::new(".")).join(folder::file_name(&manifest.name))
    });
    match shade_sar::write(&output, &built.contents) {
        Ok(size) => {
            println!("Built {} ({}): {summary}", output.display(), kilobytes(size as u64));
            ExitCode::SUCCESS
        }
        Err(message) => fail(message),
    }
}

fn open(arguments: &[String], command: &str) -> Result<shade_sar::Archive, ExitCode> {
    match arguments {
        [file] => shade_sar::Archive::open(Path::new(file)).map_err(fail),
        _ => Err(usage(&format!("{command} needs one .sar file"))),
    }
}

fn info(arguments: &[String]) -> ExitCode {
    let archive = match open(arguments, "info") {
        Ok(archive) => archive,
        Err(code) => return code,
    };
    let manifest = archive.manifest();
    let field = |label: &str, value: &str| println!("{label:<14}{}", if value.is_empty() { "-" } else { value });
    field("Name", &manifest.name);
    field("Version", &manifest.version);
    field("Author", &manifest.author);
    field("Description", &manifest.description);
    field("Entry point", &manifest.entry_point_path());
    field("Written by", &format!("{} {}", manifest.writer, manifest.shade_version).trim().to_string());
    field("Format", &manifest.format_version.to_string());
    field("Scripts", &archive.scripts().count().to_string());
    field("Assets", &archive.assets().count().to_string());
    field("Id", archive.id());
    ExitCode::SUCCESS
}

fn list(arguments: &[String]) -> ExitCode {
    let archive = match open(arguments, "list") {
        Ok(archive) => archive,
        Err(code) => return code,
    };
    let entries = archive.entries();
    for entry in &entries {
        println!("{:<7}{:>12}{:>12}  {}", entry.kind.name(), kilobytes(entry.size), kilobytes(entry.stored), entry.path);
    }
    let size: u64 = entries.iter().map(|entry| entry.size).sum();
    let stored: u64 = entries.iter().map(|entry| entry.stored).sum();
    println!("{} file(s), {} unpacked, {} stored", entries.len(), kilobytes(size), kilobytes(stored));
    ExitCode::SUCCESS
}

fn extract(arguments: &[String]) -> ExitCode {
    let [file, output] = arguments else {
        return usage("extract needs a .sar file and an output folder");
    };
    let archive = match shade_sar::Archive::open(Path::new(file)) {
        Ok(archive) => archive,
        Err(message) => return fail(message),
    };
    match shade_sar::extract(&archive, Path::new(output)) {
        Ok(count) => {
            println!("Extracted {count} file(s) to {output}");
            ExitCode::SUCCESS
        }
        Err(message) => fail(message),
    }
}

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let Some((command, rest)) = arguments.split_first() else {
        println!("{USAGE}");
        return ExitCode::from(2);
    };
    match command.as_str() {
        "new" => new(rest),
        "build" => build(rest, true),
        "check" => build(rest, false),
        "info" => info(rest),
        "list" => list(rest),
        "extract" => extract(rest),
        "--version" | "-V" | "version" => {
            println!("shade-sar {} (SAR format {})", shade_sar::VERSION, shade_sar::FORMAT_VERSION);
            ExitCode::SUCCESS
        }
        "--help" | "-h" | "help" => {
            println!("{USAGE}");
            ExitCode::SUCCESS
        }
        other => usage(&format!("unknown command {other}")),
    }
}
