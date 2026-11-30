use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, LazyLock};

use bevy::math::Vec2;
use mlua::{Lua, MetaMethod, Table, UserData, UserDataFields, UserDataMethods, Value};
use parking_lot::{Mutex, RwLock};
use serde::Deserialize;
use serde_json::{Map, Value as Json};

use crate::instance::{ClassHandle, Instance, ModuleScript, Script, Variant, WeakInstance};
use crate::scripting::signal_api::LuaSignal;
use crate::signal::GameBindableInput;

pub const PLUGINS_DIR: &str = "plugins";
pub const MANIFEST: &str = "meta.json";
const SETTINGS_DIR: &str = ".shade/plugins";

#[derive(Clone, Debug, Deserialize)]
pub struct Manifest {
    #[serde(default)]
    pub name: String,
    #[serde(alias = "start", alias = "entry")]
    pub main: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub version: String,
}

#[derive(Clone, Debug)]
pub struct Discovered {
    pub directory: PathBuf,
    pub manifest: Result<Manifest, String>,
}

pub fn plugins_dir(project_root: &Path) -> PathBuf {
    project_root.join(PLUGINS_DIR)
}

pub fn discover(project_root: &Path) -> Vec<Discovered> {
    let Ok(entries) = std::fs::read_dir(plugins_dir(project_root)) else {
        return Vec::new();
    };
    let mut found: Vec<Discovered> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .map(|directory| {
            let manifest = std::fs::read(directory.join(MANIFEST))
                .map_err(|error| format!("{}: {error}", directory.join(MANIFEST).display()))
                .and_then(|bytes| serde_json::from_slice::<Manifest>(&bytes).map_err(|error| format!("{}: {error}", directory.join(MANIFEST).display())))
                .map(|mut manifest| {
                    if manifest.name.trim().is_empty() {
                        manifest.name = directory.file_name().map(|name| name.to_string_lossy().to_string()).unwrap_or_default();
                    }
                    manifest.main = manifest.main.trim().replace('\\', "/");
                    manifest
                });
            Discovered { directory, manifest }
        })
        .collect();
    found.sort_by(|a, b| a.directory.cmp(&b.directory));
    found
}

fn relative(project_root: &Path, path: &Path) -> String {
    path.strip_prefix(project_root).unwrap_or(path).to_string_lossy().replace('\\', "/")
}

fn script_name(file: &str) -> Option<(&str, bool)> {
    if file.ends_with(crate::layout::BEHAVIOUR_SUFFIX) {
        return None;
    }
    if let Some(name) = file.strip_suffix(crate::layout::SCRIPT_SUFFIX) {
        return Some((name, true));
    }
    file.strip_suffix(crate::layout::MODULE_SUFFIX).map(|name| (name, false))
}

fn build_folder(project_root: &Path, directory: &Path, parent: &Instance, main: &Path, found_main: &mut Option<Instance>) -> Result<(), String> {
    let mut entries: Vec<PathBuf> = std::fs::read_dir(directory).map_err(|error| format!("{}: {error}", directory.display()))?.flatten().map(|entry| entry.path()).collect();
    entries.sort();
    for path in entries {
        let file = path.file_name().map(|name| name.to_string_lossy().to_string()).unwrap_or_default();
        if file.starts_with('.') || file == MANIFEST {
            continue;
        }
        if path.is_dir() {
            let folder = Instance::new("Folder").map_err(|error| error.to_string())?;
            folder.set_name(&file).map_err(|error| error.to_string())?;
            build_folder(project_root, &path, &folder, main, found_main)?;
            folder.set_parent(Some(parent)).map_err(|error| error.to_string())?;
            continue;
        }
        if file.ends_with(&format!(".{}", crate::project::MODEL_EXTENSION)) {
            let bytes = std::fs::read(&path).map_err(|error| format!("{}: {error}", path.display()))?;
            let model = crate::project::load_model_bytes(&bytes).map_err(|error| format!("{}: {error}", path.display()))?;
            model.set_parent(Some(parent)).map_err(|error| error.to_string())?;
            continue;
        }
        let Some((name, is_script)) = script_name(&file) else {
            continue;
        };
        let is_main = path == main;
        let instance = if is_script || is_main {
            let script = Script::new();
            script.set_source_path(relative(project_root, &path));
            script.into_instance()
        } else {
            let module = ModuleScript::new();
            module.set_source_path(relative(project_root, &path));
            module.into_instance()
        };
        instance.set_name(name).map_err(|error| error.to_string())?;
        instance.set_parent(Some(parent)).map_err(|error| error.to_string())?;
        if is_main {
            *found_main = Some(instance);
        }
    }
    Ok(())
}

