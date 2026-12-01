Rounds the corners of its parent.

Put it inside a GuiObject.

It rounds the background, an [ImageLabel](ImageLabel.md)'s image, a [ViewportFrame](ViewportFrame.md)'s render and [Shadable](Shadable.md) overlays.

## Properties

### CornerRadius

Corner radius. Scale is a fraction of the parent's smaller side, so `UDim.new(0.5, 0)` makes a circle or a pill.

## Example

```lua
local corner = Instance.new("UICorner")
corner.CornerRadius = UDim.new(0, 12)
corner.Parent = panel
```
