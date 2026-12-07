# CelShadingEffect

Flattens shading into a few bands of brightness, like cel animation.

- **Inherits:** [BaseInstance](BaseInstance.md) › [PostEffect](PostEffect.md) › **CelShadingEffect**
- **Creatable:** `Instance.new("CelShadingEffect")`. Studio's Insert menu lists it under Lighting.
- **Parent:** Studio's Insert menu offers it inside a [PostProcessingVolume](PostProcessingVolume.md).

Each pixel's brightness is rounded up to one of `Bands` levels while its hue is kept, so the lit side of a part is one flat color, the shaded side another. The brightest band is full brightness; darker bands are tinted toward `ShadowTint`. Black stays black.

Also has everything from [PostEffect](PostEffect.md): the properties, methods and events of PostEffect and the classes above it work on CelShadingEffect too. They are listed on those pages and not repeated here. CelShadingEffect adds no methods or events of its own.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Bands | `number` | `3` | Number of brightness levels (2 to 16). |
| Smoothness | `number` | `0.08` | How soft the step between two bands is, as a share of a band (0 to 1). 0 is a hard edge. |
| ShadowTint | [Color3](../datatypes.md#color3) | `Color3.new(0.72, 0.74, 0.92)` | Color multiplied into the darker bands, fully in the darkest band and not at all in the brightest. White keeps shadows neutral. |

## Example

```lua
local cel = Instance.new("CelShadingEffect")
cel.Bands = 3
cel.ShadowTint = Color3.fromRGB(150, 140, 220)
cel.Parent = workspace.Hero.PostProcessingVolume
```
