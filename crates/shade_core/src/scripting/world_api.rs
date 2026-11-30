use crate::render::queries::{QueryKind, QueryRequest};
use mlua::{Function, Lua, Table, Value};

use super::instance_api::to_lua_error;
use crate::datatypes::{CFrame, Vector3};
use crate::enums::EnumItem;
use crate::instance::{BasePart, ClassHandle, Instance, InstanceError, Model, TimeOfDay};
use crate::raycast::{FilterMode, RayFilter, raycast};

fn filter_mode(value: Value) -> mlua::Result<FilterMode> {
    let name = match &value {
        Value::Nil => return Ok(FilterMode::Exclude),
        Value::String(text) => text.to_str()?.to_string(),
        Value::UserData(data) => data.borrow::<EnumItem>()?.name().to_string(),
        other => return Err(mlua::Error::runtime(format!("FilterType must be \"Include\" or \"Exclude\", got {}", other.type_name()))),
    };
    match name.as_str() {
        "Include" | "Whitelist" => Ok(FilterMode::Include),
        "Exclude" | "Blacklist" => Ok(FilterMode::Exclude),
        other => Err(mlua::Error::runtime(format!("Unknown FilterType {other}"))),
    }
}

fn ray_filter(params: Option<Table>) -> mlua::Result<RayFilter> {
    let Some(params) = params else {
        return Ok(RayFilter::default());
    };
    let instances = match params.get::<Option<Table>>("FilterDescendantsInstances")? {
        Some(list) => list.sequence_values::<Instance>().collect::<mlua::Result<Vec<_>>>()?,
        None => Vec::new(),
    };
    Ok(RayFilter {
        instances,
        mode: filter_mode(params.get("FilterType")?)?,
        respect_can_collide: params.get::<Option<bool>>("RespectCanCollide")?.unwrap_or(false),
        include_hidden: params.get::<Option<bool>>("IncludeTransparent")?.unwrap_or(false),
        ignore_can_query: false,
    })
}

fn overlap_filter(params: Option<Table>) -> mlua::Result<crate::overlap::OverlapFilter> {
    let Some(params) = params else {
        return Ok(crate::overlap::OverlapFilter::default());
    };
    let instances = match params.get::<Option<Table>>("FilterDescendantsInstances")? {
        Some(list) => list.sequence_values::<Instance>().collect::<mlua::Result<Vec<_>>>()?,
        None => Vec::new(),
    };
    let max_parts = params.get::<Option<f64>>("MaxParts")?.unwrap_or(0.0).max(0.0) as usize;
    let collision_group = params.get::<Option<String>>("CollisionGroup")?.filter(|group| !group.is_empty());
    Ok(crate::overlap::OverlapFilter {
        instances,
        mode: filter_mode(params.get("FilterType")?)?,
        respect_can_collide: params.get::<Option<bool>>("RespectCanCollide")?.unwrap_or(false),
        max_parts,
        collision_group,
    })
}

pub fn create_overlap_params(lua: &Lua) -> mlua::Result<Table> {
    let library = lua.create_table()?;
    library.set(
        "new",
        lua.create_function(|lua, ()| {
            let params = lua.create_table()?;
            params.set("FilterDescendantsInstances", lua.create_table()?)?;
            params.set("FilterType", "Exclude")?;
            params.set("RespectCanCollide", false)?;
            params.set("MaxParts", 0)?;
            params.set("CollisionGroup", "Default")?;
            Ok(params)
        })?,
    )?;
    Ok(library)
}

pub fn create_raycast_params(lua: &Lua) -> mlua::Result<Table> {
    let library = lua.create_table()?;
    library.set(
        "new",
        lua.create_function(|lua, ()| {
            let params = lua.create_table()?;
            params.set("FilterDescendantsInstances", lua.create_table()?)?;
            params.set("FilterType", "Exclude")?;
            params.set("RespectCanCollide", false)?;
            params.set("IncludeTransparent", false)?;
            Ok(params)
        })?,
    )?;
    Ok(library)
}

