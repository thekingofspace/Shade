Scales its parent and everything inside it.

Put it inside a GuiObject or a layer.

Under a GuiObject, the object's size is multiplied by `Scale` and it grows around its `AnchorPoint`. Every pixel value inside it is multiplied too: children's offsets, `TextSize`, border and stroke widths and corner radii. Under a layer, everything in the layer is scaled. Nested UIScales multiply.

## Properties

### Scale

Scale factor (0 to 1000).

## Example

```lua
local scale = Instance.new("UIScale")
scale.Parent = popup
game:GetService("TweenService"):Create(scale, 0.15, { Scale = 1.1 }):Play()
```
