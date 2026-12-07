RunService fires events every frame, tells a script where it is running, and holds the display and window settings.

It exists on the client and on the server.

The display and window properties are runtime-only: they are not saved with the scene, so set them from a script. Window, VSync and render-scale settings only take effect in the player, not in Studio. The player waits half a second after startup before applying window settings, so the system's first window setup does not override them.

Each frame event passes the time since the last frame, in seconds. On the client, the order within a frame is:

1. Input events and physics results (including touch events) are handled.
2. `Heartbeat` fires.
3. The script scheduler runs (resumed waits, delays and deferred work).
4. `PreSimulation` fires, then part changes are sent to physics.
5. `PreRender` fires, then animations, welds, sounds and the camera are updated and the frame is drawn.

The standalone server runs at a fixed 60 ticks per second: `PreSimulation`, the scheduler, then `Heartbeat`. `PreRender` never fires on the server.

See [signals](../signals.md) for binding.

## Properties

### MaxFrameRate

Frame rate cap in frames per second, from 0 to 1000. `0` means no cap. With `VSync` on, only a cap below the display's refresh rate changes anything.

### VSync

Whether frames wait for the display's refresh. Player only. It is on by default, which holds the frame rate at the monitor's refresh rate (60 FPS on a 60 Hz screen). Turn it off to go higher; `MaxFrameRate` then sets the cap.

```lua
local RunService = game:GetService("RunService")
RunService.VSync = false
RunService.MaxFrameRate = 144
```

### GraphicsQuality

A quality preset for players' graphics settings: `Automatic` (the default), `Low`, `Medium`, `High` or `Ultra`. It only ever lowers what the game turns on in [LightManager](LightManager.md) and [PostProcessing](PostProcessing.md); it never turns a feature on and never changes those instances' properties, so setting it back restores the game's look. `Automatic` and `Ultra` leave everything as the game sets it.

| Feature | Low | Medium | High |
| --- | --- | --- | --- |
| Part-light shadows | off | as set | as set |
| Ambient occlusion (Realistic) | off | as set | as set |
| Glow, transmission, triplanar mapping | off | as set | as set |
| Organic patterns | off | off | as set |
| FogVolumes and light beams | off | at most 24 steps | at most 48 steps |
| VolumetricClouds | off | at most `Low` | at most `Medium` |
| EffectMedium `Steps` | at most 16 | at most 24 | at most 48 |
| Reflection probes | off | as set | as set |
| Screen-space reflections | off | off | at most `Medium` |
| Depth of field | off | as set | as set |
| Motion blur | off | off | as set |

Lens flares, light textures, sky lighting, post volumes and trails are cheap and stay as set; switch them off with their `LightManager` switches if needed. Combine the preset with `RenderScale` for slow GPUs. See [Performance](../../performance.md).

```lua
local RunService = game:GetService("RunService")
RunService.GraphicsQuality = Enum.GraphicsQuality.Low
```

### AntiAliasing

How edges are smoothed.

- `Automatic` uses FXAA when [LightingService](LightingService.md) `Technology` is `Realistic`, and 4x MSAA otherwise.
- `None` turns anti-aliasing off.
- `FXAA` smooths edges as a post effect.
- `MSAA` uses 4 samples per pixel.
- `TAA` uses temporal anti-aliasing.

With `Realistic` lighting, screen-space ambient occlusion is on unless the mode ends up as MSAA.

### RenderScale

Scale of the 3D render resolution, from 0.25 to 2. Player only.

When RenderScale is not 1, the game camera renders to an image at that scale, and the image is stretched to the window with `UpscaleFilter`. Values below 1 trade sharpness for speed. `Nearest` gives a pixelated look.

### UpscaleFilter

How a scaled render is stretched to the window: `Linear` or `Nearest`.

### Sharpening

Contrast-adaptive sharpening strength, from 0 to 1. `0` turns it off.

### WindowMode

Window style. Player only.

- `Windowed`: a normal window with a title bar.
- `BorderlessWindow`: a window without a title bar.
- `BorderlessFullscreen`: covers the current monitor without changing its video mode.
- `Fullscreen`: exclusive fullscreen on the current monitor.

### WindowSize

Window size in pixels. Each axis is clamped to 0–16384. A size below 1 leaves the window alone. Player only.

### WindowPosition

Window position in pixels. A negative axis leaves the position alone. Player only.

### Resizable

Whether the user can resize the window. Player only.

### FrameRate

The measured frame rate, smoothed and rounded.

## Methods

### IsServer

Returns true in a server runtime.

