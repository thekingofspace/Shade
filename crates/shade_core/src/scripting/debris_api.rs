use mlua::{FromLua, Function, Lua, MetaMethod, Table, UserData, UserDataFields, UserDataMethods, Value};
use parking_lot::Mutex;

use super::runtime_handle;
use super::scheduler::{ResumeArgs, Target};
use super::signal_api::LuaBinding;
use crate::instance::Instance;

fn instance_of(value: &Value, lua: &Lua) -> Option<Instance> {
    Instance::from_lua(value.clone(), lua).ok()
}

fn check(lua: &Lua, value: &Value) -> mlua::Result<()> {
    let accepted = match value {
        Value::Thread(_) => true,
        Value::UserData(userdata) => userdata.is::<LuaBinding>() || instance_of(value, lua).is_some(),
        _ => false,
    };
    if accepted {
        Ok(())
    } else {
        Err(mlua::Error::runtime(format!("DebrisService accepts an Instance, GameBinding or thread, got {}", value.type_name())))
    }
}

fn same(lua: &Lua, a: &Value, b: &Value) -> bool {
    match (instance_of(a, lua), instance_of(b, lua)) {
        (Some(a), Some(b)) => a == b,
        _ => a == b,
    }
}

fn collect_item(lua: &Lua, value: &Value) {
    let result = match value {
        Value::Thread(thread) => runtime_handle(lua).and_then(|runtime| runtime.scheduler.cancel(lua, thread)),
        Value::UserData(userdata) => {
            if let Ok(binding) = userdata.borrow::<LuaBinding>() {
                binding.0.destroy();
                Ok(())
            } else if let Some(instance) = instance_of(value, lua) {
                if instance.is_destroyed() { Ok(()) } else { instance.destroy().map_err(|error| mlua::Error::runtime(error.to_string())) }
            } else {
                Ok(())
            }
        }
        _ => Ok(()),
    };
    if let Err(error) = result
        && let Ok(runtime) = runtime_handle(lua)
    {
        runtime.output.warn(format!("DebrisService could not clean up an item: {}", super::scheduler::error_message(&error)));
    }
}

pub struct DebrisCollection {
    items: Mutex<Vec<Value>>,
}

impl UserData for DebrisCollection {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field(MetaMethod::Type, "DebrisCollection");
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("Add", |lua, this, item: Value| {
            check(lua, &item)?;
            let mut items = this.items.lock();
            if !items.iter().any(|existing| same(lua, existing, &item)) {
                items.push(item.clone());
            }
            Ok(item)
        });
        methods.add_method("Remove", |lua, this, item: Value| {
            let mut items = this.items.lock();
            let before = items.len();
            items.retain(|existing| !same(lua, existing, &item));
            Ok(items.len() != before)
        });
        methods.add_method("Collect", |lua, this, ()| {
            let items = std::mem::take(&mut *this.items.lock());
            for item in &items {
                collect_item(lua, item);
            }
            Ok(())
        });
        methods.add_meta_method(MetaMethod::Len, |_, this, ()| Ok(this.items.lock().len()));
        methods.add_meta_method(MetaMethod::ToString, |_, _, ()| Ok("DebrisCollection"));
    }
}

pub fn debris_methods(lua: &Lua) -> mlua::Result<Vec<(&'static str, Function)>> {
    Ok(vec![
        (
            "NewCollection",
            lua.create_function(|lua, (_, items): (Instance, Option<Table>)| {
                let mut collected: Vec<Value> = Vec::new();
                if let Some(items) = items {
                    for item in items.sequence_values::<Value>() {
                        let item = item?;
                        check(lua, &item)?;
                        if !collected.iter().any(|existing| same(lua, existing, &item)) {
                            collected.push(item);
                        }
                    }
                }
                Ok(DebrisCollection { items: Mutex::new(collected) })
            })?,
        ),
        (
            "Decay",
            lua.create_function(|lua, (_, item, seconds): (Instance, Value, f64)| {
                check(lua, &item)?;
                let seconds = if seconds.is_finite() { seconds.max(0.0) } else { 0.0 };
                let cleanup = lua.create_function(move |lua, ()| {
                    collect_item(lua, &item);
                    Ok(())
                })?;
                runtime_handle(lua)?.scheduler.delay(lua, seconds, Target::Function(cleanup), ResumeArgs::None)?;
                Ok(())
            })?,
        ),
    ])
}

crate::luau_types!(
    crate::typedefs::TypeSection::Declarations,
    30,
    r#"
export type DebrisItem = Instance | GameBinding | thread
export type DebrisCollection = {
	Add: <T>(self: DebrisCollection, item: T) -> T,
	Remove: (self: DebrisCollection, item: DebrisItem) -> boolean,
	Collect: (self: DebrisCollection) -> (),
}
"#
);

crate::luau_types!(
    crate::typedefs::TypeSection::ClassMembers("DebrisService"),
    0,
    r#"
function NewCollection(self, items: { DebrisItem }?): DebrisCollection
function Decay(self, item: DebrisItem, seconds: number): ()
"#
);
