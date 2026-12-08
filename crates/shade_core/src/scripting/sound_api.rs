use mlua::{Function, Lua, Value};

use super::signal_api::LuaSignal;
use crate::instance::Instance;
use crate::instance::sound::{DampeningOverrides, SoundServiceState};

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
        "GetInputNames",
        lua.create_function(|_, this: Instance| {
            wired(&this)?;
            Ok(crate::sound::graph_input_names(&this))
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

fn dampening_target(method: &str, value: Option<Instance>, class: &str) -> mlua::Result<Instance> {
    match value {
        Some(instance) if instance.is_a(class) => Ok(instance),
        Some(instance) => Err(mlua::Error::runtime(format!("{method} expects a {class}, got {}", instance.class_name()))),
        None => Err(mlua::Error::runtime(format!("{method} expects a {class}, got nil"))),
    }
}

fn dampening_amount(method: &str, amount: Option<f64>) -> mlua::Result<f32> {
    match amount {
        Some(amount) if amount.is_finite() && (0.0..=1.0).contains(&amount) => Ok(amount as f32),
        _ => Err(mlua::Error::runtime(format!("{method} expects an amount from 0 to 1"))),
    }
}

fn with_overrides<R>(service: &Instance, edit: impl FnOnce(&mut DampeningOverrides) -> R) -> mlua::Result<R> {
    service
        .with_state_mut(|state: &mut SoundServiceState| edit(&mut state.overrides))
        .ok_or_else(|| mlua::Error::runtime(format!("{} is not the SoundService", service.class_name())))
}

pub fn sound_service_methods(lua: &Lua) -> mlua::Result<Vec<(&'static str, Function)>> {
    let mut methods = Vec::new();
    for (class, set, get, clear) in [
        ("BasePart", "SetPartDampening", "GetPartDampening", "ClearPartDampening"),
        ("Material", "SetMaterialDampening", "GetMaterialDampening", "ClearMaterialDampening"),
    ] {
        methods.push((
            set,
            lua.create_function(move |_, (this, target, amount): (Instance, Option<Instance>, Option<f64>)| {
                let target = dampening_target(set, target, class)?;
                let amount = dampening_amount(set, amount)?;
                with_overrides(&this, |overrides| overrides.set(&target, amount))
            })?,
        ));
        methods.push((
            get,
            lua.create_function(move |_, (this, target): (Instance, Option<Instance>)| {
                let target = dampening_target(get, target, class)?;
                with_overrides(&this, |overrides| overrides.get(&target))
            })?,
        ));
        methods.push((
            clear,
            lua.create_function(move |_, (this, target): (Instance, Option<Instance>)| {
                let target = dampening_target(clear, target, class)?;
                with_overrides(&this, |overrides| {
                    overrides.clear(&target);
                })
            })?,
        ));
    }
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
function GetInputNames(self): { string }
function GetEventSignal(self, name: string): GameBindableInput<(number)>
"#
);

crate::luau_types!(
    crate::typedefs::TypeSection::ClassMembers("SoundService"),
    0,
    r#"
function SetPartDampening(self, part: BasePart, amount: number): ()
function GetPartDampening(self, part: BasePart): number?
function ClearPartDampening(self, part: BasePart): ()
function SetMaterialDampening(self, material: Material, amount: number): ()
function GetMaterialDampening(self, material: Material): number?
function ClearMaterialDampening(self, material: Material): ()
"#
);
