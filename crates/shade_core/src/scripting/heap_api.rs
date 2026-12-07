use mlua::{AnyUserData, Error, Lua, MetaMethod, Table, UserData, UserDataFields, UserDataMethods, Value};

use super::runtime_handle;
use crate::memory::{Gauge, gauge};

const KILOBYTE: f64 = 1024.0;
const MEGABYTE: f64 = 1024.0 * 1024.0;

pub struct LuaHeap;

fn megabytes(bytes: u64) -> f64 {
    (bytes as f64 / MEGABYTE * 100.0).round() / 100.0
}

fn kilobytes(bytes: usize) -> f64 {
    (bytes as f64 / KILOBYTE * 10.0).round() / 10.0
}

fn process_megabytes() -> f64 {
    crate::memory::process_memory().map(megabytes).unwrap_or(0.0)
}

fn info(lua: &Lua) -> mlua::Result<Table> {
    let table = lua.create_table()?;
    let (sounds, sound_bytes) = crate::sound::decoded_sounds();
    table.raw_set("LuaMemory", kilobytes(lua.used_memory()))?;
    table.raw_set("ProcessMemory", process_megabytes())?;
    let (allocated, free) = crate::memory::allocator().unwrap_or((0, 0));
    table.raw_set("AllocatedMemory", megabytes(allocated))?;
    table.raw_set("FreeHeapMemory", megabytes(free))?;
    table.raw_set("Instances", crate::instance::live_instances())?;
    table.raw_set("Runtimes", crate::memory::runtimes())?;
    table.raw_set("ServerThreads", super::threads::live_threads())?;
    table.raw_set("ThreadMemory", kilobytes(super::threads::thread_memory()))?;
    table.raw_set("AssetMemory", kilobytes(crate::assets::store().resident_bytes()))?;
    table.raw_set("CachedModels", crate::mesh::cached_models())?;
    table.raw_set("Meshes", crate::mesh::registered_meshes())?;
    table.raw_set("DecodedSounds", sounds)?;
    table.raw_set("SoundMemory", megabytes(sound_bytes as u64))?;
    table.raw_set("Textures", gauge(Gauge::Textures))?;
    table.raw_set("PartVisuals", gauge(Gauge::PartVisuals))?;
    table.raw_set("PartMaterials", gauge(Gauge::PartMaterials))?;
    table.raw_set("GuiElements", gauge(Gauge::GuiElements))?;
    table.raw_set("PhysicsBodies", gauge(Gauge::PhysicsBodies))?;
    table.raw_set("GpuMeshes", gauge(Gauge::GpuMeshes))?;
    table.raw_set("GpuImages", gauge(Gauge::GpuImages))?;
    table.raw_set("Entities", gauge(Gauge::Entities))?;
    let (alloc_buffers, alloc_bytes) = crate::alloc::process_totals();
    table.raw_set("AllocBuffers", alloc_buffers)?;
    table.raw_set("AllocMemory", kilobytes(alloc_bytes))?;
    let collector = crate::gc::stats();
    table.raw_set("GcPending", collector.pending)?;
    table.raw_set("GcCollected", collector.collected)?;
    Ok(table)
}

fn gc_stats(lua: &Lua) -> mlua::Result<Table> {
    let stats = crate::gc::stats();
    let table = lua.create_table()?;
    table.raw_set("Pending", stats.pending)?;
    table.raw_set("Debt", stats.debt)?;
    table.raw_set("Watched", stats.watched)?;
    table.raw_set("Collected", stats.collected)?;
    table.raw_set("Reclaimed", kilobytes(stats.reclaimed as usize))?;
    table.raw_set("Survived", stats.survived)?;
    table.raw_set("Rounds", stats.rounds)?;
    table.raw_set("SinceSweep", stats.since_sweep.unwrap_or(-1.0))?;
    table.raw_set("Budget", stats.budget)?;
    table.raw_set("Active", stats.active)?;
    Ok(table)
}

fn instance_counts(lua: &Lua) -> mlua::Result<Table> {
    let counts = crate::instance::live_instances_by_class();
    let table = lua.create_table_with_capacity(0, counts.len())?;
    for (class, count) in counts {
        table.raw_set(class, count)?;
    }
    Ok(table)
}

fn snapshot(lua: &Lua) -> mlua::Result<Table> {
    let table = lua.create_table()?;
    table.raw_set("Time", runtime_handle(lua)?.scheduler.elapsed())?;
    table.raw_set("LuaMemory", kilobytes(lua.used_memory()))?;
    table.raw_set("ProcessMemory", process_megabytes())?;
    table.raw_set("Instances", crate::instance::live_instances())?;
    table.raw_set("Counts", instance_counts(lua)?)?;
    Ok(table)
}

fn number(table: &Table, field: &str) -> mlua::Result<f64> {
    match table.raw_get::<Value>(field)? {
        Value::Number(value) => Ok(value),
        Value::Integer(value) => Ok(value as f64),
        _ => Err(Error::runtime(format!("the snapshot has no {field}; pass a table from heap:Snapshot()"))),
    }
}

