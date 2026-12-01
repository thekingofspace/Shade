# Shadable

Draws a shader on top of a part or a GUI object, without replacing its own look.

- **Inherits:** [BaseInstance](BaseInstance.md) › **Shadable**
- **Creatable:** `Instance.new("Shadable")`. Studio's Insert menu lists it under Rendering.
- **Parent:** Studio's Insert menu offers it inside a [BasePart](BasePart.md) or a [GuiObject](GuiObject.md) or a [BladeModifier](BladeModifier.md).

Put it inside a [BasePart](BasePart.md) or a [GuiObject](GuiObject.md). Inside a [BladeModifier](../voxels.md#custom-blade-shaders) it draws the blades themselves instead.

On a part, the shader is drawn as a blended layer on the part's mesh, grown outward by `Inflate` studs on each side. It casts no shadow. On a GUI object, it covers the object's rectangle and follows its [UICorner](UICorner.md) radius; `Inflate` isn't used there. A Shadable without a `Shader` draws nothing. A part or GUI object can have several.

Shader parameters work the same way as on [Material](Material.md): the shader reads them by name, up to 16 per shader.

Also has everything from [BaseInstance](BaseInstance.md): the properties, methods and events of BaseInstance and the classes above it work on Shadable too. They are listed on those pages and not repeated here. Shadable adds no events of its own.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Shader | [AssetRef](../datatypes.md#assetref)`?` (Shader) | `nil` | The shader asset (`.shad` graph or `.shadcode` code). |
| Enabled | `boolean` | `true` | Hides the layer when `false`. |
| Color | [Color3](../datatypes.md#color3) | `Color3.fromRGB(255, 255, 255)` | Color passed to the shader. |
| Transparency | `number` | `0` | Transparency of the layer (0 to 1). At 1 it is hidden. |
| Inflate | `number` | `0.01` | How far the layer sits outside the part's surface, in studs (0 to 10). Parts only. |

## Methods

| Method | Description |
| --- | --- |
| [SetParameter](#setparameter)`(name: string, value: number \| boolean \| Vector2 \| Vector3 \| Color3): ()` | Sets a shader parameter. |
| [GetParameter](#getparameter)`(name: string): (number \| boolean \| Vector2 \| Vector3 \| Color3)?` | Returns the value set with `SetParameter`, or `nil`. |
| [ClearParameter](#clearparameter)`(name: string): ()` | Removes a parameter, so the shader uses its default. |
| [SetTexture](#settexture)`(name: string, image: (AssetRef \| EditableImage)?): ()` | Swaps a named texture in the shader. |
| [GetTexture](#gettexture)`(name: string): AssetRef?` | Returns the image set with `SetTexture`, or `nil`. |
| [ClearTexture](#cleartexture)`(name: string): ()` | Removes a texture set with `SetTexture`, so the shader uses its own image again. |

### SetParameter

```lua
Shadable:SetParameter(name: string, value: number | boolean | Vector2 | Vector3 | Color3): ()
```

Sets a shader parameter.

```lua
local glow = Instance.new("Shadable")
glow.Shader = game:GetService("AssetService"):GetAsset("shaders/Pulse.shad")
glow.Inflate = 0.05
glow.Parent = workspace.Orb
glow:SetParameter("Speed", 2)
```

### GetParameter

```lua
Shadable:GetParameter(name: string): (number | boolean | Vector2 | Vector3 | Color3)?
```

Returns the value set with `SetParameter`, or `nil`.

### ClearParameter

```lua
Shadable:ClearParameter(name: string): ()
```

Removes a parameter, so the shader uses its default.

### SetTexture

```lua
Shadable:SetTexture(name: string, image: (AssetRef | EditableImage)?): ()
```

Swaps a named texture in the shader. The shader names a texture with `@texture("Name")` in code, or with the Texture node's `Name` field in a graph. Passing `nil` goes back to the shader's own image. The asset must be an image.

```lua
local assets = game:GetService("AssetService")
workspace.Orb.Shadable:SetTexture("Flow", assets:GetAsset("textures/lava_flow.png"))
```

### GetTexture

```lua
Shadable:GetTexture(name: string): AssetRef?
```

Returns the image set with `SetTexture`, or `nil`.

### ClearTexture

```lua
Shadable:ClearTexture(name: string): ()
```

Removes a texture set with `SetTexture`, so the shader uses its own image again.

## Example

```lua
local shadable = Instance.new("Shadable")
```

## See also

- [World › Shadable](../world.md#shadable)
