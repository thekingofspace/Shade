use std::sync::Arc;

use mlua::{Error, Function, IntoLuaMulti, Lua, MultiValue, Thread, Value};

use super::scheduler::{Pending, ResumeArgs};
use super::{PendingStart, RuntimeShared, ScriptRuntime, runtime_handle};
use crate::instance::{Instance, Variant};
use crate::sar::{self, Archive, Load};
use crate::tasks::spawn_blocking;

fn available(runtime: &RuntimeShared, method: &str) -> mlua::Result<()> {
    if runtime.is_studio && !crate::extension::is_playing() {
        return Err(Error::runtime(format!("SarService:{method} only runs in a playing game; press Play to load SAR files")));
    }
    Ok(())
}

fn seed(runtime: &RuntimeShared, archive: &Archive) {
    for (path, chunk) in archive.chunks() {
        runtime.seed_chunk(path, chunk);
    }
}

fn loaded_archive(sar: &Instance, method: &str) -> mlua::Result<Arc<Archive>> {
    sar::archive_of(sar).ok_or_else(|| {
        Error::runtime(format!("{method} expects a SarFolder loaded with SarService:LoadAsync, got {} ({})", sar.full_name(), sar.class_name()))
    })
}

fn finish_load(lua: &Lua, thread: Thread, service: Instance, prepared: Result<Load, String>) {
    let Ok(runtime) = runtime_handle(lua) else {
        return;
    };
    let outcome = prepared.and_then(|load| {
        let prepared = match load {
            Load::Loaded(folder) => return Ok(folder),
            Load::Fresh(prepared) => prepared,
        };
        let entry = prepared.entry.clone();
        let archive = prepared.archive.clone();
        let (folder, fresh) = sar::attach(&service, prepared, false)?;
        if fresh {
            seed(&runtime, &archive);
            super::run_script_in(lua, &runtime, &entry);
        }
        Ok(folder)
    });
    let args = match outcome {
        Ok(folder) => ResumeArgs::success(ResumeArgs::Variants(vec![Variant::Instance(Some(folder))])),
        Err(message) => ResumeArgs::Failure(format!("SarService:LoadAsync: {message}")),
    };
    runtime.scheduler.run(lua, Pending::resume(thread, args));
}

fn info_table(lua: &Lua, archive: &Archive) -> mlua::Result<MultiValue> {
    let manifest = archive.manifest();
    let table = lua.create_table()?;
    table.set("Name", manifest.name.as_str())?;
    table.set("Version", manifest.version.as_str())?;
    table.set("Author", manifest.author.as_str())?;
    table.set("Description", manifest.description.as_str())?;
    table.set("EntryPoint", manifest.entry_point_path())?;
    table.set("ShadeVersion", manifest.shade_version.as_str())?;
    table.set("FormatVersion", manifest.format_version)?;
    table.set("Scripts", archive.script_paths().count())?;
    table.set("Assets", archive.asset_paths().count())?;
    table.set("File", archive.file().to_string_lossy().to_string())?;
    Value::Table(table).into_lua_multi(lua)
}

pub fn service_methods(lua: &Lua, wrap_yielding: &Function) -> mlua::Result<Vec<(&'static str, Function)>> {
    let load = lua.create_function(|lua, (thread, this, path): (Thread, Instance, String)| {
        let runtime = runtime_handle(lua)?;
        available(&runtime, "LoadAsync")?;
        let file = sar::resolve_file(&runtime.project_root, &path).map_err(|message| Error::runtime(format!("SarService:LoadAsync: {message}")))?;
        let remote = runtime.scheduler.remote();
        spawn_blocking(move || {
            let prepared = sar::prepare_for(&this, &file);
            remote.run(move |lua| finish_load(lua, thread, this, prepared));
        });
        Ok((false, Value::Nil))
    })?;
    let info = lua.create_function(|lua, (thread, _this, path): (Thread, Instance, String)| {
        let runtime = runtime_handle(lua)?;
        let file = sar::resolve_file(&runtime.project_root, &path).map_err(|message| Error::runtime(format!("SarService:GetInfoAsync: {message}")))?;
        let remote = runtime.scheduler.remote();
        spawn_blocking(move || {
            let args = match Archive::read_index(&file) {
                Ok(archive) => ResumeArgs::success(ResumeArgs::Callback(Box::new(move |lua| info_table(lua, &archive)))),
                Err(message) => ResumeArgs::Failure(format!("SarService:GetInfoAsync: {message}")),
            };
            remote.resume(thread, args);
        });
        Ok((false, Value::Nil))
    })?;
    let list = lua.create_function(|lua, (thread, _this, folder): (Thread, Instance, Option<String>)| {
        let runtime = runtime_handle(lua)?;
        let root = runtime.project_root.clone();
        let remote = runtime.scheduler.remote();
        spawn_blocking(move || {
            let files = sar::list_files(&root, folder.as_deref().unwrap_or(sar::DEFAULT_FOLDER));
            remote.resume(thread, ResumeArgs::success(ResumeArgs::Callback(Box::new(move |lua| files.into_lua_multi(lua)))));
        });
        Ok((false, Value::Nil))
    })?;
    Ok(vec![
        ("LoadAsync", wrap_yielding.call::<Function>(load)?),
        ("GetInfoAsync", wrap_yielding.call::<Function>(info)?),
        ("ListAsync", wrap_yielding.call::<Function>(list)?),
        (
            "GetLoaded",
            lua.create_function(|lua, _this: Instance| {
                let runtime = runtime_handle(lua)?;
                Ok(sar::loaded(&runtime.game).into_iter().map(|(folder, _)| folder).collect::<Vec<_>>())
            })?,
        ),
        (
            "Unload",
            lua.create_function(|lua, (_this, sar): (Instance, Instance)| {
                let runtime = runtime_handle(lua)?;
                let archive = loaded_archive(&sar, "SarService:Unload")?;
                if let Some(persistent) = runtime.persistent() {
                    persistent.kept_sars().release(archive.id());
                }
                sar.destroy().map_err(|error| Error::runtime(error.to_string()))
            })?,
        ),
    ])
}

