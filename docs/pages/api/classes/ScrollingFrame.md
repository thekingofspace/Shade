# ScrollingFrame

A frame whose content can be larger than the frame and scrolled.

- **Inherits:** [BaseInstance](BaseInstance.md) › [GuiBase2d](GuiBase2d.md) › [GuiObject](GuiObject.md) › **ScrollingFrame**
- **Creatable:** `Instance.new("ScrollingFrame")`. Studio's Insert menu lists it under GUI.

It always clips its children. A new ScrollingFrame has `ClipsDescendants` and `Active` set to true.

Children are laid out on the canvas. `CanvasSize` resolves against the frame's own size, so the default `UDim2.new(0, 0, 2, 0)` is as wide as the frame and twice as tall. Children's `Scale` values resolve against the canvas.

A bar shows only when the canvas is larger than the window on that axis. The mouse wheel scrolls 40 pixels per step. Hold Shift to scroll sideways. If only the X axis can scroll, the wheel scrolls sideways.

While the pointer is over a ScrollingFrame with `ScrollingEnabled`, the mouse wheel and mouse button presses do not reach [UserInputService](UserInputService.md).

Also has everything from [GuiObject](GuiObject.md): the properties, methods and events of GuiObject and the classes above it work on ScrollingFrame too. They are listed on those pages and not repeated here. ScrollingFrame adds no methods or events of its own.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| CanvasSize | [UDim2](../datatypes.md#udim2) | `UDim2.new(0, 0, 2, 0)` | Size of the scrollable area. Scale is relative to the frame's size. Children are laid out on an area at least as large as the visible window. |
| CanvasPosition | [Vector2](../datatypes.md#vector2) | `Vector2.new(0, 0)` | Scroll position in pixels. Set it to scroll from code. It is kept within the canvas each frame. |
| AutomaticCanvasSize | [Enum.AutomaticSize](../enums.md#automaticsize) | `Enum.AutomaticSize.None` | Grow the canvas on `X`, `Y` or `XY` to fit the children. |
| ScrollBarImageColor3 | [Color3](../datatypes.md#color3) | `Color3.fromRGB(0, 0, 0)` | Scroll bar color. |
| ScrollBarImageTransparency | `number` | `0` | Scroll bar transparency. |
| ScrollBarThickness | `number` | `12` | Scroll bar width in pixels (0 to 1000). 0 hides the bars. |
| ScrollingDirection | [Enum.ScrollingDirection](../enums.md#scrollingdirection) | `Enum.ScrollingDirection.XY` | Which axes can scroll: `X`, `Y` or `XY`. |
| ScrollingEnabled | `boolean` | `true` | When false, the mouse wheel does not scroll it. |
| HorizontalScrollBarInset | [Enum.ScrollBarInset](../enums.md#scrollbarinset) | `Enum.ScrollBarInset.None` | `None`: the bar covers the content. `ScrollBar`: the window shrinks while the bar shows. `Always`: the window always leaves room for it. |
| VerticalScrollBarInset | [Enum.ScrollBarInset](../enums.md#scrollbarinset) | `Enum.ScrollBarInset.None` | The same for the vertical bar. |
| VerticalScrollBarPosition | [Enum.VerticalScrollBarPosition](../enums.md#verticalscrollbarposition) | `Enum.VerticalScrollBarPosition.Right` | Put the vertical bar on the `Right` or `Left`. |
| AbsoluteCanvasSize | [Vector2](../datatypes.md#vector2) | `Vector2.new(0, 0)` | Canvas size in pixels. *Read only.* *Not saved.* |
| AbsoluteWindowSize | [Vector2](../datatypes.md#vector2) | `Vector2.new(0, 0)` | Visible area in pixels, after scroll bar insets. *Read only.* *Not saved.* |

## Inherited defaults

These inherited properties start with a different value on ScrollingFrame than the page that declares them shows.

| Property | Declared by | Default here |
| --- | --- | --- |
| Active | [GuiObject](GuiObject.md) | `true` |
| BackgroundColor3 | [GuiObject](GuiObject.md) | `Color3.fromRGB(255, 255, 255)` |
| BackgroundTransparency | [GuiObject](GuiObject.md) | `0` |
| ClipsDescendants | [GuiObject](GuiObject.md) | `true` |
| Size | [GuiObject](GuiObject.md) | `UDim2.new(0, 100, 0, 100)` |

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

## See also

- [GUI objects › ScrollingFrame](../gui-objects.md#scrollingframe)
