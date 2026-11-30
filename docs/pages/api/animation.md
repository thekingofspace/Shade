# Animation

These classes play animations on rigs: models whose parts are moved by bones or by name. Animations play while the game runs. In Studio, the animation editor is under Modelling, then Animate.

An animated model needs this layout:

```text
Model                   PrimaryPart set to RootPart
├── RootPart            anchored
│   └── Bone "Hip"
│       ├── Part "Leg"  follows Hip
│       └── Bone "Knee"
├── AnimationController
│   └── Animator
└── Animation "Walk"
```

The model's `PrimaryPart` is the root of the rig and must be anchored. An animation track targets a name. If a [Bone](#bone) in the model has that name, the track poses the bone, and every part inside the bone follows it. Otherwise the track moves the part with that name directly, relative to the root part; FBX clips work this way. When every track has stopped, bones and parts go back to their rest pose.

## Animation

Points at an animation file. Pass it to [`Animator:LoadAnimation`](#loadanimation). Inherits from [BaseInstance](instance.md#baseinstance).

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| AnimationId | `AssetRef?` | `nil` | The animation asset: a `.shadanim` file made in Studio's animation editor, or a clip inside an FBX file written as `Model.fbx#anim:ClipName`. Loading an `.fbx` from [FileStorage](services/FileStorage.md) gives you an Animation for each of its clips. |

```lua
local assets = game:GetService("AssetService")
local walk = Instance.new("Animation")
walk.Name = "Walk"
walk.AnimationId = assets:GetAsset("animations/Walk.shadanim")
walk.Parent = workspace.Robot
```

It adds no methods or events.

## AnimationController

Marks a [Model](world.md#model) as animatable and holds its [Animator](#animator). Put it directly inside the model. Inherits from [BaseInstance](instance.md#baseinstance).

It adds no properties, methods or events.

## Animator

Loads and plays animations on the rig. Put it inside the [AnimationController](#animationcontroller). Inherits from [BaseInstance](instance.md#baseinstance).

Destroying the Animator stops and releases all of its tracks.

### Methods

#### LoadAnimation

`LoadAnimation(animation: Animation): AnimationTrack`

Loads the animation file and returns a new [AnimationTrack](#animationtrack) for this rig. The file is read on a background thread and the calling coroutine yields until it is ready. Files stay cached while a track uses them. The track's `Name` is the Animation's `Name`.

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

#### GetPlayingAnimationTracks

`GetPlayingAnimationTracks(): { AnimationTrack }`

Returns the tracks of this Animator that are playing, fading out included.

```lua
for _, track in animator:GetPlayingAnimationTracks() do
	track:Stop(0.3)
end
```

It adds no events.

## AnimationTrack

One loaded animation on one rig, returned by [`Animator:LoadAnimation`](#loadanimation). It is not an instance: it has no parent and isn't saved. Two tracks are `==` only when they are the same track.

Several tracks can play at once. Each frame, playing tracks are applied from the lowest `Priority` to the highest, and each one blends over the result so far by its current weight. A track at weight 1 with a higher priority fully covers the targets it animates.

Events in the animation file (named markers with optional values) fire `KeyframeReached` and the signal from `GetMarkerReachedSignal` when playback passes them.

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Name | `string` | The Animation's name | Read only. |
| Length | `number` | From the file | Read only. Length in seconds. |
| IsPlaying | `boolean` | `false` | Read only. `true` from `Play` until the track has fully faded out. |
| Speed | `number` | `1` | Read only. Playback speed; change it with `Play` or `AdjustSpeed`. |
| WeightCurrent | `number` | `0` | Read only. The weight the track has right now, while fading in or out. |
| WeightTarget | `number` | `1` | Read only. The weight the track is fading toward. |
| Priority | `string` | From the file | Read only. `"Idle"`, `"Movement"`, `"Action"`, `"Action2"`, `"Action3"` or `"Action4"`, lowest to highest. Files without one use `"Movement"`. |
| Looped | `boolean` | From the file | Whether playback wraps around at the end. FBX clips loop. You can change it. |
| TimePosition | `number` | `0` | Current time in seconds. Set it to jump; values are clamped to 0 to `Length`. |

### Methods

#### Play

`Play(fadeTime: number?, weight: number?, speed: number?): ()`

Starts the track. `fadeTime` defaults to 0.1 seconds (0 means no fade), `weight` to 1 and `speed` to 1. A stopped track starts from the beginning and fades in from weight 0. Calling it on a track that is playing or fading out keeps the current time and fades to the new weight and speed.

```lua
local run = animator:LoadAnimation(dummy.Run)
run:Play(0.25, 1, 1.5)
```

#### Stop

`Stop(fadeTime: number?): ()`

Fades the track out over `fadeTime` seconds (default 0.1, 0 stops at once). When the weight reaches 0, the track stops and `Stopped` fires. Does nothing if the track isn't playing.

#### AdjustSpeed

`AdjustSpeed(speed: number?): ()`

Sets the playback speed. The default is 1.

#### AdjustWeight

`AdjustWeight(weight: number?, fadeTime: number?): ()`

Fades the track to a new weight over `fadeTime` seconds. `weight` defaults to 1 and can't go below 0; `fadeTime` defaults to 0.1.

```lua
wave:AdjustWeight(0.5, 0.2)
```

#### GetMarkerReachedSignal

`GetMarkerReachedSignal(name: string): GameBindableInput<...any>`

Returns a signal that fires each time playback passes an event with this name. The handler receives the event's values, ordered by value name.

```lua
wave:GetMarkerReachedSignal("Wave"):BindAction("greet", function(hand)
	print("Waved with the", hand, "hand")
end)
```

#### GetTimeOfKeyframe

`GetTimeOfKeyframe(name: string): number`

Returns the time in seconds of the first event with this name. Raises an error if the animation has no such event.

### Events

#### Stopped

`Stopped()`

Fires when the track has faded out completely and stopped, after `Stop` or after a non-looped track reaches its end.

#### Ended

`Ended()`

Fires when a non-looped track reaches its end. The track then fades out, and `Stopped` follows.

```lua
local attack = animator:LoadAnimation(dummy.Attack)
attack.Looped = false
attack.Ended:BindAction("done", function()
	print("Attack finished")
end)
attack:Play()
```

#### DidLoop

`DidLoop()`

Fires each time a looped track wraps from its end back to the start.

#### KeyframeReached

`KeyframeReached(name: string, ...: any)`

Fires each time playback passes any event. The handler receives the event's name, then its values ordered by value name.

## Bone

A joint in a rig. Put it inside a [BasePart](world.md#basepart) or another Bone. Inherits from [BaseInstance](instance.md#baseinstance).

A bone sits at `CFrame` relative to its parent part or bone. Animations pose it by writing `Transform`, which is applied on top of `CFrame`. Parts inside a bone follow it while an Animator plays the rig. While Studio's animation editor is open, Move and Rotate on a bone pose it instead of changing its `CFrame`.

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| CFrame | [CFrame](datatypes.md#cframe) | `CFrame.identity` | Rest offset from the parent part or bone. |
| Transform | [CFrame](datatypes.md#cframe) | `CFrame.identity` | The animated pose, applied after `CFrame`. Animations write it every frame while they play and reset it when they stop. Not saved. |
| TransformedCFrame | [CFrame](datatypes.md#cframe) | `CFrame.identity` | Read only. `CFrame * Transform`, relative to the parent. |
| WorldCFrame | [CFrame](datatypes.md#cframe) | The parent's frame | Read only. The rest offset in world space: the parent's world frame times `CFrame`. A parent bone counts with its pose. |
| TransformedWorldCFrame | [CFrame](datatypes.md#cframe) | The parent's frame | Read only. The posed bone in world space: the parent's world frame times `CFrame * Transform`. |
| WorldPosition | [Vector3](datatypes.md#vector3) | The parent's position | Read only. The position of `WorldCFrame`. |

```lua
local hand = workspace.Dummy.RootPart.Shoulder.Elbow.Hand
print("Hand rests at", hand.WorldPosition)
print("Hand is posed at", hand.TransformedWorldCFrame.Position)
```

It adds no methods or events.
