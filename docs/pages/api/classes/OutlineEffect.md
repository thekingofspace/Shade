# OutlineEffect

Draws lines around the visible silhouette of the volume's parts and along their creases, like ink lines in a cartoon.

- **Inherits:** [BaseInstance](BaseInstance.md) › [PostEffect](PostEffect.md) › **OutlineEffect**
- **Creatable:** `Instance.new("OutlineEffect")`. Studio's Insert menu lists it under Lighting.
- **Parent:** Studio's Insert menu offers it inside a [PostProcessingVolume](PostProcessingVolume.md).

Silhouette lines are drawn just outside the parts' outline, `Thickness` pixels wide, over whatever is behind them. They stop where something closer hides the parts, so a wall in front cuts the line off instead of getting one. Crease lines are drawn inside the parts where the surface turns sharply (`NormalThreshold`) or where one part of the target sits in front of another (`DepthThreshold`).

Lines are measured in screen pixels, so they keep their width at any distance.

Also has everything from [PostEffect](PostEffect.md): the properties, methods and events of PostEffect and the classes above it work on OutlineEffect too. They are listed on those pages and not repeated here. OutlineEffect adds no methods or events of its own.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Color | [Color3](../datatypes.md#color3) | `Color3.fromRGB(0, 0, 0)` | Line color. |
| Thickness | `number` | `2` | Line width in pixels (0 to 16). 0 skips the effect. |
| DepthThreshold | `number` | `0.05` | How large a jump in depth, relative to the distance, makes a crease line (0 to 1). Lower draws more lines. 1 turns depth creases off. |
| NormalThreshold | `number` | `40` | The angle in degrees between neighbouring surfaces above which a crease line is drawn (0 to 180). 180 turns angle creases off. |

## Example

```lua
local outline = Instance.new("OutlineEffect")
outline.Color = Color3.fromRGB(20, 10, 30)
outline.Thickness = 2
outline.NormalThreshold = 30
outline.Parent = workspace.Hero.PostProcessingVolume
```
