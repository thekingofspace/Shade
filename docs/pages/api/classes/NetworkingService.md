# NetworkingService

NetworkingService connects clients to a server and moves data between them. Deprecated: use ConnectionService.

- **Inherits:** [BaseInstance](BaseInstance.md) › [ServiceInstance](ServiceInstance.md) › **NetworkingService**
- **Service:** get it with `game:GetService("NetworkingService")`. Services can't be created, reparented, cloned or destroyed.
- **Scope:** Shared: game and server scripts. Each scene tree and the server tree has one.
- **Hidden:** Studio's Explorer doesn't show it.

**Deprecated.** NetworkingService was the first networking API and made choices that are hard to build on: one implicit connection, streams that both sides create by name, approval through a separate request object and the client passed last. It keeps working, but new code should use [ConnectionService](ConnectionService.md) and its [guide](../../connections.md#from-networkingservice). Both share the server's port. Servers can close a stream they created with `NetworkStream:Close(reason)`; clients' streams fire `Closed` (see the [NetworkingService reference](../services/NetworkingService.md#close)).

Data travels over named streams that both sides create. It exists on the client and on the server. See [Server](../../server.md) for running a server.

How a connection starts:

- In Studio, pressing Play starts a local server and connects the client to it.
- The player connects to `ServerAddress` when a scene loads, if the address is set and it is not connected yet.
- A client script can also call `Connect` itself.
- The standalone server listens on the address given with `--bind` (default `0.0.0.0:7777`).

The connection stays open across scene switches. Streams belong to the script runtime, so scripts in the new scene create them again.

In runtimes without networking, such as Studio plugins, the methods raise an error.

`ClientConnected` and `Connected` are the same event, and so are `ClientDisconnected` and `Disconnected`. On the server they pass the client first; on a client they do not. Use the `Client` names on the server and the short names on a client. See [signals](../signals.md) for binding.

Also has everything from [ServiceInstance](ServiceInstance.md): the properties, methods and events of ServiceInstance and the classes above it work on NetworkingService too. They are listed on those pages and not repeated here.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| ServerAddress | `string` | `""` | The `host:port` the player connects to when a scene loads. Empty means no automatic connection. Studio does not use it. |
| RequireApproval | `boolean` | `false` | Server setting. When true and nothing is bound to `ConnectionRequested`, new connections are denied. When false, they are accepted. |
| IsServer | `boolean` | `false` | True in the server runtime. *Read only.* *Not saved.* |
| IsConnected | `boolean` | `false` | On a client, true while the server has accepted this client. On the server, true while it is listening. *Read only.* *Not saved.* |

## Methods

| Method | Description |
| --- | --- |
| [CreateStream](#createstream)`(options: StreamOptions): NetworkStream` | Creates a stream, or returns the existing stream with the same name. |
| [GetStream](#getstream)`(name: string): NetworkStream?` | Returns the stream with this name, or `nil` if it has not been created. |
| [GetClients](#getclients)`(): { NetworkClient }` | On the server, returns the clients whose connection was accepted, sorted by `Id`. |
| [Connect](#connect)`(address: string, data: any?): ()` | Client only. |
| [Disconnect](#disconnect)`(): ()` | Client only. |
| [GetAddress](#getaddress)`(): string?` | On a client, returns the server address it connects to. |
| [Serialize](#serialize)`(value: any): buffer` | Encodes a value into a buffer, using the same format as streams. |
| [Deserialize](#deserialize)`(data: buffer): any` | Decodes a buffer made by `Serialize` back into a value. |

### CreateStream

```lua
NetworkingService:CreateStream(options: StreamOptions): NetworkStream
```

Creates a stream, or returns the existing stream with the same name. Both sides must create a stream with the same name to talk over it. Asking for an existing name with a different `Mode` raises an error. Data that arrives before the stream exists is held (up to 256 messages) and delivered once it is created.

```lua
local NetworkingService = game:GetService("NetworkingService")
local chat = NetworkingService:CreateStream({ Name = "Chat", Mode = "Bidirectional" })
```

### GetStream

```lua
NetworkingService:GetStream(name: string): NetworkStream?
```

Returns the stream with this name, or `nil` if it has not been created.

```lua
local NetworkingService = game:GetService("NetworkingService")
local chat = NetworkingService:GetStream("Chat")
if chat then
	chat:Write("hello")
end
```

### GetClients

```lua
NetworkingService:GetClients(): { NetworkClient }
```

On the server, returns the clients whose connection was accepted, sorted by `Id`.

```lua
local NetworkingService = game:GetService("NetworkingService")
print(#NetworkingService:GetClients(), "players online")
```

### Connect

```lua
NetworkingService:Connect(address: string, data: any?): ()
```

Client only. Starts connecting to `address` (`host:port`) in the background and returns at once. Any current connection is closed first. `data` is sent with the request; the server reads it as `ConnectionRequest.Data`. If the connection is lost later, the client keeps retrying with growing delays (up to 5 seconds) until it is closed, kicked or denied. Calling `Connect` on the server raises an error.

```lua
local NetworkingService = game:GetService("NetworkingService")
NetworkingService:Connect("127.0.0.1:7777", { Name = "Guest", Version = 3 })
NetworkingService.Connected:Wait()
print("joined")
```

### Disconnect

```lua
NetworkingService:Disconnect(): ()
```

Client only. Closes the connection and stops reconnecting. On the server it does nothing.

```lua
local NetworkingService = game:GetService("NetworkingService")
NetworkingService:Disconnect()
```

### GetAddress

```lua
NetworkingService:GetAddress(): string?
```

On a client, returns the server address it connects to. On the server, returns the address it listens on. Returns `nil` when there is no connection.

```lua
local NetworkingService = game:GetService("NetworkingService")
print(NetworkingService:GetAddress())
```

### Serialize

```lua
NetworkingService:Serialize(value: any): buffer
```

Encodes a value into a buffer, using the same format as streams. It accepts the [values you can send](../services/NetworkingService.md#values-you-can-send).

```lua
local NetworkingService = game:GetService("NetworkingService")
local bytes = NetworkingService:Serialize({ Score = 10, Spawn = Vector3.new(0, 5, 0) })
print(buffer.len(bytes))
```

### Deserialize

```lua
NetworkingService:Deserialize(data: buffer): any
```

Decodes a buffer made by `Serialize` back into a value.

```lua
local NetworkingService = game:GetService("NetworkingService")
local bytes = NetworkingService:Serialize({ 1, 2, 3 })
local copy = NetworkingService:Deserialize(bytes)
print(copy[3])
```

## Events

| Event | Handler receives | Description |
| --- | --- | --- |
| [ClientConnected](#clientconnected) | `client: NetworkClient` | Server. |
| [ClientDisconnected](#clientdisconnected) | `client: NetworkClient, reason: string, kind: DisconnectKind` | Server. |
| [ConnectionRequested](#connectionrequested) | `request: ConnectionRequest` | Server. |
| [Connected](#connected) | nothing | Client. |
| [Disconnected](#disconnected) | `reason: string, kind: DisconnectKind` | Client. |

### ClientConnected

```lua
NetworkingService.ClientConnected: GameBindableInput<NetworkClient>
```

The handler receives `client: NetworkClient`.

Server. Fires when a client's connection is accepted.

```lua
local NetworkingService = game:GetService("NetworkingService")
NetworkingService.ClientConnected:BindAction("welcome", function(client)
	print("client", client.Id, "joined")
end)
```

### ClientDisconnected

```lua
NetworkingService.ClientDisconnected: GameBindableInput<NetworkClient, string, DisconnectKind>
```

The handler receives `client: NetworkClient, reason: string, kind: DisconnectKind`.

Server. Fires when an accepted client leaves. It passes the client, a reason and a [DisconnectKind](../services/NetworkingService.md#disconnectkind).

```lua
local NetworkingService = game:GetService("NetworkingService")
NetworkingService.ClientDisconnected:BindAction("goodbye", function(client, reason, kind)
	print("client", client.Id, "left:", reason, kind)
end)
```

### ConnectionRequested

```lua
NetworkingService.ConnectionRequested: GameBindableInput<ConnectionRequest>
```

The handler receives `request: ConnectionRequest`.

Server. Fires when a client asks to join. Answer with `Accept` or `Deny` within 30 seconds. See [Connection approval](../services/NetworkingService.md#connection-approval).

```lua
local NetworkingService = game:GetService("NetworkingService")
NetworkingService.ConnectionRequested:BindAction("gate", function(request)
	local data = request.Data
	if type(data) == "table" and data.Version == 3 then
		request:Accept()
	else
		request:Deny("Please update the game")
	end
end)
```

### Connected

```lua
NetworkingService.Connected: GameBindableInput<()>
```

The handler receives no arguments.

Client. Fires when the server accepts this client. It fires again after an automatic reconnect.

```lua
local NetworkingService = game:GetService("NetworkingService")
NetworkingService.Connected:BindAction("online", function()
	print("connected to", NetworkingService:GetAddress())
end)
```

### Disconnected

```lua
NetworkingService.Disconnected: GameBindableInput<string, DisconnectKind>
```

The handler receives `reason: string, kind: DisconnectKind`.

Client. Fires when the connection ends. It passes a reason and a [DisconnectKind](../services/NetworkingService.md#disconnectkind).

```lua
local NetworkingService = game:GetService("NetworkingService")
NetworkingService.Disconnected:BindAction("offline", function(reason, kind)
	if kind == "Kicked" then
		warn("kicked:", reason)
	end
end)
```

## Connection approval

When a client connects, the server decides whether to let it in:

- If a script has bound `ConnectionRequested`, the request goes to that handler. The handler must call `Accept` or `Deny` within 30 seconds, or the client is denied.
- If nothing is bound, the server waits half a second after it starts, so scripts have time to bind. Then it accepts the client, or denies it when `RequireApproval` is true.

A client that is accepted fires `ClientConnected` on the server and `Connected` on the client.

## Values you can send

Streams, `Connect` data and `Serialize` accept: `nil`, booleans, numbers, strings, buffers, [Vector3](../datatypes.md#vector3), [CFrame](../datatypes.md#cframe), [Color3](../datatypes.md#color3), enum items, [Assets](../services/AssetService.md#asset), and tables of these. Tables can be nested up to 32 levels. Vector3, CFrame and Color3 are sent as 32-bit floats. Instances, functions and threads cannot be sent; trying raises an error. An Asset that arrives is added to the receiver's asset store with `Source` set to `"Network"`.

## Example

```lua
local NetworkingService = game:GetService("NetworkingService")
if NetworkingService.IsServer then
	print("running on the server")
end
```

## See also

- [NetworkingService guide](../services/NetworkingService.md)
- [Server-side code › NetworkingService](../../server.md#networkingservice)
