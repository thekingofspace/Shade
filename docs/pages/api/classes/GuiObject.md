# GuiObject

The abstract base of every visible GUI object.

- **Inherits:** [BaseInstance](BaseInstance.md) › [GuiBase2d](GuiBase2d.md) › **GuiObject**
- **Inherited by:** [CanvasGroup](CanvasGroup.md), [EffectMedium2D](EffectMedium2D.md), [Frame](Frame.md), [ImageLabel](ImageLabel.md), [ScrollingFrame](ScrollingFrame.md), [TextLabel](TextLabel.md), [VideoFrame](VideoFrame.md), [ViewportFrame](ViewportFrame.md)
- **Abstract:** it can't be created. It describes what the classes that inherit it share.

Frame, TextLabel, ImageLabel, ScrollingFrame, CanvasGroup, ViewportFrame and VideoFrame all share these properties.

Children of a GuiObject are laid out inside the area left after its [UIPadding](UIPadding.md). A [Shadable](Shadable.md) child draws its shader over the object, with the object's rounded corners.

Input events come from a [UISink](UISink.md) child.

Also has everything from [GuiBase2d](GuiBase2d.md): the properties, methods and events of GuiBase2d and the classes above it work on GuiObject too. They are listed on those pages and not repeated here. GuiObject adds no methods or events of its own.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Active | `boolean` | Varies by class | Stored for compatibility. The engine does not use it. Use a [UISink](UISink.md) to make an object interactive. |
| AnchorPoint | [Vector2](../datatypes.md#vector2) | `Vector2.new(0, 0)` | The point of the object placed at `Position`, as a fraction of its size. `(0.5, 0.5)` is the center. |
| AutomaticSize | [Enum.AutomaticSize](../enums.md#automaticsize) | `Enum.AutomaticSize.None` | Grow on `X`, `Y` or `XY` to fit the content. A TextLabel grows to fit its text; other objects grow to fit their visible children and padding. `Size` is the minimum. |
| BackgroundColor3 | [Color3](../datatypes.md#color3) | Varies by class | Background color. |
| BackgroundTransparency | `number` | Varies by class | 0 is opaque, 1 is invisible (0 to 1). |
| BorderColor3 | [Color3](../datatypes.md#color3) | `Color3.fromRGB(27, 42, 53)` | Border color. The border uses `BackgroundTransparency`. |
| BorderMode | [Enum.BorderMode](../enums.md#bordermode) | `Enum.BorderMode.Outline` | Where the border sits: `Outline` outside the edge, `Middle` centered on it, `Inset` inside. |
| BorderSizePixel | `number` | `0` | Border width in pixels (0 to 1000). 0 draws no border. A [UIStroke](UIStroke.md) on the object replaces the border. |
| ClipsDescendants | `boolean` | Varies by class | Cut children off at this object's edges, for drawing and for clicks. |
| LayoutOrder | `number` | `0` | Sort key used by [UIListLayout](UIListLayout.md) and [UIGridLayout](UIGridLayout.md) when their `SortOrder` is `LayoutOrder`. Lower comes first. |
| Position | [UDim2](../datatypes.md#udim2) | `UDim2.new(0, 0, 0, 0)` | Position inside the parent. Ignored when the parent has a list or grid layout. |
| Rotation | `number` | `0` | Rotation in degrees around the object's center. |
| Size | [UDim2](../datatypes.md#udim2) | Varies by class | Size. Scale is a fraction of the parent's size, offset is pixels. |
| SizeConstraint | [Enum.SizeConstraint](../enums.md#sizeconstraint) | `Enum.SizeConstraint.RelativeXY` | Which parent axis the `Scale` parts use. `RelativeXX` uses the parent's width for both, `RelativeYY` uses its height for both. Use it for squares. |
| Visible | `boolean` | `true` | When false, the object and all its descendants are hidden, take no clicks and are skipped by layouts. |
| ZIndex | `number` | `1` | Draw order. Higher draws on top. See [ZIndexBehavior](../gui.md#draw-order-zindex-and-zindexbehavior). |

## See also

- [GUI objects › GuiObject](../gui-objects.md#guiobject)
