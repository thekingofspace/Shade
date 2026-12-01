# SoundEcho

Repeats the sound after a delay.

- **Inherits:** [BaseInstance](BaseInstance.md) › [SoundModifier](SoundModifier.md) › **SoundEcho**
- **Creatable:** `Instance.new("SoundEcho")`. Studio's Insert menu lists it under Sound.

Also has everything from [SoundModifier](SoundModifier.md): the properties, methods and events of SoundModifier and the classes above it work on SoundEcho too. They are listed on those pages and not repeated here. SoundEcho adds no methods or events of its own.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| DelayTime | `number` | `0.3` | Seconds between repeats (0.01 to 2). |
| Feedback | `number` | `0.4` | How much of each repeat feeds the next one (0 to 0.95). Higher gives more repeats. |
| Mix | `number` | `0.5` | Echo level added to the original sound (0 to 1). |

## Example

```lua
local soundEcho = Instance.new("SoundEcho")
```

## See also

- [Audio › SoundEcho](../sound.md#soundecho)
