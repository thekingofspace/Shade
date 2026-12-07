# EffectMedium2D

Draws a volume shader inside a GUI rectangle: smoke, fire or magic in your UI.

- **Inherits:** [BaseInstance](BaseInstance.md) › [GuiBase2d](GuiBase2d.md) › [GuiObject](GuiObject.md) › **EffectMedium2D**
- **Creatable:** `Instance.new("EffectMedium2D")`. Studio's Insert menu lists it under GUI.

Inherits from [GuiObject](GuiObject.md), so it has `Position`, `Size`, `AnchorPoint`, `Rotation`, `ZIndex` and the rest, and follows its parent GUI object like any other element.

It runs the same `fn medium` shaders as the 3D [EffectMedium](EffectMedium.md) (see [Shaders](../../shaders.md#effect-mediums)). The rectangle is the front of a box. The engine looks straight into it, takes `Steps` samples from front to back, and asks the shader for a color and a density at each one. Its background is transparent by default. A [UICorner](UICorner.md) rounds it.

Shader sizes are in units, not pixels, so a shader looks the same in 3D and 2D. `UnitSize` is how many pixels one unit is. A 200 by 200 pixel EffectMedium2D with the default `UnitSize` of 20 is a 10 by 10 unit box.

Its shader methods work the same as [Material](Material.md)'s. Studio lists the shader's parameters in the Properties panel.

In `MediumInput`, `position` is in units from the center, with Y up. `world` is the same as `position`, and `direction` always points into the screen.

Also has everything from [GuiObject](GuiObject.md): the properties, methods and events of GuiObject and the classes above it work on EffectMedium2D too. They are listed on those pages and not repeated here. EffectMedium2D adds no events of its own.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Shader | [AssetRef](../datatypes.md#assetref)`?` (Shader) | `nil` | A `.shadcode` shader with `fn medium`. Without one, nothing is drawn. |
| Color | [Color3](../datatypes.md#color3) | `Color3.fromRGB(255, 255, 255)` | Passed to the shader as `input.color`. |
| Transparency | `number` | `0` | Fades the whole effect (0 to 1). |
| Density | `number` | `1` | Multiplies the density the shader returns (0 to 1000). |
| Steps | `number` | `32` | Samples per pixel (1 to 256). |
| Depth | `number` | `0` | Depth of the box in units. 0 uses the shorter side of the rectangle. |
| UnitSize | `number` | `20` | Pixels per unit. |

## Methods

| Method | Description |
| --- | --- |
| [SetParameter](#setparameter)`(name: string, value: number \| boolean \| Vector2 \| Vector3 \| Color3): ()` | Sets a shader parameter: a number, boolean, Vector2, Vector3 or Color3. |
| [GetParameter](#getparameter)`(name: string): (number \| boolean \| Vector2 \| Vector3 \| Color3)?` | Returns the value set with `SetParameter`, or `nil` if it wasn't set. |
| [ClearParameter](#clearparameter)`(name: string): ()` | Removes a parameter. |
| [SetTexture](#settexture)`(name: string, image: (AssetRef \| EditableImage)?): ()` | Swaps a named texture in the shader. |
| [GetTexture](#gettexture)`(name: string): AssetRef?` | Returns the image set with `SetTexture`, or `nil`. |
| [ClearTexture](#cleartexture)`(name: string): ()` | Removes a texture set with `SetTexture`, so the shader uses its own image again. |

### SetParameter

```lua
EffectMedium2D:SetParameter(name: string, value: number | boolean | Vector2 | Vector3 | Color3): ()
```

Sets a shader parameter: a number, boolean, Vector2, Vector3 or Color3. Any other value type raises an error. The shader reads it with `parameter("Name")`.

### GetParameter

```lua
EffectMedium2D:GetParameter(name: string): (number | boolean | Vector2 | Vector3 | Color3)?
```

Returns the value set with `SetParameter`, or `nil` if it wasn't set.

### ClearParameter

```lua
EffectMedium2D:ClearParameter(name: string): ()
```

Removes a parameter. The shader goes back to the parameter's default.

### SetTexture

```lua
EffectMedium2D:SetTexture(name: string, image: (AssetRef | EditableImage)?): ()
```

Swaps a named texture in the shader. The shader names a texture with `@texture("Name")`. Passing `nil` goes back to the shader's own image. The asset must be an image.

### GetTexture

```lua
EffectMedium2D:GetTexture(name: string): AssetRef?
```

Returns the image set with `SetTexture`, or `nil`.

### ClearTexture

```lua
EffectMedium2D:ClearTexture(name: string): ()
```

Removes a texture set with `SetTexture`, so the shader uses its own image again.

## Inherited defaults

These inherited properties start with a different value on EffectMedium2D than the page that declares them shows.

| Property | Declared by | Default here |
| --- | --- | --- |
| Active | [GuiObject](GuiObject.md) | `false` |
| BackgroundColor3 | [GuiObject](GuiObject.md) | `Color3.fromRGB(255, 255, 255)` |
| BackgroundTransparency | [GuiObject](GuiObject.md) | `1` |
| ClipsDescendants | [GuiObject](GuiObject.md) | `false` |
| Size | [GuiObject](GuiObject.md) | `UDim2.new(0, 200, 0, 200)` |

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

## See also

- [GUI objects › EffectMedium2D](../gui-objects.md#effectmedium2d)
