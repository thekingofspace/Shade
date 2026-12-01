# UIAspectRatioConstraint

Keeps its parent at a fixed width to height ratio.

- **Inherits:** [BaseInstance](BaseInstance.md) › [UIComponent](UIComponent.md) › **UIAspectRatioConstraint**
- **Creatable:** `Instance.new("UIAspectRatioConstraint")`. Studio's Insert menu lists it under GUI.
- **Parent:** Studio's Insert menu offers it inside a [GuiObject](GuiObject.md).

Put it inside a GuiObject.

It runs after [UISizeConstraint](UISizeConstraint.md).

Also has everything from [UIComponent](UIComponent.md): the properties, methods and events of UIComponent and the classes above it work on UIAspectRatioConstraint too. They are listed on those pages and not repeated here. UIAspectRatioConstraint adds no methods or events of its own.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| AspectRatio | `number` | `1` | Width divided by height (0.0001 to 10000). 1 is a square, 1.777 is 16:9. |
| AspectType | [Enum.AspectType](../enums.md#aspecttype) | `Enum.AspectType.FitWithinMaxSize` | `FitWithinMaxSize` shrinks one side so the result fits inside the original size. `ScaleWithParentSize` keeps the `DominantAxis` side and works out the other. |
| DominantAxis | [Enum.DominantAxis](../enums.md#dominantaxis) | `Enum.DominantAxis.Width` | For `ScaleWithParentSize`: keep the `Width` or the `Height`. Not used by `FitWithinMaxSize`. |

## Example

```lua
local square = Instance.new("UIAspectRatioConstraint")
square.AspectRatio = 1
square.Parent = avatar
```

## See also

- [GUI modifiers › UIAspectRatioConstraint](../gui-modifiers.md#uiaspectratioconstraint)
