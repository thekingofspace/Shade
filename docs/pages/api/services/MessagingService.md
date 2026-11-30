# MessagingService

MessagingService sends messages by topic. Scene scripts post messages; [LoadingService](LoadingService.md) scripts subscribe to topics and react, for example by showing a [popup](PopupService.md) or doing heavy work on another thread. It is hidden and exists on the client.

Messages are copied, so the sender and receiver never share a table. A message can be a boolean, a number, a string, or a table of those (nested up to 32 levels, 100 000 values at most). Instances, functions, vectors and other userdata raise an error.

## Methods

### PostAsync

```lua
MessagingService:PostAsync(topic: string, message: any): boolean
```

Sends `message` to every subscriber of `topic`. It returns at once with true if at least one subscriber was listening, and false otherwise. It is client-only for now.

Serial subscribers run on the next scheduler step of the loading runtime. Parallel subscribers ([SubscribeAsync](#subscribeasync)) each get a job on a worker thread.

```lua
local MessagingService = game:GetService("MessagingService")

MessagingService:PostAsync("MatchFound", { map = "Harbor", players = 8 })
```

### SubscribeSerial

```lua
MessagingService:SubscribeSerial(topic: string, callback: (message: any) -> ()): GameBinding
```

Runs `callback` on the main thread, in the loading script's runtime, for every message posted to `topic`. The callback is a normal Luau function: it can use `game`, instances, `PopupService`, `task.wait` and everything else. Only LoadingService scripts can subscribe. Destroy the returned [GameBinding](../signals.md#gamebinding) to stop listening.

```lua
local MessagingService = game:GetService("MessagingService")
local PopupService = game:GetService("PopupService")

MessagingService:SubscribeSerial("MatchFound", function(message)
	local gui = Instance.new("ScreenGui")
	local label = Instance.new("TextLabel")
	label.Size = UDim2.fromScale(1, 1)
	label.Text = `Match found on {message.map}`
	label.Parent = gui
	PopupService:Show(gui, { Id = "match", Lifetime = 15 })
end)
```

### SubscribeAsync

```lua
MessagingService:SubscribeAsync(topic: string, callback: (message: any) -> ()): MessagingSubscription
```

Runs `callback` in parallel, on a pool of worker threads, for every message posted to `topic`. Use it for CPU-heavy work (path finding, scoring, generation) that would otherwise stall the frame. The callback answers by posting another message, usually to a topic a [SubscribeSerial](#subscribeserial) handler listens to. Only LoadingService scripts can subscribe.

```lua
local MessagingService = game:GetService("MessagingService")
local Scoring = require(game:GetService("GameModuleService").Scoring)
local weights = { kill = 100, assist = 40 }

local function score(stats)
	return stats.kills * weights.kill + stats.assists * weights.assist
end

MessagingService:SubscribeAsync("ScoreRound", function(message)
	local total = 0
	for _, stats in message.players do
		total += Scoring.bonus(score(stats))
	end
	MessagingService:PostAsync("RoundScored", { total = total })
end)

MessagingService:SubscribeSerial("RoundScored", function(message)
	print("round total", message.total)
end)
```

#### How the function is moved to a worker

When you subscribe, the engine rebuilds the callback from the loading script's source as a separate chunk, together with everything it uses from outside itself:

| The callback uses | In the worker it becomes |
| --- | --- |
| A local holding plain data (boolean, number, string, table of those) | A copy made when you subscribed |
| A table returned by `require` | The same module, required again inside the worker |
| A local function | That function, rebuilt the same way (with what it uses) |
| `MessagingService` | A stand-in whose only method is `PostAsync` |

This gives some rules:

- Workers run plain Luau: the standard libraries plus `print`, `warn`, `task.wait` (sleeps the worker, at most 10 s) and `PostAsync`. There is no `game`, `workspace`, `script`, `Instance`, `require`, or engine datatypes like `Vector3`. Using one of those names in the callback raises an error when you subscribe.
- Captured values are copies. Changes a worker makes to them stay in that worker and never reach the loading script, other workers, or later subscriptions. Send results back with `PostAsync`.
- Modules are required again in each worker, so a module the callback uses must also be plain Luau (no `game`, `script.Parent` requires or instances).
- Tables that mix data and functions (for example a local table of methods) can't be captured. Put the functions in a ModuleScript or make them local functions.
- Two different variables with the same name can't both be captured; rename one.
- The callback must be written in a LoadingService script or a module it requires. If two functions start on the same line and look alike, put the callback on its own line.
- A worker that runs for more than 10 seconds is stopped with an error.

Each worker compiles a callback once and reuses it, so each worker keeps its own copy of the captured values between messages. Several messages on one topic can run at the same time on different workers, and they finish in any order.

Errors in a parallel callback are written to the output as `SubscribeAsync(<topic>): <message>`.

In compiled games, LoadingService scripts and GameModuleService modules keep their source inside the encrypted game data so SubscribeAsync can rebuild functions. Projects without LoadingService scripts are packed as before.

## MessagingSubscription

| Member | Type | Description |
| --- | --- | --- |
| Topic | string | The subscribed topic. |
| Connected | boolean | False after `Destroy`. |
| `Destroy()` | boolean | Stops new messages from reaching the callback. Jobs already running finish. Returns false if it was already destroyed. |

All subscriptions end when the game closes, and in Studio when Play stops.
