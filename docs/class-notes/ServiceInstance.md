The abstract base class of every service, such as [Workspace](Workspace.md) or [RunService](RunService.md).

The full list is on the [services](../services.md) page.

The engine creates services; you get them with [`game:GetService`](../instance.md#getservice). A service's `Name`, `Parent` and `Archivable` are read only, and it can't be destroyed or cloned. Which services exist depends on where the code runs; see [DataModel](DataModel.md).
