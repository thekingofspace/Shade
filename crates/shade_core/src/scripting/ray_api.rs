use mlua::{Error, Lua, MetaMethod, UserData, UserDataFields, UserDataMethods, Value};

use crate::datatypes::Vector3;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ray {
    pub origin: Vector3,
    pub direction: Vector3,
}

impl Ray {
    pub fn new(origin: Vector3, direction: Vector3) -> Self {
        Self { origin, direction }
    }

    pub fn unit(self) -> Self {
        let length = self.direction.magnitude();
        let direction = if length > 1e-6 { self.direction * (1.0 / length) } else { self.direction };
        Self { origin: self.origin, direction }
    }

    pub fn closest_point(self, point: Vector3) -> Vector3 {
        let unit = self.unit().direction;
        let along = (point - self.origin).dot(unit).max(0.0);
        self.origin + unit * along
    }

    pub fn distance(self, point: Vector3) -> f32 {
        (point - self.closest_point(point)).magnitude()
    }
}

impl UserData for Ray {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field(MetaMethod::Type, "Ray");
        fields.add_field_method_get("Origin", |_, this| Ok(this.origin));
        fields.add_field_method_get("Direction", |_, this| Ok(this.direction));
        fields.add_field_method_get("Unit", |_, this| Ok(this.unit()));
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("ClosestPoint", |_, this, point: Vector3| Ok(this.closest_point(point)));
        methods.add_method("Distance", |_, this, point: Vector3| Ok(this.distance(point)));
        methods.add_meta_method(MetaMethod::Eq, |_, this, other: Value| Ok(ray(&other).is_some_and(|other| other == *this)));
        methods.add_meta_method(MetaMethod::ToString, |_, this, ()| {
            Ok(format!(
                "{{{}, {}, {}}}, {{{}, {}, {}}}",
                this.origin.x, this.origin.y, this.origin.z, this.direction.x, this.direction.y, this.direction.z
            ))
        });
    }
}

fn ray(value: &Value) -> Option<Ray> {
    match value {
        Value::UserData(userdata) => userdata.borrow::<Ray>().ok().map(|ray| *ray),
        _ => None,
    }
}

impl mlua::FromLua for Ray {
    fn from_lua(value: Value, _: &Lua) -> mlua::Result<Self> {
        ray(&value).ok_or_else(|| Error::FromLuaConversionError { from: value.type_name(), to: String::from("Ray"), message: None })
    }
}

pub fn register(lua: &Lua) -> mlua::Result<()> {
    let library = lua.create_table()?;
    library.set(
        "new",
        lua.create_function(|_, (origin, direction): (Option<Vector3>, Option<Vector3>)| {
            Ok(Ray::new(origin.unwrap_or(Vector3::ZERO), direction.unwrap_or(Vector3::ZERO)))
        })?,
    )?;
    library.set_readonly(true);
    lua.globals().set("Ray", library)
}

crate::luau_types!(crate::typedefs::TypeSection::Base, 23, r#"
declare extern type Ray with
	Origin: Vector3
	Direction: Vector3
	Unit: Ray
	function ClosestPoint(self, point: Vector3): Vector3
	function Distance(self, point: Vector3): number
end
"#);

crate::luau_types!(crate::typedefs::TypeSection::Globals, 12, r#"
declare Ray: {
	new: (origin: Vector3?, direction: Vector3?) -> Ray,
}
"#);
