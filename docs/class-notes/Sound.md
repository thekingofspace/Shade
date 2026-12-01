Plays an audio file directly.

[Modifiers](SoundModifier.md) that are children of the Sound are applied in child order. A [SoundPitch](SoundPitch.md) child multiplies the playback speed.

A Sound plays from anywhere in the game tree while the game runs; it is silent in Studio edit mode. Inside a [BasePart](BasePart.md) (the part itself or any ancestor) it is 3D: full volume within `RollOffMinDistance`, fading to silence at `RollOffMaxDistance`, and panned by its direction from the camera. Anywhere else, such as in [SoundService](SoundService.md), it plays flat. See [2D and 3D](../sound.md#2d-and-3d).

`SoundId` takes a `.wav`, `.ogg`, `.mp3` or `.flac` file from the assets folder, assigned with `AssetService:GetAsset`. Files are decoded in the background, and `TimeLength` is 0 until the file is ready.

## Properties

### SoundId

The audio file to play.

### Volume

Loudness (0 to 10).

### PlaybackSpeed

Speed multiplier (0.01 to 20). Pitch changes with speed.

### Looped

Start again from the beginning at the end.

### Playing

True while playing. Setting it to true continues from `TimePosition`; setting it to false pauses. Neither fires an event.

### TimePosition

Playback position in seconds. Set it to seek. Not saved, and does not fire `Changed`.

### TimeLength

Length of the file in seconds, once decoded.

### RollOffMinDistance

3D only. Full volume within this many studs (0 to 100000).

### RollOffMaxDistance

3D only. Silent beyond this many studs (0 to 100000).

## Methods

### Play

Starts playing from the beginning, even if it is already playing. Fires `Played`.

### Stop

Stops and rewinds to 0. Fires `Stopped`.

### Pause

Pauses and keeps the position. Fires `Paused`.

### Resume

Continues from the current position. Fires `Resumed`.

### OnTick

Returns a new signal that fires every `seconds` of playback position while the sound plays: at `seconds`, `2 * seconds` and so on. After a loop or a seek it counts from the new position. `seconds` must be a positive number.

## Events

### Played

`Play` was called.

### Paused

`Pause` was called.

### Resumed

`Resume` was called.

### Stopped

`Stop` was called.

### Ended

A sound that is not looped reached its end. `Playing` becomes false and `TimePosition` goes back to 0.

### DidLoop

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
