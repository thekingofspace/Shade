# Frame

A plain rectangle.

- **Inherits:** [BaseInstance](BaseInstance.md) › [GuiBase2d](GuiBase2d.md) › [GuiObject](GuiObject.md) › **Frame**
- **Creatable:** `Instance.new("Frame")`. Studio's Insert menu lists it under GUI.

Use it for panels, backgrounds, bars and as a container for other objects.

Its default `Size` is `UDim2.fromOffset(100, 100)`.

Also has everything from [GuiObject](GuiObject.md): the properties, methods and events of GuiObject and the classes above it work on Frame too. They are listed on those pages and not repeated here. Frame adds no properties, methods or events of its own.

## Inherited defaults

These inherited properties start with a different value on Frame than the page that declares them shows.

| Property | Declared by | Default here |
| --- | --- | --- |
| Active | [GuiObject](GuiObject.md) | `false` |
| BackgroundColor3 | [GuiObject](GuiObject.md) | `Color3.fromRGB(255, 255, 255)` |
| BackgroundTransparency | [GuiObject](GuiObject.md) | `0` |
| ClipsDescendants | [GuiObject](GuiObject.md) | `false` |
| Size | [GuiObject](GuiObject.md) | `UDim2.new(0, 100, 0, 100)` |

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

## See also

- [GUI objects › Frame](../gui-objects.md#frame)
