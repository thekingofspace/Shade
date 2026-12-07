# Connection protocol

This page specifies the wire protocol behind [ConnectionService](connections.md), version **1**. It is everything you need to write a client or server in another language: framing, handshake, channels, value encoding, packets, keepalive and close codes. Shade's own implementation is the standalone Rust crate `crates/shade_net` (no Bevy, no Luau), which the engine uses; `crates/shade_net_ffi` wraps it in a C ABI (see [Other languages](#other-languages)).

All multi-byte numbers are little-endian. "Client" is the side that opens the connection, "server" the side that accepts it.

## Transport

The protocol runs over any reliable, ordered byte stream: TCP by default, or whatever a Shade [network transport](extensions.md#networking) provides (`steam://...` and so on). It never relies on message boundaries of the transport.

A Shade server's main port is shared with the deprecated NetworkingService protocol. The server tells them apart by the first four bytes (see [Preamble](#preamble)); a client of this protocol never needs to care.

## Primitive types

| Name | Encoding |
| --- | --- |
| `u8` | One byte. |
| `varint` | Unsigned LEB128: 7 bits per byte, low bits first, high bit set on every byte except the last. At most 10 bytes (64 bits); the tenth byte may only be `0x00` or `0x01`. Fields documented as 32-bit must reject larger values. |
| `zigzag` | A signed 64-bit integer `n` stored as the varint `(n << 1) ^ (n >> 63)`. |
| `f32`, `f64` | IEEE 754, little-endian. |
| `bytes` | `varint` length, then that many bytes. |
| `string` | `bytes` holding UTF-8. Receivers reject invalid UTF-8 in protocol strings (names and reasons). |

## Preamble

Right after the transport opens, the client sends the four bytes `53 48 43 50` (ASCII `SHCP`). The server sends no preamble; its first frame is `WELCOME` or `CLOSE`.

A server that is listening but whose game has not started ConnectionService yet answers with `CLOSE` code 9 (`NotHosting`).

## Frames

After the preamble, both directions are a sequence of frames:

```text
frame  = length:varint  body:length bytes
body   = kind:u8  fields...
```

`length` counts the body (kind byte included) and is never 0. The receiver closes the connection with code 4 (`ProtocolError`) when a frame is longer than it allows: a server allows `MaxMessageSize + 32` bytes (1 MiB + 32 by default), a client allows the `max_frame` the server sent in `WELCOME`. `HELLO` may be at most 65 568 bytes.

| Kind | Name | Direction | Fields |
| --- | --- | --- | --- |
| 1 | `HELLO` | client → server | `max_version:varint` `min_version:varint` `data:bytes` |
| 2 | `WELCOME` | server → client | `version:varint` `client_id:varint` `max_frame:varint` `max_channels:varint` `ping_interval_ms:varint` `timeout_ms:varint` |
| 3 | `CLOSE` | both | `code:varint` `reason:string` |
| 4 | `PING` | both | `nonce:varint` |
| 5 | `PONG` | both | `nonce:varint` |
| 16 | `OPEN` | client → server | `request:varint` `name:string` `direction:u8` `reliability:u8` `max_message:varint` `wait_ms:varint` |
| 17 | `OPENED` | server → client | `request:varint` `channel:varint` `direction:u8` `reliability:u8` `max_message:varint` |
| 18 | `REJECT` | server → client | `request:varint` `code:varint` `reason:string` |
| 19 | `LEAVE` | client → server | `channel:varint` `reason:string` |
| 20 | `SHUT` | server → client | `channel:varint` `code:varint` `reason:string` |
| 21 | `DATA` | both | `channel:varint` `message:` the rest of the body |

Every field must be consumed exactly: trailing bytes after the last field are a protocol error, except in `DATA`, whose message runs to the end of the body. Kinds 64 to 127 are reserved for extensions and must be ignored when unknown; any other unknown kind is a protocol error. Reasons longer than 1024 bytes and names longer than 128 bytes are not allowed.

## Handshake

1. The client sends the preamble and `HELLO`. `max_version` and `min_version` are the protocol versions it speaks (both `1` today). `data` is either empty or a [value tuple](#value-tuples); Shade puts the `Data` option of `Connect` there, and the server's game reads it as the first value of the tuple.
2. The server picks `version = min(max_version, 1)`. If that is below the client's `min_version` or below the server's own minimum (1), it sends `CLOSE` 5 (`VersionMismatch`) whose reason names both ranges, and closes.
3. If the server is full it sends `CLOSE` 8 (`ServerFull`).
4. Otherwise the client is pending. The game decides (Shade fires `PlayerJoining`). Admission sends `WELCOME`; refusal sends `CLOSE` 2 (`Rejected`) with the game's reason. A client still pending after the join timeout (30 s by default) is refused with the reason `Joining took too long`.
5. `WELCOME` carries the chosen `version`, the server-assigned `client_id` (unique per endpoint, never reused while the endpoint lives, never 0), the largest frame the server will send (`max_frame`), the channel limit per client and the keepalive settings.

A server waits at most 10 seconds for the preamble and `HELLO`. Before `WELCOME` the client sends nothing but the preamble, `HELLO`, `CLOSE` and `PONG`; the server ignores anything else.

## Keepalive

After `WELCOME`, each side sends `PING` every `ping_interval_ms` (2000 by default) with a nonce of its choice (Shade uses milliseconds since the session started). The receiver answers with `PONG` carrying the same nonce, as soon as possible. The round-trip time is the time between sending a `PING` and receiving its `PONG`; Shade exposes it as `Ping`.

Any frame counts as a sign of life. A side that has received nothing for `timeout_ms` (15 000 by default) sends `CLOSE` 6 (`Timeout`) and closes.

## Closing

To end a connection, send `CLOSE` with a code and a reason, then shut the stream down. After sending `CLOSE` a side ignores everything it receives. A stream that ends without a `CLOSE` is reported locally as code 11 (`Lost`); `Lost` is never sent.

| Code | Name | Meaning |
| --- | --- | --- |
| 0 | `Closed` | A normal close: the client disconnected or the server closed this endpoint's connection. |
| 1 | `Kicked` | The server kicked the client. |
| 2 | `Rejected` | The server refused the join. |
| 3 | `ServerShutdown` | The endpoint is closing (its game stopped, or the script closed it). |
| 4 | `ProtocolError` | Malformed frame, wrong frame for the direction, a message larger than its channel allows, a frame over the limit. |
| 5 | `VersionMismatch` | No common protocol version. |
| 6 | `Timeout` | Nothing arrived within `timeout_ms`. |
| 7 | `Flooded` | The receiver could not keep up with this peer's messages. |
| 8 | `ServerFull` | The endpoint has `MaxClients` clients. |
| 9 | `NotHosting` | Nothing is accepting connections on this endpoint yet. |
| 10 | `Congested` | More than the send-queue limit (8 MiB) of reliable data was waiting for this peer. |
| 11 | `Lost` | Local only: the stream ended without `CLOSE`. |

Receivers treat unknown codes as `Closed`.

## Channels

Channels are opened by the server and joined by clients. Channel ids are assigned by the server, are unique per endpoint and are never reused while the endpoint lives. A channel has:

- `direction` (`u8`): 0 `Both`, 1 `ClientToServer`, 2 `ServerToClient`.
- `reliability` (`u8`): 0 `Reliable`, 1 `Unreliable`.
- `max_message` (`varint`): the largest `DATA` message, in bytes.

### Joining

The client sends `OPEN` with its own `request` number (unique among its open requests) and the channel `name`. The remaining fields are expectations: `direction` and `reliability` may be `255` (any), and `max_message` may be `0` (any); otherwise the channel must have exactly that direction or reliability and allow at least `max_message` bytes, or the server rejects the request with channel code 5 (`Mismatch`).

If the channel exists, the server adds the client as a member and answers `OPENED`. Asking again for a channel the client is already in answers `OPENED` again. If it does not exist and `wait_ms` is 0, the answer is `REJECT` 4 (`NotFound`). Otherwise the request waits up to `wait_ms` (capped at 60 000) for the server to open a channel with that name; the server answers when it does, or rejects with `NotFound` when time runs out. A client may have at most 16 requests waiting and `max_channels` channels open; beyond that the answer is `REJECT` 6 (`Limit`).

An `OPENED` that arrives for a request the client has given up on should be answered with `LEAVE`.

### Leaving and closing

- The client leaves a channel with `LEAVE`. The server removes it from the channel; the server's game sees the client leave (Shade: `channel.Shutdown(client, reason, Left)`).
- The server ends a client's membership with `SHUT`: code 0 (`Closed`) when the whole channel was closed, 1 (`Removed`) when only this client was removed.
- When a client's connection ends, the server removes it from every channel with code 3 (`ConnectionClosed`).

`DATA` for a channel the receiver no longer knows is ignored, because the other side may not have seen the `LEAVE` or `SHUT` yet.

| Code | Name | Meaning |
| --- | --- | --- |
| 0 | `Closed` | The server closed the channel. |
| 1 | `Removed` | The server removed this client from the channel. |
| 2 | `Left` | The client left the channel. |
| 3 | `ConnectionClosed` | The connection ended. |
| 4 | `NotFound` | No channel with that name (in time). |
| 5 | `Mismatch` | The channel exists but does not match the expectations in `OPEN`. |
| 6 | `Limit` | Too many channels or waiting requests. |

### Data

`DATA` carries one message: a [value tuple](#value-tuples), at most `max_message` bytes (the channel id and frame header are not counted). A client may only send on `Both` and `ClientToServer` channels it is a member of; the server only on `Both` and `ServerToClient` channels, to members. A server that receives a client message larger than the channel allows closes the client with `ProtocolError`. Data in the wrong direction is ignored.

Messages on one connection arrive in the order they were sent, on every channel.

**Unreliable** channels may drop messages: when more than 256 KiB of data is already waiting to be written to a peer, a new unreliable message to that peer is discarded instead of queued. Nothing is retransmitted beyond what the transport does. Use it for state that is replaced by the next message (positions, voice frames). **Reliable** messages are never dropped; if more than 8 MiB is waiting for a peer, the server closes that peer with `Congested` (a client gets an error from `Send` instead).

## Flow control

A Shade server reads from each client through two token buckets: bytes per second (1 MiB/s by default, bursts up to twice that) and frames per second (1000/s by default, bursts up to twice that). When a bucket runs dry the server simply stops reading from that client until it refills, so the transport's own flow control slows the client down. Clients do not need to do anything special; a client that sends faster than the limits just sees its sends back up.

## Value tuples

A value tuple is a `varint` count followed by that many values, encoded with a fresh [string dictionary](#string-dictionary). Shade's Luau `channel:Send(...)` sends its arguments as one tuple, and `Received` fires with them. A tuple holds at most 4096 values.

### Values

Each value starts with a one-byte tag:

| Tag | Type | Payload |
| --- | --- | --- |
| `0x00` | nil | none |
| `0x01` | false | none |
| `0x02` | true | none |
| `0x03` | number (integer) | `zigzag`. Only for integral numbers with absolute value up to 2^53. |
| `0x04` | number | `f32`, used when the number is exactly representable as `f32` |
| `0x05` | number | `f64` |
| `0x06` | string | `bytes` (any bytes; Luau strings are not necessarily UTF-8) |
| `0x07` | string reference | `index:varint` into the [string dictionary](#string-dictionary) |
| `0x08` | buffer | `bytes` |
| `0x09` | table | `array_count:varint`, that many values (keys 1, 2, 3, ...), `map_count:varint`, that many key/value pairs |
| `0x0a` | Vector2 | 2 × `f32` (x, y) |
| `0x0b` | Vector3 | 3 × `f32` (x, y, z) |
| `0x0c` | CFrame | 12 × `f32`: x, y, z, then the rotation matrix row by row (r00 r01 r02 r10 r11 r12 r20 r21 r22) |
| `0x0d` | CFrame (identity rotation) | 3 × `f32` (x, y, z) |
| `0x0e` | Color3 | 3 × `f32` (r, g, b) |
| `0x0f` | UDim | 2 × `f32` (scale, offset) |
| `0x10` | UDim2 | 4 × `f32` (x.scale, x.offset, y.scale, y.offset) |
| `0x11` | Rect | 4 × `f32` (min.x, min.y, max.x, max.y) |
| `0x12` | Ray | 6 × `f32` (origin xyz, direction xyz) |
| `0x13` | ColorSequence | `count:varint`, then per keypoint 4 × `f32` (time, r, g, b) |
| `0x14` | NumberSequence | `count:varint`, then per keypoint 3 × `f32` (time, value, envelope) |
| `0x15` | EnumItem | the enum name as a string value (tag `0x06` or `0x07`), then `value:varint` (the item's number) |
| `0x16` | Packet | `bytes` holding a [packet](#packets) |
| `0x17` | Alloc | a schema value, `count:varint`, `bytes`: an [Alloc buffer](api/alloc.md). The schema is what `Alloc` was called with (an `Allocation` EnumItem, a record table of field name → schema, or a fixed array `{schema, n}`); `count` is 0 for a single record (`Alloc(schema)`) and n + 1 for an array of n elements (`Alloc(schema, n)`); `bytes` is the buffer's raw contents (fields sorted by name, numbers little-endian). |
| `0x18` | Asset | id as a string value, kind as a string value, `bytes` with the file contents |

Rules:

- Numbers: an encoder should use `0x03` when it applies, else `0x04` when exact, else `0x05`. Negative zero uses `0x04`. Decoders accept any of the three for any number.
- Tables: keys may be any value except nil and NaN. The array part holds keys 1 to `array_count`; encoders put the longest run of consecutive keys starting at 1 there and everything else in the map part. A nil in the array part leaves a hole. Nesting (tables, Alloc values) is limited to 32 levels; deeper data is an error on both sides.
- An EnumItem names an enum known to the receiver (built-in, extension or [Shade Script](shade-script.md) enum). Shade turns an unknown enum or value into nil.
- Instances, functions and threads cannot be encoded. Shade raises an error that names the Instance.
- Counts are checked against the remaining bytes before anything is allocated, so a short message cannot make a receiver allocate much memory.

### String dictionary

Repeated strings, such as the keys of a list of records, are sent once. Both sides keep a list of strings, empty at the start of each tuple (or seeded by a packet's string table):

- Every string literal (tag `0x06`, also inside EnumItem and Asset values) whose length is between 2 and 255 bytes is appended to the list when written or read, while the list has fewer than 65 536 entries.
- A string reference (tag `0x07`) stands for the entry at that index (counting from 0).

Encoders should write a reference whenever the string is already in the list. Decoders must accept a literal for a string that is already listed (it is then listed twice).

Example: the tuple `("Hi", {Name = "Bob"}, {Name = "Ann"})` encodes as

```text
03                    three values
06 02 48 69           "Hi"                  (dictionary: 0 = "Hi")
09 00 01              table, no array part, one pair
   06 04 4e 61 6d 65  "Name"                (dictionary: 1 = "Name")
   06 03 42 6f 62     "Bob"                 (dictionary: 2 = "Bob")
09 00 01
   07 01              reference 1 = "Name"
   06 03 41 6e 6e     "Ann"
```

## Packets

A packet is a self-contained value, made by `ConnectionService:CreatePacket(table)` and read with `packet:Deserialize()`. It is built once and can be sent, stored or passed between Shade runtimes many times. Format version 1:

```text
packet  = marker:u8 (0xC5)  version:u8 (1)  string_count:varint  strings  value
strings = string_count × bytes
```

The strings seed the [string dictionary](#string-dictionary) in order, then `value` (one value, usually a table) is decoded as usual. Shade puts every eligible string that occurs at least twice in the table, most frequent first, so common keys get one-byte references.

A reader must reject a packet whose marker is not `0xC5` or whose version it does not know; Shade's error says which version it found. A packet nested inside a value (tag `0x16`) stays a packet: decoding the outer value does not decode the inner one. Packets are at most 16 MiB.

## Versioning

- The protocol version is negotiated in the handshake. A new version may add frame kinds, value tags and close codes; it raises `PROTOCOL_VERSION`, and servers that still speak older versions keep answering them in the older format.
- Within version 1, new optional behaviour only uses the reserved frame kinds 64 to 127, which old receivers ignore.
- The packet format carries its own version byte so stored packets stay readable; a reader that does not know the version rejects the packet instead of guessing.

## Other languages

`crates/shade_net_ffi` builds a C library (`libshade_net_c.so` on Linux, `shade_net_c.dll` on Windows) with the header `crates/shade_net_ffi/include/shade_net.h`. It can connect to a Shade server or host an endpoint, open and leave channels, send and poll messages, and build or read value tuples and packets without implementing the encoding yourself. `shade_net_tuple_to_json` and `shade_net_tuple_from_json` convert tuples to and from JSON (typed values become objects such as `{"$Vector3": [1, 2, 3]}`), which is the easiest route from Python or C#.

Build it and the example client:

```sh
cargo build -p shade_net_ffi --release
cc docs/examples/connection-c/client.c -Icrates/shade_net_ffi/include -Ltarget/release -lshade_net_c -o client
LD_LIBRARY_PATH=target/release ./client 127.0.0.1:7777 Chat
```

On Windows, link `shade_net_c.dll.lib` and keep `shade_net_c.dll` next to the program. See `docs/examples/connection-c/README.md` for the walk-through.

The functions block (`shade_net_connect`, `shade_net_open_channel`) or poll (`shade_net_poll` with a timeout), so they fit a game loop or a thread of their own. Every function is safe to call from any thread.
