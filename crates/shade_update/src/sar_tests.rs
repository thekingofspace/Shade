use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::sync::atomic::AtomicBool;

use crate::archive::ArchiveKind;
use crate::checksum::sha256_bytes;
use crate::github::Repository;
use crate::install::{Event, InstallOptions};
use crate::layout::{Components, InstallDir};
use crate::manage::{self, Component};
use crate::platform::Platform;
use crate::sar::SarChange;
use crate::tests::{Scratch, Server, options, scratch_dirs, serve, tar_gz, zip_file};
use crate::user_path::{UserPath, contains_entry, expand, with_entry, without_entry};

struct Spec {
    version: &'static str,
    sar: bool,
    tamper_sar: bool,
}

const fn release(version: &'static str) -> Spec {
    Spec { version, sar: true, tamper_sar: false }
}

const fn without_sar(version: &'static str) -> Spec {
    Spec { version, sar: false, tamper_sar: false }
}

fn studio_text(version: &str) -> String {
    format!("studio {version}")
}

fn sar_text(version: &str) -> String {
    format!("sar {version}")
}

fn publish(scratch: &Path, specs: &[Spec], latest: &str) -> (Server, Repository) {
    let platform = Platform::current();
    let studio = platform.executable("shade_studio");
    let player = platform.executable("shade_player");
    let mut built = Vec::new();
    for spec in specs {
        let version = spec.version;
        let folder = scratch.join(format!("release-{version}"));
        fs::create_dir_all(&folder).unwrap();
        let archive_name = platform.archive_name(version);
        let archive = folder.join(&archive_name);
        let contents = studio_text(version);
        match platform.archive_kind() {
            ArchiveKind::TarGz => tar_gz(&archive, &[(studio.as_str(), contents.as_bytes(), 0o755), (player.as_str(), b"player", 0o755)]),
            ArchiveKind::Zip => zip_file(&archive, &[(studio.as_str(), contents.as_bytes()), (player.as_str(), b"player")]),
        }
        let source = folder.join("source.tar.gz");
        let prefix = format!("Shade-{version}");
        tar_gz(&source, &[(&format!("{prefix}/crates/shade_core/Cargo.toml"), b"[package]", 0o644), (&format!("{prefix}/VERSION"), version.as_bytes(), 0o644)]);
        let sar = spec.sar.then(|| sar_text(version).into_bytes());
        let sar_listed = sar.as_ref().map(|bytes| if spec.tamper_sar { "e".repeat(64) } else { sha256_bytes(bytes) });
        built.push((version.to_string(), archive_name, fs::read(&archive).unwrap(), fs::read(&source).unwrap(), sar, sar_listed));
    }
    let latest = latest.to_string();
    let server = serve(move |base| {
        let mut routes = HashMap::new();
        for (version, archive_name, archive, source, sar, sar_listed) in built {
            let download = |name: &str| format!("{base}/download/v{version}/{name}");
            let mut assets = vec![
                serde_json::json!({"name": archive_name, "size": archive.len(), "browser_download_url": download(&archive_name)}),
                serde_json::json!({"name": "SHA256SUMS", "size": 100, "browser_download_url": download("SHA256SUMS")}),
            ];
            let mut sums = format!("{}  {archive_name}\n", sha256_bytes(&archive));
            if let (Some(sar), Some(listed)) = (sar, sar_listed) {
                let name = platform.sar_asset();
                assets.push(serde_json::json!({"name": name, "size": sar.len(), "browser_download_url": download(name), "digest": format!("sha256:{listed}")}));
                sums.push_str(&format!("{listed}  {name}\n"));
                routes.insert(format!("/download/v{version}/{name}"), sar);
            }
            let json = serde_json::json!({
                "tag_name": format!("v{version}"),
                "name": format!("Shade {version}"),
                "body": "Test release",
                "html_url": format!("{base}/test/Shade/releases/tag/v{version}"),
                "published_at": "2026-12-01T00:00:00Z",
                "draft": false,
                "prerelease": false,
                "assets": assets,
            })
            .to_string()
            .into_bytes();
            if version == latest {
                routes.insert(String::from("/repos/test/Shade/releases/latest"), json.clone());
            }
            routes.insert(format!("/repos/test/Shade/releases/tags/v{version}"), json);
            routes.insert(format!("/download/v{version}/{archive_name}"), archive);
            routes.insert(format!("/download/v{version}/SHA256SUMS"), sums.into_bytes());
            routes.insert(format!("/test/Shade/archive/refs/tags/v{version}.tar.gz"), source);
        }
        routes
    });
    let repository = Repository { api: server.base.clone(), slug: String::from("test/Shade"), web: server.base.clone() };
    (server, repository)
}

