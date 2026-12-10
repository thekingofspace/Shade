use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use mlua::{AnyUserData, Error, Function, IntoLua, Lua, MetaMethod, MultiValue, Table, Thread, UserData, UserDataFields, UserDataMethods, Value};
use parking_lot::Mutex;

use super::convert::{lua_to_variant, variant_to_lua};
use super::runtime_handle;
use super::scheduler::{Pending, ResumeArgs, after};
use super::signal_api::LuaSignal;
use crate::extension::extensions;
use crate::instance::{ClassDescriptor, Instance, InstanceError, MethodTable, Variant, class_registry, game};
use crate::signal::Binding;

const INFINITE_YIELD_WARNING_SECONDS: f64 = 5.0;

pub struct LuaInstance(pub Instance);

pub fn to_lua_error(error: InstanceError) -> Error {
    Error::runtime(error.to_string())
}

fn invalid_member(instance: &Instance, key: &str) -> Error {
    Error::runtime(format!(
        "{key} is not a valid member of {} \"{}\"",
        instance.class_name(),
        instance.full_name()
    ))
}

impl UserData for LuaInstance {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field(MetaMethod::Type, "Instance");
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_meta_method(MetaMethod::Index, |lua, this, key: Value| index(lua, &this.0, key));
        methods.add_meta_method(MetaMethod::NewIndex, |lua, this, (key, value): (Value, Value)| {
            if let Some(slot) = member_slot(&this.0, &key) {
                let cached = runtime_handle(lua)?.members.lock().get(slot);
                if let Some(Member::Property(property)) = cached {
                    let variant = coerce_property(&this.0, property, &value, false)?;
                    return this.0.apply_coerced(property, variant).map_err(to_lua_error);
                }
            }
            if let Value::String(name) = &key {
                let name = name.to_str()?;
                if is_special_member(&name) && this.0.is_a("BaseScript") && script_field(lua, &this.0, &name, &value)? {
                    return Ok(());
                }
                if &*name == "Expose" && !this.0.is_a("BaseScript") && this.0.behaviour().is_some() {
                    let copy = running_behaviour(lua, &this.0)?
                        .ok_or_else(|| Error::runtime(format!("{} has no running behaviour; Expose can only be set while it runs", this.0.full_name())))?;
                    script_field(lua, &copy, "Expose", &value)?;
                    return Ok(());
                }
            }
            new_index(lua, &this.0, key, value)
        });
        methods.add_meta_method(MetaMethod::ToString, |_, this, ()| Ok(this.0.name()));
        methods.add_meta_function(MetaMethod::Eq, |_, (a, b): (AnyUserData, AnyUserData)| {
            let a = a.borrow::<LuaInstance>()?;
            Ok(b.borrow::<LuaInstance>().is_ok_and(|b| b.0 == a.0))
        });
    }
}

fn key_str(instance: &Instance, key: &Value) -> mlua::Result<mlua::BorrowedStr> {
    match key {
        Value::String(key) => key.to_str(),
        other => Err(invalid_member(instance, &other.to_string().unwrap_or_else(|_| other.type_name().into()))),
    }
}

#[derive(Clone)]
enum Member {
    Method(Function),
    Property(&'static crate::instance::PropertyDescriptor),
}

type MemberSlot = (usize, usize);

#[derive(Default)]
pub(crate) struct MemberCache {
    entries: bevy::platform::collections::HashMap<MemberSlot, (mlua::LuaString, Member)>,
}

impl MemberCache {
    fn get(&self, slot: MemberSlot) -> Option<Member> {
        self.entries.get(&slot).map(|(_, member)| member.clone())
    }