pub fn build_tree(project_root: &Path, discovered: &Discovered) -> Result<(Instance, Instance), String> {
    let manifest = discovered.manifest.as_ref().map_err(Clone::clone)?;
    if manifest.main.is_empty() {
        return Err(format!("{} has no \"main\" entry", discovered.directory.join(MANIFEST).display()));
    }
    let root = Instance::new("Folder").map_err(|error| error.to_string())?;
    root.set_name(&manifest.name).map_err(|error| error.to_string())?;
    let main = discovered.directory.join(&manifest.main);
    let mut found_main = None;
    build_folder(project_root, &discovered.directory, &root, &main, &mut found_main)?;
    let main = found_main.ok_or_else(|| format!("{}: the main file {} was not found", manifest.name, manifest.main))?;
    Ok((root, main))
}

pub const DEFAULT_TAB: &str = "Plugins";

pub struct PluginToolbar {
    pub id: u64,
    pub plugin: String,
    pub name: String,
    pub tab: String,
}

pub struct PluginButton {
    pub id: u64,
    pub plugin: String,
    pub toolbar: u64,
    pub text: Mutex<String>,
    pub tooltip: Mutex<String>,
    pub icon: Mutex<String>,
    pub enabled: AtomicBool,
    pub active: AtomicBool,
    pub click: GameBindableInput,
}

static BUTTONS: LazyLock<RwLock<Vec<Arc<PluginButton>>>> = LazyLock::new(|| RwLock::new(Vec::new()));
static TOOLBARS: LazyLock<RwLock<Vec<Arc<PluginToolbar>>>> = LazyLock::new(|| RwLock::new(Vec::new()));
static NEXT_BUTTON: AtomicU64 = AtomicU64::new(1);
static WIDGET_SIZES: LazyLock<Mutex<HashMap<usize, Vec2>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

pub fn buttons() -> Vec<Arc<PluginButton>> {
    BUTTONS.read().clone()
}

pub fn toolbars() -> Vec<Arc<PluginToolbar>> {
    TOOLBARS.read().clone()
}

pub fn ribbon_tabs() -> Vec<String> {
    let mut tabs: Vec<String> = Vec::new();
    for toolbar in TOOLBARS.read().iter() {
        if toolbar.tab != DEFAULT_TAB && !tabs.contains(&toolbar.tab) {
            tabs.push(toolbar.tab.clone());
        }
    }
    tabs
}

fn create_toolbar(plugin: &str, name: &str, tab: &str) -> Arc<PluginToolbar> {
    let toolbar = Arc::new(PluginToolbar {
        id: NEXT_BUTTON.fetch_add(1, Ordering::Relaxed),
        plugin: plugin.to_string(),
        name: name.to_string(),
        tab: if tab.trim().is_empty() { DEFAULT_TAB.to_string() } else { tab.trim().to_string() },
    });
    TOOLBARS.write().push(toolbar.clone());
    toolbar
}

