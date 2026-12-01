# UILayout

The abstract base of [UIListLayout](UIListLayout.md) and [UIGridLayout](UIGridLayout.md).

- **Inherits:** [BaseInstance](BaseInstance.md) › [UIComponent](UIComponent.md) › **UILayout**
- **Inherited by:** [UIGridLayout](UIGridLayout.md), [UIListLayout](UIListLayout.md)
- **Abstract:** it can't be created. It describes what the classes that inherit it share.

It has no members of its own.

A layout places its siblings: the visible GuiObjects under the same parent. Their `Position` and `AnchorPoint` are ignored. Hidden children are skipped.

Also has everything from [UIComponent](UIComponent.md): the properties, methods and events of UIComponent and the classes above it work on UILayout too. They are listed on those pages and not repeated here. UILayout adds no properties, methods or events of its own.

## See also

- [GUI modifiers › UILayout](../gui-modifiers.md#uilayout)
