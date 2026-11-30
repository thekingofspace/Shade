# Studio plugins

A plugin is a folder of Luau files that runs inside [Studio](studio.md).
Plugins can add toolbar buttons, open windows, read and change the selection, and edit the open scene.
Plugins are never compiled into games.

## The plugins folder

Every project has a `plugins/` folder next to `project.shade`.
Studio creates it when the project opens.
Each plugin is one folder inside it.

```
MyGame/
  project.shade
  plugins/
    PartTools/
      meta.json
      Main.script.luau
      icon.png
      Lib/
        Colors.luau
```

Open **Settings > Plugins** to see the folder path, the loaded plugins and the ones that failed.
It has two buttons:

- **Open folder** opens `plugins/` in your file manager.
- **Reload plugins** unloads every plugin and loads the folder again.

The **Plugins** tab in the ribbon has the same two actions (**Reload** and **Folder**), followed by the toolbars that plugins add.

## meta.json

Each plugin folder needs a `meta.json`.

```json
{
  "name": "Part Tools",
  "main": "Main.script.luau",
  "description": "Paints the selected parts.",
  "version": "1.0.0"
}
```

| Field | Required | Meaning |
|---|---|---|
| `main` | yes | The file that starts the plugin, relative to the plugin folder. It must end in `.luau`. `start` and `entry` are accepted as other names for this field. |
| `name` | no | The plugin's name. Defaults to the folder name. It becomes `plugin.Name`, the name of the plugin's root Folder and the name of its settings file. |
| `description` | no | Shown next to the name in Settings > Plugins. |
| `version` | no | Read, but not shown anywhere yet. |

If `meta.json` is missing or invalid, or the `main` file doesn't exist, the plugin fails to load.
The error shows in Output, in Settings > Plugins, and as "N failed" on the Plugins ribbon tab (hover it for the details).

## The plugin tree

When a plugin loads, Studio turns its folder into an instance tree.

| On disk | Instance |
|---|---|
| The plugin folder | Folder named after `name` |
| A folder | Folder |
| The `main` file | Script, whatever its suffix |
| `Name.script.luau` | Script named `Name` |
| `Name.luau` | ModuleScript named `Name` |
| `Name.shademodel` | The model saved in the file |
| `meta.json`, names starting with `.`, other files | Nothing |

The tree is not parented anywhere, so it is not part of `game`.
In the main script, `script.Parent` is the plugin's root Folder.
That makes `script.Parent.Lib` and `require(script.Parent.Lib.Colors)` work the same way they do in a game.

- Only the main file runs. Other Scripts in the tree exist but don't start on their own.
- There is no `init.luau` rule here. A folder always becomes a Folder.

## The plugin runtime

Each plugin runs in its own Luau runtime. In that runtime:

- `game` is the scene being edited, the same tree the Explorer shows under the scene name. Changes go straight into the scene.
- `script` is the main Script.
- `plugin` is the plugin object described below.
- `RunService.Heartbeat` fires every Studio frame.
- There is no network connection. NetworkingService methods that need one raise an error.

Plugins keep running during Play, but their widgets and ScreenGuis are hidden until you stop.

## The plugin global

