# LightingService

LightingService controls how the scene is lit.

- **Inherits:** [BaseInstance](BaseInstance.md) › [ServiceInstance](ServiceInstance.md) › **LightingService**
- **Service:** get it with `game:GetService("LightingService")`. Services can't be created, reparented, cloned or destroyed.
- **Scope:** Game: game (client) scripts only. Each scene tree has one.

It holds the [Skybox](Skybox.md) (time of day, clouds, atmosphere), [PostProcessing](PostProcessing.md) and [LightManager](LightManager.md). It exists in scene trees and runs on the client.

See [Lighting](../lighting.md) for the classes that live inside it.

Also has everything from [ServiceInstance](ServiceInstance.md): the properties, methods and events of ServiceInstance and the classes above it work on LightingService too. They are listed on those pages and not repeated here. LightingService adds no methods or events of its own.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Technology | [Enum.LightingTechnology](../enums.md#lightingtechnology) | `Enum.LightingTechnology.Realistic` | The lighting model used to render the scene. [More](#technology) |

### Technology

The lighting model used to render the scene.

- `Realistic` uses a physical atmosphere for the sky (when the scene has a Skybox), sun shadows, screen-space ambient occlusion (unless anti-aliasing is MSAA), filmic tone mapping and bloom by default.
- `Soft` turns off sun shadows and the physical sky, uses brighter ambient light and a simpler tone mapping, and has no bloom unless PostProcessing adds it.

Technology also changes what `Automatic` anti-aliasing means. See [RunService](RunService.md).

```lua
local LightingService = game:GetService("LightingService")
LightingService.Technology = Enum.LightingTechnology.Soft
```

## Example

```lua
local lightingService = game:GetService("LightingService")
```

## See also

- [LightingService guide](../services/LightingService.md)
