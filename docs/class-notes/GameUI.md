GameUI holds the game's on-screen GUI.

[ScreenGuis](ScreenGui.md) inside it are drawn over the game view. It also reports the viewport size and window focus, and finds GUI objects at a point. It exists in scene trees and runs on the client.

See [GUI](../gui.md) for how layers and GUI objects work.

## Methods

### GetViewportSize

Returns the size of the game view in pixels. In Studio this is the size of the viewport panel.

```lua
local GameUI = game:GetService("GameUI")
local size = GameUI:GetViewportSize()
print(size.X, size.Y)
```

### GetGuiObjectsAtPosition

Returns the GUI objects drawn at the point `(x, y)` in viewport pixels, topmost first. Objects clipped away at that point are left out.

```lua
local GameUI = game:GetService("GameUI")
local UserInputService = game:GetService("UserInputService")

local mouse = UserInputService:GetMouseLocation()
for _, object in GameUI:GetGuiObjectsAtPosition(mouse.X, mouse.Y) do
	print(object:GetFullName())
end
```

### GetGuiObjectsInArea [yields]

Returns the GUI objects that overlap a rectangle, topmost first. The rectangle is centered on `center`, is `size` pixels large, and is turned by `rotation` degrees (default 0). The test runs on the GPU against the last laid-out frame, and the calling script yields until the result is back (usually the next frame).

```lua
local GameUI = game:GetService("GameUI")
local hits = GameUI:GetGuiObjectsInArea(Vector2.new(400, 300), Vector2.new(200, 100), 15)
print(#hits, "objects in the area")
```

### GetFocusedSink

Returns the [UISink](UISink.md) that has keyboard focus, or `nil` when none has it.

```lua
local GameUI = game:GetService("GameUI")
local sink = GameUI:GetFocusedSink()
if sink then
	print("typing into", sink:GetGuiObject())
end
```

## Events

### ViewportSizeChanged(size)

Fires when the game view changes size. It passes the new size in pixels. See [signals](../signals.md) for how to bind to events.

```lua
local GameUI = game:GetService("GameUI")
GameUI.ViewportSizeChanged:BindAction("layout", function(size)
	print("viewport is now", size.X, "by", size.Y)
end)
```

### WindowFocused

Fires when the game window gains focus from the operating system.

```lua
local GameUI = game:GetService("GameUI")
GameUI.WindowFocused:BindAction("resume", function()
	print("window focused")
end)
```

### WindowFocusReleased

Fires when the game window loses focus.

```lua
local GameUI = game:GetService("GameUI")
local UserInputService = game:GetService("UserInputService")
GameUI.WindowFocusReleased:BindAction("pause", function()
	UserInputService:ShowMouse()
end)
```
