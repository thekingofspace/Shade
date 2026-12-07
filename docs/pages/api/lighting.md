# Lighting

These classes set up the sky, the time of day, clouds, sky images, volumetric clouds, fog, color grading and the lights attached to parts. The sky and screen effects live in [LightingService](services/LightingService.md); part lights live inside parts. [FogVolume](#fogvolume)s and [ReflectionProbe](#reflectionprobe)s are boxes in Workspace, and [LightTexture](#lighttexture) and [LensFlare](#lensflare) go inside a light or the TimeOfDay.

The environment classes only work in this layout:

```text
LightingService
├── Skybox
│   ├── TimeOfDay
│   ├── Clouds (up to four layers)
│   ├── SkyImage
│   ├── VolumetricClouds
│   └── Atmosphere
├── PostProcessing
└── LightManager
```

The engine uses the first Skybox in LightingService, and inside it the first TimeOfDay and Atmosphere, up to four enabled Clouds layers, the first enabled SkyImage that has an image, and the first enabled VolumetricClouds. Studio only inserts TimeOfDay, Clouds, SkyImage, VolumetricClouds and Atmosphere into a Skybox, and PostProcessing and LightManager into LightingService. `LightingService.Technology` switches between `Soft` and `Realistic` lighting; `Realistic`, the default, uses a physical atmosphere and sun shadows.

## Skybox

The container for the sky. Inherits from [BaseInstance](instance.md#baseinstance).

With a Skybox in LightingService, the scene gets a sky dome, a moving sun and moon, and the sky light that goes with them. Without one, the sun shines from a fixed direction over a plain dark background, and there are no clouds or fog. A Skybox without a [TimeOfDay](#timeofday) draws no sun, moon or stars, and lights the scene as at 14:00.

New scenes start with one Skybox. It adds no properties, methods or events.

## TimeOfDay

The clock, the sun, the moon, the stars and the sky colors. Put it inside the [Skybox](#skybox). Inherits from [BaseInstance](instance.md#baseinstance).

The sun rises toward +X at 6:00, is highest at 12:00 and sets toward -X at 18:00. `Latitude` tilts its path. The moon is always opposite the sun.

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| ClockTime | `number` | `14` | Hours since midnight (0 to 24). |
| CycleSpeed | `number` | `0` | How fast the clock runs, in game minutes per real second (-1440 to 1440). `60` makes an hour pass every second; negative values run backward. The clock only moves while the game runs. |
| Latitude | `number` | `23.5` | Tilts the sun's path in degrees (-90 to 90). At 0 the noon sun is straight overhead. |
| SunTexture | `AssetRef?` | `nil` | Image drawn for the sun. `nil` uses the built-in sun. |
| SunSize | `number` | `2.5` | Size of the sun in degrees across (0.1 to 45). |
| SunColor | [Color3](datatypes.md#color3) | `Color3.new(1, 0.95, 0.86)` | Color of the sun and of sunlight. |
| SunBrightness | `number` | `1` | Brightness of the sun and of sunlight (0 to 10). |
| SunRays | `boolean` | `true` | Draws light streaks around the sun. |
| SunRaysIntensity | `number` | `0.25` | Strength of the streaks (0 to 1). |
| SunRaysSpread | `number` | `0.4` | How far the streaks spread (0 to 1). |
| MoonTexture | `AssetRef?` | `nil` | Image drawn for the moon. `nil` uses the built-in moon. |
| MoonSize | `number` | `2` | Size of the moon in degrees across (0.1 to 45). |
| MoonColor | [Color3](datatypes.md#color3) | `Color3.new(0.82, 0.87, 1)` | Color of the moon and of moonlight. |
| MoonBrightness | `number` | `0.35` | Brightness of the moon and of moonlight (0 to 10). |
| MoonPhase | `number` | `0.5` | Phase of the moon (0 to 1). It changes how the moon looks and how strong moonlight is: 0.5 is the brightest, 0 and 1 the dimmest. |
| StarsEnabled | `boolean` | `true` | Shows stars at night. |
| StarCount | `number` | `3000` | How many stars (0 to 20000). |
| StarBrightness | `number` | `1` | Brightness of the stars (0 to 5). |
| StarTexture | `AssetRef?` | `nil` | A star map wrapped around the whole sky, laid out by longitude and latitude. When set, it replaces the generated stars and `StarCount` has no effect. |
| DaySkyColor | [Color3](datatypes.md#color3) | `Color3.new(0.24, 0.47, 0.85)` | Top of the sky by day. |
| DayHorizonColor | [Color3](datatypes.md#color3) | `Color3.new(0.66, 0.79, 0.93)` | Horizon by day. It also tints the daytime ambient light. |
| SunsetColor | [Color3](datatypes.md#color3) | `Color3.new(0.98, 0.52, 0.28)` | Horizon and sky glow at sunrise and sunset. |
| NightSkyColor | [Color3](datatypes.md#color3) | `Color3.new(0.06, 0.09, 0.2)` | Top of the sky at night. |
| NightHorizonColor | [Color3](datatypes.md#color3) | `Color3.new(0.13, 0.17, 0.3)` | Horizon at night. It also tints the night ambient light. |

With Realistic lighting, the physical atmosphere draws the day sky in place of `DaySkyColor` and `DayHorizonColor`, except in dense fog.

```lua
local lighting = game:GetService("LightingService")
local clock = lighting.Skybox.TimeOfDay
clock.ClockTime = 18
clock.CycleSpeed = 10
clock.SunsetColor = Color3.fromRGB(255, 110, 60)
```

### Methods

#### GetSunDirection

`GetSunDirection(): Vector3`

Returns a unit vector pointing from the world toward the sun. Its `Y` is below 0 at night.

```lua
local sun = clock:GetSunDirection()
if sun.Y < 0 then
	print("The sun is down")
end
```

#### GetMoonDirection

`GetMoonDirection(): Vector3`

Returns a unit vector pointing toward the moon, opposite the sun.

#### GetMinutesAfterMidnight

`GetMinutesAfterMidnight(): number`

Returns `ClockTime * 60`.

#### SetMinutesAfterMidnight

`SetMinutesAfterMidnight(minutes: number): ()`

Sets `ClockTime` to `minutes / 60`, wrapped into 0 to 24 hours.

```lua
clock:SetMinutesAfterMidnight(6 * 60 + 30)
```

It adds no events.

## Clouds

One cloud layer on the sky dome. Put it inside the [Skybox](#skybox). Inherits from [BaseInstance](instance.md#baseinstance).

A Skybox draws up to four enabled Clouds as separate layers, from the highest `Altitude` down, so lower layers cover higher ones: a high, thin, stretched layer makes cirrus over low, puffy clouds. A single Clouds with the default `Altitude` and `Stretch` looks exactly like the one cloud layer of older scenes. Layers are painted on the sky and never get closer as the camera moves; for clouds you can fly through, use [VolumetricClouds](#volumetricclouds).

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Enabled | `boolean` | `true` | Hides the layer when `false`. Disabled layers don't count toward the four. |
| Cover | `number` | `0.45` | How much of the sky is covered (0 to 1). |
| Density | `number` | `0.8` | How thick the clouds look (0 to 1). |
| Color | [Color3](datatypes.md#color3) | `Color3.new(1, 1, 1)` | Cloud color in daylight. Sunsets and night tint it. |
| Scale | `number` | `1` | Size of the cloud shapes (0.1 to 10). |
| Altitude | `number` | `2000` | Height of the layer in studs (100 to 20000). Higher layers draw behind lower ones, look smaller and drift more slowly. |
| Speed | `number` | `1` | How fast the clouds drift (0 to 50). |
| WindAngle | `number` | `30` | Direction the clouds drift, in degrees (0 to 360). |
| Stretch | `number` | `1` | Stretches the shapes along `WindAngle` (1 to 8); 4 to 8 gives cirrus streaks. |

```lua
local skybox = game:GetService("LightingService").Skybox
local cirrus = Instance.new("Clouds")
cirrus.Altitude = 9000
cirrus.Density = 0.45
cirrus.Stretch = 6
cirrus.Parent = skybox
```

It adds no methods or events.

## SkyImage

Replaces the generated sky with your own images. Put it inside the [Skybox](#skybox). Inherits from [BaseInstance](instance.md#baseinstance).

Give it either one equirectangular panorama (`Panorama`, 2:1, `.hdr`, `.exr`, `.png` or `.jpg`, such as an HDRI) or six cube faces. `Panorama` wins when both are set; a missing face is black. Faces are the views from inside the cube: `Front` looks along -Z (a new camera's look direction), `Right` along +X, and `Top` looks up with `Front` at its bottom edge. The center of a panorama faces `Front`.

The images are decoded into a cube map (at most 1024 pixels per face, HDR kept) on a worker thread and released when the SkyImage is disabled or removed. [TimeOfDay](#timeofday) still places the sun and sets the sunlight and exposure; Clouds layers and VolumetricClouds draw over the image. With `Realistic` lighting an active SkyImage replaces the physical atmosphere (its sky, sun disk and reflections).

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Enabled | `boolean` | `true` | Turns the image off and brings back the generated sky. |
| Panorama | `AssetRef?` | `nil` | An equirectangular image around the whole sky. |
| Rotation | `number` | `0` | Turns the image (and its lighting) around the vertical axis, in degrees (0 to 360). |
| Tint | [Color3](datatypes.md#color3) | `Color3.new(1, 1, 1)` | Multiplies the image color. |
| Brightness | `number` | `1` | Multiplies the image brightness on screen (0 to 10). |
| Right, Left, Top, Bottom, Front, Back | `AssetRef?` | `nil` | The six cube faces. |
| UseForLighting | `boolean` | `true` | Lights the scene from the image: reflections and ambient light come from a filtered copy of it (the sun and other very bright spots capped so shiny parts don't sparkle), and the flat ambient light drops to a small fill. The copy is filtered once when the image changes, so it costs nothing per frame afterwards. `LightManager.SkyLightingEnabled` switches it off for every sky image. |
| LightingBrightness | `number` | `1` | Multiplies the light from the image (0 to 10). `LightManager.AmbientBrightness` also scales it. |
| ShowSun | `boolean` | `false` | Draws the generated sun, glow and rays over the image. |
| ShowMoon | `boolean` | `false` | Draws the generated moon over the image. |
| ShowStars | `boolean` | `false` | Draws the generated stars over the image at night. |
| ApplyFog | `boolean` | `true` | Lets the Atmosphere haze cover the image near the horizon, and dense fog all of it. When `false` the image is shown untouched, below the horizon too. |

```lua
local AssetService = game:GetService("AssetService")
local sky = Instance.new("SkyImage")
sky.Panorama = AssetService:GetAsset("skies/meadow.hdr")
sky.Rotation = 120
sky.Parent = game:GetService("LightingService").Skybox
```

It adds no methods or events.

## VolumetricClouds

Thick 3D clouds in the world that you can fly into and through. Put it inside the [Skybox](#skybox). Inherits from [BaseInstance](instance.md#baseinstance).

The clouds fill a layer from `Altitude` to `Altitude + Thickness` studs over the whole map. They are lit by the sun, or the moon at night, plus sky light; they drift with the wind, cast shadows on parts and terrain (up to 4000 studs from the camera), and fade into the Atmosphere fog with distance. Parts and terrain hide the clouds behind them and can stand inside them. The clouds are raymarched at reduced resolution, smoothed over several frames and upscaled with the depth buffer. Without an enabled VolumetricClouds nothing is rendered or kept in memory.

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Enabled | `boolean` | `true` | Turns the clouds off. |
| Cover | `number` | `0.5` | How much of the sky is cloudy (0 to 1); about 0.9 is overcast. |
| Density | `number` | `0.5` | How opaque the clouds are (0 to 1). |
| Quality | [Enum.CloudQuality](enums.md#cloudquality) | `Medium` | `Low`: quarter resolution, fewer steps, no detail noise. `Medium`: half resolution. `High`: half resolution and twice the steps. |
| Distance | `number` | `20000` | How far clouds are drawn, in studs (500 to 100000). They fade over the last 40%. |
| Altitude | `number` | `600` | Height of the cloud base, in studs. |
| Thickness | `number` | `500` | Height of the cloud layer, in studs (10 to 10000). |
| Scale | `number` | `1` | Size of the cloud shapes (0.05 to 20). |
| Detail | `number` | `0.6` | Small-scale erosion of the cloud edges (0 to 1). |
| Color | [Color3](datatypes.md#color3) | `Color3.new(1, 1, 1)` | Cloud color in full light. |
| Absorption | `number` | `0.3` | How dark interiors and undersides get (0 to 1). |
| CastShadows | `boolean` | `true` | Darkens the world under thick clouds. |
| Speed | `number` | `10` | Wind speed in studs per second (0 to 1000). |
| WindAngle | `number` | `30` | Wind direction in degrees (0 to 360). |

```lua
local clouds = Instance.new("VolumetricClouds")
clouds.Altitude = 400
clouds.Thickness = 600
clouds.Quality = Enum.CloudQuality.High
clouds.Parent = game:GetService("LightingService").Skybox
```

It adds no methods or events.

## Atmosphere

Distance fog and the haze on the sky. Put it inside the [Skybox](#skybox). Inherits from [BaseInstance](instance.md#baseinstance).

`Density` sets how far you can see: at 0 there is no distance fog, and at 1 the fog closes in to about 12 studs. Dense fog also dims the sun. With Realistic lighting, dense fog covers the sky dome too, so the sky fades into the fog instead of showing through it.

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Density | `number` | `0.35` | Thickness of the fog (0 to 1). |
| Offset | `number` | `0.25` | How high the haze climbs up the sky from the horizon (0 to 1). |
| Color | [Color3](datatypes.md#color3) | `Color3.new(0.78, 0.81, 0.86)` | Color of the fog and haze in daylight. Night and dusk change it. |
| Decay | [Color3](datatypes.md#color3) | `Color3.new(0.58, 0.47, 0.4)` | Color of the glow around the sun near the horizon, strongest at sunset. It also tints the fog at dusk. |
| FogHeight | `number` | `0` | Raises the haze further up the sky, on top of `Offset` (0 to 1). |
| Glare | `number` | `0.3` | Strength of the glow around the sun, in the sky and in the fog when looking toward it (0 to 10). |
| Haze | `number` | `1` | Strength of the haze near the horizon (0 to 10). |

```lua
local atmosphere = game:GetService("LightingService").Skybox.Atmosphere
atmosphere.Density = 0.8
atmosphere.Color = Color3.fromRGB(180, 190, 200)
```

It adds no methods or events.

## PostProcessing

Color grading and lens effects for the whole screen. Put it inside [LightingService](services/LightingService.md). Inherits from [BaseInstance](instance.md#baseinstance).

The first enabled PostProcessing in LightingService is used. Without one, the defaults below apply, except that bloom is 0.08 with Realistic lighting and off with Soft. Either way, the engine lowers saturation and raises contrast a little at night.

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Enabled | `boolean` | `true` | A disabled PostProcessing is skipped. |
| Exposure | `number` | `0` | Exposure offset in stops (-8 to 8). |
| Brightness | `number` | `0` | Brightens or darkens the image (-1 to 1). |
| Contrast | `number` | `0` | Raises or lowers contrast (-1 to 1). |
| Saturation | `number` | `0` | Raises or lowers saturation; -1 is grayscale (-1 to 1). |
| Temperature | `number` | `0` | Shifts the white balance warmer or cooler (-1 to 1). |
| Tint | `number` | `0` | Shifts the white balance along the green and magenta axis (-1 to 1). |
| Hue | `number` | `0` | Rotates all hues, in degrees (-180 to 180). |
| TintColor | [Color3](datatypes.md#color3) | `Color3.new(1, 1, 1)` | Multiplies the final image. White changes nothing. |
| BloomIntensity | `number` | `0.12` | Strength of the glow around bright areas (0 to 1). 0 turns bloom off. |
| BloomThreshold | `number` | `0` | Brightness above which areas start to bloom (0 to 10). |
| Vignette | `number` | `0` | Darkening of the screen edges (0 to 1). |
| VignetteColor | [Color3](datatypes.md#color3) | `Color3.new(0, 0, 0)` | Color of the vignette. |
| ChromaticAberration | `number` | `0` | Color fringing toward the screen edges (0 to 1). |
| Shader | `AssetRef?` | `nil` | A shader asset. It is stored and saved, but the current renderer does not apply it. |
| Tonemapper | [Enum.Tonemapper](enums.md#tonemapper) | `Automatic` | The tone mapping curve. `Automatic` is `TonyMcMapface` with Realistic lighting and `ReinhardLuminance` with Soft lighting. |
| ColorGradingLUT | `AssetRef?` | `nil` | A color lookup table applied after tone mapping: a PNG strip N*N wide and N tall (red to the right, green downward, one square per blue level) or a `.cube` file. |
| LUTIntensity | `number` | `1` | How much of the LUT to apply (0 to 1). |
| DepthOfField | `boolean` | `false` | Blurs what is nearer or farther than `FocusDistance`. |
| FocusDistance | `number` | `30` | Distance in studs that is sharp (0.1 to 10000). |
| Aperture | `number` | `2.8` | Works like a lens f-number (0.5 to 64); lower blurs more. |
| DepthOfFieldMode | [Enum.DepthOfFieldMode](enums.md#depthoffieldmode) | `Gaussian` | `Gaussian` is a cheap blur; `Bokeh` draws hexagonal highlights and costs more. |
| MaxBlur | `number` | `48` | Largest blur in pixels across (1 to 128). |
| MotionBlur | `boolean` | `false` | Blurs motion. Adds a motion vector prepass while on. |
| ShutterAngle | `number` | `180` | Shutter in degrees of a frame (0 to 360). |
| MotionBlurSamples | `number` | `4` | Samples per pixel (1 to 32). |
| ScreenSpaceReflections | `boolean` | `false` | Traces reflections of what is on screen on smooth surfaces. Switches opaque parts to deferred rendering and MSAA to FXAA while on. Only visible in the player and compiled games, not in Studio's viewport. |
| ReflectionQuality | [Enum.ReflectionQuality](enums.md#reflectionquality) | `Medium` | Tracing steps for screen-space reflections. |

```lua
local post = Instance.new("PostProcessing")
post.Saturation = -0.3
post.Vignette = 0.4
post.Parent = game:GetService("LightingService")
```

Studio shows the depth of field, motion blur and reflection settings only while their switch is on. Every effect here is off by default and adds no pass, prepass or camera until it is turned on:

- Depth of field reads the depth buffer the camera already has and adds two blur passes.
- Motion blur adds a motion vector prepass (one more geometry pass) and one blur pass; turning it off removes the prepass unless TAA uses it.
- Screen-space reflections need deferred rendering: the camera gets a depth and deferred prepass, opaque parts render into a G-buffer, and MSAA becomes FXAA. Every other camera that draws parts gets the same prepasses. Turning it off restores forward rendering. [ReflectionProbe](#reflectionprobe)s are the cheaper alternative for static rooms, and the two combine: probes fill in what is off screen.
- The LUT is one full-screen pass after tone mapping and before FXAA.
- `Tonemapper` only swaps the curve of the tone mapping pass that always runs.

It adds no methods or events.

## PostProcessingVolume

Screen effects for one group of parts instead of the whole screen. Put it in a Model, Folder, part or [LayerInstance](classes/LayerInstance.md) in Workspace, or set its `Adornee`, and put effects inside it. Inherits from [BaseInstance](instance.md#baseinstance). See [Post-processing volumes](../post-volumes.md) for the full guide.

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Adornee | `Instance?` | `nil` | The Model, Folder, part or LayerInstance whose parts get the effects. `nil` means the parent. |
| Enabled | `boolean` | `true` | A disabled volume is ignored; its parts fall back to an enclosing volume. |

The effects inherit from [PostEffect](classes/PostEffect.md), which has `Enabled` and `Intensity` (0 to 1), and apply in child order:

| Effect | Properties |
| --- | --- |
| [OutlineEffect](classes/OutlineEffect.md) | `Color`, `Thickness` (pixels), `DepthThreshold`, `NormalThreshold` (degrees) |
| [CelShadingEffect](classes/CelShadingEffect.md) | `Bands`, `Smoothness`, `ShadowTint` |
| [PosterizeEffect](classes/PosterizeEffect.md) | `Levels` |
| [PixelateEffect](classes/PixelateEffect.md) | `PixelSize` (pixels) |
| [ColorGradeEffect](classes/ColorGradeEffect.md) | `Exposure`, `Brightness`, `Contrast`, `Saturation`, `Temperature`, `Tint`, `Hue`, `TintColor`, as in PostProcessing |
| [BlurEffect](classes/BlurEffect.md) | `Radius` (pixels) |
| [ShaderEffect](classes/ShaderEffect.md) | `Shader`: a [post shader](../shaders.md#post-shaders); plus the `SetParameter`/`SetTexture` methods of a Material |

```lua
local volume = Instance.new("PostProcessingVolume")
Instance.new("CelShadingEffect").Parent = volume
Instance.new("OutlineEffect").Parent = volume
volume.Parent = workspace.Hero
```

Volume effects run after tone mapping and before the `ColorGradingLUT` and FXAA, on top of this PostProcessing.

## LightManager

Global settings for every part light and for the ambient light, and the master switches for every expensive lighting and effect feature. Put it inside [LightingService](services/LightingService.md). Inherits from [BaseInstance](instance.md#baseinstance).

The first LightManager in LightingService is used. Without one, the defaults below apply.

Every `...Enabled` switch below turns a feature off everywhere at once without touching the instances that use it, and frees what the feature keeps on the GPU. Switching it back on brings everything back as it was. They are meant for graphics settings menus and for finding what makes a scene slow; see [Performance](../performance.md) for what each one costs. `RunService.GraphicsQuality` can lower them further on a player's machine without changing the values you set here.

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Enabled | `boolean` | `true` | When `false`, no part light shines and no [PartLight](#partlight) glows. |
| Brightness | `number` | `1` | Multiplies the `Brightness` of every light (0 to 10). |
| RangeScale | `number` | `1` | Multiplies the `Range` of every light (0 to 10). |
| ShadowsEnabled | `boolean` | `true` | When `false`, no part light casts shadows. |
| AmbientColor | [Color3](datatypes.md#color3) | `Color3.new(1, 1, 1)` | Multiplies the ambient light color. |
| AmbientBrightness | `number` | `1` | Multiplies the ambient light brightness (0 to 10). |
| VolumetricsEnabled | `boolean` | `true` | Master switch for [FogVolume](#fogvolume)s and light beams. |
| VolumetricSteps | `number` | `64` | Raymarching steps through each FogVolume (4 to 256). Fewer steps are faster but blockier. |
| SunVolumetric | `boolean` | `false` | Lets the sun (and the moon) light FogVolumes and cast shafts through them. Needs Realistic lighting for shafts. |
| ReflectionProbesEnabled | `boolean` | `true` | Master switch for [ReflectionProbe](#reflectionprobe)s. When `false` they are freed. |
| SkyLightingEnabled | `boolean` | `true` | Master switch for [SkyImage](#skyimage) `UseForLighting`. When `false`, sky images still show but no longer light the scene, and the lighting maps are freed. |
| VolumetricCloudsEnabled | `boolean` | `true` | Master switch for [VolumetricClouds](#volumetricclouds). When `false`, no clouds are drawn and their textures are freed. |
| GlowEnabled | `boolean` | `true` | Master switch for Material `Glow` (and overlap-box `EdgeGlow`). When `false`, glowing parts keep their emissive color but lose the halo, and the glow passes stop. |
| LensFlaresEnabled | `boolean` | `true` | Master switch for [LensFlare](#lensflare)s. |
| LightTexturesEnabled | `boolean` | `true` | Master switch for [LightTexture](#lighttexture)s. Lights shine without their texture while it is `false`. |
| PostVolumesEnabled | `boolean` | `true` | Master switch for [PostProcessingVolume](#postprocessingvolume)s. When `false`, no volume effect runs and their mask camera is freed. |
| TrailsEnabled | `boolean` | `true` | Master switch for [Trail](world.md#trail)s. When `false`, no trail is drawn or updated; re-enabled trails start fresh. |
| EffectMediumsEnabled | `boolean` | `true` | Master switch for [EffectMedium](world.md#effectmedium)s. When `false`, none is drawn and their materials are freed. |
| TransmissionEnabled | `boolean` | `true` | Master switch for Material `Transmission`. When `false`, glass is drawn as an opaque surface and the scene copies for refraction stop. |
| OrganicPatternsEnabled | `boolean` | `true` | When `false`, Materials with `Pattern = Organic` draw their maps as `Regular` tiling. |
| TriplanarMappingEnabled | `boolean` | `true` | When `false`, Materials with `Mapping = Triplanar` use `Tiled` mapping instead (box-projected, one texture sample per map). |

```lua
local manager = game:GetService("LightingService").LightManager
manager.Brightness = 0.5
manager.ShadowsEnabled = false
manager.VolumetricCloudsEnabled = false
```

In Studio's Properties panel, `VolumetricSteps` and `SunVolumetric` are hidden while `VolumetricsEnabled` is off.

It adds no methods or events.

## Light

The abstract base class of part lights: [PointLight](#pointlight), [SpotLight](#spotlight), [SurfaceLight](#surfacelight) and [PartLight](#partlight). Inherits from [BaseInstance](instance.md#baseinstance).

A light shines only when its parent is a [BasePart](world.md#basepart) inside [Workspace](services/Workspace.md); it follows the part. Studio's insert menu only adds lights to parts. The [LightManager](#lightmanager) scales every light: the final brightness is `Brightness * LightManager.Brightness`, the final range is `Range * LightManager.RangeScale`, and a light casts shadows only when both `CastShadow` and `LightManager.ShadowsEnabled` are on.

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Enabled | `boolean` | `true` | Turns the light off when `false`. |
| Color | [Color3](datatypes.md#color3) | `Color3.new(1, 1, 1)` | Color of the light. |
| Brightness | `number` | `1` | Strength of the light (0 to 100). |
| Range | `number` | `16` | How far the light reaches, in studs (0 to 120). |
| CastShadow | `boolean` | `false` | Whether the light casts shadows. |
| Volumetric | `boolean` | `false` | Shines visible beams through [FogVolume](#fogvolume)s. With `CastShadow`, parts carve shafts out of the beam. |

It adds no methods or events.

## PointLight

Light from the part's center in every direction. Inherits from [Light](#light).

```lua
local lamp = workspace.Lamp
local light = Instance.new("PointLight")
light.Color = Color3.fromRGB(255, 200, 140)
light.Range = 24
light.Parent = lamp
```

It adds no properties, methods or events.

## SpotLight

A cone of light from the part's center toward one of its faces. Inherits from [Light](#light).

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Angle | `number` | `90` | Full width of the cone in degrees (0 to 180). The edge fades over the outer fifth of the cone. |
| Face | [Enum.NormalId](enums.md#normalid) | `Front` | The face the light points out of, in the part's own space. |

```lua
local spot = Instance.new("SpotLight")
spot.Face = Enum.NormalId.Bottom
spot.Angle = 60
spot.Brightness = 3
spot.Parent = workspace.CeilingLamp
```

It adds no methods or events.

## SurfaceLight

Light from one whole face of the part, shaped like that face. Inherits from [Light](#light).

The light is a rectangle the size of the face, shining outward. Rectangle lights can't cast shadows, so when `CastShadow` is on, the light is drawn as a spot light from the face instead, with `Angle` as its cone.

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Angle | `number` | `90` | Cone width in degrees, used only when `CastShadow` is on (0 to 180). |
| Face | [Enum.NormalId](enums.md#normalid) | `Front` | The face that gives off light. |

```lua
local panel = Instance.new("SurfaceLight")
panel.Face = Enum.NormalId.Bottom
panel.Parent = workspace.LightPanel
```

It adds no methods or events.

## PartLight

Makes the whole part a light source. Inherits from [Light](#light).

The part glows in the light's `Color`, scaled by `Brightness`, and lights its surroundings from its center. The light source is about as wide as the part's smallest side, so the light looks soft. The default `Range` of a new PartLight is 12 studs. Only the first enabled PartLight in a part makes it glow.

```lua
local bulb = Instance.new("PartLight")
bulb.Color = Color3.fromRGB(120, 200, 255)
bulb.Brightness = 2
bulb.Parent = workspace.Crystal
```

It adds no properties, methods or events.

## Volumetric lighting

Light beams and god rays come from two pieces:

- a [FogVolume](#fogvolume), a box of fog that light can scatter in;
- a light that scatters in it: any part light with `Volumetric` on, or the sun with `LightManager.SunVolumetric` on.

Beams only exist inside FogVolumes. A volumetric light outside every FogVolume looks like any other light, and a FogVolume with no volumetric light is only lit by the ambient light. Shafts (light cut by shadows) need the light's shadows: `CastShadow` on a part light, and Realistic lighting for the sun. A SurfaceLight scatters only while it casts shadows.

For sun shafts across the whole map, put one large, thin FogVolume with `FollowCamera` on: it stays centered on the camera. A FogVolume is drawn by raymarching every pixel it covers `LightManager.VolumetricSteps` times, so a camera-sized volume costs that on the whole screen; keep `Density` low and lower the steps if it is too slow. The camera only gets the fog pass while an enabled FogVolume exists, and `LightManager.VolumetricsEnabled` switches everything off.

```lua
local manager = game:GetService("LightingService").LightManager
manager.SunVolumetric = true
manager.VolumetricSteps = 32

local haze = Instance.new("FogVolume")
haze.FollowCamera = true
haze.Size = Vector3.new(240, 80, 240)
haze.Density = 0.006
haze.Parent = workspace
```

## FogVolume

A box of local fog. Inherits from [BaseInstance](instance.md#baseinstance). Only FogVolumes in [Workspace](services/Workspace.md) are drawn; `CFrame` is relative to a parent BasePart, Model, Bone or EffectMedium.

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| CFrame | [CFrame](datatypes.md#cframe) | identity | Center and rotation of the box. |
| Position | [Vector3](datatypes.md#vector3) | `0, 0, 0` | The position part of `CFrame`. Not saved. |
| Size | [Vector3](datatypes.md#vector3) | `32, 12, 32` | Size of the box in studs. |
| FollowCamera | `boolean` | `false` | Centers the box on the camera; `CFrame.Position` becomes an offset. |
| Enabled | `boolean` | `true` | Hides the fog when `false`. |
| Color | [Color3](datatypes.md#color3) | `Color3.new(1, 1, 1)` | Color the fog scatters. |
| Density | `number` | `0.03` | Thickness per stud (0 to 10). It adds up across the box: 0.01 is light haze in a 30-stud room, about 0.005 for a camera-sized haze. |
| Absorption | `number` | `0.3` | Light swallowed per step (0 to 10). |
| Scattering | `number` | `0.3` | Light scattered per step (0 to 10). |
| ScatteringAsymmetry | `number` | `0.5` | How much light scatters toward the camera (-0.95 to 0.95). |
| LightIntensity | `number` | `1` | Multiplies the light the fog receives (0 to 100). |
| LightTint | [Color3](datatypes.md#color3) | `Color3.new(1, 1, 1)` | Tints the light the fog receives. |
| Noise | `number` | `0` | How patchy the fog is (0 to 1). |
| Wind | [Vector3](datatypes.md#vector3) | `0, 0, 0` | How fast the noise drifts, in studs per second. |

It adds no methods or events.

## LightTexture

Projects an image through a light (a gobo). Put it in a SpotLight, PointLight or PartLight, or in the TimeOfDay for the sun. Inherits from [BaseInstance](instance.md#baseinstance). Only the red channel is read. Needs GPU texture binding arrays; without them the Output warns once and lights shine untextured.

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Enabled | `boolean` | `true` | Turns the texture off when `false`. |
| Texture | `AssetRef?` | `nil` | The image to project. |
| Layout | [Enum.LightTextureLayout](enums.md#lighttexturelayout) | `CrossVertical` | Cube map layout for point lights. |
| Tiled | `boolean` | `true` | Sun only: repeat the image across the world. |
| TileSize | `number` | `64` | Sun only: studs covered by one copy (0.5 to 10000). |

It adds no methods or events.

## LensFlare

Screen-space flare sprites for a light or the sun. Put it in a part light or in the TimeOfDay. Inherits from [BaseInstance](instance.md#baseinstance). Flares fade at the screen edge, with distance (out to eight times the light's range) and, with `Occlusion`, when a raycast from the camera to the light hits a part or terrain. Up to 8 draw at once as one additive quad batch.

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Enabled | `boolean` | `true` | Hides the flare when `false`. |
| Intensity | `number` | `1` | Brightness (0 to 10). |
| Color | [Color3](datatypes.md#color3) | `Color3.new(1, 1, 1)` | Tint, multiplied by the light's color. |
| Size | `number` | `1` | Size of the flare (0.05 to 10). |
| GhostCount | `number` | `4` | Ghosts along the line through the screen center (0 to 8). |
| Style | [Enum.LensFlareStyle](enums.md#lensflarestyle) | `Ghosts` | `Glow`, `Ghosts` or `Anamorphic`. |
| Occlusion | `boolean` | `true` | Fades the flare while something blocks the light. |

It adds no methods or events.

## ReflectionProbe

A box whose surfaces reflect a cube map captured at its center, so metal indoors reflects the room. Inherits from [BaseInstance](instance.md#baseinstance). Only probes in [Workspace](services/Workspace.md) work; `CFrame` is relative to a parent BasePart, Model, Bone or EffectMedium.

A capture renders the scene from the probe one cube face per frame (six frames), then filters it on the GPU for rough and smooth surfaces. `Baked` probes capture once (and on `:Refresh()`) and then keep no cameras; `Realtime` probes recapture every `UpdateInterval` seconds and render the scene once more per frame while capturing. Captures include parts, lights, the sky and distance fog (with Realistic lighting each capture also draws the physical sky), but not FogVolumes, flares or post-processing. `LightManager.ReflectionProbesEnabled` turns all probes off.

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| CFrame | [CFrame](datatypes.md#cframe) | identity | Center and rotation of the box; the capture point. |
| Position | [Vector3](datatypes.md#vector3) | `0, 0, 0` | The position part of `CFrame`. Not saved. |
| Size | [Vector3](datatypes.md#vector3) | `32, 16, 32` | Size of the box in studs. |
| Enabled | `boolean` | `true` | Turns the probe off and frees it. |
| Mode | [Enum.ReflectionProbeMode](enums.md#reflectionprobemode) | `Baked` | `Baked` or `Realtime`. |
| Resolution | `number` | `256` | Cube face size in pixels (16 to 1024), rounded to a power of two. |
| Intensity | `number` | `1` | Brightness of the reflections (0 to 10). |
| Falloff | `number` | `0.2` | Fade-in distance from the box edges, as a fraction of the box (0 to 1). |
| UpdateInterval | `number` | `1` | Seconds between `Realtime` captures (0 to 600); 0 is continuous. |
| BoxProjection | `boolean` | `true` | Projects reflections onto the box's walls. |

### Methods

#### Refresh

`Refresh(): ()`

Captures the probe again. The new reflections appear about ten frames later.

```lua
local probe = Instance.new("ReflectionProbe")
probe.Size = Vector3.new(40, 14, 30)
probe.Position = Vector3.new(0, 7, 0)
probe.Parent = workspace
```

It adds no events.
