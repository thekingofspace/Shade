# Texture

Overrides a part's surface maps.

- **Inherits:** [BaseInstance](BaseInstance.md) › **Texture**
- **Creatable:** `Instance.new("Texture")`. Studio's Insert menu lists it under Rendering.
- **Parent:** Studio's Insert menu offers it inside a [BasePart](BasePart.md).

Put it inside a [BasePart](BasePart.md).

When a part has a Texture, its maps replace the maps of the part's [Material](Material.md). The Material's roughness, metalness and glow still apply. The first Texture child is used.

Also has everything from [BaseInstance](BaseInstance.md): the properties, methods and events of BaseInstance and the classes above it work on Texture too. They are listed on those pages and not repeated here. Texture adds no methods or events of its own.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Color | [Color3](../datatypes.md#color3) | `Color3.fromRGB(255, 255, 255)` | Multiplies the part's `Color`. |
| Mapping | [Enum.TextureMapping](../enums.md#texturemapping) | `Enum.TextureMapping.Tiled` | `Tiled` box-projects the maps at 4 studs per tile. `Mesh` uses the mesh's own UVs. |
| Repeat | `number` | `1` | Tiling scale (0.01 to 1000). |
| ColorMap | [AssetRef](../datatypes.md#assetref)`?` (Image) | `nil` | Image for the base color. |
| NormalMap | [AssetRef](../datatypes.md#assetref)`?` (Image) | `nil` | Normal map image. |
| RoughnessMap | [AssetRef](../datatypes.md#assetref)`?` (Image) | `nil` | Roughness image. |
| MetalnessMap | [AssetRef](../datatypes.md#assetref)`?` (Image) | `nil` | Metalness image. |
| EmissiveMap | [AssetRef](../datatypes.md#assetref)`?` (Image) | `nil` | Glow image. |
| OcclusionMap | [AssetRef](../datatypes.md#assetref)`?` (Image) | `nil` | Ambient occlusion image. |
| HeightMap | [AssetRef](../datatypes.md#assetref)`?` (Image) | `nil` | Height image for parallax depth. |
| HeightScale | `number` | `0.05` | Depth of the height map (0 to 1). |

## Example

```lua
local texture = Instance.new("Texture")
texture.ColorMap = game:GetService("AssetService"):GetAsset("textures/brick.png")
texture.Repeat = 2
texture.Parent = workspace.Wall
```

## See also

- [World › Texture](../world.md#texture)
