# Skybox

The container for the sky.

- **Inherits:** [BaseInstance](BaseInstance.md) › **Skybox**
- **Creatable:** `Instance.new("Skybox")`. Studio's Insert menu lists it under Lighting.

With a Skybox in LightingService, the scene gets a sky dome, a moving sun and moon, and the sky light that goes with them. Without one, the sun shines from a fixed direction over a plain dark background, and there are no clouds or fog. A Skybox without a [TimeOfDay](TimeOfDay.md) draws no sun, moon or stars, and lights the scene as at 14:00.

New scenes start with one Skybox.

Also has everything from [BaseInstance](BaseInstance.md): the properties, methods and events of BaseInstance and the classes above it work on Skybox too. They are listed on those pages and not repeated here. Skybox adds no properties, methods or events of its own.

## Example

```lua
local skybox = Instance.new("Skybox")
```

## See also

- [Lighting › Skybox](../lighting.md#skybox)
