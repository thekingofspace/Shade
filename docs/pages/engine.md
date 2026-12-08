# Engine

This page explains how Shade is put together: the crates, the instance model, the Luau runtime and scheduler, rendering, physics, sound, scenes, assets and extensions.

## Crates

Shade is a Rust workspace. The main libraries it builds on are Bevy (rendering and the app loop), bevy_egui (Studio's interface), mlua with Luau (scripting), avian3d (physics), rodio (audio output) and tokio (background work).

| Crate | What it does |
| --- | --- |
| `shade_class` | A generic class library: class descriptors with superclass chains, inherited and overridden properties, abstract classes, validated registries and virtual method tables. |
| `shade_core` | Everything Studio, games and servers share: instances, typed class handles, enums, datatypes, the Luau runtime and scheduler, signals, networking, environment secrets, assets, the virtual file system, scenes, project files, the binary format, the encrypted pack, the Bevy render plugin and Luau type generation. |
| `shade_studio` | The editor. |
| `shade_player` | Runs a project as a game. A library with `run()` plus a binary. |
| `shade_server` | Runs a project's server headless. A library with `run()` plus a binary. |
| `shade_extensions` | Links the bundled extensions into Studio, the player and the server. |
| `shade_tween` | A bundled extension that adds TweenService. It is also the reference for writing extensions. |

Compiled games link `shade_player` and `shade_server` together with the project's own extensions. See [Building games](building.md).

## The instance model

Everything in a game is an instance: parts, scripts, lights, GUI objects, services. Each instance has a class, a `Name`, a `Parent`, children, a UUID and a set of attributes. See [Instances](api/instance.md).

### Classes and inheritance

Classes are static descriptors from `shade_class`. A descriptor has:

- a name and an optional superclass;
- whether it is abstract;
- its own properties (each with a type, category, getter and optional setter);
- metadata: whether it can be created, its Insert menu category, whether it is hidden, which service scope it belongs to, and which parent classes it requires.

A class inherits every property of its superclasses. The registry checks the class graph when classes are registered. For example, `Script` extends `BaseScript`, which extends `BaseInstance`. `SyncFolder` extends `Folder`.

Some classes need a specific parent. Part lights (`PointLight`, `SpotLight`, `SurfaceLight`, `PartLight`) must be inside a BasePart, for example. Studio greys them out in the Insert menu until a valid parent is selected.

In Rust, each class also has a typed handle (`Camera`, `Script`, `BasePart` and so on) that derefs to its parent class's handle. Rust code changes several fields at once through `update_state`, so scripts see the same data and `Changed` fires once per property.

### Services

Services are the direct children of a tree's root (a `DataModel`). They cannot be renamed, moved or deleted. Scripts get them with `game:GetService("Name")`. Some services are hidden: they exist, but the Explorer does not show them. See [Services](api/services.md).

### Trees and scopes

A project has three kinds of trees:

| Tree | Root name | Saved in | Holds |
| --- | --- | --- | --- |
| Scene | `Game` | `scenes/<Scene>.shadescene` | The world, GUI, lighting and client scripts of one scene. |
| Shared | `Shared` | `shared.shadeshared` | GameModuleService, the modules both sides use. |
| Server | `Server` | `server.shadeserver` | ServerScriptService. |

Every service class has a scope that decides which tree it lives in:

| Scope | Lives in | Services |
| --- | --- | --- |
| Client | every scene | Workspace, FileStorage, GameStorage, RenderedStorage, GameUI, GameScriptService, LightingService, SoundService, UserInputService (hidden), PhysicsService (hidden), TweenService (hidden) |
| Both | every scene and the server | AssetService, ConnectionService, DataStoreService, DebrisService, EnvironmentService, MemoryService, NetworkingService, RunService, SceneService (all hidden) |
| Shared | the Shared tree | GameModuleService |
| Server | the Server tree | ServerScriptService, BuildService (hidden) |

The server has no storage services: it holds code and data, not instances to copy.
| Studio | Studio only | SelectionService and PluginGUI, for [Studio plugins](plugins.md) |

When a tree is loaded, services from the wrong scope are dropped and missing ones are created.

At run time the trees are combined:

- The **client game** is a copy of the scene, plus a copy of the Shared tree's services, with Studio-scope services removed.
- The **server game** is a copy of the Server tree, plus the Both-scope services and a copy of the Shared tree's services.

So `game:GetService("GameModuleService")` works on both sides, and each side has its own copy.

## The Luau runtime

Each running game has its own `ScriptRuntime`, a Luau VM created through mlua.

- The client runtime starts every enabled Script inside **GameScriptService**.
- The server runtime starts every enabled Script inside **ServerScriptService**.
- Scripts in other places do not start.
- ModuleScripts run when something calls `require` on them. The runtime compiles every ModuleScript in the background when it starts, so the first `require` is fast.
- Script source comes from the file in the script's `SourcePath`. Compiled builds store Luau bytecode instead of source.

The VM runs in Luau's sandbox mode. `_G` is removed; use [MemoryService](#memoryservice-instead-of-g) instead. `loadstring` only works when `AllowLoadString` is on for GameScriptService (client) or ServerScriptService (server).

In Studio, the command bar has one more runtime per tree while you edit. See [Studio](studio.md#output-and-the-command-bar).

### The scheduler

Luau only runs when the scheduler resumes it. Each frame, the scheduler:

1. resumes coroutines whose background work finished;
2. resumes coroutines whose timers are due (`task.wait`, `task.delay`);
3. runs the deferred queue, up to 64 rounds, so work deferred while it runs is handled in the same frame.

Rules that follow from this:

- **Signal handlers never run inline.** Firing a signal queues each handler in a new coroutine on the deferred queue. Signals use `BindAction(id, callback)`, `Once`, `UnbindAction` and `Wait`. See [Signals](api/signals.md).
- **Yielding only blocks the caller.** Functions that read files, load scenes, use data stores or wait on the network do the work on a background thread and yield only the coroutine that called them. The rest of the game keeps running.
- **Long scripts are stopped.** If one resume runs for more than 10 seconds without yielding, it fails with `Script timeout: exhausted allowed execution time`.
- **Connections are cleaned up.** Bindings a script makes are released when that script is destroyed.

The engine itself follows the same rules. Shared state is `Send + Sync`, no engine lock is held while Lua runs or a signal fires, and other threads hand work to the scheduler instead of calling Lua.

### Frame events

RunService fires `PreSimulation` (alias `Stepped`), `Heartbeat` (alias `PostSimulation`) and `PreRender` (alias `RenderStepped`) every frame, each with the frame time in seconds. The headless server ticks at 60 frames per second and fires `PreSimulation` and `Heartbeat`.

## Rendering

The renderer is a Bevy plugin in `shade_core`. Studio's viewport and the player use the same code.

- Parts are Bevy meshes with Shade's part material. Transparent parts cast lighter, dithered shadows.
- `LightingService.Technology` picks the lighting mode:
  - **Soft**: no sun shadow maps and brighter ambient light.
  - **Realistic**: sun shadows, Bevy's physical atmosphere, SSAO and FXAA.
- `Skybox` (inside LightingService) holds `TimeOfDay`, up to four `Clouds` layers, `SkyImage`, `VolumetricClouds` and `Atmosphere`. LightingService also holds `PostProcessing` and `LightManager`. Dense fog (`Atmosphere.Density`) covers the sky as well.
- `SkyImage` replaces the generated sky (and, with Realistic lighting, the physical atmosphere) with a panorama or six cube faces, and can light the scene from it.
- `VolumetricClouds` are raymarched 3D clouds you can fly through, rendered at reduced resolution with temporal smoothing and depth-aware upscaling; they cost nothing when absent.
- Part lights must be parented to a BasePart.
- A `PostProcessingVolume` in a Model, Folder, part or overlap layer applies its effect children (outline, cel shading, posterize, pixelate, color grade, blur, custom post shader) to the pixels of just those parts. See [Post-processing volumes](post-volumes.md).
- RunService has display settings: `MaxFrameRate`, `VSync`, `AntiAliasing`, `Sharpening`, `RenderScale`, `UpscaleFilter` and window settings. Window and render scale settings only apply in the player, not in Studio.
- Textures live on the GPU only and are dropped when nothing uses them.

See [Lighting](api/lighting.md) and [World](api/world.md).

### Shaders

Shade has two kinds of shader files:

| File | What it is | How you edit it |
| --- | --- | --- |
| `.shad` | A JSON node graph | Studio's shader graph editor |
| `.shadcode` | WGSL code with a `surface` function, a `medium` function, or both | Any text editor |

`Material`, `Shadable`, `EffectMedium`, `ShaderEffect` and `PostProcessing` use a shader through their `Shader` property. See [Shaders](shaders.md). A Shadable, placed inside a BasePart, draws its shader as a blended layer over the part's mesh without replacing the part's material. Scripts pass values to the shader of a Material or Shadable with `SetParameter`. Graph shaders read them with the Parameter node and code shaders with `parameter("Name")`. Shaders compile on a background thread and recompile when their file changes.

## Physics

Physics uses avian3d.

- Parts in Workspace are grouped into assemblies by their Welds.
- An assembly with an anchored part is static. Others are dynamic rigid bodies.
- The simulation runs during Play and in the player. While you edit in Studio, nothing falls.
- Welds are solved kinematically in edit mode, and during play for assemblies that contain an anchored part. So welded parts on an animated rig follow the part their Bone moves.
- Collision groups live on the hidden PhysicsService. Each part has a `CollisionGroup`. There can be up to 32 groups and `Default` always exists. Studio edits them in the [Collision Groups window](studio.md#collision-groups).

## Sound

Audio mixing runs on a rodio background thread.

- A `Sound` plays a file directly.
- A `SoundEmitter` feeds modifier instances (`SoundLowPass`, `SoundEcho` and others), chained by `Wire` instances, into a `SoundOutput`.
- Sounds inside SoundService play flat. Sounds inside a BasePart are 3D: they roll off with distance and pan relative to the camera.
- Sound graphs (`.shadsg`) are node graphs compiled to a per-sample plan. A `WiredSound` plays one. Scripts can play graphs and set their Parameter nodes, but cannot build them.
- `SoundService.SoundDampeningMode` applies an acoustic preset, such as Cave or Underwater, to every game sound.
- `SoundService.SoundOcclusion` muffles 3D sounds behind parts. Rays from the camera find the blocking parts, whose dampening comes from `SoundBehaviour` instances, `SoundService` methods or a default.

See [Sound](api/sound.md).

## Animation

Animations are `.shadanim` JSON files or clips inside FBX files (see [FBX animations](api/animation.md#fbx-animations)). `Animator:LoadAnimation` returns an `AnimationTrack`. Rigs are built from `Bone` instances: a Bone's `CFrame` is its offset from its parent part or Bone, and `Transform` is the animated pose. Studio has an [animation editor](studio.md#animation-editor). See [Animation](api/animation.md).

## Scenes and scene switching

Each scene is its own file. `project.shade` names the start scene, which the player loads first.

`SceneService:SwitchSceneAsync(name)` switches scenes:

1. The current client runtime stops, so the old scene's scripts end.
2. The new scene loads on a background thread and is combined with the Shared tree again.
3. A new client runtime starts on it.

`SceneService:SetSceneSwitchGUI(screenGui)` sets a ScreenGui to show during the switch. The server is not tied to scenes and keeps running.

## MemoryService instead of _G

`_G` does not exist in Shade. MemoryService holds named tables that outlive scene switches. They only accept booleans, numbers, strings, and nested tables of those. In Studio, MemoryService is cleared every time you press Play. See [Services](api/services.md).

## Assets and the virtual file system

`assets/` is the root of the virtual file system (VFS).

- Asset properties, such as a texture or a mesh, store a path relative to `assets/`. In Studio you set them with a pick from the Assets panel. Scripts must assign them through `AssetService:GetAsset`.
- FileStorage is an instance tree whose contents stay on disk. Its children are saved as `assets/<Name>.shademodel`, nothing in it is loaded, and every access reads the instance from disk (or the pack) again: slower than GameStorage, but it costs no memory. Assets used by those instances load only when a copy is drawn or played.
- A FileStorage lookup can also reach other files in `assets/`: folders become `FileDirectory` instances, `.fbx` files become imported models, and other files become `FileAsset` instances.
- Assets loaded from files are cached weakly: they stay loaded while something uses them.
- In compiled builds, every engine read goes through the encrypted game data: the `data.shadepak` index and the pak files it lists, opened only when a file in them is read. See [Game data](building.md#game-data).

See [Project files](project-files.md#assets) for the supported file types.

## Memory and asset residency

Shade frees what nothing uses instead of keeping a cache forever:

- An instance is freed when nothing refers to it any more. `Destroy` disconnects its signals and releases its runtime state (sound voices, animation tracks, collision signals, editable mesh data) at once. An instance taken out with `Parent = nil` keeps its connections, so a connected function that mentions it keeps it alive until the script runtime ends.
- [ShadeGC](api/globals.md#shadegc) makes Luau collect dropped instances promptly. Detaching, destroying, unparented `Instance.new` and `Clone` results, FileStorage reads, destroyed scripts and scene switches queue the affected instances; while any are queued, each runtime runs a little incremental garbage collection per frame (one full collection for large batches), then freed memory is handed back to the system. It never frees anything that is still reachable.
- Signals tied to one instance (Touched, sound and GUI input events, CollectionService events of a game) live on that instance and are freed with it. Handlers of a script runtime that has ended are dropped the next time their signal is fired or bound.
- Assets stay loaded while something drawn, something inside [RenderedStorage](api/services/RenderedStorage.md) or something preloaded uses them, and are freed after a short grace period otherwise. See [What stays in memory](api/services/RenderedStorage.md#what-stays-in-memory).
- The player and the server keep only the last 200 output lines. Studio keeps up to 5000 lines or 32 MB, and its undo history up to 200 steps or about 192 MB of deleted instances and script text.

The [heap](api/globals.md#heap) global reports memory and live instance counts per class and can force a collection.

## Networking

The client and the server talk through [ConnectionService](connections.md): the server's scripts call `Connect()` to accept players, clients call `Connect(address)`, and data moves over channels the server opens. In Studio, Play starts a local server; `ConnectionService:GetServerAddress()` returns its address. The deprecated NetworkingService still connects automatically: the player connects to the address in `NetworkingService.ServerAddress` when a scene loads. Other languages can speak the same [protocol](connection-protocol.md). See [Server-side code](server.md).

## Extensions

Extensions are Rust crates that add classes, enums, Luau methods, Bevy systems and network handlers. Each one implements the `ShadeExtension` trait and registers itself with `shade_core::shade_extension!`. Its Luau types are added with `luau_types!`.

- **Bundled extensions** are linked through `shade_extensions` and are available everywhere, including Studio. `shade_tween` is one.
- **Project extensions** live in `extensions/<crate>/` and are only linked into compiled games and servers.

See [Building games](building.md#project-extensions) and [Generated types](types.md).
