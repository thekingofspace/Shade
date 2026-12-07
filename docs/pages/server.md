# Server-side code

A Shade project has three instance trees.
The client runs the scene, the server runs the server tree, and both get a copy of the shared tree.
The two sides talk through [ConnectionService](connections.md) channels. The older [NetworkingService](api/services/NetworkingService.md) streams described further down still work but are deprecated; both share the server's port.

## The three trees

| Tree | Saved in | Holds | Script files | Runs on |
|---|---|---|---|---|
| Scene | `scenes/<Name>.shadescene` | Workspace, GameUI, GameScriptService, LightingService, SoundService and the other scene services | `scripts/<Scene>/` | The client: the player, or Studio during Play |
| Shared | `shared.shadeshared` | GameModuleService | `scripts/Shared/` | Copied into the client and the server |
| Server | `server.shadeserver` | ServerScriptService | `scripts/Server/` | The server |

Studio's Explorer shows all three: the scene under its own name, then **Shared**, then **Server**.
During Play, the Server section shows the running server game.
See [Project files](project-files.md) for the full project layout.

The client starts every enabled Script under GameScriptService.
The server starts every enabled Script under ServerScriptService.
ModuleScripts run when something requires them.

Compiled builds keep the trees apart:

- The game build has the scenes, the shared tree, `assets/`, every script folder except `scripts/Server/`, and the client and shared `DefaultPath` folders.
- The server build has the server tree, the shared tree, `assets/`, `scripts/Server/`, `scripts/Shared/`, and the server and shared `DefaultPath` folders. It has no scenes.

Server code never ships to players.

### What the server game contains

When the server starts, it builds its `game` from the server tree. It has these services:

- ServerScriptService
- GameModuleService, copied from the shared tree
- ConnectionService, NetworkingService, DataStoreService, EnvironmentService, RunService, MemoryService, AssetService, DebrisService and SceneService

Client services are not there: no Workspace, GameUI, LightingService, SoundService, UserInputService or TweenService, and no storage services (FileStorage, GameStorage, RenderedStorage). The server holds code and data, not instances to copy.
`game:GetService` raises an error for a service that isn't there. In shared code, use `game:FindService`, which returns `nil` instead.
The server runs scripts only. It has no world, no physics and no rendering.

## Server scripts

ServerScriptService scripts are saved under `scripts/Server/`, mirroring the tree.
A Script called `Boot` directly in ServerScriptService is `scripts/Server/Boot.luau`.
A script with child scripts uses `<Name>/init.luau`. Studio moves the files when you save.

If you set ServerScriptService's `DefaultPath` to a folder, its scripts live there instead:

- `Name.script.luau` is a Script.
- `Name.luau` is a ModuleScript.
- `Name.Server.luau` is a [ServerScript](api/classes/ServerScript.md) and `Name.S.luau` a [SpawnableScript](api/classes/SpawnableScript.md) (both case-sensitive).
- `init.script.luau` or `init.luau` is used for a script with children.

Studio rescans that folder every 1.5 seconds. It adds instances for new files and removes instances whose file was deleted.

`AllowLoadString` on ServerScriptService turns on `loadstring` for server scripts.

## Server threads

Scripts run one at a time on the main server runtime. For CPU-heavy work, a [ServerScript](api/classes/ServerScript.md) (`.Server.luau`) runs on its own thread, and a [SpawnableScript](api/classes/SpawnableScript.md) (`.S.luau`) starts a new thread each time `game:LaunchSpawnable` is called. They share the server `game` and talk through MessagingService `PostAsync`/`ReceiveAsync`. See [Server threads](server-threads.md).

## Shared modules

GameModuleService lives in the shared tree.
Put ModuleScripts there that both sides need, such as settings, data formats and stream names.

```lua
local GameModuleService = game:GetService("GameModuleService")
local Config = require(GameModuleService.Config)
```

When a client or server game starts, it gets its own copy of the shared tree.
Both sides run the same module code, but each side has its own module state.
A value changed on the server is not seen by the client. Send it over a stream.

## Running a server

### In Studio

Press **Play**. Studio:

1. builds the server game from the Server and Shared trees,
2. starts a local server on `127.0.0.1` with a free port,
3. connects the client to it.

The ribbon status shows `Local server on 127.0.0.1:<port>`.
Server output appears in Output with a `[Server] ` prefix.
If the local server can't listen, Studio plays offline.

