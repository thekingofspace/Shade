# Sound

Plays an audio file directly.

- **Inherits:** [BaseInstance](BaseInstance.md) › **Sound**
- **Creatable:** `Instance.new("Sound")`. Studio's Insert menu lists it under Sound.

[Modifiers](SoundModifier.md) that are children of the Sound are applied in child order. A [SoundPitch](SoundPitch.md) child multiplies the playback speed.

A Sound plays from anywhere in the game tree while the game runs; it is silent in Studio edit mode. Inside a [BasePart](BasePart.md) (the part itself or any ancestor) it is 3D: full volume within `RollOffMinDistance`, fading to silence at `RollOffMaxDistance`, and panned by its direction from the camera. Anywhere else, such as in [SoundService](SoundService.md), it plays flat. See [2D and 3D](../sound.md#2d-and-3d).

`SoundId` takes a `.wav`, `.ogg`, `.mp3` or `.flac` file from the assets folder, assigned with `AssetService:GetAsset`. Files are decoded in the background, and `TimeLength` is 0 until the file is ready.

Also has everything from [BaseInstance](BaseInstance.md): the properties, methods and events of BaseInstance and the classes above it work on Sound too. They are listed on those pages and not repeated here.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| SoundId | [AssetRef](../datatypes.md#assetref)`?` (Audio) | `nil` | The audio file to play. |
| Volume | `number` | `0.5` | Loudness (0 to 10). |
| PlaybackSpeed | `number` | `1` | Speed multiplier (0.01 to 20). Pitch changes with speed. |
| Looped | `boolean` | `false` | Start again from the beginning at the end. |
| Playing | `boolean` | `false` | True while playing. Setting it to true continues from `TimePosition`; setting it to false pauses. Neither fires an event. |
| TimePosition | `number` | `0` | Playback position in seconds. Set it to seek. Not saved, and does not fire `Changed`. |
| TimeLength | `number` | `0` | Length of the file in seconds, once decoded. *Read only.* *Not saved.* |
| RollOffMinDistance | `number` | `10` | 3D only. Full volume within this many studs (0 to 100000). |
| RollOffMaxDistance | `number` | `100` | 3D only. Silent beyond this many studs (0 to 100000). |

## Methods

| Method | Description |
| --- | --- |
| [Play](#play)`(): ()` | Starts playing from the beginning, even if it is already playing. |
| [Stop](#stop)`(): ()` | Stops and rewinds to 0. |
| [Pause](#pause)`(): ()` | Pauses and keeps the position. |
| [Resume](#resume)`(): ()` | Continues from the current position. |
| [OnTick](#ontick)`(seconds: number): GameBindableInput<()>` | Returns a new signal that fires every `seconds` of playback position while the sound plays: at `seconds`, `2 * seconds` and so on. |

### Play

```lua
Sound:Play(): ()
```

Starts playing from the beginning, even if it is already playing. Fires `Played`.

### Stop

```lua
Sound:Stop(): ()
```

Stops and rewinds to 0. Fires `Stopped`.

### Pause

```lua
Sound:Pause(): ()
```

Pauses and keeps the position. Fires `Paused`.

### Resume

```lua
Sound:Resume(): ()
```

Continues from the current position. Fires `Resumed`.

### OnTick

```lua
Sound:OnTick(seconds: number): GameBindableInput<()>
```

Returns a new signal that fires every `seconds` of playback position while the sound plays: at `seconds`, `2 * seconds` and so on. After a loop or a seek it counts from the new position. `seconds` must be a positive number.

## Events

| Event | Handler receives | Description |
| --- | --- | --- |
| [Played](#played) | nothing | `Play` was called. |
| [Paused](#paused) | nothing | `Pause` was called. |
| [Resumed](#resumed) | nothing | `Resume` was called. |
| [Stopped](#stopped) | nothing | `Stop` was called. |
| [Ended](#ended) | nothing | A sound that is not looped reached its end. |
| [DidLoop](#didloop) | nothing | A looped sound reached its end and started again. |

### Played

```lua
Sound.Played: GameBindableInput<()>
```

The handler receives no arguments.

`Play` was called.

### Paused

```lua
Sound.Paused: GameBindableInput<()>
```

The handler receives no arguments.

`Pause` was called.

### Resumed

```lua
Sound.Resumed: GameBindableInput<()>
```

The handler receives no arguments.

`Resume` was called.

### Stopped

```lua
Sound.Stopped: GameBindableInput<()>
```

The handler receives no arguments.

`Stop` was called.

### Ended

```lua
Sound.Ended: GameBindableInput<()>
```

The handler receives no arguments.

A sound that is not looped reached its end. `Playing` becomes false and `TimePosition` goes back to 0.

### DidLoop

```lua
Sound.DidLoop: GameBindableInput<()>
```

The handler receives no arguments.

A looped sound reached its end and started again.

## Example

```lua
local SoundService = game:GetService("SoundService")
local assets = game:GetService("AssetService")

local music = Instance.new("Sound")
music.SoundId = assets:GetAsset("sounds/theme.ogg")
music.Looped = true
music.Volume = 0.8
music.Parent = SoundService
music:Play()

music:OnTick(0.5):BindAction("beat", function()
	print("beat at", music.TimePosition)
end)
```

A Sound under a [BasePart](BasePart.md) in Workspace plays in 3D, quieter with distance:

```lua
local assets = game:GetService("AssetService")
local radio = workspace:FindFirstChild("Radio")

local song = Instance.new("Sound")
song.SoundId = assets:GetAsset("sounds/song.mp3")
song.RollOffMinDistance = 5
song.RollOffMaxDistance = 60
song.Parent = radio

song.Ended:Once("done", function()
	print("song finished")
end)
song:Play()
```

## See also

- [Audio › Sound](../sound.md#sound)
- [Engine › Sound](../../engine.md#sound)
