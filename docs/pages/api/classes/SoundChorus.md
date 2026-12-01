# SoundChorus

Thickens the sound with slightly delayed, moving copies.

- **Inherits:** [BaseInstance](BaseInstance.md) › [SoundModifier](SoundModifier.md) › **SoundChorus**
- **Creatable:** `Instance.new("SoundChorus")`. Studio's Insert menu lists it under Sound.

Also has everything from [SoundModifier](SoundModifier.md): the properties, methods and events of SoundModifier and the classes above it work on SoundChorus too. They are listed on those pages and not repeated here. SoundChorus adds no methods or events of its own.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Rate | `number` | `0.8` | Speed of the movement in Hz (0.05 to 10). |
| Depth | `number` | `0.5` | Amount of movement (0 to 1). |
| Mix | `number` | `0.5` | Level of the copies (0 to 1). |

## Example

```lua
local soundChorus = Instance.new("SoundChorus")
```

## See also

- [Audio › SoundChorus](../sound.md#soundchorus)
