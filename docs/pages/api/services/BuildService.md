# BuildService

BuildService connects a running game or server to the program that hosts it, when the build is a [shared library](../../hosting.md). The host can be written in C#, JavaScript (Node), Python, C or anything else that can load a `.dll`/`.so`. Scripts send messages and requests to it, and receive messages from it. BuildService is hidden and exists only on the server: only server scripts can talk to the host, so host a [server build](../../hosting.md) to use it. A hosted game (client) build still runs, but its scripts can't reach BuildService.

In Studio and in normal executable builds there is no host: `IsHosted` is false, `PostAsync` returns false and `InvokeAsync` raises an error.

Messages are JSON on the host side. From Luau you send and receive the same values a [DataStore](DataStoreService.md) can save: `nil`, booleans, numbers, strings and tables (arrays or string keys).

## Methods

### IsHosted

```lua
BuildService:IsHosted(): boolean
```

True when the game runs inside a host program.

### PostAsync

```lua
BuildService:PostAsync(topic: string, message: any): boolean
```

Sends a message to the host. It returns at once: true if a host received it, false if there is none. The host's callback runs on an engine thread with `kind = 0`.

```lua
local BuildService = game:GetService("BuildService")
BuildService:PostAsync("matchEnded", { winner = "Red", score = { 3, 1 } })
```

### InvokeAsync

```lua
BuildService:InvokeAsync(topic: string, message: any, timeout: number?): any
```

Asks the host for a value and yields until it answers. The host's callback runs with `kind = 1` and an id; the host answers with `shade_reply(id, json, 0)` (or `failed = 1` to raise an error in the script). Raises an error if there is no host, if the host reports a failure, or if no answer arrives within `timeout` seconds (default 30, at most 3600).

```lua
local profile = BuildService:InvokeAsync("loadProfile", { userId = 42 })
print(profile.displayName)
```

### Subscribe

```lua
BuildService:Subscribe(topic: string, callback: (message: any) -> ()): GameBinding
```

Runs `callback` for every message the host sends on `topic` with `shade_send`. Messages that arrive before anyone subscribes are kept (up to 256 per topic) and delivered to the first subscriber. Destroy the returned [GameBinding](../signals.md#gamebinding) to stop listening; it is also released when the script is destroyed.

```lua
BuildService:Subscribe("console", function(line)
	print("operator says", line)
end)
```
