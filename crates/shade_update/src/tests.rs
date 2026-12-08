use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use flate2::Compression;
use flate2::write::GzEncoder;

use crate::archive::{ArchiveKind, extract, stripped};
use crate::checksum::{digest_hex, expected, parse_sums, sha256_file, verify};
use crate::github::{Asset, Release, Repository, parse_release};
use crate::install::{Event, InstallOptions};
use crate::layout::{FolderState, InstallDir, check_folder};
use crate::notes::{NoteLine, note_lines};
use crate::platform::Platform;
use crate::shortcuts::{ShortcutChoice, ShortcutDirs};
use crate::version::{is_newer, same};

static NEXT: AtomicUsize = AtomicUsize::new(0);

pub(crate) struct Scratch(PathBuf);

impl Scratch {
    pub(crate) fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("shade-update-test-{}-{}-{name}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    pub(crate) fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub(crate) fn tar_gz(path: &Path, entries: &[(&str, &[u8], u32)]) {
    let encoder = GzEncoder::new(File::create(path).unwrap(), Compression::fast());
    let mut builder = tar::Builder::new(encoder);
    for (name, data, mode) in entries {
        let mut header = tar::Header::new_gnu();
        header.set_size(data.len() as u64);
        header.set_mode(*mode);
        header.set_entry_type(tar::EntryType::Regular);
        if name.contains("..") {
            let bytes = name.as_bytes();
            header.as_old_mut().name[..bytes.len()].copy_from_slice(bytes);
            header.set_cksum();
            builder.append(&header, *data).unwrap();
        } else {
            builder.append_data(&mut header, name, *data).unwrap();
        }
    }
    builder.into_inner().unwrap().finish().unwrap();
}

pub(crate) fn zip_file(path: &Path, entries: &[(&str, &[u8])]) {
    let mut zip = zip::ZipWriter::new(File::create(path).unwrap());
    let deflated = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated).unix_permissions(0o755);
    let stored = deflated.compression_method(zip::CompressionMethod::Stored).unix_permissions(0o644);
    for (name, data) in entries {
        zip.start_file(*name, if name.ends_with(".txt") { stored } else { deflated }).unwrap();
        zip.write_all(data).unwrap();
    }
    zip.finish().unwrap();
}

fn asset(name: &str) -> Asset {
    Asset { name: name.to_string(), size: 1, url: format!("https://example.invalid/{name}"), digest: None }
}

fn sample_release() -> Release {
    Release {
        tag: String::from("v0.1.4"),
        version: String::from("0.1.4"),
        name: String::from("Shade 0.1.4"),
        notes: String::new(),
        page: String::new(),
        published: String::from("2026-11-30T11:26:48Z"),
        prerelease: false,
        assets: [
            "luau-lsp-shade-0.1.4.vsix",
            "SHA256SUMS",
            "shade-installer-linux-x64",
            "shade-installer-windows-x64.exe",
            "shade-0.1.4-linux-x64.tar.gz",
            "shade-0.1.4-windows-x64.zip",
        ]
        .into_iter()
        .map(asset)
        .collect(),
    }
}

#[test]
fn compares_versions() {
    assert!(is_newer("v0.1.5", "0.1.4"));
    assert!(is_newer("0.1.10", "0.1.9"));
    assert!(is_newer("1.0.0", "0.99.99"));
    assert!(is_newer("0.2.0", "0.2.0-beta.1"));
    assert!(!is_newer("0.1.4", "v0.1.4"));
    assert!(!is_newer("0.1.3", "0.1.4"));
    assert!(!is_newer("0.2.0-beta.1", "0.2.0"));
    assert!(!is_newer("not a version", "0.1.0"));
    assert!(is_newer("0.1.0", "unknown"));
    assert!(same("v1.2.3", "1.2.3"));
    assert!(!same("1.2.3", "1.2.4"));
}

