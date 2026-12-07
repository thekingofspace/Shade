# CanvasGroup

A container that tints and fades everything inside it at once.

- **Inherits:** [BaseInstance](BaseInstance.md) › [GuiBase2d](GuiBase2d.md) › [GuiObject](GuiObject.md) › **CanvasGroup**
- **Creatable:** `Instance.new("CanvasGroup")`. Studio's Insert menu lists it under GUI.

It always clips its children. A new CanvasGroup has `ClipsDescendants` set to true.

Each element is still drawn on its own, so where two children overlap, both show through when faded.

Also has everything from [GuiObject](GuiObject.md): the properties, methods and events of GuiObject and the classes above it work on CanvasGroup too. They are listed on those pages and not repeated here. CanvasGroup adds no methods or events of its own.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| GroupColor3 | [Color3](../datatypes.md#color3) | `Color3.fromRGB(255, 255, 255)` | Multiplied with the colors of the group and all its descendants. |
| GroupTransparency | `number` | `0` | Fades the group and all its descendants together (0 to 1). |

## Inherited defaults

These inherited properties start with a different value on CanvasGroup than the page that declares them shows.

| Property | Declared by | Default here |
| --- | --- | --- |
| Active | [GuiObject](GuiObject.md) | `false` |
| BackgroundColor3 | [GuiObject](GuiObject.md) | `Color3.fromRGB(255, 255, 255)` |
| BackgroundTransparency | [GuiObject](GuiObject.md) | `0` |
| ClipsDescendants | [GuiObject](GuiObject.md) | `true` |
| Size | [GuiObject](GuiObject.md) | `UDim2.new(0, 100, 0, 100)` |

## Example

```lua
local tweens = game:GetService("TweenService")
tweens:Create(menu, 0.3, { GroupTransparency = 1 }):Play()
```

## See also

- [GUI objects › CanvasGroup](../gui-objects.md#canvasgroup)
