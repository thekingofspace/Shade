# Extension hooks

Rust extensions can reach into every part of the engine: where they run, the network connection, the sound that plays, the picture on screen and the input. This page lists the hooks, with sketches for voice chat, VR and Steam networking. Start with [Project extensions](building.md#project-extensions) to make a crate.

All hooks are plain Rust functions and types in `shade_core`. The [engine rules](engine.md#the-scheduler) still apply: never block the main thread, never hold an engine lock while calling Luau, and only resume Luau through the scheduler.

## Where the extension runs

`shade_core::extension::host()` describes the program the extension is linked into.

| Field | Type | Meaning |
| --- | --- | --- |
| `kind` | `HostKind` | `Studio`, `Player` (a compiled game or `shade_player`), `Server` (the headless server) or `Headless` (tests and tools). |
| `platform` | `Platform` | `Windows`, `Linux` or `Other`. |
| `packed` | `bool` | Whether the game data comes from a compiled, encrypted `data.shadepak`. |
| `project_root` | `Option<PathBuf>` | The project or game folder. |
| `project_name` | `Option<String>` | The project name. |
| `args` | `Vec<String>` | Command-line arguments, for example launch options a store passed to the game. |

`host().runs_client()` is true in Studio and the player; `host().runs_server()` is true in Studio and the server. `shade_core::extension::is_playing()` tells whether a game is running: always in the player and server, and only during Play in Studio.

```rust
use shade_core::extension::{HostKind, host};

fn start_steam() {
    let info = host();
    match info.kind {
        HostKind::Server => {}
        HostKind::Player => {}
        HostKind::Studio | HostKind::Headless => {}
    }
}
```

Studio's Play runs a client and a server in one program, so `setup_network` is called twice. Use `hub.role()` to tell them apart.

## The ShadeExtension methods

Besides `classes`, `enums`, `lua_methods`, `index`, `setup_runtime`, `setup_network` and `build` (see [The ShadeExtension trait](building.md#the-shadeextension-trait)), an extension can implement:

| Method | Use it to |
| --- | --- |
| `transports` | Return [network transports](#networking) to register, such as a Steam transport. |
| `configure_plugins` | Change Bevy's default plugins before the app is built, for example to let an XR plugin create the render device. Called in Studio and the player. |
| `scene_started(scene, game)` | A scene's game tree has started running (in the player, and in Studio when Play starts or switches scene). Set up per-scene state here. |
| `scene_ended(scene, game)` | The running scene is being left. Its instances are destroyed and its scripts stop, so drop anything the extension made for it. The next visit starts completely fresh. |

## Classes and services

`classes()` registers instance classes. A class whose superclass is `instance::classes::SERVICE_INSTANCE` and whose meta has a scope (`ClassMeta::new("*").scope(ServiceScope::Client)`, or `Server`, `Both`, `Shared`) is a service: every tree in its scope gets one by default, `game:GetService` returns it, it saves with its tree, and it appears in the Explorer, `types.d.luau` (`ServiceMap`) and the class reference. Ordinary classes use `ClassMeta::new("*").creatable("Extensions")` to show up in Studio's Insert menu. See [Example: Steam extension](steam-extension.md) for a service and a class, and [Shade Script in extensions](shade-script.md#shade-script-in-extensions) for classes written in Luau and shipped in the crate's `classes/` folder.

### Class icons

`icons()` gives Studio an SVG icon for each of your classes, as pairs of class name and file path:

```rust
fn icons(&self) -> Vec<(&'static str, &'static str)> {
    vec![("RadarService", concat!(env!("CARGO_MANIFEST_DIR"), "/icons/RadarService.svg"))]
}
```

Studio reads and rasterizes the files when it starts and when classes reload, and draws them in the Explorer, the Insert menu and the Properties header. Only the path is compiled into the extension, so the SVG data never reaches a compiled game. If the path doesn't exist (a bundled extension built on another machine), Studio looks for the same `crates/...` path in the engine source it uses. Classes without an icon get the extension icon.

## Networking

Shade connects clients and servers with TCP by default. A **transport** carries the same connection over something else: Steam networking, a relay, WebRTC, an in-memory pipe. Addresses pick the transport by scheme:

- `127.0.0.1:7777` or `tcp://127.0.0.1:7777` uses TCP.
- `steam://<anything>` uses the transport whose `scheme()` is `"steam"`. The part after `://` is passed to it unchanged.

This works for `NetworkingService:Connect` in Luau, the server address the game connects to on start, and the server's `--bind`.

```rust
use shade_core::net::{ConnectFuture, NetworkHub, NetworkTransport, TransportStream};

pub struct SteamTransport;

impl NetworkTransport for SteamTransport {
    fn scheme(&self) -> &'static str {
        "steam"
    }

    fn connect(&self, address: &str) -> ConnectFuture {
        let lobby = address.to_string();
        Box::pin(async move {
            let (engine, steam) = TransportStream::pair(256 * 1024);
            bridge_to_steam(lobby, steam).await?;
            Ok(engine)
        })
    }

    fn listen(&self, address: &str, hub: NetworkHub) -> std::io::Result<()> {
        start_steam_server(address, hub)
    }
}
```

- `connect` returns a `TransportStream`: a reader and writer of bytes. Shade frames its own messages on top, so the transport only has to deliver the bytes reliably and in order.
- `TransportStream::new(reader, writer)` wraps any tokio `AsyncRead`/`AsyncWrite`. For message-based APIs such as Steam's, `TransportStream::pair(buffer)` returns two connected ends: give one to Shade and copy bytes between the other and the Steam connection.
- `listen` is called when a server hosts on an address with your scheme. For every player that connects, call `hub.accept_stream(stream)`. The connection then goes through the usual `ConnectionRequested` flow in Luau.
- `hub.accept_stream` also works on a TCP server, so a server can take TCP and Steam players at the same time: start your listener in `setup_network` when `hub.role()` is `NetworkRole::Server`.

Register the transport from the extension:

```rust
fn transports(&self) -> Vec<std::sync::Arc<dyn NetworkTransport>> {
    vec![std::sync::Arc::new(SteamTransport)]
}
```

`shade_core::net::register_transport` registers one at any other time. Registering a scheme again replaces the old transport.

### Raw channels

For extension traffic such as voice packets, use raw channels on the hub you get in `setup_network`. They share the game's connection and never reach Luau.

```rust
hub.on_raw("voice", |peer, bytes| {});
hub.send_raw("voice", &packet, Destination::Server)?;
```

On the server, `Destination::Peer(id)` sends to one player and `Destination::Broadcast` to all.

## Audio

All audio hooks are in `shade_core::sound`.

### Playing your own audio

`AudioStream::new(sample_rate)` creates a sound you feed with samples. It mixes into the game like any Sound, through `SoundService.SoundDampeningMode`.

| Method | Description |
| --- | --- |
| `push(samples, channels)` | Adds samples (`f32`, -1 to 1). `channels` is 1 (mono) or 2 (interleaved stereo). Up to 2 seconds are buffered; older samples are dropped. |
| `set_emitter(Some(&instance))` | Plays the stream in 3D from a part (or anything inside a part), with the same roll-off and panning as Sounds. `None` plays it flat. |
| `set_range(minimum, maximum)` | Roll-off distances in studs (default 10 and 100). |
| `set_volume(volume)` | 0 to 10. |
| `buffered()` | How much audio is waiting to play. |
| `clear()` | Drops the buffered audio. |

The stream resamples to the device rate and plays silence while its buffer is empty. It stops when the last clone of the `AudioStream` is dropped.

### Feeding a Sound instance

`stream.bind(&sound)` (or `sound::bind_stream(&sound, Some(&stream))`) makes a `Sound` or `SoundEmitter` play the stream instead of its `SoundId`. The Sound then goes through the normal audio system: `Volume`, `Playing`, `PlaybackSpeed`, 3D roll-off when it is inside a part, effect modifiers under it, wires to `SoundOutput`s and `SoundService.SoundDampeningMode`. While the Sound isn't playing, the stream's audio is dropped rather than queued. `bind_stream(&sound, None)` unbinds it, and destroying the Sound (for example when the scene ends) unbinds it too.

An extension can make its own Sound class this way, such as a `Microphone` that players put in a part:

```rust
pub static MICROPHONE: ClassDescriptor = ClassDescriptor {
    name: "Microphone",
    superclass: Some(&shade_core::instance::sound::SOUND),
    is_abstract: false,
    meta: ClassMeta::new("*").creatable("Sound"),
    properties: &[],
    new_state: || Box::new(shade_core::instance::sound::SoundState::default()),
};
```

It inherits every Sound property and method (`Play`, `Stop`, `Volume`, …). In a Bevy system or a Luau method, open a `Microphone` device, create an `AudioStream` at its sample rate, `bind` the stream to the instance, and keep pushing the microphone's blocks into it.

### Microphone

`Microphone::open(None)` opens the default input device; `Microphone::open(Some(name))` opens one from `input_devices()`. It returns interleaved `f32` blocks at the device's `sample_rate()` and `channels()`. `read()` drains everything captured so far, and `receiver()` gives the channel. Opening waits up to 5 seconds for the device, so use `Microphone::open_async(None).await` from async code (it opens on a background thread), or call `open` from `shade_core::tasks::spawn_blocking`. Dropping the `Microphone` closes the device.

### The final mix

`tap_output(capacity)` returns an `OutputTap` that receives the finished game mix as `AudioBlock`s (interleaved stereo, about 10 ms each, with their `sample_rate`). Use it for recording or streaming. Blocks are dropped when you fall more than `capacity` blocks behind. `output_sample_rate()` gives the device rate.

### Voice chat sketch

1. On each client, open a `Microphone`, compress its blocks (for example with an Opus crate) and send them on a raw channel.
2. On the server, relay each packet to the other players with `Destination::Peer`.
3. On each client, keep one `AudioStream` per speaking player, `set_emitter` it to their character's head, and `push` the decoded samples.

Expose the controls to Luau with a service class and `lua_methods`, for example `VoiceService:SetMuted(player, true)`.

## Rendering

These live in `shade_core::render::hooks`, and the camera markers in `shade_core::render`.

| Item | Description |
| --- | --- |
| `GameCamera` | Component on the camera that draws the game. |
| `GameCameraRig` | Resource with the transform of `workspace.CurrentCamera` this frame. |
| `CameraOffset` | Resource. The game camera is drawn at `rig * offset`. Set it every frame for head tracking. |
| `GameView` | Component for extra cameras that draw the game. They get the same sky, atmosphere, fog, color grading, bloom, exposure and anti-aliasing as the game camera. With `follow: true` (the default), the view is placed at `rig * offset` and copies the game camera's field of view each frame. Screen GUI and highlights only draw on the game camera. |
| `capture_frames(every, capacity)` | Returns a `FrameTap` that receives every `every`-th rendered frame of the window as RGBA bytes (`CapturedFrame`). Capturing reads the image back from the GPU, so keep `every` high unless you need every frame. |

Spawn a game view from a Bevy system added in `build`:

```rust
use bevy::prelude::*;
use shade_core::render::hooks::GameView;

fn spawn_eyes(mut commands: Commands) {
    for x in [-0.032, 0.032] {
        commands.spawn((GameView { offset: Transform::from_xyz(x, 0.0, 0.0), follow: true }, Camera { order: 1, ..default() }));
    }
}
```

Give each view its own `RenderTarget` (an image, or an XR swapchain texture) so it doesn't draw over the window.

### VR sketch

1. In `configure_plugins`, swap in the XR crate's plugins so OpenXR can create the render device, for example `plugins.disable::<RenderPlugin>().add(XrRenderPlugin)`. Check `host().kind` so Studio keeps its normal window.
2. In `build`, spawn one `GameView` per eye with the XR swapchain as its render target and `follow: true`.
3. Each frame, set every eye's `GameView.offset` to the head pose times the eye pose, so the eyes move with `workspace.CurrentCamera`. Setting `CameraOffset` to the head pose makes the desktop window mirror the headset.
4. Inject controller buttons as input (below), and expose hand poses to Luau with a service class.

## Input

`shade_core::input` lets an extension feed input to `UserInputService`, GUI and detectors as if it came from a real device. Injected input is handled in the next input update, together with real input.

| Function | Description |
| --- | --- |
| `inject_key(key_code, pressed)` | A keyboard key goes down or up. `UserInputService:IsKeyDown` follows it. |
| `inject_input(input_type, key_code, phase, position, delta)` | Any input object, such as a mouse button or a gamepad button or thumbstick. `phase` is `InputPhase::Began`, `Changed` or `Ended`. |
| `inject(message)` | A raw `InputMessage`. |
| `snapshot()` | The current input state: keys, mouse, gamepads and the viewport size. |

## The game itself

- `shade_core::ActiveGame` (a Bevy resource) holds the running game tree. Read and change instances through their typed handles; `update_state` keeps Luau in sync.
- `setup_runtime` runs for every Luau runtime (client, server and Studio plugins). Use it to add globals.
- `shade_core::tasks::spawn` and `spawn_blocking` run async and heavy work on the engine's tokio runtime.
- `shade_core::scripting::async_function(lua, |args| async move { ... })` makes a Luau function that yields only its caller until the future finishes, then returns the result or raises the error. Use it for methods that touch the disk, the network or a store SDK.
- Every property macro (`number_property!`, `bool_property!`, `text_property!`, `vector3_property!`, `state_handle!`, `tracked_fields!`, …) is exported from `shade_core`, so an extension can define classes with properties exactly like the engine does.
- `shade_core` re-exports `bevy`, `mlua`, `tokio` and `crossbeam_channel`. Use those so your types match the engine's.