fn diff(lua: &Lua, before: Table, after: Option<Table>) -> mlua::Result<Table> {
    let after = match after {
        Some(after) => after,
        None => snapshot(lua)?,
    };
    let result = lua.create_table()?;
    for field in ["Time", "LuaMemory", "ProcessMemory", "Instances"] {
        let delta = number(&after, field)? - number(&before, field)?;
        result.raw_set(field, (delta * 100.0).round() / 100.0)?;
    }
    let counts = |table: &Table| -> mlua::Result<Table> {
        table.raw_get::<Option<Table>>("Counts")?.ok_or_else(|| Error::runtime("the snapshot has no Counts; pass a table from heap:Snapshot()"))
    };
    let (old, new) = (counts(&before)?, counts(&after)?);
    let changes = lua.create_table()?;
    for pair in new.pairs::<String, f64>() {
        let (class, count) = pair?;
        let previous = old.raw_get::<Option<f64>>(class.as_str())?.unwrap_or(0.0);
        if count != previous {
            changes.raw_set(class, count - previous)?;
        }
    }
    for pair in old.pairs::<String, f64>() {
        let (class, count) = pair?;
        if new.raw_get::<Option<f64>>(class.as_str())?.is_none() && count != 0.0 {
            changes.raw_set(class, -count)?;
        }
    }
    result.raw_set("Counts", changes)?;
    Ok(result)
}

fn collect(lua: &Lua) -> mlua::Result<f64> {
    let before = lua.used_memory();
    lua.gc_collect()?;
    lua.gc_collect()?;
    let after = lua.used_memory();
    crate::gc::request_full();
    crate::memory::release_soon();
    Ok(kilobytes(before.saturating_sub(after)))
}

impl UserData for LuaHeap {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field(MetaMethod::Type, "Heap");
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("Info", |lua, _, ()| info(lua));
        methods.add_method("Collect", |lua, _, ()| collect(lua));
        methods.add_method("GetInstanceCounts", |lua, _, ()| instance_counts(lua));
        methods.add_method("Snapshot", |lua, _, ()| snapshot(lua));
        methods.add_method("Diff", |lua, _, (before, after): (Table, Option<Table>)| diff(lua, before, after));
        methods.add_method("GetGCStats", |lua, _, ()| gc_stats(lua));
        methods.add_method("SetGCBudget", |_, _, milliseconds: f64| {
            if !milliseconds.is_finite() {
                return Err(Error::runtime("SetGCBudget expects a number of milliseconds"));
            }
            Ok(crate::gc::set_budget(std::time::Duration::from_secs_f64(milliseconds.max(0.0) / 1000.0)).as_secs_f64() * 1000.0)
        });
        methods.add_meta_method(MetaMethod::ToString, |_, _, ()| Ok("Heap"));
        methods.add_meta_function(MetaMethod::Index, |_, (heap, key): (AnyUserData, String)| {
            let members: Table = heap.user_value()?;
            match members.raw_get::<Value>(key.as_str())? {
                Value::Nil => Err(Error::runtime(format!("{key} is not a valid member of Heap"))),
                value => Ok(value),
            }
        });
    }
}

pub fn create(lua: &Lua) -> mlua::Result<AnyUserData> {
    let heap = lua.create_userdata(LuaHeap)?;
    let trim = super::async_function(lua, |_: Value| async move {
        let before = crate::memory::process_memory().unwrap_or(0);
        crate::tasks::spawn_blocking(crate::memory::release).await.map_err(|error| Error::runtime(error.to_string()))?;
        let after = crate::memory::process_memory().unwrap_or(0);
        Ok(megabytes(before.saturating_sub(after)))
    })?;
    let members = lua.create_table()?;
    members.raw_set("Trim", trim)?;
    heap.set_user_value(members)?;
    Ok(heap)
}

crate::luau_types!(crate::typedefs::TypeSection::Base, 40, r#"
export type HeapInfo = {
	LuaMemory: number,
	ProcessMemory: number,
	AllocatedMemory: number,
	FreeHeapMemory: number,
	Instances: number,
	Runtimes: number,
	ServerThreads: number,
	ThreadMemory: number,
	AssetMemory: number,
	CachedModels: number,
	Meshes: number,
	DecodedSounds: number,
	SoundMemory: number,
	Textures: number,
	PartVisuals: number,
	PartMaterials: number,
	GuiElements: number,
	PhysicsBodies: number,
	GpuMeshes: number,
	GpuImages: number,
	Entities: number,
	AllocBuffers: number,
	AllocMemory: number,
	GcPending: number,
	GcCollected: number,
}

export type HeapGCStats = {
	Pending: number,
	Debt: number,
	Watched: number,
	Collected: number,
	Reclaimed: number,
	Survived: number,
	Rounds: number,
	SinceSweep: number,
	Budget: number,
	Active: boolean,
}

export type HeapSnapshot = {
	Time: number,
	LuaMemory: number,
	ProcessMemory: number,
	Instances: number,
	Counts: { [string]: number },
}
"#);

crate::luau_types!(crate::typedefs::TypeSection::Declarations, 43, r#"
declare extern type Heap with
	function Info(self): HeapInfo
	function Collect(self): number
	function Trim(self): number
	function GetInstanceCounts(self): { [string]: number }
	function Snapshot(self): HeapSnapshot
	function Diff(self, before: HeapSnapshot, after: HeapSnapshot?): HeapSnapshot
	function GetGCStats(self): HeapGCStats
	function SetGCBudget(self, milliseconds: number): number
end
declare heap: Heap
"#);
