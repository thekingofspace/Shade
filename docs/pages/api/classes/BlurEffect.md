# BlurEffect

Blurs the volume's parts.

- **Inherits:** [BaseInstance](BaseInstance.md) › [PostEffect](PostEffect.md) › **BlurEffect**
- **Creatable:** `Instance.new("BlurEffect")`. Studio's Insert menu lists it under Lighting.
- **Parent:** Studio's Insert menu offers it inside a [PostProcessingVolume](PostProcessingVolume.md).

Each pixel is averaged with 32 samples spread over a disc of `Radius` pixels. Only the volume's own visible pixels are sampled, so the parts look soft inside while their outline stays sharp and the background never smears into them.

Also has everything from [PostEffect](PostEffect.md): the properties, methods and events of PostEffect and the classes above it work on BlurEffect too. They are listed on those pages and not repeated here. BlurEffect adds no methods or events of its own.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Radius | `number` | `6` | Blur radius in screen pixels (0 to 32). Below 0.5 the effect is skipped. |

## Example

```lua
local blurEffect = Instance.new("BlurEffect")
```
