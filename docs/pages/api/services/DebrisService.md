# DebrisService

DebrisService cleans things up for you, either after a delay or all at once from a collection. It exists on the client and on the server.

It accepts three kinds of items:

- An Instance, which is destroyed. Instances that are already destroyed are skipped.
- A [GameBinding](../signals.md#gamebinding) (returned by `BindAction` or `Once`), which is destroyed.
- A thread, which is closed through the scheduler.

Anything else raises an error. If cleaning up an item fails, a warning is written to the output.

## Methods

### Decay

```lua
DebrisService:Decay(item: DebrisItem, seconds: number): ()
```

Cleans up the item after `seconds`. Negative or non-finite times count as 0. It returns at once.

```lua
local DebrisService = game:GetService("DebrisService")

local spark = Instance.new("Part", workspace)
spark.Size = Vector3.new(0.5, 0.5, 0.5)
DebrisService:Decay(spark, 2)
```

### NewCollection

```lua
DebrisService:NewCollection(items: { DebrisItem }?): DebrisCollection
```

Creates a [DebrisCollection](#debriscollection), optionally filled with `items`. Duplicates are added once.

```lua
local DebrisService = game:GetService("DebrisService")
local RunService = game:GetService("RunService")

local round = DebrisService:NewCollection()
round:Add(RunService.Heartbeat:BindAction("roundTimer", function() end))
round:Add(Instance.new("Part", workspace))
round:Add(task.delay(30, print, "round over"))

round:Collect()
```

## DebrisCollection

A group of items to clean up together. `#collection` returns how many items it holds.

### Add

```lua
DebrisCollection:Add<T>(item: T): T
```

Adds an item and returns it, so you can create and add in one line. The item must be an Instance, a GameBinding or a thread. Adding the same item twice keeps one copy.

```lua
local DebrisService = game:GetService("DebrisService")
local trash = DebrisService:NewCollection()
local marker = trash:Add(Instance.new("Part", workspace))
marker.Anchored = true
```

### Remove

```lua
DebrisCollection:Remove(item: DebrisItem): boolean
```

Takes an item out of the collection without cleaning it up. Returns true if it was there.

```lua
local DebrisService = game:GetService("DebrisService")
local trash = DebrisService:NewCollection()
local keep = trash:Add(Instance.new("Part", workspace))
trash:Remove(keep)
trash:Collect()
```

### Collect

```lua
DebrisCollection:Collect(): ()
```

Cleans up every item and empties the collection. The collection can be reused afterwards.

```lua
local DebrisService = game:GetService("DebrisService")
local effects = DebrisService:NewCollection()
for i = 1, 5 do
	effects:Add(Instance.new("Part", workspace))
end
print(#effects)
effects:Collect()
```
