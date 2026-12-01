# Exposed fields and behaviours

Two features make scripts easy to tune and reuse, a little like Unity's public fields and components:

- **`script.Expose`** turns a table of settings in a script into fields you edit in Studio's Properties panel.
- **BehaviourScripts** (`.b.luau` files) are scripts you attach to instances. Each instance gets its own run of the script and its own copy of the exposed fields.

## script.Expose

Assign a table literal to `script.Expose`, near the top of a Script, ModuleScript or BehaviourScript:

```lua
script.Expose = {
	WalkSpeed = 16,
	JumpPower = 50,
	Tint = Color3.fromRGB(255, 128, 0),
	Camera = Enum.CameraType.Scriptable,
	Gun = {
		Damage = 25,
		FireRate = 0.1,
		Muzzle = Instance :: Part,
	},
	Goal = Instance,
}

print(script.Expose.Gun.Damage)
```

When you select the script in Studio, Properties shows an **Exposed** section with one editor per field: numbers, strings, booleans, `Vector3`, `Vector2`, `Color3` (`new` or `fromRGB`), `UDim2` (`new`, `fromScale`, `fromOffset`), `Enum` items and nested tables. Editing a field rewrites that value in the script file, keeping the rest of the file (comments included) as it was. Edits are undoable. Values computed in code (like `math.max(1, 2)`) are shown but can only be changed in the file.

A field can also name a local defined earlier in the same scope. Studio shows the local's value and edits the `local` line:

```lua
local list = { 1, 2, 3 }
local speed: number = 16

script.Expose = {
	List = list,
	Speed = speed,
}
```

Arrays get one editor per element (`List/1`, `List/2`, ...) and are typed as `{ number }`. A local that is computed (`local speed = base * 2`) or declared inside another block shows as a computed value.

If the file has a syntax error, the section says **Script failed to compile** with the error, and the script fails to run as usual. Everything else about the script is unchanged: `script.Expose` is just a table the script can read, and other scripts can read it too through `TargetScript.Expose`.

### Instance fields

