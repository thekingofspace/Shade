use mlua::{Error, Lua, MetaMethod, UserData, UserDataFields, UserDataMethods, Value, Variadic};

use crate::datatypes::Vector2;

fn vector2(value: &Value) -> Option<Vector2> {
    match value {
        Value::UserData(userdata) => userdata.borrow::<Vector2>().ok().map(|vector| *vector),
        _ => None,
    }
}

fn scalar(value: &Value) -> Option<f32> {
    match value {
        Value::Number(number) => Some(*number as f32),
        Value::Integer(number) => Some(*number as f32),
        _ => None,
    }
}

fn binary(operation: &'static str, left: Value, right: Value, combine: fn(Vector2, Vector2) -> Vector2) -> mlua::Result<Vector2> {
    let widen = |value: &Value| vector2(value).or_else(|| scalar(value).map(|n| Vector2::new(n, n)));
    match (widen(&left), widen(&right)) {
        (Some(a), Some(b)) if vector2(&left).is_some() || vector2(&right).is_some() => Ok(combine(a, b)),
        _ => Err(Error::runtime(format!("attempt to perform arithmetic ({operation}) on {} and {}", left.type_name(), right.type_name()))),
    }
}

impl UserData for Vector2 {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field(MetaMethod::Type, "Vector2");
        fields.add_field_method_get("X", |_, this| Ok(this.x));
        fields.add_field_method_get("Y", |_, this| Ok(this.y));
        fields.add_field_method_get("Magnitude", |_, this| Ok(this.magnitude()));
        fields.add_field_method_get("Unit", |_, this| Ok(this.unit()));
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("Abs", |_, this, ()| Ok(this.abs()));
        methods.add_method("Floor", |_, this, ()| Ok(this.floor()));
        methods.add_method("Ceil", |_, this, ()| Ok(this.ceil()));
        methods.add_method("Dot", |_, this, other: Vector2| Ok(this.dot(other)));
        methods.add_method("Cross", |_, this, other: Vector2| Ok(this.cross(other)));
        methods.add_method("Lerp", |_, this, (goal, alpha): (Vector2, f32)| Ok(this.lerp(goal, alpha)));
        methods.add_method("Max", |_, this, others: Variadic<Vector2>| Ok(others.iter().fold(*this, |result, other| result.max(*other))));
        methods.add_method("Min", |_, this, others: Variadic<Vector2>| Ok(others.iter().fold(*this, |result, other| result.min(*other))));
        methods.add_method("FuzzyEq", |_, this, (other, epsilon): (Vector2, Option<f32>)| Ok(this.fuzzy_eq(other, epsilon.unwrap_or(1e-5))));
        methods.add_meta_function(MetaMethod::Add, |_, (a, b): (Value, Value)| binary("add", a, b, |a, b| a + b));
        methods.add_meta_function(MetaMethod::Sub, |_, (a, b): (Value, Value)| binary("sub", a, b, |a, b| a - b));
        methods.add_meta_function(MetaMethod::Mul, |_, (a, b): (Value, Value)| binary("mul", a, b, |a, b| a * b));
        methods.add_meta_function(MetaMethod::Div, |_, (a, b): (Value, Value)| binary("div", a, b, |a, b| a / b));
        methods.add_meta_method(MetaMethod::Unm, |_, this, ()| Ok(-*this));
        methods.add_meta_method(MetaMethod::Eq, |_, this, other: Value| Ok(vector2(&other) == Some(*this)));
        methods.add_meta_method(MetaMethod::ToString, |_, this, ()| Ok(this.to_string()));
    }
}

impl mlua::FromLua for Vector2 {
    fn from_lua(value: Value, _: &Lua) -> mlua::Result<Self> {
        vector2(&value).ok_or_else(|| Error::FromLuaConversionError { from: value.type_name(), to: String::from("Vector2"), message: None })
    }
}

pub fn register(lua: &Lua) -> mlua::Result<()> {
    let library = lua.create_table()?;
    library.set("new", lua.create_function(|_, (x, y): (Option<f32>, Option<f32>)| Ok(Vector2::new(x.unwrap_or(0.0), y.unwrap_or(0.0))))?)?;
    library.set("zero", Vector2::ZERO)?;
    library.set("one", Vector2::ONE)?;
    library.set("xAxis", Vector2::X_AXIS)?;
    library.set("yAxis", Vector2::Y_AXIS)?;
    library.set_readonly(true);
    lua.globals().set("Vector2", library)
}

crate::luau_types!(crate::typedefs::TypeSection::Base, 22, r#"
declare extern type Vector2 with
	X: number
	Y: number
	Magnitude: number
	Unit: Vector2
	function Abs(self): Vector2
	function Floor(self): Vector2
	function Ceil(self): Vector2
	function Dot(self, other: Vector2): number
	function Cross(self, other: Vector2): number
	function Lerp(self, goal: Vector2, alpha: number): Vector2
	function Max(self, ...: Vector2): Vector2
	function Min(self, ...: Vector2): Vector2
	function FuzzyEq(self, other: Vector2, epsilon: number?): boolean
	function __add(self, other: Vector2): Vector2
	function __sub(self, other: Vector2): Vector2
	function __mul(self, other: Vector2 | number): Vector2
	function __div(self, other: Vector2 | number): Vector2
	function __unm(self): Vector2
end
"#);

crate::luau_types!(crate::typedefs::TypeSection::Globals, 11, r#"
declare Vector2: {
	new: (x: number?, y: number?) -> Vector2,
	zero: Vector2,
	one: Vector2,
	xAxis: Vector2,
	yAxis: Vector2,
}
"#);
