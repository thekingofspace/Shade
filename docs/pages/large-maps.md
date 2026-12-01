# Large maps

A map with tens of thousands of parts costs the GPU on every frame, even when most of it is far away. A [NaniteGroup](api/classes/NaniteGroup.md) lowers the detail of its parts with distance, so far-off parts cost a fraction of what close ones do, and you decide how fast that happens.

## Setting up a group

1. Insert a **NaniteGroup** into Workspace (the insert menu lists it under Rendering).
2. Move the map's parts into it. Folders and Models inside it are fine; every BasePart below it is a member.
3. Set `Tracker` to the part the player is, usually the character's root part. Leave it empty to measure from the camera instead, which is also what Studio does while you edit.

That's enough to start: parts within `FullQualityDistance` (64 studs) draw normally, and detail falls off until `LowestQualityDistance` (1024 studs).

```lua
local map = workspace.Map
map.Tracker = workspace.Character.Root
```

A NaniteGroup is a Model, so you can pivot and scale it like one, in scripts or with Studio's handles after selecting it in the Explorer. Clicking a part in the viewport still selects just that part, so the map stays editable.

## What gets cheaper

At each lower level:

- **Blocks and wedges** drop the faces the tracker can't see, and at the lowest levels keep only the one or two faces that show most. A cube can end up as a single square.
- **Balls and cylinders** use fewer sides; at low levels they also drop the half the tracker can't see.
- **MeshParts and EditableMeshes** switch to simplified copies of their mesh, built in the background and shared by every part using the same mesh.
- Below `ShadowCutoff`, parts stop casting shadows, and past `CullDistance` they aren't drawn at all.

Near the tracker nothing changes, and at the first lower level faces only disappear where the tracker can't see them. The lowest levels drop visible faces on purpose, which is what makes far-away parts so cheap. Plain anchored parts are still merged into static batches; when an area's level changes its batch is rebuilt in place.

Nothing here touches gameplay: collisions, raycasts, `Touched` and area queries always use the full shapes, unless you opt mesh parts into simplified collision (see [Hitboxes](#hitboxes)).

## Tuning how distance affects quality

| To | Change |
| --- | --- |
| Keep full detail farther out | `FullQualityDistance` |
| Reach the lowest detail sooner or later | `LowestQualityDistance` |
| Shape the drop | `Falloff` (`Linear`, `Smooth`, `Exponential`), or `Custom` with your own `QualityCurve` |
| Never go below some detail | `MinimumQuality` |
| More or fewer steps | `Levels` (2 to 8) |
| Stop flicker at level edges | `Hysteresis` (studs) |
| Let meshes or primitives degrade later | `MeshDistanceScale`, `PrimitiveDistanceScale` |
| Keep big parts detailed longer | `SizeFactor` (and `SizeReference`) |
| Spend less time checking | `UpdateInterval` |
| Pin the whole map to one quality, e.g. a graphics setting | `ManualQuality` (`-1` = automatic) |

`GetQualityAt(distance)` shows what the curve gives at a distance, and `GetQuality(part)` what a part is drawn at right now.

A low-end graphics option can be as small as:

```lua
local function setGraphics(level)
	local map = workspace.Map
	if level == "Low" then
		map.LowestQualityDistance = 400
		map.CullDistance = 1200
		map.ShadowCutoff = 0.7
	else
		map.LowestQualityDistance = 1024
		map.CullDistance = 0
		map.ShadowCutoff = 0.25
	end
end
```

## Per-part control

Give a part a `NaniteQuality` attribute (0 to 1) to fix its quality, or `NaniteIgnore = true` to take it out of the group so it always draws in full, with its shadow, and is never culled. `map:SetPartQuality(part, quality)` and `map:SetPartIgnored(part, true)` set them from scripts.

```lua
map:SetPartIgnored(workspace.Map.Landmark, true)
map:SetPartQuality(workspace.Map.Background.Mountain, 0.2)
```

## Starting low

`DefaultQuality` is the quality members use before they are first checked, which is also the quality they enter the group at. Set it low and a big map appears cheaply, then sharpens around the tracker over the next `UpdateInterval`.

It also decides what a group in [RenderedStorage](api/services/RenderedStorage.md) prepares. RenderedStorage normally prepares parts at full detail; with a lower `DefaultQuality` it builds the low-detail versions instead, so moving the group into Workspace shows them on the very first frame:

```lua
local storage = game:GetService("RenderedStorage")
local city = storage.City
city.DefaultQuality = 0.1
storage:WaitForPreload()
city.Parent = workspace
```

## Hitboxes

By default a NaniteGroup never changes collision. On maps with many detailed meshes, physics can be trimmed too: set `UseOriginalHitbox` to `false` and MeshPart and EditableMesh members collide with a simplified mesh at `CollisionQuality`. That quality is fixed, so collision doesn't change as the player moves around. Primitive parts always keep their exact shape, and raycasts keep using the full mesh.

## Tips

- One group per region works well; nested groups each use their own settings, and a part belongs to its innermost group.
- Anchored, plain-colored parts are the cheapest: they batch, and blocks lose faces.
- Detail is decided per 32-stud area, so one giant part (a baseplate) keeps its whole area detailed when the tracker stands on it. Split very large floors into tiles if you want the far tiles to drop detail.
