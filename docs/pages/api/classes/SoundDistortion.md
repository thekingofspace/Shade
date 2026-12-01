# SoundDistortion

Saturates and clips the sound.

- **Inherits:** [BaseInstance](BaseInstance.md) › [SoundModifier](SoundModifier.md) › **SoundDistortion**
- **Creatable:** `Instance.new("SoundDistortion")`. Studio's Insert menu lists it under Sound.

Also has everything from [SoundModifier](SoundModifier.md): the properties, methods and events of SoundModifier and the classes above it work on SoundDistortion too. They are listed on those pages and not repeated here. SoundDistortion adds no methods or events of its own.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Drive | `number` | `4` | Amount of distortion (1 to 50). |
| Mix | `number` | `1` | Balance between the original (0) and the distorted sound (1). |

## Example

```lua
local soundDistortion = Instance.new("SoundDistortion")
```

## See also

- [Audio › SoundDistortion](../sound.md#sounddistortion)
