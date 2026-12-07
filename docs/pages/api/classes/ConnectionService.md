# ConnectionService

ConnectionService connects game clients to a server and moves data over channels.

- **Inherits:** [BaseInstance](BaseInstance.md) › [ServiceInstance](ServiceInstance.md) › **ConnectionService**
- **Service:** get it with `game:GetService("ConnectionService")`. Services can't be created, reparented, cloned or destroyed.
- **Scope:** Shared: game and server scripts. Each scene tree and the server tree has one.
- **Hidden:** Studio's Explorer doesn't show it.

It replaces the deprecated [NetworkingService](NetworkingService.md). Nothing happens until a script calls `Connect`: on the server it starts accepting players on the server's port and returns a `ServerConnection`; on a client it connects to an address and returns a `ClientConnection`. Channels, players, packets and every event live on those objects. The [Connections and channels guide](../../connections.md) walks through a full example, the [ConnectionService reference](../services/ConnectionService.md) lists every object and member, and [Connection protocol](../../connection-protocol.md) specifies the wire format for other languages.

ConnectionService exists on the client and on the server. In Studio it only connects during Play; in edit mode, plugins and the command bar, `Connect` and `Host` raise an error that says so.

Also has everything from [ServiceInstance](ServiceInstance.md): the properties, methods and events of ServiceInstance and the classes above it work on ConnectionService too. They are listed on those pages and not repeated here. ConnectionService adds no events of its own.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| IsServer | `boolean` | — | True in the server runtime: the standalone server, or the server side of Studio Play. *Luau only: not an instance property, so it isn't saved, shown in Properties or reported by `Changed`.* |
| IsAvailable | `boolean` | — | True when this runtime can connect: game scripts and server scripts while the game runs. *Luau only: not an instance property, so it isn't saved, shown in Properties or reported by `Changed`.* |

## Methods

| Method | Description |
| --- | --- |
| [Connect](#connect)`(options: HostOptions?): ServerConnection` | *Yields.* On the server, `Connect(options?)` starts the main endpoint on the server's own port (the `--bind` address of `shade_server`, or Studio Play's local server) and returns it as a `ServerConnection`; calling it again returns the same endpoint. |
| [Host](#host)`(port: number \| string, options: HostOptions?): ServerConnection` | Server only. |
| [CreatePacket](#createpacket)`(data: { [any]: any }): Packet` | Encodes a table once into a compact, immutable `Packet` that can be sent like any value. |
| [LoadPacket](#loadpacket)`(data: buffer): Packet` | Turns a buffer from `Packet:ToBuffer()` back into a `Packet`. |
| [GetConnections](#getconnections)`(): { ServerConnection \| ClientConnection }` | Returns the open connections this runtime made. |
| [GetServerAddress](#getserveraddress)`(): string` | Returns the address of the game's server: on a client, Studio Play's local server or the server a compiled game connects to; on the server, the main endpoint's address. |

### Connect

```lua
ConnectionService:Connect(options: HostOptions?): ServerConnection
```

*Yields.*

On the server, `Connect(options?)` starts the main endpoint on the server's own port (the `--bind` address of `shade_server`, or Studio Play's local server) and returns it as a `ServerConnection`; calling it again returns the same endpoint. `options` sets the [limits](../../connections.md#limits).

On a client, `Connect(address, options?)` connects to `address`, yields until the server admits this client and returns a `ClientConnection`. It raises an error when the server cannot be reached, refuses the join (with the server's reason) or does not answer within `Timeout` seconds. `options.Data` is sent with the join request; the server reads it in `PlayerJoining` and as `RemoteClient.Data`. With `options.Wait = false` it returns at once and `Connected` or `Disconnected` fires later.

```lua
local ConnectionService = game:GetService("ConnectionService")
if ConnectionService.IsServer then
	local server = ConnectionService:Connect()
	server.PlayerJoined:BindAction("hello", function(client)
		print(client.Data.Name, "joined")
	end)
else
	local connection = ConnectionService:Connect(ConnectionService:GetServerAddress(), { Data = { Name = "Guest" } })
	print("joined as", connection.ClientId)
end
```

### Host

```lua
ConnectionService:Host(port: number | string, options: HostOptions?): ServerConnection
```

Server only. Opens another endpoint on another port (a number, 0 for any free port) or address (a string such as `"0.0.0.0:7801"` or `"steam://lobby"`) and returns its `ServerConnection`. Every endpoint has its own players, channels, limits and events, so one server can run several lobbies. Endpoints close with `Close` or when the server stops.

```lua
local ConnectionService = game:GetService("ConnectionService")
local lobby = ConnectionService:Host(0, { MaxClients = 8 })
print("lobby listening on port", lobby.Port)
```

### CreatePacket

```lua
ConnectionService:CreatePacket(data: { [any]: any }): Packet
```

Encodes a table once into a compact, immutable `Packet` that can be sent like any value. The receiver calls `Deserialize` to get a copy of the table. Repeated strings are stored once.

```lua
local ConnectionService = game:GetService("ConnectionService")
local packet = ConnectionService:CreatePacket({ Owner = "Ann", Items = { { Name = "Sword" }, { Name = "Shield" } } })
print(packet.Size, packet:Deserialize().Items[2].Name)
```

### LoadPacket

```lua
ConnectionService:LoadPacket(data: buffer): Packet
```

Turns a buffer from `Packet:ToBuffer()` back into a `Packet`. Raises an error if the bytes are not a packet or use a newer packet format.

```lua
local ConnectionService = game:GetService("ConnectionService")
local saved = ConnectionService:CreatePacket({ Level = 3 }):ToBuffer()
print(ConnectionService:LoadPacket(saved):Deserialize().Level)
```

### GetConnections

```lua
ConnectionService:GetConnections(): { ServerConnection | ClientConnection }
```

Returns the open connections this runtime made.

```lua
local ConnectionService = game:GetService("ConnectionService")
for _, connection in ConnectionService:GetConnections() do
	print(connection.Address)
end
```

### GetServerAddress

```lua
ConnectionService:GetServerAddress(): string
```

Returns the address of the game's server: on a client, Studio Play's local server or the server a compiled game connects to; on the server, the main endpoint's address. Empty when there is none.

```lua
local ConnectionService = game:GetService("ConnectionService")
print(ConnectionService:GetServerAddress())
```

## Example

```lua
local ConnectionService = game:GetService("ConnectionService")
if ConnectionService.IsServer then
	local server = ConnectionService:Connect()
	local chat = server:OpenChannel({ Name = "Chat" })
	chat.Received:BindAction("relay", function(client, text)
		chat:BroadcastExcept(client, client.Id, text)
	end)
else
	local connection = ConnectionService:Connect(ConnectionService:GetServerAddress())
	local chat = connection:OpenChannel({ Name = "Chat" })
	chat.Received:BindAction("show", function(from, text)
		print(from, "says", text)
	end)
	chat:Send("hello")
end
```

## See also

- [ConnectionService guide](../services/ConnectionService.md)
