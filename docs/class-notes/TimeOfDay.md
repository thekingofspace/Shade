The clock, the sun, the moon, the stars and the sky colors.

Put it inside the [Skybox](Skybox.md).

The sun rises toward +X at 6:00, is highest at 12:00 and sets toward -X at 18:00. `Latitude` tilts its path. The moon is always opposite the sun.

With Realistic lighting, the physical atmosphere draws the day sky in place of `DaySkyColor` and `DayHorizonColor`, except in dense fog.

## Properties

### ClockTime

Hours since midnight (0 to 24).

### CycleSpeed

How fast the clock runs, in game minutes per real second (-1440 to 1440). `60` makes an hour pass every second; negative values run backward. The clock only moves while the game runs.

### Latitude

Tilts the sun's path in degrees (-90 to 90). At 0 the noon sun is straight overhead.

### SunTexture

Image drawn for the sun. `nil` uses the built-in sun.

### SunSize

Size of the sun in degrees across (0.1 to 45).

### SunColor

Color of the sun and of sunlight.

### SunBrightness

Brightness of the sun and of sunlight (0 to 10).

### SunRays

Draws light streaks around the sun.

### SunRaysIntensity

Strength of the streaks (0 to 1).

### SunRaysSpread

How far the streaks spread (0 to 1).

### MoonTexture

Image drawn for the moon. `nil` uses the built-in moon.

### MoonSize

Size of the moon in degrees across (0.1 to 45).

### MoonColor

Color of the moon and of moonlight.

### MoonBrightness

Brightness of the moon and of moonlight (0 to 10).

### MoonPhase

Phase of the moon (0 to 1). It changes how the moon looks and how strong moonlight is: 0.5 is the brightest, 0 and 1 the dimmest.

### StarsEnabled

Shows stars at night.

### StarCount

How many stars (0 to 20000).

### StarBrightness

Brightness of the stars (0 to 5).

### StarTexture

A star map wrapped around the whole sky, laid out by longitude and latitude. When set, it replaces the generated stars and `StarCount` has no effect.

### DaySkyColor

Top of the sky by day.

### DayHorizonColor

Horizon by day. It also tints the daytime ambient light.

### SunsetColor

Horizon and sky glow at sunrise and sunset.

### NightSkyColor

Top of the sky at night.

### NightHorizonColor

Horizon at night. It also tints the night ambient light.

## Methods

### GetSunDirection

Returns a unit vector pointing from the world toward the sun. Its `Y` is below 0 at night.

```lua
local sun = clock:GetSunDirection()
if sun.Y < 0 then
	print("The sun is down")
end
```

### GetMoonDirection

Returns a unit vector pointing toward the moon, opposite the sun.

### GetMinutesAfterMidnight

Returns `ClockTime * 60`.

### SetMinutesAfterMidnight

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
