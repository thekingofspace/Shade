use mlua::{Error, Lua, MetaMethod, UserData, UserDataFields, UserDataMethods, Value};

use crate::datatypes::{UDim, UDim2};

fn udim(value: &Value) -> Option<UDim> {
    match value {
        Value::UserData(userdata) => userdata.borrow::<UDim>().ok().map(|value| *value),
        _ => None,
    }
}

fn udim2(value: &Value) -> Option<UDim2> {
    match value {
        Value::UserData(userdata) => userdata.borrow::<UDim2>().ok().map(|value| *value),
        _ => None,
    }
}

fn mismatch(operation: &str, left: &Value, right: &Value) -> Error {
    Error::runtime(format!("attempt to perform arithmetic ({operation}) on {} and {}", left.type_name(), right.type_name()))
}

impl UserData for UDim {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field(MetaMethod::Type, "UDim");
        fields.add_field_method_get("Scale", |_, this| Ok(this.scale));
        fields.add_field_method_get("Offset", |_, this| Ok(this.offset));
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("Lerp", |_, this, (goal, alpha): (UDim, f32)| Ok(this.lerp(goal, alpha)));
        methods.add_meta_function(MetaMethod::Add, |_, (a, b): (Value, Value)| match (udim(&a), udim(&b)) {
            (Some(a), Some(b)) => Ok(a + b),
            _ => Err(mismatch("add", &a, &b)),
        });
        methods.add_meta_function(MetaMethod::Sub, |_, (a, b): (Value, Value)| match (udim(&a), udim(&b)) {
            (Some(a), Some(b)) => Ok(a - b),
            _ => Err(mismatch("sub", &a, &b)),
        });
        methods.add_meta_method(MetaMethod::Unm, |_, this, ()| Ok(-*this));
        methods.add_meta_method(MetaMethod::Eq, |_, this, other: Value| Ok(udim(&other) == Some(*this)));
        methods.add_meta_method(MetaMethod::ToString, |_, this, ()| Ok(this.to_string()));
    }
}

impl UserData for UDim2 {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field(MetaMethod::Type, "UDim2");
        fields.add_field_method_get("X", |_, this| Ok(this.x));
        fields.add_field_method_get("Y", |_, this| Ok(this.y));
        fields.add_field_method_get("Width", |_, this| Ok(this.x));
        fields.add_field_method_get("Height", |_, this| Ok(this.y));
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("Lerp", |_, this, (goal, alpha): (UDim2, f32)| Ok(this.lerp(goal, alpha)));
        methods.add_meta_function(MetaMethod::Add, |_, (a, b): (Value, Value)| match (udim2(&a), udim2(&b)) {
            (Some(a), Some(b)) => Ok(a + b),
            _ => Err(mismatch("add", &a, &b)),
        });
        methods.add_meta_function(MetaMethod::Sub, |_, (a, b): (Value, Value)| match (udim2(&a), udim2(&b)) {
            (Some(a), Some(b)) => Ok(a - b),
            _ => Err(mismatch("sub", &a, &b)),
        });
        methods.add_meta_method(MetaMethod::Unm, |_, this, ()| Ok(-*this));
        methods.add_meta_method(MetaMethod::Eq, |_, this, other: Value| Ok(udim2(&other) == Some(*this)));
        methods.add_meta_method(MetaMethod::ToString, |_, this, ()| Ok(this.to_string()));
    }
}

impl mlua::FromLua for UDim {
    fn from_lua(value: Value, _: &Lua) -> mlua::Result<Self> {
        udim(&value).ok_or_else(|| Error::FromLuaConversionError { from: value.type_name(), to: String::from("UDim"), message: None })
    }
}

impl mlua::FromLua for UDim2 {
    fn from_lua(value: Value, _: &Lua) -> mlua::Result<Self> {
        udim2(&value).ok_or_else(|| Error::FromLuaConversionError { from: value.type_name(), to: String::from("UDim2"), message: None })
    }
}

pub fn register(lua: &Lua) -> mlua::Result<()> {
    let udim_library = lua.create_table()?;
    udim_library.set("new", lua.create_function(|_, (scale, offset): (Option<f32>, Option<f32>)| Ok(UDim::new(scale.unwrap_or(0.0), offset.unwrap_or(0.0))))?)?;
    udim_library.set_readonly(true);
    lua.globals().set("UDim", udim_library)?;
    let library = lua.create_table()?;
    library.set(
        "new",
        lua.create_function(|_, args: mlua::Variadic<Value>| {
            if let (Some(x), Some(y)) = (args.first().and_then(udim), args.get(1).and_then(udim)) {
                return Ok(UDim2::new(x, y));
            }
            let number = |index: usize| -> mlua::Result<f32> {
                match args.get(index) {
                    None | Some(Value::Nil) => Ok(0.0),
                    Some(Value::Number(value)) => Ok(*value as f32),
                    Some(Value::Integer(value)) => Ok(*value as f32),
                    Some(other) => Err(Error::runtime(format!("UDim2.new expects numbers or two UDims, got {}", other.type_name()))),
                }
            };
            Ok(UDim2::from_components(number(0)?, number(1)?, number(2)?, number(3)?))
        })?,
    )?;
    library.set("fromScale", lua.create_function(|_, (x, y): (Option<f32>, Option<f32>)| Ok(UDim2::from_scale(x.unwrap_or(0.0), y.unwrap_or(0.0))))?)?;
    library.set("fromOffset", lua.create_function(|_, (x, y): (Option<f32>, Option<f32>)| Ok(UDim2::from_offset(x.unwrap_or(0.0), y.unwrap_or(0.0))))?)?;
    library.set_readonly(true);
    lua.globals().set("UDim2", library)
}

crate::luau_types!(crate::typedefs::TypeSection::Base, 23, r#"
declare extern type UDim with
	Scale: number
	Offset: number
	function Lerp(self, goal: UDim, alpha: number): UDim
	function __add(self, other: UDim): UDim
	function __sub(self, other: UDim): UDim
	function __unm(self): UDim
end

declare extern type UDim2 with
	X: UDim
	Y: UDim
	Width: UDim
	Height: UDim
	function Lerp(self, goal: UDim2, alpha: number): UDim2
	function __add(self, other: UDim2): UDim2
	function __sub(self, other: UDim2): UDim2
	function __unm(self): UDim2
end
"#);

crate::luau_types!(crate::typedefs::TypeSection::Globals, 12, r#"
declare UDim: {
	new: (scale: number?, offset: number?) -> UDim,
}

declare UDim2: {
	new: ((xScale: number?, xOffset: number?, yScale: number?, yOffset: number?) -> UDim2) & ((x: UDim, y: UDim) -> UDim2),
	fromScale: (x: number?, y: number?) -> UDim2,
	fromOffset: (x: number?, y: number?) -> UDim2,
}
"#);
