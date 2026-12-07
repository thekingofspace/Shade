# PixelateEffect

Shows the volume's parts as large pixels.

- **Inherits:** [BaseInstance](BaseInstance.md) › [PostEffect](PostEffect.md) › **PixelateEffect**
- **Creatable:** `Instance.new("PixelateEffect")`. Studio's Insert menu lists it under Lighting.
- **Parent:** Studio's Insert menu offers it inside a [PostProcessingVolume](PostProcessingVolume.md).

The screen is cut into squares of `PixelSize` pixels, lined up with the corner of the view. Each square shows the average color of the volume's visible pixels inside it, sampled at up to 16 points. Only the volume's own pixels change and only its own pixels are averaged, so the outline of the parts stays sharp and nothing behind them bleeds in.

Also has everything from [PostEffect](PostEffect.md): the properties, methods and events of PostEffect and the classes above it work on PixelateEffect too. They are listed on those pages and not repeated here. PixelateEffect adds no methods or events of its own.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| PixelSize | `number` | `6` | Size of a square in screen pixels (1 to 64). 1 skips the effect. |

## Example

```lua
local pixelateEffect = Instance.new("PixelateEffect")
```
