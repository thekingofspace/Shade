# LightingService

LightingService controls how the scene is lit. It holds the [Skybox](../lighting.md#skybox) (time of day, clouds, atmosphere), [PostProcessing](../lighting.md#postprocessing) and [LightManager](../lighting.md#lightmanager). It exists in scene trees and runs on the client.

See [Lighting](../lighting.md) for the classes that live inside it.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Technology | [Enum.LightingTechnology](../enums.md#lightingtechnology) | `Realistic` | The lighting model used to render the scene. |

### Technology

- `Realistic` uses a physical atmosphere for the sky (when the scene has a Skybox), sun shadows, screen-space ambient occlusion (unless anti-aliasing is MSAA), filmic tone mapping and bloom by default.
- `Soft` turns off sun shadows and the physical sky, uses brighter ambient light and a simpler tone mapping, and has no bloom unless PostProcessing adds it.

Technology also changes what `Automatic` anti-aliasing means. See [RunService](RunService.md).

```lua
local LightingService = game:GetService("LightingService")
LightingService.Technology = Enum.LightingTechnology.Soft
```
