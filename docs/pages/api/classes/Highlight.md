# Highlight

Draws a colored fill and an outline over a part or every part in a model.

- **Inherits:** [BaseInstance](BaseInstance.md) › **Highlight**
- **Creatable:** `Instance.new("Highlight")`. Studio's Insert menu lists it under Rendering.

Only Highlights inside [Workspace](Workspace.md) are drawn. The target is `Adornee`, or the Highlight's parent when `Adornee` is `nil`. Every [BasePart](BasePart.md) in the target is highlighted, the target itself included.

The whole target is treated as one shape. The fill is a flat, unlit color over its silhouette, so overlapping parts don't stack. The outline is a thin line of constant screen width around the outer edge of that silhouette, with no lines between the parts inside it. Up to 31 Highlights draw at once; extra ones are skipped. Where two highlighted objects overlap, the closer one wins.

Also has everything from [BaseInstance](BaseInstance.md): the properties, methods and events of BaseInstance and the classes above it work on Highlight too. They are listed on those pages and not repeated here. Highlight adds no methods or events of its own.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Adornee | [BaseInstance](BaseInstance.md)`?` | `nil` | The instance to highlight. `nil` means the parent. |
| Enabled | `boolean` | `true` | Hides the highlight when `false`. |
| FillColor | [Color3](../datatypes.md#color3) | `Color3.fromRGB(255, 0, 0)` | Fill color. |
| FillTransparency | `number` | `0.5` | Fill transparency (0 to 1). |
| OutlineColor | [Color3](../datatypes.md#color3) | `Color3.fromRGB(255, 255, 255)` | Outline color. |
| OutlineTransparency | `number` | `0` | Outline transparency (0 to 1). |
| DepthMode | [Enum.HighlightDepthMode](../enums.md#highlightdepthmode) | `Enum.HighlightDepthMode.AlwaysOnTop` | `AlwaysOnTop` shows the highlight through other parts. `Occluded` hides it behind them. |

## Example

```lua
local highlight = Instance.new("Highlight")
highlight.FillColor = Color3.fromRGB(255, 220, 0)
highlight.DepthMode = Enum.HighlightDepthMode.Occluded
highlight.Parent = workspace.Treasure
```

## See also

- [World › Highlight](../world.md#highlight)
