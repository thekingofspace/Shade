use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crossbeam_channel::Sender;
use shade_core::environment::{Environment, EnvironmentKey, EnvironmentScope, KEY_DIRECTORY, KEY_FILE};
use shade_core::layout::{SERVER_FOLDER, sanitize, sync_containers};
use shade_core::net::NetworkRole;
use shade_core::output::OutputSink;
use shade_core::project::{
    ASSETS_DIR, BuildMethod, PROJECT_FILE, Project, SCENES_DIR, SCRIPTS_DIR, SERVER_FILE, SHARED_FILE, compile_tree_file,
};

use crate::state::StudioEvent;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Platform {
    Windows,
    Linux,
}

impl Platform {
    fn triple(self) -> &'static str {
        match self {
            Self::Windows => "x86_64-pc-windows-gnu",
            Self::Linux => "x86_64-unknown-linux-gnu",
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Windows => "Windows",
            Self::Linux => "Linux",
        }
    }

    fn executable(self, stem: &str) -> String {
        match self {
            Self::Windows => format!("{stem}.exe"),
            Self::Linux => stem.to_string(),
        }
    }

    fn library(self, stem: &str) -> String {
        match self {
            Self::Windows => format!("{stem}.dll"),
            Self::Linux => format!("lib{stem}.so"),
        }
    }
}

pub fn start(project: Project, engine_root: PathBuf, output: OutputSink, sender: Sender<StudioEvent>) {
    std::thread::spawn(move || {
        let log = output.with_source("Compile");
        let result = compile(&project, &engine_root, &log);
        match &result {
            Ok(folders) => {
                for folder in folders {
                    log.info(format!("Built {}", folder.display()));
                }
            }
            Err(message) => log.error(message.clone()),
        }
        let _ = sender.send(StudioEvent::Compiled(result.map(|folders| folders.len())));
    });
}

pub fn missing_extensions(project: &Project) -> Vec<String> {
    let linked = crate::LINKED_EXTENSIONS.get().cloned().unwrap_or_default();
    project
        .extension_crates()
        .iter()
        .filter_map(|directory| crate_name(&directory.join("Cargo.toml")))
        .map(|name| name.replace('-', "_"))
        .filter(|name| !linked.contains(name))
        .collect()
}

pub fn start_studio_build(project: Project, engine_root: PathBuf, output: OutputSink, sender: Sender<StudioEvent>) {
    std::thread::spawn(move || {
        let log = output.with_source("Studio Build");
        let result = build_studio(&project, &engine_root, &log);
        match &result {
            Ok(binary) => log.info(format!("Built {}", binary.display())),
            Err(message) => log.error(message.clone()),
        }
        let _ = sender.send(StudioEvent::StudioBuilt(result));
    });
}

fn build_studio(project: &Project, engine_root: &Path, log: &OutputSink) -> Result<PathBuf, String> {
    if !engine_root.join("crates").join("shade_studio").exists() {
        return Err(format!("The Shade engine source was not found at {}. Set it in Settings > Studio.", engine_root.display()));
    }
    let build = project.root().join(KEY_DIRECTORY).join("studio");
    std::fs::create_dir_all(build.join("src")).map_err(|error| error.to_string())?;
    let mut extensions = Vec::new();
    for directory in project.extension_crates() {
        let name = crate_name(&directory.join("Cargo.toml")).ok_or_else(|| format!("{} has no package name", directory.display()))?;
        let directory = directory.canonicalize().unwrap_or(directory);
        extensions.push((name, directory));
    }
    let mut manifest = format!(
        "[package]\nname = \"shade_studio_project\"\nversion = \"0.1.0\"\nedition = \"2024\"\npublish = false\n\n[workspace]\n\n\
         [[bin]]\nname = \"studio\"\npath = \"src/main.rs\"\n\n[dependencies]\nshade_studio = {{ path = {} }}\n",
        toml_path(&engine_root.join("crates").join("shade_studio")),
    );
    for (name, directory) in &extensions {
        manifest.push_str(&format!("{name} = {{ path = {} }}\n", toml_path(directory)));
    }
    manifest.push_str("\n[profile.dev]\nopt-level = 1\n\n[profile.dev.package.\"*\"]\nopt-level = 3\n");
    let uses: String = extensions.iter().map(|(name, _)| format!("use {} as _;\n", name.replace('-', "_"))).collect();
    let names: Vec<String> = extensions.iter().map(|(name, _)| format!("{:?}", name.replace('-', "_"))).collect();
    let main = format!(
        "#![cfg_attr(not(debug_assertions), windows_subsystem = \"windows\")]\n\n{uses}\nfn main() {{\n    shade_studio::run_with_extensions(&[{}]);\n}}\n",
        names.join(", ")
    );
    for (file, contents) in [("Cargo.toml", manifest), ("src/main.rs", main)] {
        let path = build.join(file);
        if std::fs::read_to_string(&path).ok().as_deref() != Some(contents.as_str()) {
            std::fs::write(&path, contents).map_err(|error| error.to_string())?;
        }
    }
    log.info(format!("Building Studio with {} extension crate(s); the first build takes a few minutes", extensions.len()));
    let platform = if cfg!(windows) { Platform::Windows } else { Platform::Linux };
    let folder = run_cargo(&build, engine_root, platform, false, false, log)?;
    let binary = folder.join(if cfg!(windows) { "studio.exe" } else { "studio" });
    if !binary.exists() {
        return Err(format!("cargo finished but {} is missing", binary.display()));
    }
    Ok(binary)
}

