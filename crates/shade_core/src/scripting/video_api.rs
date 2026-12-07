use mlua::{Function, Lua, Value};

use super::signal_api::LuaSignal;
use crate::instance::Instance;

fn video(instance: &Instance) -> mlua::Result<()> {
    if crate::video::is_video(instance) {
        Ok(())
    } else {
        Err(mlua::Error::runtime(format!("{} is not a VideoFrame", instance.class_name())))
    }
}

pub fn video_methods(lua: &Lua) -> mlua::Result<Vec<(&'static str, Function)>> {
    let action = |run: fn(&Instance)| {
        lua.create_function(move |_, this: Instance| {
            video(&this)?;
            run(&this);
            Ok(())
        })
    };
    Ok(vec![
        ("Play", action(crate::video::play)?),
        ("Pause", action(crate::video::pause)?),
        ("Resume", action(crate::video::resume)?),
        ("Stop", action(crate::video::stop)?),
    ])
}

pub fn index_member(lua: &Lua, instance: &Instance, key: &str) -> mlua::Result<Option<Value>> {
    match crate::video::signal(instance, key) {
        Some(signal) => lua.create_userdata(LuaSignal(signal)).map(|userdata| Some(Value::UserData(userdata))),
        None => Ok(None),
    }
}

crate::luau_types!(
    crate::typedefs::TypeSection::ClassMembers("VideoFrame"),
    0,
    r#"
Played: GameBindableInput<()>
Paused: GameBindableInput<()>
Resumed: GameBindableInput<()>
Stopped: GameBindableInput<()>
Ended: GameBindableInput<()>
DidLoop: GameBindableInput<()>
Loaded: GameBindableInput<()>
function Play(self): ()
function Pause(self): ()
function Resume(self): ()
function Stop(self): ()
"#
);
