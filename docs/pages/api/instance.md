# Instances

Every object in a Shade game is an instance: parts, scripts, lights, GUI objects and services. This page covers the base classes every instance shares, the `game` root and the plain containers.

Events on all pages are [GameBindableInput](signals.md) signals. An event's signature shows the arguments its handler receives. Bind a handler with `signal:BindAction("someId", function(...) end)`.

## BaseInstance

The base class of every instance. It is abstract: you can't create it, but every class inherits its properties, methods and events. In type annotations, `Instance` is an alias for `BaseInstance`.

Create instances with `Instance.new(className, parent?)` (see [globals](globals.md)). Only creatable classes work; abstract classes, services and engine-made classes such as `Union` raise an error.

A few rules apply to every instance:

- `instance.Name`, `instance:Method()` and `instance.Event` look up properties, methods and events first. If nothing matches, the lookup falls back to a child with that name, so `workspace.Baseplate` works. A missing name raises `X is not a valid member of ...`. Use `FindFirstChild` for names that may be missing or that clash with a member.
- Assigning an unknown property, or a value of the wrong type, raises an error.
- Enum properties accept the enum item, its name as a string, or its number value: `part.Shape = Enum.PartShape.Ball`, `part.Shape = "Ball"`.
- Color3 properties also accept a hex string such as `"#ff8800"`.
- Many number properties are clamped to a range. The property tables list the range.
- Asset properties (images, meshes, shaders, animations) only accept an `AssetRef` from `game:GetService("AssetService"):GetAsset(path)` or `nil`. See [AssetService](services/AssetService.md).
- `tostring(instance)` returns its `Name`. `==` is true only for the same instance.

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Name | `string` | The class name | The instance's name. Children are found by name. |
| ClassName | `string` | The class name | Read only. The class this instance was created from. |
| UUID | `string` | A new random id | Read only. A unique id. It is saved with the scene, so it stays the same between sessions. `Clone` gives the copy a new one. |
| Parent | [BaseInstance](#baseinstance)`?` | `nil` | The instance this one is inside. Set it to move the instance; set it to `nil` to take it out of the tree without destroying it. Parenting an instance to itself or one of its descendants raises an error. After `Destroy`, Parent is locked. |
| Behaviour | BehaviourScript`?` | `nil` | A [BehaviourScript](behaviours.md#behaviourscripts) to run for this instance while it is in a running game. Changing it clears the instance's own exposed values. |
| Awake | `boolean` | `true` | Whether the Behaviour runs. |
| DenyExternalEditing | `boolean` | `true` | On a script: only its own code can read or change its [Expose](behaviours.md#denyexternalediting) values; other code uses `:Get`/`:Set`. On an instance with a Behaviour: the same for that behaviour's run; reset to `true` when the Behaviour changes. Turn it off to allow direct `Expose` access. |
| Archivable | `boolean` | `true` | When `false`, the instance and its descendants are not saved with the scene or model. `Clone` still copies it. Files loaded from [FileStorage](services/FileStorage.md) are not archivable. |

### Methods

#### Get

`Get(...: any): ...any`

Calls the getter the script bound with `script:BindGetter`, passing the arguments unchanged, and returns its results. On an instance with a running behaviour, it calls that behaviour's getter. See [Getters and setters](behaviours.md#getters-and-setters).

#### Set

`Set(...: any): ...any`

Calls the setter the script bound with `script:BindSetter`, passing the arguments unchanged. On an instance with a running behaviour, it calls that behaviour's setter.

#### SendUpdate

`SendUpdate(...: any): ()`

Fires `ExposedUpdate` on the script, or on the instance's running behaviour, with the arguments unchanged. Listen with `instance.ExposedUpdate:BindAction(...)`. See [Update notices](behaviours.md#update-notices).

#### AddTag

`AddTag(tag: string): ()`

Adds a tag to the instance. A tag is any string of 1 to 100 bytes, spaces included. Adding a tag the instance already has does nothing. Tags are saved with the scene, copied by `Clone` and editable in the Tags section of Studio's Properties panel. Use [CollectionService](services/CollectionService.md) to find tagged instances and to react when they appear or go away.

```lua
local goblin = workspace.Goblin
goblin:AddTag("Enemy")
print(goblin:HasTag("Enemy"))
```

#### RemoveTag

`RemoveTag(tag: string): boolean`

Removes the tag. Returns false if the instance didn't have it.

#### HasTag

`HasTag(tag: string): boolean`

Returns true if the instance has the tag.

#### GetTags

`GetTags(): { string }`

Returns the instance's tags in the order they were added.

#### SetAttribute

`SetAttribute(name: string, value: boolean | number | string | Vector3 | Color3 | CFrame | nil): ()`

Stores a named value on the instance. Names use letters, digits and `_`, up to 100 characters. Numbers must be finite. Passing `nil` removes the attribute. Attributes are saved with the scene, copied by `Clone` and editable in Studio's Properties panel. A change fires `AttributeChanged` and the signal from `GetAttributeChangedSignal`; setting the same value again fires nothing.

```lua
local door = workspace.Door
door:SetAttribute("Locked", true)
door:SetAttribute("Code", 1234)
print(door:GetAttribute("Locked"))
```

#### GetAttribute

`GetAttribute(name: string): (boolean | number | string | Vector3 | Color3 | CFrame)?`

Returns the attribute's value, or `nil` if it isn't set.

#### GetAttributes

`GetAttributes(): { [string]: boolean | number | string | Vector3 | Color3 | CFrame }`

Returns a new table with every attribute, keyed by name.

#### GetAttributeChangedSignal

`GetAttributeChangedSignal(name: string): GameBindableInput<()>`

Returns a signal that fires with no arguments when this one attribute changes or is removed. An invalid attribute name raises an error.

```lua
door:GetAttributeChangedSignal("Locked"):BindAction("lockChanged", function()
	print("Locked is now", door:GetAttribute("Locked"))
end)
```

#### GetPropertyChangedSignal

`GetPropertyChangedSignal(property: string): GameBindableInput<()>`

Returns a signal that fires with no arguments when the named property changes. An unknown property name raises an error. On a [Camera](world.md#camera), `"ViewportSize"` works too and fires when the viewport is resized.

```lua
local part = workspace.Lamp
part:GetPropertyChangedSignal("Color"):BindAction("colorWatch", function()
	print("New color", part.Color)
end)
```

#### FindFirstChild

`FindFirstChild(name: string, recursive: boolean?): Instance?`

Returns the first child with this name, or `nil`. With `recursive` set to `true` it searches all descendants instead. On [FileStorage](services/FileStorage.md) and [FileDirectory](#filedirectory) the non-recursive form loads the file from disk.

#### FindFirstChildOfClass

`FindFirstChildOfClass(className: ClassName): Instance?`

Returns the first child whose class is exactly `className`. Subclasses don't match; use `FindFirstChildWhichIsA` for that.

#### FindFirstChildWhichIsA

`FindFirstChildWhichIsA(className: ClassName, recursive: boolean?): Instance?`

Returns the first child for which `IsA(className)` is true. With `recursive` set to `true` it searches all descendants.

```lua
local anyPart = model:FindFirstChildWhichIsA("BasePart", true)
```

#### FindFirstAncestor

`FindFirstAncestor(name: string): Instance?`

Walks up the parents and returns the first one with this name, or `nil`.

#### FindFirstAncestorOfClass

`FindFirstAncestorOfClass(className: ClassName): Instance?`

Returns the closest ancestor whose class is exactly `className`.

#### FindFirstAncestorWhichIsA

`FindFirstAncestorWhichIsA(className: ClassName): Instance?`

Returns the closest ancestor for which `IsA(className)` is true.

```lua
local model = part:FindFirstAncestorWhichIsA("Model")
```

#### WaitForChild

`WaitForChild(name: string, timeout: number?): Instance?`

Returns the child with this name. If it doesn't exist yet, the calling coroutine yields until a child with that name is added, or an existing child is renamed to it. With a `timeout` in seconds it returns `nil` when the time runs out. Without a timeout it waits forever and prints an "Infinite yield possible" warning after 5 seconds. On [FileStorage](services/FileStorage.md) and [FileDirectory](#filedirectory) it does the same as `LoadAsync`.

```lua
local dummy = workspace:WaitForChild("Dummy")
local hat = dummy:WaitForChild("Hat", 2)
if hat == nil then
	warn("No hat after 2 seconds")
end
```

#### GetChildren

`GetChildren(): { Instance }`

Returns a new array of the direct children, in the order they were added.

#### GetDescendants

`GetDescendants(): { Instance }`

Returns a new array of every descendant. Each instance comes before its own children.

```lua
for _, item in model:GetDescendants() do
	if item:IsA("BasePart") then
		item.Anchored = true
	end
end
```

#### GetPropertyNames

`GetPropertyNames(): { string }`

Returns the names of every property of this class, inherited ones included.

#### IsA

`IsA(className: ClassName): boolean`

Returns `true` if the instance's class is `className` or inherits from it. `className` is typed as `ClassName`, a union of every registered class name, so luau-lsp autocompletes it. Abstract classes are useful here:

| Base class | Classes that inherit from it |
| --- | --- |
| `BaseInstance` | Every class |
| `ServiceInstance` | Every service |
| `BasePart` | `Part`, `MeshPart`, `Union` |
| `BaseScript` | `Script`, `ModuleScript` |
| `Folder` | `SyncFolder` |
| `Light` | `PointLight`, `SpotLight`, `SurfaceLight`, `PartLight` |
| `GuiBase2d` | `GuiObject`, `LayerCollector` and their subclasses |
| `GuiObject` | `Frame`, `TextLabel`, `ImageLabel`, `ScrollingFrame`, `CanvasGroup`, `ViewportFrame` |
| `LayerCollector` | `ScreenGui`, `BillboardGui`, `SurfaceGui`, `PluginWidget` |
| `UIComponent` | `UIStroke`, `UICorner`, `UIGradient`, `UIPadding`, `UILayout`, `UIScale`, `UISizeConstraint`, `UIAspectRatioConstraint`, `UITextSizeConstraint`, `UISink` |
| `UILayout` | `UIListLayout`, `UIGridLayout` |
| `SoundModifier` | `SoundEqualizer`, `SoundLowPass`, `SoundHighPass`, `SoundEcho`, `SoundReverb`, `SoundDistortion`, `SoundGain`, `SoundPitch`, `SoundTremolo`, `SoundChorus`, `SoundPan`, `SoundCompressor` |

```lua
if hit:IsA("BasePart") then
	hit.Color = Color3.fromRGB(255, 0, 0)
end
```

#### IsAncestorOf

`IsAncestorOf(descendant: Instance): boolean`

Returns `true` if `descendant` is somewhere inside this instance.

#### IsDescendantOf

`IsDescendantOf(ancestor: Instance): boolean`

Returns `true` if this instance is somewhere inside `ancestor`.

#### GetFullName

`GetFullName(): string`

Returns the names from the top of the tree down to this instance, joined with dots, for example `Workspace.Car.Wheel`. The `game` root is left out.

#### Clone

`Clone(): Instance`

Returns a deep copy of the instance with all its descendants, properties and attributes. Every copy gets a new UUID. The copy has no parent. Instance references inside the copied tree are remapped to the copies: a cloned [Weld](world.md#weld) points at the cloned parts, and a cloned [Model](world.md#model) keeps its own `PrimaryPart`. Services and `game` can't be cloned.

```lua
local template = game:GetService("RenderedStorage"):WaitForChild("Coin")
local coin = template:Clone()
coin.Parent = workspace
```

#### Destroy

`Destroy(): ()`

Removes the instance for good. It fires `Destroying`, destroys every descendant, sets `Parent` to `nil` and locks it, then disconnects all of the instance's signals. Animator tracks, sound voices and other runtime state tied to it are released. When a [Script](scripts.md#script) is destroyed, the connections it made are released too. Calling it twice does nothing. Services and `game` can't be destroyed.

Setting `Parent` to `nil` is not the same. The instance and its descendants keep their connections, their scripts keep running, and they stay in memory for as long as anything refers to them, including a connected function that mentions them. Once nothing refers to them they are freed with all their runtime state (signals, sound voices, mesh data), and Shade runs an extra garbage collection after large subtrees are taken out. Use `Destroy` for anything you are done with, and `Parent = nil` only for instances you will put back.

#### ClearAllChildren

`ClearAllChildren(): ()`

Destroys every child. Services are skipped.

### Events

#### Destroying

`Destroying()`

Fires when `Destroy` is called, before the descendants are destroyed.

```lua
local folder = Instance.new("Folder")
folder.Destroying:BindAction("log", function()
	print("Folder destroyed")
end)
folder.Parent = workspace
task.delay(2, function()
	folder:Destroy()
end)
```

#### ChildAdded

`ChildAdded(child: Instance)`

Fires when an instance is parented directly to this one.

#### ChildRemoved

`ChildRemoved(child: Instance)`

Fires when a direct child is moved somewhere else, set to `nil` or destroyed.

#### Changed

`Changed(property: string)`

Fires with a property name each time a property changes, `Parent` and `Name` included. A bulk update fires it once per changed property. Attributes fire `AttributeChanged` instead.

#### AttributeChanged

`AttributeChanged(name: string)`

Fires with the attribute's name when an attribute is set to a new value or removed.

## ServiceInstance

The abstract base class of every service, such as [Workspace](services/Workspace.md) or [RunService](services/RunService.md). Inherits from [BaseInstance](#baseinstance). The full list is on the [services](services.md) page.

The engine creates services; you get them with [`game:GetService`](#getservice). A service's `Name`, `Parent` and `Archivable` are read only, and it can't be destroyed or cloned. Which services exist depends on where the code runs; see [DataModel](#datamodel).

It adds no properties, methods or events.

## DataModel

The root of the instance tree. Scripts reach it through the `game` global. Inherits from [BaseInstance](#baseinstance).

A client game and the server each have their own DataModel. The client's is named `Game` and holds the open scene, the shared tree and the client services. The server's is named `Server`. Each one only holds the services for its side:

| Where | Services |
| --- | --- |
| Client only | Workspace, FileStorage, RenderedStorage, GameUI, GameScriptService, LightingService, SoundService, UserInputService, PhysicsService, TweenService |
| Server only | ServerScriptService |
| Client and server | GameStorage (each side has its own), GameModuleService, NetworkingService, EnvironmentService, AssetService, RunService, MemoryService, DebrisService, CollectionService, SceneService, DataStoreService |
| Studio plugins only | SelectionService, PluginGUI |

The server has no Workspace, so the `workspace` global is `nil` there.

Services are children of `game`, named after their class. The type definitions give each one a field, so `game.Workspace` is typed as [Workspace](services/Workspace.md). Reading a field for a service that doesn't exist on this side raises an error, like any missing child; use `FindService` when you aren't sure.

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Workspace | [Workspace](services/Workspace.md) | - | The 3D world. Client only. |
| FileStorage | [FileStorage](services/FileStorage.md) | - | Instances kept on disk, read again on every access. Client only. |
| RenderedStorage | [RenderedStorage](services/RenderedStorage.md) | - | Storage for instances that are kept loaded but not shown. Client only. |
| GameStorage | [GameStorage](services/GameStorage.md) | - | In-memory storage that is neither drawn nor run. Client only. |
| GameUI | [GameUI](services/GameUI.md) | - | Screen GUI and viewport queries. Client only. |
| GameScriptService | [GameScriptService](services/GameScriptService.md) | - | Client scripts of the scene. Client only. |
| GameModuleService | [GameModuleService](services/GameModuleService.md) | - | Shared modules, used by `require`. |
| LightingService | [LightingService](services/LightingService.md) | - | Sky, fog, post processing and light settings. Client only. |
| SoundService | [SoundService](services/SoundService.md) | - | Flat sounds and the acoustic preset. Client only. |
| ServerScriptService | [ServerScriptService](services/ServerScriptService.md) | - | Server scripts. Server only. |
| NetworkingService | [NetworkingService](services/NetworkingService.md) | - | Client and server networking. |
| EnvironmentService | [EnvironmentService](services/EnvironmentService.md) | - | Encrypted environment secrets. |
| AssetService | [AssetService](services/AssetService.md) | - | Asset references and loaded asset data. |
| RunService | [RunService](services/RunService.md) | - | Frame events and display settings. |
| MemoryService | [MemoryService](services/MemoryService.md) | - | Named tables that outlive scene switches. |
| DebrisService | [DebrisService](services/DebrisService.md) | - | Timed and grouped cleanup. |
| SceneService | [SceneService](services/SceneService.md) | - | Scene list and scene switching. |
| DataStoreService | [DataStoreService](services/DataStoreService.md) | - | Saved data stores. |
| UserInputService | [UserInputService](services/UserInputService.md) | - | Keyboard, mouse and gamepad input. Client only. |
| PhysicsService | [PhysicsService](services/PhysicsService.md) | - | Collision groups. Client only. |
| SelectionService | [SelectionService](services/SelectionService.md) | - | Studio selection. Studio plugins only. |
| PluginGUI | [PluginGUI](services/PluginGUI.md) | - | Studio plugin widgets. Studio plugins only. |
| TweenService | [TweenService](services/TweenService.md) | - | Property tweens. Client only. |

### Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| WindowTitle | string | the game name from Settings | The game window's title. Setting `""` restores the default. |
| WindowIcon | image asset | the icon from Settings | The game window's icon. Assign it with `AssetService:GetAsset`; `nil` restores the default. |

Both are runtime values shared by every scene: they are not saved, and a scene switch keeps them. They change the window of the player and of compiled games. Studio's own window never changes, but the values can still be read and set during Play.

On Wayland the compositor takes window icons from the app's desktop entry, so `WindowIcon` has no visible effect there. It works on Windows and X11.

```lua
local AssetService = game:GetService("AssetService")

game.WindowTitle = "My Game - Round 2"
game.WindowIcon = AssetService:GetAsset("icons/round2.png")
```

### Methods

#### GetService

`GetService(className: string): Instance`

Returns the service with this class name. The type definitions narrow the return type to the named service, so `game:GetService("Workspace")` is typed as `Workspace`. Raises `'Name' is not a valid Service name` when the service doesn't exist on this side.

```lua
local assets = game:GetService("AssetService")
local runService = game:GetService("RunService")
```

#### FindService

`FindService(className: string): Instance?`

Returns the service with this class name, or `nil` if it doesn't exist on this side.

```lua
local workspaceService = game:FindService("Workspace")
if workspaceService == nil then
	print("Running on the server")
end
```

#### BindToClose

`BindToClose(callback: () -> ()): ()`

Registers a function to run when the game shuts down. Each callback runs in its own coroutine and may yield. The engine waits up to 10 seconds for all of them (3 seconds when a Studio play session stops), then warns and closes anyway. A game can register up to 256 callbacks.

```lua
game:BindToClose(function()
	local store = game:GetService("DataStoreService"):GetDataStore("Progress")
	store:SetAsync("lastClose", os.time())
end)
```

#### BulkUpdate

`BulkUpdate(updates: { [Instance]: { [string]: any } }): number`

Sets many properties on many instances in one call and returns how many properties it set. Every value is checked first: if any instance is destroyed, any property doesn't exist or is read-only, or any value has the wrong type, it raises an error and nothing changes. Then each instance's properties are applied, with `Parent` last so an instance is fully set up before it enters the tree. `Changed` and property signals fire as they would for normal assignments.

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

Shade's normal assignments are already native calls, so BulkUpdate is about as fast as assigning each property yourself; use it when you want the all-or-nothing check or to build many instances from one table.

#### OpenWindow

`OpenWindow(): ()`

Opens the game window when [LoadingService.DeferWindow](services/LoadingService.md#deferwindow) kept it closed. Any script can call it; calls after the window is open do nothing, and so does every call in Studio.

```lua
task.wait(2)
game:OpenWindow()
```

### Events

It adds no events.

## Folder

A plain container for organizing instances. It has no behaviour of its own. Inherits from [BaseInstance](#baseinstance).

```lua
local enemies = Instance.new("Folder")
enemies.Name = "Enemies"
enemies.Parent = workspace
```

It adds no properties, methods or events.

## SyncFolder

A [Folder](#folder) whose scripts are stored in a project folder you choose, and kept in sync with that folder by Studio. Inherits from [Folder](#folder).

With `DefaultPath` set, every script inside the SyncFolder is saved under that folder, following the tree below the SyncFolder:

- A `Script` is saved as `Name.script.luau`.
- A `ModuleScript` is saved as `Name.luau`.
- A script that has scripts inside it is saved as `Name/init.script.luau` or `Name/init.luau`.
- Folders and other instances between the SyncFolder and the script become subfolders.

In edit mode Studio rescans the folder every 1.5 seconds. A new `.luau` file adds a `Script` or `ModuleScript` (and `Folder`s for its subfolders). When a file Studio saw before is deleted, its script instance is removed. A SyncFolder inside another SyncFolder handles its own path. With `DefaultPath` empty, scripts use the normal `scripts/` layout described in [Scripts](scripts.md#basescript).

The script services ([GameScriptService](services/GameScriptService.md), [ServerScriptService](services/ServerScriptService.md), [GameModuleService](services/GameModuleService.md)) have the same `DefaultPath` property.

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| DefaultPath | `string` | `""` | Folder for the scripts, relative to the project root, such as `src/combat`. Backslashes become `/`, and leading or trailing slashes are removed. Absolute paths and paths with `..`, `.` or `:` segments raise an error. |

It adds no methods or events.

## FileAsset

A file from the `assets/` folder that isn't a model, such as an image or a sound. [FileStorage](services/FileStorage.md) and [FileDirectory](#filedirectory) return one when you look up such a file. Inherits from [BaseInstance](#baseinstance).

Its `Name` is the file name without its extension. It is not archivable, so it is never saved. To use the file in a property, pass its path to `AssetService:GetAsset`.

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| AssetPath | `string` | `""` | Read only. The file's path inside `assets/`, with `/` separators, such as `textures/brick.png`. |

```lua
local storage = game:GetService("FileStorage")
local assets = game:GetService("AssetService")
local icon = storage:LoadAsync("icon")
if icon and icon:IsA("FileAsset") then
	local texture = Instance.new("Texture")
	texture.ColorMap = assets:GetAsset(icon.AssetPath)
	texture.Parent = workspace.Sign
end
```

It adds no methods or events.

## FileDirectory

A folder inside `assets/`, returned when you look up a directory in [FileStorage](services/FileStorage.md) or in another FileDirectory. Inherits from [BaseInstance](#baseinstance).

Nothing is kept in memory: every lookup reads the disk and returns a new instance. An entry's name is the file name without its extension; the full file name also works. What a lookup returns depends on the entry:

| Entry | Result |
| --- | --- |
| A folder | A `FileDirectory` |
| A `.shademodel` file | The saved model |
| An `.fbx` file | A `Folder` with one `MeshPart` per mesh, a `Model` named `LoadModel` with the whole file, and an `Animation` per clip |
| Any other file | A [FileAsset](#fileasset) |

Results are not archivable. Indexing an entry (`directory.Crate`) and `FindFirstChild` read the file on the calling thread; `LoadAsync` and `WaitForChild` read it in the background and only yield the calling coroutine.

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| AssetPath | `string` | `""` | Read only. The folder's path inside `assets/`, such as `models/props`. |

### Methods

#### LoadAsync

`LoadAsync(name: string): Instance?`

Loads the entry with this name on a background thread and returns the new instance, or `nil` if there is no such entry. Yields the calling coroutine. Raises an error if the file can't be loaded.

```lua
local props = game:GetService("FileStorage"):LoadAsync("props")
local crate = props:LoadAsync("Crate")
crate.Parent = workspace
```

#### GetEntryNames

`GetEntryNames(): { string }`

Returns the names of the entries directly inside this folder, without file extensions.

```lua
for _, name in props:GetEntryNames() do
	print(name)
end
```

It adds no events.
