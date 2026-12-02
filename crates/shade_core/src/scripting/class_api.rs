use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use mlua::chunk::ChunkMode;
use mlua::{Function, IntoLua, LightUserData, Lua, MultiValue, Table, Value};
use parking_lot::Mutex;

use super::RuntimeShared;
use super::scheduler::{ResumeArgs, Target, error_message};
use super::signal_api::LuaSignal;
use crate::custom::{self, CustomClass, Member};
use crate::instance::{Instance, WeakInstance};
use crate::signal::Binding;

const MODULE: &str = include_str!("classes.luau");
const MAX_STACK_WALK: usize = 64;
const UNCHECKED: u64 = u64::MAX;

pub const HOOKS: &[&str] = &["Changing", "Changed", "ChildAdded", "ChildRemoved", "AncestryChanged", "AttributeChanged", "Destroying", "TagAdded", "TagRemoved"];

struct Loaded {
    table: Table,
    unit: Option<usize>,
}

struct Constructed {
    uuid: uuid::Uuid,
    instance: WeakInstance,
    hooked: Option<Binding>,
}

pub(crate) struct ClassRuntime {
    set: Function,
    remove: Function,
    set_trait: Function,
    remove_trait: Function,
    find: Function,
    method: Function,
    construct: Function,
    boot: Function,
    has_hooks: Function,
    hook: Function,
    data: Table,
    constructed: Mutex<HashMap<usize, Constructed>>,
    generation: AtomicU64,
    loaded: Mutex<HashMap<&'static str, Loaded>>,
    traits: Mutex<HashMap<&'static str, Loaded>>,
    dispatchers: Mutex<HashMap<(&'static str, &'static str), Function>>,
    hook_id: String,
}

fn hook_error(error: &mlua::Error) -> String {
    let message = error_message(error);
    let message = message.split("\nstack traceback:").next().unwrap_or(&message);
    message.strip_prefix("runtime error: ").unwrap_or(message).to_string()
}

fn key(instance: &Instance) -> LightUserData {
    LightUserData(instance.ptr_id() as *mut c_void)
}

fn instantiate_unit(lua: &Lua, chunk_name: &str, chunk: &[u8], global: &str, class: &Table) -> mlua::Result<Function> {
    let environment = lua.create_table()?;
    environment.raw_set(global, class)?;
    let metatable = lua.create_table()?;
    metatable.raw_set("__index", lua.globals())?;
    environment.set_metatable(Some(metatable))?;
    environment.set_safeenv(true);
    lua.load(chunk).set_name(format!("={chunk_name}")).set_mode(ChunkMode::Binary).set_environment(environment).into_function()
}

impl ClassRuntime {
    pub(crate) fn new(lua: &Lua) -> mlua::Result<Self> {
        let module: Table = lua.load(MODULE).set_name("=ShadeClasses").call(())?;
        Ok(Self {
            set: module.get("set")?,
            remove: module.get("remove")?,
            set_trait: module.get("setTrait")?,
            remove_trait: module.get("removeTrait")?,
            find: module.get("find")?,
            method: module.get("method")?,
            construct: module.get("construct")?,
            boot: module.get("boot")?,
            has_hooks: module.get("hasHooks")?,
            hook: module.get("hook")?,
            data: lua.create_table()?,
            constructed: Mutex::new(HashMap::new()),
            generation: AtomicU64::new(UNCHECKED),
            loaded: Mutex::new(HashMap::new()),
            traits: Mutex::new(HashMap::new()),
            dispatchers: Mutex::new(HashMap::new()),
            hook_id: format!("\u{1}class-hooks-{}", uuid::Uuid::new_v4()),
        })
    }

    fn registered(&self, class_name: &str) -> bool {
        let set = custom::current();
        let loaded = self.loaded.lock();
        set.chain(class_name).iter().any(|class| loaded.contains_key(class.name))
    }

