# MemoryService

MemoryService keeps named tables in memory that outlive scene switches.

- **Inherits:** [BaseInstance](BaseInstance.md) › [ServiceInstance](ServiceInstance.md) › **MemoryService**
- **Service:** get it with `game:GetService("MemoryService")`. Services can't be created, reparented, cloned or destroyed.
- **Scope:** Shared: game and server scripts. Each scene tree and the server tree has one.
- **Hidden:** Studio's Explorer doesn't show it.

It replaces `_G`, which is `nil` in Shade. It exists on the client and on the server, and each side has its own tables.

Tables last until the game closes. They are not written to disk; use [DataStoreService](DataStoreService.md) for that. In Studio, every Play session starts with empty tables.

Also has everything from [ServiceInstance](ServiceInstance.md): the properties, methods and events of ServiceInstance and the classes above it work on MemoryService too. They are listed on those pages and not repeated here. MemoryService adds no properties or events of its own.

## Methods

| Method | Description |
| --- | --- |
| [GetTable](#gettable)`(name: string): { [any]: any }` | Returns the memory table with this name, creating an empty one if it does not exist. |
| [HasTable](#hastable)`(name: string): boolean` | Returns whether a table with this name exists. |
| [GetTableNames](#gettablenames)`(): { string }` | Returns the names of all tables, sorted. |
| [SetTable](#settable)`(name: string, contents: { [any]: any }): { [any]: any }` | Replaces the table's contents with a copy of `contents`, creating the table if needed. |
| [ClearTable](#cleartable)`(name: string): ()` | Removes every entry from the table. |
| [RemoveTable](#removetable)`(name: string): boolean` | Deletes the table. |
| [CloneTable](#clonetable)`(name: string): { [any]: any }?` | Returns a plain deep copy of the table, or `nil` if it does not exist. |
| [GetCount](#getcount)`(name: string): number` | Returns the number of keys in the table, counting both array and named entries. |
| [Increment](#increment)`(name: string, key: string \| number, delta: number?): number` | Adds `delta` (default 1) to the number at `key` and returns the new value. |
| [Update](#update)`(name: string, key: string \| number, transform: (any) -> any): any` | Calls `transform` with a copy of the current value at `key`, stores what it returns, and returns the stored value. |
| [IsStorable](#isstorable)`(value: any): (boolean, string?)` | Returns true if the value can be stored. |
| [GetMemoryUsage](#getmemoryusage)`(name: string?): number` | Returns a rough size estimate, in bytes, of one table, or of all tables when `name` is omitted. |
| [KeepSAR](#keepsar)`(sar: SarFolder): ()` | Keeps a mod loaded with [SarService](SarService.md) for every later scene. |
| [ReleaseSAR](#releasesar)`(sar: SarFolder): boolean` | Stops keeping a mod and returns whether it was kept. |
| [IsSARKept](#issarkept)`(sar: SarFolder): boolean` | Returns whether `KeepSAR` keeps this mod. |
| [GetKeptSARs](#getkeptsars)`(): { SarFolder }` | Returns the kept mods loaded in this scene. |

### GetTable

```lua
MemoryService:GetTable(name: string): { [any]: any }
```

Returns the memory table with this name, creating an empty one if it does not exist. Names must be non-empty strings.

```lua
local MemoryService = game:GetService("MemoryService")
local settings = MemoryService:GetTable("Settings")
settings.Volume = 0.8
```

### HasTable

```lua
MemoryService:HasTable(name: string): boolean
```

Returns whether a table with this name exists.

```lua
local MemoryService = game:GetService("MemoryService")
if not MemoryService:HasTable("Progress") then
	print("first run")
end
```

### GetTableNames

```lua
MemoryService:GetTableNames(): { string }
```

Returns the names of all tables, sorted.

```lua
local MemoryService = game:GetService("MemoryService")
for _, name in MemoryService:GetTableNames() do
	print(name)
end
```

### SetTable

```lua
MemoryService:SetTable(name: string, contents: { [any]: any }): { [any]: any }
```

Replaces the table's contents with a copy of `contents`, creating the table if needed. Returns the memory table.

```lua
local MemoryService = game:GetService("MemoryService")
local score = MemoryService:SetTable("Score", { Red = 0, Blue = 0 })
score.Red += 1
```

### ClearTable

```lua
MemoryService:ClearTable(name: string): ()
```

Removes every entry from the table. The table itself stays, and references to it keep working.

```lua
local MemoryService = game:GetService("MemoryService")
MemoryService:ClearTable("Score")
```

### RemoveTable

```lua
MemoryService:RemoveTable(name: string): boolean
```

Deletes the table. Returns true if it existed. Old references to it become empty and raise an error on write.

```lua
local MemoryService = game:GetService("MemoryService")
MemoryService:RemoveTable("Tutorial")
```

### CloneTable

```lua
MemoryService:CloneTable(name: string): { [any]: any }?
```

Returns a plain deep copy of the table, or `nil` if it does not exist. The copy is a normal table and is not checked on write.

```lua
local MemoryService = game:GetService("MemoryService")
local snapshot = MemoryService:CloneTable("Progress")
if snapshot then
	print(snapshot.Level)
end
```

### GetCount

```lua
MemoryService:GetCount(name: string): number
```

Returns the number of keys in the table, counting both array and named entries. Returns 0 if the table does not exist.

```lua
local MemoryService = game:GetService("MemoryService")
print(MemoryService:GetCount("Inventory"), "items")
```

### Increment

```lua
MemoryService:Increment(name: string, key: string | number, delta: number?): number
```

Adds `delta` (default 1) to the number at `key` and returns the new value. A missing value counts as 0. It raises an error when the current value is not a number.

```lua
local MemoryService = game:GetService("MemoryService")
local deaths = MemoryService:Increment("Stats", "Deaths")
print("deaths so far:", deaths)
```

### Update

```lua
MemoryService:Update(name: string, key: string | number, transform: (any) -> any): any
```

Calls `transform` with a copy of the current value at `key`, stores what it returns, and returns the stored value. Returning `nil` removes the key.

```lua
local MemoryService = game:GetService("MemoryService")
MemoryService:Update("Stats", "Best", function(best)
	return math.max(best or 0, 120)
end)
```

### IsStorable

```lua
MemoryService:IsStorable(value: any): (boolean, string?)
```

Returns true if the value can be stored. Otherwise returns false and a message that says why.

```lua
local MemoryService = game:GetService("MemoryService")
local ok, reason = MemoryService:IsStorable({ part = workspace })
if not ok then
	warn(reason)
end
```

### GetMemoryUsage

```lua
MemoryService:GetMemoryUsage(name: string?): number
```

Returns a rough size estimate, in bytes, of one table, or of all tables when `name` is omitted. Returns 0 for a table that does not exist.

```lua
local MemoryService = game:GetService("MemoryService")
print(MemoryService:GetMemoryUsage(), "bytes in memory tables")
```

### KeepSAR

```lua
MemoryService:KeepSAR(sar: SarFolder): ()
```

Keeps a mod loaded with [SarService](SarService.md) for every later scene. When the next scene starts, a fresh copy of the mod is placed in its SarService and the mod's entry point runs again, after the scene's own scripts start. Only the archive is kept: changes to the mod's instances and its scripts' variables are not, so keep state in memory tables. Keeping a mod twice is the same as once. It raises an error for anything that isn't a loaded SarFolder, and on the server, which never switches scenes. See [Mods](../../mods.md#keeping-a-mod-across-scenes).

```lua
local MemoryService = game:GetService("MemoryService")
local SarService = game:GetService("SarService")

MemoryService:KeepSAR(SarService:LoadAsync("mods/Lanterns.sar"))
```

### ReleaseSAR

```lua
MemoryService:ReleaseSAR(sar: SarFolder): boolean
```

Stops keeping a mod and returns whether it was kept. The mod stays loaded until the scene ends; use `SarService:Unload` to remove it now.

### IsSARKept

```lua
MemoryService:IsSARKept(sar: SarFolder): boolean
```

Returns whether `KeepSAR` keeps this mod.

### GetKeptSARs

```lua
MemoryService:GetKeptSARs(): { SarFolder }
```

Returns the kept mods loaded in this scene.

## What can be stored

Values must be booleans, numbers, strings, or tables of those. Keys must be strings or numbers (not NaN). Tables with a metatable and tables that contain themselves are rejected. Anything else (instances, functions, vectors) raises an error.

When you assign a table, a copy is stored. Changing your original afterwards does not change the stored copy.

## Working with memory tables

`GetTable` returns a memory table. Read and write its fields like a normal table. Every write is checked and copied.

```lua
local MemoryService = game:GetService("MemoryService")

local progress = MemoryService:GetTable("Progress")
progress.Level = 3
progress.Unlocked = { "Forest", "Cave" }

print(progress.Level, #progress.Unlocked)
```

`pairs`, `ipairs`, `next`, generic `for` loops, `#` and the `table` functions (`insert`, `remove`, `clear`, `sort`, `concat`, `find`, `unpack`, `clone`) work on memory tables. `table.clone` returns a plain copy.

```lua
local MemoryService = game:GetService("MemoryService")
local inventory = MemoryService:GetTable("Inventory")

table.insert(inventory, "Sword")
for index, item in inventory do
	print(index, item)
end
```

## Example

```lua
local memoryService = game:GetService("MemoryService")
```

## See also

- [MemoryService guide](../services/MemoryService.md)
