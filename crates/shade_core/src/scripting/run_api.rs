use mlua::{Error, Function, Lua, Table, Value};

use super::runtime_handle;
use super::signal_api::LuaSignal;
use crate::instance::Instance;
use crate::net::NetworkRole;
use crate::signal::GameBindableInput;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameEvent {
    PreSimulation,
    Heartbeat,
    PreRender,
}

pub struct RunEvents {
    pub pre_simulation: GameBindableInput,
    pub heartbeat: GameBindableInput,
    pub pre_render: GameBindableInput,
}

impl Default for RunEvents {
    fn default() -> Self {
        Self {
            pre_simulation: GameBindableInput::new("PreSimulation"),
            heartbeat: GameBindableInput::new("Heartbeat"),
            pre_render: GameBindableInput::new("PreRender"),
        }
    }
}

impl RunEvents {
    pub fn signal(&self, event: FrameEvent) -> &GameBindableInput {
        match event {
            FrameEvent::PreSimulation => &self.pre_simulation,
            FrameEvent::Heartbeat => &self.heartbeat,
            FrameEvent::PreRender => &self.pre_render,
        }
    }

    fn by_name(&self, name: &str) -> Option<&GameBindableInput> {
        match name {
            "PreSimulation" | "Stepped" => Some(&self.pre_simulation),
            "Heartbeat" | "PostSimulation" => Some(&self.heartbeat),
            "PreRender" | "RenderStepped" => Some(&self.pre_render),
            _ => None,
        }
    }
}

pub fn index_member(lua: &Lua, key: &str) -> mlua::Result<Option<Value>> {
    let runtime = runtime_handle(lua)?;
    match runtime.run_events.by_name(key) {
        Some(signal) => lua.create_userdata(LuaSignal(signal.clone())).map(|userdata| Some(Value::UserData(userdata))),
        None => Ok(None),
    }
}

fn system_info(lua: &Lua) -> mlua::Result<Table> {
    let runtime = runtime_handle(lua)?;
    let info = lua.create_table()?;
    info.set("OS", std::env::consts::OS)?;
    info.set("Family", std::env::consts::FAMILY)?;
    info.set("Architecture", std::env::consts::ARCH)?;
    info.set("CPUCount", std::thread::available_parallelism().map(|count| count.get()).unwrap_or(1))?;
    info.set("EngineVersion", env!("CARGO_PKG_VERSION"))?;
    info.set("IsStudio", runtime.is_studio)?;
    info.set("IsServer", runtime.role == NetworkRole::Server)?;
    info.set("IsClient", runtime.role == NetworkRole::Client)?;
    info.set("Uptime", runtime.scheduler.elapsed())?;
    Ok(info)
}

pub fn run_service_methods(lua: &Lua) -> mlua::Result<Vec<(&'static str, Function)>> {
    Ok(vec![
        ("IsServer", lua.create_function(|lua, _: Instance| Ok(runtime_handle(lua)?.role == NetworkRole::Server))?),
        ("IsClient", lua.create_function(|lua, _: Instance| Ok(runtime_handle(lua)?.role == NetworkRole::Client))?),
        ("IsStudio", lua.create_function(|lua, _: Instance| Ok(runtime_handle(lua)?.is_studio))?),
        ("IsRunning", lua.create_function(|_, _: Instance| Ok(true))?),
        ("GetSystemInfo", lua.create_function(|lua, _: Instance| system_info(lua))?),
        (
            "CenterWindow",
            lua.create_function(|_, _: Instance| {
                crate::render::display::request_center_window();
                Ok(())
            })?,
        ),
        ("GetScreenSize", lua.create_function(|_, _: Instance| Ok(crate::datatypes::Vector2::from_vec2(crate::render::display::screen_size())))?),
        ("GetRefreshRate", lua.create_function(|_, _: Instance| Ok(crate::render::display::refresh_rate()))?),
        (
            "Shutdown",
            lua.create_function(|lua, (_, reason): (Instance, Option<String>)| {
                let runtime = runtime_handle(lua)?;
                runtime.output.info(format!("Shutdown requested{}", reason.map(|reason| format!(": {reason}")).unwrap_or_default()));
                runtime.exit_requested.store(true, std::sync::atomic::Ordering::SeqCst);
                Ok(())
            })?,
        ),
    ])
}

pub fn bind_to_close(lua: &Lua, (_, callback): (Instance, Function)) -> mlua::Result<()> {
    let runtime = runtime_handle(lua)?;
    let mut handlers = runtime.close_handlers.lock();
    if handlers.len() >= 256 {
        return Err(Error::runtime("too many BindToClose callbacks"));
    }
    handlers.push(callback);
    Ok(())
}

crate::luau_types!(crate::typedefs::TypeSection::Declarations, 40, r#"
export type SystemInfo = {
	OS: string,
	Family: string,
	Architecture: string,
	CPUCount: number,
	EngineVersion: string,
	IsStudio: boolean,
	IsServer: boolean,
	IsClient: boolean,
	Uptime: number,
}
"#);

crate::luau_types!(crate::typedefs::TypeSection::ClassMembers("RunService"), 0, r#"
Heartbeat: GameBindableInput<number>
PostSimulation: GameBindableInput<number>
PreSimulation: GameBindableInput<number>
Stepped: GameBindableInput<number>
PreRender: GameBindableInput<number>
RenderStepped: GameBindableInput<number>
function IsServer(self): boolean
function CenterWindow(self): ()
function GetScreenSize(self): Vector2
function GetRefreshRate(self): number
function IsClient(self): boolean
function IsStudio(self): boolean
function IsRunning(self): boolean
function GetSystemInfo(self): SystemInfo
function Shutdown(self, reason: string?): ()
"#);

crate::luau_types!(crate::typedefs::TypeSection::ClassMembers("DataModel"), 10, r#"
function BindToClose(self, callback: () -> ()): ()
"#);

crate::luau_types!(crate::typedefs::TypeSection::Globals, 40, r#"
"#);
