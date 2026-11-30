use mlua::{Error, Lua, MetaMethod, UserData, UserDataFields, UserDataMethods, Value, Variadic};

use crate::datatypes::{Color3, ColorSequence, ColorSequenceKeypoint, NumberSequence, NumberSequenceKeypoint, Rect, Vector2};

fn conversion(value: &Value, to: &str) -> Error {
    Error::FromLuaConversionError { from: value.type_name(), to: to.to_string(), message: None }
}

fn borrowed<T: Clone + 'static>(value: &Value) -> Option<T> {
    match value {
        Value::UserData(userdata) => userdata.borrow::<T>().ok().map(|value| value.clone()),
        _ => None,
    }
}

fn number(value: Option<&Value>, what: &str) -> mlua::Result<f32> {
    match value {
        Some(Value::Number(number)) => Ok(*number as f32),
        Some(Value::Integer(number)) => Ok(*number as f32),
        Some(other) => Err(Error::runtime(format!("{what} expects a number, got {}", other.type_name()))),
        None => Err(Error::runtime(format!("{what} expects a number"))),
    }
}

impl UserData for Rect {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field(MetaMethod::Type, "Rect");
        fields.add_field_method_get("Min", |_, this| Ok(this.min));
        fields.add_field_method_get("Max", |_, this| Ok(this.max));
        fields.add_field_method_get("Width", |_, this| Ok(this.width()));
        fields.add_field_method_get("Height", |_, this| Ok(this.height()));
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_meta_method(MetaMethod::Eq, |_, this, other: Value| Ok(borrowed::<Rect>(&other) == Some(*this)));
        methods.add_meta_method(MetaMethod::ToString, |_, this, ()| Ok(this.to_string()));
    }
}

impl UserData for ColorSequenceKeypoint {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field(MetaMethod::Type, "ColorSequenceKeypoint");
        fields.add_field_method_get("Time", |_, this| Ok(this.time));
        fields.add_field_method_get("Value", |_, this| Ok(this.value));
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_meta_method(MetaMethod::Eq, |_, this, other: Value| Ok(borrowed::<ColorSequenceKeypoint>(&other) == Some(*this)));
        methods.add_meta_method(MetaMethod::ToString, |_, this, ()| Ok(this.to_string()));
    }
}

impl UserData for NumberSequenceKeypoint {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field(MetaMethod::Type, "NumberSequenceKeypoint");
        fields.add_field_method_get("Time", |_, this| Ok(this.time));
        fields.add_field_method_get("Value", |_, this| Ok(this.value));
        fields.add_field_method_get("Envelope", |_, this| Ok(this.envelope));
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_meta_method(MetaMethod::Eq, |_, this, other: Value| Ok(borrowed::<NumberSequenceKeypoint>(&other) == Some(*this)));
        methods.add_meta_method(MetaMethod::ToString, |_, this, ()| Ok(this.to_string()));
    }
}

impl UserData for ColorSequence {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field(MetaMethod::Type, "ColorSequence");
        fields.add_field_method_get("Keypoints", |_, this| Ok(this.keypoints.clone()));
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("Evaluate", |_, this, time: f32| Ok(this.evaluate(time)));
        methods.add_meta_method(MetaMethod::Eq, |_, this, other: Value| Ok(borrowed::<ColorSequence>(&other).as_ref() == Some(this)));
        methods.add_meta_method(MetaMethod::ToString, |_, this, ()| Ok(this.to_string()));
    }
}

impl UserData for NumberSequence {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field(MetaMethod::Type, "NumberSequence");
        fields.add_field_method_get("Keypoints", |_, this| Ok(this.keypoints.clone()));
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("Evaluate", |_, this, time: f32| Ok(this.evaluate(time)));
        methods.add_meta_method(MetaMethod::Eq, |_, this, other: Value| Ok(borrowed::<NumberSequence>(&other).as_ref() == Some(this)));
        methods.add_meta_method(MetaMethod::ToString, |_, this, ()| Ok(this.to_string()));
    }
}

macro_rules! from_lua_userdata {
    ($type:ty, $name:literal) => {
        impl mlua::FromLua for $type {
            fn from_lua(value: Value, _: &Lua) -> mlua::Result<Self> {
                borrowed::<$type>(&value).ok_or_else(|| conversion(&value, $name))
            }
        }
    };
}

from_lua_userdata!(Rect, "Rect");
from_lua_userdata!(ColorSequenceKeypoint, "ColorSequenceKeypoint");
from_lua_userdata!(NumberSequenceKeypoint, "NumberSequenceKeypoint");
from_lua_userdata!(ColorSequence, "ColorSequence");
from_lua_userdata!(NumberSequence, "NumberSequence");

fn keypoint_list<T: Clone + 'static>(value: &Value, name: &str) -> mlua::Result<Option<Vec<T>>> {
    let Value::Table(table) = value else {
        return Ok(None);
    };
    let mut keypoints = Vec::new();
    for entry in table.sequence_values::<Value>() {
        let entry = entry?;
        keypoints.push(borrowed::<T>(&entry).ok_or_else(|| Error::runtime(format!("expected a table of {name}s")))?);
    }
    Ok(Some(keypoints))
}

