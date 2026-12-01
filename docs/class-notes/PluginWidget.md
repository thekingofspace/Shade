A Studio window that a plugin draws GUI into.

Its parent must be PluginGUI.

Create one with `plugin:CreateWidget(title, options)` instead of `Instance.new`. See [Plugins](../../plugins.md). The widget's GUI is drawn into a texture shown in a Studio window. Pointer and keyboard input inside the window go to [UISinks](UISink.md) in the widget. The layer's `AbsoluteSize` is the window's inner size.

A new widget starts with `Enabled` set to false. Set `Enabled` to true to open the window. Closing the window sets `Enabled` back to false.

## Properties

### Title

Window title. When empty, the widget's `Name` is shown. `CreateWidget` sets it to the title you pass.

### FloatingSize

Size of the window when it first opens, in pixels.

### MinimumSize

Smallest size the window can be resized to.

### Resizable

Whether the window can be resized.

## Example

```lua
local widget = plugin:CreateWidget("Palette", { Size = Vector2.new(260, 320) })

local list = Instance.new("Frame")
list.Size = UDim2.fromScale(1, 1)
list.Parent = widget

widget.Enabled = true
```