Studio's automatic connection sends no handshake data.
**Stop** ends the client and the server. Each gets up to 3 seconds to run its `game:BindToClose` callbacks.

### Dedicated server

Run `shade_server` with the project folder:

```bash
shade_server MyGame/ --bind 0.0.0.0:7777
```

From the engine source:

```bash
cargo run -p shade_server -- MyGame/ --bind 0.0.0.0:7777
```

| Argument | Default |
|---|---|
| Project folder | The `server` folder next to the executable if it holds a `project.shade`, otherwise the current folder |
| `--bind <address:port>` | `0.0.0.0:7777` |

The server runs 60 ticks per second.
Each tick fires `RunService.PreSimulation` (also called `Stepped`), runs scripts and network traffic, then fires `RunService.Heartbeat` (also called `PostSimulation`).

Ctrl+C or `RunService:Shutdown(reason)` stops the server.
`game:BindToClose` callbacks get up to 10 seconds.

### Compiled server

When **Also build the server** is on in Settings > Compile, Compile also writes a server build:

```
MyGame/build/Linux/MyGameServer/
  MyGameServer
  server/
```

The data folder is `server/`, and the executable finds it by itself:

```bash
./MyGameServer --bind 0.0.0.0:7777
```

### Connecting players

A player connects in one of two ways:

- Set `ServerAddress` on the scene's NetworkingService, for example `203.0.113.5:7777`. When the player loads a scene and isn't connected yet, it connects to that address. This sends no handshake data.
- Call `NetworkingService:Connect(address, data)` from a client script. This replaces any existing connection.

NetworkingService is hidden in the Explorer. To set `ServerAddress`, run this in the command bar on the Scene tree, then save the scene:

```lua
game:GetService("NetworkingService").ServerAddress = "203.0.113.5:7777"
```

The connection stays open when the player switches scenes.
Each scene's scripts run in a new runtime, so the new scene's scripts must create their streams again.

## NetworkingService

