pub mod activity;
pub mod ipc;
pub mod worker;

#[cfg(test)]
mod tests;

use std::sync::{Mutex, OnceLock};

use shade_core::bevy::prelude::{App, Local, Res, Update};
use shade_core::extension::ShadeExtension;
use shade_core::instance::classes::SERVICE_INSTANCE;
use shade_core::instance::{ClassDescriptor, ClassMeta, Instance, ServiceScope, WeakInstance, game};
use shade_core::mlua::{Error, Function, Lua, Table};
use shade_core::{ActiveGame, OutputSink};

use worker::{Command, Message, Wanted, Worker};

#[derive(Clone, Default, PartialEq)]
pub struct DiscordState {
    pub application_id: String,
    pub connected: bool,
}

shade_core::tracked_fields!(DiscordState {
    application_id => "ApplicationId",
    connected => "Connected",
});

pub static DISCORD_SERVICE: ClassDescriptor = ClassDescriptor {
    name: "DiscordService",
    superclass: Some(&SERVICE_INSTANCE),
    is_abstract: false,
    meta: ClassMeta::new("*").scope(ServiceScope::Client),
    properties: &[
        shade_core::text_property!(DiscordState, "ApplicationId", "Discord", application_id),
        shade_core::readonly_property!(DiscordState, "Connected", "Discord", Bool, |state| shade_core::instance::Variant::Bool(state.connected)),
    ],
    new_state: || Box::new(DiscordState::default()),
};

static WORKER: OnceLock<Worker> = OnceLock::new();
static SERVICES: Mutex<Vec<WeakInstance>> = Mutex::new(Vec::new());
static ELAPSED_SINCE: Mutex<Option<u64>> = Mutex::new(None);

fn worker() -> &'static Worker {
    WORKER.get_or_init(|| worker::spawn(ipc::candidates))
}

fn remember(service: &Instance) {
    if let Ok(mut services) = SERVICES.lock() {
        services.retain(WeakInstance::is_alive);
        if !services.iter().any(|known| known.upgrade().as_ref() == Some(service)) {
            services.push(service.downgrade());
        }
    }
}

fn application_id(service: &Instance) -> String {
    service.with_state(|state: &DiscordState| state.application_id.trim().to_string()).unwrap_or_default()
}

fn elapsed_start(now: u64) -> u64 {
    ELAPSED_SINCE.lock().map(|mut since| *since.get_or_insert(now)).unwrap_or(now)
}

fn reset_elapsed() {
    if let Ok(mut since) = ELAPSED_SINCE.lock() {
        *since = None;
    }
}

fn set_activity(service: Instance, table: Table) -> shade_core::mlua::Result<()> {
    let now = activity::unix_now();
    let activity = activity::from_table(&table, now, &elapsed_start)?;
    if !shade_core::extension::host().runs_client() {
        return Ok(());
    }
    let id = application_id(&service);
    activity::check_application_id(&id).map_err(Error::runtime)?;
    remember(&service);
    let _ = worker().sender.send(Command::Set(Wanted { application_id: id, activity: Some(activity) }));
    Ok(())
}

fn clear_activity(service: Instance) -> shade_core::mlua::Result<()> {
    reset_elapsed();
    if !shade_core::extension::host().runs_client() {
        return Ok(());
    }
    remember(&service);
    if let Some(worker) = WORKER.get() {
        let _ = worker.sender.send(Command::Clear);
    }
    Ok(())
}

fn publish(service: &Instance, connected: bool) {
    if service.with_state(|state: &DiscordState| state.connected) == Some(!connected) {
        service.update_state(|state: &mut DiscordState| state.connected = connected);
    }
}

fn sync_discord(active: Res<ActiveGame>, output: Res<OutputSink>, mut playing: Local<bool>) {
    let Some(worker) = WORKER.get() else {
        return;
    };
    let output = output.with_source("Discord");
    for message in worker.shared.drain() {
        match message {
            Message::Info(text) => output.info(text),
            Message::Warning(text) => output.warn(text),
        }
    }
    let now_playing = shade_core::extension::is_playing();
    if *playing && !now_playing && shade_core::extension::host().kind == shade_core::extension::HostKind::Studio {
        reset_elapsed();
        let _ = worker.sender.send(Command::Clear);
    }
    *playing = now_playing;
    let connected = worker.shared.connected.load(std::sync::atomic::Ordering::Acquire);
    let mut services: Vec<Instance> = SERVICES.lock().map(|services| services.iter().filter_map(WeakInstance::upgrade).collect()).unwrap_or_default();
    if let Some(service) = active.0.as_ref().and_then(|game| game::get_service(game, DISCORD_SERVICE.name)) {
        services.push(service);
    }
    for service in services {
        publish(&service, connected);
    }
}

struct DiscordPresenceExtension;

impl ShadeExtension for DiscordPresenceExtension {
    fn name(&self) -> &'static str {
        "shade_discord_presence"
    }

    fn classes(&self) -> Vec<&'static ClassDescriptor> {
        vec![&DISCORD_SERVICE]
    }

    fn icons(&self) -> Vec<(&'static str, &'static str)> {
        vec![("DiscordService", concat!(env!("CARGO_MANIFEST_DIR"), "/icons/DiscordService.svg"))]
    }

    fn lua_methods(&self, lua: &Lua, class: &'static ClassDescriptor) -> shade_core::mlua::Result<Vec<(&'static str, Function)>> {
        if !std::ptr::eq(class, &DISCORD_SERVICE) {
            return Ok(Vec::new());
        }
        Ok(vec![
            ("SetActivity", lua.create_function(|_, (service, table): (Instance, Table)| set_activity(service, table))?),
            ("ClearActivity", lua.create_function(|_, service: Instance| clear_activity(service))?),
        ])
    }

    fn build(&self, app: &mut App) {
        app.add_systems(Update, sync_discord);
    }
}

shade_core::shade_extension!(DiscordPresenceExtension);

shade_core::luau_types!(shade_core::typedefs::TypeSection::Declarations, 0, r#"
export type DiscordButton = { Label: string, Url: string }
export type DiscordActivity = {
	Details: string?,
	State: string?,
	LargeImage: string?,
	LargeText: string?,
	SmallImage: string?,
	SmallText: string?,
	StartTimestamp: number?,
	EndTimestamp: number?,
	Elapsed: boolean?,
	PartySize: number?,
	PartyMax: number?,
	Buttons: { DiscordButton }?,
}
"#);

shade_core::luau_types!(shade_core::typedefs::TypeSection::ClassMembers("DiscordService"), 0, r#"
function SetActivity(self, activity: DiscordActivity): ()
function ClearActivity(self): ()
"#);