#[test]
fn picks_assets_for_each_platform() {
    let release = sample_release();
    assert_eq!(release.archive(Platform::Linux).unwrap().name, "shade-0.1.4-linux-x64.tar.gz");
    assert_eq!(release.archive(Platform::Windows).unwrap().name, "shade-0.1.4-windows-x64.zip");
    assert_eq!(release.installer(Platform::Linux).unwrap().name, "shade-installer-linux-x64");
    assert_eq!(release.installer(Platform::Windows).unwrap().name, "shade-installer-windows-x64.exe");
    assert_eq!(release.checksums().unwrap().name, "SHA256SUMS");
    assert_eq!(Platform::Linux.archive_name("v0.2.0"), "shade-0.2.0-linux-x64.tar.gz");
    assert_eq!(Platform::Windows.executable("shade_studio"), "shade_studio.exe");

    let mut renamed = sample_release();
    renamed.version = String::from("0.1.5");
    assert_eq!(renamed.archive(Platform::Linux).unwrap().name, "shade-0.1.4-linux-x64.tar.gz");

    let mut installers_only = sample_release();
    installers_only.assets.retain(|asset| asset.name.starts_with("shade-installer"));
    assert!(installers_only.archive(Platform::Linux).is_none());
    assert!(installers_only.archive(Platform::Windows).is_none());
}

#[test]
fn parses_github_release_json() {
    let json = br#"{
        "tag_name": "v0.1.4",
        "name": "Shade 0.1.4",
        "body": "Notes",
        "html_url": "https://github.com/thekingofspace/Shade/releases/tag/v0.1.4",
        "published_at": "2026-11-30T11:26:48Z",
        "draft": false,
        "assets": [
            {"name": "SHA256SUMS", "size": 281, "browser_download_url": "https://github.com/x/SHA256SUMS", "digest": "sha256:34ef4d322b413ec989ad5f39f31381677441267d717761f60f5aa6ebdef5f6ef"},
            {"name": "shade-0.1.4-linux-x64.tar.gz", "size": 148916843, "browser_download_url": "https://github.com/x/linux.tar.gz"}
        ]
    }"#;
    let release = parse_release(json).unwrap();
    assert_eq!(release.version, "0.1.4");
    assert_eq!(release.tag, "v0.1.4");
    assert_eq!(release.published_date(), "2026-11-30");
    assert_eq!(release.archive(Platform::Linux).unwrap().size, 148916843);
    assert_eq!(digest_hex(release.checksums().unwrap().digest.as_deref().unwrap()).unwrap(), "34ef4d322b413ec989ad5f39f31381677441267d717761f60f5aa6ebdef5f6ef");
    assert!(parse_release(b"{\"message\": \"Not Found\"}").is_err());
}

#[test]
fn verifies_checksums() {
    let sums = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad  shade-0.1.4-linux-x64.tar.gz\n\
                0000000000000000000000000000000000000000000000000000000000000000 *shade-0.1.4-windows-x64.zip\n\
                not a line\n";
    assert_eq!(parse_sums(sums).len(), 2);
    assert_eq!(expected(sums, "shade-0.1.4-windows-x64.zip").unwrap(), "0".repeat(64));
    assert!(expected(sums, "missing.zip").is_none());
    assert!(digest_hex("md5:abc").is_none());

    let scratch = Scratch::new("checksum");
    let file = scratch.path().join("abc");
    fs::write(&file, b"abc").unwrap();
    let actual = sha256_file(&file).unwrap();
    let listed = expected(sums, "shade-0.1.4-linux-x64.tar.gz").unwrap();
    assert!(verify("abc", &actual, &listed).is_ok());
    assert!(verify("abc", &actual, &listed.to_uppercase()).is_ok());
    let error = verify("abc", &actual, &"0".repeat(64)).unwrap_err().to_string();
    assert!(error.contains("damaged"), "{error}");
}

#[test]
fn strips_and_rejects_paths() {
    assert_eq!(stripped(Path::new("Shade-0.1.4/crates/a.rs"), 1), Some(PathBuf::from("crates/a.rs")));
    assert_eq!(stripped(Path::new("./bin/x"), 0), Some(PathBuf::from("bin/x")));
    assert_eq!(stripped(Path::new("Shade-0.1.4"), 1), None);
    assert_eq!(stripped(Path::new("../evil"), 0), None);
    assert_eq!(stripped(Path::new("/etc/passwd"), 0), None);
    assert_eq!(ArchiveKind::from_name("a.TAR.GZ"), Some(ArchiveKind::TarGz));
    assert_eq!(ArchiveKind::from_name("a.zip"), Some(ArchiveKind::Zip));
    assert_eq!(ArchiveKind::from_name("a.exe"), None);
}

