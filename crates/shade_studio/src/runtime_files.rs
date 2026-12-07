use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde_json::Value;
use shade_core::extension::RUNTIME_DIR;
use shade_core::project::Project;

use crate::compile::Platform;

const COMMON: &str = "common";
const MANIFEST_TABLE: &str = "package.metadata.shade";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RuntimeFile {
    pub source: PathBuf,
    pub target: String,
}

#[derive(Deserialize)]
struct Entry {
    path: String,
    #[serde(default)]
    package: Option<String>,
    #[serde(default)]
    platform: Option<String>,
    #[serde(default)]
    to: Option<String>,
}

pub fn convention_files(crate_dir: &Path, platform: Platform) -> Vec<RuntimeFile> {
    let mut files = Vec::new();
    for folder in [COMMON, platform.folder()] {
        collect(&crate_dir.join(RUNTIME_DIR).join(folder), "", &mut files);
    }
    files
}

fn collect(directory: &Path, prefix: &str, files: &mut Vec<RuntimeFile>) {
    let Ok(entries) = std::fs::read_dir(directory) else {
        return;
    };
    let mut entries: Vec<_> = entries.flatten().collect();
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with('.') {
            continue;
        }
        let target = if prefix.is_empty() { name.clone() } else { format!("{prefix}/{name}") };
        let path = entry.path();
        if path.is_dir() {
            collect(&path, &target, files);
        } else {
            files.push(RuntimeFile { source: path, target });
        }
    }
}

pub fn declares_manifest(crate_dir: &Path) -> bool {
    std::fs::read_to_string(crate_dir.join("Cargo.toml")).is_ok_and(|text| text.contains(MANIFEST_TABLE))
}

fn wildcard(pattern: &str, name: &str) -> bool {
    let pattern: Vec<char> = pattern.chars().collect();
    let name: Vec<char> = name.chars().collect();
    let (mut p, mut n, mut star, mut mark) = (0, 0, None, 0);
    while n < name.len() {
        if p < pattern.len() && (pattern[p] == '?' || pattern[p] == name[n]) {
            p += 1;
            n += 1;
        } else if p < pattern.len() && pattern[p] == '*' {
            star = Some(p);
            mark = n;
            p += 1;
        } else if let Some(position) = star {
            p = position + 1;
            mark += 1;
            n = mark;
        } else {
            return false;
        }
    }
    pattern[p..].iter().all(|character| *character == '*')
}

pub fn glob(base: &Path, pattern: &str) -> Vec<PathBuf> {
    let mut current = vec![base.to_path_buf()];
    let segments: Vec<&str> = pattern.split(['/', '\\']).filter(|segment| !segment.is_empty() && *segment != ".").collect();
    for segment in segments {
        let mut next = Vec::new();
        for directory in &current {
            if segment.contains(['*', '?']) {
                let mut found: Vec<PathBuf> = std::fs::read_dir(directory)
                    .into_iter()
                    .flatten()
                    .flatten()
                    .filter(|entry| wildcard(segment, &entry.file_name().to_string_lossy()))
                    .map(|entry| entry.path())
                    .collect();
                found.sort();
                next.extend(found);
            } else {
                let path = directory.join(segment);
                if path.exists() {
                    next.push(path);
                }
            }
        }
        current = next;
    }
    current.into_iter().filter(|path| path.is_file()).collect()
}

fn same_directory(a: &Path, b: &Path) -> bool {
    let a = a.canonicalize().unwrap_or_else(|_| a.to_path_buf());
    let b = b.canonicalize().unwrap_or_else(|_| b.to_path_buf());
    a == b
}

