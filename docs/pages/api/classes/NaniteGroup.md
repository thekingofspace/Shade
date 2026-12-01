# NaniteGroup

A [Model](Model.md) that draws its parts with less detail the farther they are from one tracked part, for large maps.

- **Inherits:** [BaseInstance](BaseInstance.md) › [Model](Model.md) › **NaniteGroup**
- **Creatable:** `Instance.new("NaniteGroup")`. Studio's Insert menu lists it under Rendering.

Every [BasePart](BasePart.md) inside the group is a member: [Part](Part.md) shapes, [MeshPart](MeshPart.md) and [EditableMesh](EditableMesh.md). With groups inside groups, a part belongs to the innermost one. Quality comes from the distance between each member and the `Tracker` part. When `Tracker` is `nil`, the distance is measured from `workspace.CurrentCamera` instead.

A NaniteGroup only changes how parts are drawn. Physics, `workspace:Raycast`, area queries and `Touched` always use the original shapes. The one exception is mesh collision, which you can opt into with `UseOriginalHitbox` (see [Hitboxes](#hitboxes)).

Because it is a Model, a NaniteGroup has a pivot and a scale: `GetPivot`, `PivotTo`, `ScaleTo`, `WorldPivot` and `PrimaryPart` work exactly as on a Model, and Studio's pivot and scale handles move and scale the whole group when you select it in the Explorer. Clicking one of its parts in the viewport selects that part, not the whole group, so a map stays editable. Moving or scaling the group moves its parts, and their detail follows their new distance on the next update. See [Large maps](../../large-maps.md) for a walkthrough.

Also has everything from [Model](Model.md): the properties, methods and events of Model and the classes above it work on NaniteGroup too. They are listed on those pages and not repeated here. NaniteGroup adds no events of its own.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Enabled | `boolean` | `true` | Turns the group off. Disabled members draw at full quality with their own shadows. |
| Tracker | [BasePart](BasePart.md)`?` | `nil` | The part distances are measured from, usually the player's character root. When `nil` (the default), the current camera is used. Only a BasePart can be assigned. |
| UpdateInterval | `number` | `0.25` | Seconds between two quality checks of the same member. Checks are spread over the interval so a big map never re-evaluates everything in one frame. `0` checks every member every frame. A member that moves takes on the detail of the area it moved into right away. |
| ManualQuality | `number` | `-1` | `-1` (the default) means automatic: quality follows distance. A value from 0 to 1 forces that quality on every member, whatever the distance. `CullDistance` and `FaceCulling` still apply. |
| FullQualityDistance | `number` | `64` | Members closer than this many studs draw at full quality. |
| LowestQualityDistance | `number` | `1024` | At and beyond this distance members reach their lowest quality (`MinimumQuality`). |
| Falloff | [Enum.QualityFalloff](../enums.md#qualityfalloff) | `Enum.QualityFalloff.Smooth` | How quality falls between `FullQualityDistance` and `LowestQualityDistance`: `Linear`, `Smooth` (slow at both ends, the default), `Exponential` (drops fast, then flattens) or `Custom`, which uses `QualityCurve`. |
| QualityCurve | [NumberSequence](../datatypes.md#numbersequence) | `NumberSequence with 2 keypoints` | Used when `Falloff` is `Custom`: quality (the keypoint values, 0 to 1) over the normalized distance between `FullQualityDistance` (time 0) and `LowestQualityDistance` (time 1). The default goes straight from 1 to 0. |
| Hysteresis | `number` | `8` | Studs a member must move past a level boundary (or `CullDistance`) before it switches. Stops parts from flickering between two levels when the tracker stands near a boundary. |
| CullDistance | `number` | `0` | Members farther than this are not drawn at all. `0` (the default) never hides anything. |
| PrimitiveDistanceScale | `number` | `1` | Multiplies every distance setting for Part shapes. `2` keeps primitives at each quality twice as far. |
| MeshDistanceScale | `number` | `1` | Multiplies every distance setting for MeshParts and EditableMeshes, so meshes can degrade later (or sooner) than primitives. |
| SizeFactor | `number` | `0` | How much a part's size stretches its distances. Each member's distances are multiplied by `(diameter / SizeReference) ^ SizeFactor`, where the diameter is the part's bounding diameter rounded to a power of two, limited to 1/64 to 64 times. `0` (the default) ignores size; `1` keeps a part twice as big at each quality twice as far, so buildings outlast pebbles. |
| SizeReference | `number` | `4` | The diameter, in studs, that `SizeFactor` treats as normal size. |
| Levels | `number` | `4` | How many detail steps there are, from 2 to 8. Level 0 is full detail and the last level is the lowest. Quality is split evenly between them. |
| MinimumQuality | `number` | `0` | The lowest quality distance can bring members to, from 0 to 1. |
| DefaultQuality | `number` | `1` | Quality used before a member has been checked: when the scene starts, when a part enters the group, and for groups in [RenderedStorage](../services/RenderedStorage.md), which prepare this quality ahead of time. `1` (the default) starts everything at full detail; a low value makes a map start cheap and refine as its members are checked. |
| ShadowCutoff | `number` | `0.25` | Members drawn at a level whose quality is below this stop casting shadows. `0` keeps every shadow. |
| LowestMeshDetail | `number` | `0.1` | The share of a mesh's triangles kept at the lowest level, from 0.01 to 1. Levels in between keep a share that shrinks evenly from 1 to this. |
| FaceCulling | `boolean` | `true` | Lets primitives drop faces that point away from the tracker at lower levels (see [What each level does](#what-each-level-does)). Off, primitives only lose resolution. |
| AffectPrimitives | `boolean` | `true` | Whether Part shapes are members. Off, they draw normally. |
| AffectMeshes | `boolean` | `true` | Whether MeshParts and EditableMeshes are members. Off, they draw normally. |
| UseOriginalHitbox | `boolean` | `true` | `true` (the default) keeps every member's collision exactly as it is. `false` gives MeshPart and EditableMesh members a simplified collision mesh at `CollisionQuality`. Primitives always keep their exact box, ball, cylinder or wedge collider. |
| CollisionQuality | `number` | `0.5` | Quality of the simplified collision meshes used while `UseOriginalHitbox` is `false`, from 0 to 1. It is fixed, so collision never changes as the tracker moves. |

## Methods

| Method | Description |
| --- | --- |
| [GetQuality](#getquality)`(part: BasePart): number` | Returns the quality (0 to 1) the part is drawn at: `DefaultQuality` before its first check, its distance quality afterwards, or its own `NaniteQuality`. |
| [GetLevel](#getlevel)`(part: BasePart): number` | Returns the level the part is drawn at, 0 being full detail. |
| [GetQualityAt](#getqualityat)`(distance: number): number` | Returns the quality the group's curve gives at `distance` studs, before levels, size and kind scales. |
| [GetDistance](#getdistance)`(part: BasePart): number` | Returns the distance from the tracker (or the camera) to the part, or `math.huge` when there is neither. |
| [GetMembers](#getmembers)`(): { BasePart }` | Returns the parts this group controls: its BaseParts, minus those in nested groups and those with `NaniteIgnore`. |
| [Refresh](#refresh)`(): ()` | Checks every member on the next frame instead of waiting for `UpdateInterval`. |
| [SetPartQuality](#setpartquality)`(part: BasePart, quality: number?): ()` | Forces a member to draw at `quality` (0 to 1) whatever its distance, by setting its `NaniteQuality` attribute. |
| [GetPartQuality](#getpartquality)`(part: BasePart): number?` | Returns the part's `NaniteQuality` override, or `nil`. |
| [SetPartIgnored](#setpartignored)`(part: BasePart, ignored: boolean): ()` | `true` takes the part out of the group (it draws at full quality, with its own shadow, and is never culled) by setting its `NaniteIgnore` attribute; `false` removes the attribute. |

### GetQuality

```lua
NaniteGroup:GetQuality(part: BasePart): number
```

Returns the quality (0 to 1) the part is drawn at: `DefaultQuality` before its first check, its distance quality afterwards, or its own `NaniteQuality`. Ignored parts and parts of a disabled group return 1. Raises an error if the part isn't one of this group's members.

### GetLevel

```lua
NaniteGroup:GetLevel(part: BasePart): number
```

Returns the level the part is drawn at, 0 being full detail.

### GetQualityAt

```lua
NaniteGroup:GetQualityAt(distance: number): number
```

Returns the quality the group's curve gives at `distance` studs, before levels, size and kind scales.

### GetDistance

```lua
NaniteGroup:GetDistance(part: BasePart): number
```

Returns the distance from the tracker (or the camera) to the part, or `math.huge` when there is neither.

### GetMembers

```lua
NaniteGroup:GetMembers(): { BasePart }
```

Returns the parts this group controls: its BaseParts, minus those in nested groups and those with `NaniteIgnore`.

### Refresh

```lua
NaniteGroup:Refresh(): ()
```

Checks every member on the next frame instead of waiting for `UpdateInterval`.

### SetPartQuality

```lua
NaniteGroup:SetPartQuality(part: BasePart, quality: number?): ()
```

Forces a member to draw at `quality` (0 to 1) whatever its distance, by setting its `NaniteQuality` attribute. `nil` removes the override.

### GetPartQuality

```lua
NaniteGroup:GetPartQuality(part: BasePart): number?
```

Returns the part's `NaniteQuality` override, or `nil`.

### SetPartIgnored

```lua
NaniteGroup:SetPartIgnored(part: BasePart, ignored: boolean): ()
```

`true` takes the part out of the group (it draws at full quality, with its own shadow, and is never culled) by setting its `NaniteIgnore` attribute; `false` removes the attribute.

## How quality is worked out

The group splits its members into 32-stud cells and measures from the tracker to the nearest point of each cell (grown by the size of its largest part). That distance, divided by the member's kind and size scales, goes through the falloff curve to give a quality, and the quality picks a level: with `Levels = 4`, quality above 0.75 is level 0, above 0.5 level 1, above 0.25 level 2, and the rest level 3. `Hysteresis` keeps a cell on its level until it is that many studs past a boundary. Cells are re-checked every `UpdateInterval` seconds, a few per frame, and only parts whose level actually changed are redrawn.

## What each level does

Levels are mapped onto four detail tiers (tier 0 is the untouched part):

| Member | Tier 1 | Tier 2 | Tier 3 (lowest) |
| --- | --- | --- | --- |
| Block, Wedge (with `FaceCulling`) | faces turned away from the tracker are dropped | the two faces that show most | the single face that shows most |
| Ball | 18 × 10 sphere | 12 × 7, a tracker-facing two-thirds cap with `FaceCulling` | 8 × 5, cap with `FaceCulling` |
| Cylinder | 16 sides; with `FaceCulling`, hidden caps dropped | 10 sides; with `FaceCulling`, the side's back third dropped | 6 sides; with `FaceCulling`, only the side or only the facing cap |
| MeshPart, EditableMesh | simplified mesh | more simplified | `LowestMeshDetail` of the triangles |

At tier 1, faces are only dropped when the tracker can't see them from anywhere in their cell, with a safety margin, so nothing opens up. Tiers 2 and 3 drop faces the tracker can still see, on purpose; they are reached only far away, and never within `FullQualityDistance`. Simplified meshes keep the mesh's bounds and are built in the background, one per mesh and level, shared by every part that uses that mesh; until one is ready the part keeps the mesh it had. EditableMeshes are simplified again when you edit them. Parts with a texture keep their full primitive shape; textured MeshParts still get simplified meshes.

Static batching still works: members that join a 32-stud batch are merged at their current level, and when a cell's level changes its batch is rebuilt in place. Low-detail balls can be batched too.

## Per-part control

Two attributes on a member override the group:

| Attribute | Type | Effect |
| --- | --- | --- |
| `NaniteQuality` | number | Draws the part at this quality (0 to 1) whatever its distance. `CullDistance` and `FaceCulling` still apply. |
| `NaniteIgnore` | boolean | `true` takes the part out of the group: full quality, own shadow, never culled. |

`SetPartQuality` and `SetPartIgnored` set them for you. You can also set them in Studio's Properties panel.

## RenderedStorage

A group inside RenderedStorage isn't drawn, so its members are prepared at `DefaultQuality`: at `1` that's the normal full mesh, below `1` the low-detail meshes are built in advance. Moving the group into Workspace shows those prepared meshes on the first frame, and members refine from there as they are checked.

## Hitboxes

Rendering detail never changes collision unless you set `UseOriginalHitbox` to `false`. Then every MeshPart and EditableMesh member collides with a simplified mesh at `CollisionQuality` (anchored parts get a simplified triangle mesh, others a convex hull of it), built off the main thread and cached per mesh, size and detail. Raycasts and area queries keep using the full mesh either way.

## Example

```lua
local map = Instance.new("NaniteGroup")
map.Name = "Map"
map.FullQualityDistance = 96
map.LowestQualityDistance = 1500
map.Falloff = Enum.QualityFalloff.Custom
map.QualityCurve = NumberSequence.new({
	NumberSequenceKeypoint.new(0, 1),
	NumberSequenceKeypoint.new(0.3, 0.8),
	NumberSequenceKeypoint.new(1, 0),
})
map.MeshDistanceScale = 1.5
map.SizeFactor = 1
map.CullDistance = 3000
map.DefaultQuality = 0.2
map.Parent = workspace

for x = 0, 99 do
	for z = 0, 99 do
		local block = Instance.new("Part")
		block.Size = Vector3.new(4, 4, 4)
		block.Position = Vector3.new(x * 6, 2, z * 6)
		block.Anchored = true
		block.Parent = map
	end
end

local character = workspace:WaitForChild("Character")
map.Tracker = character:WaitForChild("Root")

local statue = map:FindFirstChild("Statue")
if statue then
	map:SetPartIgnored(statue, true)
end

map:PivotTo(CFrame.new(0, 0, 500))
print(map:GetQuality(map:GetMembers()[1]))
```
