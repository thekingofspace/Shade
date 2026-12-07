# ConnectionService

ConnectionService connects game clients to a server and moves data over channels. It replaces the deprecated [NetworkingService](NetworkingService.md). It exists on the client and on the server and is hidden in the Explorer. Start with the [Connections and channels guide](../../connections.md); the wire format is in [Connection protocol](../../connection-protocol.md).

Almost everything happens on objects that `Connect` and `Host` return:

| Object | Made by | What it is |
| --- | --- | --- |
| [ServerConnection](#serverconnection) | server `Connect()`, `Host(port)` | One listening endpoint with its own players and channels. |
| [ClientConnection](#clientconnection) | client `Connect(address)` | This client's link to a server. |
| [ServerChannel](#serverchannel) | `ServerConnection:OpenChannel` | A channel the server hosts. |
| [ClientChannel](#clientchannel) | `ClientConnection:OpenChannel` | This client's membership in a server channel. |
| [RemoteClient](#remoteclient) | events and lists on the server | One player connected to a ServerConnection. |
| [Packet](#packet) | `CreatePacket`, `LoadPacket`, received values | A table encoded once into compact bytes. |

The same object is returned each time for the same connection, channel or player, so they work as table keys and compare with `==`.

In Studio edit mode, plugins and the command bar, `Connect` and `Host` raise an error that explains that ConnectionService only connects while the game runs.

## Properties

| Name | Type | Description |
| --- | --- | --- |
| IsServer | boolean | True in the server runtime (the standalone server, or the server side of Studio Play). Read-only. |
| IsAvailable | boolean | True when this runtime can connect: game and server scripts while the game runs. Read-only. |

## Methods

### Connect

```lua
ConnectionService:Connect(options: HostOptions?): ServerConnection
ConnectionService:Connect(address: string, options: ConnectOptions?): ClientConnection
```

On the **server**, starts the main endpoint on the server's own port (the one `shade_server --bind` or Studio Play listens on) and returns it. Calling it again returns the same open ServerConnection. Passing an address on the server raises an error that points to `Host`.

On a **client**, connects to `address` (`host:port`, or `scheme://...` for an extension [transport](../../extensions.md#networking)), waits until the server admits this client and returns the ClientConnection. It raises an error if the server cannot be reached, refuses the join (the error includes the server's reason, such as a kick in `PlayerJoining`) or does not answer within `Timeout`. With `Wait = false` it returns at once with `State = Connecting`; `Connected` or `Disconnected` fires later.

`ConnectOptions`:

| Field | Type | Default | Description |
| --- | --- | --- | --- |
| Data | any | nil | Sent with the join request. The server reads it as the second argument of `PlayerJoining` and as `RemoteClient.Data`. Up to 64 KiB. |
| Timeout | number | 10 | Seconds to wait for the server. |
| Wait | boolean | true | Whether `Connect` yields until the client is admitted. |

`HostOptions` are listed under [Limits](../../connections.md#limits).

```lua
local ConnectionService = game:GetService("ConnectionService")
if ConnectionService.IsServer then
	local server = ConnectionService:Connect({ MaxClients = 16 })
	print("listening on", server.Address)
else
	local connection = ConnectionService:Connect(ConnectionService:GetServerAddress(), { Data = { Name = "Guest" } })
	print("client id", connection.ClientId)
end
```

### Host

```lua
ConnectionService:Host(port: number | string, options: HostOptions?): ServerConnection
```

Server only. Opens another endpoint and returns it. A number listens on that port (0 picks a free one) on the same interface as the server's main port; a string is a full address such as `"0.0.0.0:7801"` or `"steam://lobby-2"`. Each endpoint has its own players, channels, limits and events. It raises an error if the port is in use or the transport cannot host.

```lua
local ConnectionService = game:GetService("ConnectionService")
local lobby = ConnectionService:Host(0, { MaxClients = 8 })
print("lobby on port", lobby.Port)
```

### CreatePacket

```lua
ConnectionService:CreatePacket(data: { [any]: any }): Packet
```

Encodes a table into a [Packet](#packet). The table may hold anything a channel can send. Raises an error for Instances, functions, cyclic tables and nesting deeper than 32 levels.

```lua
local ConnectionService = game:GetService("ConnectionService")
local packet = ConnectionService:CreatePacket({ Score = 10, Spawn = Vector3.new(0, 5, 0) })
print(packet.Size)
```

### LoadPacket

```lua
ConnectionService:LoadPacket(data: buffer): Packet
```

Turns a buffer made by `Packet:ToBuffer()` back into a Packet. Raises an error if the bytes are not a packet or use a packet format version this engine cannot read.

```lua
local ConnectionService = game:GetService("ConnectionService")
local packet = ConnectionService:CreatePacket({ Level = 4 })
print(ConnectionService:LoadPacket(packet:ToBuffer()):Deserialize().Level)
```

### GetConnections

```lua
ConnectionService:GetConnections(): { ServerConnection | ClientConnection }
```

Returns the open connections this runtime made.

```lua
local ConnectionService = game:GetService("ConnectionService")
print(#ConnectionService:GetConnections(), "open connections")
```

### GetServerAddress

```lua
ConnectionService:GetServerAddress(): string
```

Returns the address of the game's server: on a client, Studio Play's local server or the server a compiled game connects to (`NetworkingService.ServerAddress`); on the server, the main endpoint's address. Returns an empty string when there is none.

```lua
local ConnectionService = game:GetService("ConnectionService")
local connection = ConnectionService:Connect(ConnectionService:GetServerAddress())
```

## ServerConnection

### Properties

| Name | Type | Description |
| --- | --- | --- |
| Address | string | The address it listens on, such as `127.0.0.1:7777`. |
| Port | number? | The TCP port, or nil for an extension transport. |
| IsOpen | boolean | False after `Close` or when the server stopped. |
| IsMain | boolean | True for the endpoint from `Connect()`, false for `Host` endpoints. |

### Methods

| Method | Description |
| --- | --- |
| `OpenChannel(options: ChannelOptions): ServerChannel` | Opens a channel. Raises an error if a channel with that name is open on this endpoint or `MaxChannels` is reached. Options are listed in the [guide](../../connections.md#channels). |
| `GetChannel(name: string): ServerChannel?` | The open channel with that name. |
| `GetChannels(): { ServerChannel }` | Every open channel, oldest first. |
| `GetClients(): { RemoteClient }` | Every admitted player, by `Id`. |
| `GetClient(id: number): RemoteClient?` | The admitted player with that id. |
| `Kick(client: RemoteClient, reason: string?): boolean` | Same as `client:Kick(reason)`. |
| `Close(reason: string?)` | Stops listening, kicks every player with `ServerShutdown` and closes every channel. |

### Events

| Event | Arguments | Fires when |
| --- | --- | --- |
| PlayerJoining | `client: RemoteClient, data: any` | A player asks to join. Kick it here to refuse. It is admitted on the next frame otherwise. |
| PlayerJoined | `client: RemoteClient` | A player was admitted. |
| PlayerLeaving | `client: RemoteClient, reason: string, code: Enum.CloseReason` | An admitted player left, was kicked, timed out or lost the connection. |
| Closed | `reason: string` | The endpoint closed. |

```lua
local ConnectionService = game:GetService("ConnectionService")
local server = ConnectionService:Connect()
server.PlayerLeaving:BindAction("log", function(client, reason, code)
	print(client.Id, reason, code)
end)
```

## ClientConnection

### Properties

| Name | Type | Description |
| --- | --- | --- |
| Address | string | The address it connected to. |
| ClientId | number? | The id the server gave this client; nil while connecting. |
| State | Enum.ConnectionState | `Connecting`, `Connected` or `Disconnected`. |
| IsConnected | boolean | `State == Connected`. |
| Ping | number | Round-trip time in seconds, measured every 2 seconds; 0 until known. |

### Methods

| Method | Description |
| --- | --- |
| `OpenChannel(options: ChannelOptions): ClientChannel` | Joins a server channel. Yields until the server answers, waiting up to `Timeout` (10 s) for the server to open it. Raises an error when it does not exist in time or does not match `Direction`, `Reliability` or `MaxMessageSize`. |
| `GetChannel(name: string): ClientChannel?` | A channel this client is in. |
| `GetChannels(): { ClientChannel }` | Every channel this client is in. |
| `Disconnect(reason: string?)` | Closes the connection. |

### Events

| Event | Arguments | Fires when |
| --- | --- | --- |
| Connected | none | The server admitted this client (useful with `Wait = false`). |
| Disconnected | `reason: string, code: Enum.CloseReason` | The connection ended for any reason, including `Disconnect`. |
| StateChanged | `state: Enum.ConnectionState` | `State` changed. |

## ServerChannel

### Properties

| Name | Type | Description |
| --- | --- | --- |
| Name | string | The channel's name. |
| Id | number | The id the protocol uses. |
| Direction | Enum.ChannelDirection | Who may send. |
| Reliability | Enum.ChannelReliability | Whether messages may be dropped under load. |
| MaxMessageSize | number | The largest message in bytes. |
| IsOpen | boolean | False after `Disconnect` or when the endpoint closed. |
| Connection | ServerConnection | The endpoint it belongs to. |

### Methods

| Method | Description |
| --- | --- |
| `SendTo(client: RemoteClient, ...: any)` | Sends the values to one member. |
| `Broadcast(...: any): number` | Sends to every member; returns how many it was queued for. |
| `BroadcastExcept(except: RemoteClient, ...: any): number` | Sends to every member but one. |
| `GetMembers(): { RemoteClient }` | The players in the channel. |
| `HasMember(client: RemoteClient): boolean` | Whether the player is in the channel. |
| `Remove(client: RemoteClient, reason: string?): boolean` | Removes one player; its channel fires `Shutdown(reason, Removed)`. |
| `Disconnect(reason: string?)` | Closes the channel for everyone; clients' channels fire `Shutdown(reason, Closed)`. |

`Send` raises an error on the server, to point you to `SendTo` and `Broadcast`. Sending on a `ClientToServer` channel, or a message larger than `MaxMessageSize`, raises an error.

### Events

| Event | Arguments | Fires when |
| --- | --- | --- |
| Received | `client: RemoteClient, ...: any` | A member sent values. |
| ClientJoined | `client: RemoteClient` | A player joined the channel. |
| Shutdown | `client: RemoteClient, reason: string, code: Enum.ChannelCloseReason` | A player left the channel: `Left` when it disconnected the channel, `ConnectionClosed` when it left the server. |
| Disconnected | `reason: string, code: Enum.ChannelCloseReason` | The channel closed (`Disconnect`, or the endpoint closed). |

## ClientChannel

### Properties

The same as [ServerChannel](#serverchannel), with `Connection: ClientConnection`.

### Methods

| Method | Description |
| --- | --- |
| `Send(...: any): boolean` | Sends the values to the server. Returns false when an unreliable message was dropped because the connection is busy. Raises an error on a `ServerToClient` channel, for a message over `MaxMessageSize`, for values that cannot be sent, or when more than 8 MiB is already waiting. |
| `Disconnect(reason: string?)` | Leaves the channel; the server's channel fires `Shutdown(client, reason, Left)`. |

### Events

| Event | Arguments | Fires when |
| --- | --- | --- |
| Received | `...: any` | The server sent values. |
| Shutdown | `reason: string, code: Enum.ChannelCloseReason` | The server closed the channel (`Closed`) or removed this client (`Removed`). |
| Disconnected | `reason: string, code: Enum.ChannelCloseReason` | The channel stopped working for any reason: `Shutdown`, `Disconnect` (`Left`) or the connection ending (`ConnectionClosed`). |

Messages that arrive before anything is bound to `Received` are kept (up to 256 per channel) and delivered when a handler is bound.

## RemoteClient

| Member | Description |
| --- | --- |
| `Id: number` | Unique on its endpoint; never 0. |
| `Address: string` | The player's address, as the transport reports it. |
| `Data: any` | The `Data` the player passed to `Connect`, decoded again on each read. |
| `IsConnected: boolean` | False once the player left. |
| `Ping: number` | Round-trip time in seconds; 0 until known. |
| `Connection: ServerConnection` | The endpoint the player is on. |
| `Kick(reason: string?): boolean` | Removes the player. Before it is admitted (in `PlayerJoining`) this refuses the join with `Rejected`; afterwards it kicks with `Kicked`. |
| `GetChannels(): { ServerChannel }` | The channels the player is in. |

## Packet

| Member | Description |
| --- | --- |
| `Size: number` | Encoded size in bytes. `#packet` is the same. |
| `Version: number` | The packet format version (1). |
| `Deserialize(): any` | Decodes a fresh copy of the table. Packets nested inside stay Packets. |
| `ToBuffer(): buffer` | The encoded bytes, for `LoadPacket`, DataStores or files. |

Two packets are `==` when their bytes are equal. Packets are immutable and can be sent any number of times.

## Enums

| Enum | Items |
| --- | --- |
| ChannelDirection | `Both`, `ClientToServer`, `ServerToClient` |
| ChannelReliability | `Reliable`, `Unreliable` |
| ConnectionState | `Connecting`, `Connected`, `Disconnected` |
| CloseReason | `Closed`, `Kicked`, `Rejected`, `ServerShutdown`, `ProtocolError`, `VersionMismatch`, `Timeout`, `Flooded`, `ServerFull`, `NotHosting`, `Congested`, `Lost` |
| ChannelCloseReason | `Closed`, `Removed`, `Left`, `ConnectionClosed`, `NotFound`, `Mismatch`, `Limit` |

The meaning of each code is in the [protocol reference](../../connection-protocol.md#closing).
