# ColorGradeEffect

Color grading for the volume's parts only, with the same settings as [PostProcessing](PostProcessing.md).

- **Inherits:** [BaseInstance](BaseInstance.md) › [PostEffect](PostEffect.md) › **ColorGradeEffect**
- **Creatable:** `Instance.new("ColorGradeEffect")`. Studio's Insert menu lists it under Lighting.
- **Parent:** Studio's Insert menu offers it inside a [PostProcessingVolume](PostProcessingVolume.md).

It works on the image after tone mapping, like a photo editor, and comes on top of the global PostProcessing grade: a volume with every setting at its default changes nothing.

Also has everything from [PostEffect](PostEffect.md): the properties, methods and events of PostEffect and the classes above it work on ColorGradeEffect too. They are listed on those pages and not repeated here. ColorGradeEffect adds no methods or events of its own.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Exposure | `number` | `0` | Brightness in stops (-8 to 8). Each stop doubles or halves it. |
| Brightness | `number` | `0` | Brightens or darkens (-1 to 1). |
| Contrast | `number` | `0` | Raises or lowers contrast around mid-grey (-1 to 1). |
| Saturation | `number` | `0` | Raises or lowers saturation; -1 is grayscale (-1 to 1). |
| Temperature | `number` | `0` | Shifts the white balance warmer (positive) or cooler (negative) (-1 to 1). |
| Tint | `number` | `0` | Shifts the white balance toward magenta (positive) or green (negative) (-1 to 1). |
| Hue | `number` | `0` | Rotates all hues, in degrees (-180 to 180). |
| TintColor | [Color3](../datatypes.md#color3) | `Color3.fromRGB(255, 255, 255)` | Multiplies the result. White changes nothing. |

## Example

```lua
local grade = Instance.new("ColorGradeEffect")
grade.Saturation = -1
grade.Contrast = 0.2
grade.Parent = workspace.Flashback.PostProcessingVolume
```
