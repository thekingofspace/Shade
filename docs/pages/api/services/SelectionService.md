# SelectionService

SelectionService reads and changes what is selected in Studio's Explorer and viewport. It only exists in Studio, in the scene being edited, and is meant for [plugins](../../plugins.md). It is not part of the game and is never saved.

Selections made by a plugin show up in Studio, and selections made in Studio are seen by every plugin.

## Methods

### Get

```lua
SelectionService:Get(): { Instance }
```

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

### SelectionChanged

```lua
SelectionService.SelectionChanged: GameBindableInput<()>
```

Fires when the selection changes, whether Studio or a plugin changed it. Setting the same selection again does not fire it. See [signals](../signals.md).

```lua
local SelectionService = game:GetService("SelectionService")
SelectionService.SelectionChanged:BindAction("inspect", function()
	print(#SelectionService:Get(), "selected")
end)
```
