use mlua::{Error, Function, Lua};

use crate::datatypes::Vector3;
use crate::instance::Instance;
use crate::instance::overlap::{base_layer, is_layer, is_overlap_box, layers, owning_box};

fn overlap_box(instance: &Instance) -> mlua::Result<()> {
    if is_overlap_box(instance) { Ok(()) } else { Err(Error::runtime(format!("{} is not an OverlapBox", instance.full_name()))) }
}

fn layer(instance: &Instance) -> mlua::Result<()> {
    if is_layer(instance) { Ok(()) } else { Err(Error::runtime(format!("{} is not a LayerInstance", instance.full_name()))) }
}

fn finite(position: Vector3, method: &str) -> mlua::Result<bevy::math::Vec3> {
    let point = position.to_vec3();
    if point.is_finite() { Ok(point) } else { Err(Error::runtime(format!("{method} expects a finite position"))) }
}

pub fn overlap_box_methods(lua: &Lua) -> mlua::Result<Vec<(&'static str, Function)>> {
    Ok(vec![
        (
            "GetBaseLayer",
            lua.create_function(|_, this: Instance| {
                overlap_box(&this)?;
                Ok(base_layer(&this))
            })?,
        ),
        (
            "GetLayers",
            lua.create_function(|_, this: Instance| {
                overlap_box(&this)?;
                Ok(layers(&this))
            })?,
        ),
        (
            "GetLayerAt",
            lua.create_function(|_, (this, position): (Instance, Vector3)| {
                overlap_box(&this)?;
                Ok(crate::overlap_box::layer_at(&this, finite(position, "GetLayerAt")?))
            })?,
        ),
        (
            "IsPointVisible",
            lua.create_function(|_, (this, part, position): (Instance, Instance, Vector3)| {
                overlap_box(&this)?;
                if !part.is_descendant_of(&this) {
                    return Err(Error::runtime(format!("{} is not inside {}", part.full_name(), this.full_name())));
                }
                Ok(crate::overlap_box::point_visible(&part, finite(position, "IsPointVisible")?))
            })?,
        ),
    ])
}

pub fn layer_methods(lua: &Lua) -> mlua::Result<Vec<(&'static str, Function)>> {
    Ok(vec![
        (
            "ContainsPoint",
            lua.create_function(|_, (this, position): (Instance, Vector3)| {
                layer(&this)?;
                Ok(crate::overlap_box::layer_contains(&this, finite(position, "ContainsPoint")?))
            })?,
        ),
        (
            "IsVisibleAt",
            lua.create_function(|_, (this, position): (Instance, Vector3)| {
                layer(&this)?;
                let point = finite(position, "IsVisibleAt")?;
                Ok(owning_box(&this).and_then(|overlap| crate::overlap_box::layer_at(&overlap, point)).as_ref() == Some(&this))
            })?,
        ),
    ])
}

crate::luau_types!(crate::typedefs::TypeSection::ClassMembers("OverlapBox"), 0, r#"
function GetBaseLayer(self): LayerInstance
function GetLayers(self): { LayerInstance }
function GetLayerAt(self, position: Vector3): LayerInstance?
function IsPointVisible(self, part: BasePart, position: Vector3): boolean
"#);

crate::luau_types!(crate::typedefs::TypeSection::ClassMembers("LayerInstance"), 0, r#"
function ContainsPoint(self, position: Vector3): boolean
function IsVisibleAt(self, position: Vector3): boolean
"#);
