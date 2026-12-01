use mlua::{Error, Function, Lua};

use crate::instance::nanite::{IGNORE_ATTRIBUTE, QUALITY_ATTRIBUTE, ignored, innermost_group, quality_override, read_settings};
use crate::instance::parts::BasePartState;
use crate::instance::{Instance, Variant};
use crate::nanite::NaniteSettings;

fn settings(group: &Instance) -> mlua::Result<NaniteSettings> {
    read_settings(group, NaniteSettings::from_state).ok_or_else(|| Error::runtime(format!("{} is not a NaniteGroup", group.full_name())))
}

fn owned(group: &Instance, part: &Instance) -> mlua::Result<()> {
    if part.is_a("BasePart") && part.class_name() != "Union" && innermost_group(part).as_ref() == Some(group) {
        return Ok(());
    }
    Err(Error::runtime(format!("{} is not a member of {}", part.full_name(), group.full_name())))
}

fn member_quality(group: &Instance, part: &Instance) -> mlua::Result<(u8, f32)> {
    owned(group, part)?;
    let settings = settings(group)?;
    let mesh = part.is_a("MeshPart");
    if !settings.enabled || ignored(part) || !settings.affects(mesh) {
        return Ok((0, 1.0));
    }
    if let Some((owner, quality)) = crate::nanite::table().quality(part.ptr_id())
        && owner == group.ptr_id()
    {
        return Ok((quality.level, quality.quality));
    }
    if let Some(quality) = quality_override(part) {
        return Ok((settings.level_for_quality(quality), quality));
    }
    let quality = settings.start_quality();
    Ok((settings.level_for_quality(quality), quality))
}

pub fn nanite_methods(lua: &Lua) -> mlua::Result<Vec<(&'static str, Function)>> {
    Ok(vec![
        ("GetQuality", lua.create_function(|_, (this, part): (Instance, Instance)| Ok(member_quality(&this, &part)?.1 as f64))?),
        ("GetLevel", lua.create_function(|_, (this, part): (Instance, Instance)| Ok(member_quality(&this, &part)?.0 as f64))?),
        (
            "GetQualityAt",
            lua.create_function(|_, (this, distance): (Instance, f64)| {
                let settings = settings(&this)?;
                Ok(settings.manual.unwrap_or_else(|| settings.quality_at(distance as f32)) as f64)
            })?,
        ),
        (
            "GetDistance",
            lua.create_function(|_, (this, part): (Instance, Instance)| {
                let position = part
                    .with_state(|state: &BasePartState| state.cframe.position)
                    .ok_or_else(|| Error::runtime(format!("GetDistance expects a BasePart, got a {}", part.class_name())))?;
                Ok(crate::nanite::tracker_position(&this).map(|tracker| tracker.distance(position) as f64).unwrap_or(f64::INFINITY))
            })?,
        ),
        ("GetMembers", lua.create_function(|_, this: Instance| Ok(crate::nanite::members(&this)))?),
        (
            "Refresh",
            lua.create_function(|_, this: Instance| {
                crate::nanite::table().request_refresh(this.ptr_id());
                Ok(())
            })?,
        ),
        (
            "SetPartQuality",
            lua.create_function(|_, (this, part, quality): (Instance, Instance, Option<f64>)| {
                owned(&this, &part)?;
                let value = match quality {
                    Some(quality) if !quality.is_finite() => return Err(Error::runtime("SetPartQuality expects a number from 0 to 1, or nil")),
                    Some(quality) => Variant::Number(quality.clamp(0.0, 1.0)),
                    None => Variant::Nil,
                };
                part.set_attribute(QUALITY_ATTRIBUTE, value).map_err(super::instance_api::to_lua_error)
            })?,
        ),
        (
            "GetPartQuality",
            lua.create_function(|_, (this, part): (Instance, Instance)| {
                owned(&this, &part)?;
                Ok(quality_override(&part).map(|quality| quality as f64))
            })?,
        ),
        (
            "SetPartIgnored",
            lua.create_function(|_, (this, part, ignore): (Instance, Instance, bool)| {
                owned(&this, &part)?;
                part.set_attribute(IGNORE_ATTRIBUTE, if ignore { Variant::Bool(true) } else { Variant::Nil }).map_err(super::instance_api::to_lua_error)
            })?,
        ),
    ])
}

crate::luau_types!(crate::typedefs::TypeSection::ClassMembers("NaniteGroup"), 0, r#"
function GetQuality(self, part: BasePart): number
function GetLevel(self, part: BasePart): number
function GetQualityAt(self, distance: number): number
function GetDistance(self, part: BasePart): number
function GetMembers(self): { BasePart }
function Refresh(self): ()
function SetPartQuality(self, part: BasePart, quality: number?): ()
function GetPartQuality(self, part: BasePart): number?
function SetPartIgnored(self, part: BasePart, ignored: boolean): ()
"#);
