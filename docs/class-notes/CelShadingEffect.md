Flattens shading into a few bands of brightness, like cel animation.

Each pixel's brightness is rounded up to one of `Bands` levels while its hue is kept, so the lit side of a part is one flat color, the shaded side another. The brightest band is full brightness; darker bands are tinted toward `ShadowTint`. Black stays black.

## Properties

### Bands

Number of brightness levels (2 to 16).

### Smoothness

How soft the step between two bands is, as a share of a band (0 to 1). 0 is a hard edge.

### ShadowTint

Color multiplied into the darker bands, fully in the darkest band and not at all in the brightest. White keeps shadows neutral.

## Example

```lua
local cel = Instance.new("CelShadingEffect")
cel.Bands = 3
cel.ShadowTint = Color3.fromRGB(150, 140, 220)
cel.Parent = workspace.Hero.PostProcessingVolume
```
