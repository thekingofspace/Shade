use mlua::{Function, Lua};

use super::instance_api::to_lua_error;
use crate::instance::light_effects::{ReflectionProbe, request_refresh};
use crate::instance::{ClassHandle, Instance, InstanceError};

pub fn reflection_probe_methods(lua: &Lua) -> mlua::Result<Vec<(&'static str, Function)>> {
    Ok(vec![(
        "Refresh",
        lua.create_function(|_, this: Instance| {
            let probe = ReflectionProbe::cast(&this).ok_or_else(|| to_lua_error(InstanceError::InvalidValue(format!("{} is not a ReflectionProbe", this.class_name()))))?;
            request_refresh(probe.instance());
            Ok(())
        })?,
    )])
}

crate::luau_types!(crate::typedefs::TypeSection::ClassMembers("ReflectionProbe"), 0, r#"
function Refresh(self): ()
"#);
