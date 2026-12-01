# GameUI

GameUI holds the game's on-screen GUI.

- **Inherits:** [BaseInstance](BaseInstance.md) › [ServiceInstance](ServiceInstance.md) › **GameUI**
- **Service:** get it with `game:GetService("GameUI")`. Services can't be created, reparented, cloned or destroyed.
- **Scope:** Game: game (client) scripts only. Each scene tree has one.

[ScreenGuis](ScreenGui.md) inside it are drawn over the game view. It also reports the viewport size and window focus, and finds GUI objects at a point. It exists in scene trees and runs on the client.

See [GUI](../gui.md) for how layers and GUI objects work.

Also has everything from [ServiceInstance](ServiceInstance.md): the properties, methods and events of ServiceInstance and the classes above it work on GameUI too. They are listed on those pages and not repeated here. GameUI adds no properties of its own.

## Methods

| Method | Description |
| --- | --- |
| [GetViewportSize](#getviewportsize)`(): Vector2` | Returns the size of the game view in pixels. |
| [GetGuiObjectsAtPosition](#getguiobjectsatposition)`(x: number, y: number): { Instance }` | Returns the GUI objects drawn at the point `(x, y)` in viewport pixels, topmost first. |
| [GetFocusedSink](#getfocusedsink)`(): UISink?` | Returns the [UISink](UISink.md) that has keyboard focus, or `nil` when none has it. |
| [GetGuiObjectsInArea](#getguiobjectsinarea)`(center: Vector2, size: Vector2, rotation: number?): { GuiObject }` | *Yields.* Returns the GUI objects that overlap a rectangle, topmost first. |

### GetViewportSize

```lua
GameUI:GetViewportSize(): Vector2
```

Returns the size of the game view in pixels. In Studio this is the size of the viewport panel.

```lua
local GameUI = game:GetService("GameUI")
local size = GameUI:GetViewportSize()
print(size.X, size.Y)
```

### GetGuiObjectsAtPosition

```lua
GameUI:GetGuiObjectsAtPosition(x: number, y: number): { Instance }
```

Returns the GUI objects drawn at the point `(x, y)` in viewport pixels, topmost first. Objects clipped away at that point are left out.

```lua
local GameUI = game:GetService("GameUI")
local UserInputService = game:GetService("UserInputService")

local mouse = UserInputService:GetMouseLocation()
for _, object in GameUI:GetGuiObjectsAtPosition(mouse.X, mouse.Y) do
	print(object:GetFullName())
end
```

### GetFocusedSink

```lua
GameUI:GetFocusedSink(): UISink?
```

Returns the [UISink](UISink.md) that has keyboard focus, or `nil` when none has it.

```lua
local GameUI = game:GetService("GameUI")
local sink = GameUI:GetFocusedSink()
if sink then
	print("typing into", sink:GetGuiObject())
end
```

### GetGuiObjectsInArea

```lua
GameUI:GetGuiObjectsInArea(center: Vector2, size: Vector2, rotation: number?): { GuiObject }
```

*Yields.*

Returns the GUI objects that overlap a rectangle, topmost first. The rectangle is centered on `center`, is `size` pixels large, and is turned by `rotation` degrees (default 0). The test runs on the GPU against the last laid-out frame, and the calling script yields until the result is back (usually the next frame).

```lua
local GameUI = game:GetService("GameUI")
local hits = GameUI:GetGuiObjectsInArea(Vector2.new(400, 300), Vector2.new(200, 100), 15)
print(#hits, "objects in the area")
```

## Events

| Event | Handler receives | Description |
| --- | --- | --- |
| [ViewportSizeChanged](#viewportsizechanged) | `size: Vector2` | Fires when the game view changes size. |
| [WindowFocused](#windowfocused) | nothing | Fires when the game window gains focus from the operating system. |
| [WindowFocusReleased](#windowfocusreleased) | nothing | Fires when the game window loses focus. |

### ViewportSizeChanged

```lua
GameUI.ViewportSizeChanged: GameBindableInput<Vector2>
```

The handler receives `size: Vector2`.

Fires when the game view changes size. It passes the new size in pixels. See [signals](../signals.md) for how to bind to events.

```lua
local GameUI = game:GetService("GameUI")
GameUI.ViewportSizeChanged:BindAction("layout", function(size)
	print("viewport is now", size.X, "by", size.Y)
end)
```

### WindowFocused

```lua
GameUI.WindowFocused: GameBindableInput<()>
```

The handler receives no arguments.

Fires when the game window gains focus from the operating system.

```lua
local GameUI = game:GetService("GameUI")
GameUI.WindowFocused:BindAction("resume", function()
	print("window focused")
end)
```

### WindowFocusReleased

```lua
GameUI.WindowFocusReleased: GameBindableInput<()>
```

The handler receives no arguments.

Fires when the game window loses focus.

```lua
local GameUI = game:GetService("GameUI")
local UserInputService = game:GetService("UserInputService")
GameUI.WindowFocusReleased:BindAction("pause", function()
	UserInputService:ShowMouse()
end)
```

## Example

```lua
local gameUI = game:GetService("GameUI")
```

## See also

- [GameUI guide](../services/GameUI.md)
