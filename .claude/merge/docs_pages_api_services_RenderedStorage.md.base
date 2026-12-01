# RenderedStorage

RenderedStorage holds parts that are ready to draw but hidden. It exists in scene trees and runs on the client.

Parts inside RenderedStorage get their meshes and materials prepared like parts in Workspace, but they are not shown. Moving them into Workspace shows them without a loading delay. Parts in other services are not prepared at all.

RenderedStorage has no properties, methods or events of its own. It has the members of every [instance](../instance.md).

```lua
local RenderedStorage = game:GetService("RenderedStorage")

local door = RenderedStorage:FindFirstChild("Door")
if door then
	door.Parent = workspace
end
```
