# UISink

Makes its parent interactive.

- **Inherits:** [BaseInstance](BaseInstance.md) › [UIComponent](UIComponent.md) › **UISink**
- **Creatable:** `Instance.new("UISink")`. Studio's Insert menu lists it under GUI.
- **Parent:** Studio's Insert menu offers it inside a [GuiObject](GuiObject.md).

Put it inside a GuiObject.

Shade has no buttons or text boxes. A UISink on any GuiObject gives it hover, click, drag, focus, key and text events. See the [button](../gui-modifiers.md#recipe-button) and [text box](../gui-modifiers.md#recipe-text-box) recipes below.

Positions `x` and `y` are in pixels from the top-left of the game view (of the window, for a PluginWidget).

Also has everything from [UIComponent](UIComponent.md): the properties, methods and events of UIComponent and the classes above it work on UISink too. They are listed on those pages and not repeated here.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Interactable | `boolean` | `true` | When false, the sink is ignored: no hover, clicks or focus. A focused sink loses focus. |
| AllowFocus | `boolean` | `false` | Allow the sink to take keyboard focus, by a left click or `CaptureFocus`. |
| SinkInput | `boolean` | `true` | Keep mouse buttons and wheel over the sink from reaching UserInputService. When false, events still fire but input passes through. |
| HideMouseOnFocus | `boolean` | `true` | Hide the mouse cursor while the sink has focus. Only during play. |
| ReleaseFocusOnEscape | `boolean` | `true` | Pressing Escape removes focus. |
| HoverCursor | [Enum.CursorType](../enums.md#cursortype) | `Enum.CursorType.Default` | The mouse cursor while the pointer hovers the sink or drags it, as an [Enum.CursorType](../enums.md#cursortype) item: `Pointer` (the pointing finger) for buttons, `Text` for text boxes, `Grab` for handles. `Default` leaves the cursor alone. It wins over a hovered InputSinkDetector's `HoverCursor` and over `UserInputService.MouseCursor` and `MouseIcon`. Only during play; Studio's edit mode keeps Studio's cursor. See [Mouse cursor](../services/UserInputService.md#mouse-cursor). [More](#hovercursor) |
| Hovered | `boolean` | `false` | True while the pointer hovers the sink. *Read only.* *Not saved.* |
| Pressed | `boolean` | `false` | True while a mouse button that went down on the sink is held. *Read only.* *Not saved.* |
| HasFocus | `boolean` | `false` | True while the sink has keyboard focus. *Read only.* *Not saved.* |

### HoverCursor

The mouse cursor while the pointer hovers the sink or drags it, as an [Enum.CursorType](../enums.md#cursortype) item: `Pointer` (the pointing finger) for buttons, `Text` for text boxes, `Grab` for handles. `Default` leaves the cursor alone. It wins over a hovered InputSinkDetector's `HoverCursor` and over `UserInputService.MouseCursor` and `MouseIcon`. Only during play; Studio's edit mode keeps Studio's cursor. See [Mouse cursor](../services/UserInputService.md#mouse-cursor).

```lua
local sink = Instance.new("UISink")
sink.HoverCursor = Enum.CursorType.Pointer
sink.Parent = script.Parent.PlayButton
```

## Methods

| Method | Description |
| --- | --- |
| [CaptureFocus](#capturefocus)`(): ()` | Gives the sink keyboard focus. |
| [ReleaseFocus](#releasefocus)`(): ()` | Removes focus from the sink if it has it. |
| [IsFocused](#isfocused)`(): boolean` | Returns true if this sink has focus. |
| [GetGuiObject](#getguiobject)`(): GuiObject?` | Returns the parent GuiObject, or nil if the parent is not a GuiObject. |

### CaptureFocus

```lua
UISink:CaptureFocus(): ()
```

Gives the sink keyboard focus. It only works when `AllowFocus` and `Interactable` are true. Focus changes on the next frame, then `Focused` fires.

### ReleaseFocus

```lua
UISink:ReleaseFocus(): ()
```

Removes focus from the sink if it has it. `FocusLost` fires with `false`.

### IsFocused

```lua
UISink:IsFocused(): boolean
```

Returns true if this sink has focus.

### GetGuiObject

```lua
UISink:GetGuiObject(): GuiObject?
```

Returns the parent GuiObject, or nil if the parent is not a GuiObject.

## Events

| Event | Handler receives | Description |
| --- | --- | --- |
| [MouseEnter](#mouseenter) | `x: number, y: number` | The pointer started hovering the sink. |
| [MouseLeave](#mouseleave) | `x: number, y: number` | The pointer stopped hovering the sink. |
| [MouseMoved](#mousemoved) | `x: number, y: number` | The mouse moved while hovering the sink. |
| [MouseButton1Down](#mousebutton1down) | `x: number, y: number` | The left button went down over the sink. |
| [MouseButton1Up](#mousebutton1up) | `x: number, y: number` | The left button went up over the sink, wherever it went down. |
| [MouseButton1Click](#mousebutton1click) | nothing | The left button went down and up on this sink. |
| [MouseButton2Down](#mousebutton2down) | `x: number, y: number` | The right button went down over the sink. |
| [MouseButton2Up](#mousebutton2up) | `x: number, y: number` | The right button went up over the sink. |
| [MouseButton2Click](#mousebutton2click) | nothing | The right button went down and up on this sink. |
| [MouseButton3Down](#mousebutton3down) | `x: number, y: number` | The middle button went down over the sink. |
| [MouseButton3Up](#mousebutton3up) | `x: number, y: number` | The middle button went up over the sink. |
| [Activated](#activated) | nothing | The sink was activated: fires right after `MouseButton1Click`. |
| [MouseWheelForward](#mousewheelforward) | `x: number, y: number` | The wheel scrolled up while hovering the sink. |
| [MouseWheelBackward](#mousewheelbackward) | `x: number, y: number` | The wheel scrolled down while hovering the sink. |
| [Focused](#focused) | nothing | The sink gained keyboard focus. |
| [FocusLost](#focuslost) | `byEscape: boolean` | The sink lost focus. |
| [KeyInput](#keyinput) | `input: InputObject` | A key went down or up while the sink has focus. |
| [TextInput](#textinput) | `text: string` | Characters were typed while the sink has focus. |
| [DragBegan](#dragbegan) | `x: number, y: number` | The mouse moved after the left button went down on the sink. |
| [Dragged](#dragged) | `delta: Vector2, x: number, y: number` | The mouse moved during a drag. |
| [DragEnded](#dragended) | `delta: Vector2, x: number, y: number` | The left button went up after a drag. |

### MouseEnter

```lua
UISink.MouseEnter: GameBindableInput<number, number>
```

The handler receives `x: number, y: number`.

The pointer started hovering the sink.

### MouseLeave

```lua
UISink.MouseLeave: GameBindableInput<number, number>
```

The handler receives `x: number, y: number`.

The pointer stopped hovering the sink.

### MouseMoved

```lua
UISink.MouseMoved: GameBindableInput<number, number>
```

The handler receives `x: number, y: number`.

The mouse moved while hovering the sink.

### MouseButton1Down

```lua
UISink.MouseButton1Down: GameBindableInput<number, number>
```

The handler receives `x: number, y: number`.

The left button went down over the sink.

### MouseButton1Up

```lua
UISink.MouseButton1Up: GameBindableInput<number, number>
```

The handler receives `x: number, y: number`.

The left button went up over the sink, wherever it went down.

### MouseButton1Click

```lua
UISink.MouseButton1Click: GameBindableInput<()>
```

The handler receives no arguments.

The left button went down and up on this sink.

### MouseButton2Down

```lua
UISink.MouseButton2Down: GameBindableInput<number, number>
```

The handler receives `x: number, y: number`.

The right button went down over the sink.

### MouseButton2Up

```lua
UISink.MouseButton2Up: GameBindableInput<number, number>
```

The handler receives `x: number, y: number`.

The right button went up over the sink.

### MouseButton2Click

```lua
UISink.MouseButton2Click: GameBindableInput<()>
```

The handler receives no arguments.

The right button went down and up on this sink.

### MouseButton3Down

```lua
UISink.MouseButton3Down: GameBindableInput<number, number>
```

The handler receives `x: number, y: number`.

The middle button went down over the sink.

### MouseButton3Up

```lua
UISink.MouseButton3Up: GameBindableInput<number, number>
```

The handler receives `x: number, y: number`.

The middle button went up over the sink.

### Activated

```lua
UISink.Activated: GameBindableInput<()>
```

The handler receives no arguments.

The sink was activated: fires right after `MouseButton1Click`. Use it for button actions.

### MouseWheelForward

```lua
UISink.MouseWheelForward: GameBindableInput<number, number>
```

The handler receives `x: number, y: number`.

The wheel scrolled up while hovering the sink.

### MouseWheelBackward

```lua
UISink.MouseWheelBackward: GameBindableInput<number, number>
```

The handler receives `x: number, y: number`.

The wheel scrolled down while hovering the sink.

### Focused

```lua
UISink.Focused: GameBindableInput<()>
```

The handler receives no arguments.

The sink gained keyboard focus.

### FocusLost

```lua
UISink.FocusLost: GameBindableInput<boolean>
```

The handler receives `byEscape: boolean`.

The sink lost focus. `byEscape` is true when Escape caused it.

### KeyInput

```lua
UISink.KeyInput: GameBindableInput<InputObject>
```

The handler receives `input: InputObject`.

A key went down or up while the sink has focus. Check `input.KeyCode` and `input.UserInputState`. Escape also arrives here before focus is lost.

### TextInput

```lua
UISink.TextInput: GameBindableInput<string>
```

The handler receives `text: string`.

Characters were typed while the sink has focus. Control keys such as Backspace, Enter and Tab are not included; read them from `KeyInput`.

### DragBegan

```lua
UISink.DragBegan: GameBindableInput<number, number>
```

The handler receives `x: number, y: number`.

The mouse moved after the left button went down on the sink. `x` and `y` are where the button went down.

### Dragged

```lua
UISink.Dragged: GameBindableInput<Vector2, number, number>
```

The handler receives `delta: Vector2, x: number, y: number`.

The mouse moved during a drag. `delta` is the offset from where the drag started. The drag keeps going when the pointer leaves the object.

### DragEnded

```lua
UISink.DragEnded: GameBindableInput<Vector2, number, number>
```

The handler receives `delta: Vector2, x: number, y: number`.

The left button went up after a drag. `delta` is the final offset.

## How input reaches a sink

- The hit area is the parent's box, rotated with it, and cut by any clipping ancestors. Transparency does not matter. Hidden objects are never hit.
- The pointer hovers the topmost object with an interactable sink under it. Objects without a sink do not block it, so a label inside a sinked frame still lets the frame's sink work.
- Sinks work in ScreenGuis, AlwaysOnTop [BillboardGuis](BillboardGui.md) and [PluginWidgets](PluginWidget.md). SurfaceGuis and in-world billboards do not take input.
- When `SinkInput` is true (the default), mouse button presses and the wheel over the sink do not reach [UserInputService](UserInputService.md). The pointer also counts as over GUI, so InputSinkDetectors in the world ignore it.
- While a sink has focus, every key press goes to it as `KeyInput`, and typed characters as `TextInput`. Those keys do not reach UserInputService, and `IsKeyDown` reports them as up. This happens whatever `SinkInput` is set to.
- Hit testing uses the layout from the last frame.

Sinks also respond in Studio edit mode, so plugin GUI can use them.

Focus is lost when you left-click anywhere outside the sink, press Escape (with `ReleaseFocusOnEscape`), call `ReleaseFocus`, give focus to another sink, set `Interactable` to false or destroy the sink.

## Recipe: button

A button is a [TextLabel](TextLabel.md) (or an ImageLabel) with a UISink. Change its look when `Hovered` or `Pressed` changes, and run the action on `Activated`. `Activated` only fires when the press starts and ends on the button, so dragging off cancels it.

```lua
local GameUI = game:GetService("GameUI")

local screen = Instance.new("ScreenGui")
screen.Parent = GameUI

local button = Instance.new("TextLabel")
button.Text = "Play"
button.TextSize = 20
button.TextColor3 = Color3.new(1, 1, 1)
button.Size = UDim2.fromOffset(160, 48)
button.Position = UDim2.fromScale(0.5, 0.5)
button.AnchorPoint = Vector2.new(0.5, 0.5)
button.Parent = screen

Instance.new("UICorner", button)

local normal = Color3.fromRGB(40, 120, 255)
local hover = Color3.fromRGB(70, 145, 255)
local down = Color3.fromRGB(25, 90, 200)
button.BackgroundColor3 = normal

local sink = Instance.new("UISink")
sink.Parent = button

local function refresh()
	if sink.Pressed and sink.Hovered then
		button.BackgroundColor3 = down
	elseif sink.Hovered then
		button.BackgroundColor3 = hover
	else
		button.BackgroundColor3 = normal
	end
end

sink:GetPropertyChangedSignal("Hovered"):BindAction("look", refresh)
sink:GetPropertyChangedSignal("Pressed"):BindAction("look", refresh)

sink.Activated:BindAction("play", function()
	print("Play pressed")
end)
```

To disable the button, set `sink.Interactable = false` and dim it.

## Example

```lua
local sink = field:FindFirstChildOfClass("UISink")
if not sink:IsFocused() then
	sink:CaptureFocus()
end
```

```lua
local sink = Instance.new("UISink")
sink.Parent = window

local start
sink.DragBegan:BindAction("grab", function()
	start = window.Position
end)
sink.Dragged:BindAction("move", function(delta)
	if start then
		window.Position = start + UDim2.fromOffset(delta.X, delta.Y)
	end
end)
```

## See also

- [GUI modifiers › UISink](../gui-modifiers.md#uisink)
