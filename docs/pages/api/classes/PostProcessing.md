# PostProcessing

Color grading and lens effects for the whole screen.

- **Inherits:** [BaseInstance](BaseInstance.md) › **PostProcessing**
- **Creatable:** `Instance.new("PostProcessing")`. Studio's Insert menu lists it under Lighting.
- **Parent:** Studio's Insert menu offers it inside a [LightingService](LightingService.md).

Put it inside [LightingService](LightingService.md).

The first enabled PostProcessing in LightingService is used. Without one, the defaults below apply, except that bloom is 0.08 with Realistic lighting and off with Soft. Either way, the engine lowers saturation and raises contrast a little at night.

Also has everything from [BaseInstance](BaseInstance.md): the properties, methods and events of BaseInstance and the classes above it work on PostProcessing too. They are listed on those pages and not repeated here. PostProcessing adds no methods or events of its own.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Enabled | `boolean` | `true` | A disabled PostProcessing is skipped. |
| Exposure | `number` | `0` | Exposure offset in stops (-8 to 8). |
| Brightness | `number` | `0` | Brightens or darkens the image (-1 to 1). |
| Contrast | `number` | `0` | Raises or lowers contrast (-1 to 1). |
| Saturation | `number` | `0` | Raises or lowers saturation; -1 is grayscale (-1 to 1). |
| Temperature | `number` | `0` | Shifts the white balance warmer or cooler (-1 to 1). |
| Tint | `number` | `0` | Shifts the white balance along the green and magenta axis (-1 to 1). |
| Hue | `number` | `0` | Rotates all hues, in degrees (-180 to 180). |
| TintColor | [Color3](../datatypes.md#color3) | `Color3.fromRGB(255, 255, 255)` | Multiplies the final image. White changes nothing. |
| BloomIntensity | `number` | `0.12` | Strength of the glow around bright areas (0 to 1). 0 turns bloom off. |
| BloomThreshold | `number` | `0` | Brightness above which areas start to bloom (0 to 10). |
| Vignette | `number` | `0` | Darkening of the screen edges (0 to 1). |
| VignetteColor | [Color3](../datatypes.md#color3) | `Color3.fromRGB(0, 0, 0)` | Color of the vignette. |
| ChromaticAberration | `number` | `0` | Color fringing toward the screen edges (0 to 1). |
| Shader | [AssetRef](../datatypes.md#assetref)`?` (Shader) | `nil` | A shader asset. It is stored and saved, but the current renderer does not apply it. |

## Example

```lua
local post = Instance.new("PostProcessing")
post.Saturation = -0.3
post.Vignette = 0.4
post.Parent = game:GetService("LightingService")
```

## See also

- [Lighting › PostProcessing](../lighting.md#postprocessing)
