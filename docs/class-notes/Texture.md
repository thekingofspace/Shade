Overrides a part's surface maps.

Put it inside a [BasePart](BasePart.md).

When a part has a Texture, its maps replace the maps of the part's [Material](Material.md). The Material's roughness, metalness and glow still apply. The first Texture child is used.

## Properties

### Color

Multiplies the part's `Color`. With a Material whose `ColorMode` is `Replace`, it multiplies the Material's `Color` instead.

### Mapping

`Tiled` box-projects the maps at 4 studs per tile. `Mesh` uses the mesh's own UVs. `Triplanar` blends three projections by the surface direction, so curved parts and wedge slopes have no seams (it ignores `HeightMap`).

### Repeat

Tiling scale (0.01 to 1000).

### Pattern

`Organic` breaks up visible tiling of this Texture's maps, like [Material.Pattern](Material.md#texture-placement). It samples each map three times (nine with `Triplanar`).

### RandomOffset

On by default: each part starts this Texture's maps at its own random spot, like [Material.RandomOffset](Material.md#texture-placement). Turn it off when the maps must line up across parts.

### RandomRotation

Off by default. Turns each part's maps by a random multiple of 90°, like [Material.RandomRotation](Material.md#texture-placement).

### ColorMap

Image for the base color.

### NormalMap

Normal map image.

### RoughnessMap

Roughness image.

### MetalnessMap

Metalness image.

### EmissiveMap

Glow image.

### OcclusionMap

Ambient occlusion image.

### HeightMap

Height image for parallax depth.

### HeightScale

Depth of the height map (0 to 1).

## Example

```lua
local texture = Instance.new("Texture")
texture.ColorMap = game:GetService("AssetService"):GetAsset("textures/brick.png")
texture.Repeat = 2
texture.Parent = workspace.Wall
```
