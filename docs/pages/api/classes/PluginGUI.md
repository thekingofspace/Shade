# PluginGUI

PluginGUI holds the windows that Studio [plugins](../../plugins.md) draw into.

- **Inherits:** [BaseInstance](BaseInstance.md) › [ServiceInstance](ServiceInstance.md) › **PluginGUI**
- **Service:** get it with `game:GetService("PluginGUI")`. Services can't be created, reparented, cloned or destroyed.
- **Scope:** Studio: Studio plugins only. It exists in Studio's edit tree and is never saved or shipped in a game.
- **Hidden:** Studio's Explorer doesn't show it.

It only exists in Studio, in the scene being edited. It is not part of the game and is never saved.

Its children are [PluginWidgets](PluginWidget.md), which you create with `plugin:CreateWidget(title, options)` rather than `Instance.new`. The `plugin.GUI` field refers to this service.

- A widget is shown as a floating Studio window while its `Enabled` property is true. New widgets start disabled. Closing the window sets `Enabled` to false.
- Widgets are only drawn in edit mode, not during Play.
- When a plugin unloads or reloads, its widgets are destroyed.

Put GUI objects inside a widget the same way you put them inside a ScreenGui. See [GUI](../gui.md).

Also has everything from [ServiceInstance](ServiceInstance.md): the properties, methods and events of ServiceInstance and the classes above it work on PluginGUI too. They are listed on those pages and not repeated here. PluginGUI adds no properties, methods or events of its own.

## Example

```lua
local widget = plugin:CreateWidget("Notes", { Size = Vector2.new(300, 200) })

local label = Instance.new("TextLabel")
label.Size = UDim2.fromScale(1, 1)
label.Text = "Hello from a plugin"
label.Parent = widget

widget.Enabled = true
print(widget.Parent == plugin.GUI)
```

## See also

- [PluginGUI guide](../services/PluginGUI.md)
- [Studio plugins › PluginGUI](../../plugins.md#plugingui)