fn dependency(metadata: &Value, from: &str, name: &str) -> Option<PathBuf> {
    let packages: HashMap<&str, &Value> = metadata["packages"].as_array()?.iter().filter_map(|package| Some((package["id"].as_str()?, package))).collect();
    let nodes: HashMap<&str, Vec<&str>> = metadata["resolve"]["nodes"]
        .as_array()?
        .iter()
        .filter_map(|node| {
            let deps = node["deps"].as_array().map(|deps| deps.iter().filter_map(|dep| dep["pkg"].as_str()).collect()).unwrap_or_default();
            Some((node["id"].as_str()?, deps))
        })
        .collect();
    let mut queue = VecDeque::from([from]);
    let mut seen = HashSet::from([from]);
    while let Some(id) = queue.pop_front() {
        for dep in nodes.get(id).into_iter().flatten() {
            if !seen.insert(dep) {
                continue;
            }
            if let Some(package) = packages.get(dep)
                && package["name"].as_str() == Some(name)
            {
                return package["manifest_path"].as_str().and_then(|manifest| Path::new(manifest).parent().map(Path::to_path_buf));
            }
            queue.push_back(dep);
        }
    }
    None
}

pub fn manifest_files(metadata: &Value, extension_dirs: &[PathBuf], platform: Platform) -> Result<Vec<RuntimeFile>, String> {
    let packages = metadata["packages"].as_array().ok_or("cargo metadata returned no packages")?;
    let mut files = Vec::new();
    for directory in extension_dirs {
        let Some(package) = packages
            .iter()
            .find(|package| package["manifest_path"].as_str().and_then(|manifest| Path::new(manifest).parent()).is_some_and(|parent| same_directory(parent, directory)))
        else {
            continue;
        };
        let crate_name = package["name"].as_str().unwrap_or_default();
        let entries = &package["metadata"]["shade"]["runtime"];
        if entries.is_null() {
            continue;
        }
        let entries: Vec<Entry> = serde_json::from_value(entries.clone()).map_err(|error| format!("{crate_name}: [package.metadata.shade] runtime: {error}"))?;
        for entry in entries {
            match entry.platform.as_deref() {
                None => {}
                Some(name) if name == platform.folder() => {}
                Some("windows" | "linux") => continue,
                Some(other) => return Err(format!("{crate_name}: runtime platform \"{other}\" must be \"windows\" or \"linux\"")),
            }
            let base = match &entry.package {
                None => directory.clone(),
                Some(name) => dependency(metadata, package["id"].as_str().unwrap_or_default(), name)
                    .ok_or_else(|| format!("{crate_name}: runtime entry {} names the package {name}, which is not one of its dependencies", entry.path))?,
            };
            let matched = glob(&base, &entry.path);
            if matched.is_empty() {
                return Err(format!("{crate_name}: runtime entry {} matched no files in {}", entry.path, base.display()));
            }
            for source in matched {
                let name = source.file_name().map(|name| name.to_string_lossy().to_string()).unwrap_or_default();
                let target = match entry.to.as_deref().map(|to| to.trim_matches(['/', '\\'])).filter(|to| !to.is_empty()) {
                    Some(to) => format!("{}/{name}", to.replace('\\', "/")),
                    None => name,
                };
                files.push(RuntimeFile { source, target });
            }
        }
    }
    Ok(files)
}

fn cargo_metadata(manifest: &Path, platform: Platform) -> Result<Value, String> {
    let output = crate::compile::cargo_base()
        .args(["metadata", "--format-version", "1", "--filter-platform", platform.triple(), "--manifest-path"])
        .arg(manifest)
        .output()
        .map_err(crate::compile::cargo_spawn_error)?;
    if !output.status.success() {
        return Err(format!("cargo metadata failed: {}", String::from_utf8_lossy(&output.stderr).trim()));
    }
    serde_json::from_slice(&output.stdout).map_err(|error| format!("cargo metadata returned bad JSON: {error}"))
}

pub fn unique(files: Vec<RuntimeFile>) -> Result<Vec<RuntimeFile>, String> {
    let mut chosen: Vec<RuntimeFile> = Vec::new();
    for file in files {
        match chosen.iter().find(|existing| existing.target == file.target) {
            Some(existing) if same_directory(&existing.source, &file.source) => {}
            Some(existing) => return Err(format!("runtime file {} comes from both {} and {}", file.target, existing.source.display(), file.source.display())),
            None => chosen.push(file),
        }
    }
    Ok(chosen)
}

