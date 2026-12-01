A joint in a rig.

Put it inside a [BasePart](BasePart.md) or another Bone.

A bone sits at `CFrame` relative to its parent part or bone. Animations pose it by writing `Transform`, which is applied on top of `CFrame`. Parts inside a bone follow it while an Animator plays the rig. While Studio's animation editor is open, Move and Rotate on a bone pose it instead of changing its `CFrame`.

## Properties

### CFrame

Rest offset from the parent part or bone.

### Transform

The animated pose, applied after `CFrame`. Animations write it every frame while they play and reset it when they stop.

### TransformedCFrame

`CFrame * Transform`, relative to the parent.

### WorldCFrame

The rest offset in world space: the parent's world frame times `CFrame`. A parent bone counts with its pose.

### TransformedWorldCFrame

The posed bone in world space: the parent's world frame times `CFrame * Transform`.

### WorldPosition

The position of `WorldCFrame`.

## Example

```lua
local hand = workspace.Dummy.RootPart.Shoulder.Elbow.Hand
print("Hand rests at", hand.WorldPosition)
print("Hand is posed at", hand.TransformedWorldCFrame.Position)
```
