use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use mlua::{Error, FromLua, Function, Lua, Table, Thread, Value};

use super::asset_api::LuaAssetRef;
use super::runtime_handle;
use super::scheduler::{Pending, ResumeArgs, after};
use crate::instance::{Instance, Variant};
use crate::preload::{BatchItem, ItemState, Target, TargetKey};

fn target_of(lua: &Lua, value: Value) -> mlua::Result<Target> {
    if let Value::UserData(data) = &value {
        if let Ok(reference) = data.borrow::<LuaAssetRef>() {
            return asset_target(&reference.0);
        }
        if let Ok(instance) = Instance::from_lua(value.clone(), lua) {
            return Ok(Target::Instance(instance));
        }
    }
    match value {
        Value::String(path) => asset_target(&path.to_string_lossy()),
        other => Err(Error::runtime(format!("RenderedStorage preloads an Instance, an AssetRef or an asset path, got {}", other.type_name()))),
    }
}

fn asset_target(path: &str) -> mlua::Result<Target> {
    let path = crate::preload::normalize(path);
    if path.is_empty() || crate::preload::asset_kind(&path).is_none() {
        return Err(Error::runtime(format!("can't preload \"{path}\": use an image, mesh (.fbx), font, audio or shader file")));
    }
    Ok(Target::Asset(path))
}

fn is_single(lua: &Lua, value: &Value) -> bool {
    match value {
        Value::UserData(data) => data.borrow::<LuaAssetRef>().is_ok() || Instance::from_lua(value.clone(), lua).is_ok(),
        Value::String(_) => true,
        _ => false,
    }
}

fn label_of(target: &Target) -> String {
    match target {
        Target::Instance(instance) => instance.full_name(),
        Target::Asset(path) => path.clone(),
    }
}

fn batch_items(lua: &Lua, items: Value) -> mlua::Result<Vec<(Target, Value)>> {
    if is_single(lua, &items) {
        return Ok(vec![(target_of(lua, items.clone())?, items)]);
    }
    let Value::Table(list) = items else {
        return Err(Error::runtime(format!("PreloadAsync takes an Instance, an AssetRef, an asset path or an array of them, got {}", items.type_name())));
    };
    let mut found = Vec::new();
    for (index, value) in list.sequence_values::<Value>().enumerate() {
        let value = value?;
        let target = target_of(lua, value.clone()).map_err(|error| Error::runtime(format!("item {}: {}", index + 1, super::scheduler::error_message(&error))))?;
        found.push((target, value));
    }
    Ok(found)
}

fn preload_batch(lua: &Lua, thread: Thread, storage: &Instance, items: Value, callback: Value, timeout: Value) -> mlua::Result<(bool, Option<bool>)> {
    let (callback, timeout) = match (callback, timeout) {
        (Value::Function(callback), Value::Number(seconds)) => (Some(callback), Some(seconds)),
        (Value::Function(callback), Value::Integer(seconds)) => (Some(callback), Some(seconds as f64)),
        (Value::Function(callback), Value::Nil) => (Some(callback), None),
        (Value::Nil, Value::Number(seconds)) | (Value::Number(seconds), Value::Nil) => (None, Some(seconds)),
        (Value::Nil, Value::Integer(seconds)) | (Value::Integer(seconds), Value::Nil) => (None, Some(seconds as f64)),
        (Value::Nil, Value::Nil) => (None, None),
        (callback, timeout) => {
            return Err(Error::runtime(format!("PreloadAsync(items, callback?, timeout?) expects a function and a number, got {} and {}", callback.type_name(), timeout.type_name())));
        }
    };
    let targets = batch_items(lua, items)?;
    let items: Vec<BatchItem> = targets
        .into_iter()
        .map(|(target, value)| {
            let label = label_of(&target);
            let key = crate::preload::add(storage, target);
            BatchItem { key, value, label }
        })
        .collect();
    let runtime = runtime_handle(lua)?;
    let guard = Arc::new(AtomicBool::new(false));
    let (id, finished) = crate::preload::wait_batch(storage, items, callback, runtime.scheduler.remote(), thread, guard);
    if let Some(ready) = finished {
        return Ok((true, Some(ready)));
    }
    if let Some(seconds) = timeout {
        let storage = storage.clone();
        runtime.scheduler.schedule_callback(after(seconds.max(0.0)), move |_| crate::preload::expire_batch(&storage, id));
    }
    Ok((false, None))
}

