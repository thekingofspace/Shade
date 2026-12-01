# LightManager

Global settings for every part light and for the ambient light.

- **Inherits:** [BaseInstance](BaseInstance.md) › **LightManager**
- **Creatable:** `Instance.new("LightManager")`. Studio's Insert menu lists it under Lighting.
- **Parent:** Studio's Insert menu offers it inside a [LightingService](LightingService.md).

Put it inside [LightingService](LightingService.md).

The first LightManager in LightingService is used. Without one, the defaults below apply.

Also has everything from [BaseInstance](BaseInstance.md): the properties, methods and events of BaseInstance and the classes above it work on LightManager too. They are listed on those pages and not repeated here. LightManager adds no methods or events of its own.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Enabled | `boolean` | `true` | When `false`, no part light shines and no [PartLight](PartLight.md) glows. |
| Brightness | `number` | `1` | Multiplies the `Brightness` of every light (0 to 10). |
| RangeScale | `number` | `1` | Multiplies the `Range` of every light (0 to 10). |
| ShadowsEnabled | `boolean` | `true` | When `false`, no part light casts shadows. |
| AmbientColor | [Color3](../datatypes.md#color3) | `Color3.fromRGB(255, 255, 255)` | Multiplies the ambient light color. |
| AmbientBrightness | `number` | `1` | Multiplies the ambient light brightness (0 to 10). |

## Example

```lua
local manager = game:GetService("LightingService").LightManager
manager.Brightness = 0.5
manager.ShadowsEnabled = false
```

## See also

- [Lighting › LightManager](../lighting.md#lightmanager)
