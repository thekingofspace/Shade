# BaseScript

The abstract base class of [Script](Script.md), [ModuleScript](ModuleScript.md) and [BehaviourScript](BehaviourScript.md): every kind of instance that holds Luau code.

- **Inherits:** [BaseInstance](BaseInstance.md) › **BaseScript**
- **Inherited by:** [BehaviourScript](BehaviourScript.md), [ModuleScript](ModuleScript.md), [Script](Script.md), [ServerScript](ServerScript.md), [SpawnableScript](SpawnableScript.md)
- **Abstract:** it can't be created. It describes what the classes that inherit it share.

Every script gets its own global environment on top of the shared, read-only globals; `_G` is `nil` (use [MemoryService](MemoryService.md) for shared tables). See [globals](../globals.md).

Also has everything from [BaseInstance](BaseInstance.md): the properties, methods and events of BaseInstance and the classes above it work on BaseScript too. They are listed on those pages and not repeated here.

## The script global

Inside running code, the [`script` global](../globals.md#script) is the BaseScript whose code is running, so code can reach things relative to itself: `script.Parent`, `require(script.Parent.Config)`, `script:GetAttribute("Speed")`. What it is depends on where the code runs:

| Code running in | `script` is |
| --- | --- |
| A [Script](Script.md) | That Script |
| A [ModuleScript](ModuleScript.md), when it is required | That ModuleScript, not the script that required it |
| A behaviour run | The running copy of the [BehaviourScript](BehaviourScript.md); the instance it runs for is `script.Container` |
| A Studio plugin | The plugin's script |
| `loadstring` code, the Studio command bar, SubscribeAsync workers | `nil` |

Besides the usual instance members, `script` has members that only make sense from inside the running code: `Expose`, `ExposedChanged`, `ExposedUpdate`, `Update`, `Container`, `Closed`, `BindGetter` and `BindSetter`. They are listed below, except `Expose` and `ExposedUpdate`, which are on [BaseInstance](BaseInstance.md) because every instance has them for its behaviour. `DenyExternalEditing` (on by default) keeps other code from reading or changing a script's exposed values. See [Exposed fields and behaviours](../behaviours.md).

Destroying a script stops its code: its threads aren't resumed again and the connections it made are released, after its `Destroying` handlers run.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| YieldForInstance | `boolean` | `false` | When true, the script waits to start until every instance assigned to a bare `Instance` field of its `Expose` exists, like `WaitForChild`, and warns after 5 seconds. When false, missing instances are `nil`. See [Instance fields](../behaviours.md#instance-fields). |
| ExposeInstances | `string` | `""` | The instances assigned to the script's `Instance` fields in Studio, stored as JSON that maps each field path to an instance path. Studio writes it when you pick an instance for a field. *Hidden from Studio's Properties panel.* |
| SourcePath | `string` | `""` | Path of the source file, relative to the project root, with `/` separators. Backslashes are turned into `/`. Studio sets it; you rarely set it yourself. A script with an empty SourcePath fails to run with "has no SourcePath". |
| Container | [Instance](BaseInstance.md)`?` | — | For a behaviour's run, the instance it runs for: the instance whose `Behaviour` is this BehaviourScript. It is `nil` for ordinary scripts. *Luau only: not an instance property, so it isn't saved, shown in Properties or reported by `Changed`.* |

## Methods

| Method | Description |
| --- | --- |
| [BindGetter](#bindgetter)`(getter: ((...any) -> ...any)?): ()` | Binds the function that `:Get(...)` calls on this script, or on the instance whose behaviour this run belongs to. |
| [BindSetter](#bindsetter)`(setter: ((...any) -> ...any)?): ()` | Binds the function that `:Set(...)` calls, the same way as `BindGetter`. |

### BindGetter

```lua
BaseScript:BindGetter(getter: ((...any) -> ...any)?): ()
```

Binds the function that `:Get(...)` calls on this script, or on the instance whose behaviour this run belongs to. The arguments of `:Get` are passed unchanged and its results returned. The function runs as the script's own code, so it may change `script.Expose` even when `DenyExternalEditing` is on, and it may yield. `BindGetter(nil)` removes it. Only the script itself can bind it.

```lua
script.Expose = { Health = 100, Shield = 50 }

script:BindGetter(function(name)
	return script.Expose[name]
end)
```

### BindSetter

```lua
BaseScript:BindSetter(setter: ((...any) -> ...any)?): ()
```

Binds the function that `:Set(...)` calls, the same way as `BindGetter`. `BindSetter(nil)` removes it. Calling `:Set` with nothing bound raises an error.

```lua
script:BindSetter(function(name, value)
	if name == "Health" then
		script.Expose.Health = math.clamp(value, 0, 100)
		script:SendUpdate(name, script.Expose.Health)
	end
end)
```

## Events

| Event | Handler receives | Description |
| --- | --- | --- |
| [Update](#update) | `deltaTime: number` | Fires every frame, after Heartbeat, with the time since the last frame, for as long as the script runs. |
| [Closed](#closed) | nothing | Fires when a behaviour's run stops without anything being destroyed: `Awake` became false, `Behaviour` changed or was cleared, or the instance left the game. |
| [ExposedChanged](#exposedchanged) | `path: string` | Fires with a field path whenever an exposed value changes: when any script writes into `script.Expose` (at any depth), when it assigns `script.Expose` again with different values, and when you edit a field in Studio during Play. |

### Update

```lua
BaseScript.Update: GameBindableInput<number>
```

The handler receives `deltaTime: number`.

Fires every frame, after Heartbeat, with the time since the last frame, for as long as the script runs. Its connections are released when the script stops.

```lua
script.Update:BindAction("spin", function(deltaTime)
	workspace.Fan.CFrame *= CFrame.Angles(0, deltaTime * 2, 0)
end)
```

### Closed

```lua
BaseScript.Closed: GameBindableInput<()>
```

The handler receives no arguments.

Fires when a behaviour's run stops without anything being destroyed: `Awake` became false, `Behaviour` changed or was cleared, or the instance left the game. `Destroying` fires instead when the instance or the BehaviourScript is destroyed.

### ExposedChanged

```lua
BaseScript.ExposedChanged: GameBindableInput<string>
```

The handler receives `path: string`.

Fires with a field path whenever an exposed value changes: when any script writes into `script.Expose` (at any depth), when it assigns `script.Expose` again with different values, and when you edit a field in Studio during Play. It fires once per changed value and not at all when the new value equals the old one. Sub-fields are separated by `/`.

```lua
script.ExposedChanged:BindAction("watch", function(path)
	if path == "Gun/Damage" then
		print("damage is now", script.Expose.Gun.Damage)
	end
end)
```

## Source files

Studio keeps each script's file in a place that mirrors the instance tree, and moves the files when you save. Renaming a script, or a folder that holds scripts, renames the files right away. Deleting a script moves its file to the project's trash, and undo brings it back.

| Script inside | File |
| --- | --- |
| GameScriptService | `scripts/<Scene>/<path>/Name.luau` |
| GameModuleService | `scripts/Shared/<path>/Name.luau` |
| ServerScriptService | `scripts/Server/<path>/Name.luau` |
| Another service, such as Workspace | `scripts/<Scene>/<Service>/<path>/Name.luau` |

`<path>` is the names of the instances between the service and the script. A script that has scripts inside it uses `Name/init.luau`. When two scripts would get the same file, the second gets a number, such as `Main2.luau`.

A service or [SyncFolder](SyncFolder.md) with a `DefaultPath` stores its scripts under that folder instead, as `Name.script.luau` for a Script, `Name.luau` for a ModuleScript and `Name.b.luau` for a BehaviourScript, with `init.script.luau` or `init.luau` for scripts that have children.

Compiled games ship the scripts as Luau bytecode inside the game's encrypted data pack.

## Example

```lua
script.Expose = { Speed = 4 }

local part = workspace:WaitForChild("Spinner")
script.Update:BindAction("spin", function(deltaTime)
	part.CFrame *= CFrame.Angles(0, deltaTime * script.Expose.Speed, 0)
end)

script.ExposedChanged:BindAction("speed", function(path)
	print(path, "changed to", script.Expose.Speed)
end)
```

## See also

- [Scripts › BaseScript](../scripts.md#basescript)
