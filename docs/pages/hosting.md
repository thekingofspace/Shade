# Hosting builds from C#, JavaScript or Python

By default, **Compile** produces executables. **Settings > Compile** has a build method for the game and for the server:

| Build method | Output | Use it when |
| --- | --- | --- |
| Executable (default) | `MyGame` / `MyGame.exe` | You just want to run the game or server. |
| Shared library for a host program | `libMyGame.so` / `MyGame.dll` | Another program must own the process: a C# server framework, a Node service, a Python tool, a launcher. |

A shared-library build folder looks like this:

```
build/Linux/MyGameServer/
  libMyGameServer.so       (MyGameServer.dll on Windows)
  server/                  game data, the same as an executable build
  host/
    shade.h                the C API
    ShadeHost.cs           starter host in C#
    shade_host.py          starter host in Python
    shade_host.mjs         starter host in JavaScript (Node)
```

The host loads the library, registers a callback, and calls `shade_run`, which runs the game or server until it stops. Server scripts talk to the host through [BuildService](api/services/BuildService.md). BuildService exists only on the server, so host a server build to exchange messages; a hosted game build runs, but its scripts can't reach the host.

## The C API

```c
#define SHADE_MESSAGE 0
#define SHADE_INVOKE 1

typedef void (*ShadeCallback)(int32_t kind, uint64_t id, const char *topic, const char *json, void *user);

const char *shade_version(void);
void shade_set_callback(ShadeCallback callback, void *user);
int32_t shade_send(const char *topic, const char *json);
int32_t shade_reply(uint64_t id, const char *json, int32_t failed);
void shade_stop(void);
int32_t shade_run(const char *folder, int32_t argc, const char *const *argv);
```

| Function | What it does |
| --- | --- |
| `shade_version` | Returns the API version string, `"shade-host 1"`. |
| `shade_set_callback` | Registers the function the game calls with messages and requests. `user` is passed back unchanged. Pass `NULL` to disconnect. Set it before `shade_run`. |
| `shade_run` | Runs the game or server and returns its exit code when it stops (0 on a normal exit, 1 when the data can't be loaded, -1 if the engine panicked). `folder` is the data folder (`game` or `server` next to the library); `NULL` uses a `game` or `server` folder next to the host's executable if there is one, otherwise the current folder. For servers, `argv` takes the same options as the server executable, such as `--bind 0.0.0.0:7777`; games ignore it. It can be called once per process. |
| `shade_send` | Sends a message to scripts subscribed to `topic` with `BuildService:Subscribe`. `json` must be valid JSON. Returns 0, -1 for a missing topic, -2 for invalid JSON. Callable from any thread, before or during `shade_run`. |
| `shade_reply` | Answers a request (`kind = SHADE_INVOKE`) by its `id`. With `failed = 0`, `json` is the result; with `failed = 1`, `json` is an error message raised in the script. Returns 0, -1 for an unknown or already answered id, -2 for invalid JSON. Callable from any thread. |
| `shade_stop` | Asks the game or server to shut down. `shade_run` returns once `BindToClose` handlers finish. |

### The callback

`kind` is `SHADE_MESSAGE` for `BuildService:PostAsync` (and `id` is 0) or `SHADE_INVOKE` for `BuildService:InvokeAsync`. `topic` and `json` are UTF-8 strings that are only valid during the call, so copy them if you keep them. The callback runs on an engine thread, not the host's thread, and must return quickly: do slow work elsewhere and answer requests later with `shade_reply`.

### Threads

A game opens a window, so call `shade_run` from the host's main thread when you can. Shared-library games also allow running on another thread on Windows and Linux, which is what the Node starter does. Servers have no window and can run on any thread.

## Starter hosts

Each build writes three starters that do the same thing: print messages from scripts, answer the `time` and `echo` requests, forward each line typed in the console to the `console` topic, and stop on `quit`.

### C#

```bash
dotnet new console -n Host && cp host/ShadeHost.cs Host/Program.cs
cp libMyGameServer.so Host/   # or MyGameServer.dll
dotnet run --project Host
```

`DllImport("MyGameServer")` finds `MyGameServer.dll` on Windows and `libMyGameServer.so` on Linux. Keep the delegate passed to `shade_set_callback` in a field so the garbage collector doesn't free it. Set the data folder path to the build's `server` or `game` folder.

### Python

```bash
python3 host/shade_host.py
```

It uses `ctypes` from the standard library. ctypes releases the interpreter lock during `shade_run`, so the callback and other Python threads keep running.

### JavaScript (Node)

```bash
npm install koffi
node host/shade_host.mjs
```

It uses [koffi](https://koffi.dev) for the FFI. `shade_run` runs with `.async`, on a worker thread, so Node's event loop stays free and koffi delivers callbacks to it.

## Example

A server script that asks the host for player profiles and reports results:

```lua
local BuildService = game:GetService("BuildService")

local function loadProfile(userId)
	if not BuildService:IsHosted() then
		return { displayName = "Guest" }
	end
	return BuildService:InvokeAsync("loadProfile", { userId = userId }, 5)
end

BuildService:Subscribe("announce", function(text)
	print("operator:", text)
end)

BuildService:PostAsync("ready", { map = "Harbor" })
```

And the matching part of a C# host:

```csharp
static void OnGameMessage(int kind, ulong id, IntPtr topicPointer, IntPtr jsonPointer, IntPtr user)
{
    string topic = Marshal.PtrToStringUTF8(topicPointer);
    string json = Marshal.PtrToStringUTF8(jsonPointer);
    if (kind == Shade.Invoke && topic == "loadProfile")
    {
        Task.Run(async () =>
        {
            string profile = await database.LoadProfileJson(json);
            Shade.shade_reply(id, Shade.Text(profile), 0);
        });
        return;
    }
    Console.WriteLine($"{topic}: {json}");
}

Shade.Send("announce", "\"Server restarts in 5 minutes\"");
```
