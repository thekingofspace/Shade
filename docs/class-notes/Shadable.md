Draws a shader on top of a part or a GUI object, without replacing its own look.

Put it inside a [BasePart](BasePart.md) or a [GuiObject](GuiObject.md). Inside a [BladeModifier](../voxels.md#custom-blade-shaders) it draws the blades themselves instead.

On a part, the shader is drawn as a blended layer on the part's mesh, grown outward by `Inflate` studs on each side. It casts no shadow. On a GUI object, it covers the object's rectangle and follows its [UICorner](UICorner.md) radius; `Inflate` isn't used there. A Shadable without a `Shader` draws nothing. A part or GUI object can have several.

Shader parameters work the same way as on [Material](Material.md): the shader reads them by name, up to 16 per shader.

## Properties

### Shader

The shader asset (`.shad` graph or `.shadcode` code).

### Enabled

Hides the layer when `false`.

### Color

Color passed to the shader.

### Transparency

Transparency of the layer (0 to 1). At 1 it is hidden.

### Inflate

How far the layer sits outside the part's surface, in studs (0 to 10). Parts only.

## Methods

### SetParameter

Sets a shader parameter.

```lua
local glow = Instance.new("Shadable")
glow.Shader = game:GetService("AssetService"):GetAsset("shaders/Pulse.shad")
glow.Inflate = 0.05
glow.Parent = workspace.Orb
glow:SetParameter("Speed", 2)
```

### GetParameter

Returns the value set with `SetParameter`, or `nil`.

### ClearParameter

Removes a parameter, so the shader uses its default.

### SetTexture

Swaps a named texture in the shader. The shader names a texture with `@texture("Name")` in code, or with the Texture node's `Name` field in a graph. Passing `nil` goes back to the shader's own image. The asset must be an image.

```lua
local assets = game:GetService("AssetService")
workspace.Orb.Shadable:SetTexture("Flow", assets:GetAsset("textures/lava_flow.png"))
```

### GetTexture

Returns the image set with `SetTexture`, or `nil`.

### ClearTexture

Removes a texture set with `SetTexture`, so the shader uses its own image again.
