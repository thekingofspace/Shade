Holds the voxel terrain of the current scene.

See [Voxels](../voxels.md) for chunks, graphs, materials and a full example.

VoxelService exists in scene trees only, so it runs on the client. It is hidden in Studio's Explorer. Voxels are made from code while the game runs, are never saved, and are deleted when the scene switches.

## Properties

### VoxelSize

Studs per voxel (0.25 to 8). Smaller voxels show more detail and cost more. Changing it clears all voxels.

## Methods

### NewChunk

Makes a [VoxelChunk](VoxelChunk.md) parented to VoxelService. Nothing is drawn until you call `Draw`.

```lua
local VoxelService = game:GetService("VoxelService")
local rock = VoxelService:NewChunk(Vector3.new(0, 10, 0), Vector3.new(20, 20, 20))
rock.Shape = Enum.VoxelShape.Ball
rock.Jaggedness = 0.3
VoxelService:Draw(rock)
```

### NewGraph

Makes a [VoxelGraph](VoxelGraph.md) parented to VoxelService.

### Draw [yields]

Adds a chunk or every chunk of a graph to the voxels. It yields until the field is updated. Meshes and collision follow a moment later. Drawing over existing voxels adds to them.

### Remove [yields]

Empties a box of voxels. `position` is the box center. It yields.

```lua
VoxelService:Remove(Vector3.new(0, 5, 0), Vector3.new(10, 10, 10))
```

### Warp [yields]

Pushes voxels in a sphere with a soft edge. A positive `amount` builds up (in studs), a negative one digs. New voxels get `material`, or keep the material that was there. It yields.

```lua
VoxelService:Warp(Vector3.new(0, 2, 0), 5, 3, workspace.Materials.Dirt)
VoxelService:Warp(Vector3.new(10, 2, 0), 4, -4)
```

### Smooth [yields]

Softens bumps in a sphere. `strength` is 0 to 1 (default 0.5). It yields.

### Clear [yields]

Removes all voxels. It yields.

### ReplaceMaterial [yields]

Gives every voxel that uses `from` the Material `to` instead, without redrawing. Blades and waves stay. Returns how many material slots changed. It yields. Use it for seasons, like swapping grass for snow. To only recolor, change the Material's `Color` instead; voxels follow it right away.

### GetMaterial

Returns the Material of the voxels at `position`, or `nil` when the spot is empty or has no material.

### IsSolid

Returns whether `position` is inside the voxels.

### GetWaterLevel [yields]

Returns the height of the water surface above or below `position`, including the waves at this moment, or `nil` when there is no water there. It yields.

```lua
local level = VoxelService:GetWaterLevel(workspace.Buoy.Position)
if level and workspace.Buoy.Position.Y < level then
	print("under water")
end
```

### AddFoam

Adds foam to the water in a circle. `amount` is how thick it is: 1 (the default) is solid white in the middle, smaller values are patchy. It spreads and fades over a few seconds like a wake. Only the area around the camera keeps foam. See [Water](../voxels.md#water).

### GetFoam

Returns how much foam is on the water at `position`, from 0 to 1. Foam doesn't depend on height, so only X and Z of `position` are used. It is 0 outside the foam area around the camera.

### Raycast

Casts a ray against voxels only. Returns the hit position, the surface normal and the Material, or `nil`. The length of `direction` is the maximum distance. `workspace:Raycast` also hits voxels.

## Events

### Splash(part, position, speed)

Fires when a part with a [PhysicsObject](PhysicsObject.md) drops into water faster than 8 studs per second. Passes the part, the point where it hit the surface and its downward speed. The water also gets a ring of foam.

```lua
VoxelService.Splash:BindAction("spray", function(part, position, speed)
	print(part.Name, "hit the water at", speed)
end)
```
