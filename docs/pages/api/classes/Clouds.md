# Clouds

One cloud layer on the sky dome.

- **Inherits:** [BaseInstance](BaseInstance.md) › **Clouds**
- **Creatable:** `Instance.new("Clouds")`. Studio's Insert menu lists it under Lighting.
- **Parent:** Studio's Insert menu offers it inside a [Skybox](Skybox.md).

Put it inside the [Skybox](Skybox.md). A Skybox can hold up to four enabled Clouds; each one is a separate layer, so you can mix a high, thin, streaky layer with low, puffy clouds. Layers are drawn from the highest `Altitude` down, so lower layers cover higher ones. A single Clouds with the default `Altitude` and `Stretch` looks exactly like the one cloud layer older scenes had.

Layers are painted on the sky, so they never get closer as the camera moves. For clouds you can fly into, use [VolumetricClouds](VolumetricClouds.md).

Also has everything from [BaseInstance](BaseInstance.md): the properties, methods and events of BaseInstance and the classes above it work on Clouds too. They are listed on those pages and not repeated here. Clouds adds no methods or events of its own.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Enabled | `boolean` | `true` | Hides the layer when `false`. Disabled layers don't count toward the limit of four. |
| Cover | `number` | `0.45` | How much of the sky is covered (0 to 1). |
| Density | `number` | `0.8` | How thick the clouds look (0 to 1). |
| Color | [Color3](../datatypes.md#color3) | `Color3.fromRGB(255, 255, 255)` | Cloud color in daylight. Sunsets and night tint it. |
| Scale | `number` | `1` | Size of the cloud shapes (0.1 to 10). |
| Altitude | `number` | `2000` | Height of the layer in studs (100 to 20000). Higher layers draw behind lower ones, look smaller and drift more slowly across the sky. 2000 is the classic single-layer look. |
| Speed | `number` | `1` | How fast the clouds drift (0 to 50). |
| WindAngle | `number` | `30` | Direction the clouds drift, in degrees (0 to 360). |
| Stretch | `number` | `1` | Stretches the cloud shapes along `WindAngle` (1 to 8). 1 keeps them round; 4 to 8 gives cirrus streaks. |

## Example

```lua
local skybox = game:GetService("LightingService").Skybox
local cirrus = Instance.new("Clouds")
cirrus.Name = "Cirrus"
cirrus.Altitude = 9000
cirrus.Cover = 0.55
cirrus.Density = 0.45
cirrus.Stretch = 6
cirrus.Parent = skybox
```

## See also

- [Lighting › Clouds](../lighting.md#clouds)
