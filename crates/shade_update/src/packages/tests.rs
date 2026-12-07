use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;

use super::index::{Index, PackageFile, PackageVersion, generate, valid_file_path, valid_name};
use super::project::{InstallOptions, Lockfile, diff, install, local_state, localize_manifest, lock_path, package_dir, remove, scan};
use super::source::{Source, download, fetch_index};
use crate::checksum::sha256_bytes;
use crate::tests::{Scratch, serve};

const LIB: &str = "pub fn hello() {}\n";

fn write(path: &Path, contents: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, contents).unwrap();
}

fn cargo(version: &str) -> String {
    format!("[package]\nname = \"shade_radar\"\nversion = \"{version}\"\nedition = \"2024\"\n\n[dependencies]\nshade_core = {{ path = \"../../crates/shade_core\", features = [\"x\"] }}\nserde_json = \"1\"\n")
}

fn make_package(root: &Path, version: &str, lib: &str) {
    let folder = root.join("radar");
    write(
        &folder.join("shade-package.json"),
        r#"{"name":"radar","display_name":"Radar","description":"Pings things","author":"Tester","license":"MIT","tags":["sensors","demo"],"min_shade":"0.1.0","platforms":["linux","windows"]}"#,
    );
    write(&folder.join("Cargo.toml"), &cargo(version));
    write(&folder.join("src/lib.rs"), lib);
    write(&folder.join("README.md"), "# Radar\n");
    write(&folder.join(".hidden"), "skip");
    write(&folder.join("target/debug/junk"), "skip");
    write(&folder.join("Cargo.lock"), "skip");
}

fn build_index(root: &Path, previous: Option<&Index>) -> Index {
    let generated = generate(root, previous, &mut |_, _| Some(String::from("0123abcd"))).unwrap();
    fs::write(root.join("index.json"), generated.index.to_json()).unwrap();
    generated.index
}

fn engine(scratch: &Scratch) -> PathBuf {
    let engine = scratch.path().join("engine");
    write(&engine.join("crates/shade_core/Cargo.toml"), "[package]\nname = \"shade_core\"\n");
    engine
}

fn install_from(source: &Source, project: &Path, engine: &Path, version: Option<&str>, overwrite: bool) -> crate::Result<super::Installed> {
    let fetched = fetch_index(source, None)?;
    let package = fetched.index.find("radar").unwrap().clone();
    let version = match version {
        Some(version) => package.version(version).unwrap().clone(),
        None => package.latest_version().unwrap().clone(),
    };
    let files = download(source, &package, &version, None, &mut |_, _| {})?;
    install(project, &package, &version, files, &InstallOptions { engine_root: Some(engine), overwrite, source: &source.label() })
}

#[test]
fn generated_index_round_trips_and_skips_build_output() {
    let scratch = Scratch::new("packages-generate");
    make_package(scratch.path(), "0.1.0", LIB);
    let index = build_index(scratch.path(), None);
    let package = index.find("radar").unwrap();
    assert_eq!(package.crate_name, "shade_radar");
    assert_eq!(package.latest, "0.1.0");
    assert_eq!(package.path, "radar");
    assert_eq!(index.tags(), ["demo", "sensors"]);
    let version = package.latest_version().unwrap();
    let paths: Vec<&str> = version.files.iter().map(|file| file.path.as_str()).collect();
    assert_eq!(paths, ["Cargo.toml", "README.md", "shade-package.json", "src/lib.rs"]);
    let lib = version.files.iter().find(|file| file.path == "src/lib.rs").unwrap();
    assert_eq!(lib.sha256, sha256_bytes(LIB.as_bytes()));
    assert_eq!(lib.size, LIB.len() as u64);
    let parsed = Index::parse(fs::read(scratch.path().join("index.json")).unwrap().as_slice()).unwrap();
    assert_eq!(parsed, index);
    assert!(package.matches("ping", None));
    assert!(package.matches("", Some("Demo")));
    assert!(!package.matches("", Some("audio")));
    assert!(version.incompatibility("0.0.9", "linux").unwrap().contains("needs Shade 0.1.0"));
    assert!(version.incompatibility("0.2.2", "linux").is_none());
}