```lua
local RunService = game:GetService("RunService")
if RunService:IsServer() then
	print("server")
end
```

### IsClient

Returns true in a client runtime. Studio plugins also count as clients.

```lua
local RunService = game:GetService("RunService")
if RunService:IsClient() then
	print("client")
end
```

### IsStudio

Returns true when the script runs inside Studio: during Play (client and server), in plugins and in the command bar.

```lua
local RunService = game:GetService("RunService")
if RunService:IsStudio() then
	print("debug output on")
end
```

### IsRunning

Always returns true. Scripts only run while the game runs.

```lua
local RunService = game:GetService("RunService")
print(RunService:IsRunning())
```

### GetSystemInfo

Returns a table about the machine and the engine. See [SystemInfo](../services/RunService.md#systeminfo).

```lua
local RunService = game:GetService("RunService")
local info = RunService:GetSystemInfo()
print(info.OS, info.Architecture, info.CPUCount, info.EngineVersion)
```

### CenterWindow

Moves the game window to the center of the current monitor. Player only.

```lua
local RunService = game:GetService("RunService")
RunService.WindowSize = Vector2.new(1280, 720)
RunService:CenterWindow()
```

### GetScreenSize

Returns the size of the primary monitor in logical pixels. It is `(0, 0)` where there is no window, such as on the server.

```lua
local RunService = game:GetService("RunService")
local screen = RunService:GetScreenSize()
RunService.WindowSize = screen * 0.75
```

### GetRefreshRate

Returns the primary monitor's refresh rate in hertz, for example `60` or `143.98`. It is `0` when it is unknown or there is no window, such as on the server. Use it for a "match display" frame rate option.

```lua
local RunService = game:GetService("RunService")
RunService.VSync = false
RunService.MaxFrameRate = math.max(RunService:GetRefreshRate(), 60)
```

### Shutdown

Asks the game to stop. The reason is written to the output. The player closes, the server stops, and in Studio the play session ends. Callbacks registered with `game:BindToClose` run before the runtime closes. They get up to 10 seconds in the player and the server, and 3 seconds when Studio stops a play session.

```lua
local RunService = game:GetService("RunService")
game:BindToClose(function()
	print("saving before exit")
end)
RunService:Shutdown("Match over")
```

## Events

### Heartbeat(deltaTime)

Fires every frame after physics results have been applied.

```lua
local RunService = game:GetService("RunService")
local part = workspace.Spinner

RunService.Heartbeat:BindAction("spin", function(deltaTime)
	part.CFrame = part.CFrame * CFrame.Angles(0, deltaTime, 0)
end)
```

### PostSimulation(deltaTime)

Another name for `Heartbeat`. Binding either one binds the same event.

```lua
local RunService = game:GetService("RunService")
RunService.PostSimulation:BindAction("track", function(deltaTime)
	print(deltaTime)
end)
```

### PreSimulation(deltaTime)

Fires every frame before part changes are sent to physics. Use it to set forces or velocities for the coming step.

```lua
local RunService = game:GetService("RunService")
local ball = workspace.Ball

RunService.PreSimulation:BindAction("push", function()
	ball.Force = Vector3.new(0, 0, 20)
end)
```

### Stepped(deltaTime)

Another name for `PreSimulation`.

```lua
local RunService = game:GetService("RunService")
RunService.Stepped:BindAction("tick", function(deltaTime)
	print(deltaTime)
end)
```

### PreRender(deltaTime)

Client only. Fires every frame before the frame is drawn. Use it for camera code.

```lua
local RunService = game:GetService("RunService")
local camera = workspace.CurrentCamera
local target = workspace.Player

RunService.PreRender:BindAction("follow", function()
	camera.CFrame = CFrame.lookAt(target.Position + Vector3.new(0, 10, 20), target.Position)
end)
```

### RenderStepped(deltaTime)

Another name for `PreRender`.

```lua
local RunService = game:GetService("RunService")
RunService.RenderStepped:Once("first", function(deltaTime)
	print("first frame took", deltaTime)
end)
```

## Example

```lua
local RunService = game:GetService("RunService")
RunService.MaxFrameRate = 144
RunService.WindowMode = Enum.WindowMode.Windowed
RunService.WindowSize = Vector2.new(1600, 900)
RunService:CenterWindow()

if RunService:IsClient() then
	local part = workspace:WaitForChild("Spinner")
	RunService.Heartbeat:BindAction("spin", function(deltaTime)
		part.CFrame *= CFrame.Angles(0, deltaTime, 0)
	end)
end
```
