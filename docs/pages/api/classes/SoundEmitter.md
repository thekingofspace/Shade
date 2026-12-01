# SoundEmitter

Plays an audio file into a wire graph.

- **Inherits:** [BaseInstance](BaseInstance.md) › **SoundEmitter**
- **Creatable:** `Instance.new("SoundEmitter")`. Studio's Insert menu lists it under Sound.

A SoundEmitter makes no sound on its own. Connect it with [Wires](Wire.md): from the emitter, through any number of [modifiers](SoundModifier.md), to a [SoundOutput](SoundOutput.md). Each path from the emitter to an output plays as its own voice, so one emitter can feed several outputs with different effects. Paths that loop back on themselves are skipped.

Modifiers that are children of the emitter are not used; only wired ones are. A [SoundPitch](SoundPitch.md) on a path multiplies that path's speed. The volume of each path is the emitter's `Volume` times the output's `Volume`. Position and roll-off come from the output.

Without a wired output nothing is heard, but the playback position still moves and the events still fire.

Also has everything from [BaseInstance](BaseInstance.md): the properties, methods and events of BaseInstance and the classes above it work on SoundEmitter too. They are listed on those pages and not repeated here.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| SoundId | [AssetRef](../datatypes.md#assetref)`?` (Audio) | `nil` | The audio file to play. |
| Volume | `number` | `0.5` | Loudness (0 to 10), multiplied by each output's volume. |
| PlaybackSpeed | `number` | `1` | Speed multiplier (0.01 to 20). Pitch changes with speed. |
| Looped | `boolean` | `false` | Start again from the beginning at the end. |
| Playing | `boolean` | `false` | True while playing. Setting it continues or pauses without firing an event. |
| TimePosition | `number` | `0` | Playback position in seconds. Set it to seek. Not saved, and does not fire `Changed`. |
| TimeLength | `number` | `0` | Length of the file in seconds, once decoded. *Read only.* *Not saved.* |
| RollOffMinDistance | `number` | `10` | Not used by SoundEmitter. Set roll-off on the SoundOutput. |
| RollOffMaxDistance | `number` | `100` | Not used by SoundEmitter. Set roll-off on the SoundOutput. |

## Methods

| Method | Description |
| --- | --- |
| [Play](#play)`(): ()` | Starts playing from the beginning. |
| [Stop](#stop)`(): ()` | Stops and rewinds to 0. |
| [Pause](#pause)`(): ()` | Pauses and keeps the position. |
| [Resume](#resume)`(): ()` | Continues from the current position. |
| [OnTick](#ontick)`(seconds: number): GameBindableInput<()>` | Returns a new signal that fires every `seconds` of playback position. |

### Play

```lua
SoundEmitter:Play(): ()
```

Starts playing from the beginning. Fires `Played`.

### Stop

```lua
SoundEmitter:Stop(): ()
```

Stops and rewinds to 0. Fires `Stopped`.

### Pause

```lua
SoundEmitter:Pause(): ()
```

Pauses and keeps the position. Fires `Paused`.

### Resume

```lua
SoundEmitter:Resume(): ()
```

Continues from the current position. Fires `Resumed`.

### OnTick

```lua
SoundEmitter:OnTick(seconds: number): GameBindableInput<()>
```

Returns a new signal that fires every `seconds` of playback position. Works like `OnTick` on a [Sound](Sound.md).

## Events

| Event | Handler receives | Description |
| --- | --- | --- |
| [Played](#played) | nothing | `Play` was called. |
| [Paused](#paused) | nothing | `Pause` was called. |
| [Resumed](#resumed) | nothing | `Resume` was called. |
| [Stopped](#stopped) | nothing | `Stop` was called. |
| [Ended](#ended) | nothing | The sound reached its end and is not looped. |
| [DidLoop](#didloop) | nothing | A looped sound started again. |

### Played

```lua
SoundEmitter.Played: GameBindableInput<()>
```

The handler receives no arguments.

`Play` was called.

### Paused

```lua
SoundEmitter.Paused: GameBindableInput<()>
```

The handler receives no arguments.

`Pause` was called.

### Resumed

```lua
SoundEmitter.Resumed: GameBindableInput<()>
```

The handler receives no arguments.

`Resume` was called.

### Stopped

```lua
SoundEmitter.Stopped: GameBindableInput<()>
```

The handler receives no arguments.

`Stop` was called.

### Ended

```lua
SoundEmitter.Ended: GameBindableInput<()>
```

The handler receives no arguments.

The sound reached its end and is not looped.

### DidLoop

```lua
SoundEmitter.DidLoop: GameBindableInput<()>
```

The handler receives no arguments.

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

## See also

- [Audio › SoundEmitter](../sound.md#soundemitter)
