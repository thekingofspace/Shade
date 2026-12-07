use std::ffi::c_void;

use mlua::{AnyUserData, Error, FromLua, IntoLua, LightUserData, Lua, MultiValue, Value};

use super::instance_api::LuaInstance;
use super::runtime_handle;
use crate::datatypes::{CFrame, Color3, Vector3};
use crate::instance::{Instance, Variant};

pub fn variant_to_lua(lua: &Lua, value: Variant) -> mlua::Result<Value> {
    Ok(match value {
        Variant::Nil | Variant::Instance(None) => Value::Nil,
        Variant::Bool(value) => Value::Boolean(value),
        Variant::Number(value) => Value::Number(value),
        Variant::String(value) => Value::String(lua.create_string(&value)?),
        Variant::Vector3(value) => value.into_lua(lua)?,
        Variant::CFrame(value) => value.into_lua(lua)?,
        Variant::Color3(value) => value.into_lua(lua)?,
        Variant::Vector2(value) => value.into_lua(lua)?,
        Variant::UDim(value) => value.into_lua(lua)?,
        Variant::UDim2(value) => value.into_lua(lua)?,
        Variant::Rect(value) => value.into_lua(lua)?,
        Variant::ColorSequence(value) => value.into_lua(lua)?,
        Variant::NumberSequence(value) => value.into_lua(lua)?,
        Variant::Enum(value) => value.into_lua(lua)?,
        Variant::Instance(Some(instance)) => instance.into_lua(lua)?,
        Variant::Uuid(value) => Value::String(lua.create_string(value.to_string())?),
    })
}

pub fn variants_to_multi(lua: &Lua, values: Vec<Variant>) -> mlua::Result<MultiValue> {
    values
        .into_iter()
        .map(|value| variant_to_lua(lua, value))
        .collect::<mlua::Result<Vec<_>>>()
        .map(MultiValue::from_vec)
}

pub fn lua_to_variant(value: &Value) -> Variant {
    match value {
        Value::Nil => Variant::Nil,
        Value::Boolean(value) => Variant::Bool(*value),
        Value::Integer(value) => Variant::Number(*value as f64),
        Value::Number(value) => Variant::Number(*value),
        Value::String(value) => Variant::String(value.to_string_lossy()),
        Value::UserData(userdata) => userdata_to_variant(userdata),
        _ => Variant::Nil,
    }
}

pub(crate) fn userdata_variant(userdata: &AnyUserData) -> Option<Variant> {
    if let Ok(value) = userdata.borrow::<Vector3>() {
        return Some(Variant::Vector3(*value));
    }
    if let Ok(value) = userdata.borrow::<CFrame>() {
        return Some(Variant::CFrame(*value));
    }
    if let Ok(value) = userdata.borrow::<Color3>() {
        return Some(Variant::Color3(*value));
    }
    if let Ok(value) = userdata.borrow::<crate::datatypes::Vector2>() {
        return Some(Variant::Vector2(*value));
    }
    if let Ok(value) = userdata.borrow::<crate::datatypes::UDim>() {
        return Some(Variant::UDim(*value));
    }
    if let Ok(value) = userdata.borrow::<crate::datatypes::UDim2>() {
        return Some(Variant::UDim2(*value));
    }
    if let Ok(value) = userdata.borrow::<crate::datatypes::Rect>() {
        return Some(Variant::Rect(*value));
    }
    if let Ok(value) = userdata.borrow::<crate::datatypes::ColorSequence>() {
        return Some(Variant::ColorSequence(value.clone()));
    }
    if let Ok(value) = userdata.borrow::<crate::datatypes::NumberSequence>() {
        return Some(Variant::NumberSequence(value.clone()));
    }
    if let Ok(value) = userdata.borrow::<super::enum_api::LuaEnumItem>().map(|item| item.0) {
        return Some(Variant::Enum(value));
    }
    if let Ok(value) = userdata.borrow::<LuaInstance>() {
        return Some(Variant::Instance(Some(value.0.clone())));
    }
    None
}

fn userdata_to_variant(userdata: &AnyUserData) -> Variant {
    userdata_variant(userdata).unwrap_or(Variant::Nil)
}

fn conversion_error(value: &Value, to: &'static str) -> Error {
    Error::FromLuaConversionError { from: value.type_name(), to: to.to_string(), message: None }
}

impl IntoLua for Instance {
    fn into_lua(self, lua: &Lua) -> mlua::Result<Value> {
        let Some(cache) = runtime_handle(lua).ok().and_then(|runtime| runtime.instance_cache()) else {
            return lua.create_userdata(LuaInstance(self)).map(Value::UserData);
        };
        let key = Value::LightUserData(LightUserData(self.ptr_id() as *mut c_void));
        if let Value::UserData(existing) = cache.raw_get::<Value>(&key)? {
            return Ok(Value::UserData(existing));
        }
        let userdata = lua.create_userdata(LuaInstance(self))?;
        cache.raw_set(key, &userdata)?;
        Ok(Value::UserData(userdata))
    }
}

impl FromLua for Instance {
    fn from_lua(value: Value, _: &Lua) -> mlua::Result<Self> {
        if let Value::UserData(userdata) = &value
            && let Ok(instance) = userdata.borrow::<LuaInstance>()
        {
            return Ok(instance.0.clone());
        }
        Err(conversion_error(&value, "Instance"))
    }
}

macro_rules! copy_userdata_from_lua {
    ($type:ty, $name:literal) => {
        impl FromLua for $type {
            fn from_lua(value: Value, _: &Lua) -> mlua::Result<Self> {
                if let Value::UserData(userdata) = &value
                    && let Ok(inner) = userdata.borrow::<$type>()
                {
                    return Ok(*inner);
                }
                Err(conversion_error(&value, $name))
            }
        }
    };
}

copy_userdata_from_lua!(Vector3, "Vector3");
copy_userdata_from_lua!(CFrame, "CFrame");
copy_userdata_from_lua!(Color3, "Color3");
