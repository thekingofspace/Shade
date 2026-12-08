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

const MAX_STACK_WALK: usize = 64;

fn denies_external(script: &Instance) -> bool {
    if script.deny_external_editing() {
        return true;
    }
    let container = script.with_state(|state: &ScriptState| state.container.upgrade()).flatten();
    container.is_some_and(|container| container.deny_external_editing() || container.behaviour().is_some_and(|behaviour| behaviour.deny_external_editing()))
}

pub(crate) fn calling_script(lua: &Lua) -> Option<Instance> {
    for level in 1..MAX_STACK_WALK {
        let function = lua.inspect_stack(level, |debug| debug.function())?;
        let Some(environment) = function.environment() else {
            continue;
        };
        if let Ok(Some(script)) = environment.raw_get::<Option<Instance>>("script") {
            return Some(script);
        }
    }
    None
}

pub fn caller_is(lua: &Lua, script: &Instance) -> bool {
    let Some(writer) = calling_script(lua) else {
        return true;
    };
    if writer == *script {
        return true;
    }
    crate::scripting::runtime_handle(lua)
        .ok()
        .and_then(|runtime| runtime.scheduler.thread_owner(lua, &lua.current_thread()))
        .is_some_and(|owner| owner == *script)
}

pub fn check_write(lua: &Lua, script: &Instance) -> mlua::Result<()> {
    if denies_external(script) && !caller_is(lua, script) {
        return Err(mlua::Error::runtime(format!(
            "{} has DenyExternalEditing on, so only its own code can change its Expose; use its :Set(...) instead",
            script.full_name()
        )));
    }
    Ok(())
}

pub fn check_read(lua: &Lua, script: &Instance) -> mlua::Result<()> {
    if denies_external(script) && !caller_is(lua, script) {
        return Err(mlua::Error::runtime(format!(
            "{} has DenyExternalEditing on, so only its own code can read its Expose; use its :Get(...) instead",
            script.full_name()
        )));
    }
    Ok(())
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
    let guarded = script.downgrade();
    let guard = lua.create_function(move |lua, ()| match guarded.upgrade() {
        Some(script) => check_write(lua, &script),
        None => Ok(()),
    })?;
    prelude_function(lua, "wrap")?.call((table, notify, guard))
}

pub fn script_methods(lua: &Lua) -> mlua::Result<Vec<(&'static str, Function)>> {
    let bind = |kind: &'static str| {
        lua.create_function(move |lua, (this, callback): (Instance, Option<Function>)| {
            if !caller_is(lua, &this) {
                return Err(mlua::Error::runtime(format!("only {}'s own code can bind its {}", this.full_name(), kind.to_ascii_lowercase())));
            }
            crate::scripting::runtime_handle(lua)?.set_script_value(lua, &this, kind, callback.map(Value::Function).unwrap_or(Value::Nil))
        })
    };
    Ok(vec![("BindGetter", bind("Getter")?), ("BindSetter", bind("Setter")?)])
}

fn behaviour_script(lua: &Lua, target: &Instance, action: &str) -> mlua::Result<Instance> {
    if target.is_a("BaseScript") {
        return Ok(target.clone());
    }
    crate::scripting::runtime_handle(lua)?
        .attached
        .lock()
        .get(&target.ptr_id())
        .map(|entry| entry.copy.clone())
        .ok_or_else(|| mlua::Error::runtime(format!("{} has no running behaviour to {action}", target.full_name())))
}

pub fn send_update_method(lua: &Lua) -> mlua::Result<Function> {
    lua.create_function(|lua, (this, args): (Instance, mlua::MultiValue)| {
        let script = behaviour_script(lua, &this, "send an update from")?;
        check_write(lua, &script)?;
        if let Some(signal) = script.signals().existing("ExposedUpdate") {
            signal.fire_args(crate::signal::SignalArgs::Lua(args));
        }
        Ok(())
    })
}

pub fn accessor_methods(lua: &Lua) -> mlua::Result<(Function, Function)> {
    let access = lua.create_function(|lua, (target, kind): (Instance, String)| {
        let script = behaviour_script(lua, &target, if kind == "Getter" { "get values from" } else { "set values on" })?;
        crate::scripting::runtime_handle(lua)?.script_value(&script, &kind)
    })?;
    prelude_function(lua, "methods")?.call(access)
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
        let name = match &key {
            Value::String(name) => name.to_str()?.to_string(),
            Value::Integer(index) => index.to_string(),
            Value::Number(number) if number.fract() == 0.0 => (*number as i64).to_string(),
            _ => continue,
        };
        let path = if prefix.is_empty() { name } else { format!("{prefix}.{name}") };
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

fn path_key(lua: &Lua, table: &Table, part: &str) -> mlua::Result<Value> {
    if let Ok(index) = part.parse::<i64>()
        && table.raw_get::<Value>(part)?.is_nil()
    {
        return Ok(Value::Integer(index));
    }
    Ok(Value::String(lua.create_string(part)?))
}

pub fn set_path(lua: &Lua, table: &Table, key: &str, value: Value) -> mlua::Result<()> {
    let parts: Vec<&str> = key.split('/').collect();
    let mut current = table.clone();
    for part in &parts[..parts.len() - 1] {
        let slot = path_key(lua, &current, part)?;
        current = match current.raw_get::<Value>(&slot)? {
            Value::Table(inner) => inner,
            _ => {
                let inner = lua.create_table()?;
                current.raw_set(slot, &inner)?;
                inner
            }
        };
    }
    let last = path_key(lua, &current, parts.last().unwrap_or(&key))?;
    current.raw_set(last, value)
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
function BindGetter(self, getter: ((...any) -> ...any)?): ()
function BindSetter(self, setter: ((...any) -> ...any)?): ()
Update: GameBindableInput<number>
Closed: GameBindableInput<()>
ExposedChanged: GameBindableInput<string>
Container: Instance?
"#);
