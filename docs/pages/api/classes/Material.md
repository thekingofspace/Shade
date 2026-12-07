# Material

A reusable surface look: color, roughness, metalness, glow, glass, texture maps or a custom shader.

- **Inherits:** [BaseInstance](BaseInstance.md) › **Material**
- **Creatable:** `Instance.new("Material")`. Studio's Insert menu lists it under Rendering.

Parts use it through their `Material` property.

Changing a Material changes every part that uses it. By default texture maps tile in a box projection at 4 studs per tile; `Repeat` scales the tiling and `Mapping` picks the projection. A [Texture](Texture.md) on a part replaces the Material's maps on that part.

Shader parameters are named values passed to the Material's `Shader`. Studio lists them in the Properties panel under **Shader Parameters**, and their values are saved with the scene (see [Shaders](../../shaders.md#editing-in-studio)). Graph shaders read them with the `Parameter` node; code shaders with `parameter("Name")`. Each shader gets up to 16 parameters, and a Material stores up to 64 names.

Parts that use a Material always take the regular per-part render path; plain parts without a Material are the ones that share colour-tagged materials and join static batches. Parts with the same Material, Transparency and maps still share one GPU material, and with `ColorMode` set to `Replace` the part colour no longer splits them.

Parts with a `Shader` Material share too: one GPU material per shader look (shader, parameters, images, maps, `Repeat`, `Mapping`, `Pattern`, and whether the part is see-through at all). Each part's colour, transparency, map placement and glow travel in a small per-part slot instead, so any number of parts in any colours draw as instances of one material. 1600 blocks with a tint-mask shader Material run about as fast as the same blocks with a plain Material.

Also has everything from [BaseInstance](BaseInstance.md): the properties, methods and events of BaseInstance and the classes above it work on Material too. They are listed on those pages and not repeated here. Material adds no events of its own.

## Mipmaps

Every map loads with a full chain of smaller copies (mipmaps), built on a background thread while the image decodes, and is sampled with trilinear and 16× anisotropic filtering. Distant and steeply angled surfaces therefore show a smooth average of the texture instead of shimmering. Colour and emissive maps are averaged in linear light, normal maps are renormalised at every level, and roughness, metalness, occlusion and height maps are plain averages. The chain adds a third to each map's GPU memory (a 1024×1024 map takes 5.3 MB instead of 4 MB) and is freed with the map. GUI images keep a single level.

## Texture placement

Every part starts its maps at its own random spot, so a row of identical parts with the same Material doesn't look copy-pasted (`RandomOffset`, on by default). The spot comes from the part's identity, not its position: it stays put when the part moves, it is the same every time the scene loads (in Studio, in Play and in the published game), and a clone or a pasted copy gets a new one. Turn `RandomOffset` off where maps must line up across neighbouring parts, such as a brick wall built from several parts. `RandomRotation` also turns each part's maps by a random multiple of 90°; leave it off for directional textures (planks, bricks, tiles) and turn it on for rock, grass, sand or concrete.

`Pattern = Organic` breaks up repetition inside one large surface, like Roblox's organic material pattern: the maps are drawn as soft-edged hexagonal patches, each taken from a random spot of the texture at a random angle, and blended so the texture keeps its contrast (Mikkelsen's hex-tiling). It suits non-directional textures (grass, rock, dirt, sand); bricks, planks and tiles lose their straight lines. Organic samples each map three times, and nine times with `Triplanar` mapping, so it is the heavy option: use it on large surfaces where tiling shows, not on every small prop. A surface filling a 3840×2160 view on an RTX 4070 costs about 1 to 1.5 ms more per frame with `Soft` lighting and 3 to 4 ms more with `Realistic` (which also runs it in the depth-normal pre-pass); with `Triplanar` it is about 2 to 3.5 ms more. At 1920×1080 expect roughly a quarter of that. Regular Materials pay nothing for it, and `RandomOffset` has no measurable cost. `LightManager.OrganicPatternsEnabled` and `TriplanarMappingEnabled` turn the two options off everywhere (Organic draws as Regular, Triplanar as Tiled), and `LightManager.TransmissionEnabled` and `GlowEnabled` do the same for glass and glow.

Placement and pattern apply to `Tiled` and `Triplanar` mapping. `Mesh` mapping ignores them, because authored UVs place every texel on purpose. Parts keep sharing one GPU material whatever their offset; only a different `Pattern` makes a second one. With a `Shader`, the shader's input surface and the maps it samples by name follow the per-part offset and rotation, `Pattern` and `Mapping` too. Organic ignores `HeightMap` parallax. Voxel terrain ignores all three settings.

## Emissive light

