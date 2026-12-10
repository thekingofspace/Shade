use bevy::math::Quat;
use mlua::{Error, Lua, MetaMethod, MultiValue, Table, UserData, UserDataFields, UserDataMethods, Value, Variadic};

use crate::datatypes::{CFrame, Color3, Vector3};

const DEFAULT_EPSILON: f32 = 1e-5;

fn number(value: &Value) -> Option<f32> {
    match value {
        Value::Number(number) => Some(*number as f32),
        Value::Integer(number) => Some(*number as f32),
        _ => None,
    }
}

fn vector(value: &Value) -> Option<Vector3> {
    match value {
        Value::UserData(userdata) => userdata.borrow::<Vector3>().ok().map(|vector| *vector),
        _ => None,
    }
}

fn cframe(value: &Value) -> Option<CFrame> {
    match value {
        Value::UserData(userdata) => userdata.borrow::<CFrame>().ok().map(|cframe| *cframe),
        _ => None,
    }
}

fn arithmetic_error(operation: &str, left: &Value, right: &Value) -> Error {
    Error::runtime(format!(
        "attempt to perform arithmetic ({operation}) on {} and {}",
        type_name(left),
        type_name(right)
    ))
}

fn type_name(value: &Value) -> String {
    if vector(value).is_some() {
        "Vector3".into()
    } else if cframe(value).is_some() {
        "CFrame".into()
    } else {
        value.type_name().into()
    }
}

fn vector_binary(
    operation: &'static str,
    left: Value,
    right: Value,
    combine: fn(Vector3, Vector3) -> Vector3,
) -> mlua::Result<Vector3> {
    let as_vector = |value: &Value| vector(value).or_else(|| number(value).map(|n| Vector3::new(n, n, n)));
    match (as_vector(&left), as_vector(&right)) {
        (Some(a), Some(b)) if vector(&left).is_some() || vector(&right).is_some() => Ok(combine(a, b)),
        _ => Err(arithmetic_error(operation, &left, &right)),
    }
}

impl UserData for Vector3 {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field(MetaMethod::Type, "Vector3");
        fields.add_field_method_get("X", |_, this| Ok(this.x));
        fields.add_field_method_get("Y", |_, this| Ok(this.y));
        fields.add_field_method_get("Z", |_, this| Ok(this.z));
        fields.add_field_method_get("Magnitude", |_, this| Ok(this.magnitude()));
        fields.add_field_method_get("Unit", |_, this| Ok(this.unit()));
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("Abs", |_, this, ()| Ok(this.abs()));
        methods.add_method("Ceil", |_, this, ()| Ok(this.ceil()));
        methods.add_method("Floor", |_, this, ()| Ok(this.floor()));
        methods.add_method("Sign", |_, this, ()| Ok(this.sign()));
        methods.add_method("Cross", |_, this, other: Vector3| Ok(this.cross(other)));
        methods.add_method("Dot", |_, this, other: Vector3| Ok(this.dot(other)));
        methods.add_method("Angle", |_, this, (other, axis): (Vector3, Option<Vector3>)| Ok(this.angle(other, axis)));
        methods.add_method("Lerp", |_, this, (goal, alpha): (Vector3, f32)| Ok(this.lerp(goal, alpha)));
        methods.add_method("Max", |_, this, others: Variadic<Vector3>| {
            Ok(others.iter().fold(*this, |result, other| result.max(*other)))
        });
        methods.add_method("Min", |_, this, others: Variadic<Vector3>| {
            Ok(others.iter().fold(*this, |result, other| result.min(*other)))
        });
        methods.add_method("FuzzyEq", |_, this, (other, epsilon): (Vector3, Option<f32>)| {
            Ok(this.fuzzy_eq(other, epsilon.unwrap_or(DEFAULT_EPSILON)))
        });
        methods.add_meta_function(MetaMethod::Add, |_, (a, b): (Value, Value)| vector_binary("add", a, b, |a, b| a + b));
        methods.add_meta_function(MetaMethod::Sub, |_, (a, b): (Value, Value)| vector_binary("sub", a, b, |a, b| a - b));
        methods.add_meta_function(MetaMethod::Mul, |_, (a, b): (Value, Value)| vector_binary("mul", a, b, |a, b| a * b));
        methods.add_meta_function(MetaMethod::Div, |_, (a, b): (Value, Value)| vector_binary("div", a, b, |a, b| a / b));
        methods.add_meta_function(MetaMethod::IDiv, |_, (a, b): (Value, Value)| {
            vector_binary("idiv", a, b, |a, b| (a / b).floor())
        });
        methods.add_meta_method(MetaMethod::Unm, |_, this, ()| Ok(-*this));
        methods.add_meta_method(MetaMethod::Eq, |_, this, other: Value| Ok(vector(&other) == Some(*this)));
        methods.add_meta_method(MetaMethod::ToString, |_, this, ()| Ok(this.to_string()));
    }
}

