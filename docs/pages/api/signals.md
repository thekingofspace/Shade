# Signals

Engine events are `GameBindableInput` objects. You attach a handler to an event with `BindAction` and an id of your choice, and get back a `GameBinding` that you can destroy later.

```lua
local runService = game:GetService("RunService")
local part = workspace.Spinner

runService.Heartbeat:BindAction("spin", function(delta)
	part.CFrame *= CFrame.Angles(0, delta, 0)
end)
```

## Where signals come from

Every signal belongs to an engine object. There is no constructor for new signals.

- Every instance has `Changed`, `ChildAdded`, `ChildRemoved`, `Destroying` and `AttributeChanged`, plus `GetPropertyChangedSignal(name)` and `GetAttributeChangedSignal(name)`. See [Instance](instance.md).
- Classes and services add their own, such as `BasePart.Touched`, `RunService.Heartbeat` and `UserInputService.InputBegan`. See [Services](services.md).
- Other engine objects have them too, such as `AnimationTrack.Ended`, `Tween.Completed`, `NetworkStream.OnData` and `PluginButton.Click`.

Reading a signal property twice gives two values that compare equal with `==`. `tostring(signal)` gives `"GameBindableInput <Name>"`.

## How handlers run

Handlers never run inline. When a signal fires, each handler is put on the scheduler's deferred queue and later runs in a new coroutine.

- A signal fired from Luau runs its handlers after the code that fired it yields or finishes, in the same frame.
- A signal fired by the engine runs its handlers at the next scheduler step at the latest.
- Handlers run in the order they were bound. Binding an id again moves that handler to the end.
- A handler can yield, for example with `task.wait`. That does not hold up other handlers.
- An error in a handler is written to Output with a traceback. Other handlers still run.

```lua
part.Touched:BindAction("log", function(other)
	print("touched by", other.Name)
end)

part.Touched:Fire(workspace.Baseplate)
print("this prints before the handler")
```

## GameBindableInput

`GameBindableInput<T...>` is the signal type. `T...` are the values a fire passes to handlers. For example, `UserInputService.InputBegan` is a `GameBindableInput<InputObject, boolean>`.

### signal.Name

`signal.Name: string`

The signal's name, such as `"Changed"` or `"Heartbeat"`.

### signal:BindAction

`signal:BindAction(id: string, callback: (T...) -> ()): GameBinding`

Binds `callback` under `id` and returns the binding. Ids are per signal. Binding an id that is already bound on this signal replaces the old handler.

```lua
local input = game:GetService("UserInputService")

input.InputBegan:BindAction("jump", function(object, processed)
	if not processed and object.KeyCode == Enum.KeyCode.Space then
		print("jump")
	end
end)
```

### signal:Once

`signal:Once(id: string, callback: (T...) -> ()): GameBinding`

Same as `BindAction`, but the binding is removed when the signal next fires, before the handler runs. The handler runs only once.

```lua
part.Touched:Once("first", function(other)
	print("first touch:", other.Name)
end)
```

### signal:UnbindAction

`signal:UnbindAction(id: string): boolean`

Removes the binding with this id. Returns `true` if one was removed and `false` if the id was not bound.

```lua
runService.Heartbeat:UnbindAction("spin")
```

### signal:FindBinding

`signal:FindBinding(id: string): GameBinding?`

Returns the binding with this id, or `nil` if there is none.

```lua
local binding = runService.Heartbeat:FindBinding("spin")
if binding then
	binding:Destroy()
end
```

### signal:Fire

`signal:Fire(...: T...)`

Fires the signal. Every handler receives the values you pass, unchanged. This works on engine signals too, which is useful for testing handlers without the real event.

```lua
workspace.Door.Changed:Fire("Position")
```

### signal:Wait

`signal:Wait(): T...`

Yields the calling coroutine until the signal next fires, then returns the values of that fire. There is no timeout. It errors with `attempt to yield from a non-yieldable context` where yielding is not allowed.

```lua
local track = workspace.Rig.AnimationController.Animator:LoadAnimation(workspace.Rig.Wave)
track:Play()
track.Ended:Wait()
print("animation finished")
```

### signal:WaitNext

`signal:WaitNext(): T...`

The same as `Wait`.

```lua
local delta = runService.Heartbeat:WaitNext()
```

Any other member name errors with `<Name> is not a valid member of GameBindableInput`.

## GameBinding

The handle `BindAction` and `Once` return. `tostring(binding)` gives `"GameBinding"`.

### binding:Destroy

`binding:Destroy()`

Removes the handler from its signal. Destroying a binding that is already gone does nothing.

```lua
local binding = part.Touched:BindAction("damage", function(other)
	print("hit", other.Name)
end)

task.wait(10)
binding:Destroy()
```

### binding:Fire

`binding:Fire(...: any)`

Runs only this binding's handler with the values you pass, queued the same way as a normal fire. Other handlers on the signal do not run. Firing a `Once` binding uses it up.

```lua
local binding = runService.Heartbeat:BindAction("step", function(delta)
	print("step", delta)
end)
binding:Fire(0)
```

## Cleanup

Bindings are released automatically in two cases:

- When a script is destroyed, every binding whose handler was created by that script is destroyed too. The owner is the script whose code defined the handler function, so a handler written inside a `ModuleScript` belongs to that module. Handlers from code with no script, such as [loadstring](globals.md#loadstring) chunks or the Studio command bar, are not tracked.
- When an instance is destroyed, its `Destroying` handlers are queued and then every handler on that instance's own signals is removed.

To remove a binding after a delay, or together with other objects, pass it to [DebrisService](services/DebrisService.md):

```lua
local debris = game:GetService("DebrisService")
local binding = part.Touched:BindAction("pickup", function(other)
	print("picked up by", other.Name)
end)
debris:Decay(binding, 30)
```
