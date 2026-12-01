# UITextSizeConstraint

Limits the text size that `TextScaled` may pick.

- **Inherits:** [BaseInstance](BaseInstance.md) › [UIComponent](UIComponent.md) › **UITextSizeConstraint**
- **Creatable:** `Instance.new("UITextSizeConstraint")`. Studio's Insert menu lists it under GUI.
- **Parent:** Studio's Insert menu offers it inside a [GuiObject](GuiObject.md).

Put it inside a GuiObject; it only has an effect on a [TextLabel](TextLabel.md) with `TextScaled` on.

Also has everything from [UIComponent](UIComponent.md): the properties, methods and events of UIComponent and the classes above it work on UITextSizeConstraint too. They are listed on those pages and not repeated here. UITextSizeConstraint adds no methods or events of its own.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| MinTextSize | `number` | `1` | Smallest text size in pixels (1 to 1000). |
| MaxTextSize | `number` | `100` | Largest text size in pixels (1 to 1000). |

## Example

```lua
local uiTextSizeConstraint = Instance.new("UITextSizeConstraint")
```

## See also

- [GUI modifiers › UITextSizeConstraint](../gui-modifiers.md#uitextsizeconstraint)