`Emissive` × `EmissiveStrength` is added to the surface after the camera exposure, so a glowing surface looks the same by day and by night and under both lighting technologies. Strength 1 is about as bright as a white surface in full daylight. Up to about 10 the value is used as is (so older scenes keep their look); above that it is compressed so the whole 0 to 1000 range stays usable: 100 gives about 71 and 1000 gives the maximum of 200. Bright values turn the surface white-hot and feed bloom (on by default only with `Realistic` lighting, or set by a [PostProcessing](PostProcessing.md)). For a halo that doesn't depend on bloom, use `Glow`.

## Glass

`Transmission` makes the surface let light through and refract what is behind it, like glass or water. `IOR` sets how strongly it bends light (1 is no bending, water 1.33, glass 1.5, diamond 2.4) and `Thickness` how far the light travels inside, which sets how far the background shifts. `AttenuationColor` tints light that travels `AttenuationDistance` studs through the material; 0 turns tinting off. Use `Roughness` above 0 for frosted glass. Transmissive parts cast lighter, dithered shadows.

Keep the part's `Transparency` at 0 for glass. Transparency still fades the whole part, refraction included, towards the unrefracted background, which looks like a ghost rather than glass. Refraction is screen space: a transmissive part shows the opaque world behind it and one layer of other glass, but not transparent parts behind it, and inside a [ViewportFrame](ViewportFrame.md) it falls back to a plain surface.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Color | [Color3](../datatypes.md#color3) | `Color3.fromRGB(255, 255, 255)` | Combines with the part's `Color` as `ColorMode` says. |
| ColorMode | [Enum.MaterialColorMode](../enums.md#materialcolormode) | `Enum.MaterialColorMode.Multiply` | `Multiply` (default) multiplies the part's `Color` by this Material's `Color` (and its `ColorMap`). `Replace` ignores the part's colour and uses `Color` × `ColorMap` alone, so parts of any colour look the same and share one GPU material. |
| Roughness | `number` | `0.5` | 0 is mirror smooth, 1 is fully rough (0 to 1). |
| Metalness | `number` | `0` | 0 is non-metal, 1 is metal (0 to 1). |
| Emissive | [Color3](../datatypes.md#color3) | `Color3.fromRGB(0, 0, 0)` | Colour of the light the surface gives off. |
| EmissiveStrength | `number` | `0` | Brightness of `Emissive` (0 to 1000). Values up to about 10 are display brightness (1 is a white surface in daylight); larger values are compressed so 1000 is the brightest. See [Emissive light](#emissive-light). |
| Glow | `number` | `0` | Draws a soft halo around opaque parts that use this Material (0 to 10), independent of bloom and the lighting technology. The halo takes the colour the part shows on screen. A Material with `Glow` but no emissive light also lights its surface with the part's own colour, like Roblox Neon, so one Glow Material gives every part a halo in its own colour. Transparent parts and parts inside a ViewportFrame don't glow. |
| Transmission | `number` | `0` | How much light passes through the surface and refracts what is behind it (0 to 1). See [Glass](#glass). |
| IOR | `number` | `1.5` | Index of refraction (1 to 3). Water is 1.33, glass 1.5. |
| Thickness | `number` | `0.5` | How deep the material is, in studs (0 to 100). Larger values shift the background further. |
| AttenuationColor | [Color3](../datatypes.md#color3) | `Color3.fromRGB(255, 255, 255)` | Colour that light turns after travelling `AttenuationDistance` studs through the material. |
| AttenuationDistance | `number` | `0` | Distance in studs over which light takes on `AttenuationColor` (0 to 10000). 0 turns tinting off. |
| ColorMap | [AssetRef](../datatypes.md#assetref)`?` (Image) | `nil` | Image for the base color. |
| NormalMap | [AssetRef](../datatypes.md#assetref)`?` (Image) | `nil` | Normal map image. |
| RoughnessMap | [AssetRef](../datatypes.md#assetref)`?` (Image) | `nil` | Roughness image. |
| MetalnessMap | [AssetRef](../datatypes.md#assetref)`?` (Image) | `nil` | Metalness image. |
| HeightMap | [AssetRef](../datatypes.md#assetref)`?` (Image) | `nil` | Height image for parallax depth. |
| HeightScale | `number` | `0.05` | Depth of the height map (0 to 1). |
| Mapping | [Enum.TextureMapping](../enums.md#texturemapping) | `Enum.TextureMapping.Tiled` | How the maps wrap around parts. `Tiled` (default) box-projects them at 4 studs per tile; flat faces look clean but curved parts and wedge slopes show seams. `Mesh` uses the mesh's own UVs. `Triplanar` blends three projections by the surface direction, so balls, cylinders, wedges and meshes have no seams; it samples each map up to three times and ignores `HeightMap`. It works with a `Shader` as well: the shader's input surface and its `texture("ColorMap", uv)`-style samples use the three projections. |
| Repeat | `number` | `1` | Tiling scale for the maps (0.01 to 1000). One tile spans 4 / Repeat studs. |
| Pattern | [Enum.MaterialPattern](../enums.md#materialpattern) | `Enum.MaterialPattern.Regular` | `Regular` (default) repeats the maps as they are. `Organic` breaks up visible tiling with randomly placed and rotated patches; it samples each map three times (nine with `Triplanar`). See [Texture placement](#texture-placement). |
| RandomOffset | `boolean` | `true` | On by default: each part starts its maps at its own random spot, which stays the same when the part moves and every time the scene loads. Turn it off when maps must line up across parts. See [Texture placement](#texture-placement). |
| RandomRotation | `boolean` | `false` | Off by default. When on, each part's maps are also turned by a random multiple of 90°. Use it for non-directional textures such as rock, grass or sand. |
| OcclusionMap | [AssetRef](../datatypes.md#assetref)`?` (Image) | `nil` | Ambient occlusion image. |
| EmissiveMap | [AssetRef](../datatypes.md#assetref)`?` (Image) | `nil` | Glow image. |
| Shader | [AssetRef](../datatypes.md#assetref)`?` (Shader) | `nil` | A shader asset (`.shad` graph or `.shadcode` code). When set, parts using this Material are drawn with the shader instead of the standard surface. The shader's input surface already includes this Material's colour, roughness, metalness, emissive light and maps (as long as the shader leaves a texture slot free for them), and it can sample each map by name with `texture("ColorMap", uv)` or the `MaterialMaps` node; both follow `Repeat`, `Mapping`, `Pattern` and the per-part placement. Parts using the Material share one GPU material, with their colours and transparency passed per part. See [Shaders](../../shaders.md#material-maps). |

## Methods

| Method | Description |
| --- | --- |
| [SetParameter](#setparameter)`(name: string, value: number \| boolean \| Vector2 \| Vector3 \| Color3): ()` | Sets a shader parameter. |
| [GetParameter](#getparameter)`(name: string): (number \| boolean \| Vector2 \| Vector3 \| Color3)?` | Returns the value set with `SetParameter`, or `nil` if it wasn't set. |
| [ClearParameter](#clearparameter)`(name: string): ()` | Removes a parameter. |
| [SetTexture](#settexture)`(name: string, image: (AssetRef \| EditableImage)?): ()` | Swaps a named texture in the shader. |
| [GetTexture](#gettexture)`(name: string): AssetRef?` | Returns the image set with `SetTexture`, or `nil`. |
| [ClearTexture](#cleartexture)`(name: string): ()` | Removes a texture set with `SetTexture`, so the shader uses its own image again. |

### SetParameter

```lua
Material:SetParameter(name: string, value: number | boolean | Vector2 | Vector3 | Color3): ()
```

Sets a shader parameter. Any other value type raises an error.

```lua
local lava = workspace.LavaMaterial
lava:SetParameter("FlowSpeed", 2.5)
lava:SetParameter("Tint", Color3.fromRGB(255, 80, 0))
```

### GetParameter

```lua
Material:GetParameter(name: string): (number | boolean | Vector2 | Vector3 | Color3)?
```

Returns the value set with `SetParameter`, or `nil` if it wasn't set.

### ClearParameter

```lua
Material:ClearParameter(name: string): ()
```

Removes a parameter. The shader goes back to the parameter's default.

### SetTexture

```lua
Material:SetTexture(name: string, image: (AssetRef | EditableImage)?): ()
```

Swaps a named texture in the shader. The shader names a texture with `@texture("Name")` in code, or with the Texture node's `Name` field in a graph. Passing `nil` goes back to the shader's own image. The asset must be an image.

```lua
local assets = game:GetService("AssetService")
workspace.LavaMaterial:SetTexture("Flow", assets:GetAsset("textures/lava_flow.png"))
```

### GetTexture

```lua
Material:GetTexture(name: string): AssetRef?
```

Returns the image set with `SetTexture`, or `nil`.

### ClearTexture

```lua
Material:ClearTexture(name: string): ()
```

Removes a texture set with `SetTexture`, so the shader uses its own image again.

## Example

```lua
local assets = game:GetService("AssetService")
local metal = Instance.new("Material")
metal.Name = "BrushedMetal"
metal.Metalness = 0.9
metal.Roughness = 0.35
metal.ColorMap = assets:GetAsset("textures/metal.png")
metal.Mapping = Enum.TextureMapping.Triplanar
metal.Parent = workspace

local ground = Instance.new("Material")
ground.Name = "Ground"
ground.ColorMap = assets:GetAsset("textures/ground.png")
ground.Pattern = Enum.MaterialPattern.Organic
ground.RandomRotation = true
ground.Parent = workspace

workspace.Crate.Material = metal

local glass = Instance.new("Material")
glass.Name = "Glass"
glass.Transmission = 1
glass.IOR = 1.5
glass.Thickness = 1
glass.Roughness = 0.05
glass.Parent = workspace

local neon = Instance.new("Material")
neon.Name = "Neon"
neon.Glow = 1.5
neon.Parent = workspace
```

## See also

- [World › Material](../world.md#material)
