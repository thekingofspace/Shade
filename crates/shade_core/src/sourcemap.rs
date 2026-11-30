use std::path::Path;

use serde::Serialize;

use crate::instance::Instance;

pub const SOURCEMAP_FILE: &str = "sourcemap.json";
pub const FILLS_FILE: &str = "fills.lsp";

pub fn default_fills() -> String {
    let fills = serde_json::json!({
        "tree": SOURCEMAP_FILE,
        "root": { "global": "game", "className": "DataModel" },
        "instanceClass": "BaseInstance",
        "serviceProvider": "DataModel",
        "serviceGetter": "GetService",
        "scriptGlobal": "script",
        "globals": ["workspace"],
        "moduleClasses": ["ModuleScript"],
        "serverScriptClasses": [],
        "clientScriptClasses": [],
        "runnableScriptClasses": ["Script"],
        "serverContainers": ["ServerScriptService"],
        "clientContainers": ["GameScriptService"],
        "commonServices": ["Workspace", "GameModuleService", "RunService", "UserInputService", "NetworkingService", "AssetService", "MemoryService"],
        "types": {},
    });
    serde_json::to_string_pretty(&fills).unwrap_or_default()
}

pub fn ensure_fills(project_root: &Path) -> std::io::Result<bool> {
    let path = project_root.join(FILLS_FILE);
    if path.exists() {
        return Ok(false);
    }
    crate::project::write_atomic(&path, default_fills().as_bytes())?;
    Ok(true)
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SourcemapNode {
    pub name: String,
    pub class_name: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub file_paths: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<SourcemapNode>,
}

fn source_path(instance: &Instance) -> Option<String> {
    if !instance.is_a("BaseScript") {
        return None;
    }
    instance.get_property("SourcePath").ok().and_then(|value| value.string_value().ok()).filter(|path| !path.is_empty())
}

pub fn node(instance: &Instance) -> SourcemapNode {
    SourcemapNode {
        name: instance.name(),
        class_name: instance.class_name().to_string(),
        file_paths: source_path(instance).map(|path| vec![path.replace('\\', "/")]).unwrap_or_default(),
        children: instance.children().iter().map(node).collect(),
    }
}

fn merge(into: &mut SourcemapNode, other: SourcemapNode) {
    into.file_paths.extend(other.file_paths.into_iter().filter(|path| !into.file_paths.contains(path)).collect::<Vec<_>>());
    for child in other.children {
        match into.children.iter_mut().find(|existing| existing.name == child.name && existing.class_name == child.class_name) {
            Some(existing) => merge(existing, child),
            None => into.children.push(child),
        }
    }
}

pub fn build(name: &str, trees: &[&Instance]) -> SourcemapNode {
    let mut root = SourcemapNode {
        name: name.to_string(),
        class_name: String::from("DataModel"),
        file_paths: vec![crate::project::PROJECT_FILE.to_string()],
        children: Vec::new(),
    };
    for tree in trees {
        merge(&mut root, node(tree));
    }
    root
}

pub fn to_json(root: &SourcemapNode) -> String {
    serde_json::to_string(root).unwrap_or_else(|_| String::from("{}"))
}

pub fn write(project_root: &Path, json: &str) -> std::io::Result<()> {
    crate::project::write_atomic(&project_root.join(SOURCEMAP_FILE), json.as_bytes())?;
    ensure_fills(project_root).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::instance::{ClassHandle, DataModel, ModuleScript, Script, game};

    #[test]
    fn default_fills_describe_shade() {
        let fills: serde_json::Value = serde_json::from_str(&default_fills()).unwrap();
        assert_eq!(fills["instanceClass"], "BaseInstance");
        assert_eq!(fills["tree"], SOURCEMAP_FILE);
        assert!(fills.get("services").is_none());
        let folder = std::env::temp_dir().join(format!("shade-fills-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&folder).unwrap();
        assert!(ensure_fills(&folder).unwrap());
        std::fs::write(folder.join(FILLS_FILE), "{}").unwrap();
        assert!(!ensure_fills(&folder).unwrap());
        assert_eq!(std::fs::read_to_string(folder.join(FILLS_FILE)).unwrap(), "{}");
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn sourcemaps_follow_roblox_layout() {
        let scene = DataModel::new(None);
        let script = Script::new();
        script.set_name("Main").unwrap();
        script.set_source_path("scripts/Main/Main/init.luau");
        script.set_parent(Some(scene.script_service().unwrap().instance())).unwrap();
        let helper = ModuleScript::new();
        helper.set_name("Helper").unwrap();
        helper.set_source_path("scripts/Main/Main/Helper.luau");
        helper.set_parent(Some(script.instance())).unwrap();
        let shared = game::new_shared_tree();
        let greeter = ModuleScript::new();
        greeter.set_name("Greeter").unwrap();
        greeter.set_source_path("scripts/Shared/Greeter.luau");
        greeter.set_parent(shared.find_first_child_of_class("GameModuleService").as_ref()).unwrap();

        let root = build("Test", &[scene.instance(), &shared]);
        let json = to_json(&root);
        assert!(!json.contains('\n'), "sourcemaps are written without indentation");
        let value: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(value["className"], "DataModel");
        assert_eq!(value["filePaths"][0], crate::project::PROJECT_FILE);
        let children = value["children"].as_array().unwrap();
        let service = children.iter().find(|child| child["className"] == "GameScriptService").unwrap();
        assert_eq!(service["children"][0]["name"], "Main");
        assert_eq!(service["children"][0]["filePaths"][0], "scripts/Main/Main/init.luau");
        assert_eq!(service["children"][0]["children"][0]["filePaths"][0], "scripts/Main/Main/Helper.luau");
        let modules = children.iter().find(|child| child["className"] == "GameModuleService").unwrap();
        assert_eq!(modules["children"][0]["name"], "Greeter");
        assert!(children.iter().any(|child| child["className"] == "Workspace"));
        assert_eq!(children.iter().filter(|child| child["className"] == "Workspace").count(), 1);
    }
}

pub const EXPOSE_TYPES_FILE: &str = ".shade/expose.d.luau";
const EXPOSE_PREFIX: &str = "Expose_";

type ExposeCache = std::collections::HashMap<std::path::PathBuf, (Option<std::time::SystemTime>, Option<Vec<crate::scripting::expose_source::ExposeField>>)>;

static EXPOSE_CACHE: std::sync::LazyLock<parking_lot::Mutex<ExposeCache>> = std::sync::LazyLock::new(Default::default);

fn exposed_fields(path: &Path) -> Option<Vec<crate::scripting::expose_source::ExposeField>> {
    let modified = std::fs::metadata(path).and_then(|metadata| metadata.modified()).ok();
    if let Some((stamp, fields)) = EXPOSE_CACHE.lock().get(path)
        && *stamp == modified
    {
        return fields.clone();
    }
    let fields = std::fs::read_to_string(path).ok().and_then(|source| crate::scripting::expose_source::parse(&source).ok().flatten()).filter(|fields| !fields.is_empty());
    EXPOSE_CACHE.lock().insert(path.to_path_buf(), (modified, fields.clone()));
    fields
}

fn collect_exposed(project_root: &Path, node: &SourcemapNode, prefix: &str, out: &mut Vec<(String, String, String)>) {
    let path = if prefix.is_empty() { node.name.clone() } else { format!("{prefix}.{}", node.name) };
    if node.name.contains('.') {
        return;
    }
    if matches!(node.class_name.as_str(), "Script" | "ModuleScript" | "BehaviourScript")
        && let Some(file) = node.file_paths.first()
        && let Some(fields) = exposed_fields(&project_root.join(file))
    {
        let name = crate::scripting::expose_source::type_name_for(&path);
        let declaration = crate::scripting::expose_source::class_declaration(&name, &node.class_name, &fields);
        out.push((path.clone(), name, declaration));
    }
    for child in &node.children {
        collect_exposed(project_root, child, &path, out);
    }
}

pub fn refresh_expose_types(project_root: &Path, root: &SourcemapNode) -> std::io::Result<bool> {
    let mut exposed = Vec::new();
    collect_exposed(project_root, root, "", &mut exposed);
    let declarations: String = exposed.iter().map(|(_, _, declaration)| declaration.as_str()).collect::<Vec<_>>().join("\n");
    let types_path = project_root.join(EXPOSE_TYPES_FILE);
    let types_changed = std::fs::read_to_string(&types_path).unwrap_or_default() != declarations;
    if types_changed {
        if let Some(parent) = types_path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        crate::project::write_atomic(&types_path, declarations.as_bytes())?;
        crate::typedefs::write_to(project_root)?;
    }
    ensure_fills(project_root)?;
    let fills_path = project_root.join(FILLS_FILE);
    let text = std::fs::read_to_string(&fills_path)?;
    let Ok(mut fills) = serde_json::from_str::<serde_json::Value>(&text) else {
        return Ok(types_changed);
    };
    let Some(object) = fills.as_object_mut() else {
        return Ok(types_changed);
    };
    let types = object.entry("types").or_insert_with(|| serde_json::json!({}));
    let Some(types) = types.as_object_mut() else {
        return Ok(types_changed);
    };
    let before = types.clone();
    types.retain(|_, value| !value.as_str().is_some_and(|name| name.starts_with(EXPOSE_PREFIX)));
    for (path, name, _) in &exposed {
        types.insert(path.clone(), serde_json::Value::String(name.clone()));
    }
    if *types != before {
        crate::project::write_atomic(&fills_path, serde_json::to_string_pretty(&fills).unwrap_or_default().as_bytes())?;
        return Ok(true);
    }
    Ok(types_changed)
}
