# ShaderEffect

Runs your own post shader on the volume's parts.

- **Inherits:** [BaseInstance](BaseInstance.md) › [PostEffect](PostEffect.md) › **ShaderEffect**
- **Creatable:** `Instance.new("ShaderEffect")`. Studio's Insert menu lists it under Lighting.
- **Parent:** Studio's Insert menu offers it inside a [PostProcessingVolume](PostProcessingVolume.md).

`Shader` is a code shader that defines `fn post(input: PostInput) -> vec4<f32>`, or a shader graph that ends in a **PostOutput** node. **New Post Shader** in the Assets panel creates a code one. The shader runs once for every visible pixel of the volume's parts; it can read the scene color at that pixel and around it, the depth, the parts' normal and the volume mask. The returned color replaces the pixel, blended by its alpha and by `Intensity`. See [Post shaders](../../shaders.md#post-shaders).

A shader without `fn post` or a PostOutput node writes a warning to the Output and is skipped. Parameters and image parameters work as on a [Material](Material.md).

Also has everything from [PostEffect](PostEffect.md): the properties, methods and events of PostEffect and the classes above it work on ShaderEffect too. They are listed on those pages and not repeated here. ShaderEffect adds no events of its own.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Shader | [AssetRef](../datatypes.md#assetref)`?` (Shader) | `nil` | The post shader. |

## Methods

| Method | Description |
| --- | --- |
| [SetParameter](#setparameter)`(name: string, value: number \| boolean \| Vector2 \| Vector3 \| Color3): ()` | Sets a shader parameter, read with `parameter("Name")` or a Parameter node. |
| [GetParameter](#getparameter)`(name: string): (number \| boolean \| Vector2 \| Vector3 \| Color3)?` | Returns the value set with `SetParameter`, or `nil`. |
| [ClearParameter](#clearparameter)`(name: string): ()` | Removes a parameter, so the shader uses its default. |
| [SetTexture](#settexture)`(name: string, image: (AssetRef \| EditableImage)?): ()` | Sets a named image parameter of the shader. |
| [GetTexture](#gettexture)`(name: string): AssetRef?` | Returns the image set with `SetTexture`, or `nil`. |
| [ClearTexture](#cleartexture)`(name: string): ()` | Removes an image set with `SetTexture`. |

### SetParameter

```lua
ShaderEffect:SetParameter(name: string, value: number | boolean | Vector2 | Vector3 | Color3): ()
```

Sets a shader parameter, read with `parameter("Name")` or a Parameter node.

```lua
local effect = Instance.new("ShaderEffect")
effect.Shader = game:GetService("AssetService"):GetAsset("shaders/Hologram.shadcode")
effect.Parent = workspace.Ghost.PostProcessingVolume
effect:SetParameter("Tint", Color3.fromRGB(255, 120, 200))
```

### GetParameter

```lua
ShaderEffect:GetParameter(name: string): (number | boolean | Vector2 | Vector3 | Color3)?
```

Returns the value set with `SetParameter`, or `nil`.

### ClearParameter

```lua
ShaderEffect:ClearParameter(name: string): ()
```

Removes a parameter, so the shader uses its default.

### SetTexture

```lua
ShaderEffect:SetTexture(name: string, image: (AssetRef | EditableImage)?): ()
```

Sets a named image parameter of the shader. `nil` goes back to the shader's own image.

### GetTexture

```lua
ShaderEffect:GetTexture(name: string): AssetRef?
```

Returns the image set with `SetTexture`, or `nil`.

### ClearTexture

```lua
ShaderEffect:ClearTexture(name: string): ()
```

Removes an image set with `SetTexture`.

## Example

```lua
local shaderEffect = Instance.new("ShaderEffect")
```
