use mlua::{Function, Lua, Table, Thread, Value};

use super::runtime_handle;
use super::signal_api::LuaSignal;
use crate::signal::GameBindableInput;

pub(crate) fn create(lua: &Lua, wrap_yielding: &Function, declared: GameBindableInput) -> mlua::Result<Table> {
    let library = lua.create_table()?;
    let init = lua.create_function(|lua, (thread, name): (Thread, String)| {
        let runtime = runtime_handle(lua)?;
        runtime.classes.init_global(lua, &runtime, thread, &name)
    })?;
    library.raw_set("Init", wrap_yielding.call::<Function>(init)?)?;
    library.raw_set("Declare", lua.create_function(|lua, (name, value): (String, Value)| runtime_handle(lua)?.classes.declare_global(lua, &name, value))?)?;
    library.raw_set("Remove", lua.create_function(|lua, name: String| runtime_handle(lua)?.classes.remove_global(lua, &name))?)?;
    library.raw_set("Has", lua.create_function(|lua, name: String| Ok(runtime_handle(lua)?.classes.has_global(&name)))?)?;
    library.raw_set("Get", lua.create_function(|lua, name: String| runtime_handle(lua)?.classes.global_value(lua, &name))?)?;
    library.raw_set("GetNames", lua.create_function(|lua, ()| Ok(runtime_handle(lua)?.classes.global_names()))?)?;
    library.raw_set("Declared", lua.create_userdata(LuaSignal(declared))?)?;
    library.set_readonly(true);
    Ok(library)
}

crate::luau_types!(crate::typedefs::TypeSection::Globals, 35, r#"
export type GlobalsLibrary = {
	Init: (name: string) -> any,
	Declare: (name: string, value: any) -> (),
	Remove: (name: string) -> boolean,
	Has: (name: string) -> boolean,
	Get: (name: string) -> any,
	GetNames: () -> { string },
	Declared: GameBindableInput<string>,
}
declare Globals: GlobalsLibrary
"#);