#[test]
fn generate_moves_old_versions_to_git_refs() {
    let scratch = Scratch::new("packages-history");
    make_package(scratch.path(), "0.1.0", LIB);
    let first = build_index(scratch.path(), None);
    make_package(scratch.path(), "0.2.0", "pub fn hello() { }\n");
    let mut asked = Vec::new();
    let second = generate(scratch.path(), Some(&first), &mut |path, version| {
        asked.push(format!("{path}@{}", version.version));
        Some(String::from("feedbeef"))
    })
    .unwrap();
    assert_eq!(asked, ["radar@0.1.0"]);
    let package = second.index.find("radar").unwrap();
    let versions: Vec<(&str, Option<&str>)> = package.versions.iter().map(|version| (version.version.as_str(), version.git_ref.as_deref())).collect();
    assert_eq!(versions, [("0.2.0", None), ("0.1.0", Some("feedbeef"))]);
    let third = generate(scratch.path(), Some(&second.index), &mut |_, _| panic!("refs are kept")).unwrap();
    assert_eq!(third.index, second.index);
    let dropped = generate(scratch.path(), Some(&first), &mut |_, _| None).unwrap();
    assert_eq!(dropped.index.find("radar").unwrap().versions.len(), 1);
    assert!(dropped.warnings.iter().any(|warning| warning.contains("0.1.0") && warning.contains("dropped")));
}

#[test]
fn index_validation_refuses_unsafe_entries() {
    for path in ["../escape", "/etc/passwd", "a\\b", ".cargo/config.toml", "src/../x", "C:/x", "target/a", "CON", "src/nul.txt", "a//b", ""] {
        assert!(!valid_file_path(path), "{path} should be refused");
    }
    for path in ["Cargo.toml", "src/lib.rs", "assets/icons/a b.png"] {
        assert!(valid_file_path(path), "{path} should be allowed");
    }
    assert!(valid_name("discord-presence") && !valid_name("../x") && !valid_name("Upper") && !valid_name(""));
    let file = PackageFile { path: String::from("Cargo.toml"), size: 1, sha256: "a".repeat(64) };
    let version = PackageVersion { version: String::from("1.0.0"), min_shade: String::new(), platforms: vec![String::from("linux")], git_ref: None, files: vec![file] };
    let package = super::Package {
        name: String::from("ok"),
        display_name: String::from("Ok"),
        description: String::new(),
        author: String::new(),
        license: String::new(),
        tags: Vec::new(),
        homepage: String::new(),
        path: String::from("ok"),
        crate_name: String::from("ok"),
        latest: String::from("1.0.0"),
        versions: vec![version.clone()],
    };
    let good = Index { schema: 1, packages: vec![package.clone()] };
    assert!(Index::parse(good.to_json().as_bytes()).is_ok());
    let mut bad = good.clone();
    bad.packages[0].versions[0].files[0].path = String::from("../Cargo.toml");
    assert!(Index::parse(bad.to_json().as_bytes()).unwrap_err().to_string().contains("unsafe file path"));
    let mut bad = good.clone();
    bad.packages[0].latest = String::from("2.0.0");
    assert!(Index::parse(bad.to_json().as_bytes()).unwrap_err().to_string().contains("not listed"));
    let mut bad = good.clone();
    bad.packages[0].versions[0].platforms = vec![String::from("mac")];
    assert!(Index::parse(bad.to_json().as_bytes()).is_err());
    let mut bad = good.clone();
    bad.packages.push(package);
    assert!(Index::parse(bad.to_json().as_bytes()).unwrap_err().to_string().contains("twice"));
    let newer = good.to_json().replace("\"schema\": 1", "\"schema\": 2");
    assert!(Index::parse(newer.as_bytes()).unwrap_err().to_string().contains("Update Shade"));
    assert!(Index::parse(b"{\"packages\": []}").is_err());
}

