use std::collections::BTreeMap;

use mlua::{Function, Lua, Table, Value};

use crate::instance::classes::ScriptState;
use crate::instance::{Instance, Variant};

const MAX_DEPTH: usize = 32;
pub const LIBRARY_KEY: &str = "shade.instance_library";
const LITERAL_KEY: &str = "shade.expose_literals";
const PRELUDE_KEY: &str = "shade.expose_prelude";
pub const DATA_FIELD: &str = "ExposeData";

pub fn install(lua: &Lua, functions: Table) -> mlua::Result<()> {
    lua.set_named_registry_value(PRELUDE_KEY, functions)
}

fn prelude_function(lua: &Lua, name: &str) -> mlua::Result<Function> {
    lua.named_registry_value::<Table>(PRELUDE_KEY)?.get(name)
}

pub fn unwrap(lua: &Lua, value: &Value) -> mlua::Result<Value> {
    match value {
        Value::Table(_) => prelude_function(lua, "data")?.call(value),
        other => Ok(other.clone()),
    }
}

pub fn wrap(lua: &Lua, script: &Instance, data: &Value) -> mlua::Result<Value> {
    let Value::Table(table) = data else {
        return Ok(data.clone());
    };
    if table.metatable().is_some() {
        return Ok(data.clone());
    }
    let owner = script.downgrade();
    let notify = lua.create_function(move |_, path: String| {
        if let Some(signal) = owner.upgrade().and_then(|script| script.signals().existing("ExposedChanged")) {
            signal.fire(vec![Variant::String(path)]);
        }
        Ok(())
    })?;
    prelude_function(lua, "wrap")?.call((table, notify))
}

pub fn set_live(lua: &Lua, target: &Value, key: &str, value: Value) -> mlua::Result<()> {
    prelude_function(lua, "set")?.call((target, key, value))
}

pub fn references(script: &Instance) -> BTreeMap<String, String> {
    let text = script.with_state(|state: &ScriptState| state.expose_instances.clone()).unwrap_or_default();
    if text.trim().is_empty() {
        return BTreeMap::new();
    }
    serde_json::from_str(&text).unwrap_or_default()
}

pub fn encode(references: &BTreeMap<String, String>) -> String {
    if references.is_empty() { String::new() } else { serde_json::to_string(references).unwrap_or_default() }
}

pub fn resolve_path(game: &Instance, path: &str) -> Option<Instance> {
    let mut current = game.clone();
    for (index, segment) in path.split('.').enumerate() {
        if index == 0 && (segment == "game" || segment == game.name()) && current == *game {
            continue;
        }
        current = current.resolve_child(segment)?;
    }
    (current != *game).then_some(current)
}

pub fn path_of(instance: &Instance) -> String {
    let mut names = vec![instance.name()];
    for ancestor in instance.ancestors() {
        if ancestor.is_data_model() {
            break;
        }
        names.push(ancestor.name());
    }
    names.reverse();
    names.join(".")
}

pub fn missing_references(game: &Instance, script: &Instance) -> Vec<String> {
    references(script).into_values().filter(|path| resolve_path(game, path).is_none()).collect()
}

