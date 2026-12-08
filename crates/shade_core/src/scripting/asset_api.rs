use mlua::{AnyUserData, Error, Function, Lua, MetaMethod, Thread, UserData, UserDataFields, UserDataMethods, Value};

use super::runtime_handle;
use super::scheduler::ResumeArgs;
use crate::assets::{Asset, AssetKind, AssetSource, store};
use crate::instance::{DataModel, Instance};
use crate::tasks::spawn;

pub struct LuaAsset(pub Asset);

impl UserData for LuaAsset {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field(MetaMethod::Type, "Asset");
        fields.add_field_method_get("Id", |_, this| Ok(this.0.id().to_string()));
        fields.add_field_method_get("Kind", |_, this| Ok(this.0.kind().name()));
        fields.add_field_method_get("Size", |_, this| Ok(this.0.bytes().len()));
        fields.add_field_method_get("Source", |_, this| Ok(this.0.source().name()));
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("ToBuffer", |lua, this, ()| lua.create_buffer(&this.0.bytes()[..]));
        methods.add_method("ToString", |lua, this, ()| lua.create_string(&this.0.bytes()[..]));
        methods.add_meta_method(MetaMethod::ToString, |_, this, ()| Ok(format!("Asset {}", this.0.id())));
        methods.add_meta_method(MetaMethod::Eq, |_, this, other: AnyUserData| {
            Ok(other.borrow::<LuaAsset>().is_ok_and(|other| other.0.same_as(&this.0)))
        });
    }
}

#[derive(Clone)]
pub struct LuaAssetRef(pub String);

impl LuaAssetRef {
    fn kind(&self) -> &'static str {
        use crate::instance::AssetFilter;
        [AssetFilter::Mesh, AssetFilter::Image, AssetFilter::Shader, AssetFilter::Video]
            .into_iter()
            .find(|filter| filter.accepts(&self.0))
            .map(AssetFilter::name)
            .unwrap_or("Any")
    }
}

impl UserData for LuaAssetRef {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field(MetaMethod::Type, "AssetRef");
        fields.add_field_method_get("Path", |_, this| Ok(this.0.clone()));
        fields.add_field_method_get("Kind", |_, this| Ok(this.kind()));
        fields.add_field_method_get("Name", |_, this| {
            let (file, part) = crate::mesh::split_mesh_id(&this.0);
            Ok(part.map(str::to_string).unwrap_or_else(|| {
                std::path::Path::new(file).file_stem().map(|stem| stem.to_string_lossy().to_string()).unwrap_or_default()
            }))
        });
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_meta_method(MetaMethod::ToString, |_, this, ()| Ok(this.0.clone()));
        methods.add_meta_method(MetaMethod::Eq, |_, this, other: AnyUserData| {
            Ok(other.borrow::<LuaAssetRef>().is_ok_and(|other| other.0 == this.0))
        });
    }
}

pub fn asset_reference(value: &Value) -> mlua::Result<Option<String>> {
    match value {
        Value::Nil => Ok(None),
        Value::UserData(data) => {
            if let Ok(reference) = data.borrow::<LuaAssetRef>() {
                return Ok(Some(reference.0.clone()));
            }
            if let Ok(asset) = data.borrow::<LuaAsset>() {
                return Ok(Some(asset.0.id().to_string()));
            }
            Err(Error::runtime("expected an AssetRef from AssetService:GetAsset"))
        }
        Value::String(text) => Err(Error::runtime(format!(
            "asset properties take an AssetRef, not a string; use AssetService:GetAsset(\"{}\")",
            text.to_string_lossy()
        ))),
        other => Err(Error::runtime(format!("expected an AssetRef, got {}", other.type_name()))),
    }
}

pub(crate) fn asset_root(lua: &Lua) -> mlua::Result<crate::vfs::Vfs> {
    let runtime = runtime_handle(lua)?;
    Ok(runtime
        .game
        .cast::<DataModel>()
        .and_then(|game| game.file_storage())
        .and_then(|storage| storage.vfs())
        .unwrap_or_else(|| runtime.asset_folder()))
}

pub fn safe_relative_path(path: &str) -> Option<String> {
    let normalized = path.replace('\\', "/");
    let parts: Vec<&str> = normalized.split('/').filter(|part| !part.is_empty() && *part != ".").collect();
    if parts.is_empty() || parts.iter().any(|part| *part == ".." || part.contains(':')) || normalized.starts_with('/') {
        return None;
    }
    Some(parts.join("/"))
}