    fn remember(&mut self, slot: MemberSlot, key: &Value, member: Member) {
        if let Value::String(key) = key {
            self.entries.insert(slot, (key.clone(), member));
        }
    }
}

const SPECIAL_MEMBERS: [&str; 6] = ["Expose", "ExposedUpdate", "Update", "Container", "ExposedChanged", "Closed"];

fn is_special_member(key: &str) -> bool {
    SPECIAL_MEMBERS.contains(&key)
}

fn member_slot(instance: &Instance, key: &Value) -> Option<MemberSlot> {
    let class = instance.class();
    if class.meta.custom.is_some() {
        return None;
    }
    match key {
        Value::String(name) => Some((class as *const ClassDescriptor as usize, name.to_pointer() as usize)),
        _ => None,
    }
}

fn read_property(lua: &Lua, instance: &Instance, property: &'static crate::instance::PropertyDescriptor) -> mlua::Result<Value> {
    if let crate::instance::PropertyKind::Asset(_) = property.kind {
        return match (property.get)(instance) {
            Variant::String(path) if !path.is_empty() => lua.create_userdata(super::asset_api::LuaAssetRef(path)).map(Value::UserData),
            _ => Ok(Value::Nil),
        };
    }
    variant_to_lua(lua, (property.get)(instance))
}

fn script_field(lua: &Lua, script: &Instance, key: &str, value: &Value) -> mlua::Result<bool> {
    match key {
        "Expose" => {
            if !matches!(value, Value::Table(_) | Value::Nil) {
                return Err(Error::runtime("script.Expose must be a table"));
            }
            let runtime = runtime_handle(lua)?;
            super::expose::check_write(lua, script)?;
            let data = super::expose::unwrap(lua, value)?;
            super::expose::assign(lua, &runtime.game, script, &data)?;
            let previous = runtime.script_value(script, super::expose::DATA_FIELD)?;
            let proxy = super::expose::wrap(lua, script, &data)?;
            runtime.set_script_value(lua, script, super::expose::DATA_FIELD, data.clone())?;
            runtime.set_script_value(lua, script, "Expose", proxy)?;
            if !previous.is_nil() {
                let changed = super::expose::changed_paths(&previous, &data)?;
                if !changed.is_empty() && let Some(signal) = script.signals().existing("ExposedChanged") {
                    for path in changed {
                        signal.fire(vec![Variant::String(path)]);
                    }
                }
            }
            Ok(true)
        }
        "Update" | "ExposedChanged" | "ExposedUpdate" | "Closed" => Err(Error::runtime(format!("script.{key} is a signal; connect to it with script.{key}:BindAction(...)"))),
        "Container" => Err(Error::runtime("script.Container is read-only; set Behaviour on an instance instead")),
        _ => Ok(false),
    }
}

fn running_behaviour(lua: &Lua, container: &Instance) -> mlua::Result<Option<Instance>> {
    Ok(runtime_handle(lua)?.attached.lock().get(&container.ptr_id()).map(|entry| entry.copy.clone()))
}

fn index(lua: &Lua, instance: &Instance, key_value: Value) -> mlua::Result<Value> {
    let slot = member_slot(instance, &key_value);
    if let Some(slot) = slot {
        let cached = runtime_handle(lua)?.members.lock().get(slot);
        match cached {
            Some(Member::Method(method)) => return Ok(Value::Function(method)),
            Some(Member::Property(property)) => return read_property(lua, instance, property),
            None => {}
        }
    }
    let key = key_str(instance, &key_value)?;
    let key: &str = &key;
    let runtime = runtime_handle(lua)?;
    let cacheable = slot.filter(|_| !is_special_member(key));
    if let Some(method) = runtime.methods.resolve(instance.class_name(), key) {
        if let Some(slot) = cacheable {
            runtime.members.lock().remember(slot, &key_value, Member::Method(method.clone()));
        }
        return Ok(Value::Function(method.clone()));
    }
    if instance.class().meta.custom.is_some() {
        if let Some(method) = instance.class().superclasses().find_map(|class| runtime.methods.resolve(class.name, &key)) {
            return Ok(Value::Function(method.clone()));
        }
        if let Some(member) = runtime.classes.member(lua, &runtime, instance, &key)? {
            return Ok(member);
        }
    }
    if matches!(key, "Expose" | "ExposedUpdate") && !instance.is_a("BaseScript") && instance.behaviour().is_some()
        && let Some(copy) = running_behaviour(lua, instance)?
    {
        if key == "ExposedUpdate" {
            return lua.create_userdata(LuaSignal(copy.signals().named("ExposedUpdate"))).map(Value::UserData);
        }
        super::expose::check_read(lua, &copy)?;
        return runtime.script_value(&copy, "Expose");
    }
    if matches!(key, "Expose" | "Update" | "Container" | "ExposedChanged" | "ExposedUpdate" | "Closed") && instance.is_a("BaseScript") {
        if key == "Update" {
            return lua.create_userdata(LuaSignal(runtime.update_signal(instance))).map(Value::UserData);
        }
        if key == "ExposedChanged" || key == "ExposedUpdate" || key == "Closed" {
            return lua.create_userdata(LuaSignal(instance.signals().named(&key))).map(Value::UserData);
        }
        if key == "Container" {
            let container = instance.with_state(|state: &crate::instance::classes::ScriptState| state.container.upgrade()).flatten().filter(|container| !container.is_destroyed());
            return container.into_lua(lua);
        }
        super::expose::check_read(lua, instance)?;
        return runtime.script_value(instance, &key);
    }
    if let Some(property) = instance.class().find_property(key) {
        if let Some(slot) = cacheable {
            runtime.members.lock().remember(slot, &key_value, Member::Property(property));
        }
        return read_property(lua, instance, property);
    }
    if let Some(signal) = instance.signals().by_name(&key) {
        return lua.create_userdata(LuaSignal(signal.clone())).map(Value::UserData);
    }
    if instance.class_name() == "NetworkingService"
        && let Some(member) = super::network_api::index_member(lua, &key)?
    {
        return Ok(member);
    }
    if instance.class_name() == "ConnectionService"
        && let Some(member) = super::connection_api::index_member(lua, &key)?
    {
        return Ok(member);
    }
    if instance.class_name() == "RunService"
        && let Some(member) = super::run_api::index_member(lua, &key)?
    {
        return Ok(member);
    }
    if instance.class_name() == "UserInputService"
        && let Some(member) = super::input_api::index_member(lua, &key)?
    {
        return Ok(member);
    }
    if crate::sound::is_source(instance)
        && let Some(member) = super::sound_api::index_member(lua, instance, &key)?
    {
        return Ok(member);
    }
    if crate::video::is_video(instance)
        && let Some(member) = super::video_api::index_member(lua, instance, &key)?
    {
        return Ok(member);
    }
    if instance.class_name() == "UISink"
        && let Some(signal) = crate::gui::input::sink_signal(instance, &key)
    {
        return lua.create_userdata(LuaSignal(signal)).map(Value::UserData);
    }
    if let Some(signal) = super::terrain_api::signal(instance, &key) {
        return lua.create_userdata(LuaSignal(signal)).map(Value::UserData);
    }
    if instance.class_name() == "VoxelService" && key == "Splash" {
        return lua.create_userdata(LuaSignal(crate::physics::splash_signal(instance))).map(Value::UserData);
    }
    if (key == "Touched" || key == "TouchEnded")
        && let Some(signal) = crate::physics::touch_signal(instance, &key)
    {
        return lua.create_userdata(LuaSignal(signal)).map(Value::UserData);
    }
    if instance.class_name() == "SelectionService" && key == "SelectionChanged" {
        return lua.create_userdata(LuaSignal(crate::plugin::selection_changed_signal())).map(Value::UserData);
    }
    if instance.class_name() == "InputSinkDetector"
        && let Some(signal) = crate::detector::signal(instance, &key)
    {
        return lua.create_userdata(LuaSignal(signal)).map(Value::UserData);
    }
    if matches!(instance.class_name(), "GameUI" | "Camera")
        && let Some(member) = super::input_api::view_member(lua, instance.class_name(), &key)?
    {
        return Ok(member);
    }
    if instance.class_name() == "AssetService" && key == "AssetAdded" {
        let signal = runtime.asset_added.clone();
        return lua.create_userdata(LuaSignal(signal)).map(Value::UserData);
    }
    for extension in extensions() {
        if let Some(member) = extension.index(lua, instance, &key)? {
            return Ok(member);
        }
    }
    if let Some(child) = instance.resolve_child(&key) {
        return child.into_lua(lua);
    }
    Err(invalid_member(instance, &key))
}

fn property_value(instance: &Instance, key: &str, value: &Value, inside: bool) -> mlua::Result<(&'static crate::instance::PropertyDescriptor, Variant)> {
    let Some(property) = instance.class().find_property(key) else {
        return Err(invalid_member(instance, key));
    };
    Ok((property, coerce_property(instance, property, value, inside)?))
}

fn coerce_property(instance: &Instance, property: &'static crate::instance::PropertyDescriptor, value: &Value, inside: bool) -> mlua::Result<Variant> {
    if property.read_only && instance.class().meta.custom.is_some() && !inside {
        return Err(Error::runtime(format!("{} is a read-only property of {}", property.name, instance.class_name())));
    }
    if let crate::instance::PropertyKind::Asset(filter) = property.kind {
        let reference = super::asset_api::asset_reference(value)?;
        if let Some(path) = &reference
            && !filter.accepts(path)
        {
            return Err(Error::runtime(format!("{} needs a {} asset, but {path} is not one", property.name, filter.name())));
        }
        return reference.map(Variant::String).unwrap_or(Variant::Nil).coerce(property.kind).map_err(|message| Error::runtime(format!("Unable to assign property {}. {message}", property.name)));
    }
    let variant = lua_to_variant(value);
    if variant == Variant::Nil && !value.is_nil() {
        return Err(Error::runtime(format!(
            "Unable to assign property {}. {} is not a supported value",
            property.name,
            value.type_name()
        )));
    }
    if !instance.is_property_writable(property) && !(inside && property.read_only && property.set.is_some()) {
        return Err(Error::runtime(format!("{} of {} is read-only", property.name, instance.full_name())));
    }
    variant.coerce(property.kind).map_err(|message| Error::runtime(format!("Unable to assign property {}. {message}", property.name)))
}

fn custom_write(lua: &Lua, instance: &Instance, key: &str, value: Value) -> mlua::Result<(&'static crate::instance::PropertyDescriptor, Variant)> {
    let runtime = runtime_handle(lua)?;
    runtime.classes.ensure(lua, &runtime, instance)?;
    if key == "Data" {
        return Err(Error::runtime(format!("Data of {} can't be replaced; change fields of self.Data instead", instance.class_name())));
    }
    if let Some(member) = crate::custom::member(instance.class_name(), key) {
        let kind = match member {
            crate::custom::Member::Method(_) => "method",
            crate::custom::Member::Event(_) => "event",
        };
        return Err(Error::runtime(format!("{key} is {} {kind} of {} and can't be assigned", if kind == "event" { "an" } else { "a" }, instance.class_name())));
    }
    let property = instance.class().find_property(key).ok_or_else(|| invalid_member(instance, key))?;
    let inside = runtime.classes.inside_class(lua, instance);
    if property.read_only && !inside {
        return Err(Error::runtime(format!("{} is a read-only property of {}", property.name, instance.class_name())));
    }
    let value = match (crate::custom::property_range(instance, property.name), value) {
        (Some((low, high)), Value::Number(number)) => Value::Number(number.clamp(low, high)),
        (Some((low, high)), Value::Integer(number)) => Value::Number((number as f64).clamp(low, high)),
        (_, value) => value,
    };
    let value = if inside { value } else { runtime.classes.changing(instance, property.name, value)? };
    property_value(instance, key, &value, inside)
}

fn new_index(lua: &Lua, instance: &Instance, key_value: Value, value: Value) -> mlua::Result<()> {
    let key = key_str(instance, &key_value)?;
    let (property, variant) = if instance.class().meta.custom.is_some() {
        custom_write(lua, instance, &key, value)?
    } else {
        let found = property_value(instance, &key, &value, false)?;
        if let Some(slot) = member_slot(instance, &key_value).filter(|_| !is_special_member(&key)) {
            let runtime = runtime_handle(lua)?;
            if runtime.methods.resolve(instance.class_name(), &key).is_none() {
                runtime.members.lock().remember(slot, &key_value, Member::Property(found.0));
            }
        }
        found
    };
    instance.apply_coerced(property, variant).map_err(to_lua_error)
}

fn bulk_update(lua: &Lua, updates: Table) -> mlua::Result<usize> {
    let mut plan: Vec<(Instance, Vec<(&'static crate::instance::PropertyDescriptor, Variant)>)> = Vec::new();
    for pair in super::unproxy(&updates).pairs::<Value, Value>() {
        let (key, properties) = pair?;
        let instance: Instance = lua.unpack(key).map_err(|_| Error::runtime("BulkUpdate keys must be instances"))?;
        if instance.is_destroyed() {
            return Err(Error::runtime(format!("BulkUpdate: {} has been destroyed", instance.full_name())));
        }
        let Value::Table(properties) = properties else {
            return Err(Error::runtime(format!("BulkUpdate: the value for {} must be a table of property = value", instance.full_name())));
        };
        let mut changes = Vec::new();
        let mut parent = None;
        for pair in super::unproxy(&properties).pairs::<Value, Value>() {
            let (name, value) = pair?;
            let name = key_str(&instance, &name)?;
            let change = if instance.class().meta.custom.is_some() { custom_write(lua, &instance, &name, value) } else { property_value(&instance, &name, &value, false) }
                .map_err(|error| Error::runtime(format!("BulkUpdate: {}", super::scheduler::error_message(&error))))?;
            if change.0.name == "Parent" {
                parent = Some(change);
            } else {
                changes.push(change);
            }
        }
        changes.extend(parent);
        plan.push((instance, changes));
    }
    let mut count = 0;
    for (instance, changes) in plan {
        for (property, value) in changes {
            instance.apply_coerced(property, value).map_err(|error| Error::runtime(format!("BulkUpdate: {error}")))?;
            count += 1;
        }
    }
    Ok(count)
}

fn method<A, R, F>(lua: &Lua, function: F) -> mlua::Result<Function>
where
    A: mlua::FromLuaMulti,
    R: mlua::IntoLuaMulti,
    F: Fn(&Lua, A) -> mlua::Result<R> + Send + 'static,
{
    lua.create_function(function)
}

fn base_instance_methods(lua: &Lua, wrap_yielding: &Function) -> mlua::Result<Vec<(&'static str, Function)>> {
    Ok(vec![
        (
            "FindFirstChild",
            method(lua, |_, (this, name, recursive): (Instance, String, Option<bool>)| {
                Ok(if recursive.unwrap_or(false) { this.find_first_child(&name, true) } else { this.resolve_child(&name) })
            })?,
        ),
        (
            "FindFirstChildOfClass",
            method(lua, |_, (this, class): (Instance, String)| Ok(this.find_first_child_of_class(&class)))?,
        ),
        (
            "FindFirstChildWhichIsA",
            method(lua, |_, (this, class, recursive): (Instance, String, Option<bool>)| {
                Ok(this.find_first_child_which_is_a(&class, recursive.unwrap_or(false)))
            })?,
        ),
        (
            "FindFirstAncestor",
            method(lua, |_, (this, name): (Instance, String)| Ok(this.find_first_ancestor(&name)))?,
        ),
        (
            "FindFirstAncestorOfClass",
            method(lua, |_, (this, class): (Instance, String)| Ok(this.find_first_ancestor_of_class(&class)))?,
        ),
        (
            "FindFirstAncestorWhichIsA",
            method(lua, |_, (this, class): (Instance, String)| Ok(this.find_first_ancestor_which_is_a(&class)))?,
        ),
        ("GetChildren", method(lua, |_, this: Instance| Ok(this.children()))?),
        (
            "SetAttribute",
            method(lua, |_, (this, name, value): (Instance, String, Value)| {
                this.set_attribute(&name, lua_to_variant(&value)).map_err(|error| Error::runtime(error.to_string()))
            })?,
        ),
        (
            "GetAttribute",
            method(lua, |lua, (this, name): (Instance, String)| match this.attribute(&name) {
                Some(value) => variant_to_lua(lua, value),
                None => Ok(Value::Nil),
            })?,
        ),
        (
            "GetAttributes",
            method(lua, |lua, this: Instance| {
                let table = lua.create_table()?;
                for (name, value) in this.attributes() {
                    table.set(name, variant_to_lua(lua, value)?)?;
                }
                Ok(table)
            })?,
        ),
        (
            "AddTag",
            method(lua, |_, (this, tag): (Instance, String)| this.add_tag(&tag).map(|_| ()).map_err(|error| Error::runtime(error.to_string())))?,
        ),
        ("RemoveTag", method(lua, |_, (this, tag): (Instance, String)| Ok(this.remove_tag(&tag)))?),
        ("HasTag", method(lua, |_, (this, tag): (Instance, String)| Ok(this.has_tag(&tag)))?),
        ("GetTags", method(lua, |_, this: Instance| Ok(this.tags()))?),
        (
            "GetAttributeChangedSignal",
            method(lua, |_, (this, name): (Instance, String)| {
                crate::instance::validate_attribute_name(&name).map_err(|error| Error::runtime(error.to_string()))?;
                Ok(LuaSignal(this.attribute_changed_signal(&name)))
            })?,
        ),
        ("GetDescendants", method(lua, |_, this: Instance| Ok(this.descendants()))?),
        (
            "GetPropertyChangedSignal",
            method(lua, |lua, (this, name): (Instance, String)| {
                if this.class_name() == "Camera" && name == "ViewportSize" {
                    return Ok(LuaSignal(runtime_handle(lua)?.input.viewport_changed.clone()));
                }
                let property = this.class().find_property(&name).ok_or_else(|| invalid_member(&this, &name))?;
                Ok(LuaSignal(this.signals().property(property.name)))
            })?,
        ),
        ("IsA", method(lua, |_, (this, class): (Instance, String)| Ok(this.is_a(&class)))?),
        ("Implements", method(lua, |_, (this, name): (Instance, String)| Ok(this.implements(&name)))?),
        (
            "IsAncestorOf",
            method(lua, |_, (this, other): (Instance, Instance)| Ok(this.is_ancestor_of(&other)))?,
        ),
        (
            "IsDescendantOf",
            method(lua, |_, (this, other): (Instance, Instance)| Ok(this.is_descendant_of(&other)))?,
        ),
        ("GetFullName", method(lua, |_, this: Instance| Ok(this.full_name()))?),
        ("Destroy", method(lua, |_, this: Instance| this.destroy().map_err(to_lua_error))?),
        (
            "Clone",
            method(lua, |lua, this: Instance| {
                if crate::custom::generation() > 0
                    && let Some(internal) = std::iter::once(this.clone()).chain(this.descendants()).find(|instance| instance.class().meta.custom.is_some_and(|shape| shape.internal))
                    && !runtime_handle(lua)?.classes.inside_unit(lua)
                {
                    return Err(Error::runtime(format!("{} can only be created by class code, so only a class's unit can Clone it", internal.class_name())));
                }
                let copy = this.clone_instance().map_err(to_lua_error)?;
                crate::gc::note(&copy, copy.subtree_size(crate::gc::WEIGHT_LIMIT), crate::gc::Reason::Cloned);
                if crate::custom::generation() > 0 {
                    let runtime = runtime_handle(lua)?;
                    runtime.classes.ensure_tree(lua, &runtime, &copy)?;
                }
                Ok(copy)
            })?,
        ),
        (
            "ClearAllChildren",
            method(lua, |_, this: Instance| {
                this.clear_all_children();
                Ok(())
            })?,
        ),
        (
            "GetPropertyNames",
            method(lua, |_, this: Instance| {
                Ok(this.class().all_properties().iter().map(|property| property.name).collect::<Vec<_>>())
            })?,
        ),
        ("WaitForChild", wrap_yielding.call::<Function>(lua.create_function(wait_for_child)?)?),
    ])
}

fn data_model_methods(lua: &Lua) -> mlua::Result<Vec<(&'static str, Function)>> {
    let mut methods = super::threads::data_model_methods(lua)?;
    methods.extend(vec![
        (
            "OpenWindow",
            method(lua, |_, _: Instance| {
                crate::render::display::request_open_window();
                Ok(())
            })?,
        ),
        ("BulkUpdate", method(lua, |lua, (_, updates): (Instance, Table)| bulk_update(lua, updates))?),
        (
            "GetService",
            method(lua, |_, (this, name): (Instance, String)| {
                game::get_service(&this, &name)
                    .ok_or_else(|| Error::runtime(format!("'{name}' is not a valid Service name")))
            })?,
        ),
        (
            "FindService",
            method(lua, |_, (this, name): (Instance, String)| Ok(game::get_service(&this, &name)))?,
        ),
        ("BindToClose", lua.create_function(super::run_api::bind_to_close)?),
    ]);
    Ok(methods)
}

fn file_storage_methods(lua: &Lua, wrap_yielding: &Function) -> mlua::Result<Vec<(&'static str, Function)>> {
    let load = lua.create_function(|lua, (thread, this, name): (Thread, Instance, String)| {
        let Some((vfs, entry)) = crate::vfs::lookup(&this, &name) else {
            return Ok((true, None));
        };
        let remote = runtime_handle(lua)?.scheduler.remote();
        crate::tasks::spawn_blocking(move || {
            let args = match vfs.materialize(&entry) {
                Ok(instance) => {
                    crate::gc::note(&instance, instance.subtree_size(crate::gc::WEIGHT_LIMIT), crate::gc::Reason::FileStorage);
                    ResumeArgs::success(ResumeArgs::Variants(vec![Variant::Instance(Some(instance))]))
                }
                Err(error) => ResumeArgs::Failure(format!("Could not load {}: {error}", entry.path)),
            };
            remote.resume(thread, args);
        });
        Ok((false, None::<Instance>))
    })?;
    let load = wrap_yielding.call::<Function>(load)?;
    Ok(vec![
        ("LoadAsync", load.clone()),
        ("WaitForChild", load),
        (
            "GetEntryNames",
            method(lua, |_, this: Instance| {
                Ok(crate::vfs::storage_location(&this)
                    .map(|(vfs, directory)| vfs.children(&directory).into_iter().map(|entry| entry.name).collect::<Vec<_>>())
                    .unwrap_or_default())
            })?,
        ),
    ])
}

fn scene_methods(lua: &Lua, wrap_yielding: &Function) -> mlua::Result<Vec<(&'static str, Function)>> {
    Ok(vec![
        (
            "GetScenes",
            method(lua, |lua, _: Instance| Ok(runtime_handle(lua)?.scenes.catalog()))?,
        ),
        (
            "GetCurrentScene",
            method(lua, |lua, _: Instance| Ok(runtime_handle(lua)?.scenes.current_scene()))?,
        ),
        (
            "SwitchSceneAsync",
            wrap_yielding.call::<Function>(lua.create_function(
                |lua, (_thread, _this, scene): (Thread, Instance, String)| {
                    runtime_handle(lua)?.scenes.request_switch(&scene).map_err(Error::runtime)?;
                    Ok(false)
                },
            )?)?,
        ),
        (
            "SetSceneSwitchGUI",
            method(lua, |lua, (_, gui): (Instance, Option<Instance>)| {
                if let Some(gui) = &gui
                    && gui.class_name() != "ScreenGui"
                {
                    return Err(mlua::Error::runtime(format!("SetSceneSwitchGUI expects a ScreenGui, got {}", gui.class_name())));
                }
                runtime_handle(lua)?.scenes.set_transition_gui(gui);
                Ok(())
            })?,
        ),
        (
            "GetSceneSwitchGUI",
            method(lua, |lua, _: Instance| Ok(runtime_handle(lua)?.scenes.transition_gui()))?,
        ),
    ])
}

fn game_ui_methods(lua: &Lua) -> mlua::Result<Vec<(&'static str, Function)>> {
    Ok(vec![
        (
            "GetViewportSize",
            method(lua, |_, _: Instance| Ok(crate::datatypes::Vector2::from_vec2(crate::input::snapshot().viewport_size)))?,
        ),
        (
            "GetGuiObjectsAtPosition",
            method(lua, |_, (_, x, y): (Instance, f32, f32)| Ok(crate::gui::input::objects_at(bevy::math::Vec2::new(x, y))))?,
        ),
        ("GetFocusedSink", method(lua, |_, _: Instance| Ok(crate::gui::input::focused_sink()))?),
        (
            "GetGuiObjectsInArea",
            super::world_api::area_query(lua, |(_, center, size, rotation): (Instance, crate::datatypes::Vector2, crate::datatypes::Vector2, Option<f32>)| {
                Ok(crate::render::queries::QueryKind::Gui { center: center.to_vec2(), size: size.to_vec2(), rotation: rotation.unwrap_or(0.0) })
            })?,
        ),
    ])
}

fn sink(instance: &Instance) -> mlua::Result<()> {
    if instance.class_name() == "UISink" { Ok(()) } else { Err(Error::runtime(format!("{} is not a UISink", instance.class_name()))) }
}

fn ui_sink_methods(lua: &Lua) -> mlua::Result<Vec<(&'static str, Function)>> {
    Ok(vec![
        (
            "CaptureFocus",
            method(lua, |_, this: Instance| {
                sink(&this)?;
                crate::gui::input::request_focus(&this, true);
                Ok(())
            })?,
        ),
        (
            "ReleaseFocus",
            method(lua, |_, this: Instance| {
                sink(&this)?;
                crate::gui::input::request_focus(&this, false);
                Ok(())
            })?,
        ),
        (
            "IsFocused",
            method(lua, |_, this: Instance| {
                sink(&this)?;
                Ok(crate::gui::input::focused_sink().as_ref() == Some(&this))
            })?,
        ),
        (
            "GetGuiObject",
            method(lua, |_, this: Instance| {
                sink(&this)?;
                Ok(this.parent().filter(crate::instance::gui::is_gui_object))
            })?,
        ),
    ])
}

fn wait_for_child(
    lua: &Lua,
    (thread, this, name, timeout): (Thread, Instance, String, Option<f64>),
) -> mlua::Result<(bool, Option<Instance>)> {
    if let Some(child) = this.resolve_child(&name) {
        return Ok((true, Some(child)));
    }
    let runtime = runtime_handle(lua)?;
    let scheduler = runtime.scheduler.clone();
    let guard = Arc::new(AtomicBool::new(false));
    let bindings: Arc<Mutex<Vec<Binding>>> = Arc::new(Mutex::new(Vec::new()));
    let release = {
        let bindings = bindings.clone();
        move || {
            for binding in bindings.lock().drain(..) {
                binding.destroy();
            }
        }
    };
    let check: Arc<dyn Fn(&[Variant]) + Send + Sync> = {
        let scheduler = scheduler.clone();
        let guard = guard.clone();
        let thread = super::scheduler::Owned::new(thread.clone(), scheduler.clone());
        let name = name.clone();
        let release = release.clone();
        Arc::new(move |args: &[Variant]| {
            let Some(Variant::Instance(Some(child))) = args.first() else {
                return;
            };
            if guard.load(Ordering::SeqCst) || child.name() != name {
                return;
            }
            let resume = ResumeArgs::success(ResumeArgs::Variants(vec![Variant::Instance(Some(child.clone()))]));
            scheduler.queue(Pending::resume(thread.get().clone(), resume).guarded(guard.clone()));
            release();
        })
    };
    {
        let on_added = check.clone();
        let on_renamed = check.clone();
        let added = this.signals().child_added.bind_native(None, move |args: &[Variant]| on_added(args));
        let renamed = this.signals().child_renamed.bind_native(None, move |args: &[Variant]| on_renamed(args));
        bindings.lock().extend([added, renamed]);
    }
    if let Some(child) = this.find_first_child(&name, false) {
        release();
        return Ok((true, Some(child)));
    }
    match timeout {
        Some(seconds) => {
            let resume = ResumeArgs::success(ResumeArgs::Callback(Box::new(move |_| {
                release();
                Ok(MultiValue::from_vec(vec![Value::Nil]))
            })));
            scheduler.schedule(after(seconds), Pending::resume(thread, resume).guarded(guard));
        }
        None => {
            let output = runtime.output.clone();
            let description = format!("{}:WaitForChild(\"{name}\")", this.full_name());
            scheduler.schedule_callback(after(INFINITE_YIELD_WARNING_SECONDS), move |_| {
                if !guard.load(Ordering::SeqCst) {
                    output.warn(format!("Infinite yield possible on '{description}'"));
                }
            });
        }
    }
    Ok((false, None))
}

const MEMORY_METHODS: [&str; 12] = [
    "GetTable",
    "HasTable",
    "GetTableNames",
    "SetTable",
    "ClearTable",
    "RemoveTable",
    "CloneTable",
    "GetCount",
    "Increment",
    "Update",
    "IsStorable",
    "GetMemoryUsage",
];

fn memory_methods(table: &Table) -> mlua::Result<Vec<(&'static str, Function)>> {
    MEMORY_METHODS.iter().map(|name| Ok((*name, table.get::<Function>(*name)?))).collect()
}

pub fn build_method_table(lua: &Lua, wrap_yielding: &Function, memory: &Table) -> mlua::Result<MethodTable<Function>> {
    let registry = class_registry();
    let extensions = extensions();
    let mut declared: HashMap<&'static str, Vec<(&'static str, Function)>> = HashMap::new();
    for class in registry.all() {
        let mut methods = match class.name {
            "BaseInstance" => {
                let mut methods = base_instance_methods(lua, wrap_yielding)?;
                let (get, set) = super::expose::accessor_methods(lua)?;
                methods.push(("Get", get));
                methods.push(("Set", set));
                methods.push(("SendUpdate", super::expose::send_update_method(lua)?));
                methods
            }
            "BaseScript" => super::expose::script_methods(lua)?,
            "DataModel" => data_model_methods(lua)?,
            "PopupService" => super::popup_api::popup_methods(lua)?,
            "MessagingService" => super::messaging_api::messaging_methods(lua, wrap_yielding)?,
            "GameUI" => game_ui_methods(lua)?,
            "UISink" => ui_sink_methods(lua)?,
            "SelectionService" => crate::plugin::selection_methods(lua)?,
            "SceneService" => scene_methods(lua, wrap_yielding)?,
            "FileStorage" | "FileDirectory" => file_storage_methods(lua, wrap_yielding)?,
            "RenderedStorage" => super::preload_api::rendered_storage_methods(lua, wrap_yielding)?,
            "AssetService" => super::asset_api::asset_methods(lua, wrap_yielding)?,
            "RunService" => super::run_api::run_service_methods(lua)?,
            "NetworkingService" => super::network_api::networking_methods(lua)?,
            "ConnectionService" => super::connection_api::service_methods(lua, wrap_yielding)?,
            "EnvironmentService" => super::environment_api::environment_methods(lua, wrap_yielding)?,
            "BasePart" => super::world_api::base_part_methods(lua)?,
            "MemoryService" => {
                let mut methods = memory_methods(memory)?;
                methods.extend(super::sar_api::memory_methods(lua)?);
                methods
            }
            "SarService" => super::sar_api::service_methods(lua, wrap_yielding)?,
            "Workspace" => super::world_api::workspace_methods(lua)?,
            "UserInputService" => super::input_api::input_methods(lua)?,
            "Camera" => super::input_api::camera_methods(lua)?,
            "Sound" | "SoundEmitter" => super::sound_api::sound_methods(lua)?,
            "WiredSound" => super::sound_api::wired_sound_methods(lua)?,
            "VideoFrame" => super::video_api::video_methods(lua)?,
            "SoundService" => super::sound_api::sound_service_methods(lua)?,
            "Material" | "Shadable" | "EffectMedium" | "EffectMedium2D" | "ShaderEffect" => super::shader_api::parameter_methods(lua)?,
            "DebrisService" => super::debris_api::debris_methods(lua)?,
            "HttpService" => super::http_api::http_methods(lua)?,
            "CollectionService" => collection_methods(lua)?,
            "BuildService" => super::build_api::build_methods(lua, wrap_yielding)?,
            "VoxelService" => super::voxel_api::service_methods(lua, wrap_yielding)?,
            "EditableMesh" => super::editable_api::editable_mesh_methods(lua)?,
            "MeshPart" => super::editable_api::mesh_part_methods(lua, wrap_yielding)?,
            "EditableImage" => super::editable_api::editable_image_methods(lua)?,
            "ImageLabel" => super::editable_api::image_label_methods(lua, wrap_yielding)?,
            "TextLabel" => super::editable_api::text_label_methods(lua)?,
            "VoxelChunk" => super::voxel_api::chunk_methods(lua, wrap_yielding)?,
            "VoxelGraph" => super::voxel_api::graph_methods(lua, wrap_yielding)?,
            "TerrainGenerator" => super::terrain_api::generator_methods(lua, wrap_yielding)?,
            "PhysicsService" => super::physics_api::physics_methods(lua)?,
            "DataStoreService" => super::datastore_api::datastore_methods(lua, wrap_yielding)?,
            "TimeOfDay" => super::world_api::time_of_day_methods(lua)?,
            "ReflectionProbe" => super::light_effects_api::reflection_probe_methods(lua)?,
            "Model" => super::world_api::model_methods(lua)?,
            "NaniteGroup" => super::nanite_api::nanite_methods(lua)?,
            "OverlapBox" => super::overlap_api::overlap_box_methods(lua)?,
            "LayerInstance" => super::overlap_api::layer_methods(lua)?,
            "Trail" => super::trail_api::trail_methods(lua)?,
            "Animator" => super::animation_api::animator_methods(lua, wrap_yielding)?,
            _ => Vec::new(),
        };
        for extension in &extensions {
            methods.extend(extension.lua_methods(lua, class)?);
        }
        declared.insert(class.name, methods);
    }
    Ok(registry.method_table(|class: &'static ClassDescriptor| declared.get(class.name).cloned().unwrap_or_default()))
}

pub fn create_instance_library(lua: &Lua) -> mlua::Result<Table> {
    let library = lua.create_table()?;
    library.set(
        "new",
        lua.create_function(|lua, (class_name, parent): (String, Option<Instance>)| {
            let internal = class_registry().get(&class_name).filter(|class| class.meta.custom.is_some_and(|shape| shape.internal && shape.service.is_none()));
            let instance = match internal {
                Some(class) if runtime_handle(lua)?.classes.inside_unit(lua) => Instance::new_of(class),
                _ => Instance::new(&class_name).map_err(to_lua_error)?,
            };
            if instance.class().meta.custom.is_some() {
                let runtime = runtime_handle(lua)?;
                runtime.classes.ensure(lua, &runtime, &instance)?;
            }
            match parent {
                Some(parent) => instance.set_parent(Some(&parent)).map_err(to_lua_error)?,
                None => crate::gc::note(&instance, 1, crate::gc::Reason::Created),
            }
            Ok(instance)
        })?,
    )?;
    Ok(library)
}

crate::luau_types!(crate::typedefs::TypeSection::Declarations, 0, r#"
export type Instance = BaseInstance
"#);

crate::luau_types!(crate::typedefs::TypeSection::ClassMembers("BaseInstance"), 0, r#"
Destroying: GameBindableInput<()>
ChildAdded: GameBindableInput<Instance>
ChildRemoved: GameBindableInput<Instance>
Changed: GameBindableInput<string>
AttributeChanged: GameBindableInput<string>
function SetAttribute(self, name: string, value: (boolean | number | string | Vector3 | Color3 | CFrame)?): ()
function GetAttribute(self, name: string): (boolean | number | string | Vector3 | Color3 | CFrame)?
function GetAttributes(self): { [string]: boolean | number | string | Vector3 | Color3 | CFrame }
function GetAttributeChangedSignal(self, name: string): GameBindableInput<()>
function Get(self, ...: any): ...any
function Set(self, ...: any): ...any
function SendUpdate(self, ...: any): ()
Expose: { [any]: any }
ExposedUpdate: GameBindableInput<...any>
function AddTag(self, tag: string): ()
function RemoveTag(self, tag: string): boolean
function HasTag(self, tag: string): boolean
function GetTags(self): { string }
function GetPropertyChangedSignal(self, property: string): GameBindableInput<()>
function FindFirstChild(self, name: string, recursive: boolean?): Instance?
function FindFirstChildOfClass(self, className: ClassName): Instance?
function FindFirstChildWhichIsA(self, className: ClassName, recursive: boolean?): Instance?
function FindFirstAncestor(self, name: string): Instance?
function FindFirstAncestorOfClass(self, className: ClassName): Instance?
function FindFirstAncestorWhichIsA(self, className: ClassName): Instance?
function WaitForChild(self, name: string, timeout: number?): Instance?
function GetChildren(self): { Instance }
function GetDescendants(self): { Instance }
function GetPropertyNames(self): { string }
function IsA(self, className: ClassName): boolean
function Implements(self, traitName: string): boolean
function IsAncestorOf(self, descendant: Instance): boolean
function IsDescendantOf(self, ancestor: Instance): boolean
function GetFullName(self): string
function Clone(self): Instance
function Destroy(self): ()
function ClearAllChildren(self): ()
"#);

crate::luau_types!(crate::typedefs::TypeSection::ClassMembers("DataModel"), 0, r#"
function FindService(self, className: string): Instance?
function OpenWindow(self): ()
function BulkUpdate(self, updates: { [Instance]: { [string]: any } }): number
"#);

crate::luau_types!(crate::typedefs::TypeSection::ClassMembers("GameUI"), 0, r#"
ViewportSizeChanged: GameBindableInput<Vector2>
WindowFocused: GameBindableInput<()>
WindowFocusReleased: GameBindableInput<()>
function GetViewportSize(self): Vector2
function GetGuiObjectsAtPosition(self, x: number, y: number): { Instance }
function GetFocusedSink(self): UISink?
function GetGuiObjectsInArea(self, center: Vector2, size: Vector2, rotation: number?): { GuiObject }
"#);

crate::luau_types!(crate::typedefs::TypeSection::ClassMembers("InputSinkDetector"), 0, r#"
InputBegan: GameBindableInput<InputObject>
InputEnded: GameBindableInput<InputObject>
MouseHoverEnter: GameBindableInput<()>
MouseHoverLeave: GameBindableInput<()>
DragBegan: GameBindableInput<Vector3>
Dragged: GameBindableInput<Vector3>
DragEnded: GameBindableInput<Vector3>
"#);

crate::luau_types!(crate::typedefs::TypeSection::ClassMembers("UISink"), 0, r#"
MouseEnter: GameBindableInput<number, number>
MouseLeave: GameBindableInput<number, number>
MouseMoved: GameBindableInput<number, number>
MouseButton1Down: GameBindableInput<number, number>
MouseButton1Up: GameBindableInput<number, number>
MouseButton1Click: GameBindableInput<()>
MouseButton2Down: GameBindableInput<number, number>
MouseButton2Up: GameBindableInput<number, number>
MouseButton2Click: GameBindableInput<()>
MouseButton3Down: GameBindableInput<number, number>
MouseButton3Up: GameBindableInput<number, number>
Activated: GameBindableInput<()>
MouseWheelForward: GameBindableInput<number, number>
MouseWheelBackward: GameBindableInput<number, number>
Focused: GameBindableInput<()>
FocusLost: GameBindableInput<boolean>
KeyInput: GameBindableInput<InputObject>
TextInput: GameBindableInput<string>
DragBegan: GameBindableInput<number, number>
Dragged: GameBindableInput<Vector2, number, number>
DragEnded: GameBindableInput<Vector2, number, number>
function CaptureFocus(self): ()
function ReleaseFocus(self): ()
function IsFocused(self): boolean
function GetGuiObject(self): GuiObject?
"#);

crate::luau_types!(crate::typedefs::TypeSection::ClassMembers("SceneService"), 0, r#"
function GetScenes(self): { string }
function GetCurrentScene(self): string?
function SwitchSceneAsync(self, scene: string): ()
function SetSceneSwitchGUI(self, gui: ScreenGui?): ()
function GetSceneSwitchGUI(self): ScreenGui?
"#);

crate::luau_types!(crate::typedefs::TypeSection::ClassMembers("FileStorage"), 0, r#"
function LoadAsync(self, name: string): Instance?
function GetEntryNames(self): { string }
"#);

crate::luau_types!(crate::typedefs::TypeSection::ClassMembers("FileDirectory"), 0, r#"
function LoadAsync(self, name: string): Instance?
function GetEntryNames(self): { string }
"#);

fn game_root(instance: &Instance) -> mlua::Result<Instance> {
    let root = instance.root();
    if root.is_data_model() { Ok(root) } else { Err(Error::runtime("CollectionService is not in a game")) }
}

fn collection_methods(lua: &Lua) -> mlua::Result<Vec<(&'static str, Function)>> {
    use crate::instance::collection;
    Ok(vec![
        (
            "AddTag",
            method(lua, |_, (_, target, tag): (Instance, Instance, String)| target.add_tag(&tag).map(|_| ()).map_err(|error| Error::runtime(error.to_string())))?,
        ),
        ("RemoveTag", method(lua, |_, (_, target, tag): (Instance, Instance, String)| Ok(target.remove_tag(&tag)))?),
        ("HasTag", method(lua, |_, (_, target, tag): (Instance, Instance, String)| Ok(target.has_tag(&tag)))?),
        ("GetTags", method(lua, |_, (_, target): (Instance, Instance)| Ok(target.tags()))?),
        ("GetTagged", method(lua, |_, (this, tag): (Instance, String)| Ok(collection::tagged_in(&game_root(&this)?, &tag)))?),
        ("GetAllTags", method(lua, |_, this: Instance| Ok(collection::all_tags(&game_root(&this)?)))?),
        (
            "GetInstanceAddedSignal",
            method(lua, |_, (this, tag): (Instance, String)| {
                collection::validate_tag(&tag).map_err(|error| Error::runtime(error.to_string()))?;
                Ok(LuaSignal(collection::added_signal(&game_root(&this)?, &tag)))
            })?,
        ),
        (
            "GetInstanceRemovedSignal",
            method(lua, |_, (this, tag): (Instance, String)| {
                collection::validate_tag(&tag).map_err(|error| Error::runtime(error.to_string()))?;
                Ok(LuaSignal(collection::removed_signal(&game_root(&this)?, &tag)))
            })?,
        ),
    ])
}

crate::luau_types!(crate::typedefs::TypeSection::ClassMembers("CollectionService"), 0, r#"
function AddTag(self, instance: Instance, tag: string): ()
function RemoveTag(self, instance: Instance, tag: string): boolean
function HasTag(self, instance: Instance, tag: string): boolean
function GetTags(self, instance: Instance): { string }
function GetTagged(self, tag: string): { Instance }
function GetAllTags(self): { string }
function GetInstanceAddedSignal(self, tag: string): GameBindableInput<Instance>
function GetInstanceRemovedSignal(self, tag: string): GameBindableInput<Instance>
"#);
