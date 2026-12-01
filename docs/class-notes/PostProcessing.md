Color grading and lens effects for the whole screen.

Put it inside [LightingService](LightingService.md).

The first enabled PostProcessing in LightingService is used. Without one, the defaults below apply, except that bloom is 0.08 with Realistic lighting and off with Soft. Either way, the engine lowers saturation and raises contrast a little at night.

## Properties

### Enabled

A disabled PostProcessing is skipped.

### Exposure

Exposure offset in stops (-8 to 8).

### Brightness

Brightens or darkens the image (-1 to 1).

### Contrast

Raises or lowers contrast (-1 to 1).

### Saturation

Raises or lowers saturation; -1 is grayscale (-1 to 1).

### Temperature

Shifts the white balance warmer or cooler (-1 to 1).

### Tint

Shifts the white balance along the green and magenta axis (-1 to 1).

### Hue

Rotates all hues, in degrees (-180 to 180).

### TintColor

Multiplies the final image. White changes nothing.

### BloomIntensity

Strength of the glow around bright areas (0 to 1). 0 turns bloom off.

### BloomThreshold

Brightness above which areas start to bloom (0 to 10).

### Vignette

Darkening of the screen edges (0 to 1).

### VignetteColor

Color of the vignette.

### ChromaticAberration

Color fringing toward the screen edges (0 to 1).

### Shader

A shader asset. It is stored and saved, but the current renderer does not apply it.

## Example

```lua
local post = Instance.new("PostProcessing")
post.Saturation = -0.3
post.Vignette = 0.4
post.Parent = game:GetService("LightingService")
```