pub fn memory_methods(lua: &Lua) -> mlua::Result<Vec<(&'static str, Function)>> {
    Ok(vec![
        (
            "KeepSAR",
            lua.create_function(|lua, (_this, sar): (Instance, Instance)| {
                let runtime = runtime_handle(lua)?;
                let archive = loaded_archive(&sar, "MemoryService:KeepSAR")?;
                let persistent = runtime.persistent().ok_or_else(|| {
                    Error::runtime("MemoryService:KeepSAR only works in scene scripts: the server tree and tools never switch scenes")
                })?;
                persistent.kept_sars().keep(&archive);
                Ok(())
            })?,
        ),
        (
            "ReleaseSAR",
            lua.create_function(|lua, (_this, sar): (Instance, Instance)| {
                let runtime = runtime_handle(lua)?;
                let archive = loaded_archive(&sar, "MemoryService:ReleaseSAR")?;
                Ok(runtime.persistent().is_some_and(|persistent| persistent.kept_sars().release(archive.id())))
            })?,
        ),
        (
            "IsSARKept",
            lua.create_function(|lua, (_this, sar): (Instance, Instance)| {
                let runtime = runtime_handle(lua)?;
                let archive = loaded_archive(&sar, "MemoryService:IsSARKept")?;
                Ok(runtime.persistent().is_some_and(|persistent| persistent.kept_sars().contains(archive.id())))
            })?,
        ),
        (
            "GetKeptSARs",
            lua.create_function(|lua, _this: Instance| {
                let runtime = runtime_handle(lua)?;
                let Some(persistent) = runtime.persistent() else {
                    return Ok(Vec::new());
                };
                Ok(sar::loaded(&runtime.game)
                    .into_iter()
                    .filter(|(_, archive)| persistent.kept_sars().contains(archive.id()))
                    .map(|(folder, _)| folder)
                    .collect::<Vec<_>>())
            })?,
        ),
    ])
}

pub fn queue_kept(runtime: &ScriptRuntime) {
    let shared = runtime.shared();
    for (folder, archive) in sar::take_pending(&shared.game) {
        seed(shared, &archive);
        match sar::entry_point(&folder, &archive) {
            Some(entry) => shared.pending_starts.lock().push(PendingStart { script: entry.downgrade(), since: std::time::Instant::now(), warned: false }),
            None => shared.output.error(format!("Kept SAR {} has no entry point to run", folder.name())),
        }
    }
}

pub(crate) fn scoped_asset(lua: &Lua, path: &str) -> Option<String> {
    if sar::mounted_count() == 0 || path.starts_with(sar::MOUNT_DIR) {
        return None;
    }
    let script = super::expose::calling_script(lua)?;
    let source = crate::ssmf::script_path(&script)?;
    sar::scoped_asset(&source, path.trim())
}

crate::luau_types!(
    crate::typedefs::TypeSection::Declarations,
    41,
    r#"
export type SarInfo = {
	Name: string,
	Version: string,
	Author: string,
	Description: string,
	EntryPoint: string,
	ShadeVersion: string,
	FormatVersion: number,
	Scripts: number,
	Assets: number,
	File: string,
}
"#
);

crate::luau_types!(
    crate::typedefs::TypeSection::ClassMembers("SarService"),
    0,
    r#"
function LoadAsync(self, path: string): SarFolder
function GetInfoAsync(self, path: string): SarInfo
function ListAsync(self, folder: string?): { string }
function GetLoaded(self): { SarFolder }
function Unload(self, sar: SarFolder): ()
"#
);

crate::luau_types!(
    crate::typedefs::TypeSection::ClassMembers("MemoryService"),
    1,
    r#"
function KeepSAR(self, sar: SarFolder): ()
function ReleaseSAR(self, sar: SarFolder): boolean
function IsSARKept(self, sar: SarFolder): boolean
function GetKeptSARs(self): { SarFolder }
"#
);