fn create_button(plugin: &PluginContext, toolbar: u64, text: String, tooltip: Option<String>, icon: Option<Value>) -> mlua::Result<LuaPluginButton> {
    let icon = match icon {
        Some(Value::String(path)) => plugin.directory.join(path.to_str()?.trim()).to_string_lossy().to_string(),
        Some(value) => crate::scripting::asset_api::asset_reference(&value)?
            .map(|path| plugin.project_root.join(crate::project::ASSETS_DIR).join(path).to_string_lossy().to_string())
            .unwrap_or_default(),
        None => String::new(),
    };
    let button = Arc::new(PluginButton {
        id: NEXT_BUTTON.fetch_add(1, Ordering::Relaxed),
        plugin: plugin.name.clone(),
        toolbar,
        text: Mutex::new(text),
        tooltip: Mutex::new(tooltip.unwrap_or_default()),
        icon: Mutex::new(icon),
        enabled: AtomicBool::new(true),
        active: AtomicBool::new(false),
        click: GameBindableInput::new("Click"),
    });
    BUTTONS.write().push(button.clone());
    Ok(LuaPluginButton(button))
}

pub fn widget_size(widget: &Instance) -> Option<Vec2> {
    WIDGET_SIZES.lock().get(&widget.ptr_id()).copied()
}

pub fn set_widget_size(widget: &Instance, size: Vec2) {
    WIDGET_SIZES.lock().insert(widget.ptr_id(), size);
}

pub struct PluginContext {
    pub name: String,
    pub directory: PathBuf,
    pub project_root: PathBuf,
    default_toolbar: Mutex<Option<u64>>,
    pub gui: Instance,
    pub unloading: GameBindableInput,
    settings_path: PathBuf,
    settings: Mutex<Map<String, Json>>,
    widgets: Mutex<Vec<WeakInstance>>,
}

impl PluginContext {
    pub fn new(project_root: &Path, name: &str, directory: PathBuf, gui: Instance) -> Arc<Self> {
        let file = crate::layout::sanitize(name);
        let settings_path = project_root.join(SETTINGS_DIR).join(format!("{file}.json"));
        let settings = std::fs::read(&settings_path)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Map<String, Json>>(&bytes).ok())
            .unwrap_or_default();
        Arc::new(Self {
            name: name.to_string(),
            directory,
            project_root: project_root.to_path_buf(),
            default_toolbar: Mutex::new(None),
            gui,
            unloading: GameBindableInput::new("Unloading"),
            settings_path,
            settings: Mutex::new(settings),
            widgets: Mutex::new(Vec::new()),
        })
    }

    pub fn unload(&self) {
        if self.unloading.has_bindings() {
            self.unloading.fire(Vec::new());
        }
        BUTTONS.write().retain(|button| button.plugin != self.name);
        TOOLBARS.write().retain(|toolbar| toolbar.plugin != self.name);
        for widget in self.widgets.lock().drain(..).filter_map(|widget| widget.upgrade()) {
            WIDGET_SIZES.lock().remove(&widget.ptr_id());
            let _ = widget.destroy();
        }
    }

    fn save_settings(&self) {
        let path = self.settings_path.clone();
        let bytes = serde_json::to_vec_pretty(&*self.settings.lock()).unwrap_or_default();
        crate::tasks::spawn_blocking(move || {
            if let Some(parent) = path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let _ = std::fs::write(path, bytes);
        });
    }
}

#[derive(Clone)]
pub struct LuaPlugin(pub Arc<PluginContext>);

#[derive(Clone)]
pub struct LuaPluginButton(pub Arc<PluginButton>);

#[derive(Clone)]
pub struct LuaPluginToolbar(pub Arc<PluginToolbar>, pub Arc<PluginContext>);

