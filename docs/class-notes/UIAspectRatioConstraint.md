Keeps its parent at a fixed width to height ratio.

Put it inside a GuiObject.

It runs after [UISizeConstraint](UISizeConstraint.md).

## Properties

### AspectRatio

Width divided by height (0.0001 to 10000). 1 is a square, 1.777 is 16:9.

### AspectType

`FitWithinMaxSize` shrinks one side so the result fits inside the original size. `ScaleWithParentSize` keeps the `DominantAxis` side and works out the other.

### DominantAxis

For `ScaleWithParentSize`: keep the `Width` or the `Height`. Not used by `FitWithinMaxSize`.

## Example

```lua
local square = Instance.new("UIAspectRatioConstraint")
square.AspectRatio = 1
square.Parent = avatar
```