    pub(crate) fn sync(&self, lua: &Lua, runtime: &RuntimeShared) {
        let set = custom::current();
        if self.generation.swap(set.generation, Ordering::AcqRel) == set.generation {
            return;
        }
        self.dispatchers.lock().clear();
        let live: HashSet<&str> = set.classes.iter().map(|class| class.name).collect();
        let stale: Vec<&'static str> = self.loaded.lock().keys().copied().filter(|name| !live.contains(name)).collect();
        for name in stale {
            self.loaded.lock().remove(name);
            if let Err(error) = self.remove.call::<()>(name) {
                runtime.output.error(error_message(&error));
            }
        }
        let live_traits: HashSet<&str> = set.traits.iter().map(|trait_| trait_.name).collect();
        let stale_traits: Vec<&'static str> = self.traits.lock().keys().copied().filter(|name| !live_traits.contains(name)).collect();
        for name in stale_traits {
            self.traits.lock().remove(name);
            if let Err(error) = self.remove_trait.call::<()>(name) {
                runtime.output.error(error_message(&error));
            }
        }
        let mut traits_changed = false;
        for trait_ in &set.traits {
            match self.register_trait(lua, runtime, trait_) {
                Ok(changed) => traits_changed |= changed,
                Err(error) => runtime.output.error(format!("{}: {}", trait_.unit_path, error_message(&error))),
            }
        }
        let mut added = Vec::new();
        let mut changed = Vec::new();
        for class in &set.classes {
            match self.register(lua, runtime, class) {
                Ok(Some(true)) => added.push(class.name),
                Ok(Some(false)) => changed.push(class.name),
                Ok(None) => {}
                Err(error) => runtime.output.error(format!("{}: {}", class.unit_path, error_message(&error))),
            }
        }
        if added.is_empty() && changed.is_empty() {
            if traits_changed {
                self.rebind(lua, runtime);
            }
            return;
        }
        let instances: Vec<Instance> = std::iter::once(runtime.game.clone()).chain(runtime.game.descendants()).filter(|instance| instance.class().meta.custom.is_some()).collect();
        for instance in instances {
            let chain: Vec<&'static str> = set.chain(instance.class_name()).iter().map(|class| class.name).collect();
            if chain.iter().any(|name| added.contains(name)) && !self.is_constructed(&instance) {
                if let Err(error) = self.ensure(lua, runtime, &instance) {
                    runtime.output.error(error_message(&error));
                }
            }
        }
        if !changed.is_empty() || !added.is_empty() {
            self.rebind(lua, runtime);
        }
    }

    fn register(&self, lua: &Lua, runtime: &RuntimeShared, class: &Arc<CustomClass>) -> mlua::Result<Option<bool>> {
        let unit = class.unit.as_ref().map(|chunk| Arc::as_ptr(chunk) as *const u8 as usize);
        let parent_table = class.parent.and_then(|parent| self.loaded.lock().get(parent).map(|loaded| loaded.table.clone()));
        let (table, fresh) = {
            let mut loaded = self.loaded.lock();
            match loaded.get_mut(class.name) {
                Some(existing) if existing.unit == unit => {
                    let table = existing.table.clone();
                    drop(loaded);
                    table.raw_set("Super", parent_table.clone())?;
                    self.set.call::<()>((class.name, class.parent, table, class.traits.clone()))?;
                    return Ok(None);
                }
                Some(existing) => {
                    existing.unit = unit;
                    (existing.table.clone(), false)
                }
                None => {
                    let table = lua.create_table()?;
                    table.raw_set("Data", lua.create_table()?)?;
                    loaded.insert(class.name, Loaded { table: table.clone(), unit });
                    (table, true)
                }
            }
        };
        if !fresh {
            let functions: Vec<Value> = table.clone().pairs::<Value, Value>().filter_map(Result::ok).filter(|(_, value)| matches!(value, Value::Function(_))).map(|(key, _)| key).collect();
            for key in functions {
                table.raw_set(key, Value::Nil)?;
            }
        }
        table.raw_set("Name", class.name)?;
        table.raw_set("Super", parent_table)?;
        self.set.call::<()>((class.name, class.parent, table.clone(), class.traits.clone()))?;
        if let Some(chunk) = &class.unit {
            runtime.remember_chunk(&class.unit_path, &class.unit_path);
            let function = instantiate_unit(lua, &class.unit_path, chunk, "class", &table)?;
            runtime.scheduler.spawn(lua, Target::Function(self.boot.clone()), ResumeArgs::Values(MultiValue::from_vec(vec![Value::Function(function), Value::Table(table.clone())])))?;
            self.check_unit(class, &table);
        }
        Ok(Some(fresh))
    }

