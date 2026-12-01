# GameStorage

An in-memory store for instances you want ready to use instantly, without rendering them.

- **Inherits:** [BaseInstance](BaseInstance.md) › [ServiceInstance](ServiceInstance.md) › **GameStorage**
- **Service:** get it with `game:GetService("GameStorage")`. Services can't be created, reparented, cloned or destroyed.
- **Scope:** Game: game (client) scripts only. Each scene tree has one.

Unlike [FileStorage](FileStorage.md), which reads its contents from disk on every lookup, GameStorage keeps its children in memory, so `GameStorage.Enemy:Clone()` is instant. Unlike [RenderedStorage](RenderedStorage.md), nothing in it is uploaded to the GPU, preloaded, simulated or played: meshes, images and sounds load only when a copy is used. Scripts and behaviours inside it don't run, but ModuleScripts in it can be required and CollectionService still finds tagged instances.

A typical flow is to keep many models in GameStorage, move the ones you'll need soon into RenderedStorage to warm them up, and then clone them into Workspace.

Each scene has its own GameStorage, saved in the scene. It exists only on the client: the server has no storage services. See [GameStorage](../services/GameStorage.md).

Also has everything from [ServiceInstance](ServiceInstance.md): the properties, methods and events of ServiceInstance and the classes above it work on GameStorage too. They are listed on those pages and not repeated here. GameStorage adds no properties, methods or events of its own.

## Example

```lua
local GameStorage = game:GetService("GameStorage")
local RenderedStorage = game:GetService("RenderedStorage")

local boss = GameStorage.Bosses.Dragon:Clone()
boss.Parent = RenderedStorage
RenderedStorage:WaitForPreload(5)
boss.Parent = workspace
```

## See also

- [GameStorage guide](../services/GameStorage.md)
