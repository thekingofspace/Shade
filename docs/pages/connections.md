# Connections and channels

`ConnectionService` connects game clients to a server and moves data over **channels**. It replaces [NetworkingService](api/services/NetworkingService.md), which still works but is deprecated. This guide walks through a server and a client; the [API reference](api/services/ConnectionService.md) lists every member, the [protocol page](connection-protocol.md) specifies the bytes on the wire, and [Extension hooks](extensions.md#connectionservice-from-rust) shows how Rust extensions (voice chat, Steam) plug in.

## Connect first

Nothing happens until a script calls `ConnectionService:Connect()`. It returns a **connection object**, and almost everything else is a method of that object:

- On the **server**, `Connect()` takes no address. It starts accepting ConnectionService clients on the server's own port (the `--bind` address of `shade_server`, or Studio Play's local server) and returns a `ServerConnection`.
- On a **client**, `Connect(address)` opens a connection to that server, waits until the server lets it in, and returns a `ClientConnection`. `ConnectionService:GetServerAddress()` returns the address of the game's own server (Studio Play's local server, or `NetworkingService.ServerAddress` in a compiled game).

```lua
local ConnectionService = game:GetService("ConnectionService")

if ConnectionService.IsServer then
	local server = ConnectionService:Connect()
	print("accepting players on", server.Address)
else
	local connection = ConnectionService:Connect(ConnectionService:GetServerAddress(), {
		Data = { Name = "Guest", Version = 3 },
	})
	print("joined as client", connection.ClientId)
end
```

In Studio, connections only exist during Play: in edit mode (the command bar, plugins) `Connect` raises an error that says so. Connections belong to the script runtime that made them: they close when the game stops or the client switches scenes (scripts in the new scene connect again), and the ports they listened on close with them.

## Players joining and leaving

A `ServerConnection` reports players through three events. `PlayerJoining` fires before the player is let in; kicking the player there refuses the join, and the client's `Connect` fails with the reason.

```lua
local ConnectionService = game:GetService("ConnectionService")
local server = ConnectionService:Connect({ MaxClients = 32 })

server.PlayerJoining:BindAction("gate", function(client, data)
	if type(data) ~= "table" or data.Version ~= 3 then
		client:Kick("Please update the game")
	end
end)

server.PlayerJoined:BindAction("welcome", function(client)
	print(client.Data.Name, "joined from", client.Address)
end)

server.PlayerLeaving:BindAction("goodbye", function(client, reason, code)
	print(client.Id, "left:", reason, code)
end)
```

A player is admitted on the frame after `PlayerJoining` handlers start, unless one of them called `Kick` before yielding. Kick a player at any later time with `client:Kick(reason)` or `server:Kick(client, reason)`; the player sees `Disconnected(reason, Enum.CloseReason.Kicked)`.

The client's connection reports its own state:

```lua
local ConnectionService = game:GetService("ConnectionService")
local connection = ConnectionService:Connect(ConnectionService:GetServerAddress())

connection.Disconnected:BindAction("offline", function(reason, code)
	warn("disconnected:", reason, code)
end)
print(connection.State, connection.Ping)
```

Connections do not reconnect by themselves. When `Disconnected` fires, call `Connect` again if you want to retry.

## Channels

Data travels over channels. The server opens a channel and decides its settings; clients join it by name. Channels are temporary: the server can close one at any time, and a client can leave.

```lua
local ConnectionService = game:GetService("ConnectionService")
local server = ConnectionService:Connect()

local chat = server:OpenChannel({
	Name = "Chat",
	Direction = Enum.ChannelDirection.Both,
	Reliability = Enum.ChannelReliability.Reliable,
	MaxMessageSize = 4096,
})

chat.ClientJoined:BindAction("hello", function(client)
	chat:SendTo(client, "Welcome", client.Data.Name)
end)

chat.Received:BindAction("relay", function(client, text)
	chat:BroadcastExcept(client, client.Data.Name, text)
end)

chat.Shutdown:BindAction("left", function(client, reason)
	print(client.Data.Name, "left the chat:", reason)
end)
```

