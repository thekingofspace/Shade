use std::fs;
use std::io;
use std::path::{Path, PathBuf};

pub const PATH_FILE_ENV: &str = "SHADE_PATH_FILE";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum UserPath {
    #[default]
    Skip,
    File(PathBuf),
    Registry,
}

pub fn expand(entry: &str, lookup: &dyn Fn(&str) -> Option<String>) -> String {
    let mut out = String::with_capacity(entry.len());
    let mut rest = entry;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        match after.find('%') {
            Some(end) if end > 0 => match lookup(&after[..end]) {
                Some(value) => {
                    out.push_str(&value);
                    rest = &after[end + 1..];
                }
                None => {
                    out.push_str(&rest[start..start + end + 2]);
                    rest = &after[end + 1..];
                }
            },
            _ => {
                out.push('%');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

fn normalize(entry: &str, lookup: &dyn Fn(&str) -> Option<String>) -> String {
    let expanded = expand(entry.trim().trim_matches('"').trim(), lookup).replace('/', "\\");
    expanded.trim_end_matches('\\').to_lowercase()
}

pub fn contains_entry(value: &str, entry: &str, lookup: &dyn Fn(&str) -> Option<String>) -> bool {
    let wanted = normalize(entry, lookup);
    !wanted.is_empty() && value.split(';').any(|item| !item.trim().is_empty() && normalize(item, lookup) == wanted)
}

pub fn with_entry(value: &str, entry: &str, lookup: &dyn Fn(&str) -> Option<String>) -> Option<String> {
    if entry.trim().is_empty() || contains_entry(value, entry, lookup) {
        return None;
    }
    Some(if value.is_empty() || value.ends_with(';') { format!("{value}{entry}") } else { format!("{value};{entry}") })
}

pub fn without_entry(value: &str, entry: &str, lookup: &dyn Fn(&str) -> Option<String>) -> Option<String> {
    let wanted = normalize(entry, lookup);
    if wanted.is_empty() {
        return None;
    }
    let parts: Vec<&str> = value.split(';').collect();
    let kept: Vec<&str> = parts.iter().copied().filter(|item| item.trim().is_empty() || normalize(item, lookup) != wanted).collect();
    (kept.len() != parts.len()).then(|| kept.join(";"))
}

fn environment(name: &str) -> Option<String> {
    std::env::var(name).ok()
}

fn entry_text(folder: &Path) -> String {
    let text = folder.display().to_string();
    if cfg!(windows) { text.replace('/', "\\") } else { text }
}

impl UserPath {
    pub fn detect() -> Self {
        if let Some(file) = std::env::var_os(PATH_FILE_ENV).filter(|value| !value.is_empty()) {
            return Self::File(PathBuf::from(file));
        }
        if cfg!(windows) { Self::Registry } else { Self::Skip }
    }

    pub fn is_active(&self) -> bool {
        !matches!(self, Self::Skip)
    }

    pub fn read(&self) -> io::Result<Option<String>> {
        match self {
            Self::Skip => Ok(None),
            Self::File(path) => match fs::read_to_string(path) {
                Ok(text) => Ok(Some(text.trim_end_matches(['\r', '\n']).to_string())),
                Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Some(String::new())),
                Err(error) => Err(error),
            },
            Self::Registry => registry::read().map(Some),
        }
    }

    fn write(&self, value: &str) -> io::Result<()> {
        match self {
            Self::Skip => Ok(()),
            Self::File(path) => crate::layout::write_atomic(path, value.as_bytes()),
            Self::Registry => registry::write(value),
        }
    }

    pub fn contains(&self, folder: &Path) -> bool {
        self.read().ok().flatten().is_some_and(|value| contains_entry(&value, &entry_text(folder), &environment))
    }

    pub fn add(&self, folder: &Path) -> io::Result<bool> {
        let Some(value) = self.read()? else {
            return Ok(false);
        };
        match with_entry(&value, &entry_text(folder), &environment) {
            Some(updated) => self.write(&updated).map(|()| true),
            None => Ok(false),
        }
    }

    pub fn remove(&self, folder: &Path) -> io::Result<bool> {
        let Some(value) = self.read()? else {
            return Ok(false);
        };
        match without_entry(&value, &entry_text(folder), &environment) {
            Some(updated) => self.write(&updated).map(|()| true),
            None => Ok(false),
        }
    }
}

#[cfg(not(windows))]
mod registry {
    use std::io;

    pub fn read() -> io::Result<String> {
        Err(io::Error::new(io::ErrorKind::Unsupported, "The user PATH in the registry only exists on Windows."))
    }

    pub fn write(_value: &str) -> io::Result<()> {
        Err(io::Error::new(io::ErrorKind::Unsupported, "The user PATH in the registry only exists on Windows."))
    }
}

#[cfg(windows)]
mod registry {
    use std::ffi::c_void;
    use std::io;
    use std::ptr::null_mut;

    type Key = *mut c_void;

    const CURRENT_USER: Key = 0x8000_0001u32 as i32 as isize as Key;
    const QUERY_VALUE: u32 = 0x0001;
    const SET_VALUE: u32 = 0x0002;
    const TEXT: u32 = 1;
    const EXPANDABLE_TEXT: u32 = 2;
    const NOT_FOUND: i32 = 2;
    const MORE_DATA: i32 = 234;
    const BROADCAST: isize = 0xffff;
    const SETTING_CHANGE: u32 = 0x001A;
    const ABORT_IF_HUNG: u32 = 0x0002;

    #[link(name = "advapi32")]
    unsafe extern "system" {
        fn RegOpenKeyExW(key: Key, subkey: *const u16, options: u32, access: u32, result: *mut Key) -> i32;
        fn RegQueryValueExW(key: Key, name: *const u16, reserved: *mut u32, kind: *mut u32, data: *mut u8, size: *mut u32) -> i32;
        fn RegSetValueExW(key: Key, name: *const u16, reserved: u32, kind: u32, data: *const u8, size: u32) -> i32;
        fn RegCloseKey(key: Key) -> i32;
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn SendMessageTimeoutW(window: isize, message: u32, wparam: usize, lparam: isize, flags: u32, timeout: u32, result: *mut usize) -> isize;
    }

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(Some(0)).collect()
    }

    struct Open(Key);

    impl Drop for Open {
        fn drop(&mut self) {
            unsafe {
                RegCloseKey(self.0);
            }
        }
    }

    fn open(access: u32) -> io::Result<Open> {
        let mut key: Key = null_mut();
        let subkey = wide("Environment");
        let status = unsafe { RegOpenKeyExW(CURRENT_USER, subkey.as_ptr(), 0, access, &mut key) };
        if status != 0 {
            return Err(io::Error::from_raw_os_error(status));
        }
        Ok(Open(key))
    }

    pub fn read() -> io::Result<String> {
        let key = open(QUERY_VALUE)?;
        let name = wide("Path");
        let mut needed: u32 = 0;
        for _ in 0..8 {
            let mut buffer = vec![0u16; (needed as usize).div_ceil(2) + 1];
            let mut size = (buffer.len() * 2) as u32;
            let mut kind = 0u32;
            let status = unsafe { RegQueryValueExW(key.0, name.as_ptr(), null_mut(), &mut kind, buffer.as_mut_ptr().cast(), &mut size) };
            match status {
                0 => {
                    if kind != TEXT && kind != EXPANDABLE_TEXT {
                        return Err(io::Error::other("The user PATH isn't a text value, so it was left alone."));
                    }
                    let mut units = &buffer[..(size as usize / 2).min(buffer.len())];
                    while let [rest @ .., 0] = units {
                        units = rest;
                    }
                    return String::from_utf16(units).map_err(|_| io::Error::other("The user PATH isn't valid text, so it was left alone."));
                }
                NOT_FOUND => return Ok(String::new()),
                MORE_DATA => needed = size,
                other => return Err(io::Error::from_raw_os_error(other)),
            }
        }
        Err(io::Error::other("The user PATH kept changing while it was read."))
    }

    pub fn write(value: &str) -> io::Result<()> {
        let key = open(SET_VALUE)?;
        let name = wide("Path");
        let data = wide(value);
        let status = unsafe { RegSetValueExW(key.0, name.as_ptr(), 0, EXPANDABLE_TEXT, data.as_ptr().cast(), (data.len() * 2) as u32) };
        if status != 0 {
            return Err(io::Error::from_raw_os_error(status));
        }
        drop(key);
        let area = wide("Environment");
        let mut result = 0usize;
        unsafe {
            SendMessageTimeoutW(BROADCAST, SETTING_CHANGE, 0, area.as_ptr() as isize, ABORT_IF_HUNG, 5000, &mut result);
        }
        Ok(())
    }
}
