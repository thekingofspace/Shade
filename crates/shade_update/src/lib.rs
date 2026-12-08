pub mod archive;
pub mod check;
pub mod checksum;
mod error;
pub mod github;
mod http;
pub mod install;
pub mod layout;
pub mod lnk;
pub mod manage;
pub mod notes;
pub mod packages;
pub mod platform;
mod replace;
pub mod running;
pub mod rustup;
pub mod sar;
pub mod shortcuts;
pub mod source;
pub mod toolchain;
pub mod user_path;
pub mod version;

#[cfg(test)]
mod rust_tests;
#[cfg(test)]
mod sar_tests;
#[cfg(test)]
mod tests;

use std::ffi::OsStr;
use std::path::Path;

pub use error::{Error, Result};
pub use github::{Asset, Release, Repository};
pub use http::download;
pub use install::{Event, InstallOptions, Outcome, Stage, format_size, install, remove_studio, uninstall};
pub use layout::{Components, FolderCheck, FolderState, InstallDir, InstallRecord};
pub use manage::{Available, Component, Updated};
pub use platform::Platform;
pub use replace::replace_tree;
pub use rustup::{RustOptions, RustOutcome, RustRecord};
pub use sar::{SarChange, SarOutcome};
pub use shortcuts::{ShortcutChoice, ShortcutDirs};
pub use toolchain::{RustPlan, Toolchain};
pub use user_path::UserPath;

pub const DEFAULT_REPOSITORY: &str = "thekingofspace/Shade";
pub const USER_AGENT: &str = "shade-installer";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub fn launch(executable: &Path, args: &[&OsStr]) -> std::io::Result<()> {
    let mut command = std::process::Command::new(executable);
    command.args(args).stdin(std::process::Stdio::null());
    if let Some(folder) = executable.parent() {
        command.current_dir(folder);
    }
    command.spawn().map(drop)
}