#[test]
fn extracts_tar_gz() {
    let scratch = Scratch::new("tar");
    let archive = scratch.path().join("shade.tar.gz");
    tar_gz(&archive, &[("shade_studio", b"studio", 0o755), ("docs/readme.txt", b"hello", 0o644), ("../evil", b"evil", 0o644)]);
    let out = scratch.path().join("out");
    assert_eq!(extract(&archive, ArchiveKind::TarGz, &out, 0).unwrap(), 2);
    assert_eq!(fs::read(out.join("shade_studio")).unwrap(), b"studio");
    assert_eq!(fs::read(out.join("docs/readme.txt")).unwrap(), b"hello");
    assert!(!scratch.path().join("evil").exists());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(fs::metadata(out.join("shade_studio")).unwrap().permissions().mode() & 0o777, 0o755);
    }

    let source = scratch.path().join("source.tar.gz");
    tar_gz(&source, &[("Shade-0.1.4/crates/shade_core/Cargo.toml", b"[package]", 0o644), ("Shade-0.1.4/README.md", b"readme", 0o644)]);
    let tree = scratch.path().join("tree");
    assert_eq!(extract(&source, ArchiveKind::TarGz, &tree, 1).unwrap(), 2);
    assert!(tree.join("crates/shade_core/Cargo.toml").is_file());
    assert!(tree.join("README.md").is_file());

    fs::write(scratch.path().join("broken.tar.gz"), b"not gzip").unwrap();
    assert!(extract(&scratch.path().join("broken.tar.gz"), ArchiveKind::TarGz, &scratch.path().join("broken"), 0).is_err());
}

#[test]
fn extracts_zip() {
    let scratch = Scratch::new("zip");
    let archive = scratch.path().join("shade.zip");
    let big: Vec<u8> = (0..300_000u32).flat_map(|value| (value % 251).to_le_bytes()).collect();
    zip_file(&archive, &[("shade_studio.exe", &big), ("lsp/luau-lsp.exe", b"lsp"), ("notes.txt", b"stored"), ("../evil.txt", b"evil")]);
    let out = scratch.path().join("out");
    assert_eq!(extract(&archive, ArchiveKind::Zip, &out, 0).unwrap(), 3);
    assert_eq!(fs::read(out.join("shade_studio.exe")).unwrap(), big);
    assert_eq!(fs::read(out.join("notes.txt")).unwrap(), b"stored");
    assert_eq!(fs::read(out.join("lsp/luau-lsp.exe")).unwrap(), b"lsp");
    assert!(!scratch.path().join("evil.txt").exists());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(fs::metadata(out.join("shade_studio.exe")).unwrap().permissions().mode() & 0o777, 0o755);
    }

    let mut damaged = fs::read(&archive).unwrap();
    let middle = damaged.len() / 3;
    damaged[middle] ^= 0xFF;
    fs::write(scratch.path().join("damaged.zip"), damaged).unwrap();
    assert!(extract(&scratch.path().join("damaged.zip"), ArchiveKind::Zip, &scratch.path().join("damaged"), 0).is_err());
    fs::write(scratch.path().join("plain.zip"), b"not a zip").unwrap();
    assert!(extract(&scratch.path().join("plain.zip"), ArchiveKind::Zip, &scratch.path().join("plain"), 0).is_err());
}

