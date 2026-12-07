# Model

A container that groups parts so they can be moved, scaled and measured as one.

- **Inherits:** [BaseInstance](BaseInstance.md) › **Model**
- **Inherited by:** [LayerInstance](LayerInstance.md), [NaniteGroup](NaniteGroup.md), [OverlapBox](OverlapBox.md)
- **Creatable:** `Instance.new("Model")`. Studio's Insert menu lists it under Containers.

A model's pivot is its `PrimaryPart`'s pivot when it has one. Otherwise it is the stored `WorldPivot`, and if none was ever set, the center of the parts' bounding box. Animated rigs are models too; see [Animation](Animation.md).

Also has everything from [BaseInstance](BaseInstance.md): the properties, methods and events of BaseInstance and the classes above it work on Model too. They are listed on those pages and not repeated here. Model adds no events of its own.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| PrimaryPart | [BasePart](BasePart.md)`?` | `nil` | The model's root part. Its pivot becomes the model's pivot. Animated models need one, and it must be anchored. Only a BasePart can be assigned. |
| Scale | `number` | `1` | The model's current scale. Setting it does the same as `ScaleTo`. |
| WorldPivot | [CFrame](../datatypes.md#cframe) | `CFrame.identity` | Reading it returns the model's pivot (the same as `GetPivot`). Setting it stores a pivot, used while `PrimaryPart` is `nil`. |

## Methods

| Method | Description |
| --- | --- |
| [GetPivot](#getpivot)`(): CFrame` | Returns the model's pivot in world space. |
| [PivotTo](#pivotto)`(target: CFrame): ()` | Moves every part in the model so the pivot ends up at `target`. |
| [GetScale](#getscale)`(): number` | Returns `Scale`. |
| [ScaleTo](#scaleto)`(scale: number): ()` | Sets the model's `Scale`. |
| [GetBoundingBox](#getboundingbox)`(): (CFrame, Vector3)` | Returns the box that holds every part in the model, rotated like the pivot: its center as a `CFrame` and its size. |
| [GetExtentsSize](#getextentssize)`(): Vector3` | Returns the size from `GetBoundingBox`. |

### GetPivot

```lua
Model:GetPivot(): CFrame
```

Returns the model's pivot in world space.

### PivotTo

```lua
Model:PivotTo(target: CFrame): ()
```

Moves every part in the model so the pivot ends up at `target`. Parts keep their offsets from the pivot. Without a `PrimaryPart`, `WorldPivot` is set to `target`.

```lua
local car = workspace.Car
car:PivotTo(car:GetPivot() * CFrame.new(0, 0, -10))
```

### GetScale

```lua
Model:GetScale(): number
```

Returns `Scale`.

### ScaleTo

```lua
Model:ScaleTo(scale: number): ()
```

Sets the model's `Scale`. Part sizes and their distances from the pivot are multiplied by `scale / Scale`, so `ScaleTo(1)` returns the model to the size it had at scale 1. The pivot stays where it is. Raises an error unless `scale` is a positive number.

```lua
car:ScaleTo(2)
print(car:GetScale())
```

### GetBoundingBox

```lua
Model:GetBoundingBox(): (CFrame, Vector3)
```

Returns the box that holds every part in the model, rotated like the pivot: its center as a `CFrame` and its size. A model with no parts returns `CFrame.identity` and `Vector3.zero`.

```lua
local center, size = car:GetBoundingBox()
print("The car is", size.X, "studs wide")
```

### GetExtentsSize

```lua
Model:GetExtentsSize(): Vector3
```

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

## See also

- [World › Model](../world.md#model)
