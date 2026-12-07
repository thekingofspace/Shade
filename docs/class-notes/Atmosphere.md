Distance fog and the haze on the sky.

Put it inside the [Skybox](Skybox.md).

`Density` sets how far you can see: at 0 there is no distance fog, and at 1 the fog closes in to about 12 studs. Low values are a light haze that only touches far scenery: 0.05 hazes things tens of thousands of studs away, 0.15 about 6,000 studs, 0.3 about 800 studs, 0.5 about 300 studs and 0.8 about 30 studs. Dense fog also dims the sun. With Realistic lighting, dense fog covers the sky dome too, so the sky fades into the fog instead of showing through it.

## Properties

### Density

Thickness of the fog (0 to 1).

### Offset

How high the haze climbs up the sky from the horizon (0 to 1).

### Color

Color of the fog and haze in daylight. Night and dusk change it.

### Decay

Color of the glow around the sun near the horizon, strongest at sunset. It also tints the fog at dusk.

### FogHeight

Raises the haze further up the sky, on top of `Offset` (0 to 1).

### Glare

Strength of the glow around the sun, in the sky and in the fog when looking toward it (0 to 10).

### Haze

Strength of the haze near the horizon (0 to 10).

## Example

```lua
local atmosphere = game:GetService("LightingService").Skybox.Atmosphere
atmosphere.Density = 0.8
atmosphere.Color = Color3.fromRGB(180, 190, 200)
```
