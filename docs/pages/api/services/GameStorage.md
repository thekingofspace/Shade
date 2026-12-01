# GameStorage

GameStorage keeps instances in memory without drawing them or running them. Every scene has one, saved in the scene file (`scenes/<Name>.shadescene`). It exists only on the client: the server holds no storage services and no instances of its own, only scripts and data.

Instances in GameStorage are plain data, which makes them cheap to keep:

- `GameStorage.Model:Clone()` is instant because nothing is read from disk. [FileStorage](FileStorage.md) reads the file again on every lookup.
- Nothing is prepared for drawing. Meshes, textures, fonts and sounds are not loaded, no colliders are built and nothing is simulated. [RenderedStorage](RenderedStorage.md) loads all of that.
- Scripts inside don't run. Only [GameScriptService](GameScriptService.md) and [ServerScriptService](ServerScriptService.md) start Scripts.
- [Behaviours](../behaviours.md) don't run either. Moving an instance into GameStorage stops its behaviour (`script.Closed` fires), and moving it out starts it again.
- Sounds inside don't play and Animators inside don't advance.

ModuleScripts in GameStorage can still be required, and [CollectionService](CollectionService.md) still finds tagged instances in it.

GameStorage has no properties, methods or events of its own. It has the members of every [instance](../instance.md).

## Keeping models ready

Keep the models a scene may need in GameStorage. Before you need one, put a copy in RenderedStorage (or pass it to `RenderedStorage:Preload`) so its assets load, then move it into Workspace when it should appear.

```lua
local GameStorage = game:GetService("GameStorage")
local RenderedStorage = game:GetService("RenderedStorage")

local boss = GameStorage.Boss:Clone()
boss.Parent = RenderedStorage
RenderedStorage:WaitForPreload(10)

boss.Parent = workspace
```

`Preload` warms the assets up without moving or copying the model:

```lua
local GameStorage = game:GetService("GameStorage")
local RenderedStorage = game:GetService("RenderedStorage")

RenderedStorage:PreloadAsync(GameStorage.Boss)
local boss = GameStorage.Boss:Clone()
boss.Parent = workspace
```

On the server, GameStorage holds data and templates that clients should not see:

```lua
local GameStorage = game:GetService("GameStorage")

local rewards = require(GameStorage.RewardTables)
print(rewards.Daily)
```

## Storage services compared

| | [FileStorage](FileStorage.md) | GameStorage | [RenderedStorage](RenderedStorage.md) |
| --- | --- | --- | --- |
| Where the instances are | On disk, in `assets/` | In memory | In memory |
| Saved in | `assets/<Name>.shademodel` | The scene file | The scene file |
| Getting a copy | `LoadAsync` reads the disk every time | `Clone`, instant | `Clone`, instant |
| Meshes, textures, fonts and sounds | Not loaded | Not loaded | Loaded and kept ready to draw |
| Shown | No | No | No |
| Behaviours | Not in the game tree | Don't run | Run |
| Exists on | Client | Client | Client |
| Use it for | Large collections loaded now and then | Many models kept for quick copies | What will appear in the next moments |
