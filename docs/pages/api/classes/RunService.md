# RunService

RunService fires events every frame, tells a script where it is running, and holds the display and window settings.

- **Inherits:** [BaseInstance](BaseInstance.md) › [ServiceInstance](ServiceInstance.md) › **RunService**
- **Service:** get it with `game:GetService("RunService")`. Services can't be created, reparented, cloned or destroyed.
- **Scope:** Shared: game and server scripts. Each scene tree and the server tree has one.
- **Hidden:** Studio's Explorer doesn't show it.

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

Also has everything from [ServiceInstance](ServiceInstance.md): the properties, methods and events of ServiceInstance and the classes above it work on RunService too. They are listed on those pages and not repeated here.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| MaxFrameRate | `number` | `0` | Frame rate cap in frames per second, from 0 to 1000. `0` means no cap. With `VSync` on, only a cap below the display's refresh rate changes anything. *Not saved.* |
| VSync | `boolean` | `true` | Whether frames wait for the display's refresh. Player only. It is on by default, which holds the frame rate at the monitor's refresh rate (60 FPS on a 60 Hz screen). Turn it off to go higher; `MaxFrameRate` then sets the cap. [More](#vsync) *Not saved.* |
| GraphicsQuality | [Enum.GraphicsQuality](../enums.md#graphicsquality) | `Enum.GraphicsQuality.Automatic` | A quality preset for players' graphics settings: `Automatic` (the default), `Low`, `Medium`, `High` or `Ultra`. It only ever lowers what the game turns on in [LightManager](LightManager.md) and [PostProcessing](PostProcessing.md); it never turns a feature on and never changes those instances' properties, so setting it back restores the game's look. `Automatic` and `Ultra` leave everything as the game sets it. [More](#graphicsquality) *Not saved.* |
| AntiAliasing | [Enum.AntiAliasingMode](../enums.md#antialiasingmode) | `Enum.AntiAliasingMode.Automatic` | How edges are smoothed. [More](#antialiasing) *Not saved.* |
| RenderScale | `number` | `1` | Scale of the 3D render resolution, from 0.25 to 2. Player only. [More](#renderscale) *Not saved.* |
| UpscaleFilter | [Enum.UpscaleFilter](../enums.md#upscalefilter) | `Enum.UpscaleFilter.Linear` | How a scaled render is stretched to the window: `Linear` or `Nearest`. *Not saved.* |
| Sharpening | `number` | `0` | Contrast-adaptive sharpening strength, from 0 to 1. `0` turns it off. *Not saved.* |
| WindowMode | [Enum.WindowMode](../enums.md#windowmode) | `Enum.WindowMode.Windowed` | Window style. Player only. [More](#windowmode) *Not saved.* |
| WindowSize | [Vector2](../datatypes.md#vector2) | `Vector2.new(0, 0)` | Window size in pixels. Each axis is clamped to 0–16384. A size below 1 leaves the window alone. Player only. *Not saved.* |
| WindowPosition | [Vector2](../datatypes.md#vector2) | `Vector2.new(-1, -1)` | Window position in pixels. A negative axis leaves the position alone. Player only. *Not saved.* |
| Resizable | `boolean` | `true` | Whether the user can resize the window. Player only. *Not saved.* |
| FrameRate | `number` | `0` | The measured frame rate, smoothed and rounded. *Read only.* *Not saved.* |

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

### WindowMode

Window style. Player only.

- `Windowed`: a normal window with a title bar.
- `BorderlessWindow`: a window without a title bar.
- `BorderlessFullscreen`: covers the current monitor without changing its video mode.
- `Fullscreen`: exclusive fullscreen on the current monitor.

## Methods

| Method | Description |
| --- | --- |
| [IsServer](#isserver)`(): boolean` | Returns true in a server runtime. |
| [CenterWindow](#centerwindow)`(): ()` | Moves the game window to the center of the current monitor. |
| [GetScreenSize](#getscreensize)`(): Vector2` | Returns the size of the primary monitor in logical pixels. |
| [GetRefreshRate](#getrefreshrate)`(): number` | Returns the primary monitor's refresh rate in hertz, for example `60` or `143.98`. |
| [IsClient](#isclient)`(): boolean` | Returns true in a client runtime. |
| [IsStudio](#isstudio)`(): boolean` | Returns true when the script runs inside Studio: during Play (client and server), in plugins and in the command bar. |
| [IsRunning](#isrunning)`(): boolean` | Always returns true. |
| [GetSystemInfo](#getsysteminfo)`(): SystemInfo` | Returns a table about the machine and the engine. |
| [Shutdown](#shutdown)`(reason: string?): ()` | Asks the game to stop. |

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

Returns the primary monitor's refresh rate in hertz, for example `60` or `143.98`. It is `0` when it is unknown or there is no window, such as on the server. Use it for a "match display" frame rate option.

```lua
local RunService = game:GetService("RunService")
RunService.VSync = false
RunService.MaxFrameRate = math.max(RunService:GetRefreshRate(), 60)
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

Returns a table about the machine and the engine. See [SystemInfo](../services/RunService.md#systeminfo).

```lua
local RunService = game:GetService("RunService")
local info = RunService:GetSystemInfo()
print(info.OS, info.Architecture, info.CPUCount, info.EngineVersion)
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

| Event | Handler receives | Description |
| --- | --- | --- |
| [Heartbeat](#heartbeat) | `deltaTime: number` | Fires every frame after physics results have been applied. |
| [PostSimulation](#postsimulation) | `deltaTime: number` | Another name for `Heartbeat`. |
| [PreSimulation](#presimulation) | `deltaTime: number` | Fires every frame before part changes are sent to physics. |
| [Stepped](#stepped) | `deltaTime: number` | Another name for `PreSimulation`. |
| [PreRender](#prerender) | `deltaTime: number` | Client only. |
| [RenderStepped](#renderstepped) | `deltaTime: number` | Another name for `PreRender`. |

### Heartbeat

```lua
RunService.Heartbeat: GameBindableInput<number>
```

The handler receives `deltaTime: number`.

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

The handler receives `deltaTime: number`.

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

The handler receives `deltaTime: number`.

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

The handler receives `deltaTime: number`.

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

The handler receives `deltaTime: number`.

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

The handler receives `deltaTime: number`.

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

## See also

- [RunService guide](../services/RunService.md)
