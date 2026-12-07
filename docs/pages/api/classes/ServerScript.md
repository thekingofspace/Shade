# ServerScript

Server code that runs on its own thread, in parallel with the rest of the server.

- **Inherits:** [BaseInstance](BaseInstance.md) › [BaseScript](BaseScript.md) › **ServerScript**
- **Creatable:** `Instance.new("ServerScript")`. Studio's Insert menu lists it under Scripting.

A ServerScript (file suffix `.Server.luau`) inside [ServerScriptService](ServerScriptService.md) starts when the server starts, in its own Luau state on its own operating-system thread. It has the same globals as a server [Script](Script.md) and works on the same server `game`, so several ServerScripts can split CPU-heavy work across cores. They talk to each other and to ordinary server scripts with [MessagingService](../services/MessagingService.md) `PostAsync`, `ReceiveAsync` and `Subscribe`.

Each ServerScript has its own copy of every module it requires, its own RunService events and its own `BindToClose` handlers. Signal handlers it connects run on its own thread. Clients never run ServerScripts, and compiled game builds leave their files out. Output lines are tagged `[Server:Thread <Name>]`.

The thread stops when the ServerScript is destroyed, disabled or moved out of ServerScriptService, and when the server stops; a ServerScript that is enabled again or added while the server runs starts within a frame. ServerScriptService's `MaxThreads` and `ThreadTimeout` limit threads. See [Server threads](../../server-threads.md).

Also has everything from [BaseScript](BaseScript.md): the properties, methods and events of BaseScript and the classes above it work on ServerScript too. They are listed on those pages and not repeated here. ServerScript adds no methods or events of its own.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Enabled | `boolean` | `true` | Whether the script runs. Unlike a Script, changing it while the server runs starts or stops the thread. |

## Example

```lua
local MessagingService = game:GetService("MessagingService")

while true do
	local cells = MessagingService:ReceiveAsync("Simulate")
	local result = table.create(#cells, 0)
	for index, cell in cells do
		result[index] = cell * 0.5 + 1
	end
	MessagingService:PostAsync("Simulated", result)
end
```
