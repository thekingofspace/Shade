# ServerScriptService

ServerScriptService holds the server's [Scripts](../scripts.md#script). When the server starts, every enabled Script inside it runs. It lives in the server tree (`server.shadeserver`) and exists only on the server. Compiled client builds do not include the server tree or `scripts/Server/`. See [Server](../../server.md).

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| AllowLoadString | boolean | `false` | Whether `loadstring` works in server scripts. When false, `loadstring` raises an error. |
| DefaultPath | string | `""` | A folder inside the project where this service's script files live. Empty means the default layout. |

### AllowLoadString

`loadstring` compiles Luau source at runtime. It is off by default. On the server it follows ServerScriptService's setting; on the client it follows [GameScriptService](GameScriptService.md). See [loadstring](../globals.md#loadstring).

```lua
local fn, err = loadstring("return os.time()")
if fn then
	print(fn())
else
	warn(err)
end
```

### DefaultPath

With the default layout, script files for this service are kept under `scripts/Server/`, mirroring the tree. When DefaultPath is set, they live in that folder instead: a Script is `Name.script.luau`, a ModuleScript is `Name.luau`, and a script with child scripts becomes a `Name/` folder with `init.script.luau` or `init.luau` inside. A [SyncFolder](../instance.md#syncfolder) inside the service with its own DefaultPath takes over for the scripts inside it.

The path is relative to the project folder and uses `/`. Absolute paths and `..` are rejected. In Studio, the folder is checked every 1.5 seconds: new files become script instances, and instances whose file was deleted are removed.

```lua
local ServerScriptService = game:GetService("ServerScriptService")
print(ServerScriptService.DefaultPath)
```