pub fn area_query<A: mlua::FromLuaMulti + 'static>(lua: &Lua, build: impl Fn(A) -> mlua::Result<QueryKind> + Send + 'static) -> mlua::Result<Function> {
    super::async_function(lua, move |args: A| {
        let request = build(args).map(|kind| {
            let (sender, receiver) = tokio::sync::oneshot::channel::<Vec<Instance>>();
            crate::render::queries::submit(QueryRequest {
                kind,
                reply: Box::new(move |found| {
                    let _ = sender.send(found);
                }),
            });
            receiver
        });
        async move { request?.await.map_err(|_| mlua::Error::runtime("the area query was dropped")) }
    })
}

pub fn workspace_methods(lua: &Lua) -> mlua::Result<Vec<(&'static str, Function)>> {
    use crate::overlap::Volume;
    Ok(vec![
        (
            "GetPartBoundsInBox",
            area_query(lua, |(this, cframe, size, params): (Instance, CFrame, Vector3, Option<Table>)| {
                Ok(QueryKind::Parts { root: this, volume: Volume::Box { cframe, size: size.to_vec3() }, filter: overlap_filter(params)?, skip: None })
            })?,
        ),
        (
            "GetPartBoundsInRadius",
            area_query(lua, |(this, position, radius, params): (Instance, Vector3, f32, Option<Table>)| {
                Ok(QueryKind::Parts { root: this, volume: Volume::Sphere { center: position.to_vec3(), radius: radius.max(0.0) }, filter: overlap_filter(params)?, skip: None })
            })?,
        ),
        (
            "GetPartsInPart",
            area_query(lua, |(this, target, params): (Instance, Instance, Option<Table>)| {
                let filter = overlap_filter(params)?;
                let target = part(&target)?;
                let volume = crate::overlap::part_query_volume(&target);
                Ok(QueryKind::Parts { root: this, volume, filter, skip: Some(target.instance().clone()) })
            })?,
        ),
        (
        "Raycast",
        lua.create_function(|lua, (this, origin, direction, params): (Instance, Vector3, Vector3, Option<Table>)| {
            let filter = ray_filter(params)?;
            super::editable_api::flush_meshes();
            let part_hit = raycast(&this, origin, direction, &filter);
            let voxel_hit = voxel_raycast(&this, origin, direction, &filter, part_hit.as_ref().map(|hit| hit.distance));
            let result = lua.create_table()?;
            match (part_hit, voxel_hit) {
                (_, Some((service, position, normal, distance, material))) => {
                    result.set("Instance", service)?;
                    result.set("Position", position)?;
                    result.set("Normal", normal)?;
                    result.set("Distance", distance)?;
                    result.set("Material", material)?;
                }
                (Some(hit), None) => {
                    result.set("Instance", hit.part.instance().clone())?;
                    result.set("Position", hit.position)?;
                    result.set("Normal", hit.normal)?;
                    result.set("Distance", hit.distance)?;
                    result.set("Material", hit.part.material().map(|material| material.instance().clone()))?;
                }
                (None, None) => return Ok(Value::Nil),
            }
            Ok(Value::Table(result))
        })?,
        ),
    ])
}

fn voxel_raycast(workspace: &Instance, origin: Vector3, direction: Vector3, filter: &crate::raycast::RayFilter, limit: Option<f32>) -> Option<(Instance, Vector3, Vector3, f32, Option<Instance>)> {
    let service = workspace.parent()?.find_first_child_of_class("VoxelService")?;
    let listed = filter.instances.iter().any(|instance| *instance == service);
    let wanted = match filter.mode {
        crate::raycast::FilterMode::Exclude => !listed,
        crate::raycast::FilterMode::Include => listed,
    };
    if !wanted {
        return None;
    }
    let field = service.with_state(|state: &crate::instance::voxel::VoxelServiceState| state.field.clone())?;
    let guard = field.try_read()?;
    if guard.block_count() == 0 {
        return None;
    }
    let origin = origin.to_vec3();
    let direction = direction.to_vec3();
    let length = limit.unwrap_or(direction.length()).min(direction.length());
    let (distance, normal) = guard.raycast(origin, direction, length)?;
    let position = origin + direction.normalize_or_zero() * distance;
    let material = guard.material_at(position - normal * guard.voxel_size() * 0.5).and_then(|id| guard.palette().get(id as usize)).and_then(|entry| entry.material.upgrade());
    Some((service.clone(), Vector3::from_vec3(position), Vector3::from_vec3(normal), distance, material))
}

