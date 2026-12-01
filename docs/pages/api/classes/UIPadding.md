# UIPadding

Adds space between the edges of its parent and the parent's content.

- **Inherits:** [BaseInstance](BaseInstance.md) › [UIComponent](UIComponent.md) › **UIPadding**
- **Creatable:** `Instance.new("UIPadding")`. Studio's Insert menu lists it under GUI.
- **Parent:** Studio's Insert menu offers it inside a [GuiBase2d](GuiBase2d.md).

Put it inside a GuiObject or a layer.

Children are positioned and sized inside the padded area, and layouts fill it. A TextLabel's text is placed inside it too. Scale values are a fraction of the parent's width (left and right) or height (top and bottom).

Also has everything from [UIComponent](UIComponent.md): the properties, methods and events of UIComponent and the classes above it work on UIPadding too. They are listed on those pages and not repeated here. UIPadding adds no methods or events of its own.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| PaddingTop | [UDim](../datatypes.md#udim) | `UDim.new(0, 0)` | Space at the top. |
| PaddingBottom | [UDim](../datatypes.md#udim) | `UDim.new(0, 0)` | Space at the bottom. |
| PaddingLeft | [UDim](../datatypes.md#udim) | `UDim.new(0, 0)` | Space on the left. |
| PaddingRight | [UDim](../datatypes.md#udim) | `UDim.new(0, 0)` | Space on the right. |

## Example

```lua
local uiPadding = Instance.new("UIPadding")
```

## See also

- [GUI modifiers › UIPadding](../gui-modifiers.md#uipadding)
