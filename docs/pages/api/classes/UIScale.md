# UIScale

Scales its parent and everything inside it.

- **Inherits:** [BaseInstance](BaseInstance.md) › [UIComponent](UIComponent.md) › **UIScale**
- **Creatable:** `Instance.new("UIScale")`. Studio's Insert menu lists it under GUI.
- **Parent:** Studio's Insert menu offers it inside a [GuiBase2d](GuiBase2d.md).

Put it inside a GuiObject or a layer.

Under a GuiObject, the object's size is multiplied by `Scale` and it grows around its `AnchorPoint`. Every pixel value inside it is multiplied too: children's offsets, `TextSize`, border and stroke widths and corner radii. Under a layer, everything in the layer is scaled. Nested UIScales multiply.

Also has everything from [UIComponent](UIComponent.md): the properties, methods and events of UIComponent and the classes above it work on UIScale too. They are listed on those pages and not repeated here. UIScale adds no methods or events of its own.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Scale | `number` | `1` | Scale factor (0 to 1000). |

## Example

```lua
local scale = Instance.new("UIScale")
scale.Parent = popup
game:GetService("TweenService"):Create(scale, 0.15, { Scale = 1.1 }):Play()
```

## See also

- [GUI modifiers › UIScale](../gui-modifiers.md#uiscale)
