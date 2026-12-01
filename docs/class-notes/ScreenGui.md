A layer that covers the whole game view.

Put it under [GameUI](GameUI.md).

A ScreenGui's `AbsoluteSize` is the size of the game view. When the window is resized, objects sized with `Scale` follow.

## Properties

### DisplayOrder

Order between ScreenGuis. Higher draws on top. Whole numbers; only -100 to 100 make a difference.

### IgnoreGuiInset

Has no effect. Shade has no top inset, so a ScreenGui always covers the whole view.

## Example

```lua
local hud = Instance.new("ScreenGui")
hud.DisplayOrder = 10
hud.Parent = game:GetService("GameUI")
```
