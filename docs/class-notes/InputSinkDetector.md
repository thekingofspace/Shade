Detects mouse hovers, clicks and drags on parts.

Put it inside a [BasePart](BasePart.md) or a [Model](Model.md).

Each frame the engine casts a ray from the current camera through the mouse. When it hits a part, the detector is the first InputSinkDetector found in that part or in one of its ancestors, so a detector in a model covers all of its parts. The hit counts only within `MaxActivationDistance`. GUI under the mouse blocks detection, and fully transparent parts are skipped.

Mouse buttons 1, 2 and 3 fire `InputBegan` and `InputEnded`. Holding the left button and moving the mouse drags: the drag happens on a plane that faces the camera through the point where the part was grabbed.

## Properties

### Enabled

A disabled detector ignores the mouse.

### MaxActivationDistance

Largest distance in studs from the camera to the hit point (0 to 1000000).

### SinkInput

When `true`, clicks on the detector are not passed on to [UserInputService](UserInputService.md) and other listeners.

### HoverCursor

The mouse cursor while the mouse is over the detector or drags it, as an [Enum.CursorType](../enums.md#cursortype) item such as `Pointer` or `Grab`. `Default` leaves the cursor alone. A hovered [UISink](UISink.md)'s `HoverCursor` wins over it; it wins over `UserInputService.MouseCursor` and `MouseIcon`.

```lua
local detector = Instance.new("InputSinkDetector")
detector.HoverCursor = Enum.CursorType.Grab
detector.Parent = workspace.Lever
```

### Hovered

Whether the mouse is over the detector.

### Dragging

Whether a drag is in progress.

## Events

### InputBegan(input)

Fires when a mouse button is pressed while the detector is hovered.

### InputEnded(input)

Fires when a button that was pressed on the detector is released, even if the mouse has moved off it.

### MouseHoverEnter

Fires when the mouse moves onto the detector's parts.

### MouseHoverLeave

Fires when the mouse moves off them.

### DragBegan(grabPoint)

Fires on the first mouse move after the left button was pressed on the detector. `grabPoint` is the world position that was clicked.

### Dragged(offset)

Fires on every mouse move during a drag. `offset` goes from the grab point to the point under the mouse, in world space.

```lua
local start
detector.DragBegan:BindAction("grab", function()
	start = button.Position
end)
detector.Dragged:BindAction("move", function(offset)
	button.Position = start + offset
end)
```

### DragEnded(offset)

Fires when the left button is released after a drag, with the last offset.

## Example

```lua
local button = workspace.Button
local detector = Instance.new("InputSinkDetector")
detector.MaxActivationDistance = 20
detector.Parent = button

detector.InputBegan:BindAction("press", function(input)
	if input.UserInputType == Enum.UserInputType.MouseButton1 then
		button.Color = Color3.fromRGB(0, 200, 0)
	end
end)
```
