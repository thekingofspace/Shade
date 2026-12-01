use std::path::Path;

use crate::layout::InstallDir;

#[cfg(windows)]
fn in_use(executable: &Path) -> bool {
    const ERROR_SHARING_VIOLATION: i32 = 32;
    match std::fs::OpenOptions::new().write(true).open(executable) {
        Err(error) => error.raw_os_error() == Some(ERROR_SHARING_VIOLATION),
        Ok(_) => false,
    }
}

#[cfg(not(windows))]
fn in_use(executable: &Path) -> bool {
    let target = executable.canonicalize().unwrap_or_else(|_| executable.to_path_buf());
    let own = std::process::id().to_string();
    let Ok(entries) = std::fs::read_dir("/proc") else {
        return false;
    };
    entries.flatten().any(|entry| {
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            return false;
        };
        if name == own || !name.bytes().all(|byte| byte.is_ascii_digit()) {
            return false;
        }
        std::fs::read_link(entry.path().join("exe")).is_ok_and(|exe| {
            let text = exe.to_string_lossy();
            Path::new(text.strip_suffix(" (deleted)").unwrap_or(&text)) == target
        })
    })
}

pub fn studio_running(install: &InstallDir) -> bool {
    let studio = install.studio();
    studio.is_file() && in_use(&studio)
}