fn bytes_of(value: &Value) -> mlua::Result<Vec<u8>> {
    match value {
        Value::Buffer(buffer) => Ok(buffer.to_vec()),
        Value::String(text) => Ok(text.as_bytes().to_vec()),
        other => Err(Error::runtime(format!("buffer or string expected, got {}", other.type_name()))),
    }
}

fn get_asset(lua: &Lua, (_, path): (Instance, String)) -> mlua::Result<LuaAssetRef> {
    let normalized = path.trim().replace('\\', "/");
    let normalized = super::sar_api::scoped_asset(lua, &normalized).unwrap_or(normalized);
    let (file, part) = crate::mesh::split_mesh_id(&normalized);
    let file = safe_relative_path(file).ok_or_else(|| Error::runtime(format!("{path} is not a valid asset path")))?;
    let vfs = asset_root(lua)?;
    if vfs.find(&file).is_none_or(|entry| entry.is_dir) {
        return Err(Error::runtime(format!("Asset {file} was not found")));
    }
    Ok(LuaAssetRef(match part {
        Some(part) => crate::mesh::mesh_id(&file, part),
        None => file,
    }))
}

pub fn asset_methods(lua: &Lua, wrap_yielding: &Function) -> mlua::Result<Vec<(&'static str, Function)>> {
    let load = lua.create_function(|lua, (thread, _, path): (Thread, Instance, String)| {
        let path = super::sar_api::scoped_asset(lua, &path).unwrap_or(path);
        if let Some(asset) = store().get(&path) {
            return Ok((true, Some(LuaAsset(asset))));
        }
        let vfs = asset_root(lua)?;
        let remote = runtime_handle(lua)?.scheduler.remote();
        spawn(async move {
            let args = match store().load_file(&vfs, &path).await {
                Ok(asset) => ResumeArgs::success(ResumeArgs::Callback(Box::new(move |lua| {
                    mlua::IntoLuaMulti::into_lua_multi(LuaAsset(asset), lua)
                }))),
                Err(message) => ResumeArgs::Failure(message),
            };
            remote.resume(thread, args);
        });
        Ok((false, None))
    })?;
    let save = lua.create_function(|lua, (thread, _, asset, path): (Thread, Instance, AnyUserData, String)| {
        let asset = asset.borrow::<LuaAsset>()?.0.clone();
        let relative = safe_relative_path(&path).ok_or_else(|| Error::runtime(format!("{path} is not a valid asset path")))?;
        if crate::vfs::is_extension_asset(&relative) {
            return Err(Error::runtime(format!("{relative} is read-only: extensions/ holds the assets extensions ship")));
        }
        let vfs = asset_root(lua)?;
        let remote = runtime_handle(lua)?.scheduler.remote();
        spawn(async move {
            let target = vfs.absolute(&relative);
            let written = match target.parent() {
                Some(parent) => tokio::fs::create_dir_all(parent).await,
                None => Ok(()),
            };
            let written = match written {
                Ok(()) => tokio::fs::write(&target, &asset.bytes()[..]).await,
                Err(error) => Err(error),
            };
            let args = match written {
                Ok(()) => {
                    vfs.rescan_in_background();
                    store().insert(Asset::new(relative.clone(), asset.kind(), asset.bytes().clone(), AssetSource::File(relative.clone())));
                    ResumeArgs::success(ResumeArgs::Callback(Box::new(move |lua| mlua::IntoLuaMulti::into_lua_multi(relative, lua))))
                }
                Err(error) => ResumeArgs::Failure(format!("Could not save {relative}: {error}")),
            };
            remote.resume(thread, args);
        });
        Ok((false, None::<String>))
    })?;
    let read = lua.create_function(|lua, (thread, _, path): (Thread, Instance, String)| {
        let path = super::sar_api::scoped_asset(lua, &path).unwrap_or(path);
        let relative = safe_relative_path(path.trim()).ok_or_else(|| Error::runtime(format!("{path} is not a valid asset path")))?;
        let vfs = asset_root(lua)?;
        let remote = runtime_handle(lua)?.scheduler.remote();
        spawn(async move {
            let absolute = vfs.absolute(&relative);
            let found = vfs.find(&relative).or_else(|| {
                crate::pack::is_file(&absolute).then(|| crate::vfs::VfsEntry {
                    path: relative.clone(),
                    parent: String::new(),
                    name: String::new(),
                    extension: String::new(),
                    is_dir: false,
                })
            });
            let args = match found {
                None => match crate::pack::missing_pak(&absolute) {
                    Some(pak) => ResumeArgs::Failure(format!("Asset {relative} is in {pak}, which is not installed")),
                    None => ResumeArgs::Failure(format!("Asset {relative} was not found")),
                },
                Some(entry) if entry.is_dir => ResumeArgs::Failure(format!("{relative} is a folder, not a file")),
                Some(entry) => match vfs.read(&entry.path).await {
                    Ok(bytes) => ResumeArgs::success(ResumeArgs::Callback(Box::new(move |lua| {
                        mlua::IntoLuaMulti::into_lua_multi(lua.create_string(&bytes)?, lua)
                    }))),
                    Err(error) => ResumeArgs::Failure(format!("Could not read {relative}: {error}")),
                },
            };
            remote.resume(thread, args);
        });
        Ok((false, None::<String>))
    })?;
    Ok(vec![
        ("ReadAsync", wrap_yielding.call::<Function>(read)?),
        ("LoadAsync", wrap_yielding.call::<Function>(load)?),
        ("SaveAsync", wrap_yielding.call::<Function>(save)?),
        ("GetAsset", lua.create_function(get_asset)?),
        ("Get", lua.create_function(|_, (_, id): (Instance, String)| Ok(store().get(&id).map(LuaAsset)))?),
        (
            "Create",
            lua.create_function(|_, (_, id, data, kind): (Instance, String, Value, Option<String>)| {
                let kind = match kind {
                    Some(name) => AssetKind::from_name(&name).ok_or_else(|| Error::runtime(format!("{name} is not an asset kind")))?,
                    None => AssetKind::from_extension(id.rsplit('.').next().unwrap_or_default()),
                };
                Ok(LuaAsset(store().insert_bytes(id, kind, bytes_of(&data)?, AssetSource::Script)))
            })?,
        ),
        ("Remove", lua.create_function(|_, (_, id): (Instance, String)| Ok(store().remove(&id)))?),
        ("GetIds", lua.create_function(|_, _: Instance| Ok(store().ids()))?),
        ("IsAsset", lua.create_function(is_asset)?),
        ("GetPaks", lua.create_function(get_paks)?),
        ("IsPakInstalled", lua.create_function(|_, (_, name): (Instance, String)| Ok(crate::pack::is_pak_installed(&name)))?),
    ])
}