```lua
local ConnectionService = game:GetService("ConnectionService")
local connection = ConnectionService:Connect(ConnectionService:GetServerAddress())

local chat = connection:OpenChannel({ Name = "Chat" })
chat.Received:BindAction("show", function(name, text)
	print(name, "says", text)
end)
chat.Shutdown:BindAction("closed", function(reason)
	print("the server closed the chat:", reason)
end)
chat:Send("hello everyone")
```

The options table:

| Option | Server | Client |
| --- | --- | --- |
| `Name` | Required. 1 to 128 bytes; unique per connection. | Required: the channel to join. |
| `Direction` | `Both` (default), `ClientToServer` or `ServerToClient`: who may send. | Optional. If given, the channel must have this direction. |
| `Reliability` | `Reliable` (default) or `Unreliable` (see below). | Optional. If given, the channel must have it. |
| `MaxMessageSize` | Largest message in bytes, 64 KiB by default, at most the connection's `MaxMessageSize` (1 MiB by default). | Optional. If given, the channel must allow at least this much. |
| `Timeout` | Not allowed. | Seconds to wait for the server to open the channel, 10 by default. |

Enum options also accept the item name as a string (`Direction = "ServerToClient"`). On a client, `OpenChannel` yields until the server answers, so it works even when the client asks before the server has opened the channel. It raises an error when the channel does not exist in time or does not match.

Sending:

- A client sends with `channel:Send(...)`.
- The server sends with `channel:SendTo(client, ...)`, `channel:Broadcast(...)` (every member) and `channel:BroadcastExcept(client, ...)`.
- `Received` fires with the values on a client, and with the sending client first on the server.

Ending a channel:

- `channel:Disconnect(reason)` on a client leaves the channel. The server's channel fires `Shutdown(client, reason, Enum.ChannelCloseReason.Left)`.
- `channel:Disconnect(reason)` on the server closes the channel for everyone. Each client's channel fires `Shutdown(reason, Closed)`.
- `channel:Remove(client, reason)` on the server removes one member. That client's channel fires `Shutdown(reason, Removed)`.
- `Disconnected(reason, code)` fires on any channel object when it stops working, for whatever reason, including its connection ending.

### Reliable and unreliable

Every channel shares the connection's ordered stream, so messages always arrive in order. **Reliable** messages are never dropped. **Unreliable** messages are dropped when a lot of data is already waiting to be sent to that player (more than 256 KiB), instead of piling up; use them for data that the next message replaces anyway, such as positions or voice.

## What you can send

`Send`, `SendTo`, `Broadcast`, `Connect`'s `Data` and packets accept any number of these values:

