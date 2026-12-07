# SpawnableScript

Server code that runs on a new thread each time it is launched.

- **Inherits:** [BaseInstance](BaseInstance.md) › [BaseScript](BaseScript.md) › **SpawnableScript**
- **Creatable:** `Instance.new("SpawnableScript")`. Studio's Insert menu lists it under Scripting.

A SpawnableScript (file suffix `.S.luau`) never runs by itself. `game:LaunchSpawnable(name, ...)` starts a new copy of every enabled SpawnableScript whose `SpawnSignalName` is `name`, each in its own Luau state on its own thread, and returns a `SpawnedThread` handle for each copy. Launch it several times to run several copies side by side.

Inside, `game:GetLaunchArguments()` (or `...` at the top of the script) returns the arguments the launcher passed, copied with the [MessagingService](../services/MessagingService.md) message rules. A copy ends when its main code returns or errors; `SpawnedThread.Finished` then fires with `true` and the returned values, or `false` and the error. `SpawnedThread:Stop()` ends it early, and destroying the SpawnableScript stops all its copies.

SpawnableScripts are server-only, like [ServerScript](ServerScript.md). Output lines are tagged `[Server:Spawn <Name>]`. ServerScriptService's `MaxSpawnables`, `MaxThreads` and `ThreadTimeout` limit them. See [Server threads](../../server-threads.md).

Also has everything from [BaseScript](BaseScript.md): the properties, methods and events of BaseScript and the classes above it work on SpawnableScript too. They are listed on those pages and not repeated here. SpawnableScript adds no methods or events of its own.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Enabled | `boolean` | `true` | Whether `LaunchSpawnable` launches this script. Copies already running keep running when it becomes false. |
| SpawnSignalName | `string` | `""` | The name `game:LaunchSpawnable` matches. Several SpawnableScripts can share a name; launching it starts one copy of each. |

## Example

```lua
-- Lobby.S.luau, SpawnSignalName = "Lobby"
local MessagingService = game:GetService("MessagingService")
local port, lobbyName = game:GetLaunchArguments()

MessagingService:PostAsync("LobbyReady", lobbyName, port)
return MessagingService:ReceiveAsync("Lobby/" .. lobbyName)
```

```lua
local lobby = game:LaunchSpawnable("Lobby", 1111, "A")
print(game:GetService("MessagingService"):ReceiveAsync("LobbyReady"))
game:GetService("MessagingService"):PostAsync("Lobby/A", "close")
print(lobby:Wait()) --> true close
```
