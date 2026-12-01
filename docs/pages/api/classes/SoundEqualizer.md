# SoundEqualizer

A three-band equalizer.

- **Inherits:** [BaseInstance](BaseInstance.md) › [SoundModifier](SoundModifier.md) › **SoundEqualizer**
- **Creatable:** `Instance.new("SoundEqualizer")`. Studio's Insert menu lists it under Sound.

Also has everything from [SoundModifier](SoundModifier.md): the properties, methods and events of SoundModifier and the classes above it work on SoundEqualizer too. They are listed on those pages and not repeated here. SoundEqualizer adds no methods or events of its own.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| LowGain | `number` | `0` | Gain in decibels below about 250 Hz (-80 to 12). |
| MidGain | `number` | `0` | Gain in decibels around 1000 Hz (-80 to 12). |
| HighGain | `number` | `0` | Gain in decibels above about 4000 Hz (-80 to 12). |

## Example

```lua
local soundEqualizer = Instance.new("SoundEqualizer")
```

## See also

- [Audio › SoundEqualizer](../sound.md#soundequalizer)