fn with_repository(options: &InstallOptions, repository: &Repository) -> InstallOptions {
    let mut options = options.clone();
    options.repository = repository.clone();
    options
}

fn quiet() -> impl FnMut(Event) {
    |_| {}
}

fn link(scratch: &Path) -> std::path::PathBuf {
    scratch_dirs(scratch).sar_link().unwrap()
}

fn path_value(scratch: &Path) -> String {
    UserPath::File(scratch.join("user-path.txt")).read().unwrap().unwrap()
}

fn assert_sar(install: &InstallDir, scratch: &Path, version: &str) {
    assert_eq!(fs::read_to_string(install.sar()).unwrap(), sar_text(version));
    assert_eq!(install.components().sar.as_deref(), Some(version));
    let record = install.record().unwrap();
    assert!(record.sar);
    assert_eq!(record.sar_version, version);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(fs::metadata(install.sar()).unwrap().permissions().mode() & 0o111, 0o111);
        assert_eq!(fs::read_link(link(scratch)).unwrap(), install.sar());
    }
    assert!(contains_entry(&path_value(scratch), &install.sar_folder().display().to_string(), &|_| None));
}

fn assert_no_sar(install: &InstallDir, scratch: &Path) {
    assert!(!install.sar().exists());
    assert!(fs::symlink_metadata(link(scratch)).is_err());
    assert!(!contains_entry(&path_value(scratch), &install.sar_folder().display().to_string(), &|_| None));
}

#[test]
fn installs_studio_with_and_without_sar() {
    let scratch = Scratch::new("sar-install");
    let (_server, repository) = publish(scratch.path(), &[release("1.0.0")], "1.0.0");
    let latest = crate::github::fetch_latest(&repository).unwrap();
    assert!(latest.sar(Platform::current()).is_some());

    let with = scratch.path().join("With");
    let mut chosen = options(&with, &repository, scratch.path());
    chosen.sar = true;
    let mut events = Vec::new();
    let outcome = crate::install(&chosen, &latest, &mut |event| events.push(event), &AtomicBool::new(false)).unwrap();
    let install = InstallDir::new(&with);
    assert_eq!(outcome.sar, Some(SarChange::Installed { version: String::from("1.0.0"), previous: None }));
    assert_eq!(fs::read_to_string(install.studio()).unwrap(), studio_text("1.0.0"));
    assert_sar(&install, scratch.path(), "1.0.0");
    assert_eq!(install.components(), Components { studio: Some(String::from("1.0.0")), sar: Some(String::from("1.0.0")) });
    assert!(outcome.notes.iter().any(|note| note.contains("new terminal")));
    assert!(events.iter().any(|event| matches!(event, Event::Note(note) if note.contains(Platform::current().sar_asset()) && note.contains("matches the SHA-256"))));
    crate::uninstall(&install, &scratch_dirs(scratch.path()), &mut quiet()).unwrap();

    let without = scratch.path().join("Without");
    let outcome = crate::install(&options(&without, &repository, scratch.path()), &latest, &mut quiet(), &AtomicBool::new(false)).unwrap();
    let install = InstallDir::new(&without);
    assert_eq!(outcome.sar, None);
    assert_no_sar(&install, scratch.path());
    assert_eq!(install.components(), Components { studio: Some(String::from("1.0.0")), sar: None });
    let record = install.record().unwrap();
    assert_eq!((record.studio, record.sar), (Some(true), false));
}

