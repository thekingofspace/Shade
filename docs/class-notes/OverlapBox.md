A [Model](Model.md) that stacks layers of a world in the same space and decides, point by point, which layer shows.

An OverlapBox holds [LayerInstance](LayerInstance.md) children. `Layer1`, the base layer, shows everywhere except where a cut-out layer covers it. Every other layer is a cut-out: its parts show only inside its region (a box, sphere or cylinder), and the base is cut away there. Use it to reveal a ruined version of a building inside a moving sphere, show the inside of a wall through a window, or open a hole in a floor.

`Instance.new("OverlapBox")`, Studio's Insert menu and IPC create give the box two layers: `Layer1` (the base) and `Layer2` (a cut-out). Put parts, models and folders inside a layer; everything below it belongs to that layer. A part follows only its nearest LayerInstance ancestor, so OverlapBoxes inside other OverlapBoxes don't combine.

The clip applies to drawing (every part kind, MeshParts, unions, Texture and Shadable overlays, shadows, [Highlight](Highlight.md), [NaniteGroup](NaniteGroup.md) members, [EffectMedium](EffectMedium.md) volumes and [FogVolumes](FogVolume.md)), to `workspace:Raycast`, `BulkRaycastAsync`, mouse hits, clicks and Studio picking, and, with `ClipCollisions`, to physics contacts. Area queries (`GetPartBoundsInBox`, `GetPartBoundsInRadius`, `GetPartsInPart`) are not clipped: they return parts by their full shape. See [Overlap boxes](../../overlap-boxes.md) for a walkthrough.

At most 64 enabled OverlapBoxes and 64 cut-out layers are active at once. Extra cut-out layers are hidden and a warning is logged.

## Properties

### Enabled

`false` stops the box from clipping: every layer's parts draw, collide and are hit by raycasts everywhere, as if they weren't in an OverlapBox. `GetLayerAt` then always returns the base layer.

### ClipCollisions

`true` (the default) drops contact points that fall where a part's layer is hidden, so a ball rolls on a cut-out's floor inside its region and falls through where the floor is cut away. `Touched` and `TouchEnded` follow the same clipped contacts. `false` makes every layer collide and touch by its full shapes. The check runs per contact point against the region's hard boundary; edge shaders and `EdgeFeather` don't change it.

## Methods

### GetBaseLayer

Returns the base layer (the child whose `IsBase` is `true`). Every OverlapBox has exactly one.

### GetLayers

Returns the box's LayerInstance children in order, base layer included.

### GetLayerAt

Returns the layer that owns `position`: the cut-out with the highest `Priority` whose region contains it (the later sibling on a tie), otherwise the base layer.

### IsPointVisible

Returns whether `part`, a descendant of this box, shows at `position`, that is whether its layer owns that point. Raises an error if the part isn't inside the box.

## Example

```lua
local ruins = Instance.new("OverlapBox")
ruins.Name = "Ruins"
ruins.Parent = workspace

workspace.Temple.Parent = ruins:GetBaseLayer()

local reveal = ruins.Layer2
reveal.Shape = Enum.LayerShape.Sphere
reveal.Size = Vector3.new(30, 30, 30)
reveal.EdgeWidth = 1.5
reveal.EdgeColor = Color3.fromRGB(255, 140, 40)
reveal.EdgeGlow = 20
workspace.RuinedTemple.Parent = reveal

game:GetService("RunService").Heartbeat:BindAction("reveal", function()
	local camera = workspace.CurrentCamera.CFrame
	reveal.Position = camera.Position + camera.LookVector * 40
end)
```
