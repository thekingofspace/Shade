# SoundPitch

Changes the playback speed, and with it the pitch.

- **Inherits:** [BaseInstance](BaseInstance.md) › [SoundModifier](SoundModifier.md) › **SoundPitch**
- **Creatable:** `Instance.new("SoundPitch")`. Studio's Insert menu lists it under Sound.

It is not a separate effect: it multiplies the source's speed, so the sound also gets shorter or longer. Several SoundPitch modifiers multiply together. It works on a Sound and on SoundEmitter paths, not on a WiredSound. A disabled SoundPitch counts as 1.

Also has everything from [SoundModifier](SoundModifier.md): the properties, methods and events of SoundModifier and the classes above it work on SoundPitch too. They are listed on those pages and not repeated here. SoundPitch adds no methods or events of its own.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Pitch | `number` | `1` | Speed multiplier (0.25 to 4). 2 is one octave up. |

## Example

```lua
local soundPitch = Instance.new("SoundPitch")
```

## See also

- [Audio › SoundPitch](../sound.md#soundpitch)
