Places its siblings in a row or a column.

Put it inside a GuiObject or a layer.

Each child keeps its own `Size`. A child with `AutomaticSize` is measured first.

The flex property on the fill axis shares the free space in each line:

| Value | Effect |
| --- | --- |
| `None` | No sharing. The line is placed by `HorizontalAlignment` or `VerticalAlignment`. |
| `Fill` | Every item grows by an equal share. |
| `SpaceBetween` | Equal gaps between items, none at the ends. |
| `SpaceAround` | Equal space around each item, half a share at the ends. |
| `SpaceEvenly` | Equal gaps between items and at both ends. |

The flex property on the other axis only uses `Fill`: items stretch to the full height (or width) of their line. Without wrapping, the line is the whole parent.

## Properties

### FillDirection

`Vertical` stacks top to bottom. `Horizontal` goes left to right.

### HorizontalAlignment

Where items sit horizontally: `Left`, `Center` or `Right`.

### VerticalAlignment

Where items sit vertically: `Top`, `Center` or `Bottom`.

### SortOrder

Item order. `LayoutOrder` sorts by each child's `LayoutOrder`, `Name` sorts by name, `Custom` keeps child order. Ties keep child order.

### Padding

Gap between items, and between lines when wrapping. Scale is a fraction of the parent's length along `FillDirection`.

### Wraps

Start a new line when the next item does not fit.

### HorizontalFlex

How free space is shared on the horizontal axis (see below).

### VerticalFlex

How free space is shared on the vertical axis.

### ItemLineAlignment

Aligns items across their line: `Start`, `Center`, `End` or `Stretch` (fill the line). `Automatic` uses the alignment property for that axis.

### AbsoluteContentSize

Size of all items together, in pixels.

## Example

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
