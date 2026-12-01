# Material

A reusable surface look: color, roughness, metalness, glow, texture maps or a custom shader.

- **Inherits:** [BaseInstance](BaseInstance.md) › **Material**
- **Creatable:** `Instance.new("Material")`. Studio's Insert menu lists it under Rendering.

Parts use it through their `Material` property.

Changing a Material changes every part that uses it. Texture maps tile in a box projection at 4 studs per tile; `Repeat` scales the tiling. A [Texture](Texture.md) on a part replaces the Material's maps on that part.

Shader parameters are named values passed to the Material's `Shader`. Studio lists them in the Properties panel under **Shader Parameters**, and their values are saved with the scene (see [Shaders](../../shaders.md#editing-in-studio)). Graph shaders read them with the `Parameter` node; code shaders with `parameter("Name")`. Each shader gets up to 16 parameters, and a Material stores up to 64 names.

Also has everything from [BaseInstance](BaseInstance.md): the properties, methods and events of BaseInstance and the classes above it work on Material too. They are listed on those pages and not repeated here. Material adds no events of its own.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Color | [Color3](../datatypes.md#color3) | `Color3.fromRGB(255, 255, 255)` | Multiplies the part's `Color`. |
| Roughness | `number` | `0.5` | 0 is mirror smooth, 1 is fully rough (0 to 1). |
| Metalness | `number` | `0` | 0 is non-metal, 1 is metal (0 to 1). |
| Emissive | [Color3](../datatypes.md#color3) | `Color3.fromRGB(0, 0, 0)` | Glow color. |
| EmissiveStrength | `number` | `0` | Glow strength (0 to 1000). |
| ColorMap | [AssetRef](../datatypes.md#assetref)`?` (Image) | `nil` | Image for the base color. |
| NormalMap | [AssetRef](../datatypes.md#assetref)`?` (Image) | `nil` | Normal map image. |
| RoughnessMap | [AssetRef](../datatypes.md#assetref)`?` (Image) | `nil` | Roughness image. |
| MetalnessMap | [AssetRef](../datatypes.md#assetref)`?` (Image) | `nil` | Metalness image. |
| HeightMap | [AssetRef](../datatypes.md#assetref)`?` (Image) | `nil` | Height image for parallax depth. |
| HeightScale | `number` | `0.05` | Depth of the height map (0 to 1). |
| Repeat | `number` | `1` | Tiling scale for the maps (0.01 to 1000). |
| OcclusionMap | [AssetRef](../datatypes.md#assetref)`?` (Image) | `nil` | Ambient occlusion image. |
| EmissiveMap | [AssetRef](../datatypes.md#assetref)`?` (Image) | `nil` | Glow image. |
| Shader | [AssetRef](../datatypes.md#assetref)`?` (Shader) | `nil` | A shader asset (`.shad` graph or `.shadcode` code). When set, parts using this Material are drawn with the shader instead of the standard surface. |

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
metal.Parent = workspace

workspace.Crate.Material = metal
```

## See also

- [World › Material](../world.md#material)
