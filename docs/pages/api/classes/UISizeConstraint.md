# UISizeConstraint

Keeps its parent's pixel size between a minimum and a maximum.

- **Inherits:** [BaseInstance](BaseInstance.md) › [UIComponent](UIComponent.md) › **UISizeConstraint**
- **Creatable:** `Instance.new("UISizeConstraint")`. Studio's Insert menu lists it under GUI.
- **Parent:** Studio's Insert menu offers it inside a [GuiObject](GuiObject.md).

Put it inside a GuiObject.

The limits apply to the size worked out from `Size`, before any [UIScale](UIScale.md).

Also has everything from [UIComponent](UIComponent.md): the properties, methods and events of UIComponent and the classes above it work on UISizeConstraint too. They are listed on those pages and not repeated here. UISizeConstraint adds no methods or events of its own.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| MinSize | [Vector2](../datatypes.md#vector2) | `Vector2.new(0, 0)` | Smallest size in pixels. |
| MaxSize | [Vector2](../datatypes.md#vector2) | `Vector2.new(1000000000, 1000000000)` | Largest size in pixels. The default means no limit. |

## Example

```lua
panel.Size = UDim2.fromScale(0.5, 0.6)
local limit = Instance.new("UISizeConstraint")
limit.MinSize = Vector2.new(240, 160)
limit.MaxSize = Vector2.new(640, 480)
limit.Parent = panel
```

## See also

- [GUI modifiers › UISizeConstraint](../gui-modifiers.md#uisizeconstraint)
