# SoundLowPass

Lets low frequencies through and cuts high ones, for muffled sound.

- **Inherits:** [BaseInstance](BaseInstance.md) › [SoundModifier](SoundModifier.md) › **SoundLowPass**
- **Creatable:** `Instance.new("SoundLowPass")`. Studio's Insert menu lists it under Sound.

Also has everything from [SoundModifier](SoundModifier.md): the properties, methods and events of SoundModifier and the classes above it work on SoundLowPass too. They are listed on those pages and not repeated here. SoundLowPass adds no methods or events of its own.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Cutoff | `number` | `800` | Cutoff frequency in Hz (20 to 20000). |
| Resonance | `number` | `0.707` | Boost near the cutoff (0.1 to 10). Higher values ring. |

## Example

```lua
local soundLowPass = Instance.new("SoundLowPass")
```

## See also

- [Audio › SoundLowPass](../sound.md#soundlowpass)