fn part(instance: &Instance) -> mlua::Result<BasePart> {
    BasePart::cast(instance).ok_or_else(|| to_lua_error(InstanceError::InvalidValue(format!("{} is not a BasePart", instance.class_name()))))
}

fn time_of_day(instance: &Instance) -> mlua::Result<TimeOfDay> {
    TimeOfDay::cast(instance).ok_or_else(|| to_lua_error(InstanceError::InvalidValue(format!("{} is not a TimeOfDay", instance.class_name()))))
}

pub fn base_part_methods(lua: &Lua) -> mlua::Result<Vec<(&'static str, Function)>> {
    Ok(vec![
        ("GetPivot", lua.create_function(|_, this: Instance| Ok(part(&this)?.pivot()))?),
        (
            "PivotTo",
            lua.create_function(|_, (this, target): (Instance, CFrame)| {
                part(&this)?.pivot_to(target);
                Ok(())
            })?,
        ),
        (
            "ApplyImpulse",
            lua.create_function(|_, (this, impulse): (Instance, Vector3)| {
                part(&this)?.apply_impulse(impulse);
                Ok(())
            })?,
        ),
        (
            "ApplyAngularImpulse",
            lua.create_function(|_, (this, impulse): (Instance, Vector3)| {
                part(&this)?.apply_angular_impulse(impulse);
                Ok(())
            })?,
        ),
    ])
}

fn model(instance: &Instance) -> mlua::Result<Model> {
    Model::cast(instance).ok_or_else(|| to_lua_error(InstanceError::InvalidValue(format!("{} is not a Model", instance.class_name()))))
}

pub fn model_methods(lua: &Lua) -> mlua::Result<Vec<(&'static str, Function)>> {
    Ok(vec![
        ("GetPivot", lua.create_function(|_, this: Instance| Ok(model(&this)?.pivot()))?),
        (
            "PivotTo",
            lua.create_function(|_, (this, target): (Instance, CFrame)| {
                model(&this)?.pivot_to(target);
                Ok(())
            })?,
        ),
        ("GetScale", lua.create_function(|_, this: Instance| Ok(model(&this)?.scale()))?),
        (
            "ScaleTo",
            lua.create_function(|_, (this, scale): (Instance, f32)| {
                if !scale.is_finite() || scale <= 0.0 {
                    return Err(mlua::Error::runtime("ScaleTo expects a positive number"));
                }
                model(&this)?.scale_to(scale);
                Ok(())
            })?,
        ),
        (
            "GetBoundingBox",
            lua.create_function(|_, this: Instance| {
                let model = model(&this)?;
                Ok(model.oriented_bounding_box().unwrap_or((CFrame::IDENTITY, Vector3::ZERO)))
            })?,
        ),
        ("GetExtentsSize", lua.create_function(|_, this: Instance| Ok(model(&this)?.extents_size()))?),
    ])
}

pub fn time_of_day_methods(lua: &Lua) -> mlua::Result<Vec<(&'static str, Function)>> {
    Ok(vec![
        ("GetSunDirection", lua.create_function(|_, this: Instance| Ok(time_of_day(&this)?.read(|state| state.sun_direction())))?),
        ("GetMoonDirection", lua.create_function(|_, this: Instance| Ok(time_of_day(&this)?.read(|state| state.moon_direction())))?),
        (
            "GetMinutesAfterMidnight",
            lua.create_function(|_, this: Instance| Ok(time_of_day(&this)?.read(|state| state.clock_time as f64 * 60.0)))?,
        ),
        (
            "SetMinutesAfterMidnight",
            lua.create_function(|_, (this, minutes): (Instance, f64)| {
                let clock = (minutes / 60.0).rem_euclid(24.0) as f32;
                time_of_day(&this)?.update(|state| state.clock_time = clock);
                Ok(())
            })?,
        ),
    ])
}

