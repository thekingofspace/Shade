# GUI modifiers

Modifiers are child instances that change the GUI object or layer they sit under. They draw nothing on their own. Read [GUI](gui.md) and [GUI objects](gui-objects.md) first.

## Where modifiers go

| Modifier | Allowed parent |
| --- | --- |
| [UIStroke](#uistroke), [UICorner](#uicorner), [UIGradient](#uigradient), [UISizeConstraint](#uisizeconstraint), [UIAspectRatioConstraint](#uiaspectratioconstraint), [UITextSizeConstraint](#uitextsizeconstraint), [UISink](#uisink) | A [GuiObject](gui-objects.md#guiobject) |
| [UIPadding](#uipadding), [UIListLayout](#uilistlayout), [UIGridLayout](#uigridlayout), [UIScale](#uiscale) | A [GuiObject](gui-objects.md#guiobject) or a layer ([GuiBase2d](gui.md#guibase2d)) |

Only the first modifier of each class under a parent is used. A parent uses one layout: the first UIListLayout or UIGridLayout child. A disabled UIStroke or UIGradient is skipped.

## UIComponent

The abstract base of every GUI modifier. Inherits from [BaseInstance](instance.md#baseinstance). It has no members of its own.

## UIStroke

Draws an outline around its parent's box, or around the text of a [TextLabel](gui-objects.md#textlabel). Inherits from [UIComponent](#uicomponent). Parent: a GuiObject.

A UIStroke replaces the parent's `BorderSizePixel` border.

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| ApplyStrokeMode | [Enum.ApplyStrokeMode](enums.md#applystrokemode) | `Contextual` | `Contextual` outlines the text on a TextLabel and the box on anything else. `Border` always outlines the box. |
| BorderOffset | [UDim](datatypes.md#udim) | `UDim.new(0, 0)` | Moves a box stroke outward by this much. Scale is a fraction of the parent's smaller side. |
| BorderStrokePosition | [Enum.BorderStrokePosition](enums.md#borderstrokeposition) | `Outer` | Where a box stroke sits: `Outer` outside the edge, `Center` on it, `Inner` inside. |
| Color | [Color3](datatypes.md#color3) | `Color3.new(0, 0, 0)` | Stroke color. |
| Enabled | boolean | `true` | When false, the stroke is not drawn. |
| LineJoinMode | [Enum.LineJoinMode](enums.md#linejoinmode) | `Round` | Stored, but the stroke is drawn the same way for every value. |
| StrokeSizingMode | [Enum.StrokeSizingMode](enums.md#strokesizingmode) | `FixedSize` | `FixedSize`: `Thickness` is in pixels (times any [UIScale](#uiscale)). `ScaledSize`: `Thickness` is a fraction of the parent's smaller side, so 0.05 is 5 percent. |
| Thickness | number | `1` | Stroke width (0 to 1000). |
| Transparency | number | `0` | 0 is opaque, 1 is invisible. |

```lua
local stroke = Instance.new("UIStroke")
stroke.Thickness = 2
stroke.Color = Color3.fromRGB(255, 255, 255)
stroke.Parent = title
```

## UICorner

Rounds the corners of its parent. Inherits from [UIComponent](#uicomponent). Parent: a GuiObject.

It rounds the background, an [ImageLabel](gui-objects.md#imagelabel)'s image, a [ViewportFrame](gui-objects.md#viewportframe)'s render and [Shadable](world.md#shadable) overlays.

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| CornerRadius | [UDim](datatypes.md#udim) | `UDim.new(0, 8)` | Corner radius. Scale is a fraction of the parent's smaller side, so `UDim.new(0.5, 0)` makes a circle or a pill. |

```lua
local corner = Instance.new("UICorner")
corner.CornerRadius = UDim.new(0, 12)
corner.Parent = panel
```

## UIGradient

Colors its parent's background with a gradient. Inherits from [UIComponent](#uicomponent). Parent: a GuiObject.

The gradient is multiplied with `BackgroundColor3`, so a white background shows the gradient's own colors. Its transparency combines with `BackgroundTransparency`. It does not change text or images.

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Color | [ColorSequence](datatypes.md#colorsequence) | `ColorSequence.new(Color3.new(1, 1, 1))` | Colors along the gradient, from time 0 to time 1. |
| Enabled | boolean | `true` | When false, the plain background is drawn. |
| Offset | [Vector2](datatypes.md#vector2) | `Vector2.new(0, 0)` | Moves the gradient along its direction, as a fraction of the size. |
| Rotation | number | `0` | Direction in degrees. 0 runs left to right; 90 runs top to bottom. |
| Transparency | [NumberSequence](datatypes.md#numbersequence) | `NumberSequence.new(0)` | Transparency along the gradient. |

```lua
local gradient = Instance.new("UIGradient")
gradient.Color = ColorSequence.new(Color3.fromRGB(255, 120, 0), Color3.fromRGB(255, 220, 0))
gradient.Rotation = 90
gradient.Parent = bar
```

## UIPadding

Adds space between the edges of its parent and the parent's content. Inherits from [UIComponent](#uicomponent). Parent: a GuiObject or a layer.

Children are positioned and sized inside the padded area, and layouts fill it. A TextLabel's text is placed inside it too. Scale values are a fraction of the parent's width (left and right) or height (top and bottom).

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| PaddingTop | [UDim](datatypes.md#udim) | `UDim.new(0, 0)` | Space at the top. |
| PaddingBottom | [UDim](datatypes.md#udim) | `UDim.new(0, 0)` | Space at the bottom. |
| PaddingLeft | [UDim](datatypes.md#udim) | `UDim.new(0, 0)` | Space on the left. |
| PaddingRight | [UDim](datatypes.md#udim) | `UDim.new(0, 0)` | Space on the right. |

## UILayout

The abstract base of [UIListLayout](#uilistlayout) and [UIGridLayout](#uigridlayout). Inherits from [UIComponent](#uicomponent). It has no members of its own.

A layout places its siblings: the visible GuiObjects under the same parent. Their `Position` and `AnchorPoint` are ignored. Hidden children are skipped.

## UIListLayout

Places its siblings in a row or a column. Inherits from [UILayout](#uilayout). Parent: a GuiObject or a layer.

Each child keeps its own `Size`. A child with `AutomaticSize` is measured first.

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| FillDirection | [Enum.FillDirection](enums.md#filldirection) | `Vertical` | `Vertical` stacks top to bottom. `Horizontal` goes left to right. |
| HorizontalAlignment | [Enum.HorizontalAlignment](enums.md#horizontalalignment) | `Left` | Where items sit horizontally: `Left`, `Center` or `Right`. |
| VerticalAlignment | [Enum.VerticalAlignment](enums.md#verticalalignment) | `Top` | Where items sit vertically: `Top`, `Center` or `Bottom`. |
| SortOrder | [Enum.SortOrder](enums.md#sortorder) | `LayoutOrder` | Item order. `LayoutOrder` sorts by each child's `LayoutOrder`, `Name` sorts by name, `Custom` keeps child order. Ties keep child order. |
| Padding | [UDim](datatypes.md#udim) | `UDim.new(0, 0)` | Gap between items, and between lines when wrapping. Scale is a fraction of the parent's length along `FillDirection`. |
| Wraps | boolean | `false` | Start a new line when the next item does not fit. |
| HorizontalFlex | [Enum.UIFlexAlignment](enums.md#uiflexalignment) | `None` | How free space is shared on the horizontal axis (see below). |
| VerticalFlex | [Enum.UIFlexAlignment](enums.md#uiflexalignment) | `None` | How free space is shared on the vertical axis. |
| ItemLineAlignment | [Enum.ItemLineAlignment](enums.md#itemlinealignment) | `Automatic` | Aligns items across their line: `Start`, `Center`, `End` or `Stretch` (fill the line). `Automatic` uses the alignment property for that axis. |
| AbsoluteContentSize | [Vector2](datatypes.md#vector2) | `Vector2.new(0, 0)` | Read only. Size of all items together, in pixels. |

The flex property on the fill axis shares the free space in each line:

| Value | Effect |
| --- | --- |
| `None` | No sharing. The line is placed by `HorizontalAlignment` or `VerticalAlignment`. |
| `Fill` | Every item grows by an equal share. |
| `SpaceBetween` | Equal gaps between items, none at the ends. |
| `SpaceAround` | Equal space around each item, half a share at the ends. |
| `SpaceEvenly` | Equal gaps between items and at both ends. |

The flex property on the other axis only uses `Fill`: items stretch to the full height (or width) of their line. Without wrapping, the line is the whole parent.

```lua
local toolbar = Instance.new("Frame")
toolbar.Size = UDim2.new(1, 0, 0, 48)
toolbar.Parent = screen

local layout = Instance.new("UIListLayout")
layout.FillDirection = Enum.FillDirection.Horizontal
layout.HorizontalFlex = Enum.UIFlexAlignment.Fill
layout.VerticalAlignment = Enum.VerticalAlignment.Center
layout.Padding = UDim.new(0, 6)
layout.Parent = toolbar
```

## UIGridLayout

Places its siblings in a grid of equal cells. Inherits from [UILayout](#uilayout). Parent: a GuiObject or a layer.

Every child gets the cell size; its own `Size` is ignored. A child's [UISizeConstraint](#uisizeconstraint) and [UIAspectRatioConstraint](#uiaspectratioconstraint) still apply to its cell size.

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| CellSize | [UDim2](datatypes.md#udim2) | `UDim2.fromOffset(100, 100)` | Size of each cell. Scale is a fraction of the parent's size. |
| CellPadding | [UDim2](datatypes.md#udim2) | `UDim2.fromOffset(5, 5)` | Gap between cells: X between columns, Y between rows. |
| FillDirection | [Enum.FillDirection](enums.md#filldirection) | `Horizontal` | `Horizontal` fills a row, then starts the next row. `Vertical` fills a column first. |
| FillDirectionMaxCells | number | `0` | Most cells per row (or column, when vertical). 0 fits as many as the parent allows. |
| StartCorner | [Enum.StartCorner](enums.md#startcorner) | `TopLeft` | Corner of the grid where the first cell goes. |
| HorizontalAlignment | [Enum.HorizontalAlignment](enums.md#horizontalalignment) | `Left` | Where the whole grid sits horizontally. |
| VerticalAlignment | [Enum.VerticalAlignment](enums.md#verticalalignment) | `Top` | Where the whole grid sits vertically. |
| SortOrder | [Enum.SortOrder](enums.md#sortorder) | `LayoutOrder` | Cell order, like in UIListLayout. |
| AbsoluteCellSize | [Vector2](datatypes.md#vector2) | `Vector2.new(0, 0)` | Read only. Cell size in pixels. |
| AbsoluteCellCount | [Vector2](datatypes.md#vector2) | `Vector2.new(0, 0)` | Read only. Number of columns (X) and rows (Y). |
| AbsoluteContentSize | [Vector2](datatypes.md#vector2) | `Vector2.new(0, 0)` | Read only. Size of the whole grid in pixels. |

```lua
local grid = Instance.new("UIGridLayout")
grid.CellSize = UDim2.fromOffset(64, 64)
grid.CellPadding = UDim2.fromOffset(8, 8)
grid.HorizontalAlignment = Enum.HorizontalAlignment.Center
grid.Parent = inventory
```

## UIScale

Scales its parent and everything inside it. Inherits from [UIComponent](#uicomponent). Parent: a GuiObject or a layer.

Under a GuiObject, the object's size is multiplied by `Scale` and it grows around its `AnchorPoint`. Every pixel value inside it is multiplied too: children's offsets, `TextSize`, border and stroke widths and corner radii. Under a layer, everything in the layer is scaled. Nested UIScales multiply.

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Scale | number | `1` | Scale factor (0 to 1000). |

```lua
local scale = Instance.new("UIScale")
scale.Parent = popup
game:GetService("TweenService"):Create(scale, 0.15, { Scale = 1.1 }):Play()
```

## UISizeConstraint

Keeps its parent's pixel size between a minimum and a maximum. Inherits from [UIComponent](#uicomponent). Parent: a GuiObject.

The limits apply to the size worked out from `Size`, before any [UIScale](#uiscale).

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| MinSize | [Vector2](datatypes.md#vector2) | `Vector2.new(0, 0)` | Smallest size in pixels. |
| MaxSize | [Vector2](datatypes.md#vector2) | `Vector2.new(1e9, 1e9)` | Largest size in pixels. The default means no limit. |

```lua
panel.Size = UDim2.fromScale(0.5, 0.6)
local limit = Instance.new("UISizeConstraint")
limit.MinSize = Vector2.new(240, 160)
limit.MaxSize = Vector2.new(640, 480)
limit.Parent = panel
```

## UIAspectRatioConstraint

Keeps its parent at a fixed width to height ratio. Inherits from [UIComponent](#uicomponent). Parent: a GuiObject.

It runs after [UISizeConstraint](#uisizeconstraint).

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| AspectRatio | number | `1` | Width divided by height (0.0001 to 10000). 1 is a square, 1.777 is 16:9. |
| AspectType | [Enum.AspectType](enums.md#aspecttype) | `FitWithinMaxSize` | `FitWithinMaxSize` shrinks one side so the result fits inside the original size. `ScaleWithParentSize` keeps the `DominantAxis` side and works out the other. |
| DominantAxis | [Enum.DominantAxis](enums.md#dominantaxis) | `Width` | For `ScaleWithParentSize`: keep the `Width` or the `Height`. Not used by `FitWithinMaxSize`. |

```lua
local square = Instance.new("UIAspectRatioConstraint")
square.AspectRatio = 1
square.Parent = avatar
```

## UITextSizeConstraint

Limits the text size that `TextScaled` may pick. Inherits from [UIComponent](#uicomponent). Parent: a GuiObject; it only has an effect on a [TextLabel](gui-objects.md#textlabel) with `TextScaled` on.

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| MinTextSize | number | `1` | Smallest text size in pixels (1 to 1000). |
| MaxTextSize | number | `100` | Largest text size in pixels (1 to 1000). |

## UISink

Makes its parent interactive. Inherits from [UIComponent](#uicomponent). Parent: a GuiObject.

Shade has no buttons or text boxes. A UISink on any GuiObject gives it hover, click, drag, focus, key and text events. See the [button](#recipe-button) and [text box](#recipe-text-box) recipes below.

### How input reaches a sink

- The hit area is the parent's box, rotated with it, and cut by any clipping ancestors. Transparency does not matter. Hidden objects are never hit.
- The pointer hovers the topmost object with an interactable sink under it. Objects without a sink do not block it, so a label inside a sinked frame still lets the frame's sink work.
- Sinks work in ScreenGuis, AlwaysOnTop [BillboardGuis](gui.md#billboardgui) and [PluginWidgets](gui.md#pluginwidget). SurfaceGuis and in-world billboards do not take input.
- When `SinkInput` is true (the default), mouse button presses and the wheel over the sink do not reach [UserInputService](services/UserInputService.md). The pointer also counts as over GUI, so InputSinkDetectors in the world ignore it.
- While a sink has focus, every key press goes to it as `KeyInput`, and typed characters as `TextInput`. Those keys do not reach UserInputService, and `IsKeyDown` reports them as up. This happens whatever `SinkInput` is set to.
- Hit testing uses the layout from the last frame.

Sinks also respond in Studio edit mode, so plugin GUI can use them.

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Interactable | boolean | `true` | When false, the sink is ignored: no hover, clicks or focus. A focused sink loses focus. |
| AllowFocus | boolean | `false` | Allow the sink to take keyboard focus, by a left click or `CaptureFocus`. |
| SinkInput | boolean | `true` | Keep mouse buttons and wheel over the sink from reaching UserInputService. When false, events still fire but input passes through. |
| HideMouseOnFocus | boolean | `true` | Hide the mouse cursor while the sink has focus. Only during play. |
| ReleaseFocusOnEscape | boolean | `true` | Pressing Escape removes focus. |
| HoverCursor | [Enum.CursorType](enums.md#cursortype) | `Default` | The mouse cursor while the pointer hovers the sink or drags it, for example `Pointer` (the pointing finger) on buttons or `Text` on text boxes. `Default` leaves the cursor alone. It wins over `UserInputService.MouseCursor` and `MouseIcon`. Only during play. See [Mouse cursor](services/UserInputService.md#mouse-cursor). |
| Hovered | boolean | `false` | Read only. True while the pointer hovers the sink. |
| Pressed | boolean | `false` | Read only. True while a mouse button that went down on the sink is held. |
| HasFocus | boolean | `false` | Read only. True while the sink has keyboard focus. |

Focus is lost when you left-click anywhere outside the sink, press Escape (with `ReleaseFocusOnEscape`), call `ReleaseFocus`, give focus to another sink, set `Interactable` to false or destroy the sink.

### Methods

`CaptureFocus(): ()`

Gives the sink keyboard focus. It only works when `AllowFocus` and `Interactable` are true. Focus changes on the next frame, then `Focused` fires.

`ReleaseFocus(): ()`

Removes focus from the sink if it has it. `FocusLost` fires with `false`.

`IsFocused(): boolean`

Returns true if this sink has focus.

`GetGuiObject(): GuiObject?`

Returns the parent GuiObject, or nil if the parent is not a GuiObject.

```lua
local sink = field:FindFirstChildOfClass("UISink")
if not sink:IsFocused() then
	sink:CaptureFocus()
end
```

### Events

Positions `x` and `y` are in pixels from the top-left of the game view (of the window, for a PluginWidget).

`MouseEnter(x: number, y: number)`

The pointer started hovering the sink.

`MouseLeave(x: number, y: number)`

The pointer stopped hovering the sink.

`MouseMoved(x: number, y: number)`

The mouse moved while hovering the sink.

`MouseButton1Down(x: number, y: number)`

The left button went down over the sink.

`MouseButton1Up(x: number, y: number)`

The left button went up over the sink, wherever it went down.

`MouseButton1Click()`

The left button went down and up on this sink.

`MouseButton2Down(x: number, y: number)`

The right button went down over the sink.

`MouseButton2Up(x: number, y: number)`

The right button went up over the sink.

`MouseButton2Click()`

The right button went down and up on this sink.

`MouseButton3Down(x: number, y: number)`

The middle button went down over the sink.

`MouseButton3Up(x: number, y: number)`

The middle button went up over the sink.

`Activated()`

The sink was activated: fires right after `MouseButton1Click`. Use it for button actions.

`MouseWheelForward(x: number, y: number)`

The wheel scrolled up while hovering the sink.

`MouseWheelBackward(x: number, y: number)`

The wheel scrolled down while hovering the sink.

`Focused()`

The sink gained keyboard focus.

`FocusLost(byEscape: boolean)`

The sink lost focus. `byEscape` is true when Escape caused it.

`KeyInput(input: InputObject)`

A key went down or up while the sink has focus. Check `input.KeyCode` and `input.UserInputState`. Escape also arrives here before focus is lost.

`TextInput(text: string)`

Characters were typed while the sink has focus. Control keys such as Backspace, Enter and Tab are not included; read them from `KeyInput`.

`DragBegan(x: number, y: number)`

The mouse moved after the left button went down on the sink. `x` and `y` are where the button went down.

`Dragged(delta: Vector2, x: number, y: number)`

The mouse moved during a drag. `delta` is the offset from where the drag started. The drag keeps going when the pointer leaves the object.

`DragEnded(delta: Vector2, x: number, y: number)`

The left button went up after a drag. `delta` is the final offset.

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

### Recipe: button

A button is a [TextLabel](gui-objects.md#textlabel) (or an ImageLabel) with a UISink. Change its look when `Hovered` or `Pressed` changes, and run the action on `Activated`. `Activated` only fires when the press starts and ends on the button, so dragging off cancels it.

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
sink.HoverCursor = Enum.CursorType.Pointer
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

### Recipe: text box

A text box is a TextLabel with a UISink that allows focus. Keep the typed text in a variable, add characters from `TextInput` and handle Backspace and Enter in `KeyInput`.

```lua
local box = Instance.new("TextLabel")
box.Size = UDim2.fromOffset(260, 36)
box.Position = UDim2.fromOffset(20, 20)
box.BackgroundColor3 = Color3.fromRGB(30, 30, 36)
box.TextColor3 = Color3.new(1, 1, 1)
box.TextXAlignment = Enum.TextXAlignment.Left
box.ClipsDescendants = true
box.Parent = screen

local padding = Instance.new("UIPadding")
padding.PaddingLeft = UDim.new(0, 8)
padding.PaddingRight = UDim.new(0, 8)
padding.Parent = box

local stroke = Instance.new("UIStroke")
stroke.ApplyStrokeMode = Enum.ApplyStrokeMode.Border
stroke.Color = Color3.fromRGB(90, 90, 100)
stroke.Parent = box

local sink = Instance.new("UISink")
sink.AllowFocus = true
sink.HideMouseOnFocus = false
sink.Parent = box

local text = ""
local placeholder = "Type your name"

local function render()
	if sink.HasFocus then
		box.Text = text .. "|"
		box.TextTransparency = 0
	elseif text == "" then
		box.Text = placeholder
		box.TextTransparency = 0.5
	else
		box.Text = text
		box.TextTransparency = 0
	end
end

sink.TextInput:BindAction("type", function(typed)
	text ..= typed
	render()
end)

sink.KeyInput:BindAction("keys", function(input)
	if input.UserInputState ~= Enum.UserInputState.Begin then
		return
	end
	if input.KeyCode == Enum.KeyCode.Backspace and text ~= "" then
		text = string.sub(text, 1, (utf8.offset(text, -1) or 1) - 1)
		render()
	elseif input.KeyCode == Enum.KeyCode.Return then
		sink:ReleaseFocus()
	end
end)

sink.Focused:BindAction("focus", function()
	stroke.Color = Color3.fromRGB(40, 120, 255)
	render()
end)

sink.FocusLost:BindAction("blur", function(byEscape)
	stroke.Color = Color3.fromRGB(90, 90, 100)
	render()
	if not byEscape then
		print("Submitted:", text)
	end
end)

render()
```

Click the box to focus it. Clicking elsewhere, Enter or Escape ends editing. `HideMouseOnFocus` is turned off here so the cursor stays visible while typing. Rich text is off, so typed `<` characters show as they are.
