use mlua::{Function, Lua, Value};

use super::signal_api::LuaSignal;
use crate::instance::Instance;

fn source(instance: &Instance) -> mlua::Result<()> {
    if crate::sound::is_source(instance) {
        Ok(())
    } else {
        Err(mlua::Error::runtime(format!("{} is not a Sound or SoundEmitter", instance.class_name())))
    }
}

pub fn sound_methods(lua: &Lua) -> mlua::Result<Vec<(&'static str, Function)>> {
    let action = |run: fn(&Instance)| {
        lua.create_function(move |_, this: Instance| {
            source(&this)?;
            run(&this);
            Ok(())
        })
    };
    Ok(vec![
        ("Play", action(crate::sound::play)?),
        ("Stop", action(crate::sound::stop)?),
        ("Pause", action(crate::sound::pause)?),
        ("Resume", action(crate::sound::resume)?),
        (
            "OnTick",
            lua.create_function(|_, (this, interval): (Instance, f32)| {
                source(&this)?;
                if !interval.is_finite() || interval <= 0.0 {
                    return Err(mlua::Error::runtime("OnTick expects a positive number of seconds"));
                }
                Ok(LuaSignal(crate::sound::on_tick(&this, interval)))
            })?,
        ),
    ])
}

fn wired(instance: &Instance) -> mlua::Result<()> {
    if instance.class_name() == "WiredSound" {
        Ok(())
    } else {
        Err(mlua::Error::runtime(format!("{} is not a WiredSound", instance.class_name())))
    }
}

pub fn wired_sound_methods(lua: &Lua) -> mlua::Result<Vec<(&'static str, Function)>> {
    let mut methods = sound_methods(lua)?;
    methods.push((
        "SetParameter",
        lua.create_function(|_, (this, name, value): (Instance, String, f32)| {
            wired(&this)?;
            if !value.is_finite() {
                return Err(mlua::Error::runtime("SetParameter expects a finite number"));
            }
            crate::sound::wired::set_parameter(&this, &name, value);
            Ok(())
        })?,
    ));
    methods.push((
        "GetParameter",
        lua.create_function(|_, (this, name): (Instance, String)| {
            wired(&this)?;
            Ok(crate::sound::wired::get_parameter(&this, &name))
        })?,
    ));
    methods.push((
        "GetEventSignal",
        lua.create_function(|_, (this, name): (Instance, String)| {
            wired(&this)?;
            Ok(LuaSignal(crate::sound::wired::event_signal(&this, &name)))
        })?,
    ));
    Ok(methods)
}

pub fn index_member(lua: &Lua, instance: &Instance, key: &str) -> mlua::Result<Option<Value>> {
    match crate::sound::signal(instance, key) {
        Some(signal) => lua.create_userdata(LuaSignal(signal)).map(|userdata| Some(Value::UserData(userdata))),
        None => Ok(None),
    }
}

const SOURCE_MEMBERS: &str = r#"
Played: GameBindableInput<()>
Paused: GameBindableInput<()>
Resumed: GameBindableInput<()>
Stopped: GameBindableInput<()>
Ended: GameBindableInput<()>
DidLoop: GameBindableInput<()>
function Play(self): ()
function Stop(self): ()
function Pause(self): ()
function Resume(self): ()
function OnTick(self, seconds: number): GameBindableInput<()>
"#;

crate::luau_types!(crate::typedefs::TypeSection::ClassMembers("Sound"), 0, SOURCE_MEMBERS);
crate::luau_types!(crate::typedefs::TypeSection::ClassMembers("SoundEmitter"), 0, SOURCE_MEMBERS);
crate::luau_types!(
    crate::typedefs::TypeSection::ClassMembers("WiredSound"),
    0,
    r#"
Played: GameBindableInput<()>
Paused: GameBindableInput<()>
Resumed: GameBindableInput<()>
Stopped: GameBindableInput<()>
Ended: GameBindableInput<()>
SoundEvent: GameBindableInput<(string, number)>
function Play(self): ()
function Stop(self): ()
function Pause(self): ()
function Resume(self): ()
function OnTick(self, seconds: number): GameBindableInput<()>
function SetParameter(self, name: string, value: number): ()
function GetParameter(self, name: string): number?
function GetEventSignal(self, name: string): GameBindableInput<(number)>
"#
);
