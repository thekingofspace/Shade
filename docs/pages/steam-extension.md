# Example: Steam extension

This page walks through a small [Rust extension](extensions.md) that connects a game to Steam with the [`steamworks`](https://crates.io/crates/steamworks) crate. It is a starting point, not a complete Steam integration: it signs in, reads the local user and their friends, sets rich presence and reports persona changes. The full source is in [`docs/examples/steam-extension/`](https://github.com/thekingofspace/Shade/tree/master/docs/examples/steam-extension) in the Shade repository.

It adds:

- a **`SteamService`** service (client side) with `Available`, `AppId` and `GetLocalUser()`,
- a **`SteamHandle`** class for a Steam user, with the read-only properties `SteamId`, `PersonaName` and `Online`, the methods `GetFriends()` and `SetRichPresence(key, value)`, the event `PersonaChanged`, and an icon,
- a **`SteamFriendList`** class written in [Shade Script](shade-script.md), shipped in the same crate.

## Files

```
extensions/shade_steam/
  Cargo.toml
  src/lib.rs
  icons/SteamService.svg
  icons/SteamHandle.svg
  classes/SteamFriendList.class
  classes/SteamFriendList/unit.luau
  classes/SteamFriendList/icon.svg
```

The folder is laid out like any project extension, so you can copy it into a project's `extensions/` folder as is.

### Cargo.toml

```toml
[package]
name = "shade_steam"
version = "0.1.0"
edition = "2024"

[dependencies]
shade_core = { path = "../../../crates/shade_core" }
steamworks = "0.13.1"
```

After copying the folder into a project, point `shade_core` at your engine's `crates/shade_core` (Project > New Extension writes that path for you, so you can copy it from a fresh extension). The `steamworks` crate ships the Steamworks SDK's headers and libraries, so there is nothing else to download for building.

### Starting Steam and pumping callbacks

`build` runs once when the app starts, in Studio and in the player (never on the headless server). It starts Steam and adds a Bevy system that pumps Steam's callbacks every frame:

```rust
const APP_ID: u32 = 480;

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

fn build(&self, app: &mut App) {
    STEAM.get_or_init(start);
    app.add_systems(Update, pump);
}
```

If Steam isn't running, `init_app` fails and the extension stores `None`: `SteamService.Available` is `false`, `GetLocalUser()` returns `nil`, and nothing crashes. The callback only records which user changed; `pump` runs `run_callbacks()`, refreshes the matching `SteamHandle` and fires its `PersonaChanged` signal on the main thread. Signal handlers run later through the scheduler, as everywhere in Shade.

App ID 480 is Spacewar, Valve's public test app. A real game needs its own App ID from Steamworks.

### The service and the handle class

Both classes are ordinary [class descriptors](extensions.md#classes-and-services). The service's superclass is `SERVICE_INSTANCE` and its meta has a scope, so every client game gets one and `game:GetService("SteamService")` returns it:

```rust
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
    ],
    new_state: no_state_box,
};
```

`SteamHandle` keeps its data in a state struct, so `Changed` fires when Rust updates it with `update_state`. Its meta isn't `creatable`, so scripts can't `Instance.new` one; handles come from the service, one per Steam user (the extension keeps a weak cache, so the same user gives the same instance):

```rust
#[derive(Clone, Default, PartialEq)]
pub struct HandleState {
    pub steam_id: u64,
    pub persona_name: String,
    pub online: bool,
}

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
```

`SteamId` is a string because Steam IDs are 64-bit and Luau numbers only hold 53 bits exactly.

### Methods, the event and the types

`lua_methods` adds methods to each class, and `index` answers `handle.PersonaChanged` with the instance's signal:

```rust
fn lua_methods(&self, lua: &Lua, class: &'static ClassDescriptor) -> shade_core::mlua::Result<Vec<(&'static str, Function)>> {
    if std::ptr::eq(class, &STEAM_SERVICE) {
        return Ok(vec![("GetLocalUser", lua.create_function(|_, _this: Instance| Ok(steam().map(|client| handle(client.user().steam_id()))))?)]);
    }
    if std::ptr::eq(class, &STEAM_HANDLE) {
        return Ok(vec![
            ("GetFriends", lua.create_function(|_, this: Instance| {
                let client = local_user(&this)?;
                Ok(client.friends().get_friends(FriendFlags::IMMEDIATE).into_iter().map(|friend| handle(friend.id())).collect::<Vec<_>>())
            })?),
            ("SetRichPresence", lua.create_function(|_, (this, key, value): (Instance, String, Option<String>)| {
                Ok(local_user(&this)?.friends().set_rich_presence(&key, value.as_deref()))
            })?),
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
```

These calls are quick, so they run directly. Anything slow (a web request, a leaderboard download) should use `shade_core::scripting::async_function` so only the calling coroutine waits.

The Luau types live next to the code:

```rust
shade_core::luau_types!(shade_core::typedefs::TypeSection::ClassMembers("SteamHandle"), 0, r#"
PersonaChanged: GameBindableInput<()>
function GetFriends(self): { SteamHandle }
function SetRichPresence(self, key: string, value: string?): boolean
"#);
```

### Icons

`icons()` points Studio at an SVG for each class. Only the path is compiled into the extension; Studio reads the file, so the image never ends up in a compiled game:

```rust
fn icons(&self) -> Vec<(&'static str, &'static str)> {
    vec![
        ("SteamService", concat!(env!("CARGO_MANIFEST_DIR"), "/icons/SteamService.svg")),
        ("SteamHandle", concat!(env!("CARGO_MANIFEST_DIR"), "/icons/SteamHandle.svg")),
    ]
}
```

The last line of `lib.rs` registers the extension: `shade_core::shade_extension!(SteamExtension);`.

### A class in Shade Script

The crate's `classes/` folder holds [Shade Script](shade-script.md#shade-script-in-extensions) that loads with the project's own classes. `SteamFriendList` wraps the Rust API in a game-facing helper:

```
class SteamFriendList
property readonly Count: number = 0
method Refresh(): number
method Names(): { string }
event Refreshed(count: number)
```

```lua
function class.Constructed(self)
	self.Data.Friends = {}
end

function class.Refresh(self)
	local user = game:GetService("SteamService"):GetLocalUser()
	self.Data.Friends = if user then user:GetFriends() else {}
	self.Count = #self.Data.Friends
	self.Refreshed:Fire(self.Count)
	return self.Count
end

function class.Names(self)
	local names = {}
	for _, friend in self.Data.Friends do
		table.insert(names, friend.PersonaName)
	end
	return names
end
```

## Adding it to a project

1. Copy the folder to `MyGame/extensions/shade_steam/` and fix the `shade_core` path in its `Cargo.toml`.
2. In Studio, use **Project > Reload Extensions** (Ctrl+Shift+R). Studio builds itself with the crate and restarts, keeping your unsaved work. It now has `SteamService` in the Explorer (with its icon) and `SteamFriendList` in the Insert menu. Shade Script classes load even without the rebuild, but their units can only use `SteamService` in a Studio that links the crate.
3. **Compile** links the crate into the game and the server, packs its `classes/` files, and copies the Steam API library next to the executables. Only the game starts Steam; the server never runs `build`.

The Steam API library (`steam_api64.dll` on Windows, `libsteam_api.so` on Linux) has to sit next to the executable. The `steamworks` crate already contains it (in its `steamworks-sys` dependency), so the example's `Cargo.toml` lists it as a [runtime file](extensions.md#runtime-files) and there is nothing to copy by hand:

```toml
[package.metadata.shade]
runtime = [
    { package = "steamworks-sys", path = "lib/steam/redistributable_bin/linux64/libsteam_api.so", platform = "linux" },
    { package = "steamworks-sys", path = "lib/steam/redistributable_bin/win64/steam_api64.dll", platform = "windows" },
]
```

Compile puts the right one next to the game and server executables, and Reload Extensions puts it next to the Studio it builds. Linux builds find it through their `$ORIGIN` rpath.

To ship on Steam, the game needs its own App ID (replace `480`). While testing outside the Steam client, Steam must be running and signed in.

## Using it from a game script

```lua
local steam = game:GetService("SteamService")
if not steam.Available then
	print("Steam isn't running; playing offline")
	return
end

local me = steam:GetLocalUser()
print(`Signed in as {me.PersonaName} ({me.SteamId})`)

me.PersonaChanged:BindAction("name", function()
	print("Steam name is now", me.PersonaName)
end)

me:SetRichPresence("status", "Exploring the map")

local friends = Instance.new("SteamFriendList")
print(`{friends:Refresh()} friends online or offline:`, table.concat(friends:Names(), ", "))
```
