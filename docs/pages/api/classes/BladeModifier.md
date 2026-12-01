# BladeModifier

Grows grass or other blades on a chunk's surface.

- **Inherits:** [BaseInstance](BaseInstance.md) › [VoxelModifier](VoxelModifier.md) › **BladeModifier**
- **Creatable:** `Instance.new("BladeModifier")`. Studio's Insert menu lists it under Voxels.
- **Parent:** Studio's Insert menu offers it inside a [VoxelChunk](VoxelChunk.md) or a [VoxelService](VoxelService.md).

Put it inside a [VoxelChunk](VoxelChunk.md) before drawing, or tie it to one layer with [VoxelGraph:Blades](../voxels.md#blades).

Blades are placed on background threads when voxels are meshed, and drawn in batches per block. Blades sway in [Workspace.Wind](../services/Workspace.md#properties) and bend away from nearby parts, all on the GPU. They cast shadows. Far away there are fewer, wider blades, and past `DrawDistance` there are none.

Changing `Density` or `Seed` re-places the blades. The other properties apply right away.

Also has everything from [VoxelModifier](VoxelModifier.md): the properties, methods and events of VoxelModifier and the classes above it work on BladeModifier too. They are listed on those pages and not repeated here. BladeModifier adds no methods or events of its own.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Enabled | `boolean` | `true` | Hides the blades. |
| Density | `number` | `6` | Blades per square stud (0 to 64). |
| Height | `number` | `1.2` | Blade height in studs. |
| HeightVariation | `number` | `0.4` | 0 to 1. How much shorter some blades are. |
| Width | `number` | `0.09` | Blade width in studs. |
| Style | [Enum.BladeStyle](../enums.md#bladestyle) | `Enum.BladeStyle.Blade` | `Blade` is a tapered 3D blade. `Flat` is one flat card. `Cross` is two crossed cards. |
| MaxSlope | `number` | `45` | Steepest surface in degrees that grows blades. |
| Seed | `number` | `1` | Changes where blades grow. |
| Color | [Color3](../datatypes.md#color3) | `Color3.new(0.22, 0.45, 0.12)` | Color at the base. |
| TipColor | [Color3](../datatypes.md#color3) | `Color3.new(0.55, 0.75, 0.3)` | Color at the tip. |
| ColorVariation | `number` | `0.25` | 0 to 1. Random color change per blade. |
| Material | [Material](Material.md)`?` | `nil` | Its `ColorMap` is drawn on the blades or cards. Use it for flower or leaf cards. |
| AffectedByWind | `boolean` | `true` | Whether blades follow `Workspace.Wind`. They always sway a little. |
| Stiffness | `number` | `0.5` | 0 to 1. Stiffer blades bend less in wind. |
| BendAroundParts | `boolean` | `true` | Blades bend away from the 16 nearest small parts (up to 48 studs across). |
| LodDistance | `number` | `60` | Full density up to this many studs from the camera. |
| DrawDistance | `number` | `180` | No blades beyond this distance. |

## Custom blade shaders

Put a [Shadable](Shadable.md) inside a BladeModifier to draw its blades with your own [shader](../../shaders.md). The blades keep their sway, wind and bending around parts; the shader only decides how the surface looks. In the shader:

- `input.uv.y` goes from 0 at the root to 1 at the tip, and `input.uv.x` across the blade.
- `input.color` is the BladeModifier's `Color` times the Shadable's `Color`.
- The Shadable's shader parameters and textures work as usual, so you can change them while the game runs (for seasons, say).

Disable or remove the Shadable to go back to the normal blades.

```lua
local glow = Instance.new("Shadable")
glow.Shader = game:GetService("AssetService"):GetAsset("shaders/GlowGrass.shadcode")
glow.Parent = grassBlades
glow:SetParameter("Tip", Color3.fromRGB(120, 255, 200))
```

```wgsl
@parameter("Tip") 0.5, 1.0, 0.8
fn surface(input: ShadeInput) -> ShadeOutput {
    var out = shade_output(input);
    let t = input.uv.y;
    out.color = mix(input.color, parameter("Tip").rgb, t * t);
    out.emissive = parameter("Tip").rgb * t * t * 2.0;
    return out;
}
```

```lua
local grassBlades = Instance.new("BladeModifier")
grassBlades.Density = 10
grassBlades.Height = 1.4
grassBlades.Parent = hill
graph:Blades(hill, grassBlades, { Material = grass })
workspace.Wind = Vector3.new(25, 0, 10)
```

## Example

```lua
local bladeModifier = Instance.new("BladeModifier")
```

## See also

- [Voxels › BladeModifier](../voxels.md#blademodifier)
