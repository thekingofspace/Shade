use crate::render::queries::{QueryKind, QueryRequest};
use mlua::{Function, IntoLua, Lua, Table, Value};

use super::instance_api::to_lua_error;
use crate::datatypes::{CFrame, Vector3};
use crate::enums::{RAYCAST_FILTER_TYPE, RaycastFilterType, ShadeEnum};
use crate::instance::{BasePart, ClassHandle, Instance, InstanceError, Model, TimeOfDay};
use crate::raycast::{CastResult, FilterMode, RayFilter};
use crate::render::ray_queries::RayBatch;

pub fn filter_type(value: &Value) -> mlua::Result<RaycastFilterType> {
    match value {
        Value::Nil => Ok(RaycastFilterType::Exclude),
        Value::String(text) => {
            let name = text.to_str()?.to_string();
            RAYCAST_FILTER_TYPE
                .item_by_name(&name)
                .and_then(RaycastFilterType::from_item)
                .ok_or_else(|| mlua::Error::runtime(format!("Unknown FilterType \"{name}\": use Enum.RaycastFilterType.Exclude or Enum.RaycastFilterType.Include")))
        }
        Value::UserData(data) => {
            let item = data.borrow::<super::enum_api::LuaEnumItem>().map_err(|_| mlua::Error::runtime("FilterType must be an Enum.RaycastFilterType item"))?.0;
            RaycastFilterType::from_item(item).ok_or_else(|| mlua::Error::runtime(format!("FilterType must be an Enum.RaycastFilterType item, got {item}")))
        }
        other => Err(mlua::Error::runtime(format!("FilterType must be an Enum.RaycastFilterType item, got {}", other.type_name()))),
    }
}

fn filter_mode(value: Value) -> mlua::Result<FilterMode> {
    Ok(match filter_type(&value)? {
        RaycastFilterType::Exclude => FilterMode::Exclude,
        RaycastFilterType::Include => FilterMode::Include,
    })
}

const PARAMS_META: &str = "shade.filter_params_meta";
const PARAMS_STORE: &str = "shade.filter_params_store";

fn is_filter_key(key: &Value) -> bool {
    matches!(key, Value::String(text) if *text.as_bytes() == *b"FilterType")
}

fn params_metatable(lua: &Lua) -> mlua::Result<Table> {
    if let Ok(meta) = lua.named_registry_value::<Table>(PARAMS_META) {
        return Ok(meta);
    }
    let store = lua.create_table()?;
    let weak = lua.create_table()?;
    weak.raw_set("__mode", "k")?;
    store.set_metatable(Some(weak))?;
    lua.set_named_registry_value(PARAMS_STORE, &store)?;
    let meta = lua.create_table()?;
    meta.raw_set(
        "__index",
        lua.create_function(|lua, (params, key): (Table, Value)| {
            if !is_filter_key(&key) {
                return Ok(Value::Nil);
            }
            match lua.named_registry_value::<Table>(PARAMS_STORE)?.raw_get::<Value>(params)? {
                Value::Nil => RaycastFilterType::Exclude.to_item().into_lua(lua),
                value => Ok(value),
            }
        })?,
    )?;
    meta.raw_set(
        "__newindex",
        lua.create_function(|lua, (params, key, value): (Table, Value, Value)| {
            if !is_filter_key(&key) {
                return params.raw_set(key, value);
            }
            let item = filter_type(&value)?.to_item().into_lua(lua)?;
            lua.named_registry_value::<Table>(PARAMS_STORE)?.raw_set(params, item)
        })?,
    )?;
    lua.set_named_registry_value(PARAMS_META, &meta)?;
    Ok(meta)
}

