# DebrisService

DebrisService cleans things up for you, either after a delay or all at once from a collection.

- **Inherits:** [BaseInstance](BaseInstance.md) › [ServiceInstance](ServiceInstance.md) › **DebrisService**
- **Service:** get it with `game:GetService("DebrisService")`. Services can't be created, reparented, cloned or destroyed.
- **Scope:** Shared: game and server scripts. Each scene tree and the server tree has one.
- **Hidden:** Studio's Explorer doesn't show it.

It exists on the client and on the server.

It accepts three kinds of items:

- An Instance, which is destroyed. Instances that are already destroyed are skipped.
- A [GameBinding](../signals.md#gamebinding) (returned by `BindAction` or `Once`), which is destroyed.
- A thread, which is closed through the scheduler.

Anything else raises an error. If cleaning up an item fails, a warning is written to the output.

Also has everything from [ServiceInstance](ServiceInstance.md): the properties, methods and events of ServiceInstance and the classes above it work on DebrisService too. They are listed on those pages and not repeated here. DebrisService adds no properties or events of its own.

## Methods

| Method | Description |
| --- | --- |
| [NewCollection](#newcollection)`(items: { DebrisItem }?): DebrisCollection` | Creates a [DebrisCollection](../services/DebrisService.md#debriscollection), optionally filled with `items`. |
| [Decay](#decay)`(item: DebrisItem, seconds: number): ()` | Cleans up the item after `seconds`. |

### NewCollection

```lua
DebrisService:NewCollection(items: { DebrisItem }?): DebrisCollection
```

Creates a [DebrisCollection](../services/DebrisService.md#debriscollection), optionally filled with `items`. Duplicates are added once.

```lua
local DebrisService = game:GetService("DebrisService")
local RunService = game:GetService("RunService")

local round = DebrisService:NewCollection()
round:Add(RunService.Heartbeat:BindAction("roundTimer", function() end))
round:Add(Instance.new("Part", workspace))
round:Add(task.delay(30, print, "round over"))

round:Collect()
```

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

## Example

```lua
local debrisService = game:GetService("DebrisService")
```

## See also

- [DebrisService guide](../services/DebrisService.md)
