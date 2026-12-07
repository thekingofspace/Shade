# ServerScriptService

ServerScriptService holds the server's [Scripts](../scripts.md#script), [ServerScripts](../classes/ServerScript.md) and [SpawnableScripts](../classes/SpawnableScript.md). When the server starts, every enabled Script inside it runs, and every enabled ServerScript starts on its own thread (see [Server threads](../../server-threads.md)). It lives in the server tree (`server.shadeserver`) and exists only on the server. Compiled client builds do not include the server tree or `scripts/Server/`. See [Server](../../server.md).

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| AllowLoadString | boolean | `false` | Whether `loadstring` works in server scripts. When false, `loadstring` raises an error. |
| DefaultPath | string | `""` | A folder inside the project where this service's script files live. Empty means the default layout. |
| MaxThreads | number | `64` | The most server threads (ServerScripts and spawned copies together) that may run at once. |
| MaxSpawnables | number | `32` | The most spawned SpawnableScript copies that may run at once. |
| ThreadTimeout | number | `10` | Seconds a server thread may run without yielding before it is stopped. `0` turns the limit off. |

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

### MaxThreads

The most server threads (running [ServerScripts](../classes/ServerScript.md) and spawned copies of [SpawnableScripts](../classes/SpawnableScript.md) together) that may run at once. Past it, `game:LaunchSpawnable` raises an error and a ServerScript waits, with one warning, until a slot frees up. At most 512.

### MaxSpawnables

The most spawned SpawnableScript copies that may run at once. `game:LaunchSpawnable` raises an error when a launch would pass it. At most 512.

### ThreadTimeout

Seconds a server thread may run without yielding before it is stopped with a `Script timeout` error. `0` turns the limit off for threads (`SpawnedThread:Stop()` still interrupts them). It applies to threads started after the change; the main server runtime keeps its own 10 second limit.

```lua
local ServerScriptService = game:GetService("ServerScriptService")
ServerScriptService.ThreadTimeout = 60
local job = game:LaunchSpawnable("BakeNavMesh")
```
