use std::collections::{HashMap, HashSet};
use std::path::Path;

use crate::instance::{Instance, Variant};
use crate::project::{Project, SCRIPT_EXTENSION, SCRIPTS_DIR};

pub const SHARED_FOLDER: &str = "Shared";
pub const SERVER_FOLDER: &str = "Server";
pub const LOADING_FOLDER: &str = "Loading";
pub const CUSTOM_FOLDER: &str = "Custom";
pub const INIT_FILE: &str = "init";
pub const SCRIPT_SUFFIX: &str = ".script.luau";
pub const BEHAVIOUR_SUFFIX: &str = ".b.luau";
pub const SERVER_THREAD_SUFFIX: &str = ".Server.luau";
pub const SPAWNABLE_SUFFIX: &str = ".S.luau";
pub const MODULE_SUFFIX: &str = ".luau";

pub fn is_server_only_file(file: &str) -> bool {
    let file = file.strip_suffix(crate::scripting::SOURCE_SUFFIX).unwrap_or(file);
    file.ends_with(SERVER_THREAD_SUFFIX) || file.ends_with(SPAWNABLE_SUFFIX)
}

pub fn default_path_of(service: &Instance) -> Option<String> {
    match service.get_property("DefaultPath").ok()? {
        Variant::String(path) if !path.is_empty() => Some(path),
        _ => None,
    }
}

pub fn is_sync_container(instance: &Instance) -> bool {
    (instance.is_service() || instance.class_name() == "SyncFolder") && default_path_of(instance).is_some()
}

pub fn sync_containers(root: &Instance) -> Vec<(Instance, String)> {
    root.children()
        .into_iter()
        .filter(Instance::is_service)
        .flat_map(|service| std::iter::once(service.clone()).chain(service.descendants()))
        .filter(|instance| instance.is_service() || instance.class_name() == "SyncFolder")
        .filter_map(|instance| default_path_of(&instance).map(|base| (instance, base)))
        .collect()
}

pub fn suffix_for(instance: &Instance) -> &'static str {
    match instance.class_name() {
        "ModuleScript" => MODULE_SUFFIX,
        "BehaviourScript" => BEHAVIOUR_SUFFIX,
        "ServerScript" => SERVER_THREAD_SUFFIX,
        "SpawnableScript" => SPAWNABLE_SUFFIX,
        _ => SCRIPT_SUFFIX,
    }
}

pub fn class_for_file(file: &str) -> Option<(&str, &'static str)> {
    if let Some(stem) = file.strip_suffix(SCRIPT_SUFFIX) {
        Some((stem, "Script"))
    } else if let Some(stem) = file.strip_suffix(BEHAVIOUR_SUFFIX) {
        Some((stem, "BehaviourScript"))
    } else if let Some(stem) = file.strip_suffix(SERVER_THREAD_SUFFIX) {
        Some((stem, "ServerScript"))
    } else if let Some(stem) = file.strip_suffix(SPAWNABLE_SUFFIX) {
        Some((stem, "SpawnableScript"))
    } else {
        file.strip_suffix(MODULE_SUFFIX).map(|stem| (stem, "ModuleScript"))
    }
}

pub fn sanitize(name: &str) -> String {
    let cleaned: String = name
        .trim()
        .chars()
        .map(|character| if character.is_alphanumeric() || matches!(character, '_' | '-' | ' ') { character } else { '_' })
        .collect();
    let cleaned = cleaned.trim().trim_matches('.').to_string();
    if cleaned.is_empty() { String::from("Unnamed") } else { cleaned }
}

fn has_script_descendants(instance: &Instance) -> bool {
    instance.descendants().iter().any(|descendant| descendant.is_a("BaseScript"))
}

