# VolumetricClouds

Thick 3D clouds in the world that you can fly into and through.

- **Inherits:** [BaseInstance](BaseInstance.md) › **VolumetricClouds**
- **Creatable:** `Instance.new("VolumetricClouds")`. Studio's Insert menu lists it under Lighting.
- **Parent:** Studio's Insert menu offers it inside a [Skybox](Skybox.md).

Put it inside the [Skybox](Skybox.md). The engine uses the first enabled VolumetricClouds. The clouds fill a layer between `Altitude` and `Altitude + Thickness` studs that covers the whole map; they are lit by the sun (and by the moon at night) through [TimeOfDay](TimeOfDay.md), drift with the wind, cast shadows on the ground, and fade into the [Atmosphere](Atmosphere.md) fog with distance. Parts and terrain hide clouds behind them and can stand inside them.

The clouds are raymarched at reduced resolution and smoothed over a few frames, then upscaled with the depth buffer so edges against parts stay sharp. `Quality` sets the cost. Without an enabled VolumetricClouds nothing is rendered or kept in memory. `LightManager.VolumetricCloudsEnabled = false` turns them off everywhere, and `RunService.GraphicsQuality` caps `Quality` on slower machines.

Also has everything from [BaseInstance](BaseInstance.md): the properties, methods and events of BaseInstance and the classes above it work on VolumetricClouds too. They are listed on those pages and not repeated here. VolumetricClouds adds no methods or events of its own.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Enabled | `boolean` | `true` | Turns the clouds off. |
| Cover | `number` | `0.5` | How much of the sky is cloudy (0 to 1). Around 0.9 and above the sky is overcast. |
| Density | `number` | `0.5` | How opaque the clouds are (0 to 1). Low values give soft, see-through clouds; inside a dense cloud you can only see a few dozen studs. |
| Quality | [Enum.CloudQuality](../enums.md#cloudquality) | `Enum.CloudQuality.Medium` | `Enum.CloudQuality`. `Low` marches at a quarter of the screen resolution with fewer steps and no detail noise, `Medium` at half resolution, `High` at half resolution with twice the steps of `Medium`. Measured GPU time at 1920×1080 on an RTX 4070: `Low` 0.15–0.45 ms, `Medium` 0.45–1.3 ms, `High` 1.0–2.3 ms (the most when flying inside the clouds). |
| Distance | `number` | `20000` | How far away clouds are drawn, in studs (500 to 100000). They fade out over the last 40%. |
| Altitude | `number` | `600` | Height of the cloud base in studs. |
| Thickness | `number` | `500` | Height of the cloud layer in studs (10 to 10000). |
| Scale | `number` | `1` | Size of the cloud shapes (0.05 to 20). At 1, single clouds are a few hundred to a thousand studs across. |
| Detail | `number` | `0.6` | How much small-scale erosion breaks up the cloud edges (0 to 1). `Low` quality skips it. |
| Color | [Color3](../datatypes.md#color3) | `Color3.fromRGB(255, 255, 255)` | Cloud color in full light. It multiplies sunlight, moonlight and sky light. |
| Absorption | `number` | `0.3` | How dark the cloud interiors and undersides get (0 to 1). |
| CastShadows | `boolean` | `true` | Darkens the ground and parts under thick clouds. Shadows reach up to 4000 studs from the camera. |
| Speed | `number` | `10` | How fast the clouds move with the wind, in studs per second (0 to 1000). |
| WindAngle | `number` | `30` | Direction the clouds move, in degrees (0 to 360). |

## Example

```lua
local clouds = Instance.new("VolumetricClouds")
clouds.Altitude = 400
clouds.Thickness = 600
clouds.Cover = 0.6
clouds.Quality = Enum.CloudQuality.High
clouds.Parent = game:GetService("LightingService").Skybox
```

## See also

- [Lighting › VolumetricClouds](../lighting.md#volumetricclouds)
