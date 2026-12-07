use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

use shade_update::checksum::sha256_bytes;
use shade_update::packages::{INDEX_FILE, Index, PackageVersion, generate};

fn git(repository: &Path, args: &[&str]) -> Option<Vec<u8>> {
    let output = Command::new("git").arg("-C").arg(repository).args(args).output().ok()?;
    output.status.success().then_some(output.stdout)
}

fn repository_root(folder: &Path) -> Option<PathBuf> {
    let text = String::from_utf8(git(folder, &["rev-parse", "--show-toplevel"])?).ok()?;
    Some(PathBuf::from(text.trim()))
}

fn git_path(repository: &Path, path: &Path) -> Option<String> {
    let canonical = path.canonicalize().ok()?;
    let relative = canonical.strip_prefix(repository.canonicalize().ok()?).ok()?;
    Some(relative.components().map(|component| component.as_os_str().to_string_lossy().to_string()).collect::<Vec<_>>().join("/"))
}

fn find_commit(repository: &Path, folder: &str, version: &PackageVersion) -> Option<String> {
    let log = String::from_utf8(git(repository, &["log", "--format=%H", "-n", "200", "--", folder])?).ok()?;
    log.lines().map(str::trim).filter(|commit| !commit.is_empty()).find_map(|commit| {
        let matches = version.files.iter().all(|file| git(repository, &["show", &format!("{commit}:{folder}/{}", file.path)]).is_some_and(|bytes| sha256_bytes(&bytes) == file.sha256));
        matches.then(|| commit.to_string())
    })
}

fn main() -> ExitCode {
    let mut check = false;
    let mut root = None;
    for argument in std::env::args().skip(1) {
        match argument.as_str() {
            "--check" => check = true,
            "-h" | "--help" => {
                println!("usage: package_index [--check] [packages folder]\nRebuilds <folder>/{INDEX_FILE} from the package folders. --check only verifies it is current.");
                return ExitCode::SUCCESS;
            }
            other => root = Some(PathBuf::from(other)),
        }
    }
    let root = root.unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages"));
    let root = root.canonicalize().unwrap_or(root);
    let index_path = root.join(INDEX_FILE);
    let previous = match std::fs::read(&index_path) {
        Ok(bytes) => match Index::parse(&bytes) {
            Ok(index) => Some(index),
            Err(error) => {
                eprintln!("error: the existing {} can't be read ({error}); fix or delete it first", index_path.display());
                return ExitCode::FAILURE;
            }
        },
        Err(_) => None,
    };
    let repository = repository_root(&root);
    let mut history = |package_path: &str, version: &PackageVersion| {
        let repository = repository.as_ref()?;
        let folder = git_path(repository, &root.join(package_path))?;
        find_commit(repository, &folder, version)
    };
    let generated = match generate(&root, previous.as_ref(), &mut history) {
        Ok(generated) => generated,
        Err(error) => {
            eprintln!("error: {error}");
            return ExitCode::FAILURE;
        }
    };
    for warning in &generated.warnings {
        eprintln!("warning: {warning}");
    }
    let json = generated.index.to_json();
    let current = std::fs::read_to_string(&index_path).unwrap_or_default();
    if check {
        if current == json {
            println!("{} is up to date ({} packages)", index_path.display(), generated.index.packages.len());
            return ExitCode::SUCCESS;
        }
        eprintln!("{} is out of date; run `cargo run -p shade_update --example package_index`", index_path.display());
        return ExitCode::FAILURE;
    }
    if let Err(error) = std::fs::write(&index_path, &json) {
        eprintln!("error: could not write {}: {error}", index_path.display());
        return ExitCode::FAILURE;
    }
    for package in &generated.index.packages {
        let files = package.latest_version().map(|version| version.files.len()).unwrap_or_default();
        println!("{} {} ({files} files, {} versions)", package.name, package.latest, package.versions.len());
    }
    println!("wrote {}", index_path.display());
    ExitCode::SUCCESS
}