A field set to the bare `Instance` keyword is an instance slot. In Studio, press its button and click an instance in the Explorer or the viewport. When the script runs, the field holds that instance (or `nil` when nothing is assigned or it can't be found):

```lua
script.Expose = { Door = Instance }
script.Expose.Door.Transparency = 0.5
```

The assignment is saved on the script instance as the instance's path (such as `Workspace.Map.Door`), so renaming or moving the target breaks it. Write `Instance :: Part` (or any class) to type the slot, or `Instance :: any` in `--!strict` files.

| Property | Type | Description |
| --- | --- | --- |
| YieldForInstance | boolean | When true, the script waits to start until every assigned instance exists, like `WaitForChild`, and warns after 5 seconds. When false (the default), missing instances are `nil`. |

### Types

`script.Expose` is typed as `{ [any]: any }`, so any field can be read or written without type errors.

### ExposedChanged

`script.ExposedChanged` fires with a field path whenever an exposed value changes: when any script writes into `script.Expose` (at any depth), when it assigns `script.Expose` again with different values, and when you edit a field in Studio during Play (the running script gets the new value immediately). It fires once per changed value and not at all when the new value equals the old one. Sub-fields are separated by `/`:

```lua
script.ExposedChanged:BindAction("watch", function(path)
	if path == "Gun/Damage" then
		print("damage is now", script.Expose.Gun.Damage)
	end
end)
```

### Editing at runtime

While the game runs, the script itself can change its exposed values, and so can any other script once the script's [DenyExternalEditing](#denyexternalediting) is off (it is on by default). Every write goes through `script.Expose` and fires `ExposedChanged`:

```lua
local gun = game.GameScriptService.Gun
gun.Expose.Gun.Damage = 40
gun.Expose.Gun = { Damage = 40, FireRate = 0.2 }
table.insert(gun.Expose.Targets, workspace.Dummy)
```

`script.Expose` is a proxy for the table the script assigned: reading, writing, `#`, `pairs`, `ipairs`, `for key, value in script.Expose` and the `table` library all work on it, and DataStores, MessagingService and RemoteEvents send its contents. Writes into the original table (a local you assigned to `script.Expose`) change the value without firing the signal, and `rawget`, `rawset`, `for key, value in next, script.Expose` and `table.unpack` see an empty table (use `table.unpack(table.clone(script.Expose.List))`). MemoryService tables work the same way.

Studio's Properties panel keeps showing the values in the file; runtime changes aren't written back.

### DenyExternalEditing

`DenyExternalEditing` (in the script's Expose properties) is on by default, so other code stays out of the script's exposed values. Only the script's own code can read or change `script.Expose`; reading `Expose` from outside raises an error, as do writing, reassigning it, binding a getter or setter, and `:SendUpdate` from outside. Other code goes through the script's `:Get(...)`, `:Set(...)` and `ExposedUpdate` instead. Turn it off to let any script read and change `Expose` directly. Projects saved before it existed load with it on.

```lua
local gun = game.GameScriptService.Gun
print(gun:Get("Damage"))
print(gun.Expose.Damage)
```

The first line works through the bound getter; the second raises an error. A table the script passes out on purpose (for example as a getter's result) stays readable.

For a BehaviourScript, each run counts as its own script: a behaviour can change its own values, but not those of another instance running the same behaviour. Code counts as the script's own when it is written in the script, or when it runs in one of the script's threads (a helper module the script calls). Turning it on for the BehaviourScript applies to every run. An instance with a Behaviour also has its own `DenyExternalEditing`, on by default, for that instance only; changing or clearing its Behaviour turns it back on.

## Getters and setters

A script decides how others read and change it by binding a getter and a setter. Any code can then call `:Get(...)` and `:Set(...)` on the script, or on an instance whose behaviour bound them. Whatever you pass is handed to the bound function unchanged, and its results are returned, so you choose the arguments:

```lua
script.Expose = { Health = 100, Shield = 50 }

script:BindGetter(function(...)
	local name = ...
	return script.Expose[name]
end)

script:BindSetter(function(name, value)
	if name == "Health" then
		script.Expose.Health = math.clamp(value, 0, 100)
	end
end)
```

```lua
local enemy = workspace.Enemy
print(enemy:Get("Health"))
enemy:Set("Health", 250)
```

The bound functions run as the script's own code, so they may change its Expose even when `DenyExternalEditing` is on, and they may yield. `BindGetter(nil)` and `BindSetter(nil)` remove them. Only the script itself can bind them. Calling `:Get` or `:Set` on a script or instance with nothing bound, or on an instance whose behaviour isn't running, raises an error.

### Update notices

`:SendUpdate(...)` fires `ExposedUpdate` with whatever you pass. Use it to tell listeners that something changed, for example from a setter. Like `:Get` and `:Set`, it works on a script and on an instance with a running behaviour, where `instance.ExposedUpdate` is that behaviour's signal. With `DenyExternalEditing` on, only the script's own code can send updates.

```lua
script:BindSetter(function(name, value)
	script.Expose[name] = value
	script:SendUpdate(name, value)
end)
```

```lua
local enemy = workspace.Enemy
enemy.ExposedUpdate:BindAction("healthBar", function(name, value)
	print(name, "is now", value)
end)
enemy:Set("Health", 40)
```

## script.Update

`script.Update` is a signal that fires every frame with the time since the last frame, for as long as the script runs. Its connections are released when the script stops.

```lua
script.Update:BindAction("spin", function(deltaTime)
	workspace.Fan.CFrame *= CFrame.Angles(0, deltaTime * 2, 0)
end)
```

## BehaviourScripts

A BehaviourScript (file suffix `.b.luau`) never runs on its own. Every instance except scripts has these properties (Scripts, ModuleScripts and BehaviourScripts can't have a Behaviour):

| Property | Type | Default | Description |
| --- | --- | --- | --- |
| Behaviour | BehaviourScript? | `nil` | The behaviour to run for this instance. |
| Awake | boolean | `true` | Whether the behaviour runs. Setting it to `false` while the game runs closes the running behaviour: its code stops, `script.Closed` fires, and what it already changed stays. Setting it back to `true` starts a fresh run. Set it to `false` on a template, clone the template, and set the clone's `Awake` to `true` to start it. |
| DenyExternalEditing | boolean | `true` | Only the behaviour's own run can read or change its exposed values; turn it off to allow `instance.Expose` from other scripts. Shown in Studio while the instance has a Behaviour; reset to `true` when the Behaviour changes. |

While an instance is in a running game, has a Behaviour and is Awake, the behaviour runs once for it, as its own script. Inside, `script.Container` is that instance:

```lua
script.Expose = { Speed = 10 }

local part = script.Container
script.Update:BindAction("move", function(deltaTime)
	part.CFrame += part.CFrame.LookVector * script.Expose.Speed * deltaTime
end)

script.Destroying:BindAction("cleanup", function()
	print(part.Name, "stopped")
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

The run stops when the instance is destroyed or leaves the game, when `Awake` becomes false, when `Behaviour` changes or is cleared, or when the BehaviourScript itself is destroyed. Stopping releases everything the run made: its connections, its `Update` connections and its threads, including `task.wait` loops and pending `task.delay` calls. Whatever the run already changed in the game stays as it is. Changing `Behaviour` to another script starts the new one, and setting `Awake` back to true starts a fresh run.

Which event fires depends on why the run stopped:

| Why it stopped | Event |
| --- | --- |
| The instance or the BehaviourScript was destroyed | `script.Destroying` |
| `Awake` became false, `Behaviour` changed or was cleared, or the instance left the game | `script.Closed` (`Destroying` does not fire) |

```lua
script.Closed:BindAction("pause", function()
	print(script.Container.Name, "was put to sleep")
end)
```

Use `instance.Awake = false` to end a behaviour's running code without destroying anything.

Behaviours run in Play and in games, never while editing in Studio (the edit-mode command bar and plugins don't run them).

### Per-instance values

Selecting an instance that has a Behaviour shows a **Behaviour: Name** section in Properties with the behaviour's exposed fields. Values you change there belong to that instance only. The run starts from the behaviour's values with this instance's values on top, so many instances can share one behaviour with different settings. The **↺** button resets a field to the behaviour's value. Clearing or changing the instance's Behaviour clears its values. They are saved with the scene (in the hidden `BehaviourExpose` property) and copied by `Clone`.

When the instance's and the behaviour's `DenyExternalEditing` are off, other scripts read and change its live values with `instance.Expose`. Changes fire that run's `script.ExposedChanged`:

```lua
local enemy = workspace.Enemy
print(enemy.Expose.Speed)
enemy.Expose.Speed = 30
enemy.Expose = { Speed = 30, Damage = 5 }
```

`instance.Expose` is the table of the behaviour running for that instance, or `nil` when none runs; assigning it while nothing runs is an error. Runtime changes don't touch the instance's saved values. (If the instance has no Behaviour, `instance.Expose` finds a child named `Expose` as usual.)

## Destroying a script

Destroying any script (a Script, a ModuleScript, a BehaviourScript or a behaviour's run) stops it completely: its connections are released, its threads stop at their next resume, and its `script.Destroying` handlers run once to clean up.
