# SoundReverb

Adds room reverb.

- **Inherits:** [BaseInstance](BaseInstance.md) › [SoundModifier](SoundModifier.md) › **SoundReverb**
- **Creatable:** `Instance.new("SoundReverb")`. Studio's Insert menu lists it under Sound.

Also has everything from [SoundModifier](SoundModifier.md): the properties, methods and events of SoundModifier and the classes above it work on SoundReverb too. They are listed on those pages and not repeated here. SoundReverb adds no methods or events of its own.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| RoomSize | `number` | `0.6` | Size of the room (0 to 1). Larger rings longer. |
| Damping | `number` | `0.5` | How fast high frequencies fade in the tail (0 to 1). |
| Mix | `number` | `0.35` | Balance between the original (0) and the reverb (1). |

## Example

```lua
local soundReverb = Instance.new("SoundReverb")
```

## See also

- [Audio › SoundReverb](../sound.md#soundreverb)