impl UserData for LuaPluginToolbar {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field(MetaMethod::Type, "PluginToolbar");
        fields.add_field_method_get("Name", |_, this| Ok(this.0.name.clone()));
        fields.add_field_method_get("Tab", |_, this| Ok(this.0.tab.clone()));
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("CreateButton", |_, this, (text, tooltip, icon): (String, Option<String>, Option<Value>)| {
            create_button(&this.1, this.0.id, text, tooltip, icon)
        });
        methods.add_method("Destroy", |_, this, ()| {
            let id = this.0.id;
            TOOLBARS.write().retain(|toolbar| toolbar.id != id);
            BUTTONS.write().retain(|button| button.toolbar != id);
            Ok(())
        });
    }
}

fn option<T: mlua::FromLua>(options: &Option<Table>, key: &str) -> mlua::Result<Option<T>> {
    match options {
        Some(table) => table.get::<Option<T>>(key),
        None => Ok(None),
    }
}

impl UserData for LuaPlugin {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field(MetaMethod::Type, "Plugin");
        fields.add_field_method_get("Name", |_, this| Ok(this.0.name.clone()));
        fields.add_field_method_get("Unloading", |_, this| Ok(LuaSignal(this.0.unloading.clone())));
        fields.add_field_method_get("GUI", |_, this| Ok(this.0.gui.clone()));
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("CreateWidget", |_, this, (title, options): (String, Option<Table>)| {
            let widget = Instance::new_of(&crate::instance::plugin::PLUGIN_WIDGET);
            widget.set_name(&title).map_err(crate::scripting::instance_api::to_lua_error)?;
            let size = option::<crate::datatypes::Vector2>(&options, "Size")?.unwrap_or(crate::datatypes::Vector2::new(320.0, 420.0));
            let minimum = option::<crate::datatypes::Vector2>(&options, "MinimumSize")?.unwrap_or(crate::datatypes::Vector2::new(160.0, 120.0));
            let set = |name: &str, value: Variant| widget.set_property(name, value).map_err(crate::scripting::instance_api::to_lua_error);
            set("Title", Variant::String(title.clone()))?;
            set("FloatingSize", Variant::Vector2(size))?;
            set("MinimumSize", Variant::Vector2(minimum))?;
            set("Resizable", Variant::Bool(option::<bool>(&options, "Resizable")?.unwrap_or(true)))?;
            set("Enabled", Variant::Bool(option::<bool>(&options, "Enabled")?.unwrap_or(false)))?;
            widget.set_parent(Some(&this.0.gui)).map_err(crate::scripting::instance_api::to_lua_error)?;
            this.0.widgets.lock().push(widget.downgrade());
            Ok(widget)
        });
        methods.add_method("CreateToolbar", |_, this, (name, tab): (String, Option<String>)| {
            Ok(LuaPluginToolbar(create_toolbar(&this.0.name, &name, tab.as_deref().unwrap_or(DEFAULT_TAB)), this.0.clone()))
        });
        methods.add_method("CreateToolbarButton", |_, this, (text, tooltip, icon): (String, Option<String>, Option<Value>)| {
            let toolbar = {
                let mut default = this.0.default_toolbar.lock();
                match *default {
                    Some(id) => id,
                    None => {
                        let id = create_toolbar(&this.0.name, &this.0.name, DEFAULT_TAB).id;
                        *default = Some(id);
                        id
                    }
                }
            };
            create_button(&this.0, toolbar, text, tooltip, icon)
        });
        methods.add_method("GetSetting", |lua, this, key: String| {
            let value = this.0.settings.lock().get(&key).cloned();
            match value {
                Some(value) => crate::scripting::datastore_api::json_to_lua(lua, &value),
                None => Ok(Value::Nil),
            }
        });
        methods.add_method("SetSetting", |_, this, (key, value): (String, Value)| {
            let json = crate::scripting::datastore_api::lua_to_json(&value, 0).map_err(mlua::Error::runtime)?;
            {
                let mut settings = this.0.settings.lock();
                if json.is_null() {
                    settings.remove(&key);
                } else {
                    settings.insert(key, json);
                }
            }
            this.0.save_settings();
            Ok(())
        });
        methods.add_meta_method(MetaMethod::ToString, |_, this, ()| Ok(format!("Plugin {}", this.0.name)));
    }
}

