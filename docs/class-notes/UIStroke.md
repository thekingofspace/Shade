Draws an outline around its parent's box, or around the text of a [TextLabel](TextLabel.md).

Put it inside a GuiObject.

A UIStroke replaces the parent's `BorderSizePixel` border.

## Properties

### ApplyStrokeMode

`Contextual` outlines the text on a TextLabel and the box on anything else. `Border` always outlines the box.

### BorderOffset

Moves a box stroke outward by this much. Scale is a fraction of the parent's smaller side.

### BorderStrokePosition

Where a box stroke sits: `Outer` outside the edge, `Center` on it, `Inner` inside.

### Color

Stroke color.

### Enabled

When false, the stroke is not drawn.

### LineJoinMode

Stored, but the stroke is drawn the same way for every value.

### StrokeSizingMode

`FixedSize`: `Thickness` is in pixels (times any [UIScale](UIScale.md)). `ScaledSize`: `Thickness` is a fraction of the parent's smaller side, so 0.05 is 5 percent.

### Thickness

Stroke width (0 to 1000).

### Transparency

0 is opaque, 1 is invisible.

## Example

```lua
local stroke = Instance.new("UIStroke")
stroke.Thickness = 2
stroke.Color = Color3.fromRGB(255, 255, 255)
stroke.Parent = title
```