    fn register_trait(&self, lua: &Lua, runtime: &RuntimeShared, trait_: &Arc<custom::CustomTrait>) -> mlua::Result<bool> {
        let unit = trait_.unit.as_ref().map(|chunk| Arc::as_ptr(chunk) as *const u8 as usize);
        let table = {
            let mut traits = self.traits.lock();
            match traits.get_mut(trait_.name) {
                Some(existing) if existing.unit == unit => return Ok(false),
                Some(existing) => {
                    existing.unit = unit;
                    existing.table.clone()
                }
                None => {
                    let table = lua.create_table()?;
                    table.raw_set("Data", lua.create_table()?)?;
                    traits.insert(trait_.name, Loaded { table: table.clone(), unit });
                    table
                }
            }
        };
        let functions: Vec<Value> = table.clone().pairs::<Value, Value>().filter_map(Result::ok).filter(|(_, value)| matches!(value, Value::Function(_))).map(|(key, _)| key).collect();
        for key in functions {
            table.raw_set(key, Value::Nil)?;
        }
        table.raw_set("Name", trait_.name)?;
        self.set_trait.call::<()>((trait_.name, table.clone()))?;
        if let Some(chunk) = &trait_.unit {
            runtime.remember_chunk(&trait_.unit_path, &trait_.unit_path);
            let function = instantiate_unit(lua, &trait_.unit_path, chunk, "trait", &table)?;
            runtime.scheduler.spawn(lua, Target::Function(self.boot.clone()), ResumeArgs::Values(MultiValue::from_vec(vec![Value::Function(function), Value::Table(table)])))?;
        }
        Ok(true)
    }

    fn check_unit(&self, class: &Arc<CustomClass>, table: &Table) {
        let set = custom::current();
        let chain = set.chain(class.name);
        for method in &class.methods {
            let implemented = self.find.call::<Option<Function>>((class.name, method.name)).ok().flatten().is_some();
            if !implemented {
                let diagnostic = match method.origin.and_then(|origin| set.get_trait(origin)) {
                    Some(origin) => custom::Diagnostic::warning(
                        &class.class_path,
                        class.line,
                        format!("{} gets {} from trait {}, but neither {} nor {} defines it", class.name, method.name, origin.name, class.unit_path, origin.unit_path),
                    ),
                    None => custom::Diagnostic::warning(&class.class_path, method.line, format!("{} declares {}, but {} doesn't define function class.{}(self, ...)", class.name, method.name, class.unit_path, method.name)),
                };
                custom::report_once(format!("missing:{}:{}:{}", class.name, method.name, set.generation), diagnostic);
            }
        }
        let declared: HashSet<&str> = chain.iter().flat_map(|ancestor| ancestor.methods.iter().map(|method| method.name)).collect();
        let extra: Vec<String> = table
            .clone()
            .pairs::<Value, Value>()
            .filter_map(Result::ok)
            .filter(|(_, value)| matches!(value, Value::Function(_)))
            .filter_map(|(key, _)| key.as_string().map(|key| key.to_string_lossy()))
            .filter(|name| !declared.contains(name.as_str()) && !HOOKS.contains(&name.as_str()) && !custom::CLASS_FIELDS.contains(&name.as_str()))
            .collect();
        for name in extra {
            custom::report_once(
                format!("extra:{}:{name}:{}", class.name, set.generation),
                custom::Diagnostic::warning(&class.unit_path, 1, format!("class.{name} isn't declared; add `method {name}(...)` to {} to call it on instances", class.class_path)),
            );
        }
    }

