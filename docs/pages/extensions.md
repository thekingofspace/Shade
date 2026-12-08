# Extension hooks

Rust extensions can reach into every part of the engine: where they run, the network connection, the sound that plays, the picture on screen and the input. This page lists the hooks, with sketches for voice chat, VR and Steam networking, then how Studio [reloads extensions](#reloading-extensions-in-studio) and how a crate ships [runtime files](#runtime-files) (DLLs, `.so` libraries) and [assets](#assets). Start with [Project extensions](building.md#project-extensions) to make a crate, or install a ready-made one from the [package index](packages.md).

All hooks are plain Rust functions and types in `shade_core`. The [engine rules](engine.md#the-scheduler) still apply: never block the main thread, never hold an engine lock while calling Luau, and only resume Luau through the scheduler.

## Where the extension runs

`shade_core::extension::host()` describes the program the extension is linked into.

| Field | Type | Meaning |
| --- | --- | --- |
| `kind` | `HostKind` | `Studio`, `Player` (a compiled game or `shade_player`), `Server` (the headless server) or `Headless` (tests and tools). |
| `platform` | `Platform` | `Windows`, `Linux` or `Other`. |
| `packed` | `bool` | Whether the game data comes from compiled, encrypted [game data](building.md#game-data) (`data.shadepak` and its paks). |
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
| `connection_opened(connection)` | A [ConnectionService](#connectionservice-from-rust) connection became usable: a server endpoint started or a client was admitted. Open channels or observe players here. |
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

This works for `NetworkingService:Connect` and `ConnectionService:Connect` in Luau, the server address the game connects to on start, and the server's `--bind`.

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

This works for `NetworkingService` and for [ConnectionService](connections.md): `ConnectionService:Connect("steam://...")` on a client opens your transport, and the stream carries the ConnectionService protocol instead of the old one. On the server, streams you pass to `hub.accept_stream` are sorted by their first bytes: ConnectionService clients go to the endpoint the server's scripts started with `ConnectionService:Connect()`, everything else to NetworkingService.

To let `ConnectionService:Host("steam://lobby-2")` open extra endpoints on your transport, implement `listen_connections` too. It gets a `ConnectionAcceptor` for the new endpoint; pass each incoming player's stream to `acceptor.accept(stream)`, and stop when `acceptor.closed().await` returns (the script closed the endpoint or the server stopped):

```rust
use shade_core::net::{ConnectionAcceptor, NetworkTransport};

impl NetworkTransport for SteamTransport {
    fn listen_connections(&self, address: &str, acceptor: ConnectionAcceptor) -> std::io::Result<()> {
        let lobby = create_steam_lobby(address)?;
        shade_core::tasks::spawn(async move {
            loop {
                tokio::select! {
                    player = lobby.next_player() => {
                        let (engine, steam) = TransportStream::pair(256 * 1024);
                        bridge_to_steam(player, steam);
                        if acceptor.accept(engine).is_err() { break; }
                    }
                    _ = acceptor.closed() => break,
                }
            }
        });
        Ok(())
    }
}
```

### ConnectionService from Rust

`shade_core::connection` is the Rust side of [ConnectionService](connections.md). Luau's connections, channels and players are the same objects, so an extension can do everything a script can: observe joins and leaves, open channels and send and receive values, for example to carry voice chat over a channel next to the game's own.

Get hold of connections:

- `ShadeExtension::connection_opened(&self, connection: &Connection)` is called for every connection when it becomes usable: a server endpoint when a script calls `Connect()` or `Host()`, a client connection when the server admits it. `shade_core::connection::on_connection(|connection| ...)` registers the same hook from anywhere, and `shade_core::connection::connections()` lists the open ones.
- Or make your own: `shade_core::connection::host(address, ServerConfig::default())` opens an endpoint and `shade_core::connection::connect(address, ClientConfig::default()).await` connects to one, without Luau. Connections you make yourself admit every player unless an observer kicks it, and close when the last `Connection` handle is dropped.

| `Connection` method | Description |
| --- | --- |
| `side()` | `Side::Server` or `Side::Client`. |
| `address()`, `port()`, `is_main()`, `is_open()` | What the Luau properties report. |
| `observe(fn(&Connection, &ConnectionEvent))` | Called on a network thread for `Joining`, `Joined`, `Left`, `ChannelJoined`, `ChannelLeft`, `Connected`, `Disconnected` and `Closed`. Returns an id for `unobserve`. |
| `clients()`, `join_record(client)`, `client_ping(client)` | Admitted players, their join data and address, their round-trip time. |
| `kick(client, reason)` | Kicks (or refuses, during `Joining`) a player. |
| `open_server_channel(ChannelOptions)` | Server: opens a channel. |
| `open_client_channel(ChannelOptions).await` | Client: joins a server channel. |
| `channel(id)`, `channel_named(name)`, `channels()` | Open channels, including those Luau opened. |
| `client_id()`, `ping()` | Client: this client's id and round-trip time. |
| `close(reason)` | Closes the connection. |

| `Channel` method | Description |
| --- | --- |
| `on_message(fn(&Message))` | Called on a network thread for every message, before Luau sees it. `message.client` is the sender on the server; `message.values()` decodes the tuple; `message.bytes()` returns the first value when it is a buffer or string. |
| `send(&[Value])` | Client: sends values. |
| `send_to(client, &[Value])`, `broadcast(&[Value])`, `broadcast_except(client, &[Value])` | Server: sends values. |
| `send_raw(target, payload)` | Sends a payload you encoded with `shade_core::connection::encode_tuple` (encode once, send many times). |
| `members()`, `has_member(client)`, `remove(client, reason)` | Server: the players in the channel. |
| `set_lua_delivery(false)` | Stops queuing this channel's messages for Luau. Channels opened from Rust start with it off; `GetChannel` from Luau turns it back on. |
| `close(reason)` | Server: closes the channel; client: leaves it. |

Values are `shade_core::connection::Value` (`shade_net::Value`): `Nil`, `Bool`, `Number`, `String`, `Buffer`, the data types, `EnumItem`, `Table` and `Packet`. `Packet::encode(&value)` and `packet.decode()` are the Rust side of `CreatePacket` and `Deserialize`; `packet.as_bytes()` and `Packet::from_bytes(bytes)` move them through any byte pipe.

Callbacks (`observe`, `on_message`, `on_connection`) run on network threads: keep them short, never block, and never call into Luau from them.

A sketch of a voice extension that relays Opus frames over an unreliable channel:

```rust
use std::sync::Arc;
use shade_core::connection::{self, Channel, ChannelDirection, ChannelOptions, Connection, Reliability, Side, Value};
use shade_core::ShadeExtension;

pub struct VoiceChat;

impl ShadeExtension for VoiceChat {
    fn name(&self) -> &'static str {
        "voice_chat"
    }

    fn connection_opened(&self, connection: &Connection) {
        match connection.side() {
            Side::Server if connection.is_main() => {
                let voice = connection
                    .open_server_channel(
                        ChannelOptions::new("Voice")
                            .direction(ChannelDirection::Both)
                            .reliability(Reliability::Unreliable)
                            .max_message(4000),
                    )
                    .expect("voice channel");
                let relay = voice.clone();
                voice.on_message(move |message| {
                    if let (Some(speaker), Some(frame)) = (message.client, message.bytes()) {
                        let _ = relay.broadcast_except(speaker, &[Value::Number(speaker as f64), Value::Buffer(frame)]);
                    }
                });
            }
            Side::Client => {
                let connection = connection.clone();
                shade_core::tasks::spawn(async move {
                    let Ok(voice) = connection.open_client_channel(ChannelOptions::new("Voice")).await else {
                        return;
                    };
                    voice.on_message(|message| {
                        if let Ok(values) = message.values() {
                            play_opus_frame(&values);
                        }
                    });
                    start_microphone(move |opus_frame: Vec<u8>| {
                        let _ = voice.send(&[Value::Buffer(opus_frame)]);
                    });
                });
            }
            Side::Server => {}
        }
    }
}
```

`connection.observe` sees players leave, so a voice server can drop a speaker's state:

```rust
connection.observe(|_, event| {
    if let connection::ConnectionEvent::Left { client, .. } = event {
        forget_speaker(*client);
    }
});
```

Everything here also works from other programs: the protocol is specified in [Connection protocol](connection-protocol.md), `crates/shade_net` implements it in Rust without the engine, and `crates/shade_net_ffi` exposes it to C, C++, C# and Python.

### Raw channels

For extension traffic on the deprecated NetworkingService connection, use raw channels on the hub you get in `setup_network`. They share the game's connection and never reach Luau. New extensions should use [ConnectionService channels](#connectionservice-from-rust) instead.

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

### Feeding a sound graph

A sound graph's `StreamInput` node plays live audio from Rust. Give the node a `Name` in Studio's sound graph editor, wire it through any nodes (filters, delays, distortion, mixers, envelope followers) to an `Output`, and bind a stream to that name on a `WiredSound`:

```rust
use shade_core::sound::{self, AudioStream};

let stream = AudioStream::new(48_000);
stream.set_volume(0.0);
stream.bind_input(&wired_sound, "Voice")?;
stream.push(&samples, 1);
```

| Function | Description |
| --- | --- |
| `stream.bind_input(&wired, name)` / `sound::bind_graph_input(&wired, name, Some(&stream))` | Feeds the stream into every `StreamInput` node named `name` in that WiredSound's graph. Errors when the instance isn't a WiredSound or the name is empty. Binding another stream to the same name replaces it (with a short crossfade). |
| `sound::bind_graph_input(&wired, name, None)` | Unbinds. The input fades to silence. |
| `sound::graph_input_stream(&wired, name)` | The stream bound to that name, if any. Compare with `==` to check a binding is still yours. |
| `sound::bound_graph_inputs(&wired)` | The names that have a stream bound. |
| `sound::graph_input_names(&wired)` | The `StreamInput` names of the WiredSound's loaded graph (empty until it has loaded); `CompiledGraph::inputs` gives them for a graph you compiled yourself. |

The graph reads the stream on the audio thread straight from its buffer (no frame-rate hop, never waiting on a lock the game holds) and resamples it to the device rate. The input is silent while nothing is bound or the buffer is empty, and fades in and out over a few milliseconds, so binding, unbinding and gaps in the audio don't click. The stream's own `set_volume`, `set_emitter` and `set_range` don't apply while it is bound; the WiredSound's `Volume`, 3D position, modifiers and `SoundService.SoundDampeningMode` do. `set_paused(true)` fades the input out and keeps the buffer, and `consumed_frames()` counts the frames the graph has read. While the WiredSound isn't playing, or its graph has no `StreamInput` with that name, the stream's audio is dropped rather than queued. Bindings are kept across `Play`, `Stop` and graph changes; destroying the WiredSound unbinds them.

Bind each stream to one place: make one `AudioStream` per Sound or graph input and push the same samples into each. An unbound stream plays flat again, which is why the example sets its volume to 0 first. To render a graph offline (in a test, say), create a `sound::graph::GraphPlayer` from a compiled graph, call `connect_inputs_of(&wired)` and pull frames with `next_frame()`.

### Microphone

`Microphone::open(None)` opens the default input device; `Microphone::open(Some(name))` opens one from `input_devices()`. It returns interleaved `f32` blocks at the device's `sample_rate()` and `channels()`. `read()` drains everything captured so far, and `receiver()` gives the channel. Opening waits up to 5 seconds for the device, so use `Microphone::open_async(None).await` from async code (it opens on a background thread), or call `open` from `shade_core::tasks::spawn_blocking`. Dropping the `Microphone` closes the device.

### The final mix

`tap_output(capacity)` returns an `OutputTap` that receives the finished game mix as `AudioBlock`s (interleaved stereo, about 10 ms each, with their `sample_rate`). Use it for recording or streaming. Blocks are dropped when you fall more than `capacity` blocks behind. `output_sample_rate()` gives the device rate.

### Voice chat sketch

1. On each client, open a `Microphone`, compress its blocks (for example with an Opus crate) and send them on a raw channel.
2. On the server, relay each packet to the other players with `Destination::Peer`.
3. On each client, keep one `AudioStream` per speaking player, `set_emitter` it to their character's head, and `push` the decoded samples.

Expose the controls to Luau with a service class and `lua_methods`, for example `VoiceService:SetMuted(player, true)`.

The [`voice-chat` package](https://github.com/thekingofspace/Shade/tree/master/packages/voice-chat) is a complete version of this sketch over ConnectionService channels: Opus with FEC, server-side routing, speakers bound to Sound instances with `bind_stream` or fed into sound graphs with `bind_graph_input`, and saved recordings. Install it from **Project > Packages…** or read its source as an example.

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

## Reloading extensions in Studio

The Studio you download doesn't contain project extensions. **Project > Reload Extensions** (Ctrl+Shift+R, the **Reload** button in the Extensions group of the Plugins tab, or the IPC action [`reload_extensions`](ipc.md#reload-extensions)) builds a Studio that links every crate in `extensions/` and restarts into it without losing your work:

1. Studio hashes every file of every crate (except `target/`, `classes/`, `assets/` and hidden files) and compares the hash with the one built into the running Studio. If nothing changed, the Output says so and nothing is built. **Project > Rebuild and Reload Extensions** (IPC `{"force": true}`) builds anyway.
2. It writes a small crate to `.shade/studio/` (`Cargo.toml`, `build.rs`, and a `src/main.rs` that carries the hash) and runs an incremental `cargo build` in the background, into the engine's `target/shade-build/`. The status bar shows the progress. Compile errors from your crates go to the Output with a clickable `file:line` (warnings too, but only for files in `extensions/`). A failed build leaves Studio as it is: fix the error and reload again. The first build compiles Studio itself and takes a few minutes; after that, a one-line change to an extension takes about 20 seconds to build and a few more to restart. The crate builds with `debug = "line-tables-only"`, so panics still show file and line while the Studio binary stays around 1 GB instead of 3.
3. When the build succeeds, Studio copies the new binary and its [runtime files](#runtime-files) to `.shade/studio/run/<time>/`, writes a session snapshot to `.shade/reload/<time>/`, and starts the new Studio with `--resume <snapshot>`. The old window closes only once the new one is running. If the new Studio exits or hangs during startup, the old one keeps running with your changes and the Output says why.

The snapshot keeps:

- the scene, shared and server trees as they are in memory, unsaved edits included. Nothing is saved to the project, so it stays unsaved;
- the open scene, the selection, which Explorer items are expanded, and the camera;
- the ribbon tab, the panel layout, the window size and position, and open windows (Settings, Collision Groups, shader and sound graph editors);
- the Output lines, its filters and the script-file changes since the last save, so **Don't Save** still undoes them later.

The undo history is not kept. The Output says how many steps were dropped. If the new Studio can't read the snapshot, it opens the project from disk instead and the Output names the folder that still holds the unsaved trees.

Stop Play first. During Play the menu item is disabled and IPC returns an error. A build that finishes while Play is running restarts Studio when Play stops.

**Settings > Studio > Reload extensions when their source changes** (off by default) checks the crates every 2 seconds and reloads 1.5 seconds after the last change it sees. It restarts only after a successful build, never during Play, and doesn't retry a version that failed to build.

Shade Script in `extensions/<crate>/classes/` (`.class`, `.enum`, `.trait` files and units) and [extension assets](#assets) never need a rebuild. Studio reloads them like the project's own `classes/` folder: new classes appear in Insert, new services are added to their trees, and `types.d.luau` and `sourcemap.json` are rewritten.

IPC `ping` reports `pid` and `extensions` (the `linked` crates, the running build's `fingerprint`, and the reload `phase`), so a script can wait until the new Studio answers.

## Runtime files

Some extensions need files next to the executable when they run, such as a DLL or `.so` that their Rust code links or loads (the Steam API, a vendor SDK) or a data file. Put them in the crate:

```
extensions/radar/
  runtime/
    common/     copied for every platform
    windows/    only for Windows
    linux/      only for Linux
```

Subfolders are kept: `runtime/common/data/table.bin` ends up at `data/table.bin` next to the executable. For files that live in a dependency, such as the library a `-sys` crate ships, list them in the extension's `Cargo.toml`:

```toml
[package.metadata.shade]
runtime = [
    { package = "steamworks-sys", path = "lib/steam/redistributable_bin/linux64/libsteam_api.so", platform = "linux" },
    { package = "steamworks-sys", path = "lib/steam/redistributable_bin/win64/steam_api64.dll", platform = "windows" },
    { path = "vendor/*.dat", to = "data" },
]
```

| Key | Meaning |
| --- | --- |
| `path` | A file or a pattern (`*` and `?` match within one folder level), relative to the extension's folder, or to the `package`'s folder. It must match at least one file. |
| `package` | Optional. A direct or indirect dependency of the extension. Studio finds its folder with `cargo metadata`. |
| `platform` | Optional. `windows` or `linux`. Without it, the file is copied for both. |
| `to` | Optional. A folder, next to the executable, to copy into. |

Two entries that put different files at the same place are an error.

Where the files go:

- **Compile** copies the target platform's files next to the game and server executables, and next to the `.dll` or `.so` in shared-library builds.
- **Reload Extensions** copies this platform's files next to the Studio it builds. A changed runtime file counts as a change, so reloading picks it up.
- Generated Linux binaries and libraries have an `$ORIGIN` rpath, so a library next to them is found without `LD_LIBRARY_PATH`. Windows always looks in the executable's folder first.

At run time, find them with `shade_core::extension::runtime_dir()` (the folder of the running executable, or of the game library in shared-library builds) or `runtime_file(name)`:

```rust
let name = libloading::library_filename("radar_native");
let path = shade_core::extension::runtime_file(&name.to_string_lossy()).ok_or("no runtime folder")?;
let library = unsafe { libloading::Library::new(path) }?;
```

A file is copied under a temporary name and then renamed over the old one, so a library a running program has loaded is never overwritten in place. On Windows a file in use is first renamed aside (`.name.<time>.old`, deleted later). If even that fails, the build names the file that is in use.

## Assets

Files in `extensions/<crate>/assets/` appear read-only in the asset file system under `extensions/<crate>/`, so a crate can ship textures, sounds, meshes, shaders and data:

| | Path |
| --- | --- |
| File in the crate | `extensions/radar/assets/icons/blip.png` |
| Asset path (properties, `AssetService:GetAsset`, `AssetService:ReadAsync`) | `extensions/radar/icons/blip.png` |

`<crate>` is the crate's folder name in `extensions/`. If the project has its own file at `assets/extensions/<crate>/...`, the project's file wins. `AssetService:SaveAsync` refuses to write under `extensions/`.

Studio lists them in the **Extension Assets** section of the Assets panel. They can't be renamed or deleted there, but they can be picked for asset properties like any other file.

Compile packs them into the [game data](building.md#game-data) with the project's assets. A `.meta` file in one of the crate's asset folders makes it a [pak group](building.md#pak-groups-and-dlc), like in the project's `assets/`. Files under the crate's `assets/client/` go only into the game, files under `assets/server/` only into the server, and everything else into both. The folder stays in the path, for example `extensions/radar/server/table.json`.

Rust code reads them with `shade_core::extension::read_asset(crate, relative)`. It goes through the same reader as the engine, so it works in Studio and in compiled builds:

```rust
let bytes = shade_core::extension::read_asset("radar", "icons/blip.png")?;
```

`asset_path(crate, relative)` returns the asset path (`extensions/radar/icons/blip.png`) to put in a property or hand to Luau.
