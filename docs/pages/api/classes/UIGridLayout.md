# UIGridLayout

Places its siblings in a grid of equal cells.

- **Inherits:** [BaseInstance](BaseInstance.md) › [UIComponent](UIComponent.md) › [UILayout](UILayout.md) › **UIGridLayout**
- **Creatable:** `Instance.new("UIGridLayout")`. Studio's Insert menu lists it under GUI.
- **Parent:** Studio's Insert menu offers it inside a [GuiBase2d](GuiBase2d.md).

Put it inside a GuiObject or a layer.

Every child gets the cell size; its own `Size` is ignored. A child's [UISizeConstraint](UISizeConstraint.md) and [UIAspectRatioConstraint](UIAspectRatioConstraint.md) still apply to its cell size.

Also has everything from [UILayout](UILayout.md): the properties, methods and events of UILayout and the classes above it work on UIGridLayout too. They are listed on those pages and not repeated here. UIGridLayout adds no methods or events of its own.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| CellSize | [UDim2](../datatypes.md#udim2) | `UDim2.new(0, 100, 0, 100)` | Size of each cell. Scale is a fraction of the parent's size. |
| CellPadding | [UDim2](../datatypes.md#udim2) | `UDim2.new(0, 5, 0, 5)` | Gap between cells: X between columns, Y between rows. |
| FillDirection | [Enum.FillDirection](../enums.md#filldirection) | `Enum.FillDirection.Horizontal` | `Horizontal` fills a row, then starts the next row. `Vertical` fills a column first. |
| FillDirectionMaxCells | `number` | `0` | Most cells per row (or column, when vertical). 0 fits as many as the parent allows. |
| StartCorner | [Enum.StartCorner](../enums.md#startcorner) | `Enum.StartCorner.TopLeft` | Corner of the grid where the first cell goes. |
| HorizontalAlignment | [Enum.HorizontalAlignment](../enums.md#horizontalalignment) | `Enum.HorizontalAlignment.Left` | Where the whole grid sits horizontally. |
| VerticalAlignment | [Enum.VerticalAlignment](../enums.md#verticalalignment) | `Enum.VerticalAlignment.Top` | Where the whole grid sits vertically. |
| SortOrder | [Enum.SortOrder](../enums.md#sortorder) | `Enum.SortOrder.LayoutOrder` | Cell order, like in UIListLayout. |
| AbsoluteCellSize | [Vector2](../datatypes.md#vector2) | `Vector2.new(0, 0)` | Cell size in pixels. *Read only.* *Not saved.* |
| AbsoluteCellCount | [Vector2](../datatypes.md#vector2) | `Vector2.new(0, 0)` | Number of columns (X) and rows (Y). *Read only.* *Not saved.* |
| AbsoluteContentSize | [Vector2](../datatypes.md#vector2) | `Vector2.new(0, 0)` | Size of the whole grid in pixels. *Read only.* *Not saved.* |

## Example

```lua
local grid = Instance.new("UIGridLayout")
grid.CellSize = UDim2.fromOffset(64, 64)
grid.CellPadding = UDim2.fromOffset(8, 8)
grid.HorizontalAlignment = Enum.HorizontalAlignment.Center
grid.Parent = inventory
```

## See also

- [GUI modifiers › UIGridLayout](../gui-modifiers.md#uigridlayout)
