# Audio

Shade plays audio files and sound graphs from instances in the game tree. This page covers the sound sources, the wire system for effect chains, every effect class, sound graphs and sound occlusion.

## How sound works

There are three kinds of source:

- [Sound](#sound) plays an audio file. Effect modifiers placed under it are applied in child order.
- [SoundEmitter](#soundemitter) plays an audio file through a chain of modifier instances, linked by [Wires](#wire), into one or more [SoundOutputs](#soundoutput).
- [WiredSound](#wiredsound) plays a sound graph (a `.shadsg` file). See [Sound graphs](#sound-graphs).

A source plays from anywhere in the game tree, for example [SoundService](services/SoundService.md), Workspace or GameUI. Sounds play while the game runs: in Play mode in Studio and in the player. They are silent in Studio edit mode.

### 2D and 3D

A sound is 3D when it is inside a [BasePart](world.md#basepart): the part itself or any ancestor. It then plays from that part's position, relative to the current camera:

- Within `RollOffMinDistance` studs it plays at full volume.
- Farther away the volume falls with distance and fades to silence at `RollOffMaxDistance`.
- It pans left or right by its direction from the camera.

A sound that is not inside a BasePart plays flat, at full volume in both ears.

For a SoundEmitter, the position and roll-off come from each SoundOutput, not from the emitter.

With [sound occlusion](#sound-occlusion) on, parts between the camera and a 3D sound also muffle it and make it quieter. Flat sounds are never occluded.

### Audio files

`SoundId` takes a `.wav`, `.ogg`, `.mp3` or `.flac` file from the project's assets folder. Assign it with [AssetService](services/AssetService.md):

```lua
sound.SoundId = game:GetService("AssetService"):GetAsset("sounds/jump.ogg")
```

Files are decoded in the background. `TimeLength` is 0 until the file is ready. A file that fails to decode stays silent. Decoded audio is shared between sources and kept for a while after the last source stops using it.

All game audio mixes into one master bus. [SoundService.SoundDampeningMode](#soundservicesounddampeningmode) applies an acoustic preset on that bus.

Number properties are clamped to the range given in their description.

## Sound

Plays an audio file directly. Inherits from [BaseInstance](instance.md#baseinstance).

[Modifiers](#soundmodifier) that are children of the Sound are applied in child order. A [SoundPitch](#soundpitch) child multiplies the playback speed.

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| SoundId | [AssetRef](datatypes.md#assetref) | `nil` | The audio file to play. |
| Volume | number | `0.5` | Loudness (0 to 10). |
| PlaybackSpeed | number | `1` | Speed multiplier (0.01 to 20). Pitch changes with speed. |
| Looped | boolean | `false` | Start again from the beginning at the end. |
| Playing | boolean | `false` | True while playing. Setting it to true continues from `TimePosition`; setting it to false pauses. Neither fires an event. |
| TimePosition | number | `0` | Playback position in seconds. Set it to seek. Not saved, and does not fire `Changed`. |
| TimeLength | number | `0` | Read only. Length of the file in seconds, once decoded. |
| RollOffMinDistance | number | `10` | 3D only. Full volume within this many studs (0 to 100000). |
| RollOffMaxDistance | number | `100` | 3D only. Silent beyond this many studs (0 to 100000). |

### Methods

`Play(): ()`

Starts playing from the beginning, even if it is already playing. Fires `Played`.

`Stop(): ()`

Stops and rewinds to 0. Fires `Stopped`.

`Pause(): ()`

Pauses and keeps the position. Fires `Paused`.

`Resume(): ()`

Continues from the current position. Fires `Resumed`.

`OnTick(seconds: number): GameBindableInput<()>`

Returns a new signal that fires every `seconds` of playback position while the sound plays: at `seconds`, `2 * seconds` and so on. After a loop or a seek it counts from the new position. `seconds` must be a positive number.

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

### Events

`Played()`

`Play` was called.

`Paused()`

`Pause` was called.

`Resumed()`

`Resume` was called.

`Stopped()`

`Stop` was called.

`Ended()`

A sound that is not looped reached its end. `Playing` becomes false and `TimePosition` goes back to 0.

`DidLoop()`

A looped sound reached its end and started again.

```lua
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

## SoundEmitter

Plays an audio file into a wire graph. Inherits from [BaseInstance](instance.md#baseinstance).

A SoundEmitter makes no sound on its own. Connect it with [Wires](#wire): from the emitter, through any number of [modifiers](#soundmodifier), to a [SoundOutput](#soundoutput). Each path from the emitter to an output plays as its own voice, so one emitter can feed several outputs with different effects. Paths that loop back on themselves are skipped.

Modifiers that are children of the emitter are not used; only wired ones are. A [SoundPitch](#soundpitch) on a path multiplies that path's speed. The volume of each path is the emitter's `Volume` times the output's `Volume`. Position and roll-off come from the output.

Without a wired output nothing is heard, but the playback position still moves and the events still fire.

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| SoundId | [AssetRef](datatypes.md#assetref) | `nil` | The audio file to play. |
| Volume | number | `0.5` | Loudness (0 to 10), multiplied by each output's volume. |
| PlaybackSpeed | number | `1` | Speed multiplier (0.01 to 20). Pitch changes with speed. |
| Looped | boolean | `false` | Start again from the beginning at the end. |
| Playing | boolean | `false` | True while playing. Setting it continues or pauses without firing an event. |
| TimePosition | number | `0` | Playback position in seconds. Set it to seek. Not saved, and does not fire `Changed`. |
| TimeLength | number | `0` | Read only. Length of the file in seconds, once decoded. |
| RollOffMinDistance | number | `10` | Not used by SoundEmitter. Set roll-off on the SoundOutput. |
| RollOffMaxDistance | number | `100` | Not used by SoundEmitter. Set roll-off on the SoundOutput. |

### Methods

`Play(): ()`

Starts playing from the beginning. Fires `Played`.

`Stop(): ()`

Stops and rewinds to 0. Fires `Stopped`.

`Pause(): ()`

Pauses and keeps the position. Fires `Paused`.

`Resume(): ()`

Continues from the current position. Fires `Resumed`.

`OnTick(seconds: number): GameBindableInput<()>`

Returns a new signal that fires every `seconds` of playback position. Works like `OnTick` on a [Sound](#sound).

### Events

`Played()`, `Paused()`, `Resumed()`, `Stopped()`

Fire when `Play`, `Pause`, `Resume` and `Stop` are called.

`Ended()`

The sound reached its end and is not looped.

`DidLoop()`

A looped sound started again.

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

## WiredSound

Plays a sound graph. Inherits from [BaseInstance](instance.md#baseinstance).

`Graph` links to a `.shadsg` file; see [Sound graphs](#sound-graphs). Scripts can't build or change a graph. They can play it, set its `Parameter` nodes and listen to its events. Rust extensions can also feed live audio into its `StreamInput` nodes (see [Extensions](../extensions.md#feeding-a-sound-graph)); the [voice-chat package](../packages.md) uses this to put voices through graphs.

The graph and any audio files it uses load in the background. Playback starts once everything is loaded. Changing `Graph` while playing restarts with the new graph. [Modifiers](#soundmodifier) that are children of the WiredSound are applied to its output in child order; [SoundPitch](#soundpitch) has no effect on it. Like a Sound, it is 3D when it is inside a BasePart.

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Graph | [AssetRef](datatypes.md#assetref) | `nil` | The `.shadsg` sound graph to play. |
| Volume | number | `0.5` | Loudness (0 to 10). |
| Playing | boolean | `false` | True while playing. Setting it to true starts or continues; setting it to false pauses. Neither fires an event. |
| TimePosition | number | `0` | Read only. Seconds since the graph started. Does not fire `Changed`. |
| RollOffMinDistance | number | `10` | 3D only. Full volume within this many studs (0 to 100000). |
| RollOffMaxDistance | number | `100` | 3D only. Silent beyond this many studs (0 to 100000). |

### Methods

`Play(): ()`

Starts the graph from the beginning, even if it is already playing. Fires `Played`.

`Stop(): ()`

Stops the graph and rewinds. Fires `Stopped`.

`Pause(): ()`

Pauses the graph. Fires `Paused`.

`Resume(): ()`

Continues a paused graph. Fires `Resumed`.

`OnTick(seconds: number): GameBindableInput<()>`

Returns a new signal that fires every `seconds` of graph time while playing. `seconds` must be a positive number.

`SetParameter(name: string, value: number): ()`

Sets the value of every `Parameter` node with that name. The value glides over the node's `Smoothing` time. Values are kept on the instance, so they also apply after `Play`, and can be set before the graph loads. `value` must be a finite number.

`GetParameter(name: string): number?`

Returns the value set with `SetParameter`. If none was set, returns the node's `Default`. Returns nil when the name was never set and the graph has no such parameter (or has not loaded yet).

`GetInputNames(): { string }`

Returns the `Name` of every `StreamInput` node in the graph, each name once: the inputs a Rust extension can feed with live audio. Empty until the graph has loaded (the WiredSound must be in the game).

`GetEventSignal(name: string): GameBindableInput<(number)>`

Returns the signal for the graph's `Event` or `Marker` nodes with that name. It fires with the event's value.

```lua
local assets = game:GetService("AssetService")

local engine = Instance.new("WiredSound")
engine.Graph = assets:GetAsset("sounds/engine.shadsg")
engine.Parent = workspace:FindFirstChild("Car")
engine:Play()

engine:SetParameter("Throttle", 0.2)

engine:GetEventSignal("Backfire"):BindAction("flash", function(value)
	print("backfire", value)
end)
```

### Events

`Played()`, `Paused()`, `Resumed()`, `Stopped()`

Fire when `Play`, `Pause`, `Resume` and `Stop` are called.

`Ended()`

An `End` node in the graph fired. `Playing` becomes false.

`SoundEvent(name: string, value: number)`

An `Event` or `Marker` node fired. Use `GetEventSignal` to listen to one name only.

```lua
engine.SoundEvent:BindAction("log", function(name, value)
	print(name, value)
end)
```

## SoundOutput

The end of a wire path: where a [SoundEmitter](#soundemitter)'s sound is heard. Inherits from [BaseInstance](instance.md#baseinstance).

Put it inside a [BasePart](world.md#basepart) to play the path in 3D from that part. Elsewhere it plays flat.

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Volume | number | `1` | Multiplied with the emitter's volume (0 to 10). |
| RollOffMinDistance | number | `10` | 3D only. Full volume within this many studs (0 to 100000). |
| RollOffMaxDistance | number | `100` | 3D only. Silent beyond this many studs (0 to 100000). |

## Wire

Connects two sound instances. Inherits from [BaseInstance](instance.md#baseinstance).

A wire carries sound from `SourceInstance` to `TargetInstance`. The source is a SoundEmitter or a modifier; the target is a modifier or a SoundOutput. The wire can sit anywhere in the game tree. A source can have several wires, which splits the sound into several paths. A wire with a missing or destroyed end does nothing. Wires are read again every frame, so you can rewire while a sound plays.

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| SourceInstance | [BaseInstance](instance.md#baseinstance) | `nil` | Where the sound comes from. |
| TargetInstance | [BaseInstance](instance.md#baseinstance) | `nil` | Where the sound goes. |

## SoundModifier

The abstract base of every sound effect. Inherits from [BaseInstance](instance.md#baseinstance).

Use a modifier in one of two ways:

- As a child of a [Sound](#sound) or [WiredSound](#wiredsound). Children apply in child order.
- In a [SoundEmitter](#soundemitter)'s wire path, between the emitter and a SoundOutput.

Each modifier processes the left and right channels. Changing a modifier property takes effect while the sound plays. Any change to a modifier fires `Changed` with the name `"Settings"`, not the property's own name.

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Enabled | boolean | `true` | When false, the sound passes through unchanged. |

## SoundEqualizer

A three-band equalizer. Inherits from [SoundModifier](#soundmodifier).

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| LowGain | number | `0` | Gain in decibels below about 250 Hz (-80 to 12). |
| MidGain | number | `0` | Gain in decibels around 1000 Hz (-80 to 12). |
| HighGain | number | `0` | Gain in decibels above about 4000 Hz (-80 to 12). |

## SoundLowPass

Lets low frequencies through and cuts high ones, for muffled sound. Inherits from [SoundModifier](#soundmodifier).

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Cutoff | number | `800` | Cutoff frequency in Hz (20 to 20000). |
| Resonance | number | `0.707` | Boost near the cutoff (0.1 to 10). Higher values ring. |

## SoundHighPass

Lets high frequencies through and cuts low ones, for thin sound. Inherits from [SoundModifier](#soundmodifier).

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Cutoff | number | `400` | Cutoff frequency in Hz (20 to 20000). |
| Resonance | number | `0.707` | Boost near the cutoff (0.1 to 10). |

## SoundEcho

Repeats the sound after a delay. Inherits from [SoundModifier](#soundmodifier).

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| DelayTime | number | `0.3` | Seconds between repeats (0.01 to 2). |
| Feedback | number | `0.4` | How much of each repeat feeds the next one (0 to 0.95). Higher gives more repeats. |
| Mix | number | `0.5` | Echo level added to the original sound (0 to 1). |

## SoundReverb

Adds room reverb. Inherits from [SoundModifier](#soundmodifier).

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| RoomSize | number | `0.6` | Size of the room (0 to 1). Larger rings longer. |
| Damping | number | `0.5` | How fast high frequencies fade in the tail (0 to 1). |
| Mix | number | `0.35` | Balance between the original (0) and the reverb (1). |

## SoundDistortion

Saturates and clips the sound. Inherits from [SoundModifier](#soundmodifier).

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Drive | number | `4` | Amount of distortion (1 to 50). |
| Mix | number | `1` | Balance between the original (0) and the distorted sound (1). |

## SoundGain

Changes the volume. Inherits from [SoundModifier](#soundmodifier).

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Volume | number | `1` | Volume multiplier (0 to 10). |

## SoundPitch

Changes the playback speed, and with it the pitch. Inherits from [SoundModifier](#soundmodifier).

It is not a separate effect: it multiplies the source's speed, so the sound also gets shorter or longer. Several SoundPitch modifiers multiply together. It works on a Sound and on SoundEmitter paths, not on a WiredSound. A disabled SoundPitch counts as 1.

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Pitch | number | `1` | Speed multiplier (0.25 to 4). 2 is one octave up. |

## SoundTremolo

Pulses the volume up and down. Inherits from [SoundModifier](#soundmodifier).

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Rate | number | `5` | Pulses per second (0.1 to 30). |
| Depth | number | `0.5` | How far the volume dips (0 to 1). |

## SoundChorus

Thickens the sound with slightly delayed, moving copies. Inherits from [SoundModifier](#soundmodifier).

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Rate | number | `0.8` | Speed of the movement in Hz (0.05 to 10). |
| Depth | number | `0.5` | Amount of movement (0 to 1). |
| Mix | number | `0.5` | Level of the copies (0 to 1). |

## SoundPan

Moves the sound between the left and right speakers. Inherits from [SoundModifier](#soundmodifier).

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Pan | number | `0` | -1 is full left, 0 is center, 1 is full right. |

## SoundCompressor

Evens out loud and quiet parts. Inherits from [SoundModifier](#soundmodifier).

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Threshold | number | `-18` | Level in decibels above which the sound is turned down (-60 to 0). |
| Ratio | number | `4` | How much to turn it down (1 to 20). 4 means 4 dB over the threshold comes out as 1 dB. |
| Attack | number | `0.01` | Seconds to react when the sound gets louder (0.001 to 1). |
| Release | number | `0.2` | Seconds to recover when it gets quieter (0.01 to 2). |

```lua
local muffle = Instance.new("SoundLowPass")
muffle.Cutoff = 500
muffle.Parent = music

local room = Instance.new("SoundReverb")
room.RoomSize = 0.8
room.Parent = music
```

## Sound graphs

A sound graph is a `.shadsg` file in the assets folder: a JSON node graph that makes sound sample by sample. Build one in Studio's sound graph editor (see [Studio](../studio.md)) and play it with a [WiredSound](#wiredsound).

Nodes come in these groups: Sources (oscillators, noise, samples, stream inputs, pluck), Drums, Values, Modulation (LFO, envelopes, clock, sequencer), Triggers, Filters, Effects, Dynamics, Math, Mixing and Output. A few rules:

- Every output port takes one wire. To send a signal to several places, put it through a `Splitter`. `Join` layers several streams into one.
- A graph can't feed back into itself.
- The `Output` node is what plays. Several `Output` nodes add together.
- The `Start` node pulses once when the sound starts. A trigger input left at a constant 1 also fires once at the start.
- A `Sample` node plays an audio file from the assets folder. Its `Delay` input waits that many seconds after each trigger before it starts, and its `Started` and `Ended` outputs pulse when it begins and finishes.
- To play one sound and then another a few seconds later, give the second `Sample` a `Delay`, or wire the first one's `Started` (or `Ended`) through a `Wait` node into the second one's `Trigger`. `Wait` passes each trigger on after `Seconds`, so Waits can be chained.

These nodes connect a graph to scripts:

| Node | What scripts see |
| --- | --- |
| `Parameter` | A value named by its `Name` field. It uses `Default` until a script calls `SetParameter(Name, value)`. Changes glide over `Smoothing` seconds. |
| `StreamInput` | Live audio that a Rust extension binds to this WiredSound under the node's `Name`, for example a voice chat speaker (`VoiceSpeaker:BindGraphInput`). It is silent while nothing is bound or no audio is arriving, and fades in and out (a few milliseconds) so binds, unbinds and gaps never click. `Volume` scales it; the `Active` output is 1 while audio arrives. Nodes with the same `Name` hear the same audio. `GetInputNames` lists the names. Studio's preview plays it as silence. |
| `Event` | When its `Trigger` input rises, fires `SoundEvent(Name, Value)` and the `GetEventSignal(Name)` signal with its `Value` input. |
| `Marker` | When the sound reaches `Time` seconds (every `Time` seconds with `Repeat`), fires an event named `Name`. The value is the time in seconds. |
| `End` | When its `Trigger` input rises, stops the WiredSound and fires `Ended`. |

A graph that fails to load or compile stays silent. Common errors are an unknown node, an output with more than one wire, and a loop.

## SoundService.SoundDampeningMode

`SoundDampeningMode` on [SoundService](services/SoundService.md) applies an acoustic preset to all game audio at once, such as `Room`, `Cave`, `SewerPipe`, `Underwater` or `Radio`. `None` turns it off. Switching presets crossfades over a short time.

```lua
game:GetService("SoundService").SoundDampeningMode = Enum.SoundDampeningMode.Underwater
```

See [SoundService](services/SoundService.md) for every preset and [Enum.SoundDampeningMode](enums.md#sounddampeningmode) for the values.

## Sound occlusion

Sound occlusion muffles 3D sounds that are behind walls and other parts, and makes them quieter. It is off by default. Turn it on with `SoundOcclusion` on [SoundService](services/SoundService.md):

```lua
game:GetService("SoundService").SoundOcclusion = true
```

Only 3D audio is affected: sources inside a [BasePart](world.md#basepart) (for a [SoundEmitter](#soundemitter), the part around each [SoundOutput](#soundoutput)) and extension audio streams that have a 3D emitter. Flat sounds, such as sounds in SoundService, GameUI or a popup, are never occluded.

### How it works

About ten times a second, each playing 3D source casts a ray from the camera to the center of its part and collects every part the ray passes through. These parts never block:

- The source's own part, the BaseParts it is nested in, and every part in their assembly: parts joined to them by welds or by being parented to each other.
- Parts with `CanQuery` set to false, and fully transparent parts (`Transparency` 1), the same parts `workspace:Raycast` skips by default.
- Parts the camera is inside, and parts beyond the source.

Voxel terrain counts as one more blocker when the ray passes through it. It uses the material of the voxels it hits.

Each blocking part has a dampening amount, which takes volume away, and a muffle amount, which filters out high frequencies. Both run from 0 to 1. Blockers multiply, so two walls block more than one:

- Volume: each part keeps `1 - Dampening * OcclusionVolumeReduction` of the volume.
- Muffling: each part keeps `1 - Muffle * OcclusionMuffling` of the clarity. The clarity lost moves a low-pass filter from 20000 Hz down toward `OcclusionCutoff`, evenly in pitch.

The sound glides to a new level over `OcclusionSmoothing` seconds, so stepping behind a wall fades the sound instead of cutting it.

With the defaults, one wall with no setting of its own keeps 65% of the volume and muffles the sound to about 2800 Hz. Two such walls keep 42% and muffle it to about 1100 Hz.

### Occlusion properties

These are properties of [SoundService](services/SoundService.md). Studio's Properties panel shows the tuning properties only while `SoundOcclusion` is on.

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| SoundOcclusion | boolean | `false` | Turns occlusion on. While it is off, no rays are cast and nothing is muffled. |
| OcclusionVolumeReduction | number | `0.7` | The share of the volume that a part with dampening 1 takes away (0 to 1). |
| OcclusionMuffling | number | `1` | How strongly a part with muffle 1 muffles (0 to 1). 0 turns muffling off. |
| OcclusionCutoff | number | `400` | The low-pass cutoff in Hz of a fully muffled sound (50 to 20000). |
| OcclusionDefaultDampening | number | `0.5` | The dampening and muffle of a part with no setting of its own (0 to 1). |
| OcclusionSmoothing | number | `0.25` | Seconds a sound takes to fade to a new occlusion level (0 to 5). |

### Occlusion methods

These are methods of [SoundService](services/SoundService.md). An amount runs from 0, where sound passes through, to 1, which blocks the most. It sets both the dampening and the muffle of the part. Each method errors if the part or material has the wrong class, and the `Set` methods error if the amount is outside 0 to 1.

`SetPartDampening(part: BasePart, amount: number): ()`

Sets how much one part blocks sound.

`GetPartDampening(part: BasePart): number?`

Returns the amount set with `SetPartDampening`, or `nil`.

`ClearPartDampening(part: BasePart): ()`

Removes the part's amount. The part falls back to the next rule in [Which setting wins](#which-setting-wins).

`SetMaterialDampening(material: Material, amount: number): ()`

Sets how much every part whose `Material` is this [Material](world.md#material) blocks sound, and terrain made of it.

`GetMaterialDampening(material: Material): number?`

Returns the amount set with `SetMaterialDampening`, or `nil`.

`ClearMaterialDampening(material: Material): ()`

Removes the material's amount.

Amounts set with these methods live in the running game only. They are not saved with the scene and are gone when Play stops. To save a setting with the scene, use a [SoundBehaviour](#soundbehaviour).

### Which setting wins

For each blocking part, the first of these that exists is used:

1. An enabled SoundBehaviour inside the part.
2. The part's amount from `SetPartDampening`.
3. An enabled SoundBehaviour inside the part's Material.
4. The material's amount from `SetMaterialDampening`.
5. `SoundService.OcclusionDefaultDampening`.

A disabled SoundBehaviour is skipped. If a part has several SoundBehaviours, the first enabled child counts. Terrain uses rules 3 to 5 with the material of the voxels the ray hits.

In third person the camera sits behind the character, so the character's own parts would muffle every sound in front of it. Give them an amount of 0, as in the example below.

### Example

```lua
local SoundService = game:GetService("SoundService")
SoundService.SoundOcclusion = true
SoundService.OcclusionCutoff = 300

SoundService:SetMaterialDampening(workspace.Materials.Glass, 0.15)

local seal = Instance.new("SoundBehaviour")
seal.Dampening = 1
seal.Muffle = 1
seal.Parent = workspace.Vault.Door

for _, item in workspace.Character:GetDescendants() do
	if item:IsA("BasePart") then
		SoundService:SetPartDampening(item, 0)
	end
end
```

## SoundBehaviour

Sets how much a part, or every part with a given material, blocks sound when [sound occlusion](#sound-occlusion) is on. Inherits from [BaseInstance](instance.md#baseinstance).

A SoundBehaviour must be the child of a [BasePart](world.md#basepart) or a [Material](world.md#material). Setting its `Parent` to anything else errors. Inside a part it applies to that part. Inside a Material it applies to every part whose `Material` is that Material, and to voxel terrain made of it. A SoundBehaviour inside a part wins over one inside its material; see [Which setting wins](#which-setting-wins).

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Enabled | boolean | `true` | When false, the SoundBehaviour is skipped and the next rule applies. |
| Dampening | number | `0.8` | How much volume the part takes away (0 to 1). |
| Muffle | number | `0.8` | How much the part muffles the sound (0 to 1). |

```lua
local curtain = Instance.new("SoundBehaviour")
curtain.Dampening = 0.2
curtain.Muffle = 0.6
curtain.Parent = workspace.Stage.Curtain
```