fn key_of(lua: &Lua, value: Value) -> mlua::Result<TargetKey> {
    target_of(lua, value).map(|target| target.key())
}

fn finished(ready: bool) -> ResumeArgs {
    ResumeArgs::success(ResumeArgs::Variants(vec![Variant::Bool(ready)]))
}

fn wait_for(lua: &Lua, thread: Thread, storage: &Instance, target: Option<TargetKey>, timeout: Option<f64>) -> mlua::Result<(bool, Option<bool>)> {
    let runtime = runtime_handle(lua)?;
    let guard = Arc::new(AtomicBool::new(false));
    if let Some(ready) = crate::preload::wait(storage, target, runtime.scheduler.remote(), thread.clone(), guard.clone()) {
        return Ok((true, Some(ready)));
    }
    if let Some(seconds) = timeout {
        runtime.scheduler.schedule(after(seconds.max(0.0)), Pending::resume(thread, finished(false)).guarded(guard));
    }
    Ok((false, None))
}

fn status_table(lua: &Lua, storage: &Instance) -> mlua::Result<Table> {
    let (status, _) = crate::preload::status(storage);
    let table = lua.create_table()?;
    table.set("Ready", status.ready)?;
    table.set("Pending", status.pending)?;
    table.set("Failed", status.failed)?;
    Ok(table)
}

pub fn rendered_storage_methods(lua: &Lua, wrap_yielding: &Function) -> mlua::Result<Vec<(&'static str, Function)>> {
    let wait = lua.create_function(|lua, (thread, this, timeout): (Thread, Instance, Option<f64>)| wait_for(lua, thread, &this, None, timeout))?;
    let preload_async = lua.create_function(|lua, (thread, this, items, callback, timeout): (Thread, Instance, Value, Value, Value)| {
        preload_batch(lua, thread, &this, items, callback, timeout)
    })?;
    Ok(vec![
        (
            "Preload",
            lua.create_function(|lua, (this, target): (Instance, Value)| {
                crate::preload::add(&this, target_of(lua, target)?);
                Ok(())
            })?,
        ),
        ("PreloadAsync", wrap_yielding.call(preload_async)?),
        (
            "Unpreload",
            lua.create_function(|lua, (this, target): (Instance, Value)| Ok(crate::preload::remove(&this, &key_of(lua, target)?)))?,
        ),
        (
            "IsPreloaded",
            lua.create_function(|lua, (this, target): (Instance, Option<Value>)| match target {
                None => {
                    let (status, fresh) = crate::preload::status(&this);
                    Ok(fresh && status.pending == 0)
                }
                Some(target) => Ok(crate::preload::target_state(&this, &key_of(lua, target)?) == Some(ItemState::Ready)),
            })?,
        ),
        ("WaitForPreload", wrap_yielding.call(wait)?),
        ("GetPreloadStatus", lua.create_function(|lua, this: Instance| status_table(lua, &this))?),
    ])
}

crate::luau_types!(crate::typedefs::TypeSection::ClassMembers("RenderedStorage"), 0, r#"
function Preload(self, target: Instance | AssetRef | string): ()
function PreloadAsync(self, items: { Instance | AssetRef | string } | Instance | AssetRef | string, callback: ((item: any, status: "Loaded" | "Failed", message: string?) -> ())?, timeout: number?): boolean
function Unpreload(self, target: Instance | AssetRef | string): boolean
function IsPreloaded(self, target: (Instance | AssetRef | string)?): boolean
function WaitForPreload(self, timeout: number?): boolean
function GetPreloadStatus(self): { Ready: number, Pending: number, Failed: number }
"#);
