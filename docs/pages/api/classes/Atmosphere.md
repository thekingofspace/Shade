# Atmosphere

Distance fog and the haze on the sky.

- **Inherits:** [BaseInstance](BaseInstance.md) › **Atmosphere**
- **Creatable:** `Instance.new("Atmosphere")`. Studio's Insert menu lists it under Lighting.
- **Parent:** Studio's Insert menu offers it inside a [Skybox](Skybox.md).

Put it inside the [Skybox](Skybox.md).

`Density` sets how far you can see: at 0 there is no distance fog, and at 1 the fog closes in to about 12 studs. Low values are a light haze that only touches far scenery: 0.05 hazes things tens of thousands of studs away, 0.15 about 6,000 studs, 0.3 about 800 studs, 0.5 about 300 studs and 0.8 about 30 studs. Dense fog also dims the sun. With Realistic lighting, dense fog covers the sky dome too, so the sky fades into the fog instead of showing through it.

Also has everything from [BaseInstance](BaseInstance.md): the properties, methods and events of BaseInstance and the classes above it work on Atmosphere too. They are listed on those pages and not repeated here. Atmosphere adds no methods or events of its own.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Density | `number` | `0.35` | Thickness of the fog (0 to 1). |
| Offset | `number` | `0.25` | How high the haze climbs up the sky from the horizon (0 to 1). |
| Color | [Color3](../datatypes.md#color3) | `Color3.new(0.78, 0.81, 0.86)` | Color of the fog and haze in daylight. Night and dusk change it. |
| Decay | [Color3](../datatypes.md#color3) | `Color3.new(0.58, 0.47, 0.4)` | Color of the glow around the sun near the horizon, strongest at sunset. It also tints the fog at dusk. |
| FogHeight | `number` | `0` | Raises the haze further up the sky, on top of `Offset` (0 to 1). |
| Glare | `number` | `0.3` | Strength of the glow around the sun, in the sky and in the fog when looking toward it (0 to 10). |
| Haze | `number` | `1` | Strength of the haze near the horizon (0 to 10). |

## Example

```lua
local atmosphere = game:GetService("LightingService").Skybox.Atmosphere
atmosphere.Density = 0.8
atmosphere.Color = Color3.fromRGB(180, 190, 200)
```

## See also

- [Lighting › Atmosphere](../lighting.md#atmosphere)
