# Bone

A joint in a rig.

- **Inherits:** [BaseInstance](BaseInstance.md) › **Bone**
- **Creatable:** `Instance.new("Bone")`. Studio's Insert menu lists it under Animation.
- **Parent:** Studio's Insert menu offers it inside a [BasePart](BasePart.md) or a [Bone](Bone.md).

Put it inside a [BasePart](BasePart.md) or another Bone.

A bone sits at `CFrame` relative to its parent part or bone. Animations pose it by writing `Transform`, which is applied on top of `CFrame`. Parts inside a bone follow it while an Animator plays the rig. While Studio's animation editor is open, Move and Rotate on a bone pose it instead of changing its `CFrame`.

Also has everything from [BaseInstance](BaseInstance.md): the properties, methods and events of BaseInstance and the classes above it work on Bone too. They are listed on those pages and not repeated here. Bone adds no methods or events of its own.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| CFrame | [CFrame](../datatypes.md#cframe) | `CFrame.identity` | Rest offset from the parent part or bone. |
| Transform | [CFrame](../datatypes.md#cframe) | `CFrame.identity` | The animated pose, applied after `CFrame`. Animations write it every frame while they play and reset it when they stop. *Not saved.* |
| TransformedCFrame | [CFrame](../datatypes.md#cframe) | `CFrame.identity` | `CFrame * Transform`, relative to the parent. *Read only.* *Not saved.* |
| WorldCFrame | [CFrame](../datatypes.md#cframe) | `CFrame.identity` | The rest offset in world space: the parent's world frame times `CFrame`. A parent bone counts with its pose. *Read only.* *Not saved.* |
| TransformedWorldCFrame | [CFrame](../datatypes.md#cframe) | `CFrame.identity` | The posed bone in world space: the parent's world frame times `CFrame * Transform`. *Read only.* *Not saved.* |
| WorldPosition | [Vector3](../datatypes.md#vector3) | `Vector3.new(0, 0, 0)` | The position of `WorldCFrame`. *Read only.* *Not saved.* |

## Example

```lua
local hand = workspace.Dummy.RootPart.Shoulder.Elbow.Hand
print("Hand rests at", hand.WorldPosition)
print("Hand is posed at", hand.TransformedWorldCFrame.Position)
```

## See also

- [Animation › Bone](../animation.md#bone)
