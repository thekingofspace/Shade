# Clouds

A cloud layer on the sky dome.

- **Inherits:** [BaseInstance](BaseInstance.md) › **Clouds**
- **Creatable:** `Instance.new("Clouds")`. Studio's Insert menu lists it under Lighting.
- **Parent:** Studio's Insert menu offers it inside a [Skybox](Skybox.md).

Put it inside the [Skybox](Skybox.md).

Also has everything from [BaseInstance](BaseInstance.md): the properties, methods and events of BaseInstance and the classes above it work on Clouds too. They are listed on those pages and not repeated here. Clouds adds no methods or events of its own.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Enabled | `boolean` | `true` | Hides the clouds when `false`. |
| Cover | `number` | `0.45` | How much of the sky is covered (0 to 1). |
| Density | `number` | `0.8` | How thick the clouds look (0 to 1). |
| Color | [Color3](../datatypes.md#color3) | `Color3.fromRGB(255, 255, 255)` | Cloud color in daylight. Sunsets and night tint it. |
| Scale | `number` | `1` | Size of the cloud shapes (0.1 to 10). |
| Speed | `number` | `1` | How fast the clouds drift (0 to 50). |
| WindAngle | `number` | `30` | Direction the clouds drift, in degrees (0 to 360). |

## Example

```lua
local clouds = game:GetService("LightingService").Skybox.Clouds
clouds.Cover = 0.8
clouds.Speed = 4
```

## See also

- [Lighting › Clouds](../lighting.md#clouds)
