use mlua::{Function, Lua, MultiValue, Table, Thread};

use super::runtime_handle;
use super::scheduler::{ResumeArgs, Target};

pub fn create(lua: &Lua, wrap_yielding: &Function) -> mlua::Result<Table> {
    let task = lua.create_table()?;
    task.set(
        "spawn",
        lua.create_function(|lua, (target, args): (Target, MultiValue)| {
            runtime_handle(lua)?.scheduler.spawn(lua, target, ResumeArgs::Values(args))
        })?,
    )?;
    task.set(
        "defer",
        lua.create_function(|lua, (target, args): (Target, MultiValue)| {
            runtime_handle(lua)?.scheduler.defer(lua, target, ResumeArgs::Values(args))
        })?,
    )?;
    task.set(
        "delay",
        lua.create_function(|lua, (seconds, target, args): (Option<f64>, Target, MultiValue)| {
            runtime_handle(lua)?
                .scheduler
                .delay(lua, seconds.unwrap_or(0.0), target, ResumeArgs::Values(args))
        })?,
    )?;
    task.set(
        "cancel",
        lua.create_function(|lua, thread: Thread| runtime_handle(lua)?.scheduler.cancel(lua, &thread))?,
    )?;
    let wait = lua.create_function(|lua, (thread, seconds): (Thread, Option<f64>)| {
        runtime_handle(lua)?.scheduler.wait(thread, seconds.unwrap_or(0.0));
        Ok(false)
    })?;
    task.set("wait", wrap_yielding.call::<Function>(wait)?)?;
    Ok(task)
}

crate::luau_types!(crate::typedefs::TypeSection::Globals, 20, r#"
declare task: {
	spawn: <A..., R...>(threadOrFunction: thread | (A...) -> R..., A...) -> thread,
	defer: <A..., R...>(threadOrFunction: thread | (A...) -> R..., A...) -> thread,
	delay: <A..., R...>(duration: number?, threadOrFunction: thread | (A...) -> R..., A...) -> thread,
	wait: (duration: number?) -> number,
	cancel: (thread: thread) -> (),
}
"#);