#[test]
fn replaces_trees_file_by_file() {
    let scratch = Scratch::new("replace");
    let incoming = scratch.path().join("incoming");
    let target = scratch.path().join("bin");
    let trash = scratch.path().join(".trash");
    for (path, contents) in [("shade_studio", "new"), ("shade_player", "new"), ("lsp/server", "new")] {
        let file = incoming.join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, contents).unwrap();
    }
    for (path, contents) in [("shade_studio", "old"), ("stale", "old"), ("old/nested", "old")] {
        let file = target.join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, contents).unwrap();
    }
    fs::write(target.join("lsp"), "a file where a folder goes").unwrap();
    let journal = crate::replace_tree(&incoming, &target, &trash).unwrap();
    assert_eq!(journal.files(), ["lsp/server", "shade_player", "shade_studio"]);
    assert_eq!(fs::read_to_string(target.join("shade_studio")).unwrap(), "new");
    assert_eq!(fs::read_to_string(target.join("lsp/server")).unwrap(), "new");
    assert!(!target.join("stale").exists());
    assert!(!target.join("old").exists());

    journal.rollback().unwrap();
    assert_eq!(fs::read_to_string(target.join("shade_studio")).unwrap(), "old");
    assert_eq!(fs::read_to_string(target.join("stale")).unwrap(), "old");
    assert_eq!(fs::read_to_string(target.join("old/nested")).unwrap(), "old");
    assert_eq!(fs::read_to_string(target.join("lsp")).unwrap(), "a file where a folder goes");
    assert!(!target.join("shade_player").exists());

    fs::remove_dir_all(&incoming).unwrap();
    fs::create_dir_all(&incoming).unwrap();
    fs::write(incoming.join("shade_studio"), "newer").unwrap();
    crate::replace_tree(&incoming, &target, &trash).unwrap();
    assert_eq!(crate::replace::list_files(&target).unwrap(), [PathBuf::from("shade_studio")]);
    assert_eq!(fs::read_to_string(target.join("shade_studio")).unwrap(), "newer");
}

#[test]
fn writes_shell_links() {
    let target = Path::new("C:\\Users\\Ünï\\AppData\\Local\\Shade\\bin\\shade_studio.exe");
    let icon = Path::new("C:\\Users\\Ünï\\AppData\\Local\\Shade\\shade-studio.ico");
    let bytes = crate::lnk::build(&crate::lnk::ShellLink {
        target,
        working_dir: Some(Path::new("C:\\Users\\Ünï\\AppData\\Local\\Shade\\bin")),
        description: "Shade game engine editor",
        icon: Some(icon),
    });
    let u32_at = |offset: usize| u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap());
    assert_eq!(u32_at(0), 0x4C);
    assert_eq!(&bytes[4..20], &[0x01, 0x14, 0x02, 0x00, 0x00, 0x00, 0x00, 0x00, 0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46]);
    assert_eq!(u32_at(20), 0x02 | 0x04 | 0x10 | 0x40 | 0x80);
    let info = 0x4C;
    let info_size = u32_at(info) as usize;
    assert_eq!(u32_at(info + 4), 0x24);
    let unicode_offset = u32_at(info + 28) as usize;
    let units: Vec<u16> = bytes[info + unicode_offset..info + info_size]
        .chunks_exact(2)
        .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
        .take_while(|unit| *unit != 0)
        .collect();
    assert_eq!(String::from_utf16(&units).unwrap(), target.to_str().unwrap());
    let strings = info + info_size;
    let length = u16::from_le_bytes([bytes[strings], bytes[strings + 1]]) as usize;
    let name: Vec<u16> = bytes[strings + 2..strings + 2 + length * 2].chunks_exact(2).map(|pair| u16::from_le_bytes([pair[0], pair[1]])).collect();
    assert_eq!(String::from_utf16(&name).unwrap(), "Shade game engine editor");
    assert_eq!(&bytes[bytes.len() - 4..], &[0, 0, 0, 0]);
    assert!(crate::lnk::mentions(&bytes, target));
    assert!(crate::lnk::mentions(&bytes, icon));
    assert!(!crate::lnk::mentions(&bytes, Path::new("C:\\Other\\shade_studio.exe")));
}

#[test]
fn quotes_desktop_entries() {
    let entry = crate::shortcuts::desktop_entry(Path::new("/home/a b/$HOME/100%/shade_studio"));
    assert!(entry.contains("Exec=\"/home/a b/\\$HOME/100%%/shade_studio\"\n"), "{entry}");
    assert!(entry.contains("StartupWMClass=shade-studio"));
}