fn is_asset(lua: &Lua, (_, path): (Instance, String)) -> mlua::Result<bool> {
    let path = path.trim().replace('\\', "/");
    let path = super::sar_api::scoped_asset(lua, &path).unwrap_or(path);
    let Some(relative) = safe_relative_path(&path) else {
        return Ok(false);
    };
    Ok(crate::pack::is_file(&asset_root(lua)?.absolute(&relative)))
}

fn get_paks(lua: &Lua, _: Instance) -> mlua::Result<mlua::Table> {
    let paks = crate::pack::paks();
    let list = lua.create_table_with_capacity(paks.len(), 0)?;
    for pak in paks {
        let entry = lua.create_table_with_capacity(0, 3)?;
        entry.set("Name", pak.name)?;
        entry.set("Required", pak.required)?;
        entry.set("Installed", pak.installed)?;
        list.push(entry)?;
    }
    Ok(list)
}

crate::luau_types!(crate::typedefs::TypeSection::Declarations, 29, r#"
declare extern type AssetRef with
	Path: string
	Name: string
	Kind: "Image" | "Mesh" | "Shader" | "Video" | "Any"
end
"#);

crate::luau_types!(crate::typedefs::TypeSection::Declarations, 30, r#"
declare extern type Asset with
	Id: string
	Kind: "Image" | "Audio" | "Model" | "Mesh" | "Text" | "Video" | "Binary"
	Size: number
	Source: string
	function ToBuffer(self): buffer
	function ToString(self): string
end
"#);

crate::luau_types!(crate::typedefs::TypeSection::ClassMembers("AssetService"), 1, r#"
function GetAsset(self, path: string): AssetRef
function IsAsset(self, path: string): boolean
function GetPaks(self): { { Name: string, Required: boolean, Installed: boolean } }
function IsPakInstalled(self, name: string): boolean
"#);

crate::luau_types!(crate::typedefs::TypeSection::ClassMembers("AssetService"), 0, r#"
AssetAdded: GameBindableInput<Asset>
function ReadAsync(self, path: string): string
function LoadAsync(self, path: string): Asset
function SaveAsync(self, asset: Asset, path: string): string
function Get(self, id: string): Asset?
function Create(self, id: string, data: buffer | string, kind: string?): Asset
function Remove(self, id: string): boolean
function GetIds(self): { string }
"#);
