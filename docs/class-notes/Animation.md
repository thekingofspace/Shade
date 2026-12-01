Points at an animation file.

Pass it to [`Animator:LoadAnimation`](../animation.md#loadanimation).

## Properties

### AnimationId

The animation asset: a `.shadanim` file made in Studio's animation editor, or a clip inside an FBX file written as `Model.fbx#anim:ClipName`. Loading an `.fbx` from [FileStorage](FileStorage.md) gives you an Animation for each of its clips.

## Example

```lua
local assets = game:GetService("AssetService")
local walk = Instance.new("Animation")
walk.Name = "Walk"
walk.AnimationId = assets:GetAsset("animations/Walk.shadanim")
walk.Parent = workspace.Robot
```