crate::luau_types!(crate::typedefs::TypeSection::Declarations, 50, r#"
export type RaycastFilterType = "Include" | "Exclude"
export type RaycastParams = {
    FilterDescendantsInstances: { Instance },
    FilterType: RaycastFilterType,
    RespectCanCollide: boolean,
    IncludeTransparent: boolean,
}
export type RaycastResult = {
    Instance: BasePart | VoxelService,
    Position: Vector3,
    Normal: Vector3,
    Distance: number,
    Material: Material?,
}
"#);

crate::luau_types!(crate::typedefs::TypeSection::Globals, 50, r#"
declare RaycastParams: {
    new: () -> RaycastParams,
}

declare OverlapParams: {
    new: () -> OverlapParams,
}
"#);

crate::luau_types!(crate::typedefs::TypeSection::Declarations, 51, r#"
export type OverlapParams = {
    FilterDescendantsInstances: { Instance },
    FilterType: RaycastFilterType,
    RespectCanCollide: boolean,
    MaxParts: number,
    CollisionGroup: string,
}
"#);

crate::luau_types!(crate::typedefs::TypeSection::ClassMembers("Workspace"), 0, r#"
function Raycast(self, origin: Vector3, direction: Vector3, params: RaycastParams?): RaycastResult?
function GetPartBoundsInBox(self, cframe: CFrame, size: Vector3, params: OverlapParams?): { BasePart }
function GetPartBoundsInRadius(self, position: Vector3, radius: number, params: OverlapParams?): { BasePart }
function GetPartsInPart(self, part: BasePart, params: OverlapParams?): { BasePart }
"#);

crate::luau_types!(crate::typedefs::TypeSection::ClassMembers("BasePart"), 0, r#"
Touched: GameBindableInput<BasePart>
TouchEnded: GameBindableInput<BasePart>
function GetPivot(self): CFrame
function PivotTo(self, target: CFrame): ()
function ApplyImpulse(self, impulse: Vector3): ()
function ApplyAngularImpulse(self, impulse: Vector3): ()
"#);

crate::luau_types!(crate::typedefs::TypeSection::ClassMembers("Model"), 0, r#"
function GetPivot(self): CFrame
function PivotTo(self, target: CFrame): ()
function GetScale(self): number
function ScaleTo(self, scale: number): ()
function GetBoundingBox(self): (CFrame, Vector3)
function GetExtentsSize(self): Vector3
"#);

crate::luau_types!(crate::typedefs::TypeSection::ClassMembers("TimeOfDay"), 0, r#"
function GetSunDirection(self): Vector3
function GetMoonDirection(self): Vector3
function GetMinutesAfterMidnight(self): number
function SetMinutesAfterMidnight(self, minutes: number): ()
"#);

crate::luau_types!(crate::typedefs::TypeSection::ClassMembers("MemoryService"), 0, r#"
function GetTable(self, name: string): { [any]: any }
function HasTable(self, name: string): boolean
function GetTableNames(self): { string }
function SetTable(self, name: string, contents: { [any]: any }): { [any]: any }
function ClearTable(self, name: string): ()
function RemoveTable(self, name: string): boolean
function CloneTable(self, name: string): { [any]: any }?
function GetCount(self, name: string): number
function Increment(self, name: string, key: string | number, delta: number?): number
function Update(self, name: string, key: string | number, transform: (any) -> any): any
function IsStorable(self, value: any): (boolean, string?)
function GetMemoryUsage(self, name: string?): number
"#);