    fn is_constructed(&self, instance: &Instance) -> bool {
        self.constructed.lock().get(&instance.ptr_id()).is_some_and(|entry| entry.uuid == instance.uuid())
    }

    pub(crate) fn ensure(&self, lua: &Lua, runtime: &RuntimeShared, instance: &Instance) -> mlua::Result<Table> {
        let slot = key(instance);
        if self.is_constructed(instance)
            && let Value::Table(existing) = self.data.raw_get(slot)?
        {
            return Ok(existing);
        }
        let data = lua.create_table()?;
        self.data.raw_set(slot, &data)?;
        self.constructed.lock().insert(instance.ptr_id(), Constructed { uuid: instance.uuid(), instance: instance.downgrade(), hooked: None });
        if self.registered(instance.class_name()) {
            self.bind_hooks(lua, runtime, instance);
            runtime.scheduler.spawn(lua, Target::Function(self.construct.clone()), ResumeArgs::Values(MultiValue::from_vec(vec![
                instance.class_name().into_lua(lua)?,
                instance.clone().into_lua(lua)?,
            ])))?;
        }
        Ok(data)
    }

    pub(crate) fn ensure_tree(&self, lua: &Lua, runtime: &RuntimeShared, root: &Instance) -> mlua::Result<()> {
        for instance in std::iter::once(root.clone()).chain(root.descendants()) {
            if instance.class().meta.custom.is_some() && !self.is_constructed(&instance) {
                self.ensure(lua, runtime, &instance)?;
            }
        }
        Ok(())
    }

    fn bind_hooks(&self, _lua: &Lua, runtime: &RuntimeShared, instance: &Instance) {
        let wanted = self.has_hooks.call::<bool>(instance.class_name()).unwrap_or(false);
        let mut constructed = self.constructed.lock();
        let Some(entry) = constructed.get_mut(&instance.ptr_id()) else {
            return;
        };
        match (&entry.hooked, wanted) {
            (Some(binding), false) => {
                binding.destroy();
                entry.hooked = None;
            }
            (None, true) => {
                custom::note_hooks();
                entry.hooked = Some(instance.signals().class_hook().bind_lua(self.hook_id.clone(), self.hook.clone(), runtime.scheduler.clone()));
            }
            _ => {}
        }
    }

    fn rebind(&self, lua: &Lua, runtime: &RuntimeShared) {
        let instances: Vec<Instance> = self.constructed.lock().values().filter_map(|entry| entry.instance.upgrade()).collect();
        for instance in instances {
            if self.registered(instance.class_name()) {
                self.bind_hooks(lua, runtime, &instance);
            }
        }
    }

    pub(crate) fn prune(&self) {
        let dead: Vec<usize> = {
            let mut constructed = self.constructed.lock();
            let dead: Vec<usize> = constructed.iter().filter(|(_, entry)| !entry.instance.is_alive()).map(|(key, _)| *key).collect();
            for key in &dead {
                if let Some(entry) = constructed.remove(key)
                    && let Some(binding) = entry.hooked
                {
                    binding.destroy();
                }
            }
            crate::memory::shrink_map(&mut constructed);
            dead
        };
        for key in dead {
            let _ = self.data.raw_set(LightUserData(key as *mut c_void), Value::Nil);
        }
    }

    pub(crate) fn release(&self) {
        for (_, entry) in self.constructed.lock().drain() {
            if let Some(binding) = entry.hooked {
                binding.destroy();
            }
        }
    }

