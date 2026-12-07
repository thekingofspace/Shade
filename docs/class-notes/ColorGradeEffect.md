Color grading for the volume's parts only, with the same settings as [PostProcessing](PostProcessing.md).

It works on the image after tone mapping, like a photo editor, and comes on top of the global PostProcessing grade: a volume with every setting at its default changes nothing.

## Properties

### Exposure

Brightness in stops (-8 to 8). Each stop doubles or halves it.

### Brightness

Brightens or darkens (-1 to 1).

### Contrast

Raises or lowers contrast around mid-grey (-1 to 1).

### Saturation

Raises or lowers saturation; -1 is grayscale (-1 to 1).

### Temperature

Shifts the white balance warmer (positive) or cooler (negative) (-1 to 1).

### Tint

Shifts the white balance toward magenta (positive) or green (negative) (-1 to 1).

### Hue

Rotates all hues, in degrees (-180 to 180).

### TintColor

Multiplies the result. White changes nothing.

## Example

```lua
local grade = Instance.new("ColorGradeEffect")
grade.Saturation = -1
grade.Contrast = 0.2
grade.Parent = workspace.Flashback.PostProcessingVolume
```
