# PostProcessingVolume

Applies screen effects only to the pixels drawn by a group of parts, for example a cartoon look on one model while the rest of the scene stays realistic. It has no position or size: the parts decide where the effects show.

- **Inherits:** [BaseInstance](BaseInstance.md) › **PostProcessingVolume**
- **Creatable:** `Instance.new("PostProcessingVolume")`. Studio's Insert menu lists it under Lighting.
- **Parent:** Studio's Insert menu offers it inside a [Workspace](Workspace.md) or a [Model](Model.md) or a [Folder](Folder.md) or a [BasePart](BasePart.md).

The target is `Adornee`, or the volume's parent when `Adornee` is `nil`: a [Model](Model.md), [Folder](Folder.md), [BasePart](BasePart.md) or [LayerInstance](LayerInstance.md) in [Workspace](Workspace.md). Every BasePart in the target is affected, the target itself included. A volume parented directly to Workspace without an `Adornee` covers every part in Workspace. Volumes outside Workspace, or whose target is outside it, do nothing.

The effects are the volume's children, applied in child order: [OutlineEffect](OutlineEffect.md), [CelShadingEffect](CelShadingEffect.md), [PosterizeEffect](PosterizeEffect.md), [PixelateEffect](PixelateEffect.md), [ColorGradeEffect](ColorGradeEffect.md), [BlurEffect](BlurEffect.md) and [ShaderEffect](ShaderEffect.md). Disabled effects and effects with `Intensity` 0 are skipped; at most 8 effects per volume are used.

- The innermost volume wins: a part inside a model with its own volume takes only that volume's effects. An enabled volume with no effects keeps its target plain inside an outer volume. When two volumes target the same instance, the first one in the tree is used.
- Only the visible pixels of the target change. A part behind another part is not affected there, and nothing changes behind a part that hides the target.
- Inside an [OverlapBox](OverlapBox.md) layer, only the part of the layer that shows is affected, so a cut-out can look different from the base around it.
- Up to 31 volumes with effects apply at once; extra ones are skipped.

The effects run after tone mapping, on the image as it will be shown, and before the [PostProcessing](PostProcessing.md) color lookup table and FXAA. They show in Studio's viewport as in the game. See [Post-processing volumes](../../post-volumes.md) for how they are drawn and what they cost. `LightManager.PostVolumesEnabled = false` turns every volume off and frees the mask camera.

Also has everything from [BaseInstance](BaseInstance.md): the properties, methods and events of BaseInstance and the classes above it work on PostProcessingVolume too. They are listed on those pages and not repeated here. PostProcessingVolume adds no methods or events of its own.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Adornee | [BaseInstance](BaseInstance.md)`?` | `nil` | The instance whose parts get the effects. `nil` means the parent. |
| Enabled | `boolean` | `true` | Turns the volume off when `false`. Parts then fall back to an enclosing volume, if any. |

## Example

```lua
local volume = Instance.new("PostProcessingVolume")
local bands = Instance.new("CelShadingEffect")
bands.Bands = 3
bands.Parent = volume
local outline = Instance.new("OutlineEffect")
outline.Thickness = 3
outline.Parent = volume
volume.Parent = workspace.Hero
```

## See also

- [Lighting › PostProcessingVolume](../lighting.md#postprocessingvolume)
