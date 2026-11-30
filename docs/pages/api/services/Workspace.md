# Workspace

Workspace holds the 3D world. Parts inside it are drawn, simulated and found by raycasts and overlap queries. It exists in scene trees, so it runs on the client. The `workspace` global refers to it.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Gravity | number | `196.2` | Downward acceleration used by physics, in studs per second squared. |
| Wind | [Vector3](../datatypes.md#vector3) | `Vector3.new(0, 0, 0)` | Wind velocity in studs per second. Sways voxel blades, and pushes parts that have a [PhysicsObject](../world.md#physicsobject). |
| CurrentCamera | [Camera](../world.md#camera)? | a Camera in Workspace | The camera the game view renders from. When a scene loads without one, the engine uses the first Camera in Workspace, or creates one. |
| DefaultCameraType | [Enum.CameraType](../enums.md#cameratype) | `Freecam` | The CameraType the current camera gets when the scene starts running (in Play and in the player), before any script runs. Set it to `Scriptable` for games that control the camera from scripts, so the free camera never takes over the first frame. Studio's editor view is not affected. |

```lua
workspace.Gravity = 50
workspace.CurrentCamera.FieldOfView = 60
```

## Methods

### Raycast

```lua
Workspace:Raycast(origin: Vector3, direction: Vector3, params: RaycastParams?): RaycastResult?
```

Casts a ray from `origin` along `direction` and returns the closest hit, or `nil`. The length of `direction` is the maximum distance. Only [BaseParts](../world.md#basepart) inside Workspace are tested. Mesh parts are tested against their triangles. Parts with `Transparency` of 1 or more are skipped unless `params.IncludeTransparent` is true. Parts with `CanQuery` set to false are skipped. A Union is never returned itself; the parts inside it are tested instead.

```lua
local result = workspace:Raycast(Vector3.new(0, 50, 0), Vector3.new(0, -100, 0))
if result then
	print(result.Instance.Name, result.Position, result.Distance)
end
```

### GetPartBoundsInBox

```lua
Workspace:GetPartBoundsInBox(cframe: CFrame, size: Vector3, params: OverlapParams?): { BasePart }
```

Returns the parts whose bounds overlap a box with the given center and rotation (`cframe`) and `size`. Each part is treated as its bounding box, or as a sphere when its shape is `Ball`. Parts with `CanQuery` set to false are skipped.

The test runs on the GPU in a compute shader, batched with every other area query made in the same frame. The calling script yields until the result comes back, usually the next frame, and the rest of the game keeps running. Without a GPU (on the server and in headless tools) the same test runs on a background thread instead. The result describes the parts as they were when the query was made.

```lua
local parts = workspace:GetPartBoundsInBox(CFrame.new(0, 5, 0), Vector3.new(10, 10, 10))
for _, part in parts do
	print(part.Name)
end
```

### GetPartBoundsInRadius

```lua
Workspace:GetPartBoundsInRadius(position: Vector3, radius: number, params: OverlapParams?): { BasePart }
```

Returns the parts whose bounds overlap a sphere at `position` with `radius`. Parts are treated the same way as in `GetPartBoundsInBox`, and it yields the same way.

```lua
local params = OverlapParams.new()
params.MaxParts = 5
local nearby = workspace:GetPartBoundsInRadius(Vector3.new(0, 3, 0), 12, params)
```

### GetPartsInPart

```lua
Workspace:GetPartsInPart(part: BasePart, params: OverlapParams?): { BasePart }
```

Returns the parts that overlap `part`. The part's own bounds are used as the query volume, and the part itself is never returned. It yields like `GetPartBoundsInBox`.

```lua
local zone = workspace.Zone
local inside = workspace:GetPartsInPart(zone)
print(#inside, "parts in the zone")
```

## RaycastParams

Options for `Raycast`. Create one with `RaycastParams.new()`. It is a plain table, so you can set its fields directly.

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| FilterDescendantsInstances | { Instance } | `{}` | Instances to filter. A part matches when it is in the list or is a descendant of an entry. |
| FilterType | string | `"Exclude"` | `"Exclude"` skips matching parts. `"Include"` tests only matching parts. `"Blacklist"` and `"Whitelist"` are accepted as other names for them. |
| RespectCanCollide | boolean | `false` | When true, parts with `CanCollide` set to false are skipped. |
| IncludeTransparent | boolean | `false` | When true, fully transparent parts can be hit. |

```lua
local params = RaycastParams.new()
params.FilterDescendantsInstances = { workspace.Player }
params.RespectCanCollide = true
local result = workspace:Raycast(origin, direction, params)
```

## RaycastResult

The table `Raycast` returns when it hits something.

| Name | Type | Description |
| --- | --- | --- |
| Instance | [BasePart](../world.md#basepart) | The part that was hit. |
| Position | [Vector3](../datatypes.md#vector3) | The hit point in world space. |
| Normal | [Vector3](../datatypes.md#vector3) | The surface normal at the hit point. |
| Distance | number | Distance from the origin to the hit point. |

## OverlapParams

Options for `GetPartBoundsInBox`, `GetPartBoundsInRadius` and `GetPartsInPart`. Create one with `OverlapParams.new()`.

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| FilterDescendantsInstances | { Instance } | `{}` | Instances to filter, the same way as in RaycastParams. |
| FilterType | string | `"Exclude"` | `"Exclude"` or `"Include"`. |
| RespectCanCollide | boolean | `false` | When true, parts with `CanCollide` set to false are skipped. |
| MaxParts | number | `0` | Stop after this many parts. `0` means no limit. |
| CollisionGroup | string | `"Default"` | Only return parts whose collision group collides with this group. An empty string turns the check off. See [PhysicsService](PhysicsService.md). |

When you call a query without params, or leave `CollisionGroup` out of your own table, no collision group filter is applied. Unions are never returned themselves; the parts inside them are tested instead.

```lua
local params = OverlapParams.new()
params.CollisionGroup = "Players"
params.FilterDescendantsInstances = { workspace.Ignore }
local hits = workspace:GetPartBoundsInRadius(Vector3.zero, 20, params)
```
