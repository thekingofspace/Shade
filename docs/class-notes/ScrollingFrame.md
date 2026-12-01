A frame whose content can be larger than the frame and scrolled.

It always clips its children. A new ScrollingFrame has `ClipsDescendants` and `Active` set to true.

Children are laid out on the canvas. `CanvasSize` resolves against the frame's own size, so the default `UDim2.new(0, 0, 2, 0)` is as wide as the frame and twice as tall. Children's `Scale` values resolve against the canvas.

A bar shows only when the canvas is larger than the window on that axis. The mouse wheel scrolls 40 pixels per step. Hold Shift to scroll sideways. If only the X axis can scroll, the wheel scrolls sideways.

While the pointer is over a ScrollingFrame with `ScrollingEnabled`, the mouse wheel and mouse button presses do not reach [UserInputService](UserInputService.md).

## Properties

### CanvasSize

Size of the scrollable area. Scale is relative to the frame's size. Children are laid out on an area at least as large as the visible window.

### CanvasPosition

Scroll position in pixels. Set it to scroll from code. It is kept within the canvas each frame.

### AutomaticCanvasSize

Grow the canvas on `X`, `Y` or `XY` to fit the children.

### ScrollBarImageColor3

Scroll bar color.

### ScrollBarImageTransparency

Scroll bar transparency.

### ScrollBarThickness

Scroll bar width in pixels (0 to 1000). 0 hides the bars.

### ScrollingDirection

Which axes can scroll: `X`, `Y` or `XY`.

### ScrollingEnabled

When false, the mouse wheel does not scroll it.

### HorizontalScrollBarInset

`None`: the bar covers the content. `ScrollBar`: the window shrinks while the bar shows. `Always`: the window always leaves room for it.

### VerticalScrollBarInset

The same for the vertical bar.

### VerticalScrollBarPosition

Put the vertical bar on the `Right` or `Left`.

### AbsoluteCanvasSize

Canvas size in pixels.

### AbsoluteWindowSize

Visible area in pixels, after scroll bar insets.

## Example

```lua
local list = Instance.new("ScrollingFrame")
list.Size = UDim2.fromOffset(240, 300)
list.CanvasSize = UDim2.new(0, 0, 0, 0)
list.AutomaticCanvasSize = Enum.AutomaticSize.Y
list.ScrollingDirection = Enum.ScrollingDirection.Y
list.Parent = screen

local layout = Instance.new("UIListLayout")
layout.Padding = UDim.new(0, 4)
layout.Parent = list

for index = 1, 30 do
	local row = Instance.new("TextLabel")
	row.Size = UDim2.new(1, 0, 0, 28)
	row.Text = "Item " .. index
	row.LayoutOrder = index
	row.Parent = list
end
```
