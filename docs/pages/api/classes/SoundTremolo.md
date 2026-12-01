# SoundTremolo

Pulses the volume up and down.

- **Inherits:** [BaseInstance](BaseInstance.md) › [SoundModifier](SoundModifier.md) › **SoundTremolo**
- **Creatable:** `Instance.new("SoundTremolo")`. Studio's Insert menu lists it under Sound.

Also has everything from [SoundModifier](SoundModifier.md): the properties, methods and events of SoundModifier and the classes above it work on SoundTremolo too. They are listed on those pages and not repeated here. SoundTremolo adds no methods or events of its own.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Rate | `number` | `5` | Pulses per second (0.1 to 30). |
| Depth | `number` | `0.5` | How far the volume dips (0 to 1). |

## Example

```lua
local soundTremolo = Instance.new("SoundTremolo")
```

## See also

- [Audio › SoundTremolo](../sound.md#soundtremolo)