#[test]
fn engine_updates_also_update_sar() {
    let scratch = Scratch::new("sar-update");
    let (_old, first) = publish(scratch.path(), &[release("1.0.0")], "1.0.0");
    let root = scratch.path().join("Shade");
    let mut chosen = options(&root, &first, scratch.path());
    chosen.sar = true;
    crate::install(&chosen, &crate::github::fetch_latest(&first).unwrap(), &mut quiet(), &AtomicBool::new(false)).unwrap();

    let (_new, second) = publish(scratch.path(), &[release("1.0.0"), release("1.1.0")], "1.1.0");
    let update = with_repository(&options(&root, &second, scratch.path()), &second);
    let latest = crate::github::fetch_latest(&second).unwrap();
    let outcome = crate::install(&update, &latest, &mut quiet(), &AtomicBool::new(false)).unwrap();
    let install = InstallDir::new(&root);
    assert_eq!(outcome.sar, Some(SarChange::Installed { version: String::from("1.1.0"), previous: Some(String::from("1.0.0")) }));
    assert_eq!(fs::read_to_string(install.studio()).unwrap(), studio_text("1.1.0"));
    assert_sar(&install, scratch.path(), "1.1.0");
    assert!(!install.staging().exists());
    assert!(!install.trash().exists());
}

#[test]
fn releases_without_sar_keep_the_installed_one() {
    let scratch = Scratch::new("sar-missing");
    let (_old, first) = publish(scratch.path(), &[release("1.0.0")], "1.0.0");
    let root = scratch.path().join("Shade");
    let mut chosen = options(&root, &first, scratch.path());
    chosen.sar = true;
    crate::install(&chosen, &crate::github::fetch_latest(&first).unwrap(), &mut quiet(), &AtomicBool::new(false)).unwrap();

    let (_new, second) = publish(scratch.path(), &[without_sar("1.1.0")], "1.1.0");
    let latest = crate::github::fetch_latest(&second).unwrap();
    let mut events = Vec::new();
    let outcome = crate::install(&options(&root, &second, scratch.path()), &latest, &mut |event| events.push(event), &AtomicBool::new(false)).unwrap();
    let install = InstallDir::new(&root);
    assert!(outcome.replaced);
    assert_eq!(fs::read_to_string(install.studio()).unwrap(), studio_text("1.1.0"));
    assert_eq!(outcome.sar, Some(SarChange::Kept { version: String::from("1.0.0") }));
    assert!(outcome.warnings.iter().any(|warning| warning.contains("no shade-sar download") && warning.contains("kept")), "{:?}", outcome.warnings);
    assert!(events.iter().any(|event| matches!(event, Event::Note(note) if note.contains("was kept"))));
    assert_sar(&install, scratch.path(), "1.0.0");
    assert_eq!(install.version().as_deref(), Some("1.1.0"));
    assert_eq!(manage::available(&install.components(), &latest, Platform::current()), manage::Available::default());
    let updated = manage::update(&options(&root, &second, scratch.path()), &latest, None, &mut quiet(), &AtomicBool::new(false)).unwrap();
    assert!(updated.is_empty());

    let fresh = scratch.path().join("Fresh");
    let mut wanted = options(&fresh, &second, scratch.path());
    wanted.sar = true;
    let outcome = crate::install(&wanted, &latest, &mut quiet(), &AtomicBool::new(false)).unwrap();
    assert_eq!(outcome.sar, Some(SarChange::Unavailable));
    assert!(!InstallDir::new(&fresh).sar().exists());
    assert_eq!(InstallDir::new(&fresh).components().sar, None);
}

#[test]
fn a_damaged_sar_download_keeps_the_old_install() {
    let scratch = Scratch::new("sar-tampered");
    let (_old, first) = publish(scratch.path(), &[release("1.0.0")], "1.0.0");
    let root = scratch.path().join("Shade");
    let mut chosen = options(&root, &first, scratch.path());
    chosen.sar = true;
    crate::install(&chosen, &crate::github::fetch_latest(&first).unwrap(), &mut quiet(), &AtomicBool::new(false)).unwrap();

    let (_new, second) = publish(scratch.path(), &[Spec { version: "1.1.0", sar: true, tamper_sar: true }], "1.1.0");
    let latest = crate::github::fetch_latest(&second).unwrap();
    let error = crate::install(&options(&root, &second, scratch.path()), &latest, &mut quiet(), &AtomicBool::new(false)).unwrap_err().to_string();
    assert!(error.contains("damaged"), "{error}");
    let install = InstallDir::new(&root);
    assert_eq!(fs::read_to_string(install.studio()).unwrap(), studio_text("1.0.0"));
    assert_eq!(install.version().as_deref(), Some("1.0.0"));
    assert_sar(&install, scratch.path(), "1.0.0");
    assert!(!install.staging().exists());

    let error = crate::sar::install(&options(&root, &second, scratch.path()), &latest, &mut quiet(), &AtomicBool::new(false)).unwrap_err().to_string();
    assert!(error.contains("damaged"), "{error}");
    assert_sar(&install, scratch.path(), "1.0.0");
}