- `nil`, booleans, numbers, strings, buffers
- Vector2, Vector3, CFrame, Color3, UDim, UDim2, Rect, Ray, ColorSequence, NumberSequence
- enum items (built-in, extension and [Shade Script](shade-script.md) enums)
- [Assets](api/services/AssetService.md#asset)
- [Alloc buffers](api/alloc.md) (the receiver gets a new buffer with the same schema and contents; a view such as `player.Stats` arrives as its own buffer)
- [Packets](#packets)
- tables of all of the above, nested up to 32 levels; a table that contains itself is an error

Instances, functions and threads cannot be sent; trying raises an error that names the Instance. Send its name, a path or an id instead. Repeated strings (the keys of a list of records, for example) are only sent once per message, and whole numbers, Vector3s and CFrames without rotation use fewer bytes, so plain tables are already compact.

## Packets

`ConnectionService:CreatePacket(table)` encodes a table once into a compact, immutable `Packet`. Send it like any other value; the receiver gets a `Packet` back and calls `Deserialize()` for a fresh copy of the table. Packets store every repeated string once, so they suit large, structured data (inventories, map chunks) that you build once and send to many players or keep for later.

```lua
local ConnectionService = game:GetService("ConnectionService")
local packet = ConnectionService:CreatePacket({
	Owner = "Ann",
	Items = {
		{ Name = "Sword", Durability = 90, Tint = Color3.new(1, 0, 0) },
		{ Name = "Shield", Durability = 75, Tint = Color3.new(0, 0, 1) },
	},
})
print(packet.Size, "bytes")
local copy = packet:Deserialize()
print(copy.Items[2].Name)

local saved = packet:ToBuffer()
local loaded = ConnectionService:LoadPacket(saved)
print(loaded == packet)
```

`ToBuffer` and `LoadPacket` turn a packet into a buffer and back, for DataStores or files. The format is versioned: a packet from a newer engine that this one cannot read makes `LoadPacket` fail with a message naming the version.

## More than one endpoint: lobbies

`ConnectionService:Host(port)` opens another endpoint on a different port and returns another `ServerConnection`. Each endpoint has its own players, channels, limits, join and leave events and kicks, so one server process can run several lobbies or matches side by side.

```lua
local ConnectionService = game:GetService("ConnectionService")

local function startLobby(port, name)
	local lobby = ConnectionService:Host(port, { MaxClients = 8 })
	local match = lobby:OpenChannel({ Name = "Match" })
	lobby.PlayerJoined:BindAction("join", function(client)
		match:Broadcast(name, "player joined", client.Id)
	end)
	return lobby
end

local red = startLobby(7801, "Red")
local blue = startLobby(7802, "Blue")
print(red.Port, blue.Port)

task.delay(600, function()
	red:Close("The match is over")
end)
```

`Host(0)` picks a free port (read it from `Port`). `Host` also takes an address (`"0.0.0.0:7801"`, or `"steam://lobby"` when an extension provides that [transport](extensions.md#networking)). `Close(reason)` kicks the endpoint's players with `Enum.CloseReason.ServerShutdown` and frees the port; endpoints also close when the server stops.

## Limits

The server protects itself from clients that send too much. The second argument of server `Connect` and of `Host` sets the limits:

| Option | Default | Meaning |
| --- | --- | --- |
| `MaxClients` | 256 | Players on this endpoint; more are refused with `ServerFull`. |
| `MaxChannels` | 256 | Channels the server may open on this endpoint. |
| `MaxChannelsPerClient` | 64 | Channels one player may be in. |
| `MaxMessageSize` | 1 MiB | The largest message any channel on the endpoint may allow. |
| `MaxBytesPerSecond` | 1 MiB | Data read from one player per second (twice that in a burst). |
| `MaxMessagesPerSecond` | 1000 | Frames read from one player per second (twice that in a burst). |
| `JoinTimeout` | 30 | Seconds a player may wait in `PlayerJoining`. |
| `Timeout` | 15 | Seconds without hearing from a player before it is dropped with `Timeout`. |

A player over the rate limits is not dropped: the server stops reading from it until it is back under the limit, which slows its sends down. A player whose messages pile up faster than the server's scripts take them is kicked with `Flooded`, and one that does not read what the server sends is kicked with `Congested`. A message larger than its channel allows is an error on the sender's side, and a client that sends one anyway is kicked with `ProtocolError`.

## From NetworkingService

| NetworkingService | ConnectionService |
| --- | --- |
| Automatic connection on Play and from `ServerAddress` | `Connect()` on the server, `Connect(address)` on a client |
| `ConnectionRequested`, `ClientConnected` | `PlayerJoining` (kick to refuse), `PlayerJoined` |
| `ClientDisconnected`, `Disconnected` | `PlayerLeaving`, `ClientConnection.Disconnected` |
| `CreateStream` on both sides with the same name | `OpenChannel`: the server opens, clients join |
| `stream:Write`, `stream:WriteTo` | `channel:Send`, `SendTo`, `Broadcast`, `BroadcastExcept` |
| `stream.OnData(..., client)` | `channel.Received(client, ...)` (client first) |
| `stream:Close()` | `channel:Disconnect()`, `channel:Remove(client)` |
| `Serialize`/`Deserialize` | `CreatePacket`/`Packet:Deserialize`, `ToBuffer`/`LoadPacket` |
| One server port | `Host(port)` for more endpoints |

Both services share the server's port, so a game can move one system at a time.
