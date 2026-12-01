# PluginWidget

A Studio window that a plugin draws GUI into.

- **Inherits:** [BaseInstance](BaseInstance.md) › [GuiBase2d](GuiBase2d.md) › [LayerCollector](LayerCollector.md) › **PluginWidget**
- **Not creatable:** the engine or Studio makes it. `Instance.new("PluginWidget")` raises an error.
- **Parent:** Studio's Insert menu offers it inside a [PluginGUI](PluginGUI.md).

Its parent must be PluginGUI.

Create one with `plugin:CreateWidget(title, options)` instead of `Instance.new`. See [Plugins](../../plugins.md). The widget's GUI is drawn into a texture shown in a Studio window. Pointer and keyboard input inside the window go to [UISinks](UISink.md) in the widget. The layer's `AbsoluteSize` is the window's inner size.

A new widget starts with `Enabled` set to false. Set `Enabled` to true to open the window. Closing the window sets `Enabled` back to false.

Also has everything from [LayerCollector](LayerCollector.md): the properties, methods and events of LayerCollector and the classes above it work on PluginWidget too. They are listed on those pages and not repeated here. PluginWidget adds no methods or events of its own.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Title | `string` | `""` | Window title. When empty, the widget's `Name` is shown. `CreateWidget` sets it to the title you pass. |
| FloatingSize | [Vector2](../datatypes.md#vector2) | `Vector2.new(320, 420)` | Size of the window when it first opens, in pixels. |
| MinimumSize | [Vector2](../datatypes.md#vector2) | `Vector2.new(160, 120)` | Smallest size the window can be resized to. |
| Resizable | `boolean` | `true` | Whether the window can be resized. |

## Inherited defaults

These inherited properties start with a different value on PluginWidget than the page that declares them shows.

| Property | Declared by | Default here |
| --- | --- | --- |
| Enabled | [LayerCollector](LayerCollector.md) | `false` |

## Example

```lua
local widget = plugin:CreateWidget("Palette", { Size = Vector2.new(260, 320) })

local list = Instance.new("Frame")
list.Size = UDim2.fromScale(1, 1)
list.Parent = widget

widget.Enabled = true
```

## See also

- [GUI › PluginWidget](../gui.md#pluginwidget)
