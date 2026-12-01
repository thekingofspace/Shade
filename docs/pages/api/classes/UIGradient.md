# UIGradient

Colors its parent's background with a gradient.

- **Inherits:** [BaseInstance](BaseInstance.md) › [UIComponent](UIComponent.md) › **UIGradient**
- **Creatable:** `Instance.new("UIGradient")`. Studio's Insert menu lists it under GUI.
- **Parent:** Studio's Insert menu offers it inside a [GuiObject](GuiObject.md).

Put it inside a GuiObject.

The gradient is multiplied with `BackgroundColor3`, so a white background shows the gradient's own colors. Its transparency combines with `BackgroundTransparency`. It does not change text or images.

Also has everything from [UIComponent](UIComponent.md): the properties, methods and events of UIComponent and the classes above it work on UIGradient too. They are listed on those pages and not repeated here. UIGradient adds no methods or events of its own.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Color | [ColorSequence](../datatypes.md#colorsequence) | `ColorSequence.new(Color3.fromRGB(255, 255, 255))` | Colors along the gradient, from time 0 to time 1. |
| Enabled | `boolean` | `true` | When false, the plain background is drawn. |
| Offset | [Vector2](../datatypes.md#vector2) | `Vector2.new(0, 0)` | Moves the gradient along its direction, as a fraction of the size. |
| Rotation | `number` | `0` | Direction in degrees. 0 runs left to right; 90 runs top to bottom. |
| Transparency | [NumberSequence](../datatypes.md#numbersequence) | `NumberSequence.new(0)` | Transparency along the gradient. |

## Example

```lua
local gradient = Instance.new("UIGradient")
gradient.Color = ColorSequence.new(Color3.fromRGB(255, 120, 0), Color3.fromRGB(255, 220, 0))
gradient.Rotation = 90
gradient.Parent = bar
```

## See also

- [GUI modifiers › UIGradient](../gui-modifiers.md#uigradient)