#[test]
fn reads_release_notes() {
    let notes = note_lines("A **better** Output panel.\n\n\n**Install or update**\n\n```bash\ncurl x | sh\n```\n## Output\n- Every [line](https://x) shows `time`.\n\n");
    assert_eq!(
        notes,
        vec![
            NoteLine::Text(String::from("A better Output panel.")),
            NoteLine::Gap,
            NoteLine::Heading(String::from("Install or update")),
            NoteLine::Gap,
            NoteLine::Code(String::from("curl x | sh")),
            NoteLine::Heading(String::from("Output")),
            NoteLine::Bullet(String::from("Every line shows time.")),
        ]
    );
}

#[test]
fn finds_installs_and_checks_folders() {
    let scratch = Scratch::new("layout");
    let root = scratch.path().join("Shade");
    let install = InstallDir::new(&root);
    fs::create_dir_all(install.bin()).unwrap();
    fs::write(install.studio(), b"studio").unwrap();
    assert!(InstallDir::from_executable(&install.studio()).is_err());
    fs::write(install.version_file(), "0.1.4\n").unwrap();
    assert!(InstallDir::from_executable(&install.studio()).is_err());
    fs::create_dir_all(install.source()).unwrap();
    let found = InstallDir::from_executable(&install.studio()).unwrap();
    assert_eq!(found.root.canonicalize().unwrap(), root.canonicalize().unwrap());
    assert_eq!(found.version().as_deref(), Some("0.1.4"));
    let dev = scratch.path().join("target").join("debug");
    fs::create_dir_all(&dev).unwrap();
    fs::write(dev.join("shade_studio"), b"studio").unwrap();
    let message = InstallDir::from_executable(&dev.join("shade_studio")).unwrap_err();
    assert!(message.starts_with("Updates are managed by your build"), "{message}");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(install.bin(), fs::Permissions::from_mode(0o555)).unwrap();
        let read_only = InstallDir::from_executable(&install.studio());
        fs::set_permissions(install.bin(), fs::Permissions::from_mode(0o755)).unwrap();
        assert!(read_only.unwrap_err().contains("Can't write"));
    }

    assert_eq!(check_folder(&root).state, FolderState::Installed { version: Some(String::from("0.1.4")) });
    let missing = check_folder(&scratch.path().join("new").join("deeper"));
    assert_eq!(missing.state, FolderState::Missing);
    assert!(missing.writable.is_ok());
    let empty = scratch.path().join("empty");
    fs::create_dir_all(&empty).unwrap();
    assert_eq!(check_folder(&empty).state, FolderState::Empty);
    let occupied = scratch.path().join("occupied");
    fs::create_dir_all(occupied.join("photos")).unwrap();
    let check = check_folder(&occupied);
    assert!(check.needs_confirmation());
    assert!(check.blocked().is_none());
    fs::create_dir_all(occupied.join("bin")).unwrap();
    let check = check_folder(&occupied);
    assert!(!check.needs_confirmation());
    assert!(check.blocked().unwrap().contains("bin folder"));
    let file = scratch.path().join("file");
    fs::write(&file, b"x").unwrap();
    assert_eq!(check_folder(&file).state, FolderState::NotDirectory);
    assert!(check_folder(Path::new("relative/path")).blocked().is_some());
}

pub(crate) struct Server {
    pub(crate) base: String,
    pub(crate) hits: Arc<AtomicUsize>,
}

pub(crate) const ETAG: &str = "\"release-etag\"";

pub(crate) fn serve(build: impl FnOnce(&str) -> HashMap<String, Vec<u8>>) -> Server {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let routes = Arc::new(build(&base));
    let hits = Arc::new(AtomicUsize::new(0));
    let counter = hits.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else {
                continue;
            };
            let routes = routes.clone();
            let counter = counter.clone();
            std::thread::spawn(move || {
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut request = String::new();
                reader.read_line(&mut request).unwrap_or_default();
                let mut matches_etag = false;
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap_or(0) <= 2 {
                        break;
                    }
                    if line.to_ascii_lowercase().starts_with("if-none-match:") && line.contains(ETAG) {
                        matches_etag = true;
                    }
                }
                let path = request.split_whitespace().nth(1).unwrap_or("/").split('?').next().unwrap_or("/").to_string();
                counter.fetch_add(1, Ordering::Relaxed);
                let body = routes.get(&path);
                let head = match body {
                    Some(_) if matches_etag => String::from("HTTP/1.1 304 Not Modified\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"),
                    Some(body) => format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nETag: {ETAG}\r\nConnection: close\r\n\r\n", body.len()),
                    None => String::from("HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"),
                };
                let _ = stream.write_all(head.as_bytes());
                if let Some(body) = body
                    && !matches_etag
                {
                    let _ = stream.write_all(body);
                }
            });
        }
    });
    Server { base, hits }
}

