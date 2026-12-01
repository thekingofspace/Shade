# SelectionService

SelectionService reads and changes what is selected in Studio's Explorer and viewport.

- **Inherits:** [BaseInstance](BaseInstance.md) › [ServiceInstance](ServiceInstance.md) › **SelectionService**
- **Service:** get it with `game:GetService("SelectionService")`. Services can't be created, reparented, cloned or destroyed.
- **Scope:** Studio: Studio plugins only. It exists in Studio's edit tree and is never saved or shipped in a game.
- **Hidden:** Studio's Explorer doesn't show it.

It only exists in Studio, in the scene being edited, and is meant for [plugins](../../plugins.md). It is not part of the game and is never saved.

Selections made by a plugin show up in Studio, and selections made in Studio are seen by every plugin.

Also has everything from [ServiceInstance](ServiceInstance.md): the properties, methods and events of ServiceInstance and the classes above it work on SelectionService too. They are listed on those pages and not repeated here. SelectionService adds no properties of its own.

## Methods

| Method | Description |
| --- | --- |
| [Get](#get)`(): { Instance }` | *Overrides the method from [BaseInstance](BaseInstance.md).* Returns the selected instances. |
| [Set](#set)`(instances: { Instance }): ()` | *Overrides the method from [BaseInstance](BaseInstance.md).* Replaces the selection with `instances`. |
| [Add](#add)`(instances: { Instance }): ()` | Adds instances to the selection. |
| [Remove](#remove)`(instances: { Instance }): ()` | Removes instances from the selection. |
| [Clear](#clear)`(): ()` | Deselects everything. |

### Get

```lua
SelectionService:Get(): { Instance }
```

*Overrides the method from [BaseInstance](BaseInstance.md).*

Returns the selected instances. Destroyed instances are left out.

```lua
local SelectionService = game:GetService("SelectionService")
for _, instance in SelectionService:Get() do
	print(instance:GetFullName())
end
```

### Set

```lua
SelectionService:Set(instances: { Instance }): ()
```

*Overrides the method from [BaseInstance](BaseInstance.md).*

Replaces the selection with `instances`.

```lua
local SelectionService = game:GetService("SelectionService")
SelectionService:Set({ workspace.Baseplate })
```

### Add

```lua
SelectionService:Add(instances: { Instance }): ()
```

Adds instances to the selection. Instances already selected are not added twice.

```lua
local SelectionService = game:GetService("SelectionService")
local parts = {}
for _, child in workspace:GetChildren() do
	if child:IsA("BasePart") then
		table.insert(parts, child)
	end
end
SelectionService:Add(parts)
```

### Remove

```lua
SelectionService:Remove(instances: { Instance }): ()
```

Removes instances from the selection.

```lua
local SelectionService = game:GetService("SelectionService")
SelectionService:Remove({ workspace.Baseplate })
```

### Clear

```lua
SelectionService:Clear(): ()
```

Deselects everything.

```lua
local SelectionService = game:GetService("SelectionService")
SelectionService:Clear()
```

## Events

| Event | Handler receives | Description |
| --- | --- | --- |
| [SelectionChanged](#selectionchanged) | nothing | Fires when the selection changes, whether Studio or a plugin changed it. |

### SelectionChanged

```lua
SelectionService.SelectionChanged: GameBindableInput<()>
```

The handler receives no arguments.

Fires when the selection changes, whether Studio or a plugin changed it. Setting the same selection again does not fire it. See [signals](../signals.md).

```lua
local SelectionService = game:GetService("SelectionService")
SelectionService.SelectionChanged:BindAction("inspect", function()
	print(#SelectionService:Get(), "selected")
end)
```

## Example

```lua
local selectionService = game:GetService("SelectionService")
```

## See also

- [SelectionService guide](../services/SelectionService.md)
- [Studio plugins › SelectionService](../../plugins.md#selectionservice)
