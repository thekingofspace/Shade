use mlua::{AnyUserData, Error, Function, Lua, MetaMethod, MultiValue, Thread, UserData, UserDataFields, UserDataMethods, Value};

use super::runtime_handle;
use crate::signal::{Binding, GameBindableInput, SignalArgs};

pub struct LuaSignal(pub GameBindableInput);

pub struct LuaBinding(pub Binding);

impl UserData for LuaSignal {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field(MetaMethod::Type, "GameBindableInput");
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("BindAction", |lua, this, (id, callback): (String, Function)| {
            let runtime = runtime_handle(lua)?;
            let binding = this.0.bind_lua(id, callback.clone(), runtime.scheduler.clone());
            runtime.track_binding(&callback, &binding);
            Ok(LuaBinding(binding))
        });
        methods.add_method("Once", |lua, this, (id, callback): (String, Function)| {
            let runtime = runtime_handle(lua)?;
            let binding = this.0.bind_lua_once(id, callback.clone(), runtime.scheduler.clone());
            runtime.track_binding(&callback, &binding);
            Ok(LuaBinding(binding))
        });
        methods.add_method("UnbindAction", |lua, this, id: String| Ok(this.0.unbind_in(&id, lua)));
        methods.add_method("FindBinding", |lua, this, id: String| Ok(this.0.find_in(&id, lua).map(LuaBinding)));
        methods.add_method("Fire", |_, this, args: MultiValue| {
            this.0.fire_args(SignalArgs::Lua(args));
            Ok(())
        });
        methods.add_meta_method(MetaMethod::Index, |lua, this, key: String| match key.as_str() {
            "WaitNext" | "Wait" => Ok(Value::Function(runtime_handle(lua)?.signal_wait.clone())),
            "Name" => Ok(Value::String(lua.create_string(this.0.name())?)),
            _ => Err(Error::runtime(format!("{key} is not a valid member of GameBindableInput"))),
        });
        methods.add_meta_method(MetaMethod::ToString, |_, this, ()| Ok(format!("GameBindableInput {}", this.0.name())));
        methods.add_meta_method(MetaMethod::Eq, |_, this, other: AnyUserData| {
            Ok(other.borrow::<LuaSignal>().is_ok_and(|other| other.0.same_as(&this.0)))
        });
    }
}

impl UserData for LuaBinding {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field(MetaMethod::Type, "GameBinding");
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("Destroy", |_, this, ()| {
            this.0.destroy();
            Ok(())
        });
        methods.add_method("Fire", |_, this, args: MultiValue| {
            this.0.fire(SignalArgs::Lua(args));
            Ok(())
        });
        methods.add_meta_method(MetaMethod::ToString, |_, _, ()| Ok("GameBinding"));
    }
}

pub fn create_wait_impl(lua: &Lua) -> mlua::Result<Function> {
    lua.create_function(|lua, (thread, signal): (Thread, AnyUserData)| {
        let signal = signal.borrow::<LuaSignal>()?.0.clone();
        signal.resume_on_fire(thread, runtime_handle(lua)?.scheduler.clone());
        Ok(false)
    })
}

crate::luau_types!(crate::typedefs::TypeSection::Base, 10, r#"
export type GameBinding = {
	Destroy: (self: GameBinding) -> (),
	Fire: (self: GameBinding, ...any) -> (),
}

export type GameBindableInput<T... = ...any> = {
	Name: string,
	BindAction: (self: GameBindableInput<T...>, id: string, callback: (T...) -> ()) -> GameBinding,
	Once: (self: GameBindableInput<T...>, id: string, callback: (T...) -> ()) -> GameBinding,
	UnbindAction: (self: GameBindableInput<T...>, id: string) -> boolean,
	FindBinding: (self: GameBindableInput<T...>, id: string) -> GameBinding?,
	Fire: (self: GameBindableInput<T...>, T...) -> (),
	WaitNext: (self: GameBindableInput<T...>) -> T...,
	Wait: (self: GameBindableInput<T...>) -> T...,
}
"#);
