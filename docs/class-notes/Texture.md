Overrides a part's surface maps.

Put it inside a [BasePart](BasePart.md).

When a part has a Texture, its maps replace the maps of the part's [Material](Material.md). The Material's roughness, metalness and glow still apply. The first Texture child is used.

## Properties

### Color

Multiplies the part's `Color`.

### Mapping

`Tiled` box-projects the maps at 4 studs per tile. `Mesh` uses the mesh's own UVs.

### Repeat

Tiling scale (0.01 to 1000).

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