impl UserData for CFrame {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field(MetaMethod::Type, "CFrame");
        fields.add_field_method_get("Position", |_, this| Ok(this.position()));
        fields.add_field_method_get("Rotation", |_, this| Ok(this.rotation_only()));
        fields.add_field_method_get("X", |_, this| Ok(this.position.x));
        fields.add_field_method_get("Y", |_, this| Ok(this.position.y));
        fields.add_field_method_get("Z", |_, this| Ok(this.position.z));
        fields.add_field_method_get("LookVector", |_, this| Ok(this.look_vector()));
        fields.add_field_method_get("RightVector", |_, this| Ok(this.right_vector()));
        fields.add_field_method_get("UpVector", |_, this| Ok(this.up_vector()));
        fields.add_field_method_get("XVector", |_, this| Ok(this.x_vector()));
        fields.add_field_method_get("YVector", |_, this| Ok(this.y_vector()));
        fields.add_field_method_get("ZVector", |_, this| Ok(this.z_vector()));
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("Inverse", |_, this, ()| Ok(this.inverse()));
        methods.add_method("Lerp", |_, this, (goal, alpha): (CFrame, f32)| Ok(this.lerp(&goal, alpha)));
        methods.add_method("Orthonormalize", |_, this, ()| Ok(this.orthonormalize()));
        methods.add_method("ToWorldSpace", |_, this, others: Variadic<CFrame>| {
            Ok(Variadic::from_iter(others.iter().map(|other| this.to_world_space(other))))
        });
        methods.add_method("ToObjectSpace", |_, this, others: Variadic<CFrame>| {
            Ok(Variadic::from_iter(others.iter().map(|other| this.to_object_space(other))))
        });
        methods.add_method("PointToWorldSpace", |_, this, points: Variadic<Vector3>| {
            Ok(Variadic::from_iter(points.iter().map(|point| this.point_to_world_space(*point))))
        });
        methods.add_method("PointToObjectSpace", |_, this, points: Variadic<Vector3>| {
            Ok(Variadic::from_iter(points.iter().map(|point| this.point_to_object_space(*point))))
        });
        methods.add_method("VectorToWorldSpace", |_, this, vectors: Variadic<Vector3>| {
            Ok(Variadic::from_iter(vectors.iter().map(|vector| this.vector_to_world_space(*vector))))
        });
        methods.add_method("VectorToObjectSpace", |_, this, vectors: Variadic<Vector3>| {
            Ok(Variadic::from_iter(vectors.iter().map(|vector| this.vector_to_object_space(*vector))))
        });
        methods.add_method("GetComponents", |_, this, ()| Ok(Variadic::from_iter(this.components())));
        methods.add_method("components", |_, this, ()| Ok(Variadic::from_iter(this.components())));
        methods.add_method("ToEulerAnglesXYZ", |_, this, ()| Ok(this.to_euler_angles_xyz()));
        methods.add_method("ToEulerAnglesYXZ", |_, this, ()| Ok(this.to_euler_angles_yxz()));
        methods.add_method("ToOrientation", |_, this, ()| Ok(this.to_orientation()));
        methods.add_method("ToAxisAngle", |_, this, ()| Ok(this.to_axis_angle()));
        methods.add_method("FuzzyEq", |_, this, (other, epsilon): (CFrame, Option<f32>)| {
            Ok(this.fuzzy_eq(&other, epsilon.unwrap_or(DEFAULT_EPSILON)))
        });
        methods.add_meta_function(MetaMethod::Mul, |lua, (a, b): (Value, Value)| {
            let Some(left) = cframe(&a) else {
                return Err(arithmetic_error("mul", &a, &b));
            };
            if let Some(right) = cframe(&b) {
                return Ok(Value::UserData(lua.create_userdata(left * right)?));
            }
            match vector(&b) {
                Some(right) => Ok(Value::UserData(lua.create_userdata(left * right)?)),
                None => Err(arithmetic_error("mul", &a, &b)),
            }
        });
        methods.add_meta_function(MetaMethod::Add, |_, (a, b): (Value, Value)| match (cframe(&a), vector(&b)) {
            (Some(a), Some(b)) => Ok(a + b),
            _ => Err(arithmetic_error("add", &a, &b)),
        });
        methods.add_meta_function(MetaMethod::Sub, |_, (a, b): (Value, Value)| match (cframe(&a), vector(&b)) {
            (Some(a), Some(b)) => Ok(a - b),
            _ => Err(arithmetic_error("sub", &a, &b)),
        });
        methods.add_meta_method(MetaMethod::Eq, |_, this, other: Value| Ok(cframe(&other) == Some(*this)));
        methods.add_meta_method(MetaMethod::ToString, |_, this, ()| Ok(this.to_string()));
    }
}

