use mlua::{Function, Lua};

use crate::instance::Instance;

pub fn trail_methods(lua: &Lua) -> mlua::Result<Vec<(&'static str, Function)>> {
    Ok(vec![(
        "Clear",
        lua.create_function(|_, this: Instance| {
            crate::trail::clear(&this);
            Ok(())
        })?,
    )])
}

crate::luau_types!(crate::typedefs::TypeSection::ClassMembers("Trail"), 0, r#"
function Clear(self): ()
"#);