fn fake_release(scratch: &Path, version: &str, tamper: bool) -> (Server, Repository) {
    let platform = Platform::current();
    let studio = platform.executable("shade_studio");
    let player = platform.executable("shade_player");
    let archive_name = platform.archive_name(version);
    let archive = scratch.join(&archive_name);
    let contents = format!("studio {version}");
    match platform.archive_kind() {
        ArchiveKind::TarGz => tar_gz(&archive, &[(studio.as_str(), contents.as_bytes(), 0o755), (player.as_str(), b"player", 0o755)]),
        ArchiveKind::Zip => zip_file(&archive, &[(studio.as_str(), contents.as_bytes()), (player.as_str(), b"player")]),
    }
    let source = scratch.join(format!("source-{version}.tar.gz"));
    let prefix = format!("Shade-{version}");
    tar_gz(&source, &[(&format!("{prefix}/crates/shade_core/Cargo.toml"), b"[package]", 0o644), (&format!("{prefix}/VERSION"), version.as_bytes(), 0o644)]);
    let hash = sha256_file(&archive).unwrap();
    let listed = if tamper { "f".repeat(64) } else { hash };
    let archive_bytes = fs::read(&archive).unwrap();
    let source_bytes = fs::read(&source).unwrap();
    let version = version.to_string();
    let server = serve(move |base| {
        let release = serde_json::json!({
            "tag_name": format!("v{version}"),
            "name": format!("Shade {version}"),
            "body": "Test release",
            "html_url": format!("{base}/test/Shade/releases/tag/v{version}"),
            "published_at": "2026-12-01T00:00:00Z",
            "draft": false,
            "prerelease": false,
            "assets": [
                {"name": archive_name, "size": archive_bytes.len(), "browser_download_url": format!("{base}/download/{archive_name}")},
                {"name": "SHA256SUMS", "size": 100, "browser_download_url": format!("{base}/download/SHA256SUMS")}
            ]
        });
        HashMap::from([
            (String::from("/repos/test/Shade/releases/latest"), release.to_string().into_bytes()),
            (format!("/download/{archive_name}"), archive_bytes),
            (String::from("/download/SHA256SUMS"), format!("{listed}  {archive_name}\n").into_bytes()),
            (format!("/test/Shade/archive/refs/tags/v{version}.tar.gz"), source_bytes),
        ])
    });
    let repository = Repository { api: server.base.clone(), slug: String::from("test/Shade"), web: server.base.clone() };
    (server, repository)
}

pub(crate) fn scratch_dirs(scratch: &Path) -> ShortcutDirs {
    ShortcutDirs {
        desktop: Some(scratch.join("Desktop")),
        menu: Some(scratch.join("applications")),
        icons: Some(scratch.join("icons")),
        command: Some(scratch.join("local-bin")),
        create_desktop: true,
        user_path: crate::UserPath::File(scratch.join("user-path.txt")),
    }
}

pub(crate) fn options(root: &Path, repository: &Repository, scratch: &Path) -> InstallOptions {
    let dirs = scratch_dirs(scratch);
    InstallOptions {
        install: InstallDir::new(root),
        repository: repository.clone(),
        platform: Platform::current(),
        shortcuts: Some((ShortcutChoice::default(), dirs.clone())),
        source: true,
        git: false,
        force: false,
        sar: false,
        commands: dirs,
    }
}

fn old_install(root: &Path) -> InstallDir {
    let install = InstallDir::new(root);
    fs::create_dir_all(install.bin()).unwrap();
    fs::write(install.studio(), b"old studio").unwrap();
    fs::write(install.bin().join("retired_tool"), b"old").unwrap();
    fs::create_dir_all(install.source().join("crates")).unwrap();
    fs::write(install.version_file(), "0.1.4\n").unwrap();
    install
}

