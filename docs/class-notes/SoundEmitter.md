Plays an audio file into a wire graph.

A SoundEmitter makes no sound on its own. Connect it with [Wires](Wire.md): from the emitter, through any number of [modifiers](SoundModifier.md), to a [SoundOutput](SoundOutput.md). Each path from the emitter to an output plays as its own voice, so one emitter can feed several outputs with different effects. Paths that loop back on themselves are skipped.

Modifiers that are children of the emitter are not used; only wired ones are. A [SoundPitch](SoundPitch.md) on a path multiplies that path's speed. The volume of each path is the emitter's `Volume` times the output's `Volume`. Position and roll-off come from the output.

Without a wired output nothing is heard, but the playback position still moves and the events still fire.

## Properties

### SoundId

The audio file to play.

### Volume

Loudness (0 to 10), multiplied by each output's volume.

### PlaybackSpeed

Speed multiplier (0.01 to 20). Pitch changes with speed.

### Looped

Start again from the beginning at the end.

### Playing

True while playing. Setting it continues or pauses without firing an event.

### TimePosition

Playback position in seconds. Set it to seek. Not saved, and does not fire `Changed`.

### TimeLength

Length of the file in seconds, once decoded.

### RollOffMinDistance

Not used by SoundEmitter. Set roll-off on the SoundOutput.

### RollOffMaxDistance

Not used by SoundEmitter. Set roll-off on the SoundOutput.

## Methods

### Play

Starts playing from the beginning. Fires `Played`.

### Stop

Stops and rewinds to 0. Fires `Stopped`.

### Pause

Pauses and keeps the position. Fires `Paused`.

### Resume

Continues from the current position. Fires `Resumed`.

### OnTick

Returns a new signal that fires every `seconds` of playback position. Works like `OnTick` on a [Sound](Sound.md).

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

The sound reached its end and is not looped.

### DidLoop

A looped sound started again.

## Example

```lua
local SoundService = game:GetService("SoundService")
local assets = game:GetService("AssetService")

local emitter = Instance.new("SoundEmitter")
emitter.SoundId = assets:GetAsset("sounds/voice.wav")
emitter.Parent = SoundService

local lowPass = Instance.new("SoundLowPass")
lowPass.Cutoff = 1200
lowPass.Parent = SoundService

local echo = Instance.new("SoundEcho")
echo.DelayTime = 0.25
echo.Parent = SoundService

local speaker = Instance.new("SoundOutput")
speaker.Parent = workspace:FindFirstChild("Speaker")

local function connect(from, to)
	local wire = Instance.new("Wire")
	wire.SourceInstance = from
	wire.TargetInstance = to
	wire.Parent = SoundService
	return wire
end

connect(emitter, lowPass)
connect(lowPass, echo)
connect(echo, speaker)

emitter:Play()
```