#[test]
fn install_update_and_remove_in_a_project() {
    let scratch = Scratch::new("packages-install");
    let index_root = scratch.path().join("index");
    make_package(&index_root, "0.1.0", LIB);
    let first = build_index(&index_root, None);
    let project = scratch.path().join("project");
    fs::create_dir_all(&project).unwrap();
    let engine = engine(&scratch);
    let source = Source::Local(index_root.clone());

    let installed = install_from(&source, &project, &engine, None, false).unwrap();
    assert_eq!((installed.version.as_str(), installed.previous.as_deref(), installed.trashed.as_ref()), ("0.1.0", None, None));
    let folder = package_dir(&project, "radar");
    assert_eq!(fs::read_to_string(folder.join("src/lib.rs")).unwrap(), LIB);
    assert!(!folder.join(".hidden").exists() && !folder.join("target").exists() && !folder.join("Cargo.lock").exists());
    let manifest = fs::read_to_string(folder.join("Cargo.toml")).unwrap();
    let engine_core = engine.join("crates").join("shade_core");
    assert!(manifest.contains(&format!("shade_core = {{ path = '{}', features = [\"x\"] }}", engine_core.display())), "{manifest}");
    assert!(manifest.contains("serde_json = \"1\""));
    let lock = Lockfile::load(&project).unwrap();
    let locked = &lock.packages["radar"];
    assert_eq!(locked.version, "0.1.0");
    assert_eq!(locked.crate_name, "shade_radar");
    let cargo_entry = locked.files.iter().find(|file| file.path == "Cargo.toml").unwrap();
    assert_eq!(cargo_entry.sha256, sha256_bytes(cargo("0.1.0").as_bytes()));
    assert_eq!(cargo_entry.installed.as_deref(), Some(sha256_bytes(manifest.as_bytes()).as_str()));
    assert!(local_state(&project, "radar", locked).clean());
    assert!(scan(&project).unwrap().states["radar"].clean());

    write(&folder.join("src/lib.rs"), "pub fn hello() { println!(\"mine\"); }\n");
    write(&folder.join("notes/todo.txt"), "user file");
    assert_eq!(local_state(&project, "radar", locked).modified, ["src/lib.rs"]);

    make_package(&index_root, "0.2.0", "pub fn hello() {}\npub fn ping() {}\n");
    fs::remove_file(index_root.join("radar/README.md")).unwrap();
    write(&index_root.join("radar/src/ping.rs"), "pub fn ping() {}\n");
    let second = build_index(&index_root, Some(&first));
    let package = second.find("radar").unwrap();
    let changes = diff(&project, &Lockfile::load(&project).unwrap(), package, package.latest_version().unwrap());
    assert_eq!(changes.from.as_deref(), Some("0.1.0"));
    assert_eq!(changes.changed, ["Cargo.toml", "src/lib.rs"]);
    assert_eq!(changes.added, ["src/ping.rs"]);
    assert_eq!(changes.removed, ["README.md"]);
    assert_eq!(changes.modified, ["src/lib.rs"]);
    assert!(changes.needs_overwrite());
    assert_eq!(changes.summary(), "radar 0.1.0 → 0.2.0: files: 2 changed, 1 added, 1 removed");

    let refused = install_from(&source, &project, &engine, None, false).unwrap_err().to_string();
    assert!(refused.contains("local changes") && refused.contains("src/lib.rs"), "{refused}");
    assert_eq!(fs::read_to_string(folder.join("src/lib.rs")).unwrap(), "pub fn hello() { println!(\"mine\"); }\n");

    let updated = install_from(&source, &project, &engine, None, true).unwrap();
    assert_eq!((updated.version.as_str(), updated.previous.as_deref()), ("0.2.0", Some("0.1.0")));
    assert_eq!(updated.kept, ["notes/todo.txt"]);
    assert_eq!(fs::read_to_string(folder.join("notes/todo.txt")).unwrap(), "user file");
    assert!(folder.join("src/ping.rs").is_file() && !folder.join("README.md").exists());
    let trashed = updated.trashed.unwrap();
    assert!(trashed.starts_with(project.join(".shade/trash/packages")));
    assert_eq!(fs::read_to_string(trashed.join("src/lib.rs")).unwrap(), "pub fn hello() { println!(\"mine\"); }\n");
    assert!(!project.join(".shade/packages").exists());

    let older = Source::Local(index_root.clone()).for_version(package.version("0.1.0").unwrap()).unwrap_err().to_string();
    assert!(older.contains("0123abcd"), "{older}");

    let removed = remove(&project, "radar").unwrap();
    assert_eq!(removed.version, "0.2.0");
    assert!(!folder.exists());
    assert!(removed.trashed.unwrap().join("src/ping.rs").is_file());
    assert!(!lock_path(&project).exists());
    assert!(remove(&project, "radar").unwrap_err().to_string().contains("wasn't installed"));
    assert!(remove(&project, "../x").is_err());
}

#[test]
fn unmanaged_folders_are_not_replaced_without_confirmation() {
    let scratch = Scratch::new("packages-unmanaged");
    let index_root = scratch.path().join("index");
    make_package(&index_root, "0.1.0", LIB);
    build_index(&index_root, None);
    let project = scratch.path().join("project");
    write(&package_dir(&project, "radar").join("src/lib.rs"), "handwritten");
    let engine = engine(&scratch);
    let source = Source::Local(index_root);
    let error = install_from(&source, &project, &engine, None, false).unwrap_err().to_string();
    assert!(error.contains("wasn't installed from the package index"), "{error}");
    assert_eq!(fs::read_to_string(package_dir(&project, "radar").join("src/lib.rs")).unwrap(), "handwritten");
    let installed = install_from(&source, &project, &engine, None, true).unwrap();
    assert!(installed.kept.is_empty());
    assert_eq!(fs::read_to_string(installed.trashed.unwrap().join("src/lib.rs")).unwrap(), "handwritten");
}

