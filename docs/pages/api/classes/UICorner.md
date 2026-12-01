# UICorner

Rounds the corners of its parent.

- **Inherits:** [BaseInstance](BaseInstance.md) › [UIComponent](UIComponent.md) › **UICorner**
- **Creatable:** `Instance.new("UICorner")`. Studio's Insert menu lists it under GUI.
- **Parent:** Studio's Insert menu offers it inside a [GuiObject](GuiObject.md).

Put it inside a GuiObject.

It rounds the background, an [ImageLabel](ImageLabel.md)'s image, a [ViewportFrame](ViewportFrame.md)'s render and [Shadable](Shadable.md) overlays.

Also has everything from [UIComponent](UIComponent.md): the properties, methods and events of UIComponent and the classes above it work on UICorner too. They are listed on those pages and not repeated here. UICorner adds no methods or events of its own.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| CornerRadius | [UDim](../datatypes.md#udim) | `UDim.new(0, 8)` | Corner radius. Scale is a fraction of the parent's smaller side, so `UDim.new(0.5, 0)` makes a circle or a pill. |

## Example

```lua
local corner = Instance.new("UICorner")
corner.CornerRadius = UDim.new(0, 12)
corner.Parent = panel
```

## See also

- [GUI modifiers › UICorner](../gui-modifiers.md#uicorner)
