Keeps its parent's pixel size between a minimum and a maximum.

Put it inside a GuiObject.

The limits apply to the size worked out from `Size`, before any [UIScale](UIScale.md).

## Properties

### MinSize

Smallest size in pixels.

### MaxSize

Largest size in pixels. The default means no limit.

## Example

```lua
panel.Size = UDim2.fromScale(0.5, 0.6)
local limit = Instance.new("UISizeConstraint")
limit.MinSize = Vector2.new(240, 160)
limit.MaxSize = Vector2.new(640, 480)
limit.Parent = panel
```