#[test]
fn installs_updates_and_uninstalls_from_a_release() {
    let scratch = Scratch::new("e2e");
    let (server, repository) = fake_release(scratch.path(), "9.9.9", false);
    let release = crate::github::fetch_latest(&repository).unwrap();
    assert_eq!(release.version, "9.9.9");
    assert!(release.offers_update("0.1.4"));
    assert!(!release.offers_update("9.9.9"));

    let root = scratch.path().join("Shade");
    let install = old_install(&root);
    fs::create_dir_all(install.source().join("target")).unwrap();
    fs::write(install.source().join("target").join("cache.bin"), b"cache").unwrap();

    let options = options(&root, &repository, scratch.path());
    let mut events = Vec::new();
    let outcome = crate::install(&options, &release, &mut |event| events.push(event), &AtomicBool::new(false)).unwrap();
    assert!(outcome.replaced);
    assert_eq!(outcome.previous.as_deref(), Some("0.1.4"));
    assert_eq!(outcome.source, Some(crate::source::SourceMethod::Archive));
    assert_eq!(fs::read_to_string(install.studio()).unwrap(), "studio 9.9.9");
    assert!(!install.bin().join("retired_tool").exists());
    assert_eq!(fs::read_to_string(install.source().join("VERSION")).unwrap(), "9.9.9");
    assert_eq!(fs::read(install.source().join("target").join("cache.bin")).unwrap(), b"cache");
    assert_eq!(install.version().as_deref(), Some("9.9.9"));
    assert_eq!(install.record().unwrap().tag, "v9.9.9");
    assert!(!install.staging().exists());
    assert!(!install.trash().exists());
    assert!(events.iter().any(|event| matches!(event, Event::Progress { total: Some(_), .. })));
    assert!(events.iter().any(|event| matches!(event, Event::Note(note) if note.contains("matches the SHA-256"))));
    let dirs = &options.shortcuts.as_ref().unwrap().1;
    assert_eq!(crate::shortcuts::present(&install, dirs), ShortcutChoice::default());
    assert_eq!(outcome.shortcuts.len(), install.record().unwrap().shortcuts.len());
    #[cfg(unix)]
    {
        let entry = fs::read_to_string(dirs.menu_file().unwrap()).unwrap();
        assert!(entry.contains(&install.studio().display().to_string()));
        assert_eq!(fs::read_link(dirs.command_file().unwrap()).unwrap(), install.studio());
    }

    let hits = server.hits.load(Ordering::Relaxed);
    let again = crate::install(&options, &release, &mut |_| {}, &AtomicBool::new(false)).unwrap();
    assert!(!again.replaced);
    assert_eq!(server.hits.load(Ordering::Relaxed), hits);

    let removed = crate::uninstall(&install, dirs, &mut |_| {}).unwrap();
    assert!(removed.contains(&root));
    assert!(!root.exists());
    assert_eq!(crate::shortcuts::present(&install, dirs), ShortcutChoice::NONE);
}

#[test]
fn refuses_tampered_downloads_and_keeps_the_old_install() {
    let scratch = Scratch::new("tampered");
    let (_server, repository) = fake_release(scratch.path(), "9.9.9", true);
    let release = crate::github::fetch_latest(&repository).unwrap();
    let root = scratch.path().join("Shade");
    let install = old_install(&root);
    let error = crate::install(&options(&root, &repository, scratch.path()), &release, &mut |_| {}, &AtomicBool::new(false)).unwrap_err().to_string();
    assert!(error.contains("damaged"), "{error}");
    assert_eq!(fs::read_to_string(install.studio()).unwrap(), "old studio");
    assert_eq!(install.version().as_deref(), Some("0.1.4"));
    assert!(!install.staging().exists());
}

