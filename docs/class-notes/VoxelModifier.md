The abstract base of the instances that change how a voxel chunk's surface looks: [WaveModifier](WaveModifier.md) turns it into water and [BladeModifier](BladeModifier.md) grows blades on it.

Put a modifier inside a [VoxelChunk](VoxelChunk.md) before drawing the chunk. The materials that chunk draws are tagged with the modifier, so the waves or blades follow those voxels. A [VoxelGraph](VoxelGraph.md) can tie them to one layer instead with `Blades` and `Waves`. Use `IsA("VoxelModifier")` to find either kind.

## See also

- [Voxels](../voxels.md)
