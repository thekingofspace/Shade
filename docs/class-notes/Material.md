A reusable surface look: color, roughness, metalness, glow, texture maps or a custom shader.

Parts use it through their `Material` property.

Changing a Material changes every part that uses it. Texture maps tile in a box projection at 4 studs per tile; `Repeat` scales the tiling. A [Texture](Texture.md) on a part replaces the Material's maps on that part.

Shader parameters are named values passed to the Material's `Shader`. Studio lists them in the Properties panel under **Shader Parameters**, and their values are saved with the scene (see [Shaders](../../shaders.md#editing-in-studio)). Graph shaders read them with the `Parameter` node; code shaders with `parameter("Name")`. Each shader gets up to 16 parameters, and a Material stores up to 64 names.

## Properties

### Color

Multiplies the part's `Color`.

### Roughness

0 is mirror smooth, 1 is fully rough (0 to 1).

### Metalness

0 is non-metal, 1 is metal (0 to 1).

### Emissive

Glow color.

### EmissiveStrength

Glow strength (0 to 1000).

### ColorMap

Image for the base color.

### NormalMap

Normal map image.

### RoughnessMap

Roughness image.

### MetalnessMap

Metalness image.

### HeightMap

Height image for parallax depth.

### HeightScale

Depth of the height map (0 to 1).

### Repeat

Tiling scale for the maps (0.01 to 1000).

### OcclusionMap

Ambient occlusion image.

### EmissiveMap

Glow image.

### Shader

A shader asset (`.shad` graph or `.shadcode` code). When set, parts using this Material are drawn with the shader instead of the standard surface.

## Methods

### SetParameter

Sets a shader parameter. Any other value type raises an error.

```lua
local lava = workspace.LavaMaterial
lava:SetParameter("FlowSpeed", 2.5)
lava:SetParameter("Tint", Color3.fromRGB(255, 80, 0))
```

### GetParameter

Returns the value set with `SetParameter`, or `nil` if it wasn't set.

### ClearParameter

Removes a parameter. The shader goes back to the parameter's default.

### SetTexture

Swaps a named texture in the shader. The shader names a texture with `@texture("Name")` in code, or with the Texture node's `Name` field in a graph. Passing `nil` goes back to the shader's own image. The asset must be an image.

```lua
local assets = game:GetService("AssetService")
workspace.LavaMaterial:SetTexture("Flow", assets:GetAsset("textures/lava_flow.png"))
```

### GetTexture

Returns the image set with `SetTexture`, or `nil`.

### ClearTexture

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
