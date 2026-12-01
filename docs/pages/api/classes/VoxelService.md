# VoxelService

Holds the voxel terrain of the current scene.

- **Inherits:** [BaseInstance](BaseInstance.md) › [ServiceInstance](ServiceInstance.md) › **VoxelService**
- **Service:** get it with `game:GetService("VoxelService")`. Services can't be created, reparented, cloned or destroyed.
- **Scope:** Game: game (client) scripts only. Each scene tree has one.
- **Hidden:** Studio's Explorer doesn't show it.

See [Voxels](../voxels.md) for chunks, graphs, materials and a full example.

VoxelService exists in scene trees only, so it runs on the client. It is hidden in Studio's Explorer. Voxels are made from code while the game runs, are never saved, and are deleted when the scene switches.

Also has everything from [ServiceInstance](ServiceInstance.md): the properties, methods and events of ServiceInstance and the classes above it work on VoxelService too. They are listed on those pages and not repeated here.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| VoxelSize | `number` | `1` | Studs per voxel (0.25 to 8). Smaller voxels show more detail and cost more. Changing it clears all voxels. *Not saved.* |

## Methods

| Method | Description |
| --- | --- |
| [NewChunk](#newchunk)`(position: Vector3, size: Vector3): VoxelChunk` | Makes a [VoxelChunk](VoxelChunk.md) parented to VoxelService. |
| [NewGraph](#newgraph)`(): VoxelGraph` | Makes a [VoxelGraph](VoxelGraph.md) parented to VoxelService. |
| [Draw](#draw)`(target: VoxelChunk \| VoxelGraph): ()` | *Yields.* Adds a chunk or every chunk of a graph to the voxels. |
| [Remove](#remove)`(position: Vector3, size: Vector3): ()` | *Yields.* Empties a box of voxels. |
| [Warp](#warp)`(position: Vector3, radius: number, amount: number, material: Material?): ()` | *Yields.* Pushes voxels in a sphere with a soft edge. |
| [Smooth](#smooth)`(position: Vector3, radius: number, strength: number?): ()` | *Yields.* Softens bumps in a sphere. |
| [Clear](#clear)`(): ()` | *Yields.* Removes all voxels. |
| [ReplaceMaterial](#replacematerial)`(from: Material, to: Material?): number` | *Yields.* Gives every voxel that uses `from` the Material `to` instead, without redrawing. |
| [GetMaterial](#getmaterial)`(position: Vector3): Material?` | Returns the Material of the voxels at `position`, or `nil` when the spot is empty or has no material. |
| [IsSolid](#issolid)`(position: Vector3): boolean` | Returns whether `position` is inside the voxels. |
| [GetWaterLevel](#getwaterlevel)`(position: Vector3): number?` | *Yields.* Returns the height of the water surface above or below `position`, including the waves at this moment, or `nil` when there is no water there. |
| [AddFoam](#addfoam)`(position: Vector3, radius: number, amount: number?): ()` | Adds foam to the water in a circle. |
| [GetFoam](#getfoam)`(position: Vector3): number` | Returns how much foam is on the water at `position`, from 0 to 1. |
| [Raycast](#raycast)`(origin: Vector3, direction: Vector3): (Vector3?, Vector3?, Material?)` | Casts a ray against voxels only. |

### NewChunk

```lua
VoxelService:NewChunk(position: Vector3, size: Vector3): VoxelChunk
```

Makes a [VoxelChunk](VoxelChunk.md) parented to VoxelService. Nothing is drawn until you call `Draw`.

```lua
local VoxelService = game:GetService("VoxelService")
local rock = VoxelService:NewChunk(Vector3.new(0, 10, 0), Vector3.new(20, 20, 20))
rock.Shape = Enum.VoxelShape.Ball
rock.Jaggedness = 0.3
VoxelService:Draw(rock)
```

### NewGraph

```lua
VoxelService:NewGraph(): VoxelGraph
```

Makes a [VoxelGraph](VoxelGraph.md) parented to VoxelService.

### Draw

```lua
VoxelService:Draw(target: VoxelChunk | VoxelGraph): ()
```

*Yields.*

Adds a chunk or every chunk of a graph to the voxels. It yields until the field is updated. Meshes and collision follow a moment later. Drawing over existing voxels adds to them.

### Remove

```lua
VoxelService:Remove(position: Vector3, size: Vector3): ()
```

*Yields.*

Empties a box of voxels. `position` is the box center. It yields.

```lua
VoxelService:Remove(Vector3.new(0, 5, 0), Vector3.new(10, 10, 10))
```

### Warp

```lua
VoxelService:Warp(position: Vector3, radius: number, amount: number, material: Material?): ()
```

*Yields.*

Pushes voxels in a sphere with a soft edge. A positive `amount` builds up (in studs), a negative one digs. New voxels get `material`, or keep the material that was there. It yields.

```lua
VoxelService:Warp(Vector3.new(0, 2, 0), 5, 3, workspace.Materials.Dirt)
VoxelService:Warp(Vector3.new(10, 2, 0), 4, -4)
```

### Smooth

```lua
VoxelService:Smooth(position: Vector3, radius: number, strength: number?): ()
```

*Yields.*

Softens bumps in a sphere. `strength` is 0 to 1 (default 0.5). It yields.

### Clear

```lua
VoxelService:Clear(): ()
```

*Yields.*

Removes all voxels. It yields.

### ReplaceMaterial

```lua
VoxelService:ReplaceMaterial(from: Material, to: Material?): number
```

*Yields.*

Gives every voxel that uses `from` the Material `to` instead, without redrawing. Blades and waves stay. Returns how many material slots changed. It yields. Use it for seasons, like swapping grass for snow. To only recolor, change the Material's `Color` instead; voxels follow it right away.

### GetMaterial

```lua
VoxelService:GetMaterial(position: Vector3): Material?
```

Returns the Material of the voxels at `position`, or `nil` when the spot is empty or has no material.

### IsSolid

```lua
VoxelService:IsSolid(position: Vector3): boolean
```

Returns whether `position` is inside the voxels.

### GetWaterLevel

```lua
VoxelService:GetWaterLevel(position: Vector3): number?
```

*Yields.*

Returns the height of the water surface above or below `position`, including the waves at this moment, or `nil` when there is no water there. It yields.

```lua
local level = VoxelService:GetWaterLevel(workspace.Buoy.Position)
if level and workspace.Buoy.Position.Y < level then
	print("under water")
end
```

### AddFoam

```lua
VoxelService:AddFoam(position: Vector3, radius: number, amount: number?): ()
```

Adds foam to the water in a circle. `amount` is how thick it is: 1 (the default) is solid white in the middle, smaller values are patchy. It spreads and fades over a few seconds like a wake. Only the area around the camera keeps foam. See [Water](../voxels.md#water).

### GetFoam

```lua
VoxelService:GetFoam(position: Vector3): number
```

Returns how much foam is on the water at `position`, from 0 to 1. Foam doesn't depend on height, so only X and Z of `position` are used. It is 0 outside the foam area around the camera.

### Raycast

```lua
VoxelService:Raycast(origin: Vector3, direction: Vector3): (Vector3?, Vector3?, Material?)
```

Casts a ray against voxels only. Returns the hit position, the surface normal and the Material, or `nil`. The length of `direction` is the maximum distance. `workspace:Raycast` also hits voxels.

## Events

| Event | Handler receives | Description |
| --- | --- | --- |
| [Splash](#splash) | `part: BasePart, position: Vector3, speed: number` | Fires when a part with a [PhysicsObject](PhysicsObject.md) drops into water faster than 8 studs per second. |

### Splash

```lua
VoxelService.Splash: GameBindableInput<BasePart, Vector3, number>
```

The handler receives `part: BasePart, position: Vector3, speed: number`.

Fires when a part with a [PhysicsObject](PhysicsObject.md) drops into water faster than 8 studs per second. Passes the part, the point where it hit the surface and its downward speed. The water also gets a ring of foam.

```lua
VoxelService.Splash:BindAction("spray", function(part, position, speed)
	print(part.Name, "hit the water at", speed)
end)
```

## Example

```lua
local voxelService = game:GetService("VoxelService")
```

## See also

- [VoxelService guide](../services/VoxelService.md)
