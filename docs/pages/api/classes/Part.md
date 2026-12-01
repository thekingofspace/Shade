# Part

The basic building block: a block, ball, cylinder or wedge.

- **Inherits:** [BaseInstance](BaseInstance.md) › [BasePart](BasePart.md) › **Part**
- **Creatable:** `Instance.new("Part")`. Studio's Insert menu lists it under Parts.

Also has everything from [BasePart](BasePart.md): the properties, methods and events of BasePart and the classes above it work on Part too. They are listed on those pages and not repeated here. Part adds no methods or events of its own.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Shape | [Enum.PartShape](../enums.md#partshape) | `Enum.PartShape.Block` | `Block` fills `Size`. `Ball` is a sphere whose diameter is the smallest axis of `Size`. `Cylinder` runs along the X axis: its length is `Size.X` and its diameter the smaller of `Size.Y` and `Size.Z`. `Wedge` is a ramp: full height at the back (+Z) and sloping down to the front (-Z). Collisions and raycasts use the same shape. |

## Example

```lua
local ball = Instance.new("Part")
ball.Shape = Enum.PartShape.Ball
ball.Size = Vector3.new(3, 3, 3)
ball.Parent = workspace
```

## See also

- [World › Part](../world.md#part)