fn toml_path(path: &Path) -> String {
    format!("'{}'", path.display())
}

fn crate_name(manifest: &Path) -> Option<String> {
    let text = std::fs::read_to_string(manifest).ok()?;
    let mut in_package = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_package = line == "[package]";
            continue;
        }
        if in_package
            && let Some(value) = line.strip_prefix("name")
            && let Some(value) = value.trim().strip_prefix('=')
        {
            return Some(value.trim().trim_matches('"').to_string());
        }
    }
    None
}

const PACK_KEY_FILE: &str = "pack.key";

fn pack_key(project: &Project) -> Result<[u8; 32], String> {
    let path = project.root().join(KEY_DIRECTORY).join(PACK_KEY_FILE);
    if let Ok(text) = std::fs::read_to_string(&path)
        && let Ok(bytes) = hex::decode(text.trim())
        && let Ok(key) = <[u8; 32]>::try_from(bytes.as_slice())
    {
        return Ok(key);
    }
    let key = shade_core::pack::random_key();
    std::fs::create_dir_all(project.root().join(KEY_DIRECTORY)).map_err(|error| error.to_string())?;
    std::fs::write(&path, hex::encode(key)).map_err(|error| error.to_string())?;
    Ok(key)
}

fn key_parts(key: [u8; 32]) -> ([u8; 32], [u8; 32]) {
    let mask: [u8; 32] = std::array::from_fn(|index| key[(index * 7 + 3) % 32].rotate_left(3) ^ (index as u8).wrapping_mul(37));
    (mask, shade_core::pack::combine_key(key, mask))
}

fn array_literal(bytes: &[u8; 32]) -> String {
    format!("[{}]", bytes.iter().map(|byte| byte.to_string()).collect::<Vec<_>>().join(", "))
}

struct Generated {
    executables: PathBuf,
    game_library: PathBuf,
    server_library: PathBuf,
}

fn write_if_changed(path: &Path, contents: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    if std::fs::read_to_string(path).ok().as_deref() != Some(contents) {
        std::fs::write(path, contents).map_err(|error| error.to_string())?;
    }
    Ok(())
}