> NetworkingService is deprecated. New code should use [ConnectionService](connections.md); the [migration table](connections.md#from-networkingservice) maps each member.

Get it on either side with `game:GetService("NetworkingService")`.
Connections use TCP.

| Member | Client | Server |
|---|---|---|
| `Connect(address, data?)` | Connects to a server. | Error. |
| `Disconnect()` | Closes the connection. No reconnect. | Does nothing. |
| `Connected` | Fires when the server accepts. | Not used. |
| `Disconnected(reason, kind)` | Fires when the connection ends. | Not used. |
| `ConnectionRequested(request)` | Not used. | Fires for each new connection. |
| `ClientConnected(client)` | Not used. | Fires when a client is accepted. |
| `ClientDisconnected(client, reason, kind)` | Not used. | Fires when an accepted client leaves. |
| `GetClients()` | Empty list. | Accepted clients, in `Id` order. |
| `CreateStream(options)` / `GetStream(name)` | Yes. | Yes. |
| `stream:Write(...)` | Sends to the server. | Sends to every connected client. |
| `stream:WriteTo(client, ...)` | Error. | Sends to one client. |
| `client:Kick(reason?)` | Error. | Kicks the client. |

Other members:

| Member | Description |
|---|---|
| `GetAddress()` | The client's server address, or the server's bind address. `nil` when there is no connection. |
| `IsServer` | `true` when this runtime hosts the server. |
| `IsConnected` | Client: `true` once the server accepted it. Server: `true` while listening. |
| `ServerAddress` | The address a player connects to when it loads a scene. |
| `RequireApproval` | When `true`, connections are denied while no `ConnectionRequested` handler is bound. |
| `Serialize(value)` | Encodes a value into a buffer with the network format. Works without a connection. |
| `Deserialize(buffer)` | Decodes a buffer made by `Serialize`. |

In runtimes with no network, such as Studio plugins and the command bar in edit mode, methods that need a connection raise "networking is not available in this session".

### Handshake

Every connection starts with a handshake:

1. The client connects and sends its handshake data: the `data` argument of `Connect`, or nothing.
2. The server fires `ConnectionRequested(request)`.
3. A handler calls `request:Accept()` or `request:Deny(reason?)`.
4. On accept, the server fires `ClientConnected(client)` and the client fires `Connected`. On deny, the client fires `Disconnected(reason, "Denied")`.

| ConnectionRequest member | Description |
|---|---|
| `Client` | The NetworkClient asking to connect. |
| `Data` | The client's handshake data, or `nil`. |
| `Decided` | `true` once the request was answered. |
| `Accept()` | Lets the client in. |
| `Deny(reason?)` | Turns the client away. The default reason is "Connection denied". |

Rules:

- Answer each request once. A second `Accept` or `Deny` raises an error.
- The handler may yield before it answers, for example to read a secret or a data store.
- A request that isn't answered within 30 seconds is denied with "Connection request timed out".
- With no `ConnectionRequested` handler bound, the server accepts every request. If `RequireApproval` is `true`, it denies them instead with "The server is not accepting connections".
- During the server's first 0.5 seconds, requests wait for a handler instead of being accepted. This gives server scripts time to bind one.

This server only lets in clients that send the right join code. The code is a server-only secret (see [EnvironmentService](#environmentservice-secrets)):

```lua
local NetworkingService = game:GetService("NetworkingService")
local EnvironmentService = game:GetService("EnvironmentService")

NetworkingService.RequireApproval = true

local joinCode
NetworkingService.ConnectionRequested:BindAction("auth", function(request)
	joinCode = joinCode or EnvironmentService:GetAsync("JOIN_CODE")
	local data = request.Data
	if type(data) == "table" and joinCode ~= nil and data.code == joinCode then
		request:Accept()
	else
		request:Deny("Wrong join code")
	end
end)
```

The handler yields on its first call while it reads the secret. That is fine, because a request can wait up to 30 seconds.
`RequireApproval` is a safety net: if the script fails before it binds the handler, clients are denied instead of let in.

The client sends the code when it connects:

```lua
local NetworkingService = game:GetService("NetworkingService")
NetworkingService:Connect("127.0.0.1:7777", { code = "1234" })
```

The automatic connections from Studio and from `ServerAddress` send no data, so `request.Data` is `nil` for them.
A client that needs to send data calls `Connect` itself.
To reuse the automatic address: `NetworkingService:Connect(NetworkingService:GetAddress(), { code = "1234" })`.

### Clients and identity

On the server, each client is a NetworkClient.

| NetworkClient member | Description |
|---|---|
| `Id` | A number the server gives each connection. |
| `Kick(reason?)` | Server only. Disconnects the client. |

- Ids count up from 1 and are never reused while the server runs. A client that reconnects gets a new Id.
- Two NetworkClient values for the same client are equal with `==`, but they are different objects. Use `client.Id` as a table key, not `client`.
- Shade has no player accounts. To know who a client is, send credentials in the handshake data, check them on the server, and store the result under `client.Id`.

### Kicking

`client:Kick(reason?)` disconnects an accepted client. The default reason is "Kicked by the server".
The client fires `Disconnected(reason, "Kicked")` and the server fires `ClientDisconnected(client, reason, "Kicked")`.
A kicked client does not reconnect on its own.

### Disconnects

`Disconnected` and `ClientDisconnected` pass a reason and a kind.

| Kind | Meaning |
|---|---|
| `Denied` | The server denied the handshake. |
| `Kicked` | The server kicked the client. |
| `Lost` | The connection dropped. On the server, a client that closes its game also shows as `Lost`. |
| `Closed` | The connection was closed by its own side. |

When a client loses its connection, it tries again.
It waits 0.25 seconds, then doubles the wait after each failed try, up to 5 seconds.
Each new connection sends the same handshake data and goes through `ConnectionRequested` again.
After `Denied`, `Kicked` or `Disconnect()`, the client stops trying.

`ClientDisconnected` only fires for clients that were accepted.

### Streams

A stream is a named channel. Both sides create it with the same name.

```lua
local stream = NetworkingService:CreateStream({ Name = "Chat", Mode = "Bidirectional", BufferSize = 4096 })
```

| Option | Type | Default | Meaning |
|---|---|---|---|
| `Name` | string | required | The stream's name. |
| `Mode` | `"Bidirectional"`, `"ClientToServer"`, `"ServerToClient"` or an `Enum.StreamMode` item | `Bidirectional` | Who may write. |
| `BufferSize` | number | 4096 | When a stream's waiting data reaches this many bytes, it is sent right away. |

`CreateStream` with a name that already exists returns that stream. With a different `Mode`, it raises an error.
`GetStream(name)` returns an existing stream, or `nil`.

| NetworkStream member | Description |
|---|---|
| `Name`, `Mode`, `BufferSize` | Read only. |
| `Write(...)` | Client: sends the values to the server. Server: sends them to every connected client. |
| `WriteTo(client, ...)` | Server only. Sends the values to one client. |
| `Flush()` | Sends this stream's waiting data now. |
| `OnData` | Signal. Fires once per message with the values that were written. On the server, the sending NetworkClient is added as the last argument. |

| Mode | Client | Server |
|---|---|---|
| `Bidirectional` | Writes and receives. | Writes and receives. |
| `ClientToServer` | Writes. | Receives. |
| `ServerToClient` | Receives. | Writes. |

Writing on the wrong side raises an error. Data that arrives on the wrong side is dropped, so a server ignores anything a client sends on a `ServerToClient` stream.

On the server, the client is always the last argument of `OnData`.
A client can send more or fewer values than you expect, so when it matters, count the arguments and take the client from the end (see the [example](#example-chat)).

How data is sent:

- Writes wait in a buffer. They are sent at the end of the current frame, when the buffer reaches `BufferSize` bytes, or when you call `Flush()`.
- Messages written on one stream to the same destination arrive in the order they were written. On the server, `WriteTo(client, ...)` and `Write(...)` fill separate buffers, so if both run in the same frame, either can arrive first.
- Data written before the connection is up waits and is sent once it connects. Up to 16 MiB can wait per stream and destination. Past that, `Write` raises an error saying the buffer is full.
- Data for a stream the receiver hasn't created yet is held, up to 256 batches per stream name, and delivered once the stream is created.
- When a client leaves, data still waiting for it is dropped.

### Data types

Streams, handshake data and `Serialize` carry these types:

| Type | Notes |
|---|---|
| `nil`, boolean | |
| number | Sent as a 64-bit float. |
| string | Any bytes. |
| buffer | |
| table | Keys and values of any type in this list, nested up to 32 levels. |
| Vector3, Color3, CFrame | Components are sent as 32-bit floats. |
| EnumItem | Sent by enum name and value. Becomes `nil` if the receiver doesn't know it. |
| Asset | Its id, kind and bytes. The receiver's asset store gets a copy. |

Instances, functions, threads, AssetRefs and other datatypes, such as Vector2 and UDim2, can't be sent.
Writing one raises an error.
The receiver reads at most 256 values per message.

## RunService:IsServer and IsClient

[RunService](api/services/RunService.md) tells a script which side it runs on.

| Method | Returns `true` |
|---|---|
| `IsServer()` | In the server runtime. |
| `IsClient()` | In client runtimes. Studio plugins and the command bar's Scene and Shared targets also count as clients. |
| `IsStudio()` | Anywhere in Studio, including the Play server. |

`RunService:GetSystemInfo()` also has `IsServer`, `IsClient` and `IsStudio` fields.

Shared modules use this to split their behaviour:

```lua
local RunService = game:GetService("RunService")

local Inventory = {}

if RunService:IsServer() then
	function Inventory.Grant(clientId, item)
		print("granting", item, "to", clientId)
	end
end

return Inventory
```

## DataStoreService on the server

[DataStoreService](api/services/DataStoreService.md) works on both sides with the same API.
On the server, the data stays on the server machine, so keep anything players must not edit there.

| Where it runs | Data folder |
|---|---|
| Studio (Play, both client and server) | `MyGame/.shade/datastore/` |
| `shade_server` on a project folder | `MyGame/datastore/` |
| Compiled server | `MyGameServer/server/datastore/` |

- Values can be `nil`, booleans, finite numbers, strings, and tables of those (arrays, or tables with string keys).
- Store names, scopes and keys are at most 50 characters. A value can be up to 4,000,000 bytes.
- The last 10 versions of each key are kept.

```lua
local DataStoreService = game:GetService("DataStoreService")
local stats = DataStoreService:GetDataStore("ServerStats")

local starts = stats:IncrementAsync("starts", 1)
print("This server has started", starts, "times")

game:BindToClose(function()
	stats:SetAsync("lastShutdown", os.time())
end)
```

## EnvironmentService secrets

Secrets, such as API tokens, live encrypted in `environment.shadeenv` in the project.
Read them with [EnvironmentService](api/services/EnvironmentService.md).

### Editing secrets

Open **Settings > Environment**. Type a name and a value, pick a scope, and press **Set**.
Studio never shows a value again. You can change an entry's scope or remove it.

The first value you add creates a key in `.shade/environment.key`. Studio adds `.shade/` to the project's `.gitignore`.
Only the values are encrypted. Names and scopes are stored as plain text.

When Shade needs the key, it first reads the `SHADE_ENVIRONMENT_KEY` environment variable (the key as hex text), then `.shade/environment.key`.

### Scopes

| Scope | Visible to |
|---|---|
| `Client` | Client scripts only. |
| `Server` | Server scripts only. |
| `Both` | Client and server scripts. |

A name outside the current side's scope behaves as if it doesn't exist.

### API

| Method | Description |
|---|---|
| `GetAsync(name)` | Yields, then returns the decrypted value, or `nil` if there is no such name for this side. Raises an error if the key is missing or wrong. |
| `Has(name)` | `true` if the name exists for this side. |
| `GetNames()` | The names visible to this side. |

```lua
local EnvironmentService = game:GetService("EnvironmentService")

if EnvironmentService:Has("API_TOKEN") then
	local token = EnvironmentService:GetAsync("API_TOKEN")
	print("token length", #token)
end
```

### Secrets in builds

- The game build gets only `Client` and `Both` entries, and always gets the key. Anyone who has the game can read those values. Never put real secrets in `Client` or `Both`.
- The server build gets `Server` and `Both` entries. It only gets the key when **Ship environment key with server** is on in Settings > Compile. Otherwise, set `SHADE_ENVIRONMENT_KEY` on the machine that runs the server, using the text in `.shade/environment.key`.
- `shade_server` run on a project folder reads that folder's `environment.shadeenv` and key.

## Example: chat

A small chat. The server greets each client, announces joins and leaves, checks every message and relays it to everyone.

```
MyGame/scripts/
  Shared/
    ChatConfig.luau
  Server/
    Chat.luau
  Main/
    ChatClient.luau
```

`ChatConfig` is a ModuleScript in GameModuleService (Shared tree):

```lua
return {
	StreamName = "Chat",
	MaxLength = 200,
}
```

`Chat` is a Script in ServerScriptService (Server tree):

```lua
local NetworkingService = game:GetService("NetworkingService")
local ChatConfig = require(game:GetService("GameModuleService").ChatConfig)

local chat = NetworkingService:CreateStream({ Name = ChatConfig.StreamName, Mode = "Bidirectional" })
local names = {}

NetworkingService.ClientConnected:BindAction("join", function(client)
	local name = "Player" .. client.Id
	names[client.Id] = name
	chat:WriteTo(client, "Server", "Welcome, " .. name)
	chat:Write("Server", name .. " joined")
end)

NetworkingService.ClientDisconnected:BindAction("leave", function(client, reason, kind)
	local name = names[client.Id]
	names[client.Id] = nil
	if name then
		chat:Write("Server", name .. " left (" .. kind .. ")")
	end
end)

chat.OnData:BindAction("relay", function(...)
	local count = select("#", ...)
	local client = select(count, ...)
	local text = ...
	if count ~= 2 or type(text) ~= "string" or #text == 0 or #text > ChatConfig.MaxLength then
		client:Kick("Invalid chat message")
		return
	end
	chat:Write(names[client.Id], text)
end)
```

`ChatClient` is a Script in the `Main` scene's GameScriptService (Scene tree):

```lua
local NetworkingService = game:GetService("NetworkingService")
local UserInputService = game:GetService("UserInputService")
local ChatConfig = require(game:GetService("GameModuleService").ChatConfig)

local chat = NetworkingService:CreateStream({ Name = ChatConfig.StreamName, Mode = "Bidirectional" })

chat.OnData:BindAction("show", function(from, text)
	print(from .. ": " .. text)
end)

NetworkingService.Disconnected:BindAction("lost", function(reason, kind)
	warn("Disconnected (" .. kind .. "): " .. reason)
end)

UserInputService.InputBegan:BindAction("hello", function(input, processed)
	if not processed and input.KeyCode == Enum.KeyCode.H then
		chat:Write("Hello!")
	end
end)

chat:Write("I just joined")
```

Press **Play** in Studio. Output shows the welcome and join lines (in either order, see [Streams](#streams)), then your own message relayed by the server.
Press H to send "Hello!".
The first `Write` runs before the connection is accepted. It waits in the buffer and goes out once the server lets the client in.
