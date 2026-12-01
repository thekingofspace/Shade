use std::ffi::{OsStr, OsString};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use crate::archive::{self, ArchiveKind};
use crate::error::{Error, Result};
use crate::github::Repository;
use crate::install::{Event, Stage};
use crate::layout::InstallDir;

const BUILD_CACHE: &str = "target";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceMethod {
    Git,
    Archive,
}

impl SourceMethod {
    pub fn label(self) -> &'static str {
        match self {
            Self::Git => "git",
            Self::Archive => "archive",
        }
    }
}

pub enum StagedSource {
    Tree { path: PathBuf, method: SourceMethod },
    Checkout { previous: Option<String> },
}

pub enum AppliedSource {
    Tree { old: Option<PathBuf>, cache_moved: bool },
    Checkout { previous: Option<String> },
}

fn git_command() -> Command {
    let mut command = Command::new("git");
    command.env("GIT_TERMINAL_PROMPT", "0").stdin(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    command
}

pub fn git_available() -> bool {
    git_command().arg("--version").stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|status| status.success())
}

fn run_git(args: &[&OsStr], log: &Path, cancel: &AtomicBool) -> Result<String> {
    let errors = fs::File::create(log).map_err(|error| Error::new(format!("Could not create {}: {error}", log.display())))?;
    let output_path = log.with_extension("out");
    let output = fs::File::create(&output_path).map_err(|error| Error::new(format!("Could not create {}: {error}", output_path.display())))?;
    let mut child = git_command().args(args).stdout(output).stderr(errors).spawn().map_err(|error| Error::new(format!("Could not run git: {error}")))?;
    let status = loop {
        if cancel.load(Ordering::Relaxed) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(Error::Cancelled);
        }
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => std::thread::sleep(Duration::from_millis(100)),
            Err(error) => return Err(Error::new(format!("git stopped unexpectedly: {error}"))),
        }
    };
    let stdout = fs::read_to_string(&output_path).unwrap_or_default();
    let _ = fs::remove_file(&output_path);
    if status.success() {
        let _ = fs::remove_file(log);
        return Ok(stdout.trim().to_string());
    }
    let message = fs::read_to_string(log).unwrap_or_default();
    let message = message.lines().map(str::trim).filter(|line| !line.is_empty()).last().unwrap_or("no details").to_string();
    let command: Vec<String> = args.iter().map(|arg| arg.to_string_lossy().to_string()).filter(|arg| !arg.contains(std::path::MAIN_SEPARATOR) && !arg.contains('/')).collect();
    Err(Error::new(format!("git {} failed: {message}", command.join(" "))))
}

fn fetch_tag(repository: &Path, tag: &str, log: &Path, cancel: &AtomicBool) -> Result<()> {
    let refspec = OsString::from(format!("+refs/tags/{tag}:refs/tags/{tag}"));
    run_git(&["-C".as_ref(), repository.as_os_str(), "fetch".as_ref(), "--quiet".as_ref(), "--depth".as_ref(), "1".as_ref(), "origin".as_ref(), &refspec], log, cancel).map(drop)
}

fn checkout(repository: &Path, revision: &str, log: &Path, cancel: &AtomicBool) -> Result<()> {
    run_git(
        &["-C".as_ref(), repository.as_os_str(), "-c".as_ref(), "advice.detachedHead=false".as_ref(), "checkout".as_ref(), "--quiet".as_ref(), "--force".as_ref(), OsStr::new(revision)],
        log,
        cancel,
    )
    .map(drop)
}

fn stage_with_git(install: &InstallDir, repository: &Repository, tag: &str, cancel: &AtomicBool) -> Result<StagedSource> {
    let source = install.source();
    let log = install.staging().join("git.log");
    let url = OsString::from(repository.git_url());
    if source.join(".git").exists() {
        let previous = run_git(&["-C".as_ref(), source.as_os_str(), "rev-parse".as_ref(), "HEAD".as_ref()], &log, cancel).ok().filter(|head| !head.is_empty());
        if run_git(&["-C".as_ref(), source.as_os_str(), "remote".as_ref(), "set-url".as_ref(), "origin".as_ref(), &url], &log, cancel).is_err() {
            run_git(&["-C".as_ref(), source.as_os_str(), "remote".as_ref(), "add".as_ref(), "origin".as_ref(), &url], &log, cancel)?;
        }
        fetch_tag(&source, tag, &log, cancel)?;
        return Ok(StagedSource::Checkout { previous });
    }
    let tree = install.staging().join("source");
    crate::replace::remove_tree(&tree)?;
    run_git(&["-c".as_ref(), "init.defaultBranch=main".as_ref(), "init".as_ref(), "--quiet".as_ref(), tree.as_os_str()], &log, cancel)?;
    run_git(&["-C".as_ref(), tree.as_os_str(), "remote".as_ref(), "add".as_ref(), "origin".as_ref(), &url], &log, cancel)?;
    fetch_tag(&tree, tag, &log, cancel)?;
    checkout(&tree, tag, &log, cancel)?;
    Ok(StagedSource::Tree { path: tree, method: SourceMethod::Git })
}

