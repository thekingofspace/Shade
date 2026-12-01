# SoundPan

Moves the sound between the left and right speakers.

- **Inherits:** [BaseInstance](BaseInstance.md) › [SoundModifier](SoundModifier.md) › **SoundPan**
- **Creatable:** `Instance.new("SoundPan")`. Studio's Insert menu lists it under Sound.

Also has everything from [SoundModifier](SoundModifier.md): the properties, methods and events of SoundModifier and the classes above it work on SoundPan too. They are listed on those pages and not repeated here. SoundPan adds no methods or events of its own.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Pan | `number` | `0` | -1 is full left, 0 is center, 1 is full right. |

## Example

```lua
local soundPan = Instance.new("SoundPan")
```

## See also

- [Audio › SoundPan](../sound.md#soundpan)
