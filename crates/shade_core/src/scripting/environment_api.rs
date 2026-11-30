use mlua::{Error, Function, IntoLuaMulti, Lua, Thread};

use super::runtime_handle;
use super::scheduler::ResumeArgs;
use crate::instance::Instance;
use crate::tasks::spawn_blocking;

pub fn environment_methods(lua: &Lua, wrap_yielding: &Function) -> mlua::Result<Vec<(&'static str, Function)>> {
    let get_async = lua.create_function(|lua, (thread, _, name): (Thread, Instance, String)| {
        let runtime = runtime_handle(lua)?;
        let Some(environment) = runtime.environment.clone() else {
            return Ok((true, None));
        };
        if !environment.scope_of(&name).is_some_and(|scope| scope.visible_to(runtime.role)) {
            return Ok((true, None));
        }
        let remote = runtime.scheduler.remote();
        spawn_blocking(move || {
            let args = match environment.decrypt(&name) {
                Ok(value) => ResumeArgs::success(ResumeArgs::Callback(Box::new(move |lua| value.into_lua_multi(lua)))),
                Err(message) => ResumeArgs::Failure(message),
            };
            remote.resume(thread, args);
        });
        Ok((false, None::<String>))
    })?;
    Ok(vec![
        ("GetAsync", wrap_yielding.call::<Function>(get_async)?),
        (
            "Has",
            lua.create_function(|lua, (_, name): (Instance, String)| {
                let runtime = runtime_handle(lua)?;
                Ok(runtime
                    .environment
                    .as_ref()
                    .and_then(|environment| environment.scope_of(&name))
                    .is_some_and(|scope| scope.visible_to(runtime.role)))
            })?,
        ),
        (
            "GetNames",
            lua.create_function(|lua, _: Instance| {
                let runtime = runtime_handle(lua)?;
                Ok(runtime.environment.as_ref().map(|environment| environment.names_for(runtime.role)).unwrap_or_default())
            })?,
        ),
    ])
}

pub fn not_available(service: &str) -> Error {
    Error::runtime(format!("loadstring is not available; enable AllowLoadString on {service}"))
}

crate::luau_types!(crate::typedefs::TypeSection::ClassMembers("EnvironmentService"), 0, r#"
function GetAsync(self, name: string): string?
function Has(self, name: string): boolean
function GetNames(self): { string }
"#);
