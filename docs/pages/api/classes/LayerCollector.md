# LayerCollector

The abstract base of the layer classes: [ScreenGui](ScreenGui.md), [BillboardGui](BillboardGui.md), [SurfaceGui](SurfaceGui.md) and [PluginWidget](PluginWidget.md).

- **Inherits:** [BaseInstance](BaseInstance.md) › [GuiBase2d](GuiBase2d.md) › **LayerCollector**
- **Inherited by:** [BillboardGui](BillboardGui.md), [PluginWidget](PluginWidget.md), [ScreenGui](ScreenGui.md), [SurfaceGui](SurfaceGui.md)
- **Abstract:** it can't be created. It describes what the classes that inherit it share.

Also has everything from [GuiBase2d](GuiBase2d.md): the properties, methods and events of GuiBase2d and the classes above it work on LayerCollector too. They are listed on those pages and not repeated here. LayerCollector adds no methods or events of its own.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Enabled | `boolean` | Varies by class | When false, the layer is not laid out, not drawn and takes no input. |
| ZIndexBehavior | [Enum.ZIndexBehavior](../enums.md#zindexbehavior) | `Enum.ZIndexBehavior.Sibling` | How `ZIndex` sorts objects in this layer. `Sibling` sorts among siblings and keeps children above parents. `Global` sorts the whole layer at once. |

## See also

- [GUI › LayerCollector](../gui.md#layercollector)
