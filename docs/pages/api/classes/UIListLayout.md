# UIListLayout

Places its siblings in a row or a column.

- **Inherits:** [BaseInstance](BaseInstance.md) › [UIComponent](UIComponent.md) › [UILayout](UILayout.md) › **UIListLayout**
- **Creatable:** `Instance.new("UIListLayout")`. Studio's Insert menu lists it under GUI.
- **Parent:** Studio's Insert menu offers it inside a [GuiBase2d](GuiBase2d.md).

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

Also has everything from [UILayout](UILayout.md): the properties, methods and events of UILayout and the classes above it work on UIListLayout too. They are listed on those pages and not repeated here. UIListLayout adds no methods or events of its own.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| FillDirection | [Enum.FillDirection](../enums.md#filldirection) | `Enum.FillDirection.Vertical` | `Vertical` stacks top to bottom. `Horizontal` goes left to right. |
| HorizontalAlignment | [Enum.HorizontalAlignment](../enums.md#horizontalalignment) | `Enum.HorizontalAlignment.Left` | Where items sit horizontally: `Left`, `Center` or `Right`. |
| VerticalAlignment | [Enum.VerticalAlignment](../enums.md#verticalalignment) | `Enum.VerticalAlignment.Top` | Where items sit vertically: `Top`, `Center` or `Bottom`. |
| SortOrder | [Enum.SortOrder](../enums.md#sortorder) | `Enum.SortOrder.LayoutOrder` | Item order. `LayoutOrder` sorts by each child's `LayoutOrder`, `Name` sorts by name, `Custom` keeps child order. Ties keep child order. |
| Padding | [UDim](../datatypes.md#udim) | `UDim.new(0, 0)` | Gap between items, and between lines when wrapping. Scale is a fraction of the parent's length along `FillDirection`. |
| Wraps | `boolean` | `false` | Start a new line when the next item does not fit. |
| HorizontalFlex | [Enum.UIFlexAlignment](../enums.md#uiflexalignment) | `Enum.UIFlexAlignment.None` | How free space is shared on the horizontal axis (see below). |
| VerticalFlex | [Enum.UIFlexAlignment](../enums.md#uiflexalignment) | `Enum.UIFlexAlignment.None` | How free space is shared on the vertical axis. |
| ItemLineAlignment | [Enum.ItemLineAlignment](../enums.md#itemlinealignment) | `Enum.ItemLineAlignment.Automatic` | Aligns items across their line: `Start`, `Center`, `End` or `Stretch` (fill the line). `Automatic` uses the alignment property for that axis. |
| AbsoluteContentSize | [Vector2](../datatypes.md#vector2) | `Vector2.new(0, 0)` | Size of all items together, in pixels. *Read only.* *Not saved.* |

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

## See also

- [GUI modifiers › UIListLayout](../gui-modifiers.md#uilistlayout)