fn generate_crate(project: &Project, engine_root: &Path, key: [u8; 32]) -> Result<Generated, String> {
    let build = project.root().join(KEY_DIRECTORY).join("build");
    std::fs::create_dir_all(build.join("src")).map_err(|error| error.to_string())?;
    let mut extensions = Vec::new();
    for directory in project.extension_crates() {
        let name = crate_name(&directory.join("Cargo.toml"))
            .ok_or_else(|| format!("{} has no package name", directory.display()))?;
        let directory = directory.canonicalize().unwrap_or(directory);
        extensions.push((name, directory));
    }
    let crates = engine_root.join("crates");
    let version = project.settings().version.trim().trim_start_matches('v').to_string();
    let dependencies = |extra: &str| {
        let mut list = format!(
            "[dependencies]\nshade_player = {{ path = {} }}\nshade_server = {{ path = {} }}\n{extra}",
            toml_path(&crates.join("shade_player")),
            toml_path(&crates.join("shade_server")),
        );
        for (name, directory) in &extensions {
            list.push_str(&format!("{name} = {{ path = {} }}\n", toml_path(directory)));
        }
        list.push_str("\n[profile.dev]\nopt-level = 1\n\n[profile.dev.package.\"*\"]\nopt-level = 3\n\n[profile.release]\nlto = \"thin\"\n");
        list
    };
    let manifest = format!(
        "[package]\nname = \"shade_game_build\"\nversion = \"{version}\"\nedition = \"2024\"\npublish = false\n\n[workspace]\n\n\
         [[bin]]\nname = \"game\"\npath = \"src/game.rs\"\n\n[[bin]]\nname = \"server\"\npath = \"src/server.rs\"\n\n{}",
        dependencies("")
    );
    let uses: String = extensions.iter().map(|(name, _)| format!("use {} as _;\n", name.replace('-', "_"))).collect();
    let (first, second) = key_parts(key);
    let keys = format!("const FIRST: [u8; 32] = {};\nconst SECOND: [u8; 32] = {};\n", array_literal(&first), array_literal(&second));
    let game = format!(
        "#![cfg_attr(not(debug_assertions), windows_subsystem = \"windows\")]\n\n{uses}\n{keys}\nfn main() {{\n    shade_player::run_packed(FIRST, SECOND);\n}}\n"
    );
    let server = format!("{uses}\n{keys}\nfn main() {{\n    shade_server::run_packed(FIRST, SECOND);\n}}\n");
    for (file, contents) in [("Cargo.toml", manifest), ("src/game.rs", game), ("src/server.rs", server)] {
        write_if_changed(&build.join(file), &contents)?;
    }
    let core = format!("shade_core = {{ path = {} }}\n", toml_path(&crates.join("shade_core")));
    let mut libraries = Vec::new();
    for (role, server) in [("game", false), ("server", true)] {
        let directory = project.root().join(KEY_DIRECTORY).join(format!("build-{role}-library"));
        let manifest = format!(
            "[package]\nname = \"shade_{role}_library\"\nversion = \"{version}\"\nedition = \"2024\"\npublish = false\n\n[workspace]\n\n\
             [lib]\nname = \"shade_{role}_library\"\npath = \"src/lib.rs\"\ncrate-type = [\"cdylib\"]\n\n{}",
            dependencies(&core)
        );
        write_if_changed(&directory.join("Cargo.toml"), &manifest)?;
        write_if_changed(&directory.join("src/lib.rs"), &crate::host_templates::library_source(&uses, &keys, server))?;
        libraries.push(directory);
    }
    let server_library = libraries.pop().expect("two libraries");
    let game_library = libraries.pop().expect("two libraries");
    Ok(Generated { executables: build, game_library, server_library })
}

fn run_cargo(build: &Path, engine_root: &Path, platform: Platform, release: bool, library: bool, log: &OutputSink) -> Result<PathBuf, String> {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| String::from("cargo"));
    let target_dir = engine_root.join("target").join("shade-build");
    let mut command = Command::new(cargo);
    command
        .arg("build")
        .arg("--manifest-path")
        .arg(build.join("Cargo.toml"))
        .arg("--target")
        .arg(platform.triple())
        .arg(if library { "--lib" } else { "--bins" })
        .env("CARGO_TARGET_DIR", &target_dir)
        .env("CXXSTDLIB_x86_64_pc_windows_gnu", "static:-bundle=stdc++")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if release {
        command.arg("--release");
    }
    log.info(format!("Building {} ({})…", platform.name(), if release { "release" } else { "debug" }));
    let mut child = command.spawn().map_err(|error| format!("Could not start cargo: {error}. Is Rust installed?"))?;
    let stderr = child.stderr.take();
    let stdout = child.stdout.take();
    let forward = |reader: Box<dyn std::io::Read + Send>, log: OutputSink| {
        std::thread::spawn(move || {
            for line in BufReader::new(reader).lines().map_while(Result::ok) {
                let trimmed = line.trim();
                if trimmed.starts_with("Compiling") || trimmed.starts_with("Finished") || trimmed.starts_with("error") || trimmed.starts_with("warning: unused") {
                    log.info(trimmed.to_string());
                }
            }
        })
    };
    let readers: Vec<_> = [stderr.map(|pipe| Box::new(pipe) as Box<dyn std::io::Read + Send>), stdout.map(|pipe| Box::new(pipe) as Box<dyn std::io::Read + Send>)]
        .into_iter()
        .flatten()
        .map(|reader| forward(reader, log.clone()))
        .collect();
    let status = child.wait().map_err(|error| error.to_string())?;
    for reader in readers {
        let _ = reader.join();
    }
    if !status.success() {
        return Err(format!("cargo failed while building for {}", platform.name()));
    }
    Ok(target_dir.join(platform.triple()).join(if release { "release" } else { "debug" }))
}

