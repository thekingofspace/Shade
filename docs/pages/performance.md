# Performance

Most of Shade's expensive features cost nothing until you use them: no pass, camera or texture exists while no instance asks for it. When something does make a scene slow, this page tells you how to find it and how to turn it off, globally and at runtime, without deleting the instances that use it.

## Measuring

`RunService.FrameRate` reports the frame rate a game reaches. Turn `RunService.VSync` off first, or it stops at the display's refresh rate.

For a breakdown, start the player (or Studio) with the environment variable `SHADE_FRAME_TIMINGS=1`. Once per second it prints a line like this to the terminal:

```
TIMINGS frame=6.920 main_cpu=3.480 gpu=2.075 | main_opaque_pass_3d=0.448 ssao=0.302 shadow_pass=0.221 ...
```

- `frame` is the median frame time in milliseconds.
- `main_cpu` is the median time the main thread spends per frame: scripts, physics sync and everything that prepares the frame. When it is close to `frame`, the CPU is the limit.
- `gpu` adds up the timed GPU passes, followed by each pass from the most expensive down. Passes of extra cameras (masks, reflection probe faces) count under the same names.

```sh
SHADE_FRAME_TIMINGS=1 ./MyGame
```

A second line, `RENDERCPU render_cpu=... submit_cpu=...`, gives the median time of the render thread per frame and the part of it spent recording and submitting GPU commands. The render thread runs alongside the main thread, so when `render_cpu` is close to `frame`, preparing draws (not the GPU) is the limit; many shadow-casting lights or many distinct materials show up there.

The variable adds GPU timestamp queries, which cost a little themselves (a lot in scenes with hundreds of passes, such as dozens of shadow-casting point lights), so leave it off in normal play. `SHADE_FRAME_TIMINGS=cpu` prints the same lines without GPU timing, for measuring CPU costs alone.

## Switches

