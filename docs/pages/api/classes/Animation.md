# Animation

Points at an animation file.

- **Inherits:** [BaseInstance](BaseInstance.md) › **Animation**
- **Creatable:** `Instance.new("Animation")`. Studio's Insert menu lists it under Animation.

Pass it to [`Animator:LoadAnimation`](../animation.md#loadanimation).

Also has everything from [BaseInstance](BaseInstance.md): the properties, methods and events of BaseInstance and the classes above it work on Animation too. They are listed on those pages and not repeated here. Animation adds no methods or events of its own.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| AnimationId | [AssetRef](../datatypes.md#assetref)`?` (Animation) | `nil` | The animation asset: a `.shadanim` file made in Studio's animation editor, or a clip inside an FBX file written as `Model.fbx#anim:ClipName`. Loading an `.fbx` from [FileStorage](FileStorage.md) gives you an Animation for each of its clips. |

## Example

```lua
local assets = game:GetService("AssetService")
local walk = Instance.new("Animation")
walk.Name = "Walk"
walk.AnimationId = assets:GetAsset("animations/Walk.shadanim")
walk.Parent = workspace.Robot
```

## See also

- [Animation guide](../animation.md)
- [Animation › Animation](../animation.md#animation-1)
- [Engine › Animation](../../engine.md#animation)
