# ServiceInstance

The abstract base class of every service, such as [Workspace](Workspace.md) or [RunService](RunService.md).

- **Inherits:** [BaseInstance](BaseInstance.md) › **ServiceInstance**
- **Inherited by:** [AssetService](AssetService.md), [BuildService](BuildService.md), [CollectionService](CollectionService.md), [ConnectionService](ConnectionService.md), [DataStoreService](DataStoreService.md), [DebrisService](DebrisService.md), [EnvironmentService](EnvironmentService.md), [FileStorage](FileStorage.md), [GameModuleService](GameModuleService.md), [GameScriptService](GameScriptService.md), [GameStorage](GameStorage.md), [GameUI](GameUI.md), [HttpService](HttpService.md), [LightingService](LightingService.md), [LoadingService](LoadingService.md), [MemoryService](MemoryService.md), [MessagingService](MessagingService.md), [NetworkingService](NetworkingService.md), [PhysicsService](PhysicsService.md), [PluginGUI](PluginGUI.md), [PopupService](PopupService.md), [RenderedStorage](RenderedStorage.md), [RunService](RunService.md), [SarService](SarService.md), [SceneService](SceneService.md), [SelectionService](SelectionService.md), [ServerScriptService](ServerScriptService.md), [SoundService](SoundService.md), [TweenService](TweenService.md), [UserInputService](UserInputService.md), [VoxelService](VoxelService.md), [Workspace](Workspace.md)
- **Abstract:** it can't be created. It describes what the classes that inherit it share.

The full list is on the [services](../services.md) page.

The engine creates services; you get them with [`game:GetService`](../instance.md#getservice). A service's `Name`, `Parent` and `Archivable` are read only, and it can't be destroyed or cloned. Which services exist depends on where the code runs; see [DataModel](DataModel.md).

Also has everything from [BaseInstance](BaseInstance.md): the properties, methods and events of BaseInstance and the classes above it work on ServiceInstance too. They are listed on those pages and not repeated here. ServiceInstance adds no properties, methods or events of its own.

## See also

- [Instances › ServiceInstance](../instance.md#serviceinstance)
