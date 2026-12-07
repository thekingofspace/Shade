# Server threads

A Shade server can run Luau on several CPU cores at once. Two script kinds run in their own thread:

| Class | File suffix | Starts | Stops |
| --- | --- | --- | --- |
| [ServerScript](api/classes/ServerScript.md) | `.Server.luau` | With the server, like a Script in ServerScriptService | When it is destroyed, disabled or moved out of ServerScriptService, or when the server stops |
| [SpawnableScript](api/classes/SpawnableScript.md) | `.S.luau` | Each time a script calls `game:LaunchSpawnable(name, ...)` | When its main code returns or errors, when `:Stop()` is called, or when the server stops |

Each running ServerScript, and each launched copy of a SpawnableScript, gets its own Luau state on its own operating-system thread. It has the same globals as a server Script (`game`, `script`, `task`, `require`, services, datatypes, `print`) and works on the same server `game` as every other server script. Threads talk to each other and to the main server runtime with [MessagingService](api/services/MessagingService.md) `PostAsync`, `ReceiveAsync` and `Subscribe`.

Both kinds are server-only. Clients never run them, compiled game builds don't contain their files (`.Server.luau` and `.S.luau` files are left out of the client pack) and the instances are removed from the client's copy of the shared tree.

## A first ServerScript

Insert a **ServerScript** into ServerScriptService (Studio puts it there by default). It is saved as `scripts/Server/<Name>.Server.luau`, or `<DefaultPath>/<Name>.Server.luau` when ServerScriptService has a `DefaultPath`.

```lua
-- Worker.Server.luau
local MessagingService = game:GetService("MessagingService")

while true do
	local from, to = MessagingService:ReceiveAsync("Primes")
	local count = 0
	for number = from, to do
		local prime = number > 1
		for divisor = 2, math.floor(math.sqrt(number)) do
			if number % divisor == 0 then
				prime = false
				break
			end
		end
		if prime then
			count += 1
		end
	end
	MessagingService:PostAsync("PrimesCounted", count)
end
```

Add a few copies of the worker and hand them work from an ordinary server Script:

```lua
local MessagingService = game:GetService("MessagingService")

for block = 0, 7 do
	MessagingService:PostAsync("Primes", block * 1e6 + 1, (block + 1) * 1e6)
end

local total = 0
for _ = 1, 8 do
	total += MessagingService:ReceiveAsync("PrimesCounted")
end
print("primes below 8 million:", total)
```

Each block is taken by exactly one worker, so four workers count four blocks at the same time.

## What a thread shares and what it doesn't

Shared by every thread:

- **The instance tree.** `game` is the same server DataModel. Reading and writing a property, reparenting, `Clone`, `Destroy`, attributes and tags are each safe to do from any thread at any time; the engine locks every instance internally.
- **Signals.** A connection made in a thread runs its handler on that thread, on its next scheduler step. A property change made by the main runtime fires `Changed` handlers bound in a ServerScript on the ServerScript's thread, and the other way round. `:Wait()` works the same way.
- **Data stores, files, assets and the Output.**

Not shared, one per thread:

- **Module state.** `require` runs a ModuleScript once per thread, so each thread has its own copy of the module's table and upvalues. Use MessagingService, instances or attributes to share state.
- **`MemoryService` tables, `script.Expose` values, custom class `Data`** and everything else stored in a Luau state.
- **RunService events.** Each thread fires its own `PreSimulation` and `Heartbeat` 60 times a second while something is bound to them; a thread with nothing bound sleeps until it has work.
- **`game:BindToClose`** handlers, which run when the server shuts down.

Main runtime only:

- **NetworkingService connections and streams.** Client connections belong to the main server runtime. Relay what threads need with MessagingService. Ports a thread opens itself (for example with ConnectionService) belong to that thread.

There is no lock you can take across several statements, so two threads that read, change and write the same property can lose an update. Give each thread its own instances to write, or send the change to one owner with MessagingService.

Arguments to signal handlers in another thread are copied with the message rules below, so a table fired to another thread arrives as a copy, and functions arrive as `nil`.

## Spawnable scripts

A SpawnableScript never runs by itself. Give it a `SpawnSignalName` and launch it from any server script, including another thread:

```lua
-- Lobby.S.luau, SpawnSignalName = "Lobby"
local MessagingService = game:GetService("MessagingService")
local port, lobbyName = game:GetLaunchArguments()

-- ConnectionService:Host(port) would open the lobby's own port here.
MessagingService:PostAsync("LobbyReady", lobbyName, port)

local command = MessagingService:ReceiveAsync("Lobby/" .. lobbyName)
return command
```

```lua
-- Matchmaker.luau, a Script in ServerScriptService
local MessagingService = game:GetService("MessagingService")

local lobbyA = game:LaunchSpawnable("Lobby", 1111, "A")
local lobbyB = game:LaunchSpawnable("Lobby", 1112, "B")

local name, port = MessagingService:ReceiveAsync("LobbyReady")
print(name, "is listening on", port)

lobbyA.Finished:BindAction("log", function(ok, command)
	print("lobby A ended", ok, command)
end)

MessagingService:PostAsync("Lobby/A", "close")
print(lobbyA:Wait())
lobbyB:Stop()
```

