# TweenService

TweenService animates instance properties smoothly over time.

- **Inherits:** [BaseInstance](BaseInstance.md) › [ServiceInstance](ServiceInstance.md) › **TweenService**
- **Service:** get it with `game:GetService("TweenService")`. Services can't be created, reparented, cloned or destroyed.
- **Scope:** Game: game (client) scripts only. Each scene tree has one.
- **Hidden:** Studio's Explorer doesn't show it.
- **Extension:** added by the bundled `shade_tween` extension.

You create a [Tween](../services/TweenService.md#tween) with a target value for each property, then play it. It exists in scene trees and runs on the client. It comes from the bundled `shade_tween` extension.

Tweens advance once per frame. A tween only runs on instances in the game that is running; when its instance leaves that game, the tween stops.

Also has everything from [ServiceInstance](ServiceInstance.md): the properties, methods and events of ServiceInstance and the classes above it work on TweenService too. They are listed on those pages and not repeated here. TweenService adds no properties or events of its own.

## Methods

| Method | Description |
| --- | --- |
| [Create](#create)`(instance: Instance, info: TweenInfo \| number, goals: { [string]: any }): Tween` | Creates a tween that moves each property named in `goals` from its current value to the goal value. |
| [GetValue](#getvalue)`(alpha: number, easingStyle: EnumEasingStyle, easingDirection: EnumEasingDirection): number` | Returns the eased value for progress `alpha`. |

### Create

```lua
TweenService:Create(instance: Instance, info: TweenInfo | number, goals: { [string]: any }): Tween
```

Creates a tween that moves each property named in `goals` from its current value to the goal value. It does not start until you call `Play`.

- `info` is a [TweenInfo](../services/TweenService.md#tweeninfo). A plain number is a linear tween that lasts that many seconds. `nil` uses the TweenInfo defaults.
- Each key in `goals` must be a writable property of the instance. The goal value is converted to the property's type. A bad name or value raises an error.

Numbers, [Vector3](../datatypes.md#vector3), [CFrame](../datatypes.md#cframe), [Color3](../datatypes.md#color3), [Vector2](../datatypes.md#vector2), [UDim](../datatypes.md#udim), [UDim2](../datatypes.md#udim2) and [Rect](../datatypes.md#rect) are interpolated. Other types, such as booleans and enums, jump to the goal when the eased progress reaches 1.

```lua
local TweenService = game:GetService("TweenService")

local fade = TweenService:Create(workspace.Ghost, 2, { Transparency = 1 })
fade:Play()
```

### GetValue

```lua
TweenService:GetValue(alpha: number, easingStyle: EnumEasingStyle, easingDirection: EnumEasingDirection): number
```

Returns the eased value for progress `alpha`. `alpha` is clamped to 0–1. The result is 0 at the start and 1 at the end, and can go past that range for `Back` and `Elastic`. Use it to apply easing in your own code.

```lua
local TweenService = game:GetService("TweenService")

for step = 0, 10 do
	local t = step / 10
	print(t, TweenService:GetValue(t, Enum.EasingStyle.Quad, Enum.EasingDirection.Out))
end
```

## Easing

An easing style is a curve that maps progress (0 to 1) to an eased value (0 to 1). The direction decides how the curve is used:

- `In`: the curve as written. Starts slow and speeds up.
- `Out`: the curve mirrored. Starts fast and slows down.
- `InOut`: `In` for the first half and `Out` for the second.

| Style | Curve (`In` direction) |
| --- | --- |
| `Linear` | Constant speed. |
| `Sine` | A quarter sine wave. Gentle. |
| `Quad` | t². |
| `Cubic` | t³. |
| `Quart` | t⁴. |
| `Quint` | t⁵. |
| `Exponential` | 2^(10t − 10). Very slow start, very fast end. |
| `Circular` | A quarter circle. |
| `Back` | Pulls back past the start before moving (overshoot 1.70158). |
| `Elastic` | Springs around the end point. |
| `Bounce` | Bounces like a dropped ball. |

`TweenService:GetValue` returns these values directly.

## Example

```lua
local TweenService = game:GetService("TweenService")

local door = workspace.Door
local info = TweenInfo.new(1.5, Enum.EasingStyle.Sine, Enum.EasingDirection.InOut)
local open = TweenService:Create(door, info, { CFrame = door.CFrame * CFrame.new(0, 8, 0) })
open:Play()
```

## See also

- [TweenService guide](../services/TweenService.md)
