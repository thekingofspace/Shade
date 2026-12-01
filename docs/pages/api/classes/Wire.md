# Wire

Connects two sound instances.

- **Inherits:** [BaseInstance](BaseInstance.md) › **Wire**
- **Creatable:** `Instance.new("Wire")`. Studio's Insert menu lists it under Sound.

A wire carries sound from `SourceInstance` to `TargetInstance`. The source is a SoundEmitter or a modifier; the target is a modifier or a SoundOutput. The wire can sit anywhere in the game tree. A source can have several wires, which splits the sound into several paths. A wire with a missing or destroyed end does nothing. Wires are read again every frame, so you can rewire while a sound plays.

Also has everything from [BaseInstance](BaseInstance.md): the properties, methods and events of BaseInstance and the classes above it work on Wire too. They are listed on those pages and not repeated here. Wire adds no methods or events of its own.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| SourceInstance | [BaseInstance](BaseInstance.md)`?` | `nil` | Where the sound comes from. |
| TargetInstance | [BaseInstance](BaseInstance.md)`?` | `nil` | Where the sound goes. |

## Example

```lua
local wire = Instance.new("Wire")
```

## See also

- [Audio › Wire](../sound.md#wire)
