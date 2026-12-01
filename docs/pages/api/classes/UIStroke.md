# UIStroke

Draws an outline around its parent's box, or around the text of a [TextLabel](TextLabel.md).

- **Inherits:** [BaseInstance](BaseInstance.md) › [UIComponent](UIComponent.md) › **UIStroke**
- **Creatable:** `Instance.new("UIStroke")`. Studio's Insert menu lists it under GUI.
- **Parent:** Studio's Insert menu offers it inside a [GuiObject](GuiObject.md).

Put it inside a GuiObject.

A UIStroke replaces the parent's `BorderSizePixel` border.

Also has everything from [UIComponent](UIComponent.md): the properties, methods and events of UIComponent and the classes above it work on UIStroke too. They are listed on those pages and not repeated here. UIStroke adds no methods or events of its own.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| ApplyStrokeMode | [Enum.ApplyStrokeMode](../enums.md#applystrokemode) | `Enum.ApplyStrokeMode.Contextual` | `Contextual` outlines the text on a TextLabel and the box on anything else. `Border` always outlines the box. |
| BorderOffset | [UDim](../datatypes.md#udim) | `UDim.new(0, 0)` | Moves a box stroke outward by this much. Scale is a fraction of the parent's smaller side. |
| BorderStrokePosition | [Enum.BorderStrokePosition](../enums.md#borderstrokeposition) | `Enum.BorderStrokePosition.Outer` | Where a box stroke sits: `Outer` outside the edge, `Center` on it, `Inner` inside. |
| Color | [Color3](../datatypes.md#color3) | `Color3.fromRGB(0, 0, 0)` | Stroke color. |
| Enabled | `boolean` | `true` | When false, the stroke is not drawn. |
| LineJoinMode | [Enum.LineJoinMode](../enums.md#linejoinmode) | `Enum.LineJoinMode.Round` | Stored, but the stroke is drawn the same way for every value. |
| StrokeSizingMode | [Enum.StrokeSizingMode](../enums.md#strokesizingmode) | `Enum.StrokeSizingMode.FixedSize` | `FixedSize`: `Thickness` is in pixels (times any [UIScale](UIScale.md)). `ScaledSize`: `Thickness` is a fraction of the parent's smaller side, so 0.05 is 5 percent. |
| Thickness | `number` | `1` | Stroke width (0 to 1000). |
| Transparency | `number` | `0` | 0 is opaque, 1 is invisible. |

## Example

```lua
local stroke = Instance.new("UIStroke")
stroke.Thickness = 2
stroke.Color = Color3.fromRGB(255, 255, 255)
stroke.Parent = title
```

## See also

- [GUI modifiers › UIStroke](../gui-modifiers.md#uistroke)
