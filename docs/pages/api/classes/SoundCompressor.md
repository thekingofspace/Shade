# SoundCompressor

Evens out loud and quiet parts.

- **Inherits:** [BaseInstance](BaseInstance.md) › [SoundModifier](SoundModifier.md) › **SoundCompressor**
- **Creatable:** `Instance.new("SoundCompressor")`. Studio's Insert menu lists it under Sound.

Also has everything from [SoundModifier](SoundModifier.md): the properties, methods and events of SoundModifier and the classes above it work on SoundCompressor too. They are listed on those pages and not repeated here. SoundCompressor adds no methods or events of its own.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Threshold | `number` | `-18` | Level in decibels above which the sound is turned down (-60 to 0). |
| Ratio | `number` | `4` | How much to turn it down (1 to 20). 4 means 4 dB over the threshold comes out as 1 dB. |
| Attack | `number` | `0.01` | Seconds to react when the sound gets louder (0.001 to 1). |
| Release | `number` | `0.2` | Seconds to recover when it gets quieter (0.01 to 2). |

## Example

```lua
local muffle = Instance.new("SoundLowPass")
muffle.Cutoff = 500
muffle.Parent = music

local room = Instance.new("SoundReverb")
room.RoomSize = 0.8
room.Parent = music
```

## See also

- [Audio › SoundCompressor](../sound.md#soundcompressor)