pub fn resolve(project: &Project, manifest: &Path, platform: Platform) -> Result<Vec<RuntimeFile>, String> {
    let crates = project.extension_crates();
    let mut files: Vec<RuntimeFile> = crates.iter().flat_map(|directory| convention_files(directory, platform)).collect();
    let declaring: Vec<PathBuf> = crates.iter().filter(|directory| declares_manifest(directory)).map(|directory| directory.canonicalize().unwrap_or_else(|_| directory.clone())).collect();
    if !declaring.is_empty() {
        files.extend(manifest_files(&cargo_metadata(manifest, platform)?, &declaring, platform)?);
    }
    unique(files)
}

fn destination(folder: &Path, target: &str) -> PathBuf {
    target.split('/').filter(|part| !part.is_empty()).fold(folder.to_path_buf(), |path, part| path.join(part))
}

fn identical(a: &Path, b: &Path) -> bool {
    match (std::fs::metadata(a), std::fs::metadata(b)) {
        (Ok(first), Ok(second)) if first.len() == second.len() => std::fs::read(a).ok() == std::fs::read(b).ok(),
        _ => false,
    }
}

pub fn remove_stale(folder: &Path) {
    let mut stack = vec![folder.to_path_buf()];
    while let Some(directory) = stack.pop() {
        for entry in std::fs::read_dir(&directory).into_iter().flatten().flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();
            if path.is_dir() {
                stack.push(path);
            } else if name.starts_with('.') && name.ends_with(".old") {
                let _ = std::fs::remove_file(path);
            }
        }
    }
}