impl UserData for Color3 {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field(MetaMethod::Type, "Color3");
        fields.add_field_method_get("R", |_, this| Ok(this.r));
        fields.add_field_method_get("G", |_, this| Ok(this.g));
        fields.add_field_method_get("B", |_, this| Ok(this.b));
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("Lerp", |_, this, (goal, alpha): (Color3, f32)| Ok(this.lerp(goal, alpha)));
        methods.add_method("ToHex", |_, this, ()| Ok(this.to_hex()));
        methods.add_method("ToHSV", |_, this, ()| Ok(this.to_hsv()));
        methods.add_meta_method(MetaMethod::Eq, |_, this, other: Value| {
            Ok(matches!(&other, Value::UserData(userdata) if userdata.borrow::<Color3>().is_ok_and(|other| *other == *this)))
        });
        methods.add_meta_method(MetaMethod::ToString, |_, this, ()| Ok(this.to_string()));
    }
}

fn cframe_new(lua: &Lua, args: MultiValue) -> mlua::Result<CFrame> {
    let values: Vec<Value> = args.into_iter().collect();
    let numbers: Option<Vec<f32>> = values.iter().map(number).collect();
    match (values.len(), numbers) {
        (0, _) => Ok(CFrame::IDENTITY),
        (1, _) => vector(&values[0]).map(CFrame::new).ok_or_else(|| Error::runtime("CFrame.new expects a Vector3")),
        (2, _) => match (vector(&values[0]), vector(&values[1])) {
            (Some(at), Some(target)) => Ok(CFrame::look_at(at, target, Vector3::Y_AXIS)),
            _ => Err(Error::runtime("CFrame.new expects two Vector3 values")),
        },
        (3, Some(n)) => Ok(CFrame::from_position(n[0], n[1], n[2])),
        (7, Some(n)) => Ok(CFrame::from_quaternion(
            Vector3::new(n[0], n[1], n[2]),
            Quat::from_xyzw(n[3], n[4], n[5], n[6]),
        )),
        (12, Some(n)) => Ok(CFrame::from_array(n.try_into().expect("length checked above"))),
        (count, _) => {
            let _ = lua;
            Err(Error::runtime(format!("invalid number of arguments to CFrame.new: {count}")))
        }
    }
}

fn readonly(table: Table) -> Table {
    table.set_readonly(true);
    table
}