#[test]
fn tampered_files_are_refused_before_anything_is_written() {
    let scratch = Scratch::new("packages-tamper");
    let index_root = scratch.path().join("index");
    make_package(&index_root, "0.1.0", LIB);
    build_index(&index_root, None);
    write(&index_root.join("radar/src/lib.rs"), "pub fn hellO() {}\n");
    let project = scratch.path().join("project");
    fs::create_dir_all(&project).unwrap();
    let engine = engine(&scratch);
    let error = install_from(&Source::Local(index_root.clone()), &project, &engine, None, false).unwrap_err().to_string();
    assert!(error.contains("src/lib.rs") && error.contains("checksum") && error.contains("nothing was installed"), "{error}");
    assert!(!project.join("extensions").exists());
    write(&index_root.join("radar/src/lib.rs"), "pub fn hello() {}  \n");
    let error = install_from(&Source::Local(index_root), &project, &engine, None, false).unwrap_err().to_string();
    assert!(error.contains("bytes"), "{error}");
    assert!(!project.join("extensions").exists());
}

#[test]
fn lockfile_round_trips_and_disappears_when_empty() {
    let scratch = Scratch::new("packages-lock");
    let project = scratch.path();
    assert_eq!(Lockfile::load(project).unwrap(), Lockfile::default());
    let mut lock = Lockfile::default();
    lock.packages.insert(
        String::from("radar"),
        super::LockedPackage {
            version: String::from("1.2.3"),
            crate_name: String::from("shade_radar"),
            source: String::from("https://example.com/packages"),
            files: vec![super::LockedFile { path: String::from("Cargo.toml"), sha256: "b".repeat(64), installed: Some("c".repeat(64)) }],
        },
    );
    lock.save(project).unwrap();
    let text = fs::read_to_string(lock_path(project)).unwrap();
    assert!(text.contains("\"crate\": \"shade_radar\"") && text.ends_with("}\n"));
    assert_eq!(Lockfile::load(project).unwrap(), lock);
    Lockfile::default().save(project).unwrap();
    assert!(!lock_path(project).exists());
    write(&lock_path(project), "{\"schema\": 9, \"packages\": {}}");
    assert!(Lockfile::load(project).unwrap_err().to_string().contains("newer Shade"));
    write(&lock_path(project), "{\"schema\": 1, \"packages\": {\"x\": {\"version\": \"1.0.0\", \"files\": [{\"path\": \"../../evil\", \"sha256\": \"\"}]}}}");
    assert!(Lockfile::load(project).unwrap_err().to_string().contains("unsafe"));
}

#[test]
fn remote_index_is_cached_with_etags_and_files_by_checksum() {
    let scratch = Scratch::new("packages-remote");
    let index_root = scratch.path().join("index");
    make_package(&index_root, "0.1.0", LIB);
    let index = build_index(&index_root, None);
    let version = index.find("radar").unwrap().latest_version().unwrap().clone();
    let server = serve(|_| {
        let mut routes = HashMap::new();
        routes.insert(String::from("/packages/index.json"), fs::read(index_root.join("index.json")).unwrap());
        for file in &version.files {
            routes.insert(format!("/packages/radar/{}", file.path), fs::read(index_root.join("radar").join(&file.path)).unwrap());
        }
        routes
    });
    let cache = scratch.path().join("cache");
    let source = Source::parse(&format!("{}/packages/index.json", server.base)).unwrap();
    assert_eq!(source, Source::Remote(format!("{}/packages", server.base)));
    let first = fetch_index(&source, Some(&cache)).unwrap();
    assert_eq!(first.index, index);
    assert!(first.stale.is_none());
    let second = fetch_index(&source, Some(&cache)).unwrap();
    assert_eq!(second.index, index);
    let package = first.index.find("radar").unwrap();
    let before = server.hits.load(Ordering::Relaxed);
    let files = download(&source, package, &version, Some(&cache), &mut |_, _| {}).unwrap();
    assert_eq!(server.hits.load(Ordering::Relaxed) - before, version.files.len());
    let again = download(&source, package, &version, Some(&cache), &mut |_, _| {}).unwrap();
    assert_eq!(server.hits.load(Ordering::Relaxed) - before, version.files.len());
    assert_eq!(files.iter().map(|file| &file.bytes).collect::<Vec<_>>(), again.iter().map(|file| &file.bytes).collect::<Vec<_>>());

}

