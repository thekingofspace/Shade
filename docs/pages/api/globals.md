# Globals

These names are available in every script without a `require`. Shade also loads the standard Luau libraries (`math`, `string`, `table`, `coroutine`, `buffer` and the rest).

The shared globals and the built-in libraries are read-only. A global variable you assign lives only in your own script's environment, so scripts cannot share data through globals. Use [MemoryService](services/MemoryService.md) for that.

## game

`game: DataModel`

The root of the instance tree. Services hang off it as properties, and `GetService` returns them by name.

```lua
local runService = game:GetService("RunService")
local lighting = game.LightingService
local maybe = game:FindService("SoundService")
```

`GetService` errors with `'Name' is not a valid Service name` when the service does not exist. `FindService` returns `nil` instead. See [Services](services.md) for the full list.

## workspace

`workspace: Workspace`

The [Workspace](services/Workspace.md) service. It is the same object as `game.Workspace`.

```lua
local part = workspace:FindFirstChild("Door")
```

## script

`script: BaseScript`

The script whose code is running: a `Script`, or a `ModuleScript` inside module code. Code compiled by [loadstring](#loadstring) or run from the Studio command bar has no `script`, so the name is `nil` there.

```lua
print(script.Name, script:GetFullName())
```

## plugin

`plugin: Plugin`

Only defined in Studio plugin scripts. It is `nil` in game and server code. It exposes `Name`, `GUI`, `Unloading`, `CreateWidget`, `CreateToolbar`, `CreateToolbarButton`, `GetSetting` and `SetSetting`. The related types are `PluginToolbar`, `PluginButton` and `PluginWidgetOptions`.

See [Plugins](../plugins.md) for how to write one.

## print

`print(...: any)`

Converts each value with `tostring`, joins them with spaces and writes the line to Output. The line records the script and line number that printed it.

```lua
print("Health:", 100, Vector3.new(1, 2, 3))
```

Tables are printed as their contents rather than `table: 0x...`, and in Studio's Output each table and sub-table can be expanded. Keys are sorted: numbers first, then strings. A table that contains itself shows `*** cycle table reference detected ***` at the repeat. Very large tables stop after 3000 values.

```lua
print("Inventory", { coins = 120, items = { "Sword", "Shield" } })
```

In the terminal (the player, the server and Studio's log) the table is written on one line, two levels deep: `Inventory {["coins"] = 120, ["items"] = {[1] = "Sword", [2] = "Shield"}}`.

Text can be colored with the same tags as a TextLabel's [RichText](gui-objects.md): `<font color="#ff8800">`, `<font color="rgb(255,136,0)">`, `<b>`, `<i>`, `<u>`, `<s>` and `<font transparency="0.5">`. The terminal shows the text without the tags. Write `&lt;` for a literal `<`.

```lua
print(`<font color="#7bd88f">Round started</font> on <b>{mapName}</b>`)
```

## warn

`warn(...: any)`

Same as `print`, but the line is written to Output as a warning. Tables and rich text work the same way.

```lua
warn("Spawn point missing, using the origin")
```

## loadstring

`loadstring(source: string, chunkName: string?): ((...any) -> ...any)?, string?`

Compiles Luau source into a function. It is off by default. Turn on `AllowLoadString` on [GameScriptService](services/GameScriptService.md) for client code or on [ServerScriptService](services/ServerScriptService.md) for server code. When it is off, the call errors with `loadstring is not available; enable AllowLoadString on GameScriptService` (or `ServerScriptService` on the server).

On a syntax error it returns `nil` and the error message. `chunkName` names the chunk in error messages and defaults to `"loadstring"`. The compiled function has no `script` global.

```lua
local run, problem = loadstring("return 1 + 2", "Sum")
if run then
	print(run())
else
	warn(problem)
end
```

## require

`require(module: ModuleScript | string): any`

Runs a `ModuleScript` and returns the value it returns. A string is a path inside [GameModuleService](services/GameModuleService.md), with segments split by `/` or `.`.

```lua
local Inventory = require(game.GameModuleService.Inventory)
local MathUtil = require("Util/MathUtil")
local Same = require("Util.MathUtil")
```

- A module runs once per runtime. Later calls return the same value.
- The module must return exactly one value, or the require fails with `Module code did not return exactly one value`.
- A module that errors stays failed. Every later require of it errors with `Requested module experienced an error while loading: ...`.
- Two modules that require each other while loading fail with `Cyclic require detected while loading ...`.
- `require` can yield while the module file is read and compiled, so it only works where yielding is allowed.

See [Scripts](scripts.md) for where module files live.

## Instance.new

`Instance.new(className: string, parent: Instance?): Instance`

Creates a new instance of a creatable class. If `parent` is given, the new instance is parented to it.

```lua
local part = Instance.new("Part")
part.Size = Vector3.new(4, 1, 4)
part.Parent = workspace

local light = Instance.new("PointLight", part)
```

An unknown class errors with `Unable to create an Instance of type "Name"`. A class that exists but cannot be created, such as a service, adds `: class is not creatable`. Parenting rules still apply: part lights, for example, must go under a `BasePart`.

The creatable classes are listed in the `CreatableMap` type: `Skybox`, `Part`, `Material`, `Weld`, `MeshPart`, `Model`, `Folder`, `SyncFolder`, `Camera`, `Script`, `ModuleScript`, `TimeOfDay`, `Clouds`, `Atmosphere`, `PostProcessing`, `LightManager`, `PointLight`, `SpotLight`, `SurfaceLight`, `PartLight`, `Highlight`, `Animation`, `AnimationController`, `Animator`, `Bone`, `Texture`, `Shadable`, `Sound`, `SoundEmitter`, `WiredSound`, `SoundOutput`, `Wire`, `SoundEqualizer`, `SoundLowPass`, `SoundHighPass`, `SoundEcho`, `SoundReverb`, `SoundDistortion`, `SoundGain`, `SoundPitch`, `SoundTremolo`, `SoundChorus`, `SoundPan`, `SoundCompressor`, `ScreenGui`, `BillboardGui`, `SurfaceGui`, `Frame`, `TextLabel`, `ImageLabel`, `ScrollingFrame`, `CanvasGroup`, `ViewportFrame`, `EffectMedium2D`, `UIStroke`, `UICorner`, `UIGradient`, `UIPadding`, `UIListLayout`, `UIGridLayout`, `UIScale`, `UISizeConstraint`, `UIAspectRatioConstraint`, `UITextSizeConstraint`, `UISink`, `InputSinkDetector`, `EffectMedium`, `VoxelChunk`, `VoxelGraph`, `WaveModifier`, `BladeModifier`, `PhysicsObject`, `EditableMesh` and `EditableImage`.

See [Instance](instance.md) for the members every instance has.

## typeof

`typeof(value: any): string`

The standard Luau `typeof`. For Shade values it returns the type name, while `type` returns `"userdata"`.

| Value | `typeof` result |
|---|---|
| Any instance | `"Instance"` |
| Datatypes | `"Vector3"`, `"Vector2"`, `"CFrame"`, `"Color3"`, `"UDim"`, `"UDim2"`, `"Rect"`, `"Ray"`, `"ColorSequence"`, `"ColorSequenceKeypoint"`, `"NumberSequence"`, `"NumberSequenceKeypoint"`, `"TweenInfo"`, `"Random"` |
| `Enum.KeyCode.E` | `"EnumItem"` |
| `Enum.KeyCode` | `"Enum"` |
| `Enum` | `"Enums"` |
| Signals and bindings | `"GameBindableInput"`, `"GameBinding"` |
| Other engine objects | `"Tween"`, `"AnimationTrack"`, `"InputObject"`, `"Mouse"`, `"Asset"`, `"AssetRef"`, `"NetworkClient"`, `"NetworkStream"`, `"ConnectionRequest"`, `"DebrisCollection"`, `"Plugin"`, `"PluginToolbar"`, `"PluginButton"`, `"Popup"`, `"MessagingSubscription"`, `"DataSection"`, `"DataQueryOperator"` |
| `RaycastParams`, `OverlapParams`, `RaycastResult` | `"table"` |

Use `IsA` to check the class of an instance.

```lua
local function describe(value)
	if typeof(value) == "Instance" and value:IsA("BasePart") then
		return "a part"
	end
	return typeof(value)
end
```

## task

The task library schedules coroutines. Shade's scheduler resumes all Luau code and runs one step per frame.

A coroutine that runs for more than 10 seconds without yielding is stopped with `Script timeout: exhausted allowed execution time`. Call `task.wait()` inside long loops.

### task.spawn

`task.spawn(functionOrThread: function | thread, ...: any): thread`

Runs the function or resumes the thread right away with the given arguments. It returns when that code first yields or finishes. Spawning a thread that is running or dead errors with `cannot spawn a coroutine that is running or dead`.

Resuming a thread early cancels what it was waiting for. If the thread was in `task.wait`, or had a `task.delay` or `task.defer` resume queued, that resume is dropped, so it can't wake the thread later in the middle of a different wait (for example a DataStore call). The same applies whenever the engine resumes a thread through `task.spawn`, `task.defer` or `task.delay`.

```lua
task.spawn(function(name)
	task.wait(1)
	print("hello", name)
end, "world")
print("this prints first")
```

### task.defer

`task.defer(functionOrThread: function | thread, ...: any): thread`

Queues the function or thread on the deferred queue. It runs after the current code yields or finishes, in the same frame.

```lua
task.defer(print, "second")
print("first")
```

### task.delay

`task.delay(duration: number?, functionOrThread: function | thread, ...: any): thread`

Runs the function or resumes the thread after `duration` seconds. A missing, negative or non-finite duration counts as 0, which means the next scheduler step.

```lua
task.delay(3, function()
	print("three seconds later")
end)
```

### task.wait

`task.wait(duration: number?): number`

Yields the current coroutine for at least `duration` seconds (default 0) and returns the time that actually passed. It always waits at least until the next scheduler step.

```lua
while true do
	local elapsed = task.wait(0.5)
	print("tick after", elapsed)
end
```

It errors with `attempt to yield from a non-yieldable context` where yielding is not allowed.

### task.cancel

`task.cancel(thread: thread)`

Stops a thread. Any pending resume for it (from `task.defer`, `task.delay`, `task.wait` or a signal `Wait`) is dropped and the thread is closed. Cancelling a finished thread does nothing. Cancelling the thread that is running errors with `cannot cancel a running thread`.

```lua
local part = workspace.Lamp
local blink = task.spawn(function()
	while true do
		part.Transparency = 1 - part.Transparency
		task.wait(0.25)
	end
end)

task.wait(3)
task.cancel(blink)
```

## Enum

`Enum`

Holds every enum. Use `Enum.<EnumName>.<ItemName>` to get an item.

```lua
local part = Instance.new("Part")
part.Shape = Enum.PartShape.Ball

local camera = workspace.CurrentCamera
camera.CameraType = Enum.CameraType.Scriptable
```

See [Enums](enums.md) for how items work and the list of every enum.

## Random

`Random.new(seed: number?): Random`

Makes a seeded random number generator, like Roblox's `Random`. Generators made with the same seed return the same numbers; without a seed each run is different. Besides Roblox's `NextInteger`, `NextNumber`, `NextUnitVector`, `Shuffle` and `Clone`, it has `NextBool`, `NextChoice`, `NextWeighted`, `NextGaussian`, `NextPointInCircle`, `NextPointInSphere`, `NextUUID` and seeded `Noise`/`FractalNoise`. See [Random](datatypes.md#random) for every method.

```lua
local rng = Random.new(42)
print(rng:NextInteger(1, 6), rng:NextNumber(0, 10))
print(rng:NextWeighted({ Common = 70, Rare = 25, Legendary = 5 }))
print(Random.new():NextUUID())

local terrain = Random.new(7)
local height = terrain:FractalNoise(x / 32, z / 32, 0, 5) * 20
```

Luau's `math.random` still works; use `Random` when you need repeatable results or several independent sequences.

## DataQuery

A library of operators for [DataSection](services/DataStoreService.md#datasection) filters and updates: comparisons such as `DataQuery.Gt(10)`, `DataQuery.In(...)` and `DataQuery.Match(pattern)`, `DataQuery.NoValue` for a missing field, logical `And`/`Or`/`Nor`/`Not`, and update operators such as `DataQuery.Inc(1)` and `DataQuery.Push(item)`. See [DataQuery](services/DataStoreService.md#dataquery) for the full list.

```lua
local players = game:GetService("DataStoreService"):GetDataSection("Players")
players:UpdateOneAsync({ userId = 42 }, { coins = DataQuery.Inc(25) })
local rich = players:FindAsync({ coins = DataQuery.Gte(1000), banned = DataQuery.NoValue })
```

## Datatype constructors

These globals build value types. Each one is described on [Datatypes](datatypes.md).

| Global | Constructors |
|---|---|
| [Vector3](datatypes.md#vector3) | `new`, `zero`, `one`, `xAxis`, `yAxis`, `zAxis` |
| [Vector2](datatypes.md#vector2) | `new`, `zero`, `one`, `xAxis`, `yAxis` |
| [CFrame](datatypes.md#cframe) | `new`, `identity`, `lookAt`, `Angles`, `fromEulerAnglesXYZ`, `fromEulerAnglesYXZ`, `fromOrientation`, `fromAxisAngle`, `fromMatrix` |
| [Color3](datatypes.md#color3) | `new`, `fromRGB`, `fromHSV`, `fromHex` |
| [UDim](datatypes.md#udim) | `new` |
| [UDim2](datatypes.md#udim2) | `new`, `fromScale`, `fromOffset` |
| [Rect](datatypes.md#rect) | `new` |
| [Ray](datatypes.md#ray) | `new` |
| [ColorSequence](datatypes.md#colorsequence) | `new` |
| [ColorSequenceKeypoint](datatypes.md#colorsequencekeypoint) | `new` |
| [NumberSequence](datatypes.md#numbersequence) | `new` |
| [NumberSequenceKeypoint](datatypes.md#numbersequencekeypoint) | `new` |
| [TweenInfo](datatypes.md#tweeninfo) | `new` |
| [Random](datatypes.md#random) | `new` |
| [DataQuery](services/DataStoreService.md#dataquery) | query and update operators for DataSections |

The constructor tables are read-only.

## RaycastParams.new

`RaycastParams.new(): RaycastParams`

Returns a new table of raycast options with the default values. Pass it to `workspace:Raycast`.

```lua
local params = RaycastParams.new()
params.FilterDescendantsInstances = { workspace.Player }
local result = workspace:Raycast(Vector3.new(0, 20, 0), Vector3.new(0, -50, 0), params)
```

See [RaycastParams](datatypes.md#raycastparams) for the fields.

## OverlapParams.new

`OverlapParams.new(): OverlapParams`

Returns a new table of options for the overlap queries on [Workspace](services/Workspace.md) (`GetPartBoundsInBox`, `GetPartBoundsInRadius`, `GetPartsInPart`).

```lua
local params = OverlapParams.new()
params.MaxParts = 10
local nearby = workspace:GetPartBoundsInRadius(Vector3.new(0, 5, 0), 8, params)
```

See [OverlapParams](datatypes.md#overlapparams) for the fields.

## TweenInfo.new

`TweenInfo.new(time: number?, easingStyle: EnumEasingStyle?, easingDirection: EnumEasingDirection?, repeatCount: number?, reverses: boolean?, delayTime: number?): TweenInfo`

Describes how a tween plays. Pass it to `TweenService:Create`. The defaults are 1 second, `Quad`, `Out`, no repeats, no reversing and no delay.

```lua
local tweens = game:GetService("TweenService")
local part = workspace.Door
local info = TweenInfo.new(0.5, Enum.EasingStyle.Sine, Enum.EasingDirection.InOut)
tweens:Create(part, info, { Transparency = 1 }):Play()
```

See [TweenInfo](datatypes.md#tweeninfo) and [TweenService](services/TweenService.md).

## No _G

`_G` is `nil` in Shade. To keep data across scripts and scene switches, use [MemoryService](services/MemoryService.md), which stores named tables of booleans, numbers, strings and nested tables.

```lua
local memory = game:GetService("MemoryService")
local stats = memory:GetTable("PlayerStats")
stats.Coins = (stats.Coins or 0) + 5
```

`table`, `pairs`, `ipairs` and `next` are wrapped versions of the standard functions. They behave the same on normal tables and also work on MemoryService tables.

## Type names

The type definitions also export names you can use in annotations:

| Type | Meaning |
|---|---|
| `Instance` | Any instance (an alias of `BaseInstance`). |
| `ClassName` | A union of every registered class name. `IsA` and the class-based `Find*` methods take it, so luau-lsp completes class names. |
| `CreatableMap` | Maps class names to their types for `Instance.new`. |
| `ServiceMap` | Maps service names to their types for `game:GetService`. |
| `Enum<Name>` | The type of one item of an enum, for example `EnumKeyCode`. See [Enums](enums.md). |
| `GameBindableInput<T...>`, `GameBinding` | Signals and their bindings. See [Signals](signals.md). |

```lua
local function onKey(key: EnumKeyCode, target: Instance)
	print(key.Name, target:GetFullName())
end
```
