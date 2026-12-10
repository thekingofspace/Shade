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

The model's `PrimaryPart` is the root of the rig and must be anchored. An animation track targets a name. If a [Bone](#bone) in the model has that name, the track poses the bone, and every part inside the bone follows it. Otherwise the track moves the part with that name directly, relative to the root part; FBX clips work this way (see [FBX animations](#fbx-animations)). When every track has stopped, bones and parts go back to their rest pose.

## Animation

Points at an animation file. Pass it to [`Animator:LoadAnimation`](#loadanimation). Inherits from [BaseInstance](instance.md#baseinstance).

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| AnimationId | `AssetRef?` | `nil` | The animation asset: a `.shadanim` file made in Studio's animation editor, or a clip inside an FBX file written as `Model.fbx#anim:ClipName`. Loading an `.fbx` from [FileStorage](services/FileStorage.md) gives you an Animation for each of its clips. See [FBX animations](#fbx-animations). |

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

## FBX animations

Animation clips stored in an FBX file play straight from the file, with no conversion. They move the MeshParts that Studio or FileStorage builds from the same file. To bring the model in, see [FBX models](../models.md#fbx-models).

### Clips in an FBX file

- Each animation stack (take) in the file is one clip. The clip's name is the stack's name exactly as stored in the file, including any prefix your exporter adds.
- A clip runs from the stack's start time to its end time. Shade samples it at 30 frames per second and blends linearly between the samples. Clips longer than 600 seconds are cut at 600 seconds.
- Stacks with no length, or that don't animate any object, are left out.
- Only the movement of objects is read: position, rotation and scale. Other animated values, such as blend shapes, are ignored.

In Studio's Assets panel, an `.fbx` row expands to list its meshes and its clips. Hover a clip to see its AnimationId, or right-click it (or the file's **Copy AnimationId** submenu) to copy it. From a script, list the Animations that [FileStorage](services/FileStorage.md) makes from the file:

```lua
local imported = game:GetService("FileStorage"):LoadAsync("models/Robot.fbx")
for _, child in imported:GetChildren() do
	if child:IsA("Animation") then
		print(child.Name)
	end
end
```

### Pointing an Animation at a clip

An [Animation](#animation)'s `AnimationId` is the file's path inside `assets/`, then `#anim:` and the clip name:

```lua
local walk = Instance.new("Animation")
walk.Name = "Walk"
walk.AnimationId = game:GetService("AssetService"):GetAsset("models/Robot.fbx#anim:Walk")
```

- `GetAsset` checks that the file exists, but not the clip. A wrong clip name makes `LoadAnimation` raise `models/Robot.fbx has no animation named Walk`.
- The Animations in the Folder that FileStorage loads already have their `AnimationId` set. Pass them to `LoadAnimation` as they are.
- In Studio, select an Animation, press its AnimationId field and click a clip: in that pick mode every `.fbx` file in the Assets panel opens into its clips, and clicking one sets `path#anim:Clip`.

### Setting up the model

A clip needs the Model built from the same file, with an AnimationController and an Animator added:

```text
Model "Robot"           PrimaryPart = RootPart
├── RootPart            anchored
├── MeshPart "Body"
├── MeshPart "Arm"
├── AnimationController
│   └── Animator
└── Animation "Walk"    AnimationId = models/Robot.fbx#anim:Walk
```

In Studio, double-click the file in the Assets panel to insert the Model (see [Inserting a model in Studio](../models.md#inserting-a-model-in-studio)), then insert an AnimationController into the Model and an Animator into the AnimationController. A script can build the same thing from FileStorage's `LoadModel`, as in the example below.

### How a clip moves the model

- A clip has one track for each mesh that moves during it, named after the mesh. The track moves the MeshPart with that name. Meshes that don't move get no track.
- A mesh moves when its own object moves or when any object above it in the file's hierarchy does. Animating an empty object or a bone moves the meshes under it, so rigid meshes parented to bones follow those bones.
- Each track holds the mesh's movement relative to the `RootPart` Shade builds at the bottom center of the mesh bounds, so the clip reproduces the file's motion exactly wherever the file's origin is. Shade applies it in the frame of the model's `PrimaryPart`, so you can move and turn the whole model while it plays. Making a different part the `PrimaryPart` moves the pivot the clip turns around.
- Animated scale changes the part's `Size`.
- Tracks never pose [Bone](#bone) instances. FBX bones don't become Bones. A mesh bent by an armature (a skinned mesh) gets no track; the clip bends it on the GPU instead, see [Skinned meshes](#skinned-meshes).
- FBX clips have `Looped` on, `Priority` `"Movement"`, and no events: `KeyframeReached` and marker signals never fire, and `GetTimeOfKeyframe` raises an error.
- The first time a loaded clip targets a part, the Animator records the part's offset from the `PrimaryPart` and its `Size`. When every track has stopped, it puts the part back there.

### Skinned meshes

A skinned mesh is bent by the bones of an armature: each vertex follows up to four bones by weight. Shade reads the weights and the bind pose from the FBX file, and while a clip from the same file plays, the GPU bends the mesh every frame. A playing character costs tens of microseconds of main-thread time however many vertices it has (24 characters of 15,000 triangles each add about 1.5 ms per frame), which is far cheaper than moving the vertices of an [EditableMesh](editable.md#editablemesh) from a script.

- The skinned MeshPart itself doesn't move: its `CFrame`, `Size` and the rest of its properties keep their values, and only the drawn mesh bends. Move or turn the model to move the character.
- Several clips blend by weight and priority like other tracks, starting from the bind pose. When every clip has stopped, the mesh goes back to its bind pose.
- A clip bends the mesh only if it moves at least one of the mesh's bones; otherwise it treats the mesh like any other.
- Collisions, raycasts, `GetTriangles`, Highlights, PostProcessingVolume masks and Shadable overlays use the bind pose.
- A mesh with more than 256 bones isn't bent and shows its bind pose.
- Only clips stored in the same FBX file as the mesh bend it. A clip from an animation-only file (for example `Robot@Run.fbx`) doesn't.

### Playing an FBX clip

This script loads `assets/models/Robot.fbx`, places its model in the world, adds the animation objects and plays the `Walk` clip:

```lua
local FileStorage = game:GetService("FileStorage")
local AssetService = game:GetService("AssetService")

local imported = FileStorage:LoadAsync("models/Robot.fbx")
local robot = imported:FindFirstChild("LoadModel")
robot.Name = "Robot"
robot:PivotTo(CFrame.new(0, 0, 0))
robot.Parent = workspace

local controller = Instance.new("AnimationController")
controller.Parent = robot
local animator = Instance.new("Animator")
animator.Parent = controller

local walk = Instance.new("Animation")
walk.Name = "Walk"
walk.AnimationId = AssetService:GetAsset("models/Robot.fbx#anim:Walk")
walk.Parent = robot

local track = animator:LoadAnimation(walk)
track.DidLoop:BindAction("steps", function()
	print("Finished a walk cycle")
end)
track:Play(0.2)
```

For a model already in the scene, with its Animation saved next to it:

```lua
local robot = workspace:WaitForChild("Robot")
local animator = robot:WaitForChild("AnimationController"):WaitForChild("Animator")
local wave = animator:LoadAnimation(robot:WaitForChild("Wave"))
wave.Looped = false
wave:Play()
```

### Editing FBX clips

Studio's [animation editor](../studio.md#animation-editor) only opens `.shadanim` files and keys Bones. It can't open, edit or convert an FBX clip, and there is no way to save one as `.shadanim`. Change the clip in your modeling tool and export the FBX again. Shade doesn't reload a changed FBX file, so restart Studio afterwards.

### Problems with FBX clips

| Problem | What to check |
| --- | --- |
| `LoadAnimation` raises "... has no animation named ..." | The name after `#anim:` must match the clip's name exactly, case included. List the names as shown in [Clips in an FBX file](#clips-in-an-fbx-file). |
| `LoadAnimation` raises an error about the Animator, the `PrimaryPart` or anchoring | The Animator must be inside an AnimationController inside the Model, and the Model's `PrimaryPart` must be anchored. Models inserted from an FBX file have an anchored `RootPart` as their `PrimaryPart`. |
| The track plays but nothing moves | Tracks find MeshParts by name, so renamed parts aren't moved. Parts inside a Bone follow the Bone instead. A skinned mesh bends instead of moving; see [Skinned meshes](#skinned-meshes). |
| Pieces move too far or not far enough after scaling the model | Movement in a clip is in the file's own studs and doesn't scale with the Model. Get the size right in the export. If you do set the Model's `Scale`, set it before the first `LoadAnimation`, because the Animator keeps the offsets and sizes it recorded then. |
| The model is far too big or too small | The file's unit is converted at 1 stud = 0.28 m. See [Units, axes and size](../models.md#units-axes-and-size). |
| The model walks off and jumps back each loop | There is no root motion. The `PrimaryPart` never moves, so a clip that moves the whole model only carries the pieces away from it. Export the clip in place, and move the model from a script, for example with `PivotTo`. |
| The clip shouldn't repeat | FBX clips loop. Set `track.Looped = false` before `Play`. |