impl UserData for LuaPluginButton {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field(MetaMethod::Type, "PluginButton");
        fields.add_field_method_get("Click", |_, this| Ok(LuaSignal(this.0.click.clone())));
        fields.add_field_method_get("Text", |_, this| Ok(this.0.text.lock().clone()));
        fields.add_field_method_set("Text", |_, this, text: String| {
            *this.0.text.lock() = text;
            Ok(())
        });
        fields.add_field_method_get("Tooltip", |_, this| Ok(this.0.tooltip.lock().clone()));
        fields.add_field_method_set("Tooltip", |_, this, text: String| {
            *this.0.tooltip.lock() = text;
            Ok(())
        });
        fields.add_field_method_get("Enabled", |_, this| Ok(this.0.enabled.load(Ordering::Relaxed)));
        fields.add_field_method_set("Enabled", |_, this, enabled: bool| {
            this.0.enabled.store(enabled, Ordering::Relaxed);
            Ok(())
        });
        fields.add_field_method_get("Active", |_, this| Ok(this.0.active.load(Ordering::Relaxed)));
        fields.add_field_method_set("Active", |_, this, active: bool| {
            this.0.active.store(active, Ordering::Relaxed);
            Ok(())
        });
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("Destroy", |_, this, ()| {
            let id = this.0.id;
            BUTTONS.write().retain(|button| button.id != id);
            this.0.click.disconnect_all();
            Ok(())
        });
    }
}

struct Selection {
    items: Vec<WeakInstance>,
    pending: Option<Vec<Instance>>,
}

static SELECTION: LazyLock<Mutex<Selection>> = LazyLock::new(|| Mutex::new(Selection { items: Vec::new(), pending: None }));
static SELECTION_CHANGED: LazyLock<GameBindableInput> = LazyLock::new(|| GameBindableInput::new("SelectionChanged"));

pub fn selection() -> Vec<Instance> {
    SELECTION.lock().items.iter().filter_map(WeakInstance::upgrade).filter(|instance| !instance.is_destroyed()).collect()
}

pub fn selection_changed_signal() -> GameBindableInput {
    SELECTION_CHANGED.clone()
}

fn store(items: Vec<Instance>, from_script: bool) {
    let changed = {
        let mut selection = SELECTION.lock();
        let current: Vec<Instance> = selection.items.iter().filter_map(WeakInstance::upgrade).collect();
        if current == items {
            false
        } else {
            selection.items = items.iter().map(Instance::downgrade).collect();
            if from_script {
                selection.pending = Some(items);
            }
            true
        }
    };
    if changed && SELECTION_CHANGED.has_bindings() {
        SELECTION_CHANGED.fire(Vec::new());
    }
}

pub fn sync_selection_from_studio(items: Vec<Instance>) {
    store(items, false);
}

pub fn take_script_selection() -> Option<Vec<Instance>> {
    SELECTION.lock().pending.take()
}

fn instances(list: Table) -> mlua::Result<Vec<Instance>> {
    list.sequence_values::<Instance>().collect()
}

pub fn selection_methods(lua: &Lua) -> mlua::Result<Vec<(&'static str, mlua::Function)>> {
    Ok(vec![
        ("Get", lua.create_function(|_, _: Instance| Ok(selection()))?),
        ("Set", lua.create_function(|_, (_, list): (Instance, Table)| {
            store(instances(list)?, true);
            Ok(())
        })?),
        ("Add", lua.create_function(|_, (_, list): (Instance, Table)| {
            let mut items = selection();
            for instance in instances(list)? {
                if !items.contains(&instance) {
                    items.push(instance);
                }
            }
            store(items, true);
            Ok(())
        })?),
        ("Remove", lua.create_function(|_, (_, list): (Instance, Table)| {
            let removed = instances(list)?;
            store(selection().into_iter().filter(|instance| !removed.contains(instance)).collect(), true);
            Ok(())
        })?),
        ("Clear", lua.create_function(|_, _: Instance| {
            store(Vec::new(), true);
            Ok(())
        })?),
    ])
}