fn write_environment(project: &Project, data: &Path, role: NetworkRole, include_key: bool) -> Result<(), String> {
    let environment = Environment::load(project.root())?;
    let visible = environment.filtered(|scope: EnvironmentScope| scope.visible_to(role));
    if visible.entries().is_empty() {
        return Ok(());
    }
    std::fs::write(data.join(shade_core::environment::ENVIRONMENT_FILE), visible.encode()?).map_err(|error| error.to_string())?;
    let key = EnvironmentKey::key_path(project.root());
    if include_key && key.exists() {
        let destination = data.join(KEY_DIRECTORY);
        std::fs::create_dir_all(&destination).map_err(|error| error.to_string())?;
        std::fs::copy(key, destination.join(KEY_FILE)).map_err(|error| error.to_string())?;
    }
    Ok(())
}

#[derive(Default)]
struct LoadingSources {
    scripts: std::collections::HashSet<String>,
    modules: std::collections::HashSet<String>,
}

impl LoadingSources {
    fn read(project: &Project) -> Self {
        let mut sources = Self::default();
        let Ok(shared) = project.load_shared() else {
            return sources;
        };
        let paths = |service: &str, modules_only: bool| -> std::collections::HashSet<String> {
            shade_core::instance::game::get_service(&shared, service)
                .map(|service| service.descendants())
                .unwrap_or_default()
                .into_iter()
                .filter(|instance| if modules_only { instance.class_name() == "ModuleScript" } else { instance.is_a("BaseScript") })
                .filter_map(|instance| instance.with_state(|state: &shade_core::instance::classes::ScriptState| state.source_path.clone()))
                .filter(|path| !path.is_empty())
                .collect()
        };
        sources.scripts = paths("LoadingService", false);
        if !sources.scripts.is_empty() {
            sources.modules = paths("GameModuleService", true);
        }
        sources
    }
}

fn collect_scripts(root: &Path, prefix: &str, skip: &dyn Fn(&Path) -> bool, loading: &LoadingSources, files: &mut std::collections::BTreeMap<String, Vec<u8>>) -> Result<(), String> {
    let mut collected = std::collections::BTreeMap::new();
    collect_tree(root, prefix, skip, &mut collected)?;
    for (key, bytes) in collected {
        let script = loading.scripts.contains(&key);
        if !script && !loading.modules.contains(&key) {
            files.insert(key, bytes);
            continue;
        }
        let source = std::fs::read(project_file(root, prefix, &key)).map_err(|error| format!("{key}: {error}"))?;
        if script {
            files.insert(key.clone(), shade_core::scripting::compile_bytecode_with(&source, true).map_err(|error| format!("{key}: {error}"))?);
        } else {
            files.insert(key.clone(), bytes);
        }
        files.insert(format!("{key}{}", shade_core::scripting::SOURCE_SUFFIX), source);
    }
    Ok(())
}

fn project_file(root: &Path, prefix: &str, key: &str) -> PathBuf {
    let relative = key.strip_prefix(prefix).unwrap_or(key).trim_start_matches('/');
    relative.split('/').fold(root.to_path_buf(), |path, part| path.join(part))
}

fn collect_tree(root: &Path, prefix: &str, skip: &dyn Fn(&Path) -> bool, files: &mut std::collections::BTreeMap<String, Vec<u8>>) -> Result<(), String> {
    let Ok(entries) = std::fs::read_dir(root) else {
        return Ok(());
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with('.') || skip(&path) {
            continue;
        }
        let key = format!("{prefix}/{name}");
        if path.is_dir() {
            collect_tree(&path, &key, skip, files)?;
            continue;
        }
        let bytes = std::fs::read(&path).map_err(|error| format!("{}: {error}", path.display()))?;
        let bytes = if path.extension().and_then(|extension| extension.to_str()) == Some("luau") {
            shade_core::scripting::compile_bytecode(&bytes).map_err(|error| format!("{key}: {error}"))?
        } else {
            bytes
        };
        files.insert(key, bytes);
    }
    Ok(())
}

fn compiled_tree(source: &Path) -> Result<Vec<u8>, String> {
    let bytes = std::fs::read(source).map_err(|error| format!("{}: {error}", source.display()))?;
    compile_tree_file(&bytes).map_err(|error| format!("{}: {error}", source.display()))
}

