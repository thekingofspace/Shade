# VoxelModifier

The abstract base of the instances that change how a voxel chunk's surface looks: [WaveModifier](WaveModifier.md) turns it into water and [BladeModifier](BladeModifier.md) grows blades on it.

- **Inherits:** [BaseInstance](BaseInstance.md) › **VoxelModifier**
- **Inherited by:** [BladeModifier](BladeModifier.md), [WaveModifier](WaveModifier.md)
- **Abstract:** it can't be created. It describes what the classes that inherit it share.

Put a modifier inside a [VoxelChunk](VoxelChunk.md) before drawing the chunk. The materials that chunk draws are tagged with the modifier, so the waves or blades follow those voxels. A [VoxelGraph](VoxelGraph.md) can tie them to one layer instead with `Blades` and `Waves`. Use `IsA("VoxelModifier")` to find either kind.

Also has everything from [BaseInstance](BaseInstance.md): the properties, methods and events of BaseInstance and the classes above it work on VoxelModifier too. They are listed on those pages and not repeated here. VoxelModifier adds no properties, methods or events of its own.

## See also

- [Voxels](../voxels.md)