#[test]
fn installs_sar_later_from_the_engine_release_and_removes_it() {
    let scratch = Scratch::new("sar-later");
    let (_server, repository) = publish(scratch.path(), &[release("1.0.0"), release("1.1.0"), without_sar("1.2.0")], "1.1.0");
    let root = scratch.path().join("Shade");
    let first = crate::github::fetch_tag(&repository, "v1.0.0").unwrap();
    crate::install(&options(&root, &repository, scratch.path()), &first, &mut quiet(), &AtomicBool::new(false)).unwrap();
    let install = InstallDir::new(&root);
    assert_no_sar(&install, scratch.path());

    let latest = crate::github::fetch_latest(&repository).unwrap();
    let outcome = manage::install_sar(&options(&root, &repository, scratch.path()), Some(&latest), &mut quiet(), &AtomicBool::new(false)).unwrap();
    assert_eq!(outcome.version, "1.0.0");
    assert_sar(&install, scratch.path(), "1.0.0");
    assert_eq!(fs::read_to_string(install.studio()).unwrap(), studio_text("1.0.0"));

    let removed = crate::sar::remove(&install, &scratch_dirs(scratch.path()), &mut quiet()).unwrap();
    assert!(removed.contains(&install.sar()));
    assert_no_sar(&install, scratch.path());
    assert_eq!(install.components(), Components { studio: Some(String::from("1.0.0")), sar: None });
    assert!(install.studio().is_file());
    assert!(crate::sar::remove(&install, &scratch_dirs(scratch.path()), &mut quiet()).is_err());

    let other = scratch.path().join("Other");
    let pinned = crate::github::fetch_tag(&repository, "v1.2.0").unwrap();
    crate::install(&options(&other, &repository, scratch.path()), &pinned, &mut quiet(), &AtomicBool::new(false)).unwrap();
    let outcome = manage::install_sar(&options(&other, &repository, scratch.path()), None, &mut quiet(), &AtomicBool::new(false)).unwrap();
    assert_eq!(outcome.version, "1.1.0");
    assert!(outcome.notes.iter().any(|note| note.contains("1.2.0") && note.contains("latest release (1.1.0)")), "{:?}", outcome.notes);
}

#[test]
fn uninstalling_removes_sar_its_link_and_path_entry() {
    let scratch = Scratch::new("sar-uninstall");
    let (_server, repository) = publish(scratch.path(), &[release("1.0.0")], "1.0.0");
    let root = scratch.path().join("Shade");
    let mut chosen = options(&root, &repository, scratch.path());
    chosen.sar = true;
    fs::write(scratch.path().join("user-path.txt"), "%HOME%\\tools;C:\\Other").unwrap();
    crate::install(&chosen, &crate::github::fetch_latest(&repository).unwrap(), &mut quiet(), &AtomicBool::new(false)).unwrap();
    let install = InstallDir::new(&root);
    assert_sar(&install, scratch.path(), "1.0.0");
    let removed = crate::uninstall(&install, &scratch_dirs(scratch.path()), &mut quiet()).unwrap();
    assert!(removed.contains(&root));
    assert!(!root.exists());
    assert_no_sar(&install, scratch.path());
    assert_eq!(path_value(scratch.path()), "%HOME%\\tools;C:\\Other");
}

