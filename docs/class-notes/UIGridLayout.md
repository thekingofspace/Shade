Places its siblings in a grid of equal cells.

Put it inside a GuiObject or a layer.

Every child gets the cell size; its own `Size` is ignored. A child's [UISizeConstraint](UISizeConstraint.md) and [UIAspectRatioConstraint](UIAspectRatioConstraint.md) still apply to its cell size.

## Properties

### CellSize

Size of each cell. Scale is a fraction of the parent's size.

### CellPadding

Gap between cells: X between columns, Y between rows.

### FillDirection

`Horizontal` fills a row, then starts the next row. `Vertical` fills a column first.

### FillDirectionMaxCells

Most cells per row (or column, when vertical). 0 fits as many as the parent allows.

### StartCorner

Corner of the grid where the first cell goes.

### HorizontalAlignment

Where the whole grid sits horizontally.

### VerticalAlignment

Where the whole grid sits vertically.

### SortOrder

Cell order, like in UIListLayout.

### AbsoluteCellSize

Cell size in pixels.

### AbsoluteCellCount

Number of columns (X) and rows (Y).

### AbsoluteContentSize

Size of the whole grid in pixels.

## Example

```lua
local grid = Instance.new("UIGridLayout")
grid.CellSize = UDim2.fromOffset(64, 64)
grid.CellPadding = UDim2.fromOffset(8, 8)
grid.HorizontalAlignment = Enum.HorizontalAlignment.Center
grid.Parent = inventory
```
