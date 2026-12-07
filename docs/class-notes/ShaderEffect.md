Runs your own post shader on the volume's parts.

`Shader` is a code shader that defines `fn post(input: PostInput) -> vec4<f32>`, or a shader graph that ends in a **PostOutput** node. **New Post Shader** in the Assets panel creates a code one. The shader runs once for every visible pixel of the volume's parts; it can read the scene color at that pixel and around it, the depth, the parts' normal and the volume mask. The returned color replaces the pixel, blended by its alpha and by `Intensity`. See [Post shaders](../../shaders.md#post-shaders).

A shader without `fn post` or a PostOutput node writes a warning to the Output and is skipped. Parameters and image parameters work as on a [Material](Material.md).

## Properties

### Shader

The post shader.

## Methods

### SetParameter

Sets a shader parameter, read with `parameter("Name")` or a Parameter node.

```lua
local effect = Instance.new("ShaderEffect")
effect.Shader = game:GetService("AssetService"):GetAsset("shaders/Hologram.shadcode")
effect.Parent = workspace.Ghost.PostProcessingVolume
effect:SetParameter("Tint", Color3.fromRGB(255, 120, 200))
```

### GetParameter

Returns the value set with `SetParameter`, or `nil`.

### ClearParameter

Removes a parameter, so the shader uses its default.

### SetTexture

Sets a named image parameter of the shader. `nil` goes back to the shader's own image.

### GetTexture

Returns the image set with `SetTexture`, or `nil`.

### ClearTexture

Removes an image set with `SetTexture`.
