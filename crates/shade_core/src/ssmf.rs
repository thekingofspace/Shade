use std::collections::{BTreeMap, HashMap};

use crate::instance::{Instance, PropertyKind, Variant};
use crate::project::{SerializedInstance, deserialize_instance, serialize_instance};

pub const MAGIC: &[u8] = b"SSMF";
pub const VERSION: u8 = 1;
pub const EXTENSION: &str = "ssmf";
const MAX_ENTRY: usize = 512 * 1024 * 1024;

#[derive(Default)]
pub struct Package {
    pub roots: Vec<SerializedInstance>,
    pub scripts: BTreeMap<String, String>,
    pub assets: BTreeMap<String, Vec<u8>>,
}

pub fn is_package(bytes: &[u8]) -> bool {
    bytes.starts_with(MAGIC)
}

fn put_bytes(out: &mut Vec<u8>, bytes: &[u8]) {
    out.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
    out.extend_from_slice(bytes);
}

fn take<'a>(bytes: &'a [u8], at: &mut usize) -> Result<&'a [u8], String> {
    let length = bytes.get(*at..*at + 4).ok_or("the model file is cut short")?;
    let length = u32::from_le_bytes(length.try_into().expect("four bytes")) as usize;
    if length > MAX_ENTRY {
        return Err(String::from("the model file has an entry that is too large"));
    }
    *at += 4;
    let slice = bytes.get(*at..*at + length).ok_or("the model file is cut short")?;
    *at += length;
    Ok(slice)
}

fn text(bytes: &[u8]) -> Result<String, String> {
    String::from_utf8(bytes.to_vec()).map_err(|_| String::from("the model file has text that is not UTF-8"))
}

pub fn encode(package: &Package) -> Vec<u8> {
    let container = SerializedInstance {
        class: String::from("Folder"),
        uuid: uuid::Uuid::new_v4(),
        name: String::from("SSMF"),
        properties: BTreeMap::new(),
        tags: Vec::new(),
        attributes: BTreeMap::new(),
        shader_parameters: BTreeMap::new(),
        shader_textures: BTreeMap::new(),
        children: package.roots.clone(),
    };
    let mut out = MAGIC.to_vec();
    out.push(VERSION);
    put_bytes(&mut out, &crate::binary::encode(&container));
    let mut files = Vec::new();
    files.extend_from_slice(&(package.scripts.len() as u32).to_le_bytes());
    for (path, source) in &package.scripts {
        put_bytes(&mut files, path.as_bytes());
        put_bytes(&mut files, source.as_bytes());
    }
    files.extend_from_slice(&(package.assets.len() as u32).to_le_bytes());
    for (path, bytes) in &package.assets {
        put_bytes(&mut files, path.as_bytes());
        put_bytes(&mut files, bytes);
    }
    out.extend_from_slice(&lz4_flex::compress_prepend_size(&files));
    out
}

pub fn decode(bytes: &[u8]) -> Result<Package, String> {
    if !is_package(bytes) {
        return Err(String::from("this isn't a Shade model file (.ssmf)"));
    }
    let version = *bytes.get(MAGIC.len()).ok_or("the model file is cut short")?;
    if version == 0 || version > VERSION {
        return Err(format!("this model file uses format version {version}; update Studio to open it"));
    }
    let mut at = MAGIC.len() + 1;
    let tree = take(bytes, &mut at)?;
    let container = crate::binary::decode(tree).map_err(|error| format!("the model tree is damaged: {error}"))?;
    let files = lz4_flex::decompress_size_prepended(&bytes[at..]).map_err(|error| format!("the model files are damaged: {error}"))?;
    let mut at = 0;
    let count = |files: &[u8], at: &mut usize| -> Result<usize, String> {
        let raw = files.get(*at..*at + 4).ok_or("the model file is cut short")?;
        *at += 4;
        Ok(u32::from_le_bytes(raw.try_into().expect("four bytes")) as usize)
    };
    let mut package = Package { roots: container.children, ..Package::default() };
    for _ in 0..count(&files, &mut at)? {
        let path = text(take(&files, &mut at)?)?;
        let source = text(take(&files, &mut at)?)?;
        package.scripts.insert(path, source);
    }
    for _ in 0..count(&files, &mut at)? {
        let path = text(take(&files, &mut at)?)?;
        if path.split('/').any(|part| part == ".." || part.is_empty()) || path.starts_with('/') || path.contains('\\') || path.contains(':') {
            return Err(format!("the model file has an unsafe asset path: {path}"));
        }
        package.assets.insert(path, take(&files, &mut at)?.to_vec());
    }
    Ok(package)
}

pub fn subtree(instance: &Instance) -> Vec<Instance> {
    std::iter::once(instance.clone()).chain(instance.descendants()).collect()
}

pub fn script_path(instance: &Instance) -> Option<String> {
    match instance.get_property("SourcePath") {
        Ok(Variant::String(path)) if !path.is_empty() => Some(path),
        _ => None,
    }
}