pub fn desired_script_path(instance: &Instance, scene: &str) -> Option<String> {
    if !instance.is_a("BaseScript") {
        return None;
    }
    let mut chain: Vec<Instance> = instance.ancestors().collect();
    chain.reverse();
    let service_index = chain.iter().position(Instance::is_service)?;
    let service = &chain[service_index];
    let container = (service_index..chain.len()).rev().find(|index| is_sync_container(&chain[*index]));
    if let Some(container_index) = container
        && let Some(base) = default_path_of(&chain[container_index])
    {
        let mut segments: Vec<String> = base.split('/').map(String::from).collect();
        for ancestor in &chain[container_index + 1..] {
            segments.push(sanitize(&ancestor.name()));
        }
        let name = sanitize(&instance.name());
        let suffix = suffix_for(instance);
        if has_script_descendants(instance) {
            segments.push(name);
            segments.push(format!("{INIT_FILE}{suffix}"));
        } else {
            segments.push(format!("{name}{suffix}"));
        }
        return Some(segments.join("/"));
    }
    let scope = service.class().meta.scope;
    let mut segments = vec![SCRIPTS_DIR.to_string()];
    match service.class_name() {
        "ServerScriptService" => segments.push(SERVER_FOLDER.into()),
        "LoadingService" => segments.push(LOADING_FOLDER.into()),
        _ if scope.in_shared() => segments.push(SHARED_FOLDER.into()),
        other if scope.in_custom() || chain.first().is_some_and(|root| root.is_data_model() && root.name() == crate::instance::game::CUSTOM_NAME) => {
            segments.push(CUSTOM_FOLDER.into());
            segments.push(sanitize(other));
        }
        "GameScriptService" => segments.push(sanitize(scene)),
        other if chain.first().is_some_and(|root| root.is_data_model() && root.name() == crate::instance::game::SERVER_NAME) => {
            segments.push(SERVER_FOLDER.into());
            segments.push(other.to_string());
        }
        other => {
            segments.push(sanitize(scene));
            segments.push(other.to_string());
        }
    }
    for ancestor in &chain[service_index + 1..] {
        segments.push(sanitize(&ancestor.name()));
    }
    let name = sanitize(&instance.name());
    let extension = match instance.class_name() {
        "BehaviourScript" | "ServerScript" | "SpawnableScript" => suffix_for(instance).to_string(),
        _ => format!(".{SCRIPT_EXTENSION}"),
    };
    if has_script_descendants(instance) {
        segments.push(name);
        segments.push(format!("{INIT_FILE}{extension}"));
    } else {
        segments.push(format!("{name}{extension}"));
    }
    Some(segments.join("/"))
}

#[derive(Clone, Debug)]
pub struct ScriptMove {
    pub instance: Instance,
    pub from: Option<String>,
    pub to: String,
    pub copy: bool,
}

fn source_path(instance: &Instance) -> Option<String> {
    match instance.get_property("SourcePath").ok()? {
        Variant::String(path) if !path.trim().is_empty() => Some(path),
        _ => None,
    }
}

pub fn plan_script_layout(roots: &[(Instance, &str)]) -> Vec<ScriptMove> {
    let mut scripts: Vec<(Instance, String, Option<String>)> = Vec::new();
    for (root, scene) in roots {
        for instance in root.descendants() {
            if let Some(desired) = desired_script_path(&instance, scene) {
                let current = source_path(&instance);
                scripts.push((instance, desired, current));
            }
        }
    }
    let mut claimed: HashSet<String> = HashSet::new();
    let mut moves = Vec::new();
    let mut retained: HashMap<String, usize> = HashMap::new();
    for (_, desired, current) in &scripts {
        if current.as_deref() == Some(desired.as_str()) {
            *retained.entry(desired.clone()).or_default() += 1;
        }
    }
    for (instance, desired, current) in scripts {
        let mut target = desired.clone();
        let mut index = 2;
        while claimed.contains(&target) || (current.as_deref() != Some(target.as_str()) && retained.contains_key(&target)) {
            target = numbered(&desired, index);
            index += 1;
        }
        claimed.insert(target.clone());
        if current.as_deref() == Some(target.as_str()) {
            continue;
        }
        let copy = current.as_ref().is_some_and(|current| claimed.contains(current) || retained.contains_key(current));
        moves.push(ScriptMove { instance, from: current, to: target, copy });
    }
    let destinations: HashSet<String> = moves.iter().map(|planned| planned.to.clone()).collect();
    for planned in &mut moves {
        if planned.from.as_ref().is_some_and(|from| destinations.contains(from)) {
            planned.copy = true;
        }
    }
    moves
}

