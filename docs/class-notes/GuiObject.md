The abstract base of every visible GUI object.

Frame, TextLabel, ImageLabel, ScrollingFrame, CanvasGroup, ViewportFrame and VideoFrame all share these properties.

Children of a GuiObject are laid out inside the area left after its [UIPadding](UIPadding.md). A [Shadable](Shadable.md) child draws its shader over the object, with the object's rounded corners.

Input events come from a [UISink](UISink.md) child.

## Properties

### Active

Stored for compatibility. The engine does not use it. Use a [UISink](UISink.md) to make an object interactive.

### AnchorPoint

The point of the object placed at `Position`, as a fraction of its size. `(0.5, 0.5)` is the center.

### AutomaticSize

Grow on `X`, `Y` or `XY` to fit the content. A TextLabel grows to fit its text; other objects grow to fit their visible children and padding. `Size` is the minimum.

### BackgroundColor3

Background color.

### BackgroundTransparency

0 is opaque, 1 is invisible (0 to 1).

### BorderColor3

Border color. The border uses `BackgroundTransparency`.

### BorderMode

Where the border sits: `Outline` outside the edge, `Middle` centered on it, `Inset` inside.

### BorderSizePixel

Border width in pixels (0 to 1000). 0 draws no border. A [UIStroke](UIStroke.md) on the object replaces the border.

### ClipsDescendants

Cut children off at this object's edges, for drawing and for clicks.

### LayoutOrder

Sort key used by [UIListLayout](UIListLayout.md) and [UIGridLayout](UIGridLayout.md) when their `SortOrder` is `LayoutOrder`. Lower comes first.

### Position

Position inside the parent. Ignored when the parent has a list or grid layout.

### Rotation

Rotation in degrees around the object's center.

### Size

Size. Scale is a fraction of the parent's size, offset is pixels.

### SizeConstraint

Which parent axis the `Scale` parts use. `RelativeXX` uses the parent's width for both, `RelativeYY` uses its height for both. Use it for squares.

### Visible

When false, the object and all its descendants are hidden, take no clicks and are skipped by layouts.

### ZIndex

Draw order. Higher draws on top. See [ZIndexBehavior](../gui.md#draw-order-zindex-and-zindexbehavior).
