# SoundHighPass

Lets high frequencies through and cuts low ones, for thin sound.

- **Inherits:** [BaseInstance](BaseInstance.md) › [SoundModifier](SoundModifier.md) › **SoundHighPass**
- **Creatable:** `Instance.new("SoundHighPass")`. Studio's Insert menu lists it under Sound.

Also has everything from [SoundModifier](SoundModifier.md): the properties, methods and events of SoundModifier and the classes above it work on SoundHighPass too. They are listed on those pages and not repeated here. SoundHighPass adds no methods or events of its own.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Cutoff | `number` | `400` | Cutoff frequency in Hz (20 to 20000). |
| Resonance | `number` | `0.707` | Boost near the cutoff (0.1 to 10). |

## Example

```lua
local soundHighPass = Instance.new("SoundHighPass")
```

## See also

- [Audio › SoundHighPass](../sound.md#soundhighpass)