fn numbered(path: &str, index: usize) -> String {
    let Some((directory, file)) = path.rsplit_once('/') else {
        return format!("{path}{index}");
    };
    let suffix = [SCRIPT_SUFFIX, BEHAVIOUR_SUFFIX, SERVER_THREAD_SUFFIX, SPAWNABLE_SUFFIX, MODULE_SUFFIX].into_iter().find(|suffix| file.ends_with(suffix)).unwrap_or(MODULE_SUFFIX);
    let stem = file.strip_suffix(suffix).unwrap_or(file);
    if stem == INIT_FILE {
        format!("{directory}{index}/{file}")
    } else {
        format!("{directory}/{stem}{index}{suffix}")
    }
}

pub fn apply_source_paths(moves: &[ScriptMove]) {
    for planned in moves {
        let _ = planned.instance.set_property("SourcePath", Variant::String(planned.to.clone()));
    }
}

pub fn template_for(instance: &Instance) -> String {
    let in_server = instance.ancestors().any(|ancestor| ancestor.class_name() == "ServerScriptService");
    match instance.class_name() {
        "ModuleScript" => String::from("local module = {}\n\nscript.Expose = {}\n\nreturn module\n"),
        "BehaviourScript" => String::from(
            "script.Expose = {\n\tSpeed = 10,\n}\n\nlocal container = script.Container\n\nscript.Update:BindAction(\"update\", function(deltaTime)\nend)\n",
        ),
        "ServerScript" => String::from(
            "local messaging = game:GetService(\"MessagingService\")\n\nprint(\"Server thread started\", script.Name)\n\nwhile true do\n\tlocal job = messaging:ReceiveAsync(\"Jobs\")\n\tprint(\"Working on\", job)\nend\n",
        ),
        "SpawnableScript" => String::from(
            "local arguments = { game:GetLaunchArguments() }\n\nprint(\"Spawned\", script.Name, table.unpack(arguments))\n\nreturn true\n",
        ),
        _ if in_server => String::from(
            "local ConnectionService = game:GetService(\"ConnectionService\")\n\nprint(\"Server script started\", ConnectionService.IsServer)\n",
        ),
        _ => String::from("print(\"Hello from\", script.Name)\n"),
    }
}

pub fn execute_moves(project: &Project, moves: &[ScriptMove], templates: &HashMap<String, String>) -> Vec<String> {
    let mut problems = Vec::new();
    let mut emptied = Vec::new();
    for planned in moves {
        let to = project.resolve(&planned.to);
        if to.exists() {
            continue;
        }
        if let Some(parent) = to.parent()
            && let Err(error) = std::fs::create_dir_all(parent)
        {
            problems.push(format!("{}: {error}", planned.to));
            continue;
        }
        let from = planned.from.as_ref().map(|from| project.resolve(from)).filter(|from| from.exists());
        let result = match &from {
            Some(from) if planned.copy => std::fs::copy(from, &to).map(|_| ()),
            Some(from) => {
                emptied.extend(from.parent().map(Path::to_path_buf));
                std::fs::rename(from, &to)
            }
            None => std::fs::write(&to, templates.get(&planned.to).cloned().unwrap_or_default()),
        };
        if let Err(error) = result {
            problems.push(format!("{}: {error}", planned.to));
        }
    }
    let scripts_root = project.scripts_dir();
    for mut directory in emptied {
        while directory.starts_with(&scripts_root) {
            if std::fs::remove_dir(&directory).is_err() {
                break;
            }
            let Some(parent) = directory.parent().map(Path::to_path_buf) else {
                break;
            };
            directory = parent;
        }
    }
    problems
}

