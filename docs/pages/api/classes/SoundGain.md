# SoundGain

Changes the volume.

- **Inherits:** [BaseInstance](BaseInstance.md) › [SoundModifier](SoundModifier.md) › **SoundGain**
- **Creatable:** `Instance.new("SoundGain")`. Studio's Insert menu lists it under Sound.

Also has everything from [SoundModifier](SoundModifier.md): the properties, methods and events of SoundModifier and the classes above it work on SoundGain too. They are listed on those pages and not repeated here. SoundGain adds no methods or events of its own.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Volume | `number` | `1` | Volume multiplier (0 to 10). |

## Example

```lua
local soundGain = Instance.new("SoundGain")
```

## See also

- [Audio › SoundGain](../sound.md#soundgain)
