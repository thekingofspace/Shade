# Union

Several parts combined into one, made with Union on Studio's Modelling tab (Separate undoes it).

- **Inherits:** [BaseInstance](BaseInstance.md) › [BasePart](BasePart.md) › **Union**
- **Not creatable:** the engine or Studio makes it. `Instance.new("Union")` raises an error.

It can't be created with `Instance.new`.

The source parts become children of the Union. The Union itself isn't drawn, has no collider and is skipped by raycasts and overlap queries; its child parts are drawn, collide and get hit instead. Moving the Union moves them. Changing its `Size` scales them and their offsets to fit.

Also has everything from [BasePart](BasePart.md): the properties, methods and events of BasePart and the classes above it work on Union too. They are listed on those pages and not repeated here. Union adds no methods or events of its own.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| UsePartColor | `boolean` | `false` | When `true`, every part inside is drawn with the Union's `Color` instead of its own. |

## See also

- [World › Union](../world.md#union)
