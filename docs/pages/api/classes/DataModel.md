# DataModel

The root of the instance tree. Scripts reach it through the `game` global.

- **Inherits:** [BaseInstance](BaseInstance.md) › **DataModel**
- **Not creatable:** the engine or Studio makes it. `Instance.new("DataModel")` raises an error.

A client game and the server each have their own DataModel. The client's is named `Game` and holds the open scene, the shared tree and the client services. The server's is named `Server`. Each one only holds the services for its side; the Services table below says which. The server has no Workspace, so the `workspace` global is `nil` there.

Services are children of `game`, named after their class. Reading a field for a service that doesn't exist on this side raises an error, like any missing child; use `FindService` when you aren't sure.

Also has everything from [BaseInstance](BaseInstance.md): the properties, methods and events of BaseInstance and the classes above it work on DataModel too. They are listed on those pages and not repeated here. DataModel adds no events of its own.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| WindowTitle | `string` | the game name from Settings | The game window's title. Setting `""` restores the default. [More](#windowtitle) |
| WindowIcon | [AssetRef](../datatypes.md#assetref)`?` (Image) | the icon from Settings | The game window's icon. Assign it with `AssetService:GetAsset`; `nil` restores the default. [More](#windowicon) *Not saved.* |

### WindowTitle

The game window's title. Setting `""` restores the default.

`WindowTitle` and `WindowIcon` are runtime values shared by every scene: they are not saved, and a scene switch keeps them. They change the window of the player and of compiled games. Studio's own window never changes, but the values can still be read and set during Play.

### WindowIcon

The game window's icon. Assign it with `AssetService:GetAsset`; `nil` restores the default.

On Wayland the compositor takes window icons from the app's desktop entry, so `WindowIcon` has no visible effect there. It works on Windows and X11.

## Methods

| Method | Description |
| --- | --- |
| [FindService](#findservice)`(className: string): Instance?` | Returns the service with this class name, or `nil` if it doesn't exist on this side. |
| [OpenWindow](#openwindow)`(): ()` | Opens the game window when [LoadingService.DeferWindow](../services/LoadingService.md#deferwindow) kept it closed. |
| [BulkUpdate](#bulkupdate)`(updates: { [Instance]: { [string]: any } }): number` | Sets many properties on many instances in one call and returns how many properties it set. |
| [BindToClose](#bindtoclose)`(callback: () -> ()): ()` | Registers a function to run when the game shuts down. |
| [LaunchSpawnable](#launchspawnable)`(signalName: string, ...: any): ...SpawnedThread` | Server only. |
| [GetLaunchArguments](#getlauncharguments)`(): ...any` | Returns the arguments a spawned [SpawnableScript](SpawnableScript.md) copy was launched with. |
| [GetSpawnedThreads](#getspawnedthreads)`(signalName: string?): { SpawnedThread }` | Server only. |
| [IsServerThread](#isserverthread)`(): boolean` | True in code running in a [ServerScript](ServerScript.md) or a spawned SpawnableScript copy, false in the main client or server runtime. |
| [GetCurrentThread](#getcurrentthread)`(): SpawnedThread?` | Returns the `SpawnedThread` handle of the thread this code runs in (a ServerScript's thread or a spawned copy), or `nil` on the main client or server runtime. |
| [GetService](#getservice)`(className: string): Instance` | Returns the service with this class name. |

### FindService

```lua
DataModel:FindService(className: string): Instance?
```

Returns the service with this class name, or `nil` if it doesn't exist on this side.

```lua
local workspaceService = game:FindService("Workspace")
if workspaceService == nil then
	print("Running on the server")
end
```

### OpenWindow

```lua
DataModel:OpenWindow(): ()
```

Opens the game window when [LoadingService.DeferWindow](../services/LoadingService.md#deferwindow) kept it closed. Any script can call it; calls after the window is open do nothing, and so does every call in Studio.

```lua
task.wait(2)
game:OpenWindow()
```

### BulkUpdate

```lua
DataModel:BulkUpdate(updates: { [Instance]: { [string]: any } }): number
```

Sets many properties on many instances in one call and returns how many properties it set. Every value is checked first: if any instance is destroyed, any property doesn't exist or is read-only, or any value has the wrong type, it raises an error and nothing changes. Then each instance's properties are applied, with `Parent` last so an instance is fully set up before it enters the tree. `Changed` and property signals fire as they would for normal assignments.

Shade's normal assignments are already native calls, so BulkUpdate is about as fast as assigning each property yourself; use it when you want the all-or-nothing check or to build many instances from one table.

```lua
local updates = {}
for index = 1, 500 do
	local part = Instance.new("Part")
	updates[part] = {
		Name = `Tile{index}`,
		Size = Vector3.new(4, 1, 4),
		CFrame = CFrame.new((index % 25) * 4, 0, math.floor(index / 25) * 4),
		Anchored = true,
		Parent = workspace.Floor,
	}
end
print(game:BulkUpdate(updates))
```

### BindToClose

```lua
DataModel:BindToClose(callback: () -> ()): ()
```

Registers a function to run when the game shuts down. Each callback runs in its own coroutine and may yield. The engine waits up to 10 seconds for all of them (3 seconds when a Studio play session stops), then warns and closes anyway. A game can register up to 256 callbacks.

```lua
game:BindToClose(function()
	local store = game:GetService("DataStoreService"):GetDataStore("Progress")
	store:SetAsync("lastClose", os.time())
end)
```

### LaunchSpawnable

```lua
DataModel:LaunchSpawnable(signalName: string, ...: any): ...SpawnedThread
```

Server only. Starts a new copy of every enabled [SpawnableScript](SpawnableScript.md) whose `SpawnSignalName` is `signalName`, each on its own thread, and returns a `SpawnedThread` for each copy in tree order. The extra arguments are copied to the new threads, where `GetLaunchArguments` returns them. Raises an error when no SpawnableScript matches, when a value can't be sent (see [MessagingService](../services/MessagingService.md)), or when ServerScriptService's `MaxThreads` or `MaxSpawnables` would be passed. See [Server threads](../../server-threads.md#spawnedthread) for the SpawnedThread members (`Running`, `Finished`, `Wait`, `Stop`).

```lua
local lobby = game:LaunchSpawnable("Lobby", 1111, "A")
lobby.Finished:BindAction("log", function(ok, ...)
	print("lobby ended", ok, ...)
end)
```

### GetLaunchArguments

```lua
DataModel:GetLaunchArguments(): ...any
```

Returns the arguments a spawned [SpawnableScript](SpawnableScript.md) copy was launched with. Returns nothing anywhere else.

### GetSpawnedThreads

```lua
DataModel:GetSpawnedThreads(signalName: string?): { SpawnedThread }
```

Server only. Returns the spawned copies that are still running, optionally only those launched with `signalName`.

### IsServerThread

```lua
DataModel:IsServerThread(): boolean
```

True in code running in a [ServerScript](ServerScript.md) or a spawned SpawnableScript copy, false in the main client or server runtime.

### GetCurrentThread

```lua
DataModel:GetCurrentThread(): SpawnedThread?
```

Returns the `SpawnedThread` handle of the thread this code runs in (a ServerScript's thread or a spawned copy), or `nil` on the main client or server runtime.

### GetService

```lua
DataModel:GetService(className: string): Instance
```

Returns the service with this class name. The type definitions narrow the return type to the named service, so `game:GetService("Workspace")` is typed as `Workspace`. Raises `'Name' is not a valid Service name` when the service doesn't exist on this side.

```lua
local assets = game:GetService("AssetService")
local runService = game:GetService("RunService")
```

## Services

Every service in the tree is also reachable as a field named after its class, such as `game.Workspace`, and through `game:GetService(name)`, which luau-lsp types as that service. A service's scope says which scripts can use it.

| Service | Scope | Used by |
| --- | --- | --- |
| [AssetService](AssetService.md) | Shared | Game and server scripts |
| [BuildService](BuildService.md) | Server | Server scripts only |
| [CollectionService](CollectionService.md) | Shared | Game and server scripts |
| [ConnectionService](ConnectionService.md) | Shared | Game and server scripts |
| [DataStoreService](DataStoreService.md) | Shared | Game and server scripts |
| [DebrisService](DebrisService.md) | Shared | Game and server scripts |
| [EnvironmentService](EnvironmentService.md) | Shared | Game and server scripts |
| [FileStorage](FileStorage.md) | Game | Game (client) scripts only |
| [GameModuleService](GameModuleService.md) | Shared | Game and server scripts |
| [GameScriptService](GameScriptService.md) | Game | Game (client) scripts only |
| [GameStorage](GameStorage.md) | Game | Game (client) scripts only |
| [GameUI](GameUI.md) | Game | Game (client) scripts only |
| [HttpService](HttpService.md) | Shared | Game and server scripts |
| [LightingService](LightingService.md) | Game | Game (client) scripts only |
| [LoadingService](LoadingService.md) | Shared | Game and server scripts |
| [MemoryService](MemoryService.md) | Shared | Game and server scripts |
| [MessagingService](MessagingService.md) | Shared | Game and server scripts |
| [NetworkingService](NetworkingService.md) | Shared | Game and server scripts |
| [PhysicsService](PhysicsService.md) | Game | Game (client) scripts only |
| [PluginGUI](PluginGUI.md) | Studio | Studio plugins only |
| [PopupService](PopupService.md) | Game | Game (client) scripts only |
| [RenderedStorage](RenderedStorage.md) | Game | Game (client) scripts only |
| [RunService](RunService.md) | Shared | Game and server scripts |
| [SarService](SarService.md) | Shared | Game and server scripts |
| [SceneService](SceneService.md) | Shared | Game and server scripts |
| [SelectionService](SelectionService.md) | Studio | Studio plugins only |
| [ServerScriptService](ServerScriptService.md) | Server | Server scripts only |
| [SoundService](SoundService.md) | Game | Game (client) scripts only |
| [TweenService](TweenService.md) | Game | Game (client) scripts only |
| [UserInputService](UserInputService.md) | Game | Game (client) scripts only |
| [VoxelService](VoxelService.md) | Game | Game (client) scripts only |
| [Workspace](Workspace.md) | Game | Game (client) scripts only |

## Example

```lua
local AssetService = game:GetService("AssetService")

game.WindowTitle = "My Game - Round 2"
game.WindowIcon = AssetService:GetAsset("icons/round2.png")

game:BindToClose(function()
	print("closing", game.WindowTitle)
end)
```

## See also

- [Instances › DataModel](../instance.md#datamodel)