`game:LaunchSpawnable(signalName, ...)` launches every enabled SpawnableScript whose `SpawnSignalName` is `signalName`, once each, and returns one [SpawnedThread](#spawnedthread) per launch in tree order. Usually one script matches and you keep the first return value; `{ game:LaunchSpawnable(name) }` collects them all. Launching the same name again starts more copies, each with its own thread and Luau state. It raises an error if no script matches or the launch would pass `MaxThreads` or `MaxSpawnables`.

The arguments are copied with the message rules. Inside the spawned code, `game:GetLaunchArguments()` returns them, and so does `...` at the top of the script.

A spawned copy ends when its main code returns or errors. Anything still waiting in it (`task.delay`, connections, other coroutines) ends with it, so keep the main code running while the copy should stay alive, for example with a `ReceiveAsync` loop. Destroying the SpawnableScript stops its running copies.

### SpawnedThread

| Member | Description |
| --- | --- |
| `Id: number` | Unique for this server process. |
| `Name: string` | The SpawnableScript's name. |
| `SignalName: string` | The `SpawnSignalName` it was launched with. |
| `Running: boolean` | True until the thread has fully stopped and its Luau state is gone. |
| `Memory: number` | The thread's Luau heap in KB. |
| `Finished: GameBindableInput<boolean, ...any>` | Fires once when the thread stops, with `true` and the main code's return values, or `false` and the error message (`"the thread was stopped"` after `Stop`). |
| `Stop(): boolean` | Asks the thread to stop. Running code is interrupted within a few milliseconds, even inside a busy loop. Returns whether it was running. |
| `Wait(): (boolean, ...any)` | Yields until the thread stops and returns what `Finished` fires with. Returns at once for a finished thread. |

`game:GetSpawnedThreads(signalName?)` lists the copies that are still running. `game:IsServerThread()` tells code whether it runs in a ServerScript or spawned thread, and `game:GetCurrentThread()` returns that thread's own handle (`nil` on the main runtime), so a thread can read its `Id` or `Memory`.

## MessagingService between threads

[MessagingService](api/services/MessagingService.md) works by topic name:

- `PostAsync(topic, ...)` sends the values as one message. It never yields.
- `ReceiveAsync(topic, timeout?)` yields until a message arrives on `topic` and returns its values. With a timeout in seconds it returns nothing when the time runs out; `0` only takes a message that is already waiting.
- `Subscribe(topic, callback)` calls `callback(...)` for every message on `topic`, on the subscriber's own thread. It returns a [GameBinding](api/signals.md#gamebinding).

Every message goes to all subscribers of its topic and to one waiting `ReceiveAsync` caller, the one that has waited longest. When neither is there, it is queued until someone calls `ReceiveAsync`, so a message posted before the receiver starts is not lost. A topic keeps at most 10 000 queued messages (and 64 MB); past that the oldest are dropped with a warning. `GetQueuedCount(topic)` tells how many are waiting. `PostAsync` returns true when a subscriber or receiver took the message right away and false when it was queued.

The server has one message bus for its main runtime, its ServerScripts and its spawned threads; each client process has its own. Messages never travel between the client and the server: use NetworkingService for that.

Messages are deep copies. A message can contain:

- `nil`, booleans, numbers, strings, `vector` values and `buffer`s,
- engine datatypes: `Vector3`, `Vector2`, `CFrame`, `Color3`, `UDim`, `UDim2`, `Rect`, `ColorSequence`, `NumberSequence`, `Ray`, enum items,
- Instances, which arrive as the same instance (instances are shared, not copied),
- [Alloc buffers](api/alloc.md), which arrive as a new buffer with the same layout and contents (a view becomes a buffer of its own),
- tables of all of these, nested up to 32 levels deep (a table can't contain itself).

Functions, threads and other userdata raise an error.

## Limits

ServerScriptService has three settings:

| Property | Default | Meaning |
| --- | --- | --- |
| `MaxThreads` | 64 | Most threads (ServerScripts and spawned copies together) that run at once. |
| `MaxSpawnables` | 32 | Most spawned copies that run at once. |
| `ThreadTimeout` | 10 | Seconds a thread may run without yielding before it is stopped with `Script timeout`. `0` turns the limit off for threads; `Stop` still works. |

The hard ceiling is 512 threads. A ServerScript that can't start because of `MaxThreads` gets one warning and starts when a slot frees up. Changes apply to threads started afterwards.

`heap:Info()` reports `ServerThreads` (running threads in this process) and `ThreadMemory` (their Luau heaps together, in KB); `Runtimes` counts each thread's runtime too.

## Output

Lines from threads are tagged with their source: `[Server:Thread Worker]` for a ServerScript named Worker and `[Server:Spawn Lobby]` for every spawned copy of a SpawnableScript named Lobby (print `game:GetCurrentThread().Id` to tell copies apart). Studio's Output can filter by them.

## Lifecycle details

- ServerScripts in ServerScriptService start when the server starts. One added later, or set back to `Enabled = true`, starts within a frame. Setting `Enabled = false`, destroying it or moving it out of ServerScriptService stops it.
- A ServerScript's thread keeps running after its main code finishes, like a Script, so its connections keep working.
- When the server shuts down (or Studio stops Play), each thread runs its `BindToClose` handlers within the close time limit, then stops. Every thread is joined and its Luau state freed before the server finishes.
- Client scene switches don't affect server threads.
- A ServerScript whose thread ended on its own (for example its runtime failed to start) isn't restarted until it is disabled and enabled again.
