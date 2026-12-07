# PostEffect

The abstract base of every effect inside a [PostProcessingVolume](PostProcessingVolume.md).

- **Inherits:** [BaseInstance](BaseInstance.md) › **PostEffect**
- **Inherited by:** [BlurEffect](BlurEffect.md), [CelShadingEffect](CelShadingEffect.md), [ColorGradeEffect](ColorGradeEffect.md), [OutlineEffect](OutlineEffect.md), [PixelateEffect](PixelateEffect.md), [PosterizeEffect](PosterizeEffect.md), [ShaderEffect](ShaderEffect.md)
- **Abstract:** it can't be created. It describes what the classes that inherit it share.
- **Parent:** Studio's Insert menu offers it inside a [PostProcessingVolume](PostProcessingVolume.md).

Put effects directly inside a volume. They apply in child order to the pixels the volume covers, each one to the result of the one before, so an outline followed by a blur gives a soft outline while a blur followed by an outline gives a sharp one. Effects anywhere else do nothing.

Also has everything from [BaseInstance](BaseInstance.md): the properties, methods and events of BaseInstance and the classes above it work on PostEffect too. They are listed on those pages and not repeated here. PostEffect adds no methods or events of its own.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Enabled | `boolean` | `true` | When `false`, the effect is skipped. |
| Intensity | `number` | `1` | How much of the effect to blend in (0 to 1). 0 skips it. |
