Draws a volume shader inside a GUI rectangle: smoke, fire or magic in your UI.

Inherits from [GuiObject](GuiObject.md), so it has `Position`, `Size`, `AnchorPoint`, `Rotation`, `ZIndex` and the rest, and follows its parent GUI object like any other element.

It runs the same `fn medium` shaders as the 3D [EffectMedium](EffectMedium.md) (see [Shaders](../../shaders.md#effect-mediums)). The rectangle is the front of a box. The engine looks straight into it, takes `Steps` samples from front to back, and asks the shader for a color and a density at each one. Its background is transparent by default. A [UICorner](UICorner.md) rounds it.

Shader sizes are in units, not pixels, so a shader looks the same in 3D and 2D. `UnitSize` is how many pixels one unit is. A 200 by 200 pixel EffectMedium2D with the default `UnitSize` of 20 is a 10 by 10 unit box.

Its shader methods work the same as [Material](Material.md)'s. Studio lists the shader's parameters in the Properties panel.

In `MediumInput`, `position` is in units from the center, with Y up. `world` is the same as `position`, and `direction` always points into the screen.

## Properties

### Shader

A `.shadcode` shader with `fn medium`. Without one, nothing is drawn.

### Color

Passed to the shader as `input.color`.

### Transparency

Fades the whole effect (0 to 1).

### Density

Multiplies the density the shader returns (0 to 1000).

### Steps

Samples per pixel (1 to 256).

### Depth

Depth of the box in units. 0 uses the shorter side of the rectangle.

### UnitSize

Pixels per unit.

## Methods

### SetParameter

Sets a shader parameter: a number, boolean, Vector2, Vector3 or Color3. Any other value type raises an error. The shader reads it with `parameter("Name")`.

### GetParameter

Returns the value set with `SetParameter`, or `nil` if it wasn't set.

### ClearParameter

Removes a parameter. The shader goes back to the parameter's default.

### SetTexture

Swaps a named texture in the shader. The shader names a texture with `@texture("Name")`. Passing `nil` goes back to the shader's own image. The asset must be an image.

### GetTexture

Returns the image set with `SetTexture`, or `nil`.

### ClearTexture

Removes a texture set with `SetTexture`, so the shader uses its own image again.

## Example

```lua
local assets = game:GetService("AssetService")
local fire = Instance.new("EffectMedium2D")
fire.Shader = assets:GetAsset("shaders/Fire.shadcode")
fire.Size = UDim2.fromOffset(120, 160)
fire.AnchorPoint = Vector2.new(0.5, 1)
fire.Position = UDim2.fromScale(0.5, 1)
fire.Parent = screen.HealthBar
fire:SetParameter("Heat", 1.5)
```