fn package(project: &Project, binaries: &Path, platform: Platform, game_name: &str, server: bool, method: BuildMethod, key: [u8; 32]) -> Result<PathBuf, String> {
    let settings = &project.settings().compile;
    let output = project.root().join(&settings.output_directory).join(platform.name());
    let (folder_name, data_folder, binary) = if server {
        (format!("{game_name}Server"), "server", "server")
    } else {
        (game_name.to_string(), "game", "game")
    };
    let folder = output.join(&folder_name);
    if folder.exists() {
        std::fs::remove_dir_all(&folder).map_err(|error| format!("Could not clear {}: {error}", folder.display()))?;
    }
    let data = folder.join(data_folder);
    std::fs::create_dir_all(&data).map_err(|error| error.to_string())?;
    match method {
        BuildMethod::Executable => {
            std::fs::copy(binaries.join(platform.executable(binary)), folder.join(platform.executable(&folder_name)))
                .map_err(|error| format!("Could not copy the {binary} executable: {error}"))?;
        }
        BuildMethod::SharedLibrary => {
            let built = platform.library(&format!("shade_{binary}_library"));
            std::fs::copy(binaries.join(&built), folder.join(platform.library(&folder_name))).map_err(|error| format!("Could not copy the {binary} library: {error}"))?;
            let host = folder.join("host");
            std::fs::create_dir_all(&host).map_err(|error| error.to_string())?;
            for (name, contents) in [
                ("shade.h", crate::host_templates::HEADER.to_string()),
                ("ShadeHost.cs", crate::host_templates::csharp(&folder_name, data_folder)),
                ("shade_host.py", crate::host_templates::python(&folder_name, data_folder)),
                ("shade_host.mjs", crate::host_templates::javascript(&folder_name, data_folder)),
            ] {
                std::fs::write(host.join(name), contents).map_err(|error| error.to_string())?;
            }
        }
    }
    std::fs::copy(project.file_path(), data.join(PROJECT_FILE)).map_err(|error| error.to_string())?;
    let files = pack_files(project, server)?;
    if server {
        write_environment(project, &data, NetworkRole::Server, settings.include_environment_key)?;
    } else {
        write_environment(project, &data, NetworkRole::Client, true)?;
    }
    shade_core::pack::write_pack(&data.join(shade_core::pack::PACK_FILE), &files, key).map_err(|error| format!("Could not write the game data: {error}"))?;
    Ok(folder)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Reach {
    Client,
    Server,
    Both,
}

fn default_paths(project: &Project) -> Result<Vec<(String, Reach)>, String> {
    let mut found = Vec::new();
    let mut add = |tree: &shade_core::instance::Instance, fallback: Reach| {
        for (container, base) in sync_containers(tree) {
            let service = std::iter::once(container.clone()).chain(container.ancestors()).find(|instance| instance.is_service());
            let reach = match service.as_ref().map(|service| service.class_name()) {
                Some("ServerScriptService") => Reach::Server,
                Some("LoadingService") => Reach::Client,
                _ => fallback,
            };
            found.push((base, reach));
        }
    };
    add(&project.load_shared().map_err(|error| format!("{SHARED_FILE}: {error}"))?, Reach::Both);
    add(&project.load_server().map_err(|error| format!("{SERVER_FILE}: {error}"))?, Reach::Server);
    for scene in project.scene_names() {
        add(&project.load_scene(&scene, None).map_err(|error| format!("{scene}: {error}"))?, Reach::Client);
    }
    Ok(found)
}

fn pack_files(project: &Project, server: bool) -> Result<std::collections::BTreeMap<String, Vec<u8>>, String> {
    let mut files = std::collections::BTreeMap::new();
    if project.shared_path().exists() {
        files.insert(SHARED_FILE.to_string(), compiled_tree(&project.shared_path())?);
    }
    collect_tree(&project.assets_dir(), ASSETS_DIR, &|_| false, &mut files)?;
    let scripts = project.scripts_dir();
    let server_scripts = scripts.join(SERVER_FOLDER);
    let loading = if server { LoadingSources::default() } else { LoadingSources::read(project) };
    let wanted = |reach: Reach| reach == Reach::Both || reach == if server { Reach::Server } else { Reach::Client };
    let paths = default_paths(project)?;
    let own: std::collections::BTreeSet<&str> = paths.iter().filter(|(_, reach)| wanted(*reach)).map(|(base, _)| base.as_str()).collect();
    let foreign: Vec<PathBuf> = paths.iter().filter(|(base, reach)| !wanted(*reach) && !own.contains(base.as_str())).map(|(base, _)| project.resolve(base)).collect();
    let excluded = |path: &Path| foreign.iter().any(|foreign| foreign == path) || (!server && path == server_scripts);
    if server {
        if project.server_path().exists() {
            files.insert(SERVER_FILE.to_string(), compiled_tree(&project.server_path())?);
        }
        collect_scripts(
            &scripts,
            SCRIPTS_DIR,
            &|path| {
                excluded(path)
                    || (path.parent() == Some(scripts.as_path()) && path.is_dir() && path != server_scripts && path.file_name().is_some_and(|name| name != "Shared"))
            },
            &loading,
            &mut files,
        )?;
    } else {
        for scene in project.scene_names() {
            let name = format!("{SCENES_DIR}/{scene}.{}", shade_core::project::SCENE_EXTENSION);
            files.insert(name, compiled_tree(&project.scene_path(&scene))?);
        }
        collect_scripts(&scripts, SCRIPTS_DIR, &excluded, &loading, &mut files)?;
    }
    let skip = |path: &Path| excluded(path) || (path.is_file() && path.extension().is_none_or(|extension| extension != "luau"));
    for base in own {
        collect_scripts(&project.resolve(base), base, &skip, &loading, &mut files)?;
    }
    collect_tree(&project.root().join(shade_core::custom::CLASSES_DIR), shade_core::custom::CLASSES_DIR, &|path| path.is_file() && !is_class_file(path), &mut files)?;
    for crate_dir in project.extension_crates() {
        let Some(name) = crate_dir.file_name().map(|name| name.to_string_lossy().to_string()) else {
            continue;
        };
        let prefix = format!("{}/{name}/{}", shade_core::project::EXTENSIONS_DIR, shade_core::custom::CLASSES_DIR);
        collect_tree(&crate_dir.join(shade_core::custom::CLASSES_DIR), &prefix, &|path| path.is_file() && !is_class_file(path), &mut files)?;
    }
    Ok(files)
}

fn is_class_file(path: &Path) -> bool {
    path.extension().is_some_and(|extension| extension == shade_core::custom::CLASS_EXTENSION || extension == shade_core::custom::ENUM_EXTENSION)
        || path.file_name().is_some_and(|name| name == shade_core::custom::UNIT_FILE)
}

fn compile(project: &Project, engine_root: &Path, log: &OutputSink) -> Result<Vec<PathBuf>, String> {
    let settings = project.settings().clone();
    let mut platforms = Vec::new();
    if settings.compile.windows {
        platforms.push(Platform::Windows);
    }
    if settings.compile.linux {
        platforms.push(Platform::Linux);
    }
    if platforms.is_empty() {
        return Err(String::from("Select at least one platform to compile for in Settings > Compile"));
    }
    if !engine_root.join("crates").join("shade_player").exists() {
        return Err(format!("The Shade engine source was not found at {}. Set it in Settings > Studio.", engine_root.display()));
    }
    let game_name = sanitize(if settings.game_name.trim().is_empty() { project.name() } else { &settings.game_name }).replace(' ', "");
    let key = pack_key(project)?;
    let generated = generate_crate(project, engine_root, key)?;
    let compile = &settings.compile;
    let roles: Vec<(bool, BuildMethod)> = std::iter::once((false, compile.game_build)).chain(compile.include_server.then_some((true, compile.server_build))).collect();
    log.info(format!("Compiling {game_name} with {} extension crate(s)", project.extension_crates().len()));
    let mut folders = Vec::new();
    for platform in platforms {
        let mut executables = None;
        for (server, method) in &roles {
            let binaries = match method {
                BuildMethod::Executable => match &executables {
                    Some(path) => PathBuf::clone(path),
                    None => {
                        let path = run_cargo(&generated.executables, engine_root, platform, compile.release, false, log)?;
                        executables = Some(path.clone());
                        path
                    }
                },
                BuildMethod::SharedLibrary => {
                    let crate_dir = if *server { &generated.server_library } else { &generated.game_library };
                    run_cargo(crate_dir, engine_root, platform, compile.release, true, log)?
                }
            };
            folders.push(package(project, &binaries, platform, &game_name, *server, *method, key)?);
        }
    }
    Ok(folders)
}

pub fn create_extension(project: &Project, engine_root: &Path, name: &str) -> Result<PathBuf, String> {
    let crate_name: String = name
        .trim()
        .chars()
        .map(|character| if character.is_ascii_alphanumeric() { character.to_ascii_lowercase() } else { '_' })
        .collect();
    let type_name: String = name.split(|character: char| !character.is_ascii_alphanumeric()).filter(|part| !part.is_empty()).map(|part| {
        let mut characters = part.chars();
        characters.next().map(|first| first.to_ascii_uppercase().to_string() + characters.as_str()).unwrap_or_default()
    }).collect();
    if crate_name.is_empty() || type_name.is_empty() || !crate_name.starts_with(|character: char| character.is_ascii_alphabetic()) {
        return Err(String::from("Extension names must start with a letter"));
    }
    let directory = project.extensions_dir().join(&crate_name);
    if directory.exists() {
        return Err(format!("{} already exists", directory.display()));
    }
    std::fs::create_dir_all(directory.join("src")).map_err(|error| error.to_string())?;
    let manifest = format!(
        "[package]\nname = \"{crate_name}\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n[dependencies]\nshade_core = {{ path = {} }}\n",
        toml_path(&engine_root.join("crates").join("shade_core"))
    );
    let constant = format!("{}_SERVICE", crate_name.to_ascii_uppercase());
    let source = format!(
        r##"use shade_core::extension::ShadeExtension;
use shade_core::instance::classes::{{SERVICE_INSTANCE, no_state_box}};
use shade_core::instance::{{ClassDescriptor, ClassMeta, Instance, ServiceScope}};
use shade_core::mlua::{{Function, Lua}};

pub static {constant}: ClassDescriptor = ClassDescriptor {{
    name: "{type_name}Service",
    superclass: Some(&SERVICE_INSTANCE),
    is_abstract: false,
    meta: ClassMeta::new("🧩").scope(ServiceScope::Both).hidden(),
    properties: &[],
    new_state: no_state_box,
}};

pub struct {type_name}Extension;

impl ShadeExtension for {type_name}Extension {{
    fn name(&self) -> &'static str {{
        "{crate_name}"
    }}

    fn classes(&self) -> Vec<&'static ClassDescriptor> {{
        vec![&{constant}]
    }}

    fn lua_methods(&self, lua: &Lua, class: &'static ClassDescriptor) -> shade_core::mlua::Result<Vec<(&'static str, Function)>> {{
        if !std::ptr::eq(class, &{constant}) {{
            return Ok(Vec::new());
        }}
        let hello = lua.create_function(|_, (_, name): (Instance, String)| Ok(format!("Hello, {{name}}!")))?;
        Ok(vec![("Hello", hello)])
    }}
}}

