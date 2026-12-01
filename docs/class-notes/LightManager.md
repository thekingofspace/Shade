Global settings for every part light and for the ambient light.

Put it inside [LightingService](LightingService.md).

The first LightManager in LightingService is used. Without one, the defaults below apply.

## Properties

### Enabled

When `false`, no part light shines and no [PartLight](PartLight.md) glows.

### Brightness

Multiplies the `Brightness` of every light (0 to 10).

### RangeScale

Multiplies the `Range` of every light (0 to 10).

### ShadowsEnabled

When `false`, no part light casts shadows.

### AmbientColor

Multiplies the ambient light color.

### AmbientBrightness

Multiplies the ambient light brightness (0 to 10).

## Example

```lua
local manager = game:GetService("LightingService").LightManager
manager.Brightness = 0.5
manager.ShadowsEnabled = false
```
