# Lighting

These classes set up the sky, the time of day, clouds, fog, color grading and the lights attached to parts. The sky and screen effects live in [LightingService](services/LightingService.md); part lights live inside parts.

The environment classes only work in this layout:

```text
LightingService
├── Skybox
│   ├── TimeOfDay
│   ├── Clouds
│   └── Atmosphere
├── PostProcessing
└── LightManager
```

The engine uses the first Skybox in LightingService, and the first TimeOfDay, Clouds and Atmosphere inside it. Studio only inserts TimeOfDay, Clouds and Atmosphere into a Skybox, and PostProcessing and LightManager into LightingService. `LightingService.Technology` switches between `Soft` and `Realistic` lighting; `Realistic`, the default, uses a physical atmosphere and sun shadows.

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

A cloud layer on the sky dome. Put it inside the [Skybox](#skybox). Inherits from [BaseInstance](instance.md#baseinstance).

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Enabled | `boolean` | `true` | Hides the clouds when `false`. |
| Cover | `number` | `0.45` | How much of the sky is covered (0 to 1). |
| Density | `number` | `0.8` | How thick the clouds look (0 to 1). |
| Color | [Color3](datatypes.md#color3) | `Color3.new(1, 1, 1)` | Cloud color in daylight. Sunsets and night tint it. |
| Scale | `number` | `1` | Size of the cloud shapes (0.1 to 10). |
| Speed | `number` | `1` | How fast the clouds drift (0 to 50). |
| WindAngle | `number` | `30` | Direction the clouds drift, in degrees (0 to 360). |

```lua
local clouds = game:GetService("LightingService").Skybox.Clouds
clouds.Cover = 0.8
clouds.Speed = 4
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

```lua
local post = Instance.new("PostProcessing")
post.Saturation = -0.3
post.Vignette = 0.4
post.Parent = game:GetService("LightingService")
```

It adds no methods or events.

## LightManager

Global settings for every part light and for the ambient light. Put it inside [LightingService](services/LightingService.md). Inherits from [BaseInstance](instance.md#baseinstance).

The first LightManager in LightingService is used. Without one, the defaults below apply.

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Enabled | `boolean` | `true` | When `false`, no part light shines and no [PartLight](#partlight) glows. |
| Brightness | `number` | `1` | Multiplies the `Brightness` of every light (0 to 10). |
| RangeScale | `number` | `1` | Multiplies the `Range` of every light (0 to 10). |
| ShadowsEnabled | `boolean` | `true` | When `false`, no part light casts shadows. |
| AmbientColor | [Color3](datatypes.md#color3) | `Color3.new(1, 1, 1)` | Multiplies the ambient light color. |
| AmbientBrightness | `number` | `1` | Multiplies the ambient light brightness (0 to 10). |

```lua
local manager = game:GetService("LightingService").LightManager
manager.Brightness = 0.5
manager.ShadowsEnabled = false
```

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