Every expensive lighting and effect feature has a master switch on [LightManager](api/lighting.md#lightmanager), next to the existing `VolumetricsEnabled` and `ReflectionProbesEnabled`. A switch takes effect on the next frame and frees what the feature keeps on the GPU; switching it back on restores the scene exactly. They are saved with the scene like any property, so you can also set them in Studio's Properties panel.

| Feature | Switch | Cost while used | Cost while present but off |
| --- | --- | --- | --- |
| [FogVolume](api/lighting.md#fogvolume) following the camera, 160×60×160, with `SunVolumetric` | `VolumetricsEnabled` (or lower `VolumetricSteps`) | 2.3 ms GPU at 64 steps, about 1.4 ms at 32 | none |
| FogVolume box with one volumetric spot light | `VolumetricsEnabled` | 0.37 ms GPU | none |
| [EffectMedium](api/world.md#effectmedium) filling most of the view (40×20×40, 48 steps) | `EffectMediumsEnabled` (or lower `Steps`) | 3.7 ms GPU (1.8 ms at 16 steps) | none |
| Screen-space reflections (PostProcessing) | `ScreenSpaceReflections` | 0.8 ms GPU (`Medium`), 1.5 ms (`High`) | none |
| [VolumetricClouds](api/lighting.md#volumetricclouds) looking at the sky | `VolumetricCloudsEnabled` (or `Quality`) | 0.15 ms GPU (`Low`), 0.36 ms (`Medium`), 0.72 ms (`High`) | none; noise freed after 10 s |
| [ReflectionProbe](api/lighting.md#reflectionprobe), `Realtime` with `UpdateInterval = 0` | `ReflectionProbesEnabled` | one extra scene render per frame plus 0.6 to 0.7 ms GPU of filtering, up to about 7 ms CPU | `Baked` probes cost nothing after their capture |
| Material `Pattern = Organic` on a large textured surface | `OrganicPatternsEnabled` | +0.35 ms GPU at 1600×900 (about 1 to 4 ms at 4K) | none |
| Material `Mapping = Triplanar` | `TriplanarMappingEnabled` | +0.05 ms GPU, +0.3 ms together with Organic | none |
| Material `Glow` | `GlowEnabled` | about 0.1 ms GPU for the glow passes, however many parts glow | none |
| Material `Transmission` (60 glass panes on screen) | `TransmissionEnabled` | 0.05 to 0.2 ms GPU plus a copy of the scene | none |
| [PostProcessingVolume](api/lighting.md#postprocessingvolume) on Workspace, cel + outline | `PostVolumesEnabled` | 0.2 to 0.3 ms GPU, about 0.7 ms CPU per frame (grows with the number of covered parts) | none |
| 100 moving [Trail](api/world.md#trail)s | `TrailsEnabled` | about 1.4 ms CPU per frame | trails on parts that stand still cost almost nothing |
| [SkyImage](api/lighting.md#skyimage) `UseForLighting` | `SkyLightingEnabled` | filtered once when the image changes, then nothing | none |
| `Realistic` lighting's sky reflections | none needed | refiltered only when the sun, moon or haze moves visibly (it used to cost about 0.7 ms GPU every frame) | none |
| [LensFlare](api/lighting.md#lensflare) | `LensFlaresEnabled` | under 0.05 ms, one occlusion ray per flare | none |
| [LightTexture](api/lighting.md#lighttexture) | `LightTexturesEnabled` | not measurable | none |
| Depth of field, motion blur, colour grading LUT (PostProcessing) | their own properties | 0.04 to 0.1 ms GPU each | none |
| [Highlight](api/world.md#highlight) | none needed | about 0.1 ms GPU for the composite, plus a mask camera (see below) | none |
| [VideoFrame](api/video.md), one 1080p video | `Pause()` | decoded on its own thread; not measurable on the main thread | a paused video closes its decoder after 2 s |
| [OverlapBox](overlap-boxes.md), 4,050 layered parts filling the view | none (it changes what is visible) | +0.2 to 0.3 ms GPU over the same parts drawn plainly | none |

The costs were measured in the player at 1600×900 on an RTX 4070 with `Realistic` lighting: GPU time from `SHADE_FRAME_TIMINGS`. CPU costs depend on the machine and are given where the feature mostly costs CPU time.

```lua
local manager = game:GetService("LightingService").LightManager
manager.VolumetricCloudsEnabled = false
manager.TrailsEnabled = false
```

## Graphics quality

`RunService.GraphicsQuality` (`Automatic`, `Low`, `Medium`, `High`, `Ultra`) is a preset for a game's graphics settings menu. It only ever lowers what the game turns on and never changes the LightManager or PostProcessing properties, so setting it back to `Automatic` restores the game's look. `Low` turns off part-light shadows, ambient occlusion, glow, transmission, organic and triplanar mapping, FogVolumes, volumetric clouds, reflection probes, screen-space reflections, depth of field and motion blur; `Medium` and `High` cap them instead. The lower presets also use fewer ambient occlusion samples, smaller shadow maps and a cheaper sky, and they cap how many part lights cast shadows (each shadow-casting point light renders the scene six more times, so dozens of them can cost more than everything else together). See [RunService](api/services/RunService.md#graphics-quality) for the full table.

```lua
local RunService = game:GetService("RunService")
RunService.GraphicsQuality = Enum.GraphicsQuality.Low
RunService.RenderScale = 0.75
```

On a weak GPU, `RenderScale` below 1 is the biggest single saving: every pass runs on fewer pixels.

## CPU: parts and scripts

Most frames are limited by the main thread, not the GPU. What costs main-thread time:

- **Part count.** Every part is an entity the renderer culls and uploads each frame, even when it never changes. 10,000 static parts cost about 3 ms of main-thread time on a fast desktop CPU, whether or not they collide. Plain anchored parts are merged into static batches after half a second, which saves GPU time but not this per-entity cost. A [NaniteGroup](large-maps.md) cuts it further for far-away parts.
- **Adding or removing instances in Workspace every frame.** The renderer, physics and the engine's cached instance lists only process what moved: adding, removing or reparenting a part, a Folder or a Model costs work in proportion to that subtree (plus the physics assemblies it touches), not to the size of the map. Spawning or destroying one part per frame next to 10,000 others costs about as much as a static scene. A new part still needs a render entity and a collider, and the raycast cache compares its part list when the next raycast runs, so for very high spawn rates reusing projectiles (moving them is cheap) is still faster than destroying and re-creating them.
- **Moving many parts from scripts.** Each moved part is re-synced with physics and the renderer. Hundreds per frame are fine; thousands add up (1,000 parts moved every frame cost several milliseconds). Move a Model with `PivotTo` or animate with Bones instead of moving each part.
- **Colliders nothing needs.** A part with both `CanCollide` and `CanTouch` off gets no physics collider, so decoration (including dense MeshParts) costs physics nothing; raycasts and the mouse still find it while `CanQuery` is on. A part with only `CanCollide` off is a touch sensor, tested every physics step against the parts it overlaps; anchored parts never touch each other, so an anchored sensor is only tested against unanchored parts.
- **Effects that follow parts every frame:** Trails (about 1.4 ms per 100 moving trails), PostProcessingVolumes over many parts, Realtime reflection probes.
- **Extra cameras.** Each enabled [Highlight](api/world.md#highlight) set and each [PostProcessingVolume](post-volumes.md) setup adds one mask camera, and every ViewportFrame and reflection-probe face is a camera too. Every camera culls all parts once more per frame: with 10,000 parts a Highlight costs about 2 ms of main-thread time even when it covers four parts.

Video decoding, mesh simplification, shader compiles, texture decoding, fog mask bakes and reflection-probe filtering run on other threads or the GPU and do not slow the main thread.

## Hitches

A hitch is one long frame rather than a slow average. The usual causes:

- **First use of a material or effect.** The GPU pipeline for a new combination (a new Material option, Glow, Transmission, a post effect, a shader) is compiled the first time it is drawn, on a background thread. Until it is ready the affected parts or passes are skipped, so a frame can come out without them or a little brighter for a moment, but the frame rate does not stop. When a game starts and after a scene switch the view shows the clear colour until the pipelines it queued are ready (at most 2 seconds), so the first frames are never half drawn; materials that appear later can still pop in. To avoid it in a game, show new materials and effects once during loading, for example by preloading them in [RenderedStorage](api/services/RenderedStorage.md).
- **Large trees entering Workspace at once.** Moving a 10,000-part model into Workspace in one step spawns all its parts, colliders and raycast entries on that frame. Preload it in RenderedStorage first, or bring it in in pieces over a few frames.
- **Reflection probe captures** render the scene six more times over six frames; `Baked` probes do it once.
- **Script work.** A script that loops over thousands of instances in one resume shows up as a single long frame. Spread such work with `task.wait()`.

Everything Shade does on the main thread is meant to be short; disk reads, decoding and compiling happen on worker threads. If you find a hitch that is not explained here, `SHADE_FRAME_TIMINGS=1` shows whether it is the main thread (`main_cpu`) or the GPU.