| Member | Description |
|---|---|
| `Name` | The plugin's name from `meta.json`. |
| `GUI` | The [PluginGUI](#plugingui) service. Widgets are created here. |
| `Unloading` | Signal. Fires just before the plugin is unloaded. |
| `CreateWidget(title, options?)` | Creates a [PluginWidget](api/gui.md#pluginwidget) window. |
| `CreateToolbar(name, tab?)` | Creates a toolbar. Returns a PluginToolbar. |
| `CreateToolbarButton(text, tooltip?, icon?)` | Adds a button to the plugin's default toolbar. Returns a PluginButton. |
| `GetSetting(key)` | Reads a saved setting, or `nil`. |
| `SetSetting(key, value)` | Saves a setting. |

### Toolbars

`plugin:CreateToolbar(name, tab?)` makes a group of buttons labelled `name`.
Without `tab`, the toolbar goes on the Plugins ribbon tab.
With a `tab` name, Studio adds a ribbon tab with that name. Toolbars that use the same tab name share it.

| PluginToolbar member | Description |
|---|---|
| `Name` | The toolbar's label. |
| `Tab` | The ribbon tab it is on. |
| `CreateButton(text, tooltip?, icon?)` | Adds a button. Returns a PluginButton. |
| `Destroy()` | Removes the toolbar and its buttons. |

`plugin:CreateToolbarButton(text, tooltip?, icon?)` is a shortcut.
The first call creates a toolbar named after the plugin on the Plugins tab.
Every call adds a button to that toolbar.

### Buttons

| PluginButton member | Description |
|---|---|
| `Click` | Signal. Fires with no arguments when the button is clicked. |
| `Text` | The label under the icon. Labels longer than 12 characters are cut to 11 and end with "…". |
| `Tooltip` | Shown when you hover the button. |
| `Enabled` | When `false`, the button is greyed out and ignores clicks. |
| `Active` | When `true`, the button is drawn highlighted. Use it for toggles. |
| `Destroy()` | Removes the button and unbinds everything bound to `Click`. |

```lua
local button = plugin:CreateToolbarButton("Align", "Align the selected parts")
button.Click:BindAction("align", function()
	print("Align clicked")
end)
```

### Icons

The `icon` argument of `CreateButton` and `CreateToolbarButton` is one of:

- A string: a path inside the plugin folder, such as `"icons/paint.png"`.
- An AssetRef from `AssetService:GetAsset(...)`: a file in the project's `assets/` folder.

Use PNG files. Icons are drawn at 24 x 24 and load in the background.
A button without an icon, or whose icon can't be read, shows a generic icon.

### Widgets

`plugin:CreateWidget(title, options?)` creates a PluginWidget under `plugin.GUI` and returns it.
Studio shows it as a floating window with `title` as its title.

| Option | Type | Default | Meaning |
|---|---|---|---|
| `Size` | Vector2 | 320 x 420 | The window size when it first opens. Sets `FloatingSize`. |
| `MinimumSize` | Vector2 | 160 x 120 | The smallest size the window can be resized to. |
| `Resizable` | boolean | `true` | Whether the window can be resized. |
| `Enabled` | boolean | `false` | Whether the window is open. |

Widgets start closed. Set `widget.Enabled = true` to open one.
The window's close button sets `Enabled` back to `false`, so `GetPropertyChangedSignal("Enabled")` tells you when the user closes it.
Windows can also be collapsed.

A PluginWidget is a LayerCollector, like a ScreenGui.
Its properties are `Title`, `FloatingSize`, `MinimumSize` and `Resizable`, plus `Enabled` and `ZIndexBehavior`.

Put GUI inside a widget the same way you fill a ScreenGui: Frames, TextLabels, ImageLabels, layouts and modifiers.
The window's content area is the layout size, so scale values are relative to the window.

Input works through [UISink](api/gui-modifiers.md#uisink), as in a game: hover, clicks, drags, the mouse wheel and focus.
When a UISink in the widget has focus, typed text reaches `TextInput` and these keys reach `KeyInput`:
Enter, Escape, Backspace, Delete, Tab, Space, the arrow keys, Home, End, Page Up and Page Down.

### Settings

`plugin:SetSetting(key, value)` saves a value. `plugin:GetSetting(key)` reads it back, or returns `nil` if it was never set.

- Values can be booleans, numbers, strings, and tables of those (arrays, or tables with string keys). Other values raise an error.
- Setting a key to `nil` removes it.
- Settings are saved in `.shade/plugins/<name>.json` inside the project. In `<name>`, characters other than letters, digits, `_`, `-` and spaces become `_`.
- The file is written in the background after every `SetSetting`.

Settings belong to the project, not to your Studio install.

### Unloading

`plugin.Unloading` fires when the plugin is about to be unloaded.
By the time handlers run, the plugin's toolbars, buttons and widgets are already gone.
Handlers get one scheduler step before the runtime is dropped, so keep cleanup short and don't yield.

```lua
plugin.Unloading:BindAction("cleanup", function()
	print(plugin.Name, "unloaded")
end)
```

## PluginGUI

`plugin.GUI` is the PluginGUI service. You can also get it with `game:GetService("PluginGUI")`. All plugins share it.

- PluginWidgets in it show as Studio windows.
- ScreenGuis in it draw over the viewport. UISinks in them work.
- It only exists in edit mode. It is hidden in the Explorer, never saved with the scene, and removed from the game that Play runs.
- Clicking plugin GUI in the viewport does not select it for GUI editing.
- Every reload clears it.

```lua
local overlay = Instance.new("ScreenGui")
overlay.Parent = plugin.GUI

local hint = Instance.new("TextLabel")
hint.Size = UDim2.fromOffset(260, 32)
hint.Position = UDim2.new(0.5, 0, 0, 12)
hint.AnchorPoint = Vector2.new(0.5, 0)
hint.BackgroundColor3 = Color3.fromRGB(30, 34, 46)
hint.TextColor3 = Color3.new(1, 1, 1)
hint.Text = "Part Tools is active"
hint.Parent = overlay
```

## SelectionService

[SelectionService](api/services/SelectionService.md) gives plugins Studio's selection.

```lua
local SelectionService = game:GetService("SelectionService")
```

| Member | Description |
|---|---|
| `Get()` | Returns the selected instances. |
| `Set(instances)` | Replaces the selection. |
| `Add(instances)` | Adds instances that aren't selected yet. |
| `Remove(instances)` | Removes instances from the selection. |
| `Clear()` | Selects nothing. |
| `SelectionChanged` | Signal. Fires with no arguments when the selection changes. |

The selection is synced both ways.
When you select something in Studio, `Get()` returns it and `SelectionChanged` fires.
When a plugin calls `Set`, `Add`, `Remove` or `Clear`, `SelectionChanged` fires right away and Studio selects the same instances on the next frame.
Destroyed instances drop out of `Get()`.

## When plugins load

Studio loads all plugins:

- when a project opens,
- when you open another scene, so `game` always points at the scene you are editing,
- when you press **Reload** on the Plugins tab or **Reload plugins** in Settings > Plugins.

A reload unloads every plugin first: `Unloading` fires, toolbars, buttons and widgets are removed, and PluginGUI is cleared.
Then Studio reads every plugin folder from disk again and starts each main script. Plugins load in folder name order.

Plugins are also unloaded when you go back to the home screen or close Studio.

## Current limits

- Changes a plugin makes to the scene are not recorded in the undo history yet. Undo can't revert them.
- Studio doesn't watch the plugins folder. After editing a plugin's files, press Reload.
- Only the main file starts. Other Scripts in the plugin folder don't run on their own.

## Example: Part Tools

This plugin adds a toolbar button that opens a window.
The window shows how many parts are selected and has a button that paints them.
The paint colour cycles on every click and is remembered between sessions.

```
MyGame/plugins/PartTools/
  meta.json
  Main.script.luau
  icon.png
  Lib/
    Colors.luau
```

`meta.json`:

```json
{
  "name": "Part Tools",
  "main": "Main.script.luau",
  "description": "Paints the selected parts."
}
```

`Lib/Colors.luau` (a ModuleScript):

```lua
return {
	Color3.fromRGB(230, 90, 80),
	Color3.fromRGB(80, 190, 120),
	Color3.fromRGB(80, 140, 240),
}
```

`Main.script.luau`:

```lua
local SelectionService = game:GetService("SelectionService")
local Colors = require(script.Parent.Lib.Colors)

local colorIndex = plugin:GetSetting("ColorIndex") or 1
if not Colors[colorIndex] then
	colorIndex = 1
end

local widget = plugin:CreateWidget("Part Tools", {
	Size = Vector2.new(260, 120),
	MinimumSize = Vector2.new(200, 100),
})

local panel = Instance.new("Frame")
panel.Size = UDim2.fromScale(1, 1)
panel.BackgroundColor3 = Color3.fromRGB(30, 34, 46)
panel.Parent = widget

local status = Instance.new("TextLabel")
status.Position = UDim2.fromOffset(8, 8)
status.Size = UDim2.new(1, -16, 0, 24)
status.BackgroundTransparency = 1
status.TextColor3 = Color3.new(1, 1, 1)
status.TextSize = 16
status.Parent = panel

local paint = Instance.new("TextLabel")
paint.Position = UDim2.fromOffset(8, 44)
paint.Size = UDim2.new(1, -16, 0, 36)
paint.BackgroundColor3 = Colors[colorIndex]
paint.TextColor3 = Color3.new(1, 1, 1)
paint.TextSize = 16
paint.Text = "Paint selection"
paint.Parent = panel

local corner = Instance.new("UICorner")
corner.CornerRadius = UDim.new(0, 6)
corner.Parent = paint

local sink = Instance.new("UISink")
sink.Parent = paint

local function selectedParts()
	local parts = {}
	for _, item in SelectionService:Get() do
		if item:IsA("BasePart") then
			table.insert(parts, item)
		end
	end
	return parts
end

local function refresh()
	status.Text = #selectedParts() .. " part(s) selected"
end

SelectionService.SelectionChanged:BindAction("refresh", refresh)
refresh()

sink.MouseEnter:BindAction("hoverOn", function()
	paint.BackgroundTransparency = 0.2
end)

sink.MouseLeave:BindAction("hoverOff", function()
	paint.BackgroundTransparency = 0
end)

sink.Activated:BindAction("paint", function()
	for _, part in selectedParts() do
		part.Color = Colors[colorIndex]
	end
	colorIndex = colorIndex % #Colors + 1
	paint.BackgroundColor3 = Colors[colorIndex]
	plugin:SetSetting("ColorIndex", colorIndex)
end)

local toolbar = plugin:CreateToolbar("Part Tools")
local toggle = toolbar:CreateButton("Paint", "Show or hide Part Tools", "icon.png")

toggle.Click:BindAction("toggle", function()
	widget.Enabled = not widget.Enabled
end)

widget:GetPropertyChangedSignal("Enabled"):BindAction("sync", function()
	toggle.Active = widget.Enabled
end)

plugin.Unloading:BindAction("cleanup", function()
	print("Part Tools unloaded")
end)
```

Press **Reload** on the Plugins tab. A **Part Tools** toolbar appears with a **Paint** button.
Click it to open the window, select some parts, and click **Paint selection**.
Remember that painting can't be undone yet.
