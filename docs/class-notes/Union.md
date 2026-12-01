Several parts combined into one, made with Union on Studio's Modelling tab (Separate undoes it).

It can't be created with `Instance.new`.

The source parts become children of the Union. The Union itself isn't drawn, has no collider and is skipped by raycasts and overlap queries; its child parts are drawn, collide and get hit instead. Moving the Union moves them. Changing its `Size` scales them and their offsets to fit.

## Properties

### UsePartColor

When `true`, every part inside is drawn with the Union's `Color` instead of its own.
