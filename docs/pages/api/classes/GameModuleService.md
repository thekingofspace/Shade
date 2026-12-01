# GameModuleService

GameModuleService holds [ModuleScripts](ModuleScript.md) shared by the client and the server.

- **Inherits:** [BaseInstance](BaseInstance.md) › [ServiceInstance](ServiceInstance.md) › **GameModuleService**
- **Service:** get it with `game:GetService("GameModuleService")`. Services can't be created, reparented, cloned or destroyed.
- **Scope:** Shared: game and server scripts. It lives in the shared tree, which is copied into the game and the server when they start.

It lives in the shared tree (`shared.shadeshared`), which is copied into both the client game and the server game when they start. So the same modules can be required from either side.

Put code here that both sides need, such as shared constants, data formats and helper functions. Scripts placed here are not started; only GameScriptService and ServerScriptService start Scripts.

Also has everything from [ServiceInstance](ServiceInstance.md): the properties, methods and events of ServiceInstance and the classes above it work on GameModuleService too. They are listed on those pages and not repeated here. GameModuleService adds no methods or events of its own.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| DefaultPath | `string` | `""` | A folder inside the project where this service's script files live. Empty means the default layout. [More](#defaultpath) |

### DefaultPath

A folder inside the project where this service's script files live. Empty means the default layout.

With the default layout, files for this service are kept under `scripts/Shared/`, mirroring the tree. When DefaultPath is set, they live in that folder instead: a ModuleScript is `Name.luau`, a Script is `Name.script.luau`, and a script with child scripts becomes a `Name/` folder with `init.luau` or `init.script.luau` inside. A [SyncFolder](SyncFolder.md) inside the service with its own DefaultPath takes over for the scripts inside it.

The path is relative to the project folder and uses `/`. Absolute paths and `..` are rejected. In Studio, the folder is checked every 1.5 seconds: new files become script instances, and instances whose file was deleted are removed.

```lua
local GameModuleService = game:GetService("GameModuleService")
local Config = require(GameModuleService.Config)
print(Config.MaxPlayers)
```

## Example

```lua
local gameModuleService = game:GetService("GameModuleService")
```

## See also

- [GameModuleService guide](../services/GameModuleService.md)
