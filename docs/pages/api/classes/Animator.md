# Animator

Loads and plays animations on the rig.

- **Inherits:** [BaseInstance](BaseInstance.md) › **Animator**
- **Creatable:** `Instance.new("Animator")`. Studio's Insert menu lists it under Animation.
- **Parent:** Studio's Insert menu offers it inside a [AnimationController](AnimationController.md).

Put it inside the [AnimationController](AnimationController.md).

Destroying the Animator stops and releases all of its tracks.

Also has everything from [BaseInstance](BaseInstance.md): the properties, methods and events of BaseInstance and the classes above it work on Animator too. They are listed on those pages and not repeated here. Animator adds no properties or events of its own.

## Methods

| Method | Description |
| --- | --- |
| [LoadAnimation](#loadanimation)`(animation: Animation): AnimationTrack` | *Yields.* Loads the animation file and returns a new [AnimationTrack](../animation.md#animationtrack) for this rig. |
| [GetPlayingAnimationTracks](#getplayinganimationtracks)`(): { AnimationTrack }` | Returns the tracks of this Animator that are playing, fading out included. |

### LoadAnimation

```lua
Animator:LoadAnimation(animation: Animation): AnimationTrack
```

*Yields.*

Loads the animation file and returns a new [AnimationTrack](../animation.md#animationtrack) for this rig. The file is read on a background thread and the calling coroutine yields until it is ready. Files stay cached while a track uses them. The track's `Name` is the Animation's `Name`.

It raises an error when:

- the Animator isn't inside an AnimationController that is inside a Model,
- the Model has no `PrimaryPart`, or the `PrimaryPart` isn't anchored,
- the Animation has no `AnimationId`, or the file can't be loaded.

```lua
local dummy = workspace:WaitForChild("Dummy")
local animator = dummy:WaitForChild("AnimationController"):WaitForChild("Animator")
local wave = animator:LoadAnimation(dummy:WaitForChild("Wave"))
wave:Play()
```

### GetPlayingAnimationTracks

```lua
Animator:GetPlayingAnimationTracks(): { AnimationTrack }
```

Returns the tracks of this Animator that are playing, fading out included.

```lua
for _, track in animator:GetPlayingAnimationTracks() do
	track:Stop(0.3)
end
```

## Example

```lua
local animator = Instance.new("Animator")
```

## See also

- [Animation › Animator](../animation.md#animator)
