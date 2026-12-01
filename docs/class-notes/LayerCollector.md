The abstract base of the layer classes: [ScreenGui](ScreenGui.md), [BillboardGui](BillboardGui.md), [SurfaceGui](SurfaceGui.md) and [PluginWidget](PluginWidget.md).

## Properties

### Enabled

When false, the layer is not laid out, not drawn and takes no input.

### ZIndexBehavior

How `ZIndex` sorts objects in this layer. `Sibling` sorts among siblings and keeps children above parents. `Global` sorts the whole layer at once.
