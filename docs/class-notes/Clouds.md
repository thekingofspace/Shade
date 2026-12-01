A cloud layer on the sky dome.

Put it inside the [Skybox](Skybox.md).

## Properties

### Enabled

Hides the clouds when `false`.

### Cover

How much of the sky is covered (0 to 1).

### Density

How thick the clouds look (0 to 1).

### Color

Cloud color in daylight. Sunsets and night tint it.

### Scale

Size of the cloud shapes (0.1 to 10).

### Speed

How fast the clouds drift (0 to 50).

### WindAngle

Direction the clouds drift, in degrees (0 to 360).

## Example

```lua
local clouds = game:GetService("LightingService").Skybox.Clouds
clouds.Cover = 0.8
clouds.Speed = 4
```
