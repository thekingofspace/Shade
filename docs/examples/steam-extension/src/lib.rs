use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, OnceLock};

use shade_core::bevy::prelude::{App, Update};
use shade_core::extension::ShadeExtension;
use shade_core::instance::classes::{BASE_INSTANCE, SERVICE_INSTANCE, no_state_box, read};
use shade_core::instance::{ClassDescriptor, ClassMeta, Instance, PropertyDescriptor, PropertyKind, ServiceScope, Variant, WeakInstance};
use shade_core::mlua::{Error, Function, Lua, Value};
use shade_core::scripting::signal_api::LuaSignal;
use steamworks::{CallbackHandle, Client, FriendFlags, FriendState, PersonaStateChange, SteamId};

const APP_ID: u32 = 480;

struct Steam {
    client: Client,
    _persona: CallbackHandle,
}

static STEAM: OnceLock<Option<Steam>> = OnceLock::new();
static CHANGED: Mutex<Vec<u64>> = Mutex::new(Vec::new());
static HANDLES: LazyLock<Mutex<HashMap<u64, WeakInstance>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

fn start() -> Option<Steam> {
    match Client::init_app(APP_ID) {
        Ok(client) => {
            let persona = client.register_callback(|change: PersonaStateChange| {
                if let Ok(mut changed) = CHANGED.lock() {
                    changed.push(change.steam_id.raw());
                }
            });
            Some(Steam { client, _persona: persona })
        }
        Err(error) => {
            shade_core::bevy::log::warn!("Steam is not available: {error}");
            None
        }
    }
}

fn steam() -> Option<&'static Client> {
    STEAM.get().and_then(Option::as_ref).map(|steam| &steam.client)
}

#[derive(Clone, Default, PartialEq)]
pub struct HandleState {
    pub steam_id: u64,
    pub persona_name: String,
    pub online: bool,
}

shade_core::tracked_fields!(HandleState {
    persona_name => "PersonaName",
    online => "Online",
});

pub static STEAM_SERVICE: ClassDescriptor = ClassDescriptor {
    name: "SteamService",
    superclass: Some(&SERVICE_INSTANCE),
    is_abstract: false,
    meta: ClassMeta::new("*").scope(ServiceScope::Client),
    properties: &[
        PropertyDescriptor {
            name: "Available",
            kind: PropertyKind::Bool,
            category: "Steam",
            read_only: true,
            serialized: false,
            get: |_| Variant::Bool(steam().is_some()),
            set: None,
        },
        PropertyDescriptor {
            name: "AppId",
            kind: PropertyKind::Number,
            category: "Steam",
            read_only: true,
            serialized: false,
            get: |_| Variant::Number(APP_ID as f64),
            set: None,
        },
    ],
    new_state: no_state_box,
};

pub static STEAM_HANDLE: ClassDescriptor = ClassDescriptor {
    name: "SteamHandle",
    superclass: Some(&BASE_INSTANCE),
    is_abstract: false,
    meta: ClassMeta::new("*"),
    properties: &[
        PropertyDescriptor {
            name: "SteamId",
            kind: PropertyKind::String,
            category: "Steam",
            read_only: true,
            serialized: false,
            get: |instance| Variant::String(read(instance, |state: &HandleState| state.steam_id.to_string())),
            set: None,
        },
        shade_core::readonly_property!(HandleState, "PersonaName", "Steam", String, |state| Variant::String(state.persona_name.clone())),
        shade_core::readonly_property!(HandleState, "Online", "Steam", Bool, |state| Variant::Bool(state.online)),
    ],
    new_state: || Box::new(HandleState::default()),
};

fn steam_id(instance: &Instance) -> u64 {
    instance.with_state(|state: &HandleState| state.steam_id).unwrap_or(0)
}

fn refresh(instance: &Instance) {
    let Some(client) = steam() else {
        return;
    };
    let raw = steam_id(instance);
    let (name, online) = if client.user().steam_id().raw() == raw {
        (client.friends().name(), client.user().logged_on())
    } else {
        let friend = client.friends().get_friend(SteamId::from_raw(raw));
        (friend.name(), friend.state() != FriendState::Offline)
    };
    instance.update_state(|state: &mut HandleState| {
        state.persona_name = name.clone();
        state.online = online;
    });
    let _ = instance.set_name(name);
}