pub fn register(lua: &Lua) -> mlua::Result<()> {
    let globals = lua.globals();

    let rect = lua.create_table()?;
    rect.set(
        "new",
        lua.create_function(|_, args: Variadic<Value>| {
            if let (Some(min), Some(max)) = (args.first().and_then(borrowed::<Vector2>), args.get(1).and_then(borrowed::<Vector2>)) {
                return Ok(Rect::new(min, max));
            }
            let component = |index: usize| match args.get(index) {
                None | Some(Value::Nil) => Ok(0.0),
                other => number(other, "Rect.new"),
            };
            Ok(Rect::from_components(component(0)?, component(1)?, component(2)?, component(3)?))
        })?,
    )?;
    rect.set_readonly(true);
    globals.set("Rect", rect)?;

    let color_keypoint = lua.create_table()?;
    color_keypoint.set("new", lua.create_function(|_, (time, value): (f32, Color3)| Ok(ColorSequenceKeypoint { time, value }))?)?;
    color_keypoint.set_readonly(true);
    globals.set("ColorSequenceKeypoint", color_keypoint)?;

    let number_keypoint = lua.create_table()?;
    number_keypoint.set(
        "new",
        lua.create_function(|_, (time, value, envelope): (f32, f32, Option<f32>)| {
            Ok(NumberSequenceKeypoint { time, value, envelope: envelope.unwrap_or(0.0).max(0.0) })
        })?,
    )?;
    number_keypoint.set_readonly(true);
    globals.set("NumberSequenceKeypoint", number_keypoint)?;

    let color_sequence = lua.create_table()?;
    color_sequence.set(
        "new",
        lua.create_function(|_, args: Variadic<Value>| {
            let first = args.first().cloned().unwrap_or(Value::Nil);
            if let Some(keypoints) = keypoint_list::<ColorSequenceKeypoint>(&first, "ColorSequenceKeypoint")? {
                return ColorSequence::from_keypoints(keypoints).map_err(Error::runtime);
            }
            let start = borrowed::<Color3>(&first).ok_or_else(|| Error::runtime("ColorSequence.new expects a Color3, two Color3s or a table of keypoints"))?;
            let end = match args.get(1) {
                None | Some(Value::Nil) => start,
                Some(other) => borrowed::<Color3>(other).ok_or_else(|| Error::runtime("ColorSequence.new expects a Color3 as its second argument"))?,
            };
            Ok(ColorSequence::between(start, end))
        })?,
    )?;
    color_sequence.set_readonly(true);
    globals.set("ColorSequence", color_sequence)?;

    let number_sequence = lua.create_table()?;
    number_sequence.set(
        "new",
        lua.create_function(|_, args: Variadic<Value>| {
            let first = args.first().cloned().unwrap_or(Value::Nil);
            if let Some(keypoints) = keypoint_list::<NumberSequenceKeypoint>(&first, "NumberSequenceKeypoint")? {
                return NumberSequence::from_keypoints(keypoints).map_err(Error::runtime);
            }
            let start = number(Some(&first), "NumberSequence.new")?;
            let end = match args.get(1) {
                None | Some(Value::Nil) => start,
                other => number(other, "NumberSequence.new")?,
            };
            Ok(NumberSequence::between(start, end))
        })?,
    )?;
    number_sequence.set_readonly(true);
    globals.set("NumberSequence", number_sequence)
}

crate::luau_types!(crate::typedefs::TypeSection::Base, 24, r#"
declare extern type Rect with
	Min: Vector2
	Max: Vector2
	Width: number
	Height: number
end

declare extern type ColorSequenceKeypoint with
	Time: number
	Value: Color3
end

declare extern type NumberSequenceKeypoint with
	Time: number
	Value: number
	Envelope: number
end

declare extern type ColorSequence with
	Keypoints: { ColorSequenceKeypoint }
	function Evaluate(self, time: number): Color3
end

declare extern type NumberSequence with
	Keypoints: { NumberSequenceKeypoint }
	function Evaluate(self, time: number): number
end
"#);

crate::luau_types!(crate::typedefs::TypeSection::Globals, 13, r#"
declare Rect: {
	new: ((minX: number?, minY: number?, maxX: number?, maxY: number?) -> Rect) & ((min: Vector2, max: Vector2) -> Rect),
}

declare ColorSequenceKeypoint: {
	new: (time: number, color: Color3) -> ColorSequenceKeypoint,
}

declare NumberSequenceKeypoint: {
	new: (time: number, value: number, envelope: number?) -> NumberSequenceKeypoint,
}

declare ColorSequence: {
	new: ((color: Color3) -> ColorSequence) & ((start: Color3, finish: Color3) -> ColorSequence) & ((keypoints: { ColorSequenceKeypoint }) -> ColorSequence),
}

declare NumberSequence: {
	new: ((value: number) -> NumberSequence) & ((start: number, finish: number) -> NumberSequence) & ((keypoints: { NumberSequenceKeypoint }) -> NumberSequence),
}
"#);
