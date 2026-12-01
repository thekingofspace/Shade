# SoundOutput

The end of a wire path: where a [SoundEmitter](SoundEmitter.md)'s sound is heard.

- **Inherits:** [BaseInstance](BaseInstance.md) › **SoundOutput**
- **Creatable:** `Instance.new("SoundOutput")`. Studio's Insert menu lists it under Sound.

Put it inside a [BasePart](BasePart.md) to play the path in 3D from that part. Elsewhere it plays flat.

Also has everything from [BaseInstance](BaseInstance.md): the properties, methods and events of BaseInstance and the classes above it work on SoundOutput too. They are listed on those pages and not repeated here. SoundOutput adds no methods or events of its own.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Volume | `number` | `1` | Multiplied with the emitter's volume (0 to 10). |
| RollOffMinDistance | `number` | `10` | 3D only. Full volume within this many studs (0 to 100000). |
| RollOffMaxDistance | `number` | `100` | 3D only. Silent beyond this many studs (0 to 100000). |

## Example

```lua
local soundOutput = Instance.new("SoundOutput")
```

## See also

- [Audio › SoundOutput](../sound.md#soundoutput)
