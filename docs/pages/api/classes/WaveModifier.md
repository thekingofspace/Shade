# WaveModifier

Makes a chunk's surface move like water.

- **Inherits:** [BaseInstance](BaseInstance.md) › [VoxelModifier](VoxelModifier.md) › **WaveModifier**
- **Creatable:** `Instance.new("WaveModifier")`. Studio's Insert menu lists it under Voxels.
- **Parent:** Studio's Insert menu offers it inside a [VoxelChunk](VoxelChunk.md).

Put it inside a [VoxelChunk](VoxelChunk.md) before drawing.

The waves are calculated on the GPU, so they cost nothing on the CPU and never rebuild meshes. Shadows follow the waves. Collision uses the flat surface.

Changing a WaveModifier updates drawn water right away, so you can tween a calm sea into a storm. Floating parts and [GetWaterLevel](../services/VoxelService.md#getwaterlevel) use exactly the same waves that are drawn.

Also has everything from [VoxelModifier](VoxelModifier.md): the properties, methods and events of VoxelModifier and the classes above it work on WaveModifier too. They are listed on those pages and not repeated here. WaveModifier adds no methods or events of its own.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Enabled | `boolean` | `true` | Turns the waves off. Drawn water stays water and goes calm. A chunk drawn without an enabled WaveModifier is not water. |
| Amplitude | `number` | `0.5` | Wave height in studs. |
| Wavelength | `number` | `12` | Distance between the main wave's crests in studs. |
| Speed | `number` | `4` | How fast the main wave moves, in studs per second. |
| Direction | [Vector3](../datatypes.md#vector3) | `Vector3.new(1, 0, 0)` | Direction the waves travel. Only X and Z are used. |
| Choppiness | `number` | `0.6` | 0 to 1. At 0 the waves are smooth and round. Higher values pull the water toward the crests, giving sharp peaks and wide flat troughs like real sea. |
| Detail | `number` | `8` | 1 to 8. How many waves are mixed. `1` is one clean wave. Each extra wave is shorter, slower and turned a little away from `Direction`, so `8` gives a natural, never-repeating sea. |

## Simple to complex waves

- **One simple wave:** `Detail = 1` and `Choppiness = 0`.
- **Realistic sea:** the defaults, with a large `Wavelength` and `Amplitude` for big swells, for example `Amplitude = 2`, `Wavelength = 64`, `Speed = 15`, `Choppiness = 0.85`.
- **Your own mix:** put several WaveModifiers in one chunk, or list them in [VoxelGraph:Waves](../voxels.md#waves). Each one is a layer: a long swell plus short wind chop from another direction, for example.

A chunk holds up to 16 waves in total (a modifier with `Detail = 8` uses 8). Waves shorter than 3 voxels fade out because the voxel mesh can't show them.

## Example

```lua
local TweenService = game:GetService("TweenService")
local swell = sea.WaveModifier
TweenService:Create(swell, 6, { Amplitude = 3.5, Wavelength = 90, Speed = 19, Choppiness = 1 }):Play()
```

## See also

- [Voxels › WaveModifier](../voxels.md#wavemodifier)
