# EffectMedium

A box of space filled by a shader.

- **Inherits:** [BaseInstance](BaseInstance.md) › **EffectMedium**
- **Creatable:** `Instance.new("EffectMedium")`. Studio's Insert menu lists it under Rendering.

Use it for smoke, fog banks, fire, magic and other volume effects.

Put it in Workspace, at any depth. The shader must be a `.shadcode` file with a `medium` function (see [Shaders](../../shaders.md#effect-mediums)). The engine marches a ray through the box for each pixel and asks the shader for a color and a density at each step. Denser samples block more of what is behind. Scene geometry inside the box cuts the effect off at the right depth. It casts no shadows and isn't picked by raycasts or clicks.

Inside a [BasePart](BasePart.md), a [Model](Model.md), a [Bone](Bone.md) or another EffectMedium, its `CFrame` is an offset from that parent, so it moves and turns with it. Anywhere else, `CFrame` is in world space.

Studio's Properties panel lists the shader's parameters and named textures under **Shader Parameters** (see [Shaders](../../shaders.md#editing-in-studio)).

EffectMedium has the same shader methods as [Material](Material.md).

The cost grows with how much of the screen the box covers times `Steps`: a 40×20×40 box filling most of a 1600×900 view at the default 48 steps took about 3.6 ms of GPU time on an RTX 4070. Lower `Steps` for large boxes. `LightManager.EffectMediumsEnabled = false` turns every EffectMedium off, and `RunService.GraphicsQuality` caps `Steps` on slower machines (16 on `Low`, 24 on `Medium`, 48 on `High`).

Also has everything from [BaseInstance](BaseInstance.md): the properties, methods and events of BaseInstance and the classes above it work on EffectMedium too. They are listed on those pages and not repeated here. EffectMedium adds no events of its own.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| CFrame | [CFrame](../datatypes.md#cframe) | `CFrame.identity` | Center and rotation of the box. An offset from the parent when the parent is a part, model, bone or EffectMedium. |
| Position | [Vector3](../datatypes.md#vector3) | `Vector3.new(0, 0, 0)` | Center of the box. Not saved; it is part of `CFrame`. |
| Size | [Vector3](../datatypes.md#vector3) | `Vector3.new(8, 8, 8)` | Size of the box in studs. |
| Shader | [AssetRef](../datatypes.md#assetref)`?` (Shader) | `nil` | A `.shadcode` shader with `fn medium`. Without one, nothing is drawn. |
| Enabled | `boolean` | `true` | Hides the effect when `false`. |
| Color | [Color3](../datatypes.md#color3) | `Color3.fromRGB(255, 255, 255)` | Passed to the shader as `input.color`. |
| Transparency | `number` | `0` | Fades the whole effect (0 to 1). At 1 it is hidden. |
| Density | `number` | `1` | Multiplies the density the shader returns (0 to 1000). |
| Steps | `number` | `48` | Samples per pixel (1 to 256). More steps look smoother and cost more. |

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
EffectMedium:SetParameter(name: string, value: number | boolean | Vector2 | Vector3 | Color3): ()
```

Sets a shader parameter: a number, boolean, Vector2, Vector3 or Color3. Any other value type raises an error. The shader reads it with `parameter("Name")`.

### GetParameter

```lua
EffectMedium:GetParameter(name: string): (number | boolean | Vector2 | Vector3 | Color3)?
```

Returns the value set with `SetParameter`, or `nil` if it wasn't set.

### ClearParameter

```lua
EffectMedium:ClearParameter(name: string): ()
```

Removes a parameter. The shader goes back to the parameter's default.

### SetTexture

```lua
EffectMedium:SetTexture(name: string, image: (AssetRef | EditableImage)?): ()
```

Swaps a named texture in the shader. The shader names a texture with `@texture("Name")`. Passing `nil` goes back to the shader's own image. The asset must be an image.

### GetTexture

```lua
EffectMedium:GetTexture(name: string): AssetRef?
```

Returns the image set with `SetTexture`, or `nil`.

### ClearTexture

```lua
EffectMedium:ClearTexture(name: string): ()
```

Removes a texture set with `SetTexture`, so the shader uses its own image again.

## Example

```lua
local trail = Instance.new("EffectMedium")
trail.Shader = game:GetService("AssetService"):GetAsset("shaders/Smoke.shadcode")
trail.Size = Vector3.new(3, 3, 6)
trail.CFrame = CFrame.new(0, 0, 4)
trail.Parent = workspace.Rocket
```

```lua
local smoke = Instance.new("EffectMedium")
smoke.Shader = game:GetService("AssetService"):GetAsset("shaders/Smoke.shadcode")
smoke.Size = Vector3.new(12, 16, 12)
smoke.Position = Vector3.new(0, 8, 0)
smoke.Color = Color3.fromRGB(200, 200, 210)
smoke.Parent = workspace
smoke:SetParameter("Speed", 0.8)
```

```lua
local fire = workspace.Campfire.Flames
fire:SetTexture("Flipbook", game:GetService("AssetService"):GetAsset("textures/fire_sheet.png"))
fire:SetParameter("Frame", 0)
game:GetService("RunService").Heartbeat:BindAction("flipbook", function()
	fire:SetParameter("Frame", math.floor(os.clock() * 24) % 16)
end)
```

## See also

- [World › EffectMedium](../world.md#effectmedium)
