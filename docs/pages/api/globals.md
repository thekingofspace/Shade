# Globals

These names are available in every script without a `require`. Shade also loads the standard Luau libraries (`math`, `string`, `table`, `coroutine`, `buffer` and the rest).

The shared globals and the built-in libraries are read-only. A global variable you assign lives only in your own script's environment. To give every script of a runtime a global, use a [`.global` file](../shade-script.md#globals) or [`Globals.Declare`](#globals); to keep data across scene changes, use [MemoryService](services/MemoryService.md).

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

`script` is the script instance whose code is running. Every script gets its own `script`, so the same name points at a different object in each file:

| Code running in | `script` is |
| --- | --- |
| A Script | That Script |
| A ModuleScript's code, when it is required | That ModuleScript, not the script that required it |
| A behaviour run | The running copy of the BehaviourScript. The instance it runs for is `script.Container` |
| A Studio plugin | The plugin's script |
| [loadstring](#loadstring), the Studio command bar, SubscribeAsync workers | `nil` |

Use it to reach things relative to the script, so the code keeps working wherever the script is moved or copied:

```lua
local door = script.Parent
local config = require(script.Parent.Config)
local speed = script:GetAttribute("Speed") or 10
print(script.Name, script:GetFullName())
```

Besides the usual instance members (`Name`, `Parent`, attributes, `Destroying`, ...), `script` has members that only make sense from inside the running code:

| Member | What it does |
| --- | --- |
| `script.Expose` | Fields this script shows in Studio's Properties panel. See [Exposed fields and behaviours](behaviours.md). |
| `script.ExposedChanged` | Fires with the changed path when an exposed value changes. |
| `script.ExposedUpdate` | Fires when other code calls `:SendUpdate(...)` on the script. |
| `script.Update` | Fires every frame after Heartbeat with the frame time. |
| `script.Container` | In a behaviour run, the instance the behaviour runs for. |
| `script.Closed` | Fires when the run is closed without being destroyed, for example when the instance's `Awake` is set to false. |
| `script:BindGetter(fn)` / `script:BindSetter(fn)` | Define what `:Get(...)` and `:Set(...)` on the script or its instance do. |

Destroying the script stops its code: the scheduler won't resume its threads, and the connections it made are released. `script.Destroying` still fires first.

`script` is a global for that one script, not a shared value. Assigning `script = something` only changes the name inside that script, and other scripts can't see it.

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

The creatable classes are listed in the `CreatableMap` type: `Skybox`, `Part`, `Material`, `Weld`, `MeshPart`, `Model`, `Folder`, `SyncFolder`, `Camera`, `Script`, `ModuleScript`, `TimeOfDay`, `Clouds`, `Atmosphere`, `PostProcessing`, `LightManager`, `PointLight`, `SpotLight`, `SurfaceLight`, `PartLight`, `Highlight`, `Animation`, `AnimationController`, `Animator`, `Bone`, `Texture`, `Shadable`, `Sound`, `SoundEmitter`, `WiredSound`, `SoundOutput`, `Wire`, `SoundBehaviour`, `SoundEqualizer`, `SoundLowPass`, `SoundHighPass`, `SoundEcho`, `SoundReverb`, `SoundDistortion`, `SoundGain`, `SoundPitch`, `SoundTremolo`, `SoundChorus`, `SoundPan`, `SoundCompressor`, `ScreenGui`, `BillboardGui`, `SurfaceGui`, `Frame`, `TextLabel`, `ImageLabel`, `ScrollingFrame`, `CanvasGroup`, `ViewportFrame`, `EffectMedium2D`, `UIStroke`, `UICorner`, `UIGradient`, `UIPadding`, `UIListLayout`, `UIGridLayout`, `UIScale`, `UISizeConstraint`, `UIAspectRatioConstraint`, `UITextSizeConstraint`, `UISink`, `InputSinkDetector`, `EffectMedium`, `VoxelChunk`, `VoxelGraph`, `WaveModifier`, `BladeModifier`, `PhysicsObject`, `EditableMesh` and `EditableImage`.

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

Makes a seeded random number generator. Generators made with the same seed return the same numbers; without a seed each run is different. Besides the usual `NextInteger`, `NextNumber`, `NextUnitVector`, `Shuffle` and `Clone`, it has `NextBool`, `NextChoice`, `NextWeighted`, `NextGaussian`, `NextPointInCircle`, `NextPointInSphere`, `NextUUID` and seeded `Noise`/`FractalNoise`. See [Random](datatypes.md#random) for every method.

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

## Alloc

`Alloc(kind: EnumAllocation, count: number)`, `Alloc(schema)`, `Alloc(schema, count: number)`

Creates a fixed-layout buffer of plain data (numbers, booleans, vectors, colors, CFrames) that lives in Rust memory. It is indexed like a table but every element has a fixed type, and `Dealloc` frees it at once. `Alloc` is also a library: `Alloc.Resize`, `Alloc.Fill`, `Alloc.FromTable`, `Alloc.Stats` and the rest.

```lua
local positions = Alloc(Enum.Allocation.Vector3, 1000)
positions[1] = Vector3.new(0, 10, 0)

local player = Alloc({ Health = Enum.Allocation.Number, Stats = { Strength = Enum.Allocation.U16 } })
player.Stats.Strength = 10
```

See [Alloc buffers](alloc.md) for kinds, schemas, views, methods and performance.

## Dealloc

`Dealloc(buffer: AllocBuffer)`

Frees a buffer made by `Alloc` immediately. Any later use of it, or of a view into it, raises `attempt to use a deallocated Alloc buffer`. A buffer you never pass to `Dealloc` is freed by the garbage collector once nothing refers to it. See [Dealloc and garbage collection](alloc.md#dealloc-and-garbage-collection).

## Globals

The library for custom globals: the ones [`.global` files](../shade-script.md#globals) declare and the ones made while the game runs. Every runtime has its own, and a scene change clears them.

| Member | What it does |
| --- | --- |
| `Globals.Init(name: string): any` | Sets up a `.global` file's global that isn't set yet (a [deferred](../shade-script.md#deferred-globals) one, or one whose setup failed) by running its unit now, and returns the value. Yields while the unit yields. |
| `Globals.Declare(name: string, value: any)` | Declares a global every script, module and unit of this runtime sees from then on, or replaces one made this way. |
| `Globals.Remove(name: string): boolean` | Removes a global made with `Declare`. |
| `Globals.Has(name: string): boolean` | Whether the custom global is set. |
| `Globals.Get(name: string): any` | The custom global's value, or `nil`. |
| `Globals.GetNames(): { string }` | The custom globals that are set. |
| `Globals.Declared` | Signal fired with the name when a custom global is set. |

```lua
Globals.Declare("RoundNumber", 1)
local boss = Globals.Init("Boss")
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

## heap

`heap: Heap`

Reports and frees memory. Every script runtime has it: game scripts, server scripts, LoadingService scripts, plugins and the Studio command bar. It is meant for finding leaks and for loading screens, so none of its methods are free to call every frame.

### heap:Info

`Info(): HeapInfo`

Returns a table of current figures. Counts that belong to the renderer are refreshed twice a second and are `0` on the server.

| Field | Meaning |
| --- | --- |
| `LuaMemory` | This runtime's Luau heap, in KB. |
| `ProcessMemory` | Resident memory of the whole process, in MB (`0` where the platform does not report it). |
| `AllocatedMemory`, `FreeHeapMemory` | Memory the process's allocator has handed out and holds free for reuse, in MB. Linux only (`0` elsewhere); `ProcessMemory` minus these is mostly graphics driver and mapped files. |
| `Instances` | Live instances in the whole process, including those no script can reach any more but that something still holds. |
| `Runtimes` | Live script runtimes. |
| `AssetMemory` | Bytes held by [AssetService](services/AssetService.md)'s asset store, in KB. |
| `CachedModels` | Model files (`.fbx`) decoded and kept in memory. |
| `Meshes` | Mesh data in memory, for meshes and colliders. |
| `DecodedSounds`, `SoundMemory` | Decoded audio files, and their size in MB. |
| `Textures` | Textures the renderer keeps on the GPU. |
| `PartVisuals`, `PartMaterials` | Parts the renderer has drawn, and the materials they share. |
| `GuiElements` | GUI objects the renderer has drawn. |
| `PhysicsBodies` | Physics assemblies. |
| `GpuMeshes`, `GpuImages` | Every mesh and image asset the renderer holds. |
| `Entities` | Spawned entities in the main Bevy world (part visuals, GUI nodes, cameras, lights, effect entities). |
| `AllocBuffers`, `AllocMemory` | Live [Alloc buffers](alloc.md) in the whole process, and the memory they hold, in KB. |
| `GcPending`, `GcCollected` | Instances [ShadeGC](#shadegc) is watching, and how many it has seen freed so far. |

```lua
local info = heap:Info()
print(`{info.Instances} instances, {info.ProcessMemory} MB`)
```

### heap:Collect

`Collect(): number`

Runs a full garbage collection in this runtime and returns how many KB of Luau memory it freed. Every other runtime collects on its next step, and memory the process no longer uses is returned to the system about 1.5 seconds later. A full collection takes longer the more Luau data there is, so call it after big changes (a level unload, say), not in a loop.

### heap:Trim

`Trim(): number`

Returns freed memory to the operating system now, on a background thread, and yields until it is done. Returns how many MB the resident size went down. Shade already does this after a scene switch and after large `Destroy` calls.

### heap:GetInstanceCounts

`GetInstanceCounts(): { [string]: number }`

Returns the number of live instances of each class, for classes that have any. Class counts are kept as instances are created and freed, so this costs as much as the number of classes.

### heap:GetGCStats

`GetGCStats(): HeapGCStats`

Returns what [ShadeGC](#shadegc) is doing: `Pending` (instances it is watching), `Debt` (their estimated size, in instances), `Watched` (large detached trees that survived a collection and are checked again later), `Collected` (instances seen freed since start), `Reclaimed` (their estimated size, in KB), `Survived` (watched instances that turned out to be still in use), `Rounds` (collections run), `SinceSweep` (seconds since the last one, `-1` before the first), `Budget` (milliseconds per frame, see below) and `Active` (a collection is in progress).

### heap:SetGCBudget

`SetGCBudget(milliseconds: number): number`

Sets how long ShadeGC may spend on incremental garbage collection in each runtime each frame (default 1 ms, clamped to 0.05–16 ms) and returns the value it used. A larger budget frees detached instances sooner at the cost of frame time.

### heap:Snapshot and heap:Diff

`Snapshot(): HeapSnapshot`

`Diff(before: HeapSnapshot, after: HeapSnapshot?): HeapSnapshot`

`Snapshot` returns a plain table with `Time`, `LuaMemory`, `ProcessMemory`, `Instances` and `Counts` (the `GetInstanceCounts` table). `Diff` subtracts `before` from `after`, or from a snapshot taken now, and keeps only the classes whose count changed. It is the quickest way to see what a piece of code leaves behind.

```lua
local before = heap:Snapshot()
openShop()
closeShop()
heap:Collect()
task.wait(2)
for class, change in heap:Diff(before).Counts do
	print(class, change)
end
```

Instances that stay alive after their code is done usually have one of two causes:

- A script still holds them in a variable or table.
- They were taken out of the tree with `Parent = nil` instead of `Destroy()`, and a connection on them still refers to them. `Destroy` disconnects every signal of the instance and its descendants and frees their sounds, animation tracks and other runtime state. `Parent = nil` only moves the instance: its connections stay, so a handler that mentions the instance keeps it alive for as long as the runtime runs. See [Destroy](instance.md#destroy).

### ShadeGC

Luau frees an instance only when its garbage collector finds that nothing refers to the instance any more. Luau sees an instance as a small value, so on its own it could take a long time to notice that a dropped 20,000-part model is garbage. ShadeGC makes that prompt. It listens for the moments that can create garbage:

- an instance taken out of the tree (`Parent = nil`) or destroyed, including `ClearAllChildren`,
- `Instance.new` without a parent, and `Clone`,
- reading from [FileStorage](services/FileStorage.md) (indexing a child, `LoadAsync`, `WaitForChild`), which builds a new copy of the saved model each time,
- a script being destroyed, which releases the connections it made,
- a scene switch.

Each event costs a few nanoseconds. When the instances these events left out of the tree add up, every script runtime spends a little time each frame (see `SetGCBudget`) on Luau's incremental collector until it has done two full cycles; big batches (2,000 instances or more) get one full collection instead, at most every 2 seconds. Afterwards ShadeGC forgets the instances that were freed or put back into the tree, and hands freed memory back to the system. Large trees that are still out of the tree and still referenced are checked again after 4, 8, 16, 32 and 64 seconds, in case the script dropped them in the meantime. Nothing costs anything while no events arrive.

ShadeGC never destroys or frees anything itself. It only makes Luau's own collector run sooner, so an instance is freed exactly when nothing can reach it any more: not a variable, a table, an upvalue, a running coroutine, a connection, or engine state. For example:

```lua
local part = Instance.new("Part")
task.wait(10)
part.Parent = workspace -- still there: the variable kept it alive

local copy = game:GetService("FileStorage").Castle
print(#copy:GetDescendants())
copy = nil -- the copy is freed within a few frames
```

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
| `AllocArray<T>`, `AllocRecord`, `AllocRecords`, `AllocBuffer` | [Alloc buffers](alloc.md) and their views. |

```lua
local function onKey(key: EnumKeyCode, target: Instance)
	print(key.Name, target:GetFullName())
end
```
