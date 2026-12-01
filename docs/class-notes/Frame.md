A plain rectangle.

Use it for panels, backgrounds, bars and as a container for other objects.

Its default `Size` is `UDim2.fromOffset(100, 100)`.

## Example

```lua
local screen = Instance.new("ScreenGui")
screen.Parent = game:GetService("GameUI")

local bar = Instance.new("Frame")
bar.Size = UDim2.new(1, -20, 0, 8)
bar.Position = UDim2.new(0, 10, 1, -18)
bar.BackgroundColor3 = Color3.fromRGB(80, 200, 120)
bar.BorderSizePixel = 0
bar.Parent = screen
```
