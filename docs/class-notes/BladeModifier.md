Grows grass or other blades on a chunk's surface.

Put it inside a [VoxelChunk](VoxelChunk.md) before drawing, or tie it to one layer with [VoxelGraph:Blades](../voxels.md#blades).

Blades are placed on background threads when voxels are meshed, and drawn in batches per block. Blades sway in [Workspace.Wind](../services/Workspace.md#properties) and bend away from nearby parts, all on the GPU. They cast shadows. Far away there are fewer, wider blades, and past `DrawDistance` there are none.

Changing `Density` or `Seed` re-places the blades. The other properties apply right away.

## Properties

### Enabled

Hides the blades.

### Density

Blades per square stud (0 to 64).

### Height

Blade height in studs.

### HeightVariation

0 to 1. How much shorter some blades are.

### Width

Blade width in studs.

### Style

`Blade` is a tapered 3D blade. `Flat` is one flat card. `Cross` is two crossed cards.

### MaxSlope

Steepest surface in degrees that grows blades.

### Seed

Changes where blades grow.

### Color

Color at the base.

### TipColor

Color at the tip.

### ColorVariation

0 to 1. Random color change per blade.

### Material

Its `ColorMap` is drawn on the blades or cards. Use it for flower or leaf cards.

### AffectedByWind

Whether blades follow `Workspace.Wind`. They always sway a little.

### Stiffness

0 to 1. Stiffer blades bend less in wind.

### BendAroundParts

Blades bend away from the 16 nearest small parts (up to 48 studs across).

### LodDistance

Full density up to this many studs from the camera.

### DrawDistance

No blades beyond this distance.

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