    pub(crate) fn member(&self, lua: &Lua, runtime: &RuntimeShared, instance: &Instance, key: &str) -> mlua::Result<Option<Value>> {
        let data = self.ensure(lua, runtime, instance)?;
        if key == "Data" {
            return Ok(Some(Value::Table(data)));
        }
        if instance.class().find_property(key).is_some() {
            return Ok(None);
        }
        match custom::member(instance.class_name(), key) {
            Some(Member::Event(name)) => Ok(Some(lua.create_userdata(LuaSignal(instance.signals().event(name))).map(Value::UserData)?)),
            Some(Member::Method(name)) => {
                let class_name = instance.class_name();
                if let Some(cached) = self.dispatchers.lock().get(&(class_name, name)) {
                    return Ok(Some(Value::Function(cached.clone())));
                }
                let set = custom::current();
                let missing = match custom::method_declaration(class_name, name) {
                    Some((declaring, line)) => match declaring.method(name).and_then(|method| method.origin).and_then(|origin| set.get_trait(origin)) {
                        Some(origin) => format!(
                            "{class_name}:{name}() comes from trait {} ({}), but neither {} nor {} defines function {name}(self, ...)",
                            origin.name, origin.path, declaring.unit_path, origin.unit_path
                        ),
                        None => format!(
                            "{class_name}:{name}() is declared in {} (line {line}), but {} doesn't define function class.{name}(self, ...)",
                            declaring.class_path, declaring.unit_path
                        ),
                    },
                    None => format!("{class_name}:{name}() has no implementation"),
                };
                let dispatcher = self.method.call::<Function>((class_name, name, missing))?;
                self.dispatchers.lock().insert((class_name, name), dispatcher.clone());
                Ok(Some(Value::Function(dispatcher)))
            }
            None => Ok(None),
        }
    }

    fn unit_frame(&self, lua: &Lua) -> Option<*const c_void> {
        for level in 1..MAX_STACK_WALK {
            let function = lua.inspect_stack(level, |debug| debug.function())?;
            let Some(environment) = function.environment() else {
                continue;
            };
            if matches!(environment.raw_get::<Value>("script"), Ok(Value::UserData(_))) {
                return None;
            }
            for global in ["class", "trait"] {
                if let Ok(Value::Table(table)) = environment.raw_get::<Value>(global) {
                    return Some(table.to_pointer());
                }
            }
        }
        None
    }

    pub(crate) fn inside_class(&self, lua: &Lua, instance: &Instance) -> bool {
        let Some(frame) = self.unit_frame(lua) else {
            return false;
        };
        let set = custom::current();
        let loaded = self.loaded.lock();
        if set.chain(instance.class_name()).iter().any(|class| loaded.get(class.name).is_some_and(|loaded| loaded.table.to_pointer() == frame)) {
            return true;
        }
        drop(loaded);
        let traits = self.traits.lock();
        instance.class().meta.custom.is_some_and(|shape| shape.traits.iter().any(|name| traits.get(name).is_some_and(|loaded| loaded.table.to_pointer() == frame)))
    }

    pub(crate) fn inside_unit(&self, lua: &Lua) -> bool {
        let Some(frame) = self.unit_frame(lua) else {
            return false;
        };
        self.loaded.lock().values().any(|loaded| loaded.table.to_pointer() == frame) || self.traits.lock().values().any(|loaded| loaded.table.to_pointer() == frame)
    }

    pub(crate) fn changing(&self, instance: &Instance, property: &str, value: Value) -> mlua::Result<Value> {
        let Some(hook) = self.find.call::<Option<Function>>((instance.class_name(), "Changing"))? else {
            return Ok(value);
        };
        let result: Value = hook.call((instance.clone(), property, value.clone())).map_err(|error| mlua::Error::runtime(hook_error(&error)))?;
        Ok(if result.is_nil() { value } else { result })
    }
}