pub fn register(lua: &Lua) -> mlua::Result<()> {
    let globals = lua.globals();

    let vector3 = lua.create_table()?;
    vector3.set(
        "new",
        lua.create_function(|_, (x, y, z): (Option<f32>, Option<f32>, Option<f32>)| {
            Ok(Vector3::new(x.unwrap_or(0.0), y.unwrap_or(0.0), z.unwrap_or(0.0)))
        })?,
    )?;
    vector3.set("zero", Vector3::ZERO)?;
    vector3.set("one", Vector3::ONE)?;
    vector3.set("xAxis", Vector3::X_AXIS)?;
    vector3.set("yAxis", Vector3::Y_AXIS)?;
    vector3.set("zAxis", Vector3::Z_AXIS)?;
    globals.set("Vector3", readonly(vector3))?;

    let cframe_table = lua.create_table()?;
    cframe_table.set("new", lua.create_function(cframe_new)?)?;
    cframe_table.set("identity", CFrame::IDENTITY)?;
    cframe_table.set(
        "lookAt",
        lua.create_function(|_, (at, target, up): (Vector3, Vector3, Option<Vector3>)| {
            Ok(CFrame::look_at(at, target, up.unwrap_or(Vector3::Y_AXIS)))
        })?,
    )?;
    let angles = lua.create_function(|_, (rx, ry, rz): (Option<f32>, Option<f32>, Option<f32>)| {
        Ok(CFrame::from_euler_angles_xyz(rx.unwrap_or(0.0), ry.unwrap_or(0.0), rz.unwrap_or(0.0)))
    })?;
    cframe_table.set("Angles", angles.clone())?;
    cframe_table.set("fromEulerAnglesXYZ", angles)?;
    let orientation = lua.create_function(|_, (rx, ry, rz): (Option<f32>, Option<f32>, Option<f32>)| {
        Ok(CFrame::from_euler_angles_yxz(rx.unwrap_or(0.0), ry.unwrap_or(0.0), rz.unwrap_or(0.0)))
    })?;
    cframe_table.set("fromEulerAnglesYXZ", orientation.clone())?;
    cframe_table.set("fromOrientation", orientation)?;
    cframe_table.set(
        "fromAxisAngle",
        lua.create_function(|_, (axis, angle): (Vector3, f32)| Ok(CFrame::from_axis_angle(axis, angle)))?,
    )?;
    cframe_table.set(
        "fromMatrix",
        lua.create_function(|_, (position, x, y, z): (Vector3, Vector3, Vector3, Option<Vector3>)| {
            Ok(CFrame::from_matrix(position, x, y, z))
        })?,
    )?;
    globals.set("CFrame", readonly(cframe_table))?;

    let color3 = lua.create_table()?;
    color3.set(
        "new",
        lua.create_function(|_, (r, g, b): (Option<f32>, Option<f32>, Option<f32>)| {
            Ok(Color3::new(r.unwrap_or(0.0), g.unwrap_or(0.0), b.unwrap_or(0.0)))
        })?,
    )?;
    color3.set(
        "fromRGB",
        lua.create_function(|_, (r, g, b): (Option<f32>, Option<f32>, Option<f32>)| {
            Ok(Color3::from_rgb(r.unwrap_or(0.0), g.unwrap_or(0.0), b.unwrap_or(0.0)))
        })?,
    )?;
    color3.set("fromHSV", lua.create_function(|_, (h, s, v): (f32, f32, f32)| Ok(Color3::from_hsv(h, s, v)))?)?;
    color3.set(
        "fromHex",
        lua.create_function(|_, hex: String| {
            Color3::from_hex(&hex).ok_or_else(|| Error::runtime(format!("{hex} is not a valid hex color")))
        })?,
    )?;
    globals.set("Color3", readonly(color3))?;
    Ok(())
}