shade_core::shade_extension!({type_name}Extension);

shade_core::luau_types!(shade_core::typedefs::TypeSection::ClassMembers("{type_name}Service"), 0, r#"
function Hello(self, name: string): string
"#);
"##
    );
    std::fs::write(directory.join("Cargo.toml"), manifest).map_err(|error| error.to_string())?;
    std::fs::write(directory.join("src").join("lib.rs"), source).map_err(|error| error.to_string())?;
    Ok(directory)
}

#[cfg(test)]
mod tests {
    use super::*;
    use shade_core::instance::{Instance, Variant, game};
    use shade_core::layout::{apply_source_paths, execute_moves, plan_script_layout, template_map};

    fn listing(root: &Path) -> Vec<String> {
        let mut entries = Vec::new();
        let mut stack = vec![root.to_path_buf()];
        while let Some(directory) = stack.pop() {
            for entry in std::fs::read_dir(&directory).unwrap().flatten() {
                let path = entry.path();
                let relative = path.strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/");
                if path.is_dir() {
                    entries.push(format!("{relative}/"));
                    stack.push(path);
                } else {
                    entries.push(relative);
                }
            }
        }
        entries.sort();
        entries
    }

    fn add(class: &str, name: &str, parent: &Instance) -> Instance {
        let instance = Instance::new(class).unwrap();
        instance.set_name(name).unwrap();
        instance.set_parent(Some(parent)).unwrap();
        instance
    }

