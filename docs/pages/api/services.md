# Services

A service is a top-level instance that owns one part of the engine: the 3D world, GUI, input, networking, saved data and so on. Every game tree has one of each service it needs, created by the engine. You never create services with `Instance.new`.

## Getting a service

Call `game:GetService` with the service's class name:

```lua
local RunService = game:GetService("RunService")
local UserInputService = game:GetService("UserInputService")
```

`GetService` raises an error when the name is not a service in the current tree. `game:FindService(name)` returns `nil` instead, which is useful for code that runs on both the client and the server.

```lua
local Workspace = game:FindService("Workspace")
if Workspace then
	print(Workspace.Gravity)
end
```

Services are also fields of `game`, and the `workspace` global is the Workspace service:

```lua
print(game.Workspace == workspace)
```

Some services are hidden. They do not show in Studio's Explorer, but `GetService` finds them like any other.

## Trees

A project has three kinds of trees. Each one holds a different set of services.

**Scene trees** (`scenes/<Name>.shadescene`) are what the client runs. They hold:

- Workspace, FileStorage, RenderedStorage, GameStorage, GameUI, GameScriptService, LightingService, SoundService
- UserInputService, PhysicsService, TweenService (hidden)

**The server tree** (`server.shadeserver`) is what the server runs. It holds:

- ServerScriptService

It has no storage services: no FileStorage, GameStorage or RenderedStorage. The server holds code and data, not instances to copy.

**The shared tree** (`shared.shadeshared`) holds:

- GameModuleService
- LoadingService (its scripts run once at startup, before scenes; see [LoadingService](services/LoadingService.md))

When a game starts, the shared tree is copied into both the client game and the server game. So GameModuleService exists on both sides.

These hidden services exist on both the client and the server:

- ConnectionService, NetworkingService, EnvironmentService, AssetService, RunService, MemoryService, DebrisService, HttpService, CollectionService, BuildService, SceneService, DataStoreService, MessagingService, SarService

These hidden services exist on the client:

- PopupService

These services exist only in Studio, in the scene being edited, for plugins. They are removed from the game when you press Play and are never saved:

- SelectionService, PluginGUI

See [Plugins](../plugins.md) and [Server](../server.md) for more on those sides.

## All services

| Service | Runs on | Purpose |
| --- | --- | --- |
| [Workspace](services/Workspace.md) | Client | The 3D world: parts, gravity, camera, raycasts and overlap queries. |
| [FileStorage](services/FileStorage.md) | Client | Instances kept on disk: nothing is loaded, and every access reads them from disk again. Slower than GameStorage, but costs no memory. |
| [RenderedStorage](services/RenderedStorage.md) | Client | Keeps instances ready to draw while hiding them, and preloads their meshes, images, fonts and sounds. |
| [GameStorage](services/GameStorage.md) | Client | Keeps instances in memory for quick copies, without drawing or running them. Each scene has its own. |
| [GameUI](services/GameUI.md) | Client | Holds on-screen GUI. Viewport size, window focus and GUI hit tests. |
| [GameScriptService](services/GameScriptService.md) | Client | Holds the client's Scripts. |
| [GameModuleService](services/GameModuleService.md) | Client and server | Holds ModuleScripts shared by the client and the server. |
| [ServerScriptService](services/ServerScriptService.md) | Server | Holds the server's Scripts. |
| [LightingService](services/LightingService.md) | Client | Sky, time of day, post processing and the lighting technology. |
| [SoundService](services/SoundService.md) | Client | Flat (non-3D) sounds and the global acoustic preset. |
| [ConnectionService](services/ConnectionService.md) | Client and server | Connections, players, channels and packets. |
| [NetworkingService](services/NetworkingService.md) | Client and server | Deprecated: use ConnectionService. Connections, clients and data streams. |
| [EnvironmentService](services/EnvironmentService.md) | Client and server | Encrypted environment values (secrets). |
| [AssetService](services/AssetService.md) | Client and server | Asset references for properties, and raw asset data. |
| [RunService](services/RunService.md) | Client and server | Frame events, display and window settings, system info. |
| [MemoryService](services/MemoryService.md) | Client and server | Named tables that survive scene switches. |
| [DebrisService](services/DebrisService.md) | Client and server | Timed and grouped cleanup of instances, bindings and threads. |
| [SarService](services/SarService.md) | Client and server | Loads mods packed as SAR files and holds the mods loaded in the scene. |
| [HttpService](services/HttpService.md) | Client and server | HTTP requests to web servers, JSON encoding and decoding. |
| [CollectionService](services/CollectionService.md) | Client and server | Finds instances by tag and signals when tagged instances come and go. |
| [BuildService](services/BuildService.md) | Server | Messages and requests to the program hosting a shared-library build. |
| [SceneService](services/SceneService.md) | Client and server | Lists scenes and switches the client to another scene. |
| [DataStoreService](services/DataStoreService.md) | Client and server | Saved key-value data on disk. |
| [LoadingService](services/LoadingService.md) | Client | Scripts that run at startup, before scenes, for the whole session. |
| [PopupService](services/PopupService.md) | Client | Borderless notification windows outside the game window. Loading scripts only. |
| [MessagingService](services/MessagingService.md) | Client and server | Topic messages between scripts and threads of one process (`PostAsync`/`ReceiveAsync`/`Subscribe`), with parallel workers on the client. |
| [UserInputService](services/UserInputService.md) | Client | Keyboard, mouse and gamepad input. |
| [PhysicsService](services/PhysicsService.md) | Client | Collision groups. |
| [TweenService](services/TweenService.md) | Client | Animates properties over time. |
| [SelectionService](services/SelectionService.md) | Studio plugins | Reads and changes Studio's selection. |
| [PluginGUI](services/PluginGUI.md) | Studio plugins | Holds plugin widget windows. |
