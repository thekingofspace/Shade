use crate::archive::ArchiveKind;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Platform {
    Linux,
    Windows,
}

impl Platform {
    pub fn current() -> Self {
        if cfg!(windows) { Self::Windows } else { Self::Linux }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Linux => "Linux",
            Self::Windows => "Windows",
        }
    }

    pub fn archive_suffix(self) -> &'static str {
        match self {
            Self::Linux => "-linux-x64.tar.gz",
            Self::Windows => "-windows-x64.zip",
        }
    }

    pub fn archive_name(self, version: &str) -> String {
        format!("shade-{}{}", crate::version::normalize(version), self.archive_suffix())
    }

    pub fn archive_kind(self) -> ArchiveKind {
        match self {
            Self::Linux => ArchiveKind::TarGz,
            Self::Windows => ArchiveKind::Zip,
        }
    }

    pub fn installer_asset(self) -> &'static str {
        match self {
            Self::Linux => "shade-installer-linux-x64",
            Self::Windows => "shade-installer-windows-x64.exe",
        }
    }

    pub fn sar_asset(self) -> &'static str {
        match self {
            Self::Linux => "shade-sar-linux-x64",
            Self::Windows => "shade-sar-windows-x64.exe",
        }
    }

    pub fn sar_folder(self) -> &'static str {
        match self {
            Self::Linux => crate::layout::BIN,
            Self::Windows => crate::layout::CLI,
        }
    }

    pub fn executable(self, name: &str) -> String {
        match self {
            Self::Linux => name.to_string(),
            Self::Windows => format!("{name}.exe"),
        }
    }
}