    fn service(tree: &Instance, class: &str, default_path: &str) -> Instance {
        let service = game::get_service(tree, class).unwrap();
        service.set_property("DefaultPath", Variant::String(default_path.to_string())).unwrap();
        service
    }

    #[test]
    fn packages_hold_only_what_the_game_needs() {
        let root = std::env::temp_dir().join(format!("shade-package-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let project = Project::create(root.join("Game"), "Game").unwrap();
        let scene = project.load_scene(project.start_scene(), None).unwrap();
        let shared = project.load_shared().unwrap();
        let server = project.load_server().unwrap();
        add("Script", "Hello", &game::get_service(&scene, "Workspace").unwrap());
        add("Script", "Client", &service(&scene, "GameScriptService", "src"));
        add("ModuleScript", "Util", &service(&shared, "GameModuleService", "src/shared"));
        let server_service = service(&server, "ServerScriptService", "src/server");
        add("Script", "Boot", &server_service);
        let secret = add("SyncFolder", "Secret", &server_service);
        secret.set_property("DefaultPath", Variant::String(String::from("scripts/secret"))).unwrap();
        add("Script", "Key", &secret);
        let moves = plan_script_layout(&[(scene.clone(), project.start_scene()), (shared.clone(), project.start_scene()), (server.clone(), project.start_scene())]);
        apply_source_paths(&moves);
        assert!(execute_moves(&project, &moves, &template_map(&moves)).is_empty());
        std::fs::write(project.resolve("src/notes.txt"), "not a script").unwrap();
        shade_core::custom::create_files(project.root(), "Crate").unwrap();
        std::fs::create_dir_all(project.resolve("classes/Loot")).unwrap();
        std::fs::write(project.resolve("classes/Loot/Gem.class"), "class Gem\n").unwrap();
        shade_core::custom::create_enum_file(project.root(), "Grade").unwrap();
        let extension = project.resolve("extensions/radar");
        std::fs::create_dir_all(extension.join("src")).unwrap();
        std::fs::write(extension.join("Cargo.toml"), "[package]\nname = \"radar\"\n").unwrap();
        std::fs::create_dir_all(extension.join("classes/Blip")).unwrap();
        std::fs::write(extension.join("classes/Blip.class"), "class Blip\nmethod Ping()\n").unwrap();
        std::fs::write(extension.join("classes/Blip/unit.luau"), "function class.Ping(self) end").unwrap();
        std::fs::write(extension.join("classes/Blip/icon.svg"), "<svg/>").unwrap();
        std::fs::write(extension.join("src/lib.rs"), "").unwrap();
        std::fs::write(project.resolve("classes/Crate/icon.svg"), "<svg/>").unwrap();
        std::fs::write(project.resolve("classes/Crate/notes.md"), "notes").unwrap();
        project.write_scene(project.start_scene(), &scene).unwrap();
        project.write_shared(&shared).unwrap();
        project.write_server(&server).unwrap();

        let client_files: Vec<String> = pack_files(&project, false).unwrap().into_keys().collect();
        for expected in ["scripts/Main/Workspace/Hello.luau", "src/Client.script.luau", "src/shared/Util.luau", "scenes/Main.shadescene", "shared.shadeshared"] {
            assert!(client_files.iter().any(|file| file == expected), "client pack is missing {expected}: {client_files:?}");
        }
        assert!(!client_files.iter().any(|file| file.starts_with("src/server/") || file.starts_with("scripts/secret/") || file == "src/notes.txt" || file == "server.shadeserver"), "{client_files:?}");
        for server in [false, true] {
            let packed = pack_files(&project, server).unwrap();
            let classes: Vec<&String> = packed.keys().filter(|file| file.starts_with("classes/")).collect();
            assert_eq!(classes, ["classes/Crate.class", "classes/Crate/unit.luau", "classes/Grade.enum", "classes/Loot/Gem.class"], "server: {server}");
            let shipped: Vec<&String> = packed.keys().filter(|file| file.starts_with("extensions/")).collect();
            assert_eq!(shipped, ["extensions/radar/classes/Blip.class", "extensions/radar/classes/Blip/unit.luau"], "server: {server}");
            assert!(packed["classes/Crate/unit.luau"].starts_with(shade_core::scripting::BYTECODE_MAGIC));
        }
        let server_files: Vec<String> = pack_files(&project, true).unwrap().into_keys().collect();
        for expected in ["src/server/Boot.script.luau", "scripts/secret/Key.script.luau", "src/shared/Util.luau", "server.shadeserver", "shared.shadeshared"] {
            assert!(server_files.iter().any(|file| file == expected), "server pack is missing {expected}: {server_files:?}");
        }
        assert!(!server_files.iter().any(|file| file == "src/Client.script.luau" || file.starts_with("scenes/") || file.starts_with("scripts/Main/")), "{server_files:?}");

        let binaries = root.join("binaries");
        std::fs::create_dir_all(&binaries).unwrap();
        for file in ["game", "server", "libshade_game_library.so", "libshade_server_library.so"] {
            std::fs::write(binaries.join(file), file).unwrap();
        }
        let key = shade_core::pack::random_key();
        let data = |folder: &str| vec![format!("{folder}/"), format!("{folder}/data.shadepak"), format!("{folder}/project.shade")];
        let host = ["host/", "host/ShadeHost.cs", "host/shade.h", "host/shade_host.mjs", "host/shade_host.py"].map(String::from);
        let cases = [
            (false, BuildMethod::Executable, [vec![String::from("Game")], data("game")].concat()),
            (true, BuildMethod::Executable, [vec![String::from("GameServer")], data("server")].concat()),
            (false, BuildMethod::SharedLibrary, [data("game"), host.to_vec(), vec![String::from("libGame.so")]].concat()),
            (true, BuildMethod::SharedLibrary, [data("server"), host.to_vec(), vec![String::from("libGameServer.so")]].concat()),
        ];
        for (server, method, mut expected) in cases {
            let folder = package(&project, &binaries, Platform::Linux, "Game", server, method, key).unwrap();
            expected.sort();
            assert_eq!(listing(&folder), expected, "server: {server}");
        }
        let _ = std::fs::remove_dir_all(&root);
    }
}
