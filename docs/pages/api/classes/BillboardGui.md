# BillboardGui

A layer drawn in the world at an adornee, always facing the camera.

- **Inherits:** [BaseInstance](BaseInstance.md) › [GuiBase2d](GuiBase2d.md) › [LayerCollector](LayerCollector.md) › **BillboardGui**
- **Creatable:** `Instance.new("BillboardGui")`. Studio's Insert menu lists it under GUI.

It is drawn when it has an adornee: the `Adornee` property, or else its parent when the parent is a [BasePart](BasePart.md). Place it under [GameUI](GameUI.md) with `Adornee` set, or directly under a BasePart in Workspace. `Adornee` can be a BasePart or a [Model](Model.md) (the model's bounding box is used).

`Size` mixes world and screen units:

- The `Scale` part is in studs. The billboard has a fixed size in the world and looks smaller far away.
- The `Offset` part is in pixels. That part stays the same size on screen at any distance.

`UDim2.new(4, 0, 1, 0)` is 4 by 1 studs. `UDim2.fromOffset(200, 50)` (the default) is always 200 by 50 pixels. Children are laid out in that pixel size, so `UDim2.fromScale(1, 1)` on a child fills the billboard.

The billboard is drawn into a texture shown on a camera-facing quad, so world parts can cover it. It is hidden while its anchor is behind the camera. With `AlwaysOnTop` it is drawn as a screen overlay instead, above the world and below every ScreenGui. Layout is redone only when the wanted pixel size changes by about 25 percent; in between, the drawn result is stretched to the new size.

Only AlwaysOnTop billboards take input through a [UISink](UISink.md).

Also has everything from [LayerCollector](LayerCollector.md): the properties, methods and events of LayerCollector and the classes above it work on BillboardGui too. They are listed on those pages and not repeated here. BillboardGui adds no methods or events of its own.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Adornee | [BaseInstance](BaseInstance.md)`?` | `nil` | The BasePart or Model to show at. When nil, the parent is used if it is a BasePart. |
| AlwaysOnTop | `boolean` | `false` | Draw over the world as a screen overlay instead of in the world. |
| Brightness | `number` | `1` | Multiplies the billboard's colors (0 to 1000). Not used when `AlwaysOnTop` is on. |
| ClipsDescendants | `boolean` | `false` | Cut children off at the billboard's edges. |
| LightInfluence | `number` | `0` | 0 draws unlit, at full color. Any value above 0 lets scene lighting shade the billboard (0 to 1). |
| MaxDistance | `number` | `0` | Hide the billboard when the camera is farther than this many studs. 0 means no limit. |
| Size | [UDim2](../datatypes.md#udim2) | `UDim2.new(0, 200, 0, 50)` | Size. Scale is in studs, offset is in pixels. |
| SizeOffset | [Vector2](../datatypes.md#vector2) | `Vector2.new(0, 0)` | Moves the billboard right and up by a fraction of its own size. `Vector2.new(0, 0.5)` lifts it by half its height. |
| StudsOffset | [Vector3](../datatypes.md#vector3) | `Vector3.new(0, 0, 0)` | Offset in studs, relative to the camera's axes (X right, Y up, Z toward the camera). |
| StudsOffsetWorldSpace | [Vector3](../datatypes.md#vector3) | `Vector3.new(0, 0, 0)` | Offset in studs along the world axes. |
| ExtentsOffset | [Vector3](../datatypes.md#vector3) | `Vector3.new(0, 0, 0)` | Offset relative to the camera's axes, in multiples of half the adornee's size. |
| ExtentsOffsetWorldSpace | [Vector3](../datatypes.md#vector3) | `Vector3.new(0, 0, 0)` | Offset along the world axes, in multiples of half the adornee's size. `Vector3.new(0, 1, 0)` puts the billboard on top of the part. |
| DistanceLowerLimit | `number` | `0` | When the camera is closer than this, the studs part of `Size` stops growing. |
| DistanceUpperLimit | `number` | `-1` | When the camera is farther than this, the studs part of `Size` stops shrinking. 0 or less means no limit. |
| DistanceStep | `number` | `0` | Rounds the distance used for sizing to multiples of this, so the size changes in steps. 0 turns it off. |
| CurrentDistance | `number` | `0` | Not updated by the engine yet; it always reads 0. *Read only.* *Not saved.* |

## Inherited defaults

These inherited properties start with a different value on BillboardGui than the page that declares them shows.

| Property | Declared by | Default here |
| --- | --- | --- |
| Enabled | [LayerCollector](LayerCollector.md) | `true` |

## Example

```lua
local head = workspace:FindFirstChild("NPC"):FindFirstChild("Head")

local tag = Instance.new("BillboardGui")
tag.Size = UDim2.new(4, 0, 1, 0)
tag.ExtentsOffsetWorldSpace = Vector3.new(0, 1, 0)
tag.StudsOffsetWorldSpace = Vector3.new(0, 0.75, 0)
tag.MaxDistance = 80
tag.Parent = head

local name = Instance.new("TextLabel")
name.Size = UDim2.fromScale(1, 1)
name.BackgroundTransparency = 1
name.Text = "Shopkeeper"
name.TextScaled = true
name.Parent = tag
```

## See also

- [GUI › BillboardGui](../gui.md#billboardgui)
