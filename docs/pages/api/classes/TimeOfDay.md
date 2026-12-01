# TimeOfDay

The clock, the sun, the moon, the stars and the sky colors.

- **Inherits:** [BaseInstance](BaseInstance.md) › **TimeOfDay**
- **Creatable:** `Instance.new("TimeOfDay")`. Studio's Insert menu lists it under Lighting.
- **Parent:** Studio's Insert menu offers it inside a [Skybox](Skybox.md).

Put it inside the [Skybox](Skybox.md).

The sun rises toward +X at 6:00, is highest at 12:00 and sets toward -X at 18:00. `Latitude` tilts its path. The moon is always opposite the sun.

With Realistic lighting, the physical atmosphere draws the day sky in place of `DaySkyColor` and `DayHorizonColor`, except in dense fog.

Also has everything from [BaseInstance](BaseInstance.md): the properties, methods and events of BaseInstance and the classes above it work on TimeOfDay too. They are listed on those pages and not repeated here. TimeOfDay adds no events of its own.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| ClockTime | `number` | `14` | Hours since midnight (0 to 24). |
| CycleSpeed | `number` | `0` | How fast the clock runs, in game minutes per real second (-1440 to 1440). `60` makes an hour pass every second; negative values run backward. The clock only moves while the game runs. |
| Latitude | `number` | `23.5` | Tilts the sun's path in degrees (-90 to 90). At 0 the noon sun is straight overhead. |
| SunTexture | [AssetRef](../datatypes.md#assetref)`?` (Image) | `nil` | Image drawn for the sun. `nil` uses the built-in sun. |
| SunSize | `number` | `2.5` | Size of the sun in degrees across (0.1 to 45). |
| SunColor | [Color3](../datatypes.md#color3) | `Color3.new(1, 0.95, 0.86)` | Color of the sun and of sunlight. |
| SunBrightness | `number` | `1` | Brightness of the sun and of sunlight (0 to 10). |
| SunRays | `boolean` | `true` | Draws light streaks around the sun. |
| SunRaysIntensity | `number` | `0.25` | Strength of the streaks (0 to 1). |
| SunRaysSpread | `number` | `0.4` | How far the streaks spread (0 to 1). |
| MoonTexture | [AssetRef](../datatypes.md#assetref)`?` (Image) | `nil` | Image drawn for the moon. `nil` uses the built-in moon. |
| MoonSize | `number` | `2` | Size of the moon in degrees across (0.1 to 45). |
| MoonColor | [Color3](../datatypes.md#color3) | `Color3.new(0.82, 0.87, 1)` | Color of the moon and of moonlight. |
| MoonBrightness | `number` | `0.35` | Brightness of the moon and of moonlight (0 to 10). |
| MoonPhase | `number` | `0.5` | Phase of the moon (0 to 1). It changes how the moon looks and how strong moonlight is: 0.5 is the brightest, 0 and 1 the dimmest. |
| StarsEnabled | `boolean` | `true` | Shows stars at night. |
| StarCount | `number` | `3000` | How many stars (0 to 20000). |
| StarBrightness | `number` | `1` | Brightness of the stars (0 to 5). |
| StarTexture | [AssetRef](../datatypes.md#assetref)`?` (Image) | `nil` | A star map wrapped around the whole sky, laid out by longitude and latitude. When set, it replaces the generated stars and `StarCount` has no effect. |
| DaySkyColor | [Color3](../datatypes.md#color3) | `Color3.new(0.24, 0.47, 0.85)` | Top of the sky by day. |
| DayHorizonColor | [Color3](../datatypes.md#color3) | `Color3.new(0.66, 0.79, 0.93)` | Horizon by day. It also tints the daytime ambient light. |
| SunsetColor | [Color3](../datatypes.md#color3) | `Color3.new(0.98, 0.52, 0.28)` | Horizon and sky glow at sunrise and sunset. |
| NightSkyColor | [Color3](../datatypes.md#color3) | `Color3.new(0.06, 0.09, 0.2)` | Top of the sky at night. |
| NightHorizonColor | [Color3](../datatypes.md#color3) | `Color3.new(0.13, 0.17, 0.3)` | Horizon at night. It also tints the night ambient light. |

## Methods

| Method | Description |
| --- | --- |
| [GetSunDirection](#getsundirection)`(): Vector3` | Returns a unit vector pointing from the world toward the sun. |
| [GetMoonDirection](#getmoondirection)`(): Vector3` | Returns a unit vector pointing toward the moon, opposite the sun. |
| [GetMinutesAfterMidnight](#getminutesaftermidnight)`(): number` | Returns `ClockTime * 60`. |
| [SetMinutesAfterMidnight](#setminutesaftermidnight)`(minutes: number): ()` | Sets `ClockTime` to `minutes / 60`, wrapped into 0 to 24 hours. |

### GetSunDirection

```lua
TimeOfDay:GetSunDirection(): Vector3
```

Returns a unit vector pointing from the world toward the sun. Its `Y` is below 0 at night.

```lua
local sun = clock:GetSunDirection()
if sun.Y < 0 then
	print("The sun is down")
end
```

### GetMoonDirection

```lua
TimeOfDay:GetMoonDirection(): Vector3
```

Returns a unit vector pointing toward the moon, opposite the sun.

### GetMinutesAfterMidnight

```lua
TimeOfDay:GetMinutesAfterMidnight(): number
```

Returns `ClockTime * 60`.

### SetMinutesAfterMidnight

```lua
TimeOfDay:SetMinutesAfterMidnight(minutes: number): ()
```

Sets `ClockTime` to `minutes / 60`, wrapped into 0 to 24 hours.

```lua
clock:SetMinutesAfterMidnight(6 * 60 + 30)
```

## Example

```lua
local lighting = game:GetService("LightingService")
local clock = lighting.Skybox.TimeOfDay
clock.ClockTime = 18
clock.CycleSpeed = 10
clock.SunsetColor = Color3.fromRGB(255, 110, 60)
```

## See also

- [Lighting › TimeOfDay](../lighting.md#timeofday)
