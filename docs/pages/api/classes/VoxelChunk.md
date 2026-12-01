# VoxelChunk

A shape to draw.

- **Inherits:** [BaseInstance](BaseInstance.md) › **VoxelChunk**
- **Creatable:** `Instance.new("VoxelChunk")`. Studio's Insert menu lists it under Voxels.

Make one with `VoxelService:NewChunk`, or with `Instance.new("VoxelChunk")`.

`Terrain` fills the box from the bottom up to a noisy height, giving hills inside the chunk's bounds.

Also has everything from [BaseInstance](BaseInstance.md): the properties, methods and events of BaseInstance and the classes above it work on VoxelChunk too. They are listed on those pages and not repeated here. VoxelChunk adds no events of its own.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Position | [Vector3](../datatypes.md#vector3) | `Vector3.new(0, 0, 0)` | Center of the chunk. |
| Size | [Vector3](../datatypes.md#vector3) | `Vector3.new(16, 16, 16)` | Size of the chunk in studs. |
| Shape | [Enum.VoxelShape](../enums.md#voxelshape) | `Enum.VoxelShape.Block` | `Block`, `Ball`, `Cylinder` (along Y), `Wedge` or `Terrain`. |
| Smoothness | `number` | `0.25` | 0 to 1. Rounds corners. For `Terrain` it makes hills smoother. It also blends the chunk into voxels that are already drawn. |
| Jaggedness | `number` | `0` | 0 to 1. Adds rocky noise to the surface. |
| Seed | `number` | `1` | Changes the noise of `Terrain` and `Jaggedness`. |
| Material | [Material](Material.md)`?` | `nil` | The chunk's material. |
| CanCollide | `boolean` | `true` | When `false`, these voxels have no collision. Use it for water. |

## Methods

| Method | Description |
| --- | --- |
| [Draw](#draw)`(): ()` | *Yields.* Draws this chunk into the VoxelService it is inside. |

### Draw

```lua
VoxelChunk:Draw(): ()
```

*Yields.*

Draws this chunk into the VoxelService it is inside. Same as `VoxelService:Draw(chunk)`. It yields until the field is updated.

## Example

```lua
local voxelChunk = Instance.new("VoxelChunk")
```

## See also

- [Voxels › VoxelChunk](../voxels.md#voxelchunk)
