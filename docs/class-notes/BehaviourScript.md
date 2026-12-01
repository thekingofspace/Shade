A script you attach to instances: every instance whose `Behaviour` points at it gets its own run of the code and its own copy of the exposed fields.

A BehaviourScript (file suffix `.b.luau`) never runs on its own. While an instance is in a running game, has this script as its `Behaviour` and is `Awake`, the behaviour runs once for it, as its own script. Inside, `script.Container` is that instance. Scripts, ModuleScripts and BehaviourScripts can't have a Behaviour themselves.

The run stops when the instance is destroyed or leaves the game, when `Awake` becomes false, when `Behaviour` changes or is cleared, or when the BehaviourScript itself is destroyed. Stopping releases its connections, its `Update` connections and its threads. `script.Destroying` fires when something was destroyed; otherwise `script.Closed` fires.

Values changed in the **Behaviour** section of Studio's Properties panel belong to that instance only and are saved in its `BehaviourExpose`. Behaviours run in Play and in games, never while editing in Studio.

## Example

```lua
script.Expose = { Speed = 10 }

local part = script.Container
script.Update:BindAction("move", function(deltaTime)
	part.CFrame += part.CFrame.LookVector * script.Expose.Speed * deltaTime
end)

script.Closed:BindAction("pause", function()
	print(part.Name, "was put to sleep")
end)
```

```lua
local template = workspace.EnemyTemplate
template.Awake = false
template.Behaviour = game.GameScriptService.EnemyBrain

for index = 1, 5 do
	local enemy = template:Clone()
	enemy.Parent = workspace
	enemy.Awake = true
end
```

## See also

- [Exposed fields and behaviours › BehaviourScripts](../behaviours.md#behaviourscripts)
