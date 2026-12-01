The abstract base of every GUI class: layers and GuiObjects.

It holds the layout results.

These values are `(0, 0)` and `0` until the object has been laid out once. They are not saved.

## Properties

### AbsolutePosition

Top-left corner in pixels, relative to the layer. For a ScreenGui that is the top-left of the game view. For a rotated object it is the corner before rotation.

### AbsoluteSize

Size in pixels after scale, constraints, [UIScale](UIScale.md) and automatic size. For a layer it is the layer's own size.

### AbsoluteRotation

Rotation in degrees, including the rotation of all ancestors.