#[test]
fn sar_alone_installs_updates_and_removes() {
    let scratch = Scratch::new("sar-only");
    let (_old, first) = publish(scratch.path(), &[release("1.0.0")], "1.0.0");
    let root = scratch.path().join("Mods");
    let outcome = manage::install_sar(&options(&root, &first, scratch.path()), None, &mut quiet(), &AtomicBool::new(false)).unwrap();
    assert_eq!(outcome.version, "1.0.0");
    let install = InstallDir::new(&root);
    assert_sar(&install, scratch.path(), "1.0.0");
    assert!(!install.studio().exists());
    assert!(!install.source().exists());
    assert!(!install.version_file().exists());
    assert!(install.is_installed());
    assert_eq!(install.version(), None);
    assert_eq!(install.components(), Components { studio: None, sar: Some(String::from("1.0.0")) });
    assert_eq!(install.record().unwrap().studio, Some(false));

    let (_new, second) = publish(scratch.path(), &[release("1.0.0"), release("1.1.0")], "1.1.0");
    let latest = crate::github::fetch_latest(&second).unwrap();
    assert_eq!(manage::available(&install.components(), &latest, Platform::current()), manage::Available { studio: None, sar: Some(String::from("1.1.0")) });
    let error = manage::update(&options(&root, &second, scratch.path()), &latest, Some(Component::Studio), &mut quiet(), &AtomicBool::new(false)).unwrap_err();
    assert!(error.to_string().contains("isn't installed"));
    let updated = manage::update(&options(&root, &second, scratch.path()), &latest, None, &mut quiet(), &AtomicBool::new(false)).unwrap();
    assert!(updated.studio.is_none());
    assert_eq!(updated.sar.as_ref().map(|sar| sar.version.as_str()), Some("1.1.0"));
    assert_sar(&install, scratch.path(), "1.1.0");
    assert!(!install.studio().exists());

    crate::sar::remove(&install, &scratch_dirs(scratch.path()), &mut quiet()).unwrap();
    assert!(!root.exists());
    assert_no_sar(&install, scratch.path());
}

#[test]
fn studio_alone_and_removing_studio_keeps_sar() {
    let scratch = Scratch::new("sar-keep");
    let (_server, repository) = publish(scratch.path(), &[release("1.0.0")], "1.0.0");
    let latest = crate::github::fetch_latest(&repository).unwrap();
    let alone = scratch.path().join("Alone");
    crate::install(&options(&alone, &repository, scratch.path()), &latest, &mut quiet(), &AtomicBool::new(false)).unwrap();
    assert_eq!(InstallDir::new(&alone).components(), Components { studio: Some(String::from("1.0.0")), sar: None });
    let removed = crate::remove_studio(&InstallDir::new(&alone), &scratch_dirs(scratch.path()), &mut quiet()).unwrap();
    assert!(removed.contains(&alone));
    assert!(!alone.exists());

    let root = scratch.path().join("Both");
    let mut chosen = options(&root, &repository, scratch.path());
    chosen.sar = true;
    crate::install(&chosen, &latest, &mut quiet(), &AtomicBool::new(false)).unwrap();
    let install = InstallDir::new(&root);
    let dirs = scratch_dirs(scratch.path());
    assert!(crate::shortcuts::present(&install, &dirs).menu);
    manage::remove(Component::Studio, &install, &dirs, &mut quiet()).unwrap();
    assert!(!install.studio().exists());
    assert!(!install.source().exists());
    assert!(!install.version_file().exists());
    assert_eq!(crate::shortcuts::present(&install, &dirs), crate::ShortcutChoice::NONE);
    assert_eq!(install.components(), Components { studio: None, sar: Some(String::from("1.0.0")) });
    assert_sar(&install, scratch.path(), "1.0.0");
    assert!(manage::remove(Component::Studio, &install, &dirs, &mut quiet()).is_err());

    crate::install(&options(&root, &repository, scratch.path()), &latest, &mut quiet(), &AtomicBool::new(false)).unwrap();
    assert_eq!(install.components(), Components { studio: Some(String::from("1.0.0")), sar: Some(String::from("1.0.0")) });
    assert_sar(&install, scratch.path(), "1.0.0");
}

