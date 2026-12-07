---
name: shade-extension
description: Build or change a Rust extension for the Shade engine - a crate that adds services, instance classes, Luau APIs, Bevy systems, network transports (Steam, relays), voice chat, VR, audio/render/input hooks. Use when asked to make, port or debug a Shade extension, or to give a game a feature that Luau alone cannot do.
---

# Building a Shade extension

An extension is a Rust crate that depends on `shade_core` and registers itself with
`shade_core::shade_extension!`. Linking the crate is all it takes: the binaries collect every
registered extension through `inventory`.

Read these before writing code:

- `docs/pages/building.md#project-extensions` - crate layout, the `ShadeExtension` trait, a service example.
- `docs/pages/extensions.md` - every hook: host info, network transports, audio streams, microphone,
  output tap, game views, camera offset, frame capture, input injection, `async_function`.
- `CLAUDE.md` - engine rules. They apply to extension code too.
- `crates/shade_tween/src/lib.rs` - a complete real extension (service, Luau methods, globals, Bevy system, types).
- `crates/shade_core/tests/extension_api.rs` - a stateful class defined from outside `shade_core`.

## 1. Pick where the crate lives

| Kind | Location | Loaded by |
| --- | --- | --- |
| Project extension | `<project>/extensions/<crate>/` | Compiled games and servers (Compile links every folder there with a `Cargo.toml`), and Studio after **Project > Reload Extensions** (Ctrl+Shift+R or IPC `reload_extensions`: builds `.shade/studio/` in the background and restarts into it, keeping unsaved edits; `runtime/{common,windows,linux}/` and `[package.metadata.shade] runtime` entries are copied next to every binary; `assets/` is mounted read-only as `extensions/<crate>/...`). |
| Bundled extension | `crates/<crate>/` in the engine workspace | Studio, `shade_player`, `shade_server` and compiled games. |

For a project extension, Studio's **Project > New Extension…** writes a working template
(`shade_studio/src/compile.rs`, `create_extension`). Its `Cargo.toml` depends on `shade_core` by path.

For a bundled extension:

1. Create `crates/<crate>/Cargo.toml` with `version.workspace = true`, `edition.workspace = true` and
   `shade_core.workspace = true` (copy `crates/shade_tween/Cargo.toml`).
2. Add it to `[workspace.dependencies]` in the root `Cargo.toml` (`members = ["crates/*"]` already picks the crate up).
3. Add it as a dependency of `crates/shade_extensions` and add `pub use <crate>;` to
   `crates/shade_extensions/src/lib.rs` so the linker keeps it.

Use `shade_core::bevy`, `shade_core::mlua`, `shade_core::tokio` and `shade_core::crossbeam_channel`
instead of adding your own versions, so the types match the engine's.

## 2. Write the extension

```rust
use shade_core::extension::ShadeExtension;

pub struct VoiceExtension;

impl ShadeExtension for VoiceExtension {
    fn name(&self) -> &'static str {
        "voice"
    }
}

shade_core::shade_extension!(VoiceExtension);
```

Only `name` is required. Implement what you need:

| Method | For |
| --- | --- |
| `classes`, `enums` | New instance classes (services, parts of your own) and enums. |
| `icons` | Studio icons for your classes: `vec![("Beacon", concat!(env!("CARGO_MANIFEST_DIR"), "/icons/Beacon.svg"))]`. Only the path is compiled in; Studio reads and rasterizes the SVG. |
| `lua_methods(lua, class)` | Luau methods on your classes. Return an empty list for classes that aren't yours (`std::ptr::eq(class, &MY_CLASS)`). |
| `index` | Answer `instance.Key` lookups Shade doesn't resolve. |
| `setup_runtime(lua, runtime)` | Globals for every Luau runtime (client, server, Studio plugins). |
| `setup_network(hub)` | Raw channels and extra listeners on every network hub. Studio Play calls it twice (client and server); check `hub.role()`. |
| `transports` | Network transports by address scheme, e.g. `steam://`. |
| `configure_plugins(plugins)` | Change Bevy's default plugins before the app is built (XR render backends). Studio and player only. |
| `build(app)` | Bevy systems and resources. Not called on the headless server. |

### Classes with properties

Define a state struct, list its fields, then the descriptor and a typed handle. Every property macro is
exported from `shade_core` (`number_property!`, `int_property!`, `bool_property!`, `text_property!`,
`vector3_property!`, `color_property!`, `enum_property!`, `instance_ref_property!`, `cframe_property!`,
`asset_property!`, …). See `crates/shade_core/tests/extension_api.rs` for the exact shape:

```rust
shade_core::tracked_fields!(BeaconState { range => "Range" });
pub static BEACON: ClassDescriptor = ClassDescriptor {
    name: "Beacon",
    superclass: Some(&BASE_INSTANCE),
    is_abstract: false,
    meta: ClassMeta::new("*").creatable("Extensions"),
    properties: &[shade_core::number_property!(BeaconState, "Range", "Beacon", range, 0.0, 100.0)],
    new_state: || Box::new(BeaconState::default()),
};
shade_core::state_handle!(Beacon: Instance => BEACON, BeaconState, creatable);
```

