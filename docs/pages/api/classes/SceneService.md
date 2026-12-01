# SceneService

SceneService lists the project's scenes and switches the client to another scene.

- **Inherits:** [BaseInstance](BaseInstance.md) › [ServiceInstance](ServiceInstance.md) › **SceneService**
- **Service:** get it with `game:GetService("SceneService")`. Services can't be created, reparented, cloned or destroyed.
- **Scope:** Shared: game and server scripts. Each scene tree and the server tree has one.
- **Hidden:** Studio's Explorer doesn't show it.

It exists on the client and on the server, but switching only applies to the client. The standalone server has no scene list.

When the client switches scenes, the current scene's script runtime stops and the new scene loads in the background. Then a fresh runtime starts the new scene's scripts. [MemoryService](MemoryService.md) tables and the network connection carry over.

Also has everything from [ServiceInstance](ServiceInstance.md): the properties, methods and events of ServiceInstance and the classes above it work on SceneService too. They are listed on those pages and not repeated here. SceneService adds no properties or events of its own.

## Methods

| Method | Description |
| --- | --- |
| [GetScenes](#getscenes)`(): { string }` | Returns the names of the project's scenes. |
| [GetCurrentScene](#getcurrentscene)`(): string?` | Returns the name of the scene that is running, or `nil` if there is none. |
| [SwitchSceneAsync](#switchsceneasync)`(scene: string): ()` | *Yields.* Starts switching to `scene`. |
| [SetSceneSwitchGUI](#setsceneswitchgui)`(gui: ScreenGui?): ()` | Sets a [ScreenGui](ScreenGui.md) to show on top of everything while the next switch loads. |
| [GetSceneSwitchGUI](#getsceneswitchgui)`(): ScreenGui?` | Returns the ScreenGui set with `SetSceneSwitchGUI`, or `nil`. |

### GetScenes

```lua
SceneService:GetScenes(): { string }
```

Returns the names of the project's scenes. On the standalone server it returns an empty table.

```lua
local SceneService = game:GetService("SceneService")
for _, name in SceneService:GetScenes() do
	print(name)
end
```

### GetCurrentScene

```lua
SceneService:GetCurrentScene(): string?
```

Returns the name of the scene that is running, or `nil` if there is none.

```lua
local SceneService = game:GetService("SceneService")
print("playing", SceneService:GetCurrentScene())
```

### SwitchSceneAsync

```lua
SceneService:SwitchSceneAsync(scene: string): ()
```

*Yields.*

Starts switching to `scene`. The calling script yields and never resumes, because its runtime is replaced by the new scene's. It raises an error when the scene does not exist or a switch is already in progress. If the new scene fails to load, the error is written to the output.

```lua
local SceneService = game:GetService("SceneService")

workspace.Exit.Touched:BindAction("exit", function()
	SceneService:SwitchSceneAsync("Level2")
end)
```

### SetSceneSwitchGUI

```lua
SceneService:SetSceneSwitchGUI(gui: ScreenGui?): ()
```

Sets a [ScreenGui](ScreenGui.md) to show on top of everything while the next switch loads. It does not need a parent. Any other class raises an error. It is cleared when the switch finishes. Pass `nil` to clear it yourself.

```lua
local SceneService = game:GetService("SceneService")

local loading = Instance.new("ScreenGui")
local label = Instance.new("TextLabel", loading)
label.Size = UDim2.fromScale(1, 1)
label.Text = "Loading..."

SceneService:SetSceneSwitchGUI(loading)
SceneService:SwitchSceneAsync("Level2")
```

### GetSceneSwitchGUI

```lua
SceneService:GetSceneSwitchGUI(): ScreenGui?
```

Returns the ScreenGui set with `SetSceneSwitchGUI`, or `nil`.

```lua
local SceneService = game:GetService("SceneService")
if SceneService:GetSceneSwitchGUI() == nil then
	print("no loading screen set")
end
```

## Example

```lua
local sceneService = game:GetService("SceneService")
```

## See also

- [SceneService guide](../services/SceneService.md)