#[test]
fn old_records_read_as_studio_only() {
    let scratch = Scratch::new("sar-old-record");
    let install = InstallDir::new(scratch.path().join("Shade"));
    fs::create_dir_all(install.bin()).unwrap();
    fs::write(install.studio(), b"old studio").unwrap();
    fs::write(install.version_file(), "0.2.5\n").unwrap();
    fs::write(install.record_file(), "\u{feff}{\"version\":\"0.2.4\",\"tag\":\"v0.2.4\",\"installed_at\":1,\"source\":\"git\",\"shortcuts\":[]}").unwrap();
    let record = install.record().unwrap();
    assert_eq!((record.studio, record.sar), (None, false));
    assert_eq!(install.components(), Components { studio: Some(String::from("0.2.5")), sar: None });
    let current = install.current_record();
    assert_eq!((current.studio, current.version.as_str(), current.tag.as_str()), (Some(true), "0.2.5", "v0.2.5"));
    fs::remove_file(install.record_file()).unwrap();
    assert_eq!(install.components(), Components { studio: Some(String::from("0.2.5")), sar: None });
}

#[test]
fn updates_one_component_or_all() {
    let scratch = Scratch::new("sar-update-all");
    let (_old, first) = publish(scratch.path(), &[release("1.0.0")], "1.0.0");
    let first_release = crate::github::fetch_latest(&first).unwrap();
    let studio_root = scratch.path().join("Studio");
    let both_root = scratch.path().join("Both");
    crate::install(&options(&studio_root, &first, scratch.path()), &first_release, &mut quiet(), &AtomicBool::new(false)).unwrap();
    let mut chosen = options(&both_root, &first, scratch.path());
    chosen.sar = true;
    crate::install(&chosen, &first_release, &mut quiet(), &AtomicBool::new(false)).unwrap();

    let (_new, second) = publish(scratch.path(), &[release("1.0.0"), release("1.1.0")], "1.1.0");
    let latest = crate::github::fetch_latest(&second).unwrap();
    let studio = InstallDir::new(&studio_root);
    let both = InstallDir::new(&both_root);
    let error = manage::update(&options(&studio_root, &second, scratch.path()), &latest, Some(Component::Sar), &mut quiet(), &AtomicBool::new(false)).unwrap_err();
    assert!(error.to_string().contains("shade-sar isn't installed"));
    let updated = manage::update(&options(&studio_root, &second, scratch.path()), &latest, Some(Component::Studio), &mut quiet(), &AtomicBool::new(false)).unwrap();
    assert!(updated.studio.as_ref().is_some_and(|outcome| outcome.replaced));
    assert_eq!(studio.components(), Components { studio: Some(String::from("1.1.0")), sar: None });

    assert_eq!(manage::available(&both.components(), &latest, Platform::current()), manage::Available { studio: Some(String::from("1.1.0")), sar: Some(String::from("1.1.0")) });
    let updated = manage::update(&options(&both_root, &second, scratch.path()), &latest, Some(Component::Sar), &mut quiet(), &AtomicBool::new(false)).unwrap();
    assert!(updated.is_empty());
    assert!(updated.notes.iter().any(|note| note.contains("follows Shade Studio")));
    assert_eq!(both.components(), Components { studio: Some(String::from("1.0.0")), sar: Some(String::from("1.0.0")) });

    let updated = manage::update(&options(&both_root, &second, scratch.path()), &latest, None, &mut quiet(), &AtomicBool::new(false)).unwrap();
    assert!(updated.studio.is_some());
    assert_eq!(both.components(), Components { studio: Some(String::from("1.1.0")), sar: Some(String::from("1.1.0")) });
    assert_eq!(fs::read_to_string(both.studio()).unwrap(), studio_text("1.1.0"));
    assert_sar(&both, scratch.path(), "1.1.0");
    assert!(manage::update(&options(&both_root, &second, scratch.path()), &latest, None, &mut quiet(), &AtomicBool::new(false)).unwrap().is_empty());
    assert_eq!(manage::available(&both.components(), &latest, Platform::current()), manage::Available::default());
}

