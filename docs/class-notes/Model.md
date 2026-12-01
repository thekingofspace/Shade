A container that groups parts so they can be moved, scaled and measured as one.

A model's pivot is its `PrimaryPart`'s pivot when it has one. Otherwise it is the stored `WorldPivot`, and if none was ever set, the center of the parts' bounding box. Animated rigs are models too; see [Animation](Animation.md).

## Properties

### PrimaryPart

The model's root part. Its pivot becomes the model's pivot. Animated models need one, and it must be anchored. Only a BasePart can be assigned.

### Scale

The model's current scale. Setting it does the same as `ScaleTo`.

### WorldPivot

Reading it returns the model's pivot (the same as `GetPivot`). Setting it stores a pivot, used while `PrimaryPart` is `nil`.

## Methods

### GetPivot

Returns the model's pivot in world space.

### PivotTo

Moves every part in the model so the pivot ends up at `target`. Parts keep their offsets from the pivot. Without a `PrimaryPart`, `WorldPivot` is set to `target`.

```lua
local car = workspace.Car
car:PivotTo(car:GetPivot() * CFrame.new(0, 0, -10))
```

### GetScale

Returns `Scale`.

### ScaleTo

Sets the model's `Scale`. Part sizes and their distances from the pivot are multiplied by `scale / Scale`, so `ScaleTo(1)` returns the model to the size it had at scale 1. The pivot stays where it is. Raises an error unless `scale` is a positive number.

```lua
car:ScaleTo(2)
print(car:GetScale())
```

### GetBoundingBox

Returns the box that holds every part in the model, rotated like the pivot: its center as a `CFrame` and its size. A model with no parts returns `CFrame.identity` and `Vector3.zero`.

```lua
local center, size = car:GetBoundingBox()
print("The car is", size.X, "studs wide")
```

### GetExtentsSize

Returns the size from `GetBoundingBox`.

## Example

```lua
local cart = Instance.new("Model")
cart.Name = "Cart"

local base = Instance.new("Part")
base.Size = Vector3.new(6, 1, 4)
base.Anchored = true
base.Parent = cart

local handle = Instance.new("Part")
handle.Size = Vector3.new(1, 3, 1)
handle.Position = Vector3.new(3, 2, 0)
handle.Anchored = true
handle.Parent = cart

cart.PrimaryPart = base
cart.Parent = workspace
cart:PivotTo(CFrame.new(0, 5, 0))

local center, size = cart:GetBoundingBox()
print(center.Position, size)
```
