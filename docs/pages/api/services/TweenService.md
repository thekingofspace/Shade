# TweenService

TweenService animates instance properties smoothly over time. You create a [Tween](#tween) with a target value for each property, then play it. It exists in scene trees and runs on the client. It comes from the bundled `shade_tween` extension.

```lua
local TweenService = game:GetService("TweenService")

local door = workspace.Door
local info = TweenInfo.new(1.5, Enum.EasingStyle.Sine, Enum.EasingDirection.InOut)
local open = TweenService:Create(door, info, { CFrame = door.CFrame * CFrame.new(0, 8, 0) })
open:Play()
```

Tweens advance once per frame. A tween only runs on instances in the game that is running; when its instance leaves that game, the tween stops.

## Methods

### Create

```lua
TweenService:Create(instance: Instance, info: TweenInfo | number, goals: { [string]: any }): Tween
```

Creates a tween that moves each property named in `goals` from its current value to the goal value. It does not start until you call `Play`.

- `info` is a [TweenInfo](#tweeninfo). A plain number is a linear tween that lasts that many seconds. `nil` uses the TweenInfo defaults.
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

## TweenInfo

Describes how a tween plays. Create one with `TweenInfo.new`. Its fields are read-only.

```lua
TweenInfo.new(time: number?, easingStyle: EnumEasingStyle?, easingDirection: EnumEasingDirection?, repeatCount: number?, reverses: boolean?, delayTime: number?): TweenInfo
```

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Time | number | `1` | Length of one pass in seconds. It must be 0 or more. |
| EasingStyle | [Enum.EasingStyle](../enums.md#easingstyle) | `Quad` | The shape of the curve. See [Easing](#easing). |
| EasingDirection | [Enum.EasingDirection](../enums.md#easingdirection) | `Out` | Which end of the curve is eased. |
| RepeatCount | number | `0` | Extra times to play after the first. `-1` repeats forever. |
| Reverses | boolean | `false` | Whether each pass plays back to the start after reaching the goal. A reversing tween ends at its start values. |
| DelayTime | number | `0` | Seconds to wait after `Play` before the tween starts moving. |

```lua
local TweenService = game:GetService("TweenService")

local pulse = TweenInfo.new(0.5, Enum.EasingStyle.Sine, Enum.EasingDirection.InOut, -1, true)
TweenService:Create(workspace.Light, pulse, { Color = Color3.new(1, 0.2, 0.2) }):Play()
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

## Tween

Returned by `TweenService:Create`.

| Name | Type | Description |
| --- | --- | --- |
| Instance | Instance | The instance being animated. |
| TweenInfo | [TweenInfo](#tweeninfo) | How the tween plays. |
| PlaybackState | string | `"Begin"` (never played), `"Playing"`, `"Paused"`, `"Completed"` or `"Cancelled"`. |

### Play

```lua
Tween:Play(): ()
```

Starts the tween from the instance's current values. A paused tween continues where it stopped. Calling `Play` on a playing tween does nothing. Playing a completed or cancelled tween starts it again from the current values.

```lua
local TweenService = game:GetService("TweenService")
local tween = TweenService:Create(workspace.Platform, 3, { Position = Vector3.new(0, 20, 0) })
tween:Play()
```

### Pause

```lua
Tween:Pause(): ()
```

Stops the tween where it is. `Play` continues from there.

```lua
local TweenService = game:GetService("TweenService")
local tween = TweenService:Create(workspace.Platform, 3, { Position = Vector3.new(0, 20, 0) })
tween:Play()
task.wait(1)
tween:Pause()
```

### Cancel

```lua
Tween:Cancel(): ()
```

Stops the tween. The properties keep their current values and `Completed` does not fire.

```lua
local TweenService = game:GetService("TweenService")
local tween = TweenService:Create(workspace.Platform, 3, { Position = Vector3.new(0, 20, 0) })
tween:Play()
task.wait(1)
tween:Cancel()
```

### Completed

```lua
Tween.Completed: GameBindableInput<string>
```

Fires when the tween finishes all its passes. It passes the final state, `"Completed"`. See [signals](../signals.md).

```lua
local TweenService = game:GetService("TweenService")
local rise = TweenService:Create(workspace.Platform, 2, { Position = Vector3.new(0, 20, 0) })

rise.Completed:Once("done", function(state)
	print("platform arrived:", state)
end)
rise:Play()
```
