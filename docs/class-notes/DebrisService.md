DebrisService cleans things up for you, either after a delay or all at once from a collection.

It exists on the client and on the server.

It accepts three kinds of items:

- An Instance, which is destroyed. Instances that are already destroyed are skipped.
- A [GameBinding](../signals.md#gamebinding) (returned by `BindAction` or `Once`), which is destroyed.
- A thread, which is closed through the scheduler.

Anything else raises an error. If cleaning up an item fails, a warning is written to the output.

## Methods

### Decay

Cleans up the item after `seconds`. Negative or non-finite times count as 0. It returns at once.

```lua
local DebrisService = game:GetService("DebrisService")

local spark = Instance.new("Part", workspace)
spark.Size = Vector3.new(0.5, 0.5, 0.5)
DebrisService:Decay(spark, 2)
```

### NewCollection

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
