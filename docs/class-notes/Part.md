The basic building block: a block, ball, cylinder or wedge.

## Properties

### Shape

`Block` fills `Size`. `Ball` is a sphere whose diameter is the smallest axis of `Size`. `Cylinder` runs along the X axis: its length is `Size.X` and its diameter the smaller of `Size.Y` and `Size.Z`. `Wedge` is a ramp: full height at the back (+Z) and sloping down to the front (-Z). Collisions and raycasts use the same shape.

## Example

```lua
local ball = Instance.new("Part")
ball.Shape = Enum.PartShape.Ball
ball.Size = Vector3.new(3, 3, 3)
ball.Parent = workspace
```
