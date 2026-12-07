# PosterizeEffect

Reduces each color channel to a few levels, for a printed or retro look.

- **Inherits:** [BaseInstance](BaseInstance.md) › [PostEffect](PostEffect.md) › **PosterizeEffect**
- **Creatable:** `Instance.new("PosterizeEffect")`. Studio's Insert menu lists it under Lighting.
- **Parent:** Studio's Insert menu offers it inside a [PostProcessingVolume](PostProcessingVolume.md).

The levels are spread evenly in display brightness, so dark and light areas get the same number of steps.

Also has everything from [PostEffect](PostEffect.md): the properties, methods and events of PostEffect and the classes above it work on PosterizeEffect too. They are listed on those pages and not repeated here. PosterizeEffect adds no methods or events of its own.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Levels | `number` | `5` | Number of levels per channel (2 to 64). |

## Example

```lua
local posterizeEffect = Instance.new("PosterizeEffect")
```