A service is a class whose superclass is `SERVICE_INSTANCE` with `ClassMeta::new(..).scope(ServiceScope::Client)` (or `Server`, `Both`, `Shared`):
every tree in its scope gets one by default and `game:GetService` returns it. `docs/examples/steam-extension/` is a
complete small extension with a service, a class, an icon and Shade Script.

### Shade Script in the crate

Classes that are mostly game logic can be written in Luau instead: put `.class`/`.enum` files with
`<Name>/unit.luau` (and optional `<Name>/icon.svg`) in the crate's `classes/` folder
(`extensions/<crate>/classes/`). They load, hot-reload, get types and are packed exactly like the
project's own `classes/` (see `docs/pages/shade-script.md`). Names are global and clashes are errors,
so prefix them with the extension's name. Units can call the crate's Rust service through
`game:GetService`.
Change state from Rust with `update_state`/the handle's `update` so Luau sees it and `Changed` fires.

### Luau methods that wait

Never block inside a Luau call. For disk, network or slow work use
`shade_core::scripting::async_function(lua, |args| async move { ... })`: only the calling coroutine
yields, and it resumes with the result (or the error) when the future finishes.

### Luau types

Add types next to the code with `shade_core::luau_types!(TypeSection::ClassMembers("MyService"), 0, r#"..."#)`
(methods use `function Name(self, ...): ...`). `TypeSection::Declarations` holds new types and
`TypeSection::Globals` holds globals. Declaration files can't have generic methods; use function-typed fields.

## 3. Use the hooks

All of them are documented with examples in `docs/pages/extensions.md`. In short:

- **Where am I?** `shade_core::extension::host()` → `HostInfo { kind: Studio | Player | Server | Headless, platform, packed, project_root, project_name, args }`, plus `is_playing()`.
- **Networking:** implement `NetworkTransport` (`scheme`, `connect` → `TransportStream`, optional `listen`). Addresses like `steam://lobby` route to it everywhere (Luau `NetworkingService:Connect`, the game's server address, the server's `--bind`). Message-based APIs bridge through `TransportStream::pair`. Servers can take extra connections with `hub.accept_stream`. Extension traffic goes over `hub.on_raw` / `hub.send_raw`.
- **Audio:** `sound::AudioStream` (push PCM, optional 3D emitter), `sound::Microphone` (capture), `sound::tap_output` (final mix), `sound::output_sample_rate()`.
- **Rendering:** `render::GameCamera`, `render::hooks::{GameCameraRig, CameraOffset, GameView, capture_frames}`. `GameView` cameras get the game's sky, fog, grading, bloom, exposure and anti-aliasing.
- **Input:** `input::inject_key`, `input::inject_input`, `input::inject`, `input::snapshot()`.
- **Game tree:** the `shade_core::ActiveGame` resource in Bevy systems.
- **Scenes:** `scene_started(scene, game)` / `scene_ended(scene, game)`. Every scene loads completely fresh and leaving it drops its scripts, modules and instances, so keep per-scene state in these hooks and drop it in `scene_ended`.
- **Sound classes:** a class whose superclass is `instance::sound::SOUND` (state `SoundState::default()`) is a real Sound; feed it with `AudioStream::bind(&instance)`.

## 4. Rules (from CLAUDE.md)

- Nothing blocks the main thread. Disk, network and heavy CPU work run on `shade_core::tasks::spawn` / `spawn_blocking`.
- Never hold an engine lock while calling Luau, firing a signal or awaiting.
- Only the scheduler resumes Luau. Other threads hand work back with `Scheduler::remote()` (what `async_function` does).
- Shared state is `Send + Sync` (`Arc` + `parking_lot`). No `Rc`, `RefCell` or thread-locals for engine state.
- No comments in code. Explain things in docs instead.
- Build for both `x86_64-unknown-linux-gnu` and `x86_64-pc-windows-gnu`; use `Path`/`PathBuf`. Gate platform SDKs (Steam, OpenXR) behind `cfg` or runtime checks so the crate still builds everywhere.
- Audio and microphone threads must not allocate or lock heavily per sample; work in blocks.

## 5. Test and verify

- Unit-test pure logic in the crate (`cargo test -p <crate>`). For classes and Luau APIs, copy the
  harness pattern from `crates/shade_core/tests/runtime.rs` (create a `ScriptRuntime`, run Luau, check printed output).
- Run targeted tests only, at a low job count: `cargo test -p <crate> -j6`. Don't run `--workspace`.
- Bundled extensions: run Studio (`cargo run -p shade_studio -- <project> --play`) and drive it through
  Studio IPC (`docs/pages/ipc.md`) to check behaviour and take screenshots.
- Project extensions: use Compile in Studio, then run the compiled game.

## 6. Document it

Add a short section for the new Luau API to the docs (a service page under `docs/pages/api/services/` or
the relevant API page) and note engine-level changes in `CLAUDE.md`. If you added a new hook to
`shade_core`, document it in `docs/pages/extensions.md`.
