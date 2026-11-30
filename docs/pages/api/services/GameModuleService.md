# GameModuleService

GameModuleService holds [ModuleScripts](../scripts.md#modulescript) shared by the client and the server. It lives in the shared tree (`shared.shadeshared`), which is copied into both the client game and the server game when they start. So the same modules can be required from either side.

Put code here that both sides need, such as shared constants, data formats and helper functions. Scripts placed here are not started; only GameScriptService and ServerScriptService start Scripts.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| DefaultPath | string | `""` | A folder inside the project where this service's script files live. Empty means the default layout. |

### DefaultPath

With the default layout, files for this service are kept under `scripts/Shared/`, mirroring the tree. When DefaultPath is set, they live in that folder instead: a ModuleScript is `Name.luau`, a Script is `Name.script.luau`, and a script with child scripts becomes a `Name/` folder with `init.luau` or `init.script.luau` inside. A [SyncFolder](../instance.md#syncfolder) inside the service with its own DefaultPath takes over for the scripts inside it.

The path is relative to the project folder and uses `/`. Absolute paths and `..` are rejected. In Studio, the folder is checked every 1.5 seconds: new files become script instances, and instances whose file was deleted are removed.

```lua
local GameModuleService = game:GetService("GameModuleService")
local Config = require(GameModuleService.Config)
print(Config.MaxPlayers)
```
