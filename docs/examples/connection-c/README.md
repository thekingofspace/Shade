# C client for ConnectionService

`client.c` connects to a Shade server with the C library from `crates/shade_net_ffi`, joins a channel, sends a tuple (a string, a number, a Vector3, an EnumItem and a Packet) and prints what comes back as JSON. The protocol is specified in [Connection protocol](../../pages/connection-protocol.md).

## Build

From the engine root:

```sh
cargo build -p shade_net_ffi --release
cc docs/examples/connection-c/client.c -Icrates/shade_net_ffi/include -Ltarget/release -lshade_net_c -o target/release/shade_c_client
```

On Windows (MinGW), link the import library instead and keep `shade_net_c.dll` next to the program:

```sh
cargo build -p shade_net_ffi --release --target x86_64-pc-windows-gnu
x86_64-w64-mingw32-gcc docs/examples/connection-c/client.c -Icrates/shade_net_ffi/include target/x86_64-pc-windows-gnu/release/shade_net_c.dll.lib -o shade_c_client.exe
```

## Run

Against the protocol's own echo server:

```sh
cargo run -p shade_net --example echo_server -- 127.0.0.1:7800
LD_LIBRARY_PATH=target/release target/release/shade_c_client 127.0.0.1:7800 Echo 1
```

Against a Shade game server: the server script must call `ConnectionService:Connect()` and open the channel, for example

```lua
local ConnectionService = game:GetService("ConnectionService")
local server = ConnectionService:Connect()
local chat = server:OpenChannel({ Name = "Chat" })
chat.Received:BindAction("echo", function(client, ...)
	print("from", client.Id, client.Data.Name, ...)
	chat:SendTo(client, "echo", ...)
end)
```

then

```sh
cargo run -p shade_server -- <project> --bind 127.0.0.1:7777
LD_LIBRARY_PATH=target/release target/release/shade_c_client 127.0.0.1:7777 Chat 1
```

The client's join data (`{ Name = "CClient", Language = "C" }`) shows up on the server as `client.Data`.

## Python

`client.py` does the same from Python with `ctypes`, building tuples from JSON through `shade_net_tuple_from_json` (typed values are tagged objects such as `{"$Vector3": [1, 2, 3]}`):

```sh
SHADE_NET_LIBRARY=target/release/libshade_net_c.so python3 docs/examples/connection-c/client.py 127.0.0.1:7777 Chat
```

C# works the same way through `DllImport("shade_net_c")` with the functions and the `ShadeNetEvent` layout from `shade_net.h`.
