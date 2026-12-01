# Workspace

Workspace holds the 3D world.

- **Inherits:** [BaseInstance](BaseInstance.md) › [ServiceInstance](ServiceInstance.md) › **Workspace**
- **Service:** get it with `game:GetService("Workspace")`. Services can't be created, reparented, cloned or destroyed.
- **Scope:** Game: game (client) scripts only. Each scene tree has one.

Parts inside it are drawn, simulated and found by raycasts and overlap queries. It exists in scene trees, so it runs on the client. The `workspace` global refers to it.

Also has everything from [ServiceInstance](ServiceInstance.md): the properties, methods and events of ServiceInstance and the classes above it work on Workspace too. They are listed on those pages and not repeated here. Workspace adds no events of its own.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Gravity | `number` | `196.2` | Downward acceleration used by physics, in studs per second squared. |
| Wind | [Vector3](../datatypes.md#vector3) | `Vector3.new(0, 0, 0)` | Wind velocity in studs per second. Sways voxel blades, and pushes parts that have a [PhysicsObject](PhysicsObject.md). |
| DefaultCameraType | [Enum.CameraType](../enums.md#cameratype) | `Enum.CameraType.Freecam` | The CameraType the current camera gets when the scene starts running (in Play and in the player), before any script runs. Set it to `Scriptable` for games that control the camera from scripts, so the free camera never takes over the first frame. Studio's editor view is not affected. |
| CurrentCamera | [Camera](Camera.md)`?` | a Camera in Workspace | The camera the game view renders from. When a scene loads without one, the engine uses the first Camera in Workspace, or creates one. |

## Methods

| Method | Description |
| --- | --- |
| [Raycast](#raycast)`(origin: Vector3, direction: Vector3, params: RaycastParams?): RaycastResult?` | Casts a ray from `origin` along `direction` and returns the closest hit, or `nil`. |
| [BulkRaycastAsync](#bulkraycastasync)`(rays: { Ray \| RaycastRay }, params: RaycastParams?): { RaycastResult? }` | *Yields.* Casts many rays at once and returns a table with one entry per ray, in the same order: the [RaycastResult](../datatypes.md#raycastresult) of the closest hit, or `nil` when that ray hits nothing. |
| [GetPartBoundsInBox](#getpartboundsinbox)`(cframe: CFrame, size: Vector3, params: OverlapParams?): { BasePart }` | *Yields.* Returns the parts whose bounds overlap a box with the given center and rotation (`cframe`) and `size`. |
| [GetPartBoundsInRadius](#getpartboundsinradius)`(position: Vector3, radius: number, params: OverlapParams?): { BasePart }` | *Yields.* Returns the parts whose bounds overlap a sphere at `position` with `radius`. |
| [GetPartsInPart](#getpartsinpart)`(part: BasePart, params: OverlapParams?): { BasePart }` | *Yields.* Returns the parts that overlap `part`. |

### Raycast

```lua
Workspace:Raycast(origin: Vector3, direction: Vector3, params: RaycastParams?): RaycastResult?
```

Casts a ray from `origin` along `direction` and returns the closest hit, or `nil`. The length of `direction` is the maximum distance. Only [BaseParts](BasePart.md) inside Workspace are tested. Mesh parts are tested against their triangles. Parts with `Transparency` of 1 or more are skipped unless `params.IncludeTransparent` is true. Parts with `CanQuery` set to false are skipped. A Union is never returned itself; the parts inside it are tested instead.

`Raycast` runs immediately and never yields. It uses a bounding volume hierarchy of the parts that is cached per Workspace and updated incrementally as parts move or are added and removed, so the cost of a ray grows with the parts near it rather than with the size of the world.

```lua
local result = workspace:Raycast(Vector3.new(0, 50, 0), Vector3.new(0, -100, 0))
if result then
	print(result.Instance.Name, result.Position, result.Distance)
end
```

### BulkRaycastAsync

```lua
Workspace:BulkRaycastAsync(rays: { Ray | RaycastRay }, params: RaycastParams?): { RaycastResult? }
```

*Yields.*

Casts many rays at once and returns a table with one entry per ray, in the same order: the [RaycastResult](../datatypes.md#raycastresult) of the closest hit, or `nil` when that ray hits nothing. Each ray is a [Ray](../datatypes.md#ray) or a table with `Origin` and `Direction`, and the length of `Direction` is that ray's maximum distance. `params` applies to every ray. Every result is exactly what `Raycast` returns for the same ray, voxel terrain included.

On the client the rays are traced on the GPU in a compute shader against the same bounding volume hierarchy `Raycast` uses. The calling script yields until the result comes back, usually two or three frames later, and the rest of the game keeps running. Rays the GPU can't settle exactly (mesh parts, grazing hits, hits that are nearly tied) are finished on a background thread with the same code `Raycast` runs. Without a GPU (on the server and in headless tools), for batches of fewer than 64 rays, and for scenes other than the one on screen, the whole batch runs on background threads instead. The result describes the parts as they were when the batch was prepared, right after the call.

Use it for many rays whose answers can wait a frame, such as sensors, AI line-of-sight checks or audio probes. Use `Raycast` when you need the answer now.

```lua
local origin = Vector3.new(0, 5, 0)
local rays = {}
for i = 1, 360 do
	local angle = math.rad(i)
	rays[i] = Ray.new(origin, Vector3.new(math.cos(angle), 0, math.sin(angle)) * 100)
end
local results = workspace:BulkRaycastAsync(rays)
for i = 1, #rays do
	local result = results[i]
	if result then
		print(i, result.Instance.Name, result.Distance)
	end
end
```

Results can have `nil` holes, so loop over the rays (`for i = 1, #rays`) rather than using `#results` or `ipairs(results)`.

### GetPartBoundsInBox

```lua
Workspace:GetPartBoundsInBox(cframe: CFrame, size: Vector3, params: OverlapParams?): { BasePart }
```

*Yields.*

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

*Yields.*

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

*Yields.*

Returns the parts that overlap `part`. The part's own bounds are used as the query volume, and the part itself is never returned. It yields like `GetPartBoundsInBox`.

```lua
local zone = workspace.Zone
local inside = workspace:GetPartsInPart(zone)
print(#inside, "parts in the zone")
```

## Example

```lua
workspace.Gravity = 50
workspace.CurrentCamera.FieldOfView = 60
```

## See also

- [Workspace guide](../services/Workspace.md)
