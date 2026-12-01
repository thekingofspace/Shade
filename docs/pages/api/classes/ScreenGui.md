# ScreenGui

A layer that covers the whole game view.

- **Inherits:** [BaseInstance](BaseInstance.md) › [GuiBase2d](GuiBase2d.md) › [LayerCollector](LayerCollector.md) › **ScreenGui**
- **Creatable:** `Instance.new("ScreenGui")`. Studio's Insert menu lists it under GUI.

Put it under [GameUI](GameUI.md).

A ScreenGui's `AbsoluteSize` is the size of the game view. When the window is resized, objects sized with `Scale` follow.

Also has everything from [LayerCollector](LayerCollector.md): the properties, methods and events of LayerCollector and the classes above it work on ScreenGui too. They are listed on those pages and not repeated here. ScreenGui adds no methods or events of its own.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| DisplayOrder | `number` | `0` | Order between ScreenGuis. Higher draws on top. Whole numbers; only -100 to 100 make a difference. |
| IgnoreGuiInset | `boolean` | `false` | Has no effect. Shade has no top inset, so a ScreenGui always covers the whole view. |

## Inherited defaults

These inherited properties start with a different value on ScreenGui than the page that declares them shows.

| Property | Declared by | Default here |
| --- | --- | --- |
| Enabled | [LayerCollector](LayerCollector.md) | `true` |

## Example

```lua
local hud = Instance.new("ScreenGui")
hud.DisplayOrder = 10
hud.Parent = game:GetService("GameUI")
```

## See also

- [GUI › ScreenGui](../gui.md#screengui)