pub fn asset_paths(instance: &Instance) -> Vec<String> {
    let mut paths = Vec::new();
    for property in instance.class().all_properties() {
        if let PropertyKind::Asset(_) = property.kind
            && let Variant::String(path) = (property.get)(instance)
            && !path.is_empty()
            && !path.contains("://")
        {
            paths.push(path);
        }
    }
    if let Some(textures) = crate::shading::parameters::read_shader_data(instance, |_, textures| textures.values().cloned().collect::<Vec<_>>()) {
        paths.extend(textures.into_iter().filter(|path| !path.is_empty() && !path.contains("://")));
    }
    paths
}

pub struct Collected {
    pub package: Package,
    pub missing: Vec<String>,
    pub count: usize,
}

pub fn normalize(path: &str) -> Option<String> {
    let mut parts: Vec<&str> = Vec::new();
    for part in path.trim().trim_start_matches("./").split(['/', '\\']) {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            other => parts.push(other),
        }
    }
    (!parts.is_empty()).then(|| parts.join("/"))
}

fn looks_like_file(candidate: &str) -> bool {
    if candidate.is_empty() || candidate.len() > 260 || candidate.contains(['\n', '\r', '\0']) || candidate.contains("://") || candidate.contains(':') {
        return false;
    }
    let Some((_, extension)) = candidate.rsplit_once('.') else {
        return false;
    };
    (1..=6).contains(&extension.len()) && extension.chars().all(|character| character.is_ascii_alphanumeric())
}

fn json_strings(value: &serde_json::Value, out: &mut Vec<String>) {
    match value {
        serde_json::Value::String(text) => out.push(text.clone()),
        serde_json::Value::Array(items) => items.iter().for_each(|item| json_strings(item, out)),
        serde_json::Value::Object(map) => map.values().for_each(|item| json_strings(item, out)),
        _ => {}
    }
}

fn quoted_strings(text: &str, out: &mut Vec<String>) {
    for quote in ['"', '\'', '`'] {
        let mut rest = text;
        while let Some(start) = rest.find(quote) {
            let after = &rest[start + 1..];
            let Some(end) = after.find(quote) else {
                break;
            };
            let inside = &after[..end];
            if !inside.contains('\n') {
                out.push(inside.to_string());
            }
            rest = &after[end + 1..];
        }
    }
}

fn keyword_files(text: &str, out: &mut Vec<String>) {
    for line in text.lines() {
        let mut words = line.split_whitespace();
        let Some(first) = words.next() else {
            continue;
        };
        if first == "mtllib" || first.starts_with("map_") || matches!(first, "bump" | "norm" | "disp" | "decal" | "refl") {
            if let Some(last) = line.split_whitespace().last().filter(|last| *last != first) {
                out.push(last.to_string());
            }
        }
    }
}

pub fn dependencies(path: Option<&str>, bytes: &[u8]) -> Vec<String> {
    if bytes.len() > 16 * 1024 * 1024 {
        return Vec::new();
    }
    let Ok(text) = std::str::from_utf8(bytes) else {
        return Vec::new();
    };
    let mut strings = Vec::new();
    match serde_json::from_str::<serde_json::Value>(text) {
        Ok(value) => json_strings(&value, &mut strings),
        Err(_) => {
            quoted_strings(text, &mut strings);
            keyword_files(text, &mut strings);
        }
    }
    let directory = path.and_then(|path| path.rsplit_once('/').map(|(directory, _)| directory.to_string()));
    let mut found = Vec::new();
    for candidate in strings.into_iter().filter(|candidate| looks_like_file(candidate)) {
        if let Some(root) = normalize(&candidate) {
            found.push(root);
        }
        if let Some(directory) = &directory
            && let Some(relative) = normalize(&format!("{directory}/{candidate}"))
        {
            found.push(relative);
        }
    }
    found.sort();
    found.dedup();
    found
}

pub fn collect(roots: &[Instance], read_script: &dyn Fn(&str) -> Option<String>, read_asset: &dyn Fn(&str) -> Option<Vec<u8>>) -> Collected {
    let mut package = Package::default();
    let mut missing = Vec::new();
    let mut count = 0;
    let mut queue: Vec<(String, bool)> = Vec::new();
    for root in roots {
        let Some(serialized) = serialize_instance(root) else {
            continue;
        };
        package.roots.push(serialized);
        for instance in subtree(root) {
            count += 1;
            if let Some(path) = script_path(&instance)
                && !package.scripts.contains_key(&path)
            {
                match read_script(&path) {
                    Some(source) => {
                        queue.extend(dependencies(None, source.as_bytes()).into_iter().map(|path| (path, false)));
                        package.scripts.insert(path, source);
                    }
                    None => missing.push(path),
                }
            }
            queue.extend(asset_paths(&instance).into_iter().map(|path| (path, true)));
        }
    }
    let mut tried = std::collections::HashSet::new();
    while let Some((path, direct)) = queue.pop() {
        if package.assets.contains_key(&path) || !tried.insert(path.clone()) {
            continue;
        }
        match read_asset(&path) {
            Some(bytes) => {
                queue.extend(dependencies(Some(&path), &bytes).into_iter().map(|path| (path, false)));
                package.assets.insert(path, bytes);
            }
            None if direct => missing.push(path),
            None => {}
        }
    }
    missing.sort();
    missing.dedup();
    Collected { package, missing, count }
}