#[cfg(unix)]
#[test]
fn rolls_back_when_the_source_cannot_be_applied() {
    use std::os::unix::fs::PermissionsExt;
    let scratch = Scratch::new("rollback");
    let (_server, repository) = fake_release(scratch.path(), "9.9.9", false);
    let release = crate::github::fetch_latest(&repository).unwrap();
    let root = scratch.path().join("Shade");
    let install = old_install(&root);
    let mut options = options(&root, &repository, scratch.path());
    options.shortcuts = None;
    let staged = crate::install::stage(&options, &release, &mut |_| {}, &AtomicBool::new(false)).unwrap();
    fs::create_dir_all(install.trash()).unwrap();
    fs::set_permissions(&root, fs::Permissions::from_mode(0o555)).unwrap();
    let result = crate::install::apply(&options, staged, &release, &mut |_| {});
    fs::set_permissions(&root, fs::Permissions::from_mode(0o755)).unwrap();
    let error = result.err().expect("the source swap should fail in a read-only folder").to_string();
    assert!(error.contains("restored"), "{error}");
    assert_eq!(fs::read_to_string(install.studio()).unwrap(), "old studio");
    assert_eq!(fs::read_to_string(install.bin().join("retired_tool")).unwrap(), "old");
    assert!(install.source().join("crates").is_dir());
    assert!(!install.source().join("VERSION").exists());
}

#[test]
fn caches_release_checks() {
    let scratch = Scratch::new("cache");
    let (server, repository) = fake_release(scratch.path(), "9.9.9", false);
    let cache = scratch.path().join("update-check.json");
    let first = crate::check::latest_release(Some(&cache), &repository, crate::check::DEFAULT_MAX_AGE, false).unwrap();
    assert_eq!(first.version, "9.9.9");
    assert_eq!(server.hits.load(Ordering::Relaxed), 1);
    let cached = crate::check::latest_release(Some(&cache), &repository, crate::check::DEFAULT_MAX_AGE, false).unwrap();
    assert_eq!(cached, first);
    assert_eq!(server.hits.load(Ordering::Relaxed), 1);
    let revalidated = crate::check::latest_release(Some(&cache), &repository, crate::check::DEFAULT_MAX_AGE, true).unwrap();
    assert_eq!(revalidated, first);
    assert_eq!(server.hits.load(Ordering::Relaxed), 2);
    let offline = Repository { api: String::from("http://127.0.0.1:9"), ..repository };
    assert!(crate::check::latest_release(Some(&scratch.path().join("other.json")), &offline, crate::check::DEFAULT_MAX_AGE, true).is_err());
}

#[test]
fn ignores_prereleases() {
    let mut release = sample_release();
    assert!(release.offers_update("0.1.3"));
    release.prerelease = true;
    assert!(!release.offers_update("0.1.3"));
    release.prerelease = false;
    release.tag = String::from("v0.2.0-rc.1");
    release.version = String::from("0.2.0-rc.1");
    assert!(!release.offers_update("0.1.3"));
}

#[test]
fn moving_an_install_keeps_the_cache_and_drops_old_shortcuts() {
    let scratch = Scratch::new("move");
    let (_server, repository) = fake_release(scratch.path(), "9.9.9", false);
    let release = crate::github::fetch_latest(&repository).unwrap();
    let old_root = scratch.path().join("Old");
    let new_root = scratch.path().join("New Folder");
    let first = options(&old_root, &repository, scratch.path());
    crate::install(&first, &release, &mut |_| {}, &AtomicBool::new(false)).unwrap();
    let old = InstallDir::new(&old_root);
    fs::create_dir_all(old.source().join("target")).unwrap();
    fs::write(old.source().join("target").join("cache.bin"), b"cache").unwrap();
    let dirs = first.shortcuts.clone().unwrap().1;
    assert_eq!(crate::shortcuts::present(&old, &dirs), ShortcutChoice::default());

    let only_desktop = ShortcutChoice { desktop: true, menu: false, command: false };
    let mut second = options(&new_root, &repository, scratch.path());
    second.shortcuts = Some((only_desktop, dirs.clone()));
    crate::install(&second, &release, &mut |_| {}, &AtomicBool::new(false)).unwrap();
    let new = InstallDir::new(&new_root);
    let removed = crate::install::retire(&old, &new, &dirs, &mut |_| {}).unwrap();
    assert!(removed.contains(&old_root));
    assert!(!old_root.exists());
    assert_eq!(fs::read(new.source().join("target").join("cache.bin")).unwrap(), b"cache");
    assert_eq!(crate::shortcuts::present(&old, &dirs), ShortcutChoice::NONE);
    assert_eq!(crate::shortcuts::present(&new, &dirs), only_desktop);
}