pub fn template_map(moves: &[ScriptMove]) -> HashMap<String, String> {
    moves
        .iter()
        .filter(|planned| planned.from.is_none())
        .map(|planned| (planned.to.clone(), template_for(&planned.instance)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::instance::{ClassHandle, DataModel, Folder, ModuleScript, Script, game};

    #[test]
    fn paths_follow_the_tree() {
        let scene = DataModel::wrap_unchecked(game::new_scene_game(None));
        let shared = game::new_shared_tree();
        let server = game::new_server_game();
        let main = Script::new();
        main.set_name("Main").unwrap();
        main.set_parent(Some(scene.script_service().unwrap().instance())).unwrap();
        let modules = shared.find_first_child_of_class("GameModuleService").unwrap();
        let utilities = Folder::new();
        utilities.set_name("Utils").unwrap();
        utilities.set_parent(Some(&modules)).unwrap();
        let math = ModuleScript::new();
        math.set_name("Math").unwrap();
        math.set_parent(Some(utilities.instance())).unwrap();
        let combat = ModuleScript::new();
        combat.set_name("Combat").unwrap();
        combat.set_parent(Some(&modules)).unwrap();
        let damage = ModuleScript::new();
        damage.set_name("Damage").unwrap();
        damage.set_parent(Some(combat.instance())).unwrap();
        let boot = Script::new();
        boot.set_name("Boot").unwrap();
        boot.set_parent(server.find_first_child_of_class("ServerScriptService").as_ref()).unwrap();

        assert_eq!(desired_script_path(main.instance(), "Main").as_deref(), Some("scripts/Main/Main.luau"));
        assert_eq!(desired_script_path(math.instance(), "Main").as_deref(), Some("scripts/Shared/Utils/Math.luau"));
        assert_eq!(desired_script_path(combat.instance(), "Main").as_deref(), Some("scripts/Shared/Combat/init.luau"));
        assert_eq!(desired_script_path(damage.instance(), "Main").as_deref(), Some("scripts/Shared/Combat/Damage.luau"));
        assert_eq!(desired_script_path(boot.instance(), "Main").as_deref(), Some("scripts/Server/Boot.luau"));
        assert!(server.find_first_child_of_class("GameStorage").is_none());
        let loot = ModuleScript::new();
        loot.set_name("Loot").unwrap();
        loot.set_parent(Some(scene.game_storage().unwrap().instance())).unwrap();
        assert_eq!(desired_script_path(loot.instance(), "Main").as_deref(), Some("scripts/Main/GameStorage/Loot.luau"));
        let synced = Instance::new("SyncFolder").unwrap();
        synced.set_name("Combat2").unwrap();
        synced.set_property("DefaultPath", Variant::String(String::from("src\\combat/"))).unwrap();
        synced.set_parent(Some(&modules)).unwrap();
        let inner = Folder::new();
        inner.set_name("Weapons").unwrap();
        inner.set_parent(Some(&synced)).unwrap();
        let sword = ModuleScript::new();
        sword.set_name("Sword").unwrap();
        sword.set_parent(Some(inner.instance())).unwrap();
        assert!(synced.is_a("Folder"));
        assert_eq!(desired_script_path(sword.instance(), "Main").as_deref(), Some("src/combat/Weapons/Sword.luau"));
        assert_eq!(sync_containers(&shared).len(), 1);

        main.set_source_path("scripts/Main/Main.luau");
        let copy = main.clone_instance().unwrap();
        copy.set_parent(Some(scene.script_service().unwrap().instance())).unwrap();
        let moves = plan_script_layout(&[(scene.instance().clone(), "Main")]);
        let copied = moves.iter().find(|planned| planned.instance == copy).unwrap();
        assert_eq!(copied.to, "scripts/Main/Main2.luau");
        assert!(copied.copy);
    }

    #[test]
    fn scripts_folder_only_holds_scripts_without_a_default_path() {
        let root = std::env::temp_dir().join(format!("shade-layout-{}", uuid::Uuid::new_v4()));
        let project = Project::create(&root, "Layout").unwrap();
        assert!(!project.scripts_dir().exists());
        let project = Project::open(&root).unwrap();
        assert!(!project.scripts_dir().exists());
        let scene = project.load_scene(project.start_scene(), None).unwrap();
        let save = || {
            let moves = plan_script_layout(&[(scene.clone(), "Main")]);
            apply_source_paths(&moves);
            assert!(execute_moves(&project, &moves, &template_map(&moves)).is_empty());
        };
        let service = game::get_service(&scene, "GameScriptService").unwrap();
        service.set_property("DefaultPath", Variant::String(String::from("src"))).unwrap();
        let synced = Script::new();
        synced.set_name("Synced").unwrap();
        synced.set_parent(Some(&service)).unwrap();
        save();
        assert!(root.join("src/Synced.script.luau").is_file());
        assert!(!project.scripts_dir().exists());
        let loose = Script::new();
        loose.set_name("Loose").unwrap();
        loose.set_parent(game::get_service(&scene, "Workspace").as_ref()).unwrap();
        save();
        assert!(root.join("scripts/Main/Workspace/Loose.luau").is_file());
        loose.set_parent(Some(&service)).unwrap();
        save();
        assert!(root.join("src/Loose.script.luau").is_file());
        assert!(!project.scripts_dir().exists());
        let _ = std::fs::remove_dir_all(&root);
    }
}
