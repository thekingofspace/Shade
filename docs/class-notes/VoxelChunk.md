A shape to draw.

Make one with `VoxelService:NewChunk`, or with `Instance.new("VoxelChunk")`.

`Terrain` fills the box from the bottom up to a noisy height, giving hills inside the chunk's bounds.

## Properties

### Position

Center of the chunk.

### Size

Size of the chunk in studs.

### Shape

`Block`, `Ball`, `Cylinder` (along Y), `Wedge` or `Terrain`.

### Smoothness

0 to 1. Rounds corners. For `Terrain` it makes hills smoother. It also blends the chunk into voxels that are already drawn.

### Jaggedness

0 to 1. Adds rocky noise to the surface.

### Seed

Changes the noise of `Terrain` and `Jaggedness`.

### Material

The chunk's material.

### CanCollide

When `false`, these voxels have no collision. Use it for water.

## Methods

### Draw [yields]

Draws this chunk into the VoxelService it is inside. Same as `VoxelService:Draw(chunk)`. It yields until the field is updated.
