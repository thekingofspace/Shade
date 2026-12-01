# GuiBase2d

The abstract base of every GUI class: layers and GuiObjects.

- **Inherits:** [BaseInstance](BaseInstance.md) › **GuiBase2d**
- **Inherited by:** [GuiObject](GuiObject.md), [LayerCollector](LayerCollector.md)
- **Abstract:** it can't be created. It describes what the classes that inherit it share.

It holds the layout results.

These values are `(0, 0)` and `0` until the object has been laid out once. They are not saved.

Also has everything from [BaseInstance](BaseInstance.md): the properties, methods and events of BaseInstance and the classes above it work on GuiBase2d too. They are listed on those pages and not repeated here. GuiBase2d adds no methods or events of its own.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| AbsolutePosition | [Vector2](../datatypes.md#vector2) | `Vector2.new(0, 0)` | Top-left corner in pixels, relative to the layer. For a ScreenGui that is the top-left of the game view. For a rotated object it is the corner before rotation. *Read only.* *Not saved.* |
| AbsoluteSize | [Vector2](../datatypes.md#vector2) | `Vector2.new(0, 0)` | Size in pixels after scale, constraints, [UIScale](UIScale.md) and automatic size. For a layer it is the layer's own size. *Read only.* *Not saved.* |
| AbsoluteRotation | `number` | `0` | Rotation in degrees, including the rotation of all ancestors. *Read only.* *Not saved.* |

## See also

- [GUI › GuiBase2d](../gui.md#guibase2d)
