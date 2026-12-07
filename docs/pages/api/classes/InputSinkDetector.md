# InputSinkDetector

Detects mouse hovers, clicks and drags on parts.

- **Inherits:** [BaseInstance](BaseInstance.md) › **InputSinkDetector**
- **Creatable:** `Instance.new("InputSinkDetector")`. Studio's Insert menu lists it under Interaction.
- **Parent:** Studio's Insert menu offers it inside a [BasePart](BasePart.md) or a [Model](Model.md).

Put it inside a [BasePart](BasePart.md) or a [Model](Model.md).

Each frame the engine casts a ray from the current camera through the mouse. When it hits a part, the detector is the first InputSinkDetector found in that part or in one of its ancestors, so a detector in a model covers all of its parts. The hit counts only within `MaxActivationDistance`. GUI under the mouse blocks detection, and fully transparent parts are skipped.

Mouse buttons 1, 2 and 3 fire `InputBegan` and `InputEnded`. Holding the left button and moving the mouse drags: the drag happens on a plane that faces the camera through the point where the part was grabbed.

Also has everything from [BaseInstance](BaseInstance.md): the properties, methods and events of BaseInstance and the classes above it work on InputSinkDetector too. They are listed on those pages and not repeated here. InputSinkDetector adds no methods of its own.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Enabled | `boolean` | `true` | A disabled detector ignores the mouse. |
| MaxActivationDistance | `number` | `32` | Largest distance in studs from the camera to the hit point (0 to 1000000). |
| SinkInput | `boolean` | `true` | When `true`, clicks on the detector are not passed on to [UserInputService](UserInputService.md) and other listeners. |
| HoverCursor | [Enum.CursorType](../enums.md#cursortype) | `Enum.CursorType.Default` | The mouse cursor while the mouse is over the detector or drags it, as an [Enum.CursorType](../enums.md#cursortype) item such as `Pointer` or `Grab`. `Default` leaves the cursor alone. A hovered [UISink](UISink.md)'s `HoverCursor` wins over it; it wins over `UserInputService.MouseCursor` and `MouseIcon`. [More](#hovercursor) |
| Hovered | `boolean` | `false` | Whether the mouse is over the detector. *Read only.* *Not saved.* |
| Dragging | `boolean` | `false` | Whether a drag is in progress. *Read only.* *Not saved.* |

### HoverCursor

The mouse cursor while the mouse is over the detector or drags it, as an [Enum.CursorType](../enums.md#cursortype) item such as `Pointer` or `Grab`. `Default` leaves the cursor alone. A hovered [UISink](UISink.md)'s `HoverCursor` wins over it; it wins over `UserInputService.MouseCursor` and `MouseIcon`.

```lua
local detector = Instance.new("InputSinkDetector")
detector.HoverCursor = Enum.CursorType.Grab
detector.Parent = workspace.Lever
```

## Events

| Event | Handler receives | Description |
| --- | --- | --- |
| [InputBegan](#inputbegan) | `input: InputObject` | Fires when a mouse button is pressed while the detector is hovered. |
| [InputEnded](#inputended) | `input: InputObject` | Fires when a button that was pressed on the detector is released, even if the mouse has moved off it. |
| [MouseHoverEnter](#mousehoverenter) | nothing | Fires when the mouse moves onto the detector's parts. |
| [MouseHoverLeave](#mousehoverleave) | nothing | Fires when the mouse moves off them. |
| [DragBegan](#dragbegan) | `grabPoint: Vector3` | Fires on the first mouse move after the left button was pressed on the detector. |
| [Dragged](#dragged) | `offset: Vector3` | Fires on every mouse move during a drag. |
| [DragEnded](#dragended) | `offset: Vector3` | Fires when the left button is released after a drag, with the last offset. |

### InputBegan

```lua
InputSinkDetector.InputBegan: GameBindableInput<InputObject>
```

The handler receives `input: InputObject`.

Fires when a mouse button is pressed while the detector is hovered.

### InputEnded

```lua
InputSinkDetector.InputEnded: GameBindableInput<InputObject>
```

The handler receives `input: InputObject`.

Fires when a button that was pressed on the detector is released, even if the mouse has moved off it.

### MouseHoverEnter

```lua
InputSinkDetector.MouseHoverEnter: GameBindableInput<()>
```

The handler receives no arguments.

Fires when the mouse moves onto the detector's parts.

### MouseHoverLeave

```lua
InputSinkDetector.MouseHoverLeave: GameBindableInput<()>
```

The handler receives no arguments.

Fires when the mouse moves off them.

### DragBegan

```lua
InputSinkDetector.DragBegan: GameBindableInput<Vector3>
```

The handler receives `grabPoint: Vector3`.

Fires on the first mouse move after the left button was pressed on the detector. `grabPoint` is the world position that was clicked.

### Dragged

```lua
InputSinkDetector.Dragged: GameBindableInput<Vector3>
```

The handler receives `offset: Vector3`.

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

### DragEnded

```lua
InputSinkDetector.DragEnded: GameBindableInput<Vector3>
```

The handler receives `offset: Vector3`.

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

## See also

- [World › InputSinkDetector](../world.md#inputsinkdetector)