fn handle(id: SteamId) -> Instance {
    let raw = id.raw();
    if let Some(existing) = HANDLES.lock().ok().and_then(|handles| handles.get(&raw).and_then(WeakInstance::upgrade)) {
        return existing;
    }
    let instance = Instance::new_of(&STEAM_HANDLE);
    let _ = instance.set_archivable(false);
    instance.with_state_mut(|state: &mut HandleState| state.steam_id = raw);
    if let Ok(mut handles) = HANDLES.lock() {
        handles.retain(|_, handle| handle.is_alive());
        handles.insert(raw, instance.downgrade());
    }
    refresh(&instance);
    instance
}

fn pump() {
    let Some(client) = steam() else {
        return;
    };
    client.run_callbacks();
    let changed: Vec<u64> = CHANGED.lock().map(|mut changed| std::mem::take(&mut *changed)).unwrap_or_default();
    for raw in changed {
        let instance = HANDLES.lock().ok().and_then(|handles| handles.get(&raw).and_then(WeakInstance::upgrade));
        if let Some(instance) = instance {
            refresh(&instance);
            instance.signals().event("PersonaChanged").fire(Vec::new());
        }
    }
}

fn local_user(this: &Instance) -> Result<&'static Client, Error> {
    let client = steam().ok_or_else(|| Error::runtime("Steam is not available"))?;
    if client.user().steam_id().raw() != steam_id(this) {
        return Err(Error::runtime("only the local user's SteamHandle can do this"));
    }
    Ok(client)
}

struct SteamExtension;

impl ShadeExtension for SteamExtension {
    fn name(&self) -> &'static str {
        "shade_steam"
    }

    fn classes(&self) -> Vec<&'static ClassDescriptor> {
        vec![&STEAM_SERVICE, &STEAM_HANDLE]
    }

    fn icons(&self) -> Vec<(&'static str, &'static str)> {
        vec![
            ("SteamService", concat!(env!("CARGO_MANIFEST_DIR"), "/icons/SteamService.svg")),
            ("SteamHandle", concat!(env!("CARGO_MANIFEST_DIR"), "/icons/SteamHandle.svg")),
        ]
    }

    fn lua_methods(&self, lua: &Lua, class: &'static ClassDescriptor) -> shade_core::mlua::Result<Vec<(&'static str, Function)>> {
        if std::ptr::eq(class, &STEAM_SERVICE) {
            return Ok(vec![("GetLocalUser", lua.create_function(|_, _this: Instance| Ok(steam().map(|client| handle(client.user().steam_id()))))?)]);
        }
        if std::ptr::eq(class, &STEAM_HANDLE) {
            return Ok(vec![
                (
                    "GetFriends",
                    lua.create_function(|_, this: Instance| {
                        let client = local_user(&this)?;
                        Ok(client.friends().get_friends(FriendFlags::IMMEDIATE).into_iter().map(|friend| handle(friend.id())).collect::<Vec<_>>())
                    })?,
                ),
                (
                    "SetRichPresence",
                    lua.create_function(|_, (this, key, value): (Instance, String, Option<String>)| Ok(local_user(&this)?.friends().set_rich_presence(&key, value.as_deref())))?,
                ),
            ]);
        }
        Ok(Vec::new())
    }

    fn index(&self, lua: &Lua, instance: &Instance, key: &str) -> shade_core::mlua::Result<Option<Value>> {
        if key == "PersonaChanged" && std::ptr::eq(instance.class(), &STEAM_HANDLE) {
            return Ok(Some(Value::UserData(lua.create_userdata(LuaSignal(instance.signals().event("PersonaChanged")))?)));
        }
        Ok(None)
    }

    fn build(&self, app: &mut App) {
        STEAM.get_or_init(start);
        app.add_systems(Update, pump);
    }
}

shade_core::shade_extension!(SteamExtension);

shade_core::luau_types!(shade_core::typedefs::TypeSection::ClassMembers("SteamService"), 0, r#"
function GetLocalUser(self): SteamHandle?
"#);

shade_core::luau_types!(shade_core::typedefs::TypeSection::ClassMembers("SteamHandle"), 0, r#"
PersonaChanged: GameBindableInput<()>
function GetFriends(self): { SteamHandle }
function SetRichPresence(self, key: string, value: string?): boolean
"#);