crate::luau_types!(crate::typedefs::TypeSection::Base, 20, r#"
declare extern type Vector3 with
	X: number
	Y: number
	Z: number
	Magnitude: number
	Unit: Vector3
	function Abs(self): Vector3
	function Ceil(self): Vector3
	function Floor(self): Vector3
	function Sign(self): Vector3
	function Cross(self, other: Vector3): Vector3
	function Dot(self, other: Vector3): number
	function Angle(self, other: Vector3, axis: Vector3?): number
	function Lerp(self, goal: Vector3, alpha: number): Vector3
	function Max(self, ...: Vector3): Vector3
	function Min(self, ...: Vector3): Vector3
	function FuzzyEq(self, other: Vector3, epsilon: number?): boolean
	function __add(self, other: Vector3): Vector3
	function __sub(self, other: Vector3): Vector3
	function __mul(self, other: Vector3 | number): Vector3
	function __div(self, other: Vector3 | number): Vector3
	function __idiv(self, other: Vector3 | number): Vector3
	function __unm(self): Vector3
end

declare extern type CFrame with
	Position: Vector3
	Rotation: CFrame
	X: number
	Y: number
	Z: number
	LookVector: Vector3
	RightVector: Vector3
	UpVector: Vector3
	XVector: Vector3
	YVector: Vector3
	ZVector: Vector3
	function Inverse(self): CFrame
	function Lerp(self, goal: CFrame, alpha: number): CFrame
	function Orthonormalize(self): CFrame
	function ToWorldSpace(self, ...: CFrame): ...CFrame
	function ToObjectSpace(self, ...: CFrame): ...CFrame
	function PointToWorldSpace(self, ...: Vector3): ...Vector3
	function PointToObjectSpace(self, ...: Vector3): ...Vector3
	function VectorToWorldSpace(self, ...: Vector3): ...Vector3
	function VectorToObjectSpace(self, ...: Vector3): ...Vector3
	function GetComponents(self): (number, number, number, number, number, number, number, number, number, number, number, number)
	function components(self): (number, number, number, number, number, number, number, number, number, number, number, number)
	function ToEulerAnglesXYZ(self): (number, number, number)
	function ToEulerAnglesYXZ(self): (number, number, number)
	function ToOrientation(self): (number, number, number)
	function ToAxisAngle(self): (Vector3, number)
	function FuzzyEq(self, other: CFrame, epsilon: number?): boolean
	function __add(self, other: Vector3): CFrame
	function __sub(self, other: Vector3): CFrame
	function __mul(self, other: CFrame): CFrame
	function __mul(self, other: Vector3): Vector3
end
"#);

crate::luau_types!(crate::typedefs::TypeSection::Globals, 10, r#"
declare Vector3: {
	new: (x: number?, y: number?, z: number?) -> Vector3,
	zero: Vector3,
	one: Vector3,
	xAxis: Vector3,
	yAxis: Vector3,
	zAxis: Vector3,
}

declare CFrame: {
	new: (() -> CFrame)
		& ((position: Vector3) -> CFrame)
		& ((position: Vector3, lookAt: Vector3) -> CFrame)
		& ((x: number, y: number, z: number) -> CFrame)
		& ((x: number, y: number, z: number, qX: number, qY: number, qZ: number, qW: number) -> CFrame)
		& ((x: number, y: number, z: number, R00: number, R01: number, R02: number, R10: number, R11: number, R12: number, R20: number, R21: number, R22: number) -> CFrame),
	identity: CFrame,
	lookAt: (at: Vector3, lookAt: Vector3, up: Vector3?) -> CFrame,
	Angles: (rx: number?, ry: number?, rz: number?) -> CFrame,
	fromEulerAnglesXYZ: (rx: number?, ry: number?, rz: number?) -> CFrame,
	fromEulerAnglesYXZ: (rx: number?, ry: number?, rz: number?) -> CFrame,
	fromOrientation: (rx: number?, ry: number?, rz: number?) -> CFrame,
	fromAxisAngle: (axis: Vector3, angle: number) -> CFrame,
	fromMatrix: (position: Vector3, vX: Vector3, vY: Vector3, vZ: Vector3?) -> CFrame,
}
"#);

crate::luau_types!(crate::typedefs::TypeSection::Base, 25, r#"
declare extern type Color3 with
	R: number
	G: number
	B: number
	function Lerp(self, goal: Color3, alpha: number): Color3
	function ToHex(self): string
	function ToHSV(self): (number, number, number)
end
"#);

crate::luau_types!(crate::typedefs::TypeSection::Globals, 12, r#"
declare Color3: {
	--![TakeColor(Unit)]
	new: (r: number?, g: number?, b: number?) -> Color3,
	--![TakeColor]
	fromRGB: (r: number?, g: number?, b: number?) -> Color3,
	--![TakeColor(HSV)]
	fromHSV: (h: number, s: number, v: number) -> Color3,
	--![TakeColor(Hex)]
	fromHex: (hex: string) -> Color3,
}
"#);