crate::luau_types!(crate::typedefs::TypeSection::ClassMembers("SelectionService"), 0, r#"
SelectionChanged: GameBindableInput<()>
function Get(self): { Instance }
function Set(self, instances: { Instance }): ()
function Add(self, instances: { Instance }): ()
function Remove(self, instances: { Instance }): ()
function Clear(self): ()
"#);

crate::luau_types!(crate::typedefs::TypeSection::Declarations, 60, r#"
export type PluginButton = {
	Click: GameBindableInput<()>,
	Text: string,
	Tooltip: string,
	Enabled: boolean,
	Active: boolean,
	Destroy: (self: PluginButton) -> (),
}

export type PluginWidgetOptions = {
	Size: Vector2?,
	MinimumSize: Vector2?,
	Resizable: boolean?,
	Enabled: boolean?,
}

export type PluginToolbar = {
	Name: string,
	Tab: string,
	CreateButton: (self: PluginToolbar, text: string, tooltip: string?, icon: (AssetRef | string)?) -> PluginButton,
	Destroy: (self: PluginToolbar) -> (),
}

export type Plugin = {
	Name: string,
	GUI: PluginGUI,
	Unloading: GameBindableInput<()>,
	CreateWidget: (self: Plugin, title: string, options: PluginWidgetOptions?) -> PluginWidget,
	CreateToolbar: (self: Plugin, name: string, tab: string?) -> PluginToolbar,
	CreateToolbarButton: (self: Plugin, text: string, tooltip: string?, icon: (AssetRef | string)?) -> PluginButton,
	GetSetting: (self: Plugin, key: string) -> any,
	SetSetting: (self: Plugin, key: string, value: any) -> (),
}
"#);

crate::luau_types!(crate::typedefs::TypeSection::Globals, 60, r#"
declare plugin: Plugin
"#);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plugins_are_discovered_and_built_as_instance_trees() {
        let root = std::env::temp_dir().join(format!("shade-plugin-test-{}", uuid::Uuid::new_v4()));
        let directory = plugins_dir(&root).join("Tool");
        std::fs::create_dir_all(directory.join("Lib")).unwrap();
        std::fs::write(directory.join(MANIFEST), r#"{"name": "My Tool", "main": "Main.luau"}"#).unwrap();
        std::fs::write(directory.join("Main.luau"), "print('hi')").unwrap();
        std::fs::write(directory.join("Lib").join("Helper.luau"), "return {}").unwrap();
        std::fs::write(directory.join("Lib").join("Runner.script.luau"), "print('run')").unwrap();
        std::fs::create_dir_all(plugins_dir(&root).join("Broken")).unwrap();
        let found = discover(&root);
        assert_eq!(found.len(), 2);
        let broken = found.iter().find(|plugin| plugin.directory.ends_with("Broken")).unwrap();
        assert!(broken.manifest.is_err());
        let tool = found.iter().find(|plugin| plugin.directory.ends_with("Tool")).unwrap();
        let (tree, main) = build_tree(&root, tool).unwrap();
        assert_eq!(tree.name(), "My Tool");
        assert_eq!(main.class_name(), "Script");
        assert_eq!(main.parent().as_ref(), Some(&tree));
        let lib = tree.find_first_child("Lib", false).unwrap();
        assert_eq!(lib.find_first_child("Helper", false).unwrap().class_name(), "ModuleScript");
        assert_eq!(lib.find_first_child("Runner", false).unwrap().class_name(), "Script");
        assert_eq!(main.get_property("SourcePath").unwrap(), Variant::String(String::from("plugins/Tool/Main.luau")));
        std::fs::remove_dir_all(root).unwrap();
    }
}
