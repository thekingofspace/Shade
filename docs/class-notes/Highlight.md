Draws a colored fill and an outline over a part or every part in a model.

Only Highlights inside [Workspace](Workspace.md) are drawn. The target is `Adornee`, or the Highlight's parent when `Adornee` is `nil`. Every [BasePart](BasePart.md) in the target is highlighted, the target itself included.

The whole target is treated as one shape. The fill is a flat, unlit color over its silhouette, so overlapping parts don't stack. The outline is a thin line of constant screen width around the outer edge of that silhouette, with no lines between the parts inside it. Up to 31 Highlights draw at once; extra ones are skipped. Where two highlighted objects overlap, the closer one wins.

## Properties

### Adornee

The instance to highlight. `nil` means the parent.

### Enabled

Hides the highlight when `false`.

### FillColor

Fill color.

### FillTransparency

Fill transparency (0 to 1).

### OutlineColor

Outline color.

### OutlineTransparency

Outline transparency (0 to 1).

### DepthMode

`AlwaysOnTop` shows the highlight through other parts. `Occluded` hides it behind them.

## Example

```lua
local highlight = Instance.new("Highlight")
highlight.FillColor = Color3.fromRGB(255, 220, 0)
highlight.DepthMode = Enum.HighlightDepthMode.Occluded
highlight.Parent = workspace.Treasure
```