pub fn instantiate(package: &Package) -> Result<Vec<Instance>, String> {
    package.roots.iter().map(|root| deserialize_instance(root, true).map_err(|error| error.to_string())).collect()
}

pub fn remap_assets(roots: &[Instance], renamed: &HashMap<String, String>) {
    if renamed.is_empty() {
        return;
    }
    for root in roots {
        for instance in subtree(root) {
            for property in instance.class().all_properties() {
                if let PropertyKind::Asset(_) = property.kind
                    && let Variant::String(path) = (property.get)(&instance)
                    && let Some(new) = renamed.get(&path)
                {
                    let _ = instance.set_property(property.name, Variant::String(new.clone()));
                }
            }
            crate::shading::parameters::edit_shader_data(&instance, |_, textures| {
                for path in textures.values_mut() {
                    if let Some(new) = renamed.get(path) {
                        *path = new.clone();
                    }
                }
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::datatypes::Vector3;

    #[test]
    fn packages_carry_trees_scripts_and_assets() {
        let model = Instance::new("Model").unwrap();
        model.set_name("Crate").unwrap();
        let part = Instance::new("Part").unwrap();
        part.set_property("Size", Variant::Vector3(Vector3::new(2.0, 2.0, 2.0))).unwrap();
        part.add_tag("Loot").unwrap();
        part.set_parent(Some(&model)).unwrap();
        let label = Instance::new("ImageLabel").unwrap();
        label.set_property("Image", Variant::String("ui/crate.png".into())).unwrap();
        label.set_parent(Some(&model)).unwrap();
        let script = Instance::new("Script").unwrap();
        script.set_property("SourcePath", Variant::String("scripts/Main/Crate/Open.script.luau".into())).unwrap();
        script.set_parent(Some(&model)).unwrap();
        let shader = Instance::new("Shadable").unwrap();
        shader.set_property("Shader", Variant::String("shaders/glow.shad".into())).unwrap();
        shader.set_parent(Some(&part)).unwrap();
        let files: HashMap<&str, Vec<u8>> = HashMap::from([
            ("ui/crate.png", vec![1, 2, 3]),
            ("shaders/glow.shad", br#"{"nodes":[{"kind":"Texture","path":"noise.png"},{"kind":"Texture","path":"textures/stripes.png"}]}"#.to_vec()),
            ("shaders/noise.png", vec![4]),
            ("textures/stripes.png", vec![5]),
            ("sounds/open.ogg", vec![6]),
        ]);
        let collected = collect(
            &[model],
            &|path| (path == "scripts/Main/Crate/Open.script.luau").then(|| String::from("local sound = AssetService:GetAsset(\"sounds/open.ogg\") print('open')")),
            &|path| files.get(path).cloned(),
        );
        assert!(collected.missing.is_empty(), "{:?}", collected.missing);
        let names: Vec<&String> = collected.package.assets.keys().collect();
        assert_eq!(names, ["shaders/glow.shad", "shaders/noise.png", "sounds/open.ogg", "textures/stripes.png", "ui/crate.png"]);
        let bytes = encode(&collected.package);
        let package = decode(&bytes).unwrap();
        assert!(package.scripts.get("scripts/Main/Crate/Open.script.luau").is_some_and(|source| source.ends_with("print('open')")));
        assert_eq!(package.assets.get("ui/crate.png"), Some(&vec![1, 2, 3]));
        let roots = instantiate(&package).unwrap();
        assert_eq!(roots[0].name(), "Crate");
        let copy = roots[0].descendants().into_iter().find(|instance| instance.class_name() == "Part").unwrap();
        assert!(copy.has_tag("Loot"));
        assert_ne!(copy.uuid(), part.uuid());
        remap_assets(&roots, &HashMap::from([(String::from("ui/crate.png"), String::from("Imported/Crate/ui/crate.png"))]));
        let image = roots[0].descendants().into_iter().find(|instance| instance.class_name() == "ImageLabel").unwrap();
        assert_eq!(image.get_property("Image").unwrap(), Variant::String("Imported/Crate/ui/crate.png".into()));
        let mut evil = MAGIC.to_vec();
        evil.push(VERSION);
        assert!(decode(&evil).is_err());
        assert!(decode(b"nope").is_err());
        assert_eq!(normalize("a/./b/../c.png"), Some(String::from("a/c.png")));
        assert_eq!(normalize("../escape.png"), None);
    }
}
