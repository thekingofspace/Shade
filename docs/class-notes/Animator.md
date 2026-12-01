Loads and plays animations on the rig.

Put it inside the [AnimationController](AnimationController.md).

Destroying the Animator stops and releases all of its tracks.

## Methods

### LoadAnimation [yields]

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

Returns the tracks of this Animator that are playing, fading out included.

```lua
for _, track in animator:GetPlayingAnimationTracks() do
	track:Stop(0.3)
end
```