#[test]
fn edits_the_user_path_without_touching_other_entries() {
    let none = |_: &str| None;
    let home = |name: &str| (name == "LOCALAPPDATA").then(|| String::from("C:\\Users\\me\\AppData\\Local"));
    let ours = "C:\\Users\\me\\AppData\\Local\\Shade\\cli";
    assert_eq!(with_entry("", ours, &none).as_deref(), Some(ours));
    let base = "%USERPROFILE%\\.cargo\\bin;C:\\Windows\\system32";
    let added = with_entry(base, ours, &none).unwrap();
    assert_eq!(added, format!("{base};{ours}"));
    assert_eq!(with_entry(&added, ours, &none), None);
    assert_eq!(with_entry(&added, "c:/users/ME/appdata/local/shade/cli/", &none), None);
    assert_eq!(with_entry("C:\\a;", ours, &none).unwrap(), format!("C:\\a;{ours}"));
    assert_eq!(with_entry("%LOCALAPPDATA%\\Shade\\cli;C:\\a", ours, &home), None);
    assert_eq!(with_entry("\"C:\\Users\\me\\AppData\\Local\\Shade\\cli\"", ours, &none), None);
    assert_eq!(without_entry(&added, ours, &none).as_deref(), Some(base));
    assert_eq!(without_entry(base, ours, &none), None);
    assert_eq!(without_entry(&format!("C:\\a;;{ours}\\;%X%\\b"), ours, &none).as_deref(), Some("C:\\a;;%X%\\b"));
    assert_eq!(without_entry(&format!("{ours};C:\\a;{ours}"), ours, &none).as_deref(), Some("C:\\a"));
    assert_eq!(without_entry("%LOCALAPPDATA%\\Shade\\cli;C:\\a", ours, &home).as_deref(), Some("C:\\a"));
    assert_eq!(expand("%LOCALAPPDATA%\\x;%MISSING%\\y;100%", &home), "C:\\Users\\me\\AppData\\Local\\x;%MISSING%\\y;100%");
    assert!(contains_entry("C:\\A\\;d:\\b", "c:\\a", &none));

    let scratch = Scratch::new("user-path");
    let store = UserPath::File(scratch.path().join("path.txt"));
    fs::write(scratch.path().join("path.txt"), "%SystemRoot%\\system32;C:\\Tools\n").unwrap();
    let folder = Path::new("C:\\Shade\\cli");
    assert!(store.add(folder).unwrap());
    assert!(!store.add(folder).unwrap());
    assert!(store.contains(folder));
    assert_eq!(store.read().unwrap().unwrap(), "%SystemRoot%\\system32;C:\\Tools;C:\\Shade\\cli");
    assert!(store.remove(folder).unwrap());
    assert!(!store.remove(folder).unwrap());
    assert_eq!(store.read().unwrap().unwrap(), "%SystemRoot%\\system32;C:\\Tools");
    assert!(!UserPath::Skip.add(folder).unwrap());
}

#[test]
fn parses_components_and_rustup_checks() {
    assert_eq!(Component::parse_list("studio, SAR,rust,sar").unwrap(), vec![Component::Studio, Component::Sar, Component::Rust]);
    assert_eq!(Component::parse_list("shade-sar").unwrap(), vec![Component::Sar]);
    assert!(Component::parse_list("studio,editor").is_err());
    let text = "stable-x86_64-unknown-linux-gnu - Update available : 1.90.0 (1159e78c4 2025-09-14) -> 1.91.0 (f8297e351 2025-10-28)\nrustup - Up to date : 1.28.2";
    assert_eq!(crate::rustup::parse_check(text, Platform::Linux), Some(true));
    let text = "stable-x86_64-pc-windows-gnu - Up to date : 1.91.0 (f8297e351 2025-10-28)\nrustup - Up to date : 1.28.2";
    assert_eq!(crate::rustup::parse_check(text, Platform::Windows), Some(false));
    assert_eq!(crate::rustup::parse_check("rustup - Up to date : 1.28.2", Platform::Linux), None);

    let scratch = Scratch::new("rust-record");
    let file = scratch.path().join("rust.json");
    let cargo = scratch.path().join("cargo");
    fs::create_dir_all(cargo.join("bin")).unwrap();
    let record = crate::RustRecord { cargo_home: cargo.clone(), rustup_home: scratch.path().join("rustup"), installed_at: 1 };
    fs::write(&file, serde_json::to_vec(&record).unwrap()).unwrap();
    assert_eq!(crate::rustup::read_record(&file), Some(record));
    let removed = crate::rustup::remove_recorded(&file, &mut quiet(), &AtomicBool::new(false)).unwrap();
    assert!(removed.contains(&cargo));
    assert!(!cargo.exists());
    assert!(!file.exists());
    assert!(crate::rustup::remove_recorded(&file, &mut quiet(), &AtomicBool::new(false)).is_err());
}
