use mlua::{Function, IntoLua, Lua, Value};

use super::convert::lua_to_variant;
use crate::datatypes::{Color3, Vector2, Vector3};
use crate::instance::{Instance, Variant};
use crate::shading::parameters::{MAX_PARAMETERS, ParameterKind, ShaderParameter, ShaderParameters, ShaderTextures, edit_shader_data, read_shader_data};

const MAX_NAMES: usize = MAX_PARAMETERS * 4;

fn parameter(value: &Value) -> mlua::Result<ShaderParameter> {
    if let Value::UserData(userdata) = value
        && let Ok(vector) = userdata.borrow::<Vector2>()
    {
        return Ok(ShaderParameter { kind: ParameterKind::Vector2, value: [vector.x, vector.y, 0.0, 0.0] });
    }
    Ok(match lua_to_variant(value) {
        Variant::Number(number) => ShaderParameter { kind: ParameterKind::Number, value: [number as f32, 0.0, 0.0, 0.0] },
        Variant::Bool(on) => ShaderParameter { kind: ParameterKind::Bool, value: [if on { 1.0 } else { 0.0 }, 0.0, 0.0, 0.0] },
        Variant::Vector3(vector) => ShaderParameter { kind: ParameterKind::Vector3, value: [vector.x, vector.y, vector.z, 0.0] },
        Variant::Color3(color) => ShaderParameter { kind: ParameterKind::Color3, value: [color.r, color.g, color.b, 1.0] },
        _ => return Err(mlua::Error::runtime("SetParameter expects a number, boolean, Vector2, Vector3 or Color3")),
    })
}

fn to_lua(lua: &Lua, parameter: ShaderParameter) -> mlua::Result<Value> {
    let [x, y, z, _] = parameter.value;
    match parameter.kind {
        ParameterKind::Number => Ok(Value::Number(x as f64)),
        ParameterKind::Bool => Ok(Value::Boolean(x > 0.5)),
        ParameterKind::Vector2 => Vector2::new(x, y).into_lua(lua),
        ParameterKind::Vector3 => Vector3::new(x, y, z).into_lua(lua),
        ParameterKind::Color3 => Color3::new(x, y, z).into_lua(lua),
    }
}

fn edit<R>(instance: &Instance, action: impl FnOnce(&mut ShaderParameters, &mut ShaderTextures) -> R) -> mlua::Result<R> {
    edit_shader_data(instance, action).ok_or_else(|| mlua::Error::runtime(format!("{} has no shader parameters", instance.class_name())))
}

fn inspect<R>(instance: &Instance, reader: impl FnOnce(&ShaderParameters, &ShaderTextures) -> R) -> Option<R> {
    read_shader_data(instance, reader)
}

fn texture_name(name: &str) -> mlua::Result<&str> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err(mlua::Error::runtime("SetTexture needs a texture name"));
    }
    Ok(trimmed)
}

fn texture_reference(value: &Value) -> mlua::Result<Option<String>> {
    if let Value::UserData(userdata) = value
        && let Ok(instance) = userdata.borrow::<super::instance_api::LuaInstance>().map(|instance| instance.0.clone())
    {
        if !instance.is_a("EditableImage") {
            return Err(mlua::Error::runtime(format!("SetTexture takes an image AssetRef or an EditableImage, not a {}", instance.class_name())));
        }
        crate::instance::editable::image_pixels(&instance);
        return Ok(Some(crate::editable::image::path_for(instance.uuid())));
    }
    let path = super::asset_api::asset_reference(value)?;
    if let Some(path) = &path
        && !path.starts_with(crate::editable::image::PREFIX)
        && !crate::instance::AssetFilter::Image.accepts(path)
    {
        return Err(mlua::Error::runtime(format!("SetTexture needs an image asset, but {path} is not one")));
    }
    Ok(path)
}

fn read(instance: &Instance, name: &str) -> Option<ShaderParameter> {
    inspect(instance, |parameters, _| parameters.get(name).copied()).flatten()
}

pub fn parameter_methods(lua: &Lua) -> mlua::Result<Vec<(&'static str, Function)>> {
    Ok(vec![
        (
            "SetParameter",
            lua.create_function(|_, (this, name, value): (Instance, String, Value)| {
                let parameter = parameter(&value)?;
                let stored = edit(&this, |parameters, _| {
                    if parameters.len() >= MAX_NAMES && !parameters.contains_key(&name) {
                        return false;
                    }
                    parameters.insert(name.clone(), parameter);
                    true
                })?;
                if stored { Ok(()) } else { Err(mlua::Error::runtime(format!("{} already has {MAX_NAMES} parameters", this.class_name()))) }
            })?,
        ),
        (
            "GetParameter",
            lua.create_function(|lua, (this, name): (Instance, String)| match read(&this, &name) {
                Some(parameter) => to_lua(lua, parameter),
                None => Ok(Value::Nil),
            })?,
        ),
        (
            "ClearParameter",
            lua.create_function(|_, (this, name): (Instance, String)| {
                edit(&this, |parameters, _| {
                    parameters.remove(&name);
                })
            })?,
        ),
        (
            "SetTexture",
            lua.create_function(|_, (this, name, asset): (Instance, String, Value)| {
                let name = texture_name(&name)?.to_string();
                let path = texture_reference(&asset)?;
                let stored = edit(&this, |_, textures| match path {
                    Some(path) => {
                        if textures.len() >= MAX_NAMES && !textures.contains_key(&name) {
                            return false;
                        }
                        textures.insert(name, path);
                        true
                    }
                    None => {
                        textures.remove(&name);
                        true
                    }
                })?;
                if stored { Ok(()) } else { Err(mlua::Error::runtime(format!("{} already has {MAX_NAMES} textures", this.class_name()))) }
            })?,
        ),
        (
            "GetTexture",
            lua.create_function(|lua, (this, name): (Instance, String)| {
                match inspect(&this, |_, textures| textures.get(name.trim()).cloned()).flatten() {
                    Some(path) => lua.create_userdata(super::asset_api::LuaAssetRef(path)).map(Value::UserData),
                    None => Ok(Value::Nil),
                }
            })?,
        ),
        (
            "ClearTexture",
            lua.create_function(|_, (this, name): (Instance, String)| {
                edit(&this, |_, textures| {
                    textures.remove(name.trim());
                })
            })?,
        ),
    ])
}

const MEMBERS: &str = r#"
function SetParameter(self, name: string, value: number | boolean | Vector2 | Vector3 | Color3): ()
function GetParameter(self, name: string): (number | boolean | Vector2 | Vector3 | Color3)?
function ClearParameter(self, name: string): ()
function SetTexture(self, name: string, image: (AssetRef | EditableImage)?): ()
function GetTexture(self, name: string): AssetRef?
function ClearTexture(self, name: string): ()
"#;

crate::luau_types!(crate::typedefs::TypeSection::ClassMembers("Material"), 0, MEMBERS);
crate::luau_types!(crate::typedefs::TypeSection::ClassMembers("Shadable"), 0, MEMBERS);
crate::luau_types!(crate::typedefs::TypeSection::ClassMembers("EffectMedium"), 0, MEMBERS);
crate::luau_types!(crate::typedefs::TypeSection::ClassMembers("EffectMedium2D"), 0, MEMBERS);
crate::luau_types!(crate::typedefs::TypeSection::ClassMembers("ShaderEffect"), 0, MEMBERS);