fn fill(lua: &Lua, game: &Instance, table: &Table, prefix: &str, references: &BTreeMap<String, String>, marker: &Value, depth: usize) -> mlua::Result<()> {
    if depth > MAX_DEPTH {
        return Ok(());
    }
    let pairs: Vec<(Value, Value)> = table.clone().pairs::<Value, Value>().collect::<mlua::Result<_>>()?;
    for (key, value) in pairs {
        let Value::String(name) = &key else {
            continue;
        };
        let path = if prefix.is_empty() { name.to_str()?.to_string() } else { format!("{prefix}.{}", name.to_str()?) };
        match &value {
            Value::Table(inner) if !marker.equals(&value)? => fill(lua, game, inner, &path, references, marker, depth + 1)?,
            _ if marker.equals(&value)? => {
                let resolved = references.get(&path).and_then(|target| resolve_path(game, target));
                table.raw_set(key, resolved)?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn flatten(value: &Value, prefix: &str, out: &mut BTreeMap<String, Value>, depth: usize) -> mlua::Result<()> {
    match value {
        Value::Table(table) if depth < MAX_DEPTH && table.metatable().is_none() => {
            for pair in table.clone().pairs::<Value, Value>() {
                let (key, item) = pair?;
                let name = match &key {
                    Value::String(name) => name.to_str()?.to_string(),
                    other => other.to_string()?,
                };
                let path = if prefix.is_empty() { name } else { format!("{prefix}/{name}") };
                flatten(&item, &path, out, depth + 1)?;
            }
        }
        _ if !prefix.is_empty() => {
            out.insert(prefix.to_string(), value.clone());
        }
        _ => {}
    }
    Ok(())
}

pub fn changed_paths(before: &Value, after: &Value) -> mlua::Result<Vec<String>> {
    let (mut old, mut new) = (BTreeMap::new(), BTreeMap::new());
    flatten(before, "", &mut old, 0)?;
    flatten(after, "", &mut new, 0)?;
    let mut changed = Vec::new();
    for (path, value) in &new {
        let same = match old.get(path) {
            Some(previous) => previous.equals(value).unwrap_or(false),
            None => false,
        };
        if !same {
            changed.push(path.clone());
        }
    }
    changed.extend(old.keys().filter(|path| !new.contains_key(*path)).cloned());
    Ok(changed)
}

pub fn overrides(container: &Instance) -> BTreeMap<String, String> {
    let text = container.behaviour_expose();
    if text.trim().is_empty() { BTreeMap::new() } else { serde_json::from_str(&text).unwrap_or_default() }
}

pub fn encode_overrides(overrides: &BTreeMap<String, String>) -> String {
    encode(overrides)
}

fn literal_environment(lua: &Lua) -> mlua::Result<Table> {
    if let Ok(environment) = lua.named_registry_value::<Table>(LITERAL_KEY) {
        return Ok(environment);
    }
    let environment = lua.create_table()?;
    let globals = lua.globals();
    for name in ["Vector3", "Vector2", "Color3", "UDim", "UDim2", "CFrame", "Enum", "math", "Rect", "NumberSequence", "ColorSequence"] {
        environment.raw_set(name, globals.get::<Value>(name)?)?;
    }
    lua.set_named_registry_value(LITERAL_KEY, &environment)?;
    Ok(environment)
}

pub fn evaluate(lua: &Lua, game: &Instance, literal: &str) -> mlua::Result<Value> {
    if let Some(path) = literal.strip_prefix('@') {
        return resolve_path(game, path).map(|instance| lua.pack(instance)).unwrap_or(Ok(Value::Nil));
    }
    let chunk = crate::scripting::luau_compiler().compile(format!("return {literal}"))?;
    lua.load(chunk).set_mode(mlua::chunk::ChunkMode::Binary).set_environment(literal_environment(lua)?).eval()
}

pub fn set_path(lua: &Lua, table: &Table, key: &str, value: Value) -> mlua::Result<()> {
    let parts: Vec<&str> = key.split('/').collect();
    let mut current = table.clone();
    for part in &parts[..parts.len() - 1] {
        current = match current.raw_get::<Value>(*part)? {
            Value::Table(inner) => inner,
            _ => {
                let inner = lua.create_table()?;
                current.raw_set(*part, &inner)?;
                inner
            }
        };
    }
    current.raw_set(*parts.last().unwrap_or(&key), value)
}

pub fn assign(lua: &Lua, game: &Instance, script: &Instance, value: &Value) -> mlua::Result<()> {
    let Value::Table(table) = value else {
        return Ok(());
    };
    let marker: Value = lua.named_registry_value(LIBRARY_KEY)?;
    fill(lua, game, table, "", &references(script), &marker, 0)?;
    let container = script.with_state(|state: &ScriptState| state.container.upgrade()).flatten();
    if let Some(container) = container {
        for (key, literal) in overrides(&container) {
            match evaluate(lua, game, &literal) {
                Ok(value) => set_path(lua, table, &key, value)?,
                Err(error) => crate::scripting::runtime_handle(lua)?.output.warn(format!("{}: could not use the Expose value {key} = {literal}: {error}", container.full_name())),
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::instance::{ClassHandle, DataModel, Variant};

    #[test]
    fn exposed_instance_paths_resolve() {
        let game = DataModel::new(None);
        let workspace = game.workspace().unwrap();
        let folder = Instance::new("Folder").unwrap();
        folder.set_name("Map").unwrap();
        folder.set_parent(Some(workspace.instance())).unwrap();
        let door = Instance::new("Part").unwrap();
        door.set_name("Door").unwrap();
        door.set_parent(Some(&folder)).unwrap();
        assert_eq!(path_of(&door), "Workspace.Map.Door");
        assert_eq!(resolve_path(game.instance(), "Workspace.Map.Door"), Some(door.clone()));
        assert_eq!(resolve_path(game.instance(), "Workspace.Map.Window"), None);
        let script = Instance::new("Script").unwrap();
        let mut map = BTreeMap::new();
        map.insert(String::from("door"), String::from("Workspace.Map.Door"));
        map.insert(String::from("gun.muzzle"), String::from("Workspace.Map.Muzzle"));
        script.set_property("ExposeInstances", Variant::String(encode(&map))).unwrap();
        assert_eq!(missing_references(game.instance(), &script), vec![String::from("Workspace.Map.Muzzle")]);
    }
}

crate::luau_types!(crate::typedefs::TypeSection::ClassMembers("BaseScript"), 1, r#"
Expose: any
Update: GameBindableInput<number>
ExposedChanged: GameBindableInput<string>
Container: Instance?
"#);
