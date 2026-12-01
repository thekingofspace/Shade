Colors its parent's background with a gradient.

Put it inside a GuiObject.

The gradient is multiplied with `BackgroundColor3`, so a white background shows the gradient's own colors. Its transparency combines with `BackgroundTransparency`. It does not change text or images.

## Properties

### Color

Colors along the gradient, from time 0 to time 1.

### Enabled

When false, the plain background is drawn.

### Offset

Moves the gradient along its direction, as a fraction of the size.

### Rotation

Direction in degrees. 0 runs left to right; 90 runs top to bottom.

### Transparency

Transparency along the gradient.

## Example

```lua
local gradient = Instance.new("UIGradient")
gradient.Color = ColorSequence.new(Color3.fromRGB(255, 120, 0), Color3.fromRGB(255, 220, 0))
gradient.Rotation = 90
gradient.Parent = bar
```