fn stage_archive(install: &InstallDir, repository: &Repository, tag: &str, report: &mut dyn FnMut(Event), cancel: &AtomicBool) -> Result<StagedSource> {
    let staging = install.staging();
    let archive = staging.join("source.tar.gz");
    report(Event::Stage(Stage::Source, format!("Downloading the engine source for {tag}")));
    crate::http::download(&repository.tag_archive_url(tag), &archive, &mut |done, total| report(Event::Progress { done, total }), cancel)?;
    report(Event::Stage(Stage::Source, String::from("Unpacking the engine source")));
    let tree = staging.join("source");
    crate::replace::remove_tree(&tree)?;
    archive::extract(&archive, ArchiveKind::TarGz, &tree, 1)?;
    let _ = fs::remove_file(&archive);
    Ok(StagedSource::Tree { path: tree, method: SourceMethod::Archive })
}

pub fn stage(install: &InstallDir, repository: &Repository, tag: &str, git: bool, report: &mut dyn FnMut(Event), cancel: &AtomicBool) -> Result<StagedSource> {
    fs::create_dir_all(install.staging()).map_err(|error| Error::new(format!("Could not create {}: {error}", install.staging().display())))?;
    if git && git_available() {
        report(Event::Stage(Stage::Source, format!("Fetching the engine source for {tag} with git")));
        match stage_with_git(install, repository, tag, cancel) {
            Ok(staged) => return Ok(staged),
            Err(Error::Cancelled) => return Err(Error::Cancelled),
            Err(error) => report(Event::Note(format!("{error}. Downloading the source archive instead."))),
        }
    }
    let staged = stage_archive(install, repository, tag, report, cancel)?;
    if let StagedSource::Tree { path, .. } = &staged
        && !path.join("crates").join("shade_core").join("Cargo.toml").is_file()
    {
        return Err(Error::new(format!("The {tag} source archive doesn't contain the Shade engine.")));
    }
    Ok(staged)
}

impl StagedSource {
    pub fn method(&self) -> SourceMethod {
        match self {
            Self::Tree { method, .. } => *method,
            Self::Checkout { .. } => SourceMethod::Git,
        }
    }

    pub fn apply(self, install: &InstallDir, tag: &str) -> Result<AppliedSource> {
        match self {
            Self::Checkout { previous } => {
                let log = install.staging().join("git.log");
                checkout(&install.source(), tag, &log, &AtomicBool::new(false))?;
                Ok(AppliedSource::Checkout { previous })
            }
            Self::Tree { path, .. } => {
                let source = install.source();
                let cache = source.join(BUILD_CACHE);
                let cache_moved = cache.is_dir() && !path.join(BUILD_CACHE).exists() && fs::rename(&cache, path.join(BUILD_CACHE)).is_ok();
                let old = if fs::symlink_metadata(&source).is_ok() {
                    match crate::replace::move_aside(&source, &install.trash()) {
                        Ok(old) => Some(old),
                        Err(error) => {
                            if cache_moved {
                                let _ = fs::rename(path.join(BUILD_CACHE), &cache);
                            }
                            return Err(error);
                        }
                    }
                } else {
                    None
                };
                if let Err(error) = fs::rename(&path, &source) {
                    if let Some(old) = &old {
                        let _ = fs::rename(old, &source);
                    }
                    if cache_moved {
                        let _ = fs::rename(path.join(BUILD_CACHE), &cache);
                    }
                    return Err(Error::new(format!("Could not move the engine source into {}: {error}", source.display())));
                }
                Ok(AppliedSource::Tree { old, cache_moved })
            }
        }
    }
}

impl AppliedSource {
    pub fn undo(self, install: &InstallDir) -> Result<()> {
        let source = install.source();
        match self {
            Self::Checkout { previous: Some(previous) } => {
                let log = install.staging().join("git.log");
                checkout(&source, &previous, &log, &AtomicBool::new(false))
            }
            Self::Checkout { previous: None } => Ok(()),
            Self::Tree { old, cache_moved } => {
                let rejected = install.staging().join("rejected-source");
                let _ = crate::replace::remove_tree(&rejected);
                if fs::rename(&source, &rejected).is_err() {
                    return Err(Error::new(format!("Could not put the previous engine source back in {}.", source.display())));
                }
                if let Some(old) = old {
                    fs::rename(&old, &source).map_err(|error| Error::new(format!("Could not put the previous engine source back: {error}")))?;
                }
                if cache_moved {
                    let _ = fs::rename(rejected.join(BUILD_CACHE), source.join(BUILD_CACHE));
                }
                let _ = crate::replace::remove_tree(&rejected);
                Ok(())
            }
        }
    }
}