pub fn install(files: &[RuntimeFile], folder: &Path) -> Result<usize, String> {
    let mut copied = 0;
    for file in files {
        let target = destination(folder, &file.target);
        if identical(&file.source, &target) {
            continue;
        }
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent).map_err(|error| format!("{}: {error}", parent.display()))?;
        }
        let name = target.file_name().map(|name| name.to_string_lossy().to_string()).unwrap_or_default();
        let temporary = target.with_file_name(format!(".{name}.{}.tmp", std::process::id()));
        std::fs::copy(&file.source, &temporary).map_err(|error| format!("Could not copy {}: {error}", file.source.display()))?;
        if std::fs::rename(&temporary, &target).is_err() {
            let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|time| time.as_millis()).unwrap_or_default();
            let aside = target.with_file_name(format!(".{name}.{stamp}.old"));
            let moved = std::fs::rename(&target, &aside).and_then(|_| std::fs::rename(&temporary, &target));
            if let Err(error) = moved {
                let _ = std::fs::remove_file(&temporary);
                return Err(format!("Could not replace {} (is a program using it?): {error}", target.display()));
            }
        }
        copied += 1;
    }
    Ok(copied)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn folder(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("shade-runtime-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        root
    }

    fn write(path: &Path, contents: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, contents).unwrap();
    }

    #[test]
    fn convention_folders_follow_the_platform() {
        let root = folder("convention");
        let radar = root.join("radar");
        write(&radar.join("runtime/common/licenses/radar.txt"), "license");
        write(&radar.join("runtime/linux/libradar.so"), "linux");
        write(&radar.join("runtime/windows/radar.dll"), "windows");
        write(&radar.join("runtime/linux/.hidden"), "hidden");
        let targets = |platform| convention_files(&radar, platform).into_iter().map(|file| file.target).collect::<Vec<_>>();
        assert_eq!(targets(Platform::Linux), ["licenses/radar.txt", "libradar.so"]);
        assert_eq!(targets(Platform::Windows), ["licenses/radar.txt", "radar.dll"]);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn wildcards_match_within_a_segment() {
        assert!(wildcard("*.so", "libsteam_api.so"));
        assert!(wildcard("lib?team*.so", "libsteam_api.so"));
        assert!(!wildcard("*.dll", "libsteam_api.so"));
        assert!(wildcard("*", ""));
        let root = folder("glob");
        write(&root.join("bin/linux64/libsteam_api.so"), "a");
        write(&root.join("bin/win64/steam_api64.dll"), "b");
        assert_eq!(glob(&root, "bin/*/*.so"), [root.join("bin/linux64/libsteam_api.so")]);
        assert_eq!(glob(&root, "bin/win64/steam_api64.dll"), [root.join("bin/win64/steam_api64.dll")]);
        assert!(glob(&root, "bin/missing/*.so").is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn manifest_entries_resolve_through_dependencies() {
        let root = folder("manifest");
        let extension = root.join("extensions/shade_steam");
        let sys = root.join("registry/steamworks-sys-0.13.0");
        write(&extension.join("Cargo.toml"), "[package]\nname = \"shade_steam\"\n[package.metadata.shade]\n");
        write(&extension.join("vendor/readme.txt"), "notes");
        write(&sys.join("lib/redistributable_bin/linux64/libsteam_api.so"), "so");
        write(&sys.join("lib/redistributable_bin/win64/steam_api64.dll"), "dll");
        let metadata = json!({
            "packages": [
                {
                    "id": "shade_steam 0.1.0",
                    "name": "shade_steam",
                    "manifest_path": extension.join("Cargo.toml"),
                    "metadata": { "shade": { "runtime": [
                        { "package": "steamworks-sys", "path": "lib/redistributable_bin/linux64/libsteam_api.so", "platform": "linux" },
                        { "package": "steamworks-sys", "path": "lib/redistributable_bin/win64/*.dll", "platform": "windows" },
                        { "path": "vendor/*.txt", "to": "docs" }
                    ] } }
                },
                { "id": "steamworks 0.13.1", "name": "steamworks", "manifest_path": root.join("registry/steamworks/Cargo.toml"), "metadata": null },
                { "id": "steamworks-sys 0.13.0", "name": "steamworks-sys", "manifest_path": sys.join("Cargo.toml"), "metadata": null }
            ],
            "resolve": { "nodes": [
                { "id": "shade_steam 0.1.0", "deps": [{ "pkg": "steamworks 0.13.1" }] },
                { "id": "steamworks 0.13.1", "deps": [{ "pkg": "steamworks-sys 0.13.0" }] },
                { "id": "steamworks-sys 0.13.0", "deps": [] }
            ] }
        });
        let dirs = [extension.clone()];
        let linux = manifest_files(&metadata, &dirs, Platform::Linux).unwrap();
        assert_eq!(linux, [
            RuntimeFile { source: sys.join("lib/redistributable_bin/linux64/libsteam_api.so"), target: String::from("libsteam_api.so") },
            RuntimeFile { source: extension.join("vendor/readme.txt"), target: String::from("docs/readme.txt") },
        ]);
        let windows = manifest_files(&metadata, &dirs, Platform::Windows).unwrap();
        assert_eq!(windows[0].target, "steam_api64.dll");
        let mut broken = metadata.clone();
        broken["packages"][0]["metadata"]["shade"]["runtime"][0]["package"] = json!("openxr-sys");
        assert!(manifest_files(&broken, &dirs, Platform::Linux).unwrap_err().contains("not one of its dependencies"));
        broken["packages"][0]["metadata"]["shade"]["runtime"] = json!([{ "path": "missing/*.so" }]);
        assert!(manifest_files(&broken, &dirs, Platform::Linux).unwrap_err().contains("matched no files"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn installs_replace_changed_files_and_reject_clashes() {
        let root = folder("install");
        let a = root.join("a/libdemo.so");
        let b = root.join("b/libdemo.so");
        write(&a, "one");
        write(&b, "two");
        let clash = unique(vec![RuntimeFile { source: a.clone(), target: String::from("libdemo.so") }, RuntimeFile { source: b.clone(), target: String::from("libdemo.so") }]);
        assert!(clash.unwrap_err().contains("comes from both"));
        let output = root.join("out");
        let files = [RuntimeFile { source: a.clone(), target: String::from("lib/libdemo.so") }];
        assert_eq!(install(&files, &output).unwrap(), 1);
        assert_eq!(install(&files, &output).unwrap(), 0);
        write(&a, "changed");
        assert_eq!(install(&files, &output).unwrap(), 1);
        assert_eq!(std::fs::read_to_string(output.join("lib/libdemo.so")).unwrap(), "changed");
        assert!(std::fs::read_dir(output.join("lib")).unwrap().flatten().all(|entry| !entry.file_name().to_string_lossy().ends_with(".tmp")));
        write(&output.join("lib/.libdemo.so.1.old"), "stale");
        remove_stale(&output);
        assert!(!output.join("lib/.libdemo.so.1.old").exists());
        let _ = std::fs::remove_dir_all(&root);
    }
}