#[test]
fn offline_fetch_falls_back_to_the_cached_index() {
    let scratch = Scratch::new("packages-offline");
    let index_root = scratch.path().join("index");
    make_package(&index_root, "0.1.0", LIB);
    build_index(&index_root, None);
    let body = fs::read(index_root.join("index.json")).unwrap();
    let server = serve(|_| HashMap::from([(String::from("/p/index.json"), body.clone())]));
    let cache = scratch.path().join("cache");
    let source = Source::Remote(format!("{}/p", server.base));
    fetch_index(&source, Some(&cache)).unwrap();
    let cache_file = fs::read_dir(&cache).unwrap().flatten().next().unwrap().path();
    let mut cached: serde_json::Value = serde_json::from_slice(&fs::read(&cache_file).unwrap()).unwrap();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let dead = Source::Remote(format!("http://{}/p", listener.local_addr().unwrap()));
    drop(listener);
    cached["location"] = serde_json::Value::String(dead.index_location());
    let dead_cache = scratch.path().join("dead-cache");
    fs::create_dir_all(&dead_cache).unwrap();
    let name = format!("index-{:016x}.json", {
        let mut hash = 0xcbf2_9ce4_8422_2325u64;
        for byte in dead.index_location().bytes() {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
        hash
    });
    fs::write(dead_cache.join(name), serde_json::to_vec(&cached).unwrap()).unwrap();
    let stale = fetch_index(&dead, Some(&dead_cache)).unwrap();
    assert!(stale.stale.is_some());
    assert!(stale.index.find("radar").is_some());
    assert!(fetch_index(&dead, None).is_err());
}

#[test]
fn sources_parse_urls_paths_and_git_refs() {
    assert_eq!(Source::parse(""), None);
    assert_eq!(Source::parse("https://example.com/p/"), Some(Source::Remote(String::from("https://example.com/p"))));
    assert_eq!(Source::parse("file:///tmp/my%20packages/index.json"), Some(Source::Local(PathBuf::from("/tmp/my packages"))));
    assert_eq!(Source::parse("file://localhost/tmp/p"), Some(Source::Local(PathBuf::from("/tmp/p"))));
    assert_eq!(Source::parse("file:///C:/Users/me/p"), Some(Source::Local(PathBuf::from("C:/Users/me/p"))));
    assert_eq!(Source::parse("/srv/packages"), Some(Source::Local(PathBuf::from("/srv/packages"))));
    let version = PackageVersion { version: String::from("0.1.0"), min_shade: String::new(), platforms: Vec::new(), git_ref: Some(String::from("abc123")), files: Vec::new() };
    let default = Source::Remote(String::from(super::DEFAULT_INDEX));
    assert_eq!(default.for_version(&version).unwrap(), Source::Remote(String::from("https://raw.githubusercontent.com/thekingofspace/Shade/abc123/packages")));
    assert!(Source::Remote(String::from("https://example.com/p")).for_version(&version).is_err());
    assert_eq!(default.file_location("radar", "src/a b.rs"), format!("{}/radar/src/a%20b.rs", super::DEFAULT_INDEX));
}

#[test]
fn manifests_point_engine_crates_at_the_local_engine() {
    let scratch = Scratch::new("packages-localize");
    let engine = engine(&scratch);
    let text = "[package]\nname = \"x\"\n\n[dependencies]\nshade_core = { path = \"../../crates/shade_core\" }\nshade_other = { path = \"../other\" }\nserde = \"1\"\n\n[target.'cfg(windows)'.dependencies]\n  shade_core = {path='../x', optional = true}\n\n[features]\nshade_core = []\n";
    let localized = localize_manifest(text, &engine);
    let core = engine.join("crates").join("shade_core");
    assert_eq!(
        localized,
        format!(
            "[package]\nname = \"x\"\n\n[dependencies]\nshade_core = {{ path = '{0}' }}\nshade_other = {{ path = \"../other\" }}\nserde = \"1\"\n\n[target.'cfg(windows)'.dependencies]\n  shade_core = {{path='{0}', optional = true}}\n\n[features]\nshade_core = []\n",
            core.display()
        )
    );
}

#[test]
fn repository_index_matches_the_package_folders() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages");
    let Ok(bytes) = fs::read(root.join("index.json")) else {
        return;
    };
    let committed = Index::parse(&bytes).unwrap();
    let generated = generate(&root, Some(&committed), &mut |_, _| None).unwrap();
    assert_eq!(generated.index, committed, "packages/index.json is out of date; run `cargo run -p shade_update --example package_index`");
    assert_eq!(generated.index.to_json().as_bytes(), bytes.as_slice(), "packages/index.json is not formatted by the generator");
}
