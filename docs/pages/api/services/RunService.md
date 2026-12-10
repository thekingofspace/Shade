# RunService

RunService fires events every frame, tells a script where it is running, and holds the display and window settings. It exists on the client and on the server.

The display and window properties are runtime-only: they are not saved with the scene, so set them from a script. Window, VSync and render-scale settings only take effect in the player, not in Studio. The player waits half a second after startup before applying window settings, so the system's first window setup does not override them.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| MaxFrameRate | number | `0` | Frame rate cap in frames per second, from 0 to 1000. `0` means no cap. |
| VSync | boolean | `true` | Whether frames wait for the display's refresh. Player only. |
| GraphicsQuality | [Enum.GraphicsQuality](../enums.md#graphicsquality) | `Automatic` | Quality preset that lowers expensive lighting and post effects. See below. |
| AntiAliasing | [Enum.AntiAliasingMode](../enums.md#antialiasingmode) | `Automatic` | How edges are smoothed. See below. |
| RenderScale | number | `1` | Scale of the 3D render resolution, from 0.25 to 2. Player only. |
| UpscaleFilter | [Enum.UpscaleFilter](../enums.md#upscalefilter) | `Linear` | How a scaled render is stretched to the window: `Linear` or `Nearest`. |
| Sharpening | number | `0` | Contrast-adaptive sharpening strength, from 0 to 1. `0` turns it off. |
| WindowMode | [Enum.WindowMode](../enums.md#windowmode) | `Windowed` | Window style. Player only. See below. |
| WindowSize | [Vector2](../datatypes.md#vector2) | `(0, 0)` | Window size in pixels. Each axis is clamped to 0–16384. A size below 1 leaves the window alone. Player only. |
| WindowPosition | [Vector2](../datatypes.md#vector2) | `(-1, -1)` | Window position in pixels. A negative axis leaves the position alone. Player only. |
| Resizable | boolean | `true` | Whether the user can resize the window. Player only. |
| FrameRate | number | read-only | The measured frame rate, smoothed and rounded. |

### Graphics quality

`GraphicsQuality` is meant for a player's graphics settings. It only ever lowers what the game turns on in [LightManager](../lighting.md#lightmanager) and [PostProcessing](../lighting.md#postprocessing); it never turns a feature on and never changes those instances' properties, so setting it back restores the game's look. `Automatic` (the default) and `Ultra` leave everything as the game sets it.

| Feature | Low | Medium | High |
| --- | --- | --- | --- |
| Part-light shadows | off | the nearest lights, up to 24 shadow views | the nearest lights, up to 60 shadow views |
| Part-light shadow map size | — | 512 | 1024 (as Ultra) |
| Sun shadows (Realistic) | 1024 map, 2 cascades | 1024 map, 4 cascades | as set (2048, 4 cascades) |
| Ambient occlusion (Realistic) | off | low (4 samples) | medium (8 samples) |
| Sky and haze detail (Realistic) | reduced | reduced | as set |
| Glow, transmission, triplanar mapping | off | as set | as set |
| Organic patterns | off | off | as set |
| FogVolumes and light beams | off | at most 24 steps | at most 48 steps |
| VolumetricClouds | off | at most `Low` | at most `Medium` |
| EffectMedium `Steps` | at most 16 | at most 24 | at most 48 |
| Reflection probes | off | as set | as set |
| Screen-space reflections | off | off | at most `Medium` |
| Depth of field | off | as set | as set |
| Motion blur | off | off | as set |

A point light casting shadows takes 6 shadow views and a spot or surface light takes 1. When a game has more shadow-casting lights than the budget allows, the ones whose light reaches closest to the camera keep their shadows; a light that already casts keeps it until another comes clearly closer, so shadows don't flicker as the camera moves.

Lens flares, light textures, sky lighting, post volumes and trails are cheap and stay as set; switch them off with their LightManager switches if needed. On a slow GPU, combine the preset with `RenderScale`. The [Performance](../../performance.md) guide lists what each feature costs.

```lua
local RunService = game:GetService("RunService")
RunService.GraphicsQuality = Enum.GraphicsQuality.Medium
```

### Frame rate

With `VSync` on (the default), frames wait for the display, so the frame rate stops at the monitor's refresh rate: 60 FPS on a 60 Hz screen, 144 on a 144 Hz one. To go higher, turn `VSync` off; the game then runs as fast as the machine allows, and `MaxFrameRate` sets a cap (`0` means none). `MaxFrameRate` also works with VSync on, but only a cap below the refresh rate changes anything. `GetRefreshRate` tells you the display's refresh rate, and `FrameRate` reports what the game actually reaches.

Both are runtime-only, so a game applies the player's choice from a script, usually from a settings menu and saved with [DataStoreService](DataStoreService.md):

```lua
local RunService = game:GetService("RunService")

local options = {
	["Unlimited"] = { VSync = false, Cap = 0 },
	["144 FPS"] = { VSync = false, Cap = 144 },
	["Match display"] = { VSync = false, Cap = RunService:GetRefreshRate() },
	["VSync"] = { VSync = true, Cap = 0 },
}

local function applyFrameSettings(choice: string)
	local option = options[choice]
	RunService.VSync = option.VSync
	RunService.MaxFrameRate = option.Cap
end

applyFrameSettings("Unlimited")
```

Turning VSync off can show tearing on displays without adaptive sync. A cap at the refresh rate (or a little under it) keeps the frame rate steady without waiting for the display.

### AntiAliasing

- `Automatic` uses FXAA when [LightingService](LightingService.md) `Technology` is `Realistic`, and 4x MSAA otherwise.
- `None` turns anti-aliasing off.
- `FXAA` smooths edges as a post effect.
- `MSAA` uses 4 samples per pixel.
- `TAA` uses temporal anti-aliasing.

With `Realistic` lighting, screen-space ambient occlusion is on unless the mode ends up as MSAA.

### RenderScale

When RenderScale is not 1, the game camera renders to an image at that scale, and the image is stretched to the window with `UpscaleFilter`. Values below 1 trade sharpness for speed. `Nearest` gives a pixelated look.

### WindowMode

- `Windowed`: a normal window with a title bar.
- `BorderlessWindow`: a window without a title bar.
- `BorderlessFullscreen`: covers the current monitor without changing its video mode.
- `Fullscreen`: exclusive fullscreen on the current monitor.

```lua
local RunService = game:GetService("RunService")
RunService.VSync = false
RunService.MaxFrameRate = 144
RunService.WindowMode = Enum.WindowMode.Windowed
RunService.WindowSize = Vector2.new(1600, 900)
RunService:CenterWindow()
```

## Methods

### IsServer

```lua
RunService:IsServer(): boolean
```

Returns true in a server runtime.

```lua
local RunService = game:GetService("RunService")
if RunService:IsServer() then
	print("server")
end
```

### IsClient

```lua
RunService:IsClient(): boolean
```

Returns true in a client runtime. Studio plugins also count as clients.

```lua
local RunService = game:GetService("RunService")
if RunService:IsClient() then
	print("client")
end
```

### IsStudio

```lua
RunService:IsStudio(): boolean
```

Returns true when the script runs inside Studio: during Play (client and server), in plugins and in the command bar.

```lua
local RunService = game:GetService("RunService")
if RunService:IsStudio() then
	print("debug output on")
end
```

### IsRunning

```lua
RunService:IsRunning(): boolean
```

Always returns true. Scripts only run while the game runs.

```lua
local RunService = game:GetService("RunService")
print(RunService:IsRunning())
```

### GetSystemInfo

```lua
RunService:GetSystemInfo(): SystemInfo
```

Returns a table about the machine and the engine. See [SystemInfo](#systeminfo).

```lua
local RunService = game:GetService("RunService")
local info = RunService:GetSystemInfo()
print(info.OS, info.Architecture, info.CPUCount, info.EngineVersion)
```

### CenterWindow

```lua
RunService:CenterWindow(): ()
```

Moves the game window to the center of the current monitor. Player only.

```lua
local RunService = game:GetService("RunService")
RunService.WindowSize = Vector2.new(1280, 720)
RunService:CenterWindow()
```

### GetScreenSize

```lua
RunService:GetScreenSize(): Vector2
```

Returns the size of the primary monitor in logical pixels. It is `(0, 0)` where there is no window, such as on the server.

```lua
local RunService = game:GetService("RunService")
local screen = RunService:GetScreenSize()
RunService.WindowSize = screen * 0.75
```

### GetRefreshRate

```lua
RunService:GetRefreshRate(): number
```

Returns the primary monitor's refresh rate in hertz, for example `60` or `143.98`. It is `0` when it is unknown or there is no window, such as on the server.

```lua
local RunService = game:GetService("RunService")
RunService.VSync = false
RunService.MaxFrameRate = math.max(RunService:GetRefreshRate(), 60)
```

### Shutdown

```lua
RunService:Shutdown(reason: string?): ()
```

Asks the game to stop. The reason is written to the output. The player closes, the server stops, and in Studio the play session ends. Callbacks registered with `game:BindToClose` run before the runtime closes. They get up to 10 seconds in the player and the server, and 3 seconds when Studio stops a play session.

```lua
local RunService = game:GetService("RunService")
game:BindToClose(function()
	print("saving before exit")
end)
RunService:Shutdown("Match over")
```

## Events

Each frame event passes the time since the last frame, in seconds. On the client, the order within a frame is:

1. Input events and physics results (including touch events) are handled.
2. `Heartbeat` fires.
3. The script scheduler runs (resumed waits, delays and deferred work).
4. `PreSimulation` fires, then part changes are sent to physics.
5. `PreRender` fires, then animations, welds, sounds and the camera are updated and the frame is drawn.

The standalone server runs at a fixed 60 ticks per second: `PreSimulation`, the scheduler, then `Heartbeat`. `PreRender` never fires on the server.

See [signals](../signals.md) for binding.

### Heartbeat

```lua
RunService.Heartbeat: GameBindableInput<number>
```

Fires every frame after physics results have been applied.

```lua
local RunService = game:GetService("RunService")
local part = workspace.Spinner

RunService.Heartbeat:BindAction("spin", function(deltaTime)
	part.CFrame = part.CFrame * CFrame.Angles(0, deltaTime, 0)
end)
```

### PostSimulation

```lua
RunService.PostSimulation: GameBindableInput<number>
```

Another name for `Heartbeat`. Binding either one binds the same event.

```lua
local RunService = game:GetService("RunService")
RunService.PostSimulation:BindAction("track", function(deltaTime)
	print(deltaTime)
end)
```

### PreSimulation

```lua
RunService.PreSimulation: GameBindableInput<number>
```

Fires every frame before part changes are sent to physics. Use it to set forces or velocities for the coming step.

```lua
local RunService = game:GetService("RunService")
local ball = workspace.Ball

RunService.PreSimulation:BindAction("push", function()
	ball.Force = Vector3.new(0, 0, 20)
end)
```

### Stepped

```lua
RunService.Stepped: GameBindableInput<number>
```

Another name for `PreSimulation`.

```lua
local RunService = game:GetService("RunService")
RunService.Stepped:BindAction("tick", function(deltaTime)
	print(deltaTime)
end)
```

### PreRender

```lua
RunService.PreRender: GameBindableInput<number>
```

Client only. Fires every frame before the frame is drawn. Use it for camera code.

```lua
local RunService = game:GetService("RunService")
local camera = workspace.CurrentCamera
local target = workspace.Player

RunService.PreRender:BindAction("follow", function()
	camera.CFrame = CFrame.lookAt(target.Position + Vector3.new(0, 10, 20), target.Position)
end)
```

### RenderStepped

```lua
RunService.RenderStepped: GameBindableInput<number>
```

Another name for `PreRender`.

```lua
local RunService = game:GetService("RunService")
RunService.RenderStepped:Once("first", function(deltaTime)
	print("first frame took", deltaTime)
end)
```

## SystemInfo

The table returned by `GetSystemInfo`.

| Name | Type | Description |
| --- | --- | --- |
| OS | string | The operating system, such as `"linux"` or `"windows"`. |
| Family | string | The OS family, such as `"unix"` or `"windows"`. |
| Architecture | string | The CPU architecture, such as `"x86_64"`. |
| CPUCount | number | Number of CPU threads available. |
| EngineVersion | string | The engine version. |
| IsStudio | boolean | Same as `IsStudio()`. |
| IsServer | boolean | Same as `IsServer()`. |
| IsClient | boolean | Same as `IsClient()`. |
| Uptime | number | Seconds since this script runtime started. |