fn filter_params(lua: &Lua) -> mlua::Result<Table> {
    let params = lua.create_table()?;
    params.set_metatable(Some(params_metatable(lua)?))?;
    params.raw_set("FilterDescendantsInstances", lua.create_table()?)?;
    Ok(params)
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
            let params = filter_params(lua)?;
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
            let params = filter_params(lua)?;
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
                match crate::raycast::cast(&this, origin, direction, &filter) {
                    Some(hit) => Ok(Value::Table(result_table(lua, hit)?)),
                    None => Ok(Value::Nil),
                }
            })?,
        ),
        (
            "BulkRaycastAsync",
            super::async_function(lua, |(this, rays, params): (Instance, Table, Option<Table>)| {
                let request = ray_filter(params).and_then(|filter| {
                    let rays = read_rays(&rays)?;
                    super::editable_api::flush_meshes();
                    let (sender, receiver) = tokio::sync::oneshot::channel::<Vec<Option<CastResult>>>();
                    crate::render::ray_queries::submit(RayBatch {
                        root: this,
                        rays,
                        filter,
                        reply: Box::new(move |results| {
                            let _ = sender.send(results);
                        }),
                    });
                    Ok(receiver)
                });
                async move {
                    let results = request?.await.map_err(|_| mlua::Error::runtime("the raycast batch was dropped"))?;
                    Ok(BulkResults(results))
                }
            })?,
        ),
    ])
}

fn result_table(lua: &Lua, hit: CastResult) -> mlua::Result<Table> {
    let result = lua.create_table()?;
    result.set("Instance", hit.instance)?;
    result.set("Position", hit.position)?;
    result.set("Normal", hit.normal)?;
    result.set("Distance", hit.distance)?;
    result.set("Material", hit.material)?;
    Ok(result)
}

struct BulkResults(Vec<Option<CastResult>>);

impl mlua::IntoLua for BulkResults {
    fn into_lua(self, lua: &Lua) -> mlua::Result<Value> {
        let table = lua.create_table_with_capacity(self.0.len(), 0)?;
        for (index, hit) in self.0.into_iter().enumerate() {
            if let Some(hit) = hit {
                table.raw_set(index + 1, result_table(lua, hit)?)?;
            }
        }
        Ok(Value::Table(table))
    }
}

fn read_rays(list: &Table) -> mlua::Result<Vec<(Vector3, Vector3)>> {
    let mut rays = Vec::with_capacity(list.raw_len());
    for (index, value) in list.sequence_values::<Value>().enumerate() {
        let ray = match value? {
            Value::UserData(data) => {
                let ray = data.borrow::<super::ray_api::Ray>()?;
                (ray.origin, ray.direction)
            }
            Value::Table(entry) => (entry.get::<Vector3>("Origin")?, entry.get::<Vector3>("Direction")?),
            other => return Err(mlua::Error::runtime(format!("rays[{}] must be a Ray or a table with Origin and Direction, got {}", index + 1, other.type_name()))),
        };
        rays.push(ray);
    }
    Ok(rays)
}

fn part(instance: &Instance) -> mlua::Result<BasePart> {
    BasePart::cast(instance).ok_or_else(|| to_lua_error(InstanceError::InvalidValue(format!("{} is not a BasePart", instance.class_name()))))
}

fn time_of_day(instance: &Instance) -> mlua::Result<TimeOfDay> {
    TimeOfDay::cast(instance).ok_or_else(|| to_lua_error(InstanceError::InvalidValue(format!("{} is not a TimeOfDay", instance.class_name()))))
}

fn rigid_target(target: CFrame) -> mlua::Result<CFrame> {
    target.rigid().ok_or_else(|| mlua::Error::runtime("PivotTo needs a CFrame without NaN or infinite components and with a rotation that hasn't collapsed"))
}

pub fn base_part_methods(lua: &Lua) -> mlua::Result<Vec<(&'static str, Function)>> {
    Ok(vec![
        ("GetPivot", lua.create_function(|_, this: Instance| Ok(part(&this)?.pivot()))?),
        (
            "PivotTo",
            lua.create_function(|_, (this, target): (Instance, CFrame)| {
                part(&this)?.pivot_to(rigid_target(target)?);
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
                model(&this)?.pivot_to(rigid_target(target)?);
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
export type RaycastFilterType = EnumRaycastFilterType | "Include" | "Exclude" | "Whitelist" | "Blacklist"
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
export type RaycastRay = {
    Origin: Vector3,
    Direction: Vector3,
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
function BulkRaycastAsync(self, rays: { Ray | RaycastRay }, params: RaycastParams?): { RaycastResult? }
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
