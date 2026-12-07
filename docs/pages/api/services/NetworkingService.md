# NetworkingService

> **Deprecated.** NetworkingService was the first networking API and made choices that are hard to build on: one implicit connection, streams that both sides create by name, approval through a separate request object and the client passed last. It keeps working, but new code should use [ConnectionService](ConnectionService.md) (see [Connections and channels](../../connections.md#from-networkingservice) for the mapping). Both share the server's port, so a game can move over one system at a time.

NetworkingService connects clients to a server and moves data between them. Data travels over named streams that both sides create. It exists on the client and on the server. See [Server](../../server.md) for running a server.

How a connection starts:

- In Studio, pressing Play starts a local server and connects the client to it.
- The player connects to `ServerAddress` when a scene loads, if the address is set and it is not connected yet.
- A client script can also call `Connect` itself.
- The standalone server listens on the address given with `--bind` (default `0.0.0.0:7777`).

The connection stays open across scene switches. Streams belong to the script runtime, so scripts in the new scene create them again.

In runtimes without networking, such as Studio plugins, the methods raise an error.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| ServerAddress | string | `""` | The `host:port` the player connects to when a scene loads. Empty means no automatic connection. Studio does not use it. |
| RequireApproval | boolean | `false` | Server setting. When true and nothing is bound to `ConnectionRequested`, new connections are denied. When false, they are accepted. |
| IsServer | boolean | read-only | True in the server runtime. |
| IsConnected | boolean | read-only | On a client, true while the server has accepted this client. On the server, true while it is listening. |

```lua
local NetworkingService = game:GetService("NetworkingService")
if NetworkingService.IsServer then
	print("running on the server")
end
```

## Connection approval

When a client connects, the server decides whether to let it in:

- If a script has bound `ConnectionRequested`, the request goes to that handler. The handler must call `Accept` or `Deny` within 30 seconds, or the client is denied.
- If nothing is bound, the server waits half a second after it starts, so scripts have time to bind. Then it accepts the client, or denies it when `RequireApproval` is true.

A client that is accepted fires `ClientConnected` on the server and `Connected` on the client.

## Values you can send

Streams, `Connect` data and `Serialize` accept: `nil`, booleans, numbers, strings, buffers, [Vector3](../datatypes.md#vector3), [CFrame](../datatypes.md#cframe), [Color3](../datatypes.md#color3), enum items, [Assets](AssetService.md#asset), and tables of these. Tables can be nested up to 32 levels. Vector3, CFrame and Color3 are sent as 32-bit floats. Instances, functions and threads cannot be sent; trying raises an error. An Asset that arrives is added to the receiver's asset store with `Source` set to `"Network"`.

## Methods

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

Encodes a value into a buffer, using the same format as streams. It accepts the [values you can send](#values-you-can-send).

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

`ClientConnected` and `Connected` are the same event, and so are `ClientDisconnected` and `Disconnected`. On the server they pass the client first; on a client they do not. Use the `Client` names on the server and the short names on a client. See [signals](../signals.md) for binding.

### ClientConnected

```lua
NetworkingService.ClientConnected: GameBindableInput<NetworkClient>
```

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

Server. Fires when an accepted client leaves. It passes the client, a reason and a [DisconnectKind](#disconnectkind).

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

Server. Fires when a client asks to join. Answer with `Accept` or `Deny` within 30 seconds. See [Connection approval](#connection-approval).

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

Client. Fires when the connection ends. It passes a reason and a [DisconnectKind](#disconnectkind).

```lua
local NetworkingService = game:GetService("NetworkingService")
NetworkingService.Disconnected:BindAction("offline", function(reason, kind)
	if kind == "Kicked" then
		warn("kicked:", reason)
	end
end)
```

## DisconnectKind

A string that says why a connection ended.

| Value | Meaning |
| --- | --- |
| `"Denied"` | The server denied the connection request. |
| `"Kicked"` | The server kicked the client. |
| `"Lost"` | The connection dropped. A client keeps retrying after this. The server also reports a client that closed its own connection as `"Lost"`. |
| `"Closed"` | The client's connection was closed on the client side. |

## NetworkClient

A client as seen by the server. While a script holds on to a client, every event and `GetClients()` hand back that same object, so it works as a table key (`scores[client]`). Two NetworkClient values with the same `Id` are also equal with `==`.

| Name | Type | Description |
| --- | --- | --- |
| Id | number | The client's id on this server. |

### Kick

```lua
NetworkClient:Kick(reason: string?): ()
```

Server only. Disconnects the client. The reason defaults to `"Kicked by the server"`. The client sees `Disconnected` with the kind `"Kicked"`.

```lua
local NetworkingService = game:GetService("NetworkingService")
for _, client in NetworkingService:GetClients() do
	client:Kick("Server restarting")
end
```

## ConnectionRequest

A pending connection, passed to `ConnectionRequested`.

| Name | Type | Description |
| --- | --- | --- |
| Client | [NetworkClient](#networkclient) | The client asking to join. |
| Data | any | The value the client passed to `Connect`, or `nil`. |
| Decided | boolean | True once the request was accepted, denied or timed out. |

### Accept

```lua
ConnectionRequest:Accept(): ()
```

Lets the client in. `ClientConnected` fires. Answering a request twice raises an error.

```lua
local NetworkingService = game:GetService("NetworkingService")
NetworkingService.ConnectionRequested:BindAction("open", function(request)
	request:Accept()
end)
```

### Deny

```lua
ConnectionRequest:Deny(reason: string?): ()
```

Turns the client away. The reason defaults to `"Connection denied"`. The client sees `Disconnected` with the kind `"Denied"`. Answering a request twice raises an error.

```lua
local NetworkingService = game:GetService("NetworkingService")
NetworkingService.ConnectionRequested:BindAction("closed", function(request)
	request:Deny("The server is full")
end)
```

## StreamOptions

The table passed to `CreateStream`.

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Name | string | required | The stream's name. Both sides use the same name. |
| Mode | string or [Enum.StreamMode](../enums.md#streammode) | `Bidirectional` | Who may write. `"Bidirectional"`, `"ClientToServer"` or `"ServerToClient"`. |
| BufferSize | number | `4096` | Bytes of queued data that make the stream send early. |

## NetworkStream

A named channel between the client and the server.

| Name | Type | Description |
| --- | --- | --- |
| Name | string | The stream's name. |
| Mode | [Enum.StreamMode](../enums.md#streammode) | `Bidirectional`: both sides write and receive. `ClientToServer`: clients write, the server receives. `ServerToClient`: the server writes, clients receive. |
| BufferSize | number | Bytes of queued data that make the stream send early. |
| IsClosed | boolean | True after the server closed the stream. |

Writes are queued and sent at the end of the frame, or sooner when the queue reaches `BufferSize` bytes. While there is no connection, data waits in the queue. A stream refuses new writes once 16 MB is waiting. Writing from a side the mode does not allow raises an error.

### Write

```lua
NetworkStream:Write(...: any): ()
```

Sends the values as one message. From a client it goes to the server. From the server it goes to every client. The receiver reads at most 256 values from a message, so keep messages below that.

```lua
local NetworkingService = game:GetService("NetworkingService")
local chat = NetworkingService:CreateStream({ Name = "Chat" })
chat:Write("hello", 42, Vector3.new(1, 2, 3))
```

### WriteTo

```lua
NetworkStream:WriteTo(client: NetworkClient, ...: any): ()
```

Server only. Sends the values to one client.

```lua
local NetworkingService = game:GetService("NetworkingService")
local notices = NetworkingService:CreateStream({ Name = "Notice", Mode = "ServerToClient" })
NetworkingService.ClientConnected:BindAction("greet", function(client)
	notices:WriteTo(client, "Welcome!")
end)
```

### Flush

```lua
NetworkStream:Flush(): ()
```

Sends the queued messages now instead of at the end of the frame.

```lua
local NetworkingService = game:GetService("NetworkingService")
local positions = NetworkingService:CreateStream({ Name = "Positions", Mode = "ClientToServer" })
positions:Write(workspace.CurrentCamera.CFrame)
positions:Flush()
```

### OnData

```lua
NetworkStream.OnData: GameBindableInput<...any>
```

Fires once for each message that arrives, with the values that were written. On the server, the sending [NetworkClient](#networkclient) is added as the last argument.

```lua
local NetworkingService = game:GetService("NetworkingService")
local chat = NetworkingService:CreateStream({ Name = "Chat" })

chat.OnData:BindAction("relay", function(text, client)
	print("client", client.Id, "says", text)
	chat:Write(text)
end)
```

### Close

```lua
NetworkStream:Close(reason: string?): ()
```

Server only. Closes a stream the server created, so it can be used as a temporary channel (a match, a lobby chat). Queued data is dropped, every client's stream with that name fires [Closed](#closed) with the reason and refuses further writes, and the stream is forgotten: `CreateStream` with the same name later makes a new one, and clients create theirs again. Calling it on a client raises an error.

```lua
local NetworkingService = game:GetService("NetworkingService")
local match = NetworkingService:CreateStream({ Name = "Match42", Mode = "ServerToClient" })
match:Write("round started")
task.delay(300, function()
	match:Close("The match is over")
end)
```

### Closed

```lua
NetworkStream.Closed: GameBindableInput<string>
```

Fires with the reason when the server closes the stream, on the server and on every client that created it.

```lua
local NetworkingService = game:GetService("NetworkingService")
local match = NetworkingService:CreateStream({ Name = "Match42", Mode = "ServerToClient" })
match.Closed:BindAction("over", function(reason)
	print("match stream closed:", reason)
end)
```
