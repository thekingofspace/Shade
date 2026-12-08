# Voice Chat

Voice chat for Shade games. The package adds one service, `VoiceChatService`, that opens **voice channels** on the [ConnectionService](../../docs/pages/connections.md) connection your game already has. Voice goes from each client to the server and from the server to the clients who may hear it; the server decides who hears whom. Every speaker can play through ordinary `Sound` and `SoundEmitter` instances, so 3D roll-off, effect modifiers, wires to `SoundOutput`s, `SoundService.SoundDampeningMode` and occlusion all apply, or be fed into a `WiredSound`'s sound graph and processed by its nodes. Speech can be recorded, saved under an Id, loaded again later and sent from the server to clients.

The server is optional: with no channel at all, the microphone can still play through a Sound and be recorded on the player's machine.

Audio is Opus (48 kHz mono, 20 ms frames, in-band FEC and packet-loss concealment) from the pure-Rust `opus-pure` crate, so the package builds for Linux and Windows without C libraries.

## Setup

1. In Studio, open **Project > Packages…**, find **Voice Chat** and choose **Install**, then **Rebuild and Reload** (or install with IPC: `shade_studio ipc MyGame packages_install '{"name": "voice-chat"}'`).
2. `VoiceChatService` now shows in the Explorer of every scene and of the server tree. Its properties are the microphone settings:

   | Property | Default | Meaning |
   | --- | --- | --- |
   | `TransmitMode` | `VoiceActivation` | `Enum.VoiceTransmitMode.VoiceActivation` (send while the microphone level is above `ActivationThreshold`, plus 400 ms), `PushToTalk` (send while `SetPushToTalk(true)`), `Open` (always send). |
   | `ActivationThreshold` | `0.3` | Level (same 0 to 1 scale as `Level`, 0 = -60 dBFS, 1 = full scale) that opens voice activation. |
   | `Bitrate` | `32000` | Opus bitrate in bits per second, 8000 to 64000. 24000 to 32000 is clear speech. |
   | `MicrophoneOpen` | read-only | True while a microphone (or test signal) is open. Show it so players know they can be heard. |
   | `Transmitting` | read-only | True while the local microphone is sending. |
   | `MicrophoneName` | read-only | The open device, or `Test tone 440 Hz` / `Test file`. |

3. Connect with ConnectionService, open the voice channel on the server, join it on clients, and start the microphone when the player agrees to it (examples below).

Compiled games need nothing else: Compile links the package into the game and the server.

Version 0.2.0 needs Shade 0.2.4 or newer (for the sound graph `StreamInput` node). On Shade 0.2.3, install 0.1.0, which has everything except graph inputs: `shade_studio ipc MyGame packages_install '{"name": "voice-chat", "version": "0.1.0"}'`.

## Example

Server script (`ServerScriptService`):

```lua
local ConnectionService = game:GetService("ConnectionService")
local VoiceChatService = game:GetService("VoiceChatService")

local server = ConnectionService:Connect()
local voice = VoiceChatService:OpenChannel(server, {
	Name = "Voice",
	Routing = Enum.VoiceRouting.Groups,
})

voice.SpeakerJoined:BindAction("team", function(client)
	voice:SetGroup(client, client.Data.Team)
	print(client.Data.Name, "joined voice on team", client.Data.Team)
end)

voice.SpeakingChanged:BindAction("indicator", function(client, speaking)
	print(client.Data.Name, if speaking then "is talking" else "stopped")
end)

voice.SpeakerLeft:BindAction("left", function(client, reason)
	print(client.Data.Name, "left voice:", reason)
end)

-- Record a player's next 10 seconds and keep it as "intro".
local function recordIntro(client)
	local recorder = voice:StartRecording(client, { Id = "intro", MaxDuration = 10 })
	recorder.Stopped:BindAction("save", function(recording)
		recording:Save()
		voice:SendRecording("intro")
	end)
end
```

Client script (`GameScriptService`):

```lua
local ConnectionService = game:GetService("ConnectionService")
local UserInputService = game:GetService("UserInputService")
local VoiceChatService = game:GetService("VoiceChatService")

local connection = ConnectionService:Connect(ConnectionService:GetServerAddress(), {
	Data = { Name = "Ann", Team = "Red" },
})
local voice = VoiceChatService:OpenChannel(connection, { Name = "Voice" })

-- Each speaker plays from the head of their character.
voice.SpeakerAdded:BindAction("place", function(speaker)
	local head = workspace:WaitForChild("Player" .. speaker.Id):WaitForChild("Head")
	local sound = Instance.new("Sound")
	sound.RollOffMinDistance = 8
	sound.RollOffMaxDistance = 80
	sound.Parent = head
	speaker:BindSound(sound)
	speaker.SpeakingChanged:BindAction("bubble", function(speaking)
		head.SpeakingBubble.Visible = speaking
	end)
end)

voice.RecordingReceived:BindAction("play", function(recording)
	recording:Play(workspace.Radio.Sound)
end)

-- Push-to-talk on V. The microphone only opens after this call.
VoiceChatService.TransmitMode = Enum.VoiceTransmitMode.PushToTalk
VoiceChatService:StartMicrophone()
UserInputService.InputBegan:BindAction("talk", function(input)
	if input.KeyCode == Enum.KeyCode.V then
		VoiceChatService:SetPushToTalk(true)
	end
end)
UserInputService.InputEnded:BindAction("talk", function(input)
	if input.KeyCode == Enum.KeyCode.V then
		VoiceChatService:SetPushToTalk(false)
	end
end)
```

Local only, without a server: hear yourself through an echo effect and keep the take.

```lua
local VoiceChatService = game:GetService("VoiceChatService")
VoiceChatService.TransmitMode = Enum.VoiceTransmitMode.Open
VoiceChatService:StartMicrophone()

local monitor = Instance.new("Sound")
Instance.new("SoundEcho").Parent = monitor
monitor.Parent = workspace
VoiceChatService.LocalSpeaker:BindSound(monitor)

local recorder = VoiceChatService.LocalSpeaker:StartRecording({ Id = "my-take", MaxDuration = 30 })
task.wait(5)
recorder:Stop():Save()
```

## Testing without a microphone

`StartMicrophone` takes a test signal instead of a device, and everything after it (voice activation, Opus, the network, recordings) runs exactly as with a real microphone:

```lua
VoiceChatService:StartMicrophone({ TestTone = 440 })              -- 440 Hz beeps: 0.8 s tone, 0.4 s pause
VoiceChatService:StartMicrophone({ TestFile = "sounds/voice.ogg" }) -- loops a file from assets/ (wav, ogg, flac, mp3)
VoiceChatService:StartMicrophone({ Device = "USB Microphone" })    -- a name from GetInputDevices()
```

Two players on one machine (two `shade_player` windows, or Studio Play plus a player) can test a channel; one player alone can hear itself with `voice:SetListeners(client, { client })` on the server.

## Routing

Each voice frame carries its speaker's ConnectionService client id; clients can't change it. For every frame the server sends it only to the members that may hear the speaker:

1. A speaker muted with `SetMuted` reaches nobody (the muted client also stops sending).
2. A listener deafened with `SetDeafened` hears nobody.
3. `SetListeners(speaker, list)` overrides everything below for that speaker; the list may include the speaker (an echo test).
4. Otherwise `channel.Routing` decides:
   - `Everyone`: every other member.
   - `Groups`: members with the same `SetGroup` name (members without a group hear each other).
   - `Filter`: `SetFilter(function(speaker, listener) return boolean end)`. The function runs on the server script's thread when a member joins or leaves, when `Refresh()` is called, and every `FilterInterval` seconds if that is above 0 (for proximity chat, for example `FilterInterval = 0.5` and a distance check). It must not yield.
   - `Manual`: nobody unless `SetListeners` says so.

## Sound graphs

A voice can go through a sound graph. In Studio's sound graph editor add a `StreamInput` node (under Sources), set its `Name` (say `Voice`), wire it through whatever nodes you like (a band-pass `Filter` and `Distortion` for a radio, `PitchShift`, `Delay`, a `Mixer` with static from a `Noise` node, …) to an `Output`, then bind the speaker:

```lua
local radio = Instance.new("WiredSound")
radio.Graph = game:GetService("AssetService"):GetAsset("sounds/radio.shadsg")
radio.Parent = workspace.Walkie.Handle
speaker:BindGraphInput(radio, "Voice") -- starts the WiredSound if it isn't playing
```

The input is silent while the speaker is quiet and fades in and out, so talk spurts and packet gaps don't click. Its `Active` output is 1 while voice arrives (wire it to an `ADSR` gate to add a squelch, for example). `speaker:UnbindGraphInput(radio, "Voice")` stops feeding it. A speaker can feed several graph inputs and Sounds at once; binding an input that another speaker feeds takes it over. `radio:GetInputNames()` lists a loaded graph's `StreamInput` names. Recordings go into graphs too: `recording:PlayInto(radio, "Voice")`.

A graph can also follow a voice without hearing it: `speaker:BindParameter(wiredSound, "Voice", "Level")` sets the graph's `Parameter` node named `Voice` to the speaker's level (0 to 1) about 30 times a second, and `"Speaking"` sets it to 1 while they talk and 0 otherwise. Use it to duck music under voice, drive a radio crackle, pulse a light hum, and so on. For simple effects without a graph, give the bound `Sound` modifier children (`SoundLowPass`, `SoundEcho`, …) or bind a `SoundEmitter` and wire it through modifiers to a `SoundOutput`.

## Recordings

`StartRecording` on a speaker (client), on `LocalSpeaker` (the microphone) or on a server channel (`voice:StartRecording(client)`) returns a `VoiceRecorder`. It stores the speaker's Opus packets as they arrive, without decoding or re-encoding, and keeps pauses as silence. It stops at `MaxDuration` (default 60 s, at most 600 s) or on `Stop()`, which return the `VoiceRecording`.

- `recording:Save(id?)` writes `<id>.opus` (with an `id`, the recording takes that Id, like "save as") (an ordinary Ogg Opus file with the Id, speaker and time in its tags) to `.shade/voice-recordings/` of the project in Studio and to `voice-recordings/` next to the game otherwise, the same way DataStoreService picks its folder. Ids are 1 to 100 bytes and case-sensitive; file names are hex-encoded so every Id works on Windows and Linux. Nothing is ever written into `assets/` or a packed game.
- `VoiceChatService:LoadRecording(id)` reads one back (also after a restart), `ListRecordings()` lists the saved Ids, `DeleteRecording(id)` removes one.
- `recording:ToBuffer()` / `VoiceChatService:LoadRecordingFromBuffer(buffer)` turn a recording into the `.opus` file bytes and back, for DataStores, ConnectionService messages or your own storage.
- `voice:SendRecording(recordingOrId, target?)` on the server sends a recording (or loads a saved one by Id) to one client, a list, or every member, over the channel's reliable side channel. Clients get it from `RecordingReceived`.
- `recording:Play(sound?, volume?)` plays it on a client through a `Sound`/`SoundEmitter` (started for you), or flat when no Sound is given; `volume` (0 to 10, default 1) scales it either way. `recording:PlayInto(wiredSound, input, volume?)` plays it into a sound graph's `StreamInput` node instead. Both return a `VoicePlayback` with `Ended`, `TimePosition` and `Stop()`.

## API reference

### VoiceChatService

| Member | Description |
| --- | --- |
| `OpenChannel(connection, options?)` | Server (`ServerConnection`): opens a voice channel and returns a `VoiceServerChannel`. Options: `Name` (default `"Voice"`), `Routing` (enum or name), `FilterInterval`. Client (`ClientConnection`): yields until it joined the server's channel and returns a `VoiceClientChannel`. Options: `Name`, `Timeout` (seconds to wait for the server, default 10), `Transmit` (send the microphone here, default true), `DefaultPlayback` (speakers that aren't bound to a Sound play flat, default true). Opening the same name again returns the same client channel. |
| `GetChannels()` | Voice channels on this script runtime's connections. |
| `StartMicrophone(options?)` | Client only. Yields until the microphone (or test signal) is open and returns its name. Options: `Device`, `TestTone`, `TestFile`. Nothing is captured before this call. |
| `StopMicrophone()` | Closes the microphone. It also closes when the scene ends and when Play stops in Studio. |
| `SetPushToTalk(talking)` / `PushToTalk` | The push-to-talk key state used by `TransmitMode = PushToTalk`. |
| `GetInputDevices()` | Yields; the input device names. |
| `LocalSpeaker` | The microphone as a `VoiceSpeaker` (Id 0, `IsLocal`): bind it to Sounds to monitor yourself, record it, read `IsSpeaking`/`Level`, set `Muted` to stop sending. `nil` on the server. |
| `MicrophoneLevel` | The microphone level right now, even while not transmitting (for a "test your mic" meter). |
| `LoadRecording(id)`, `ListRecordings()`, `DeleteRecording(id)` | Yield; saved recordings. |
| `LoadRecordingFromBuffer(buffer)` | A recording from `ToBuffer()` bytes or any Ogg Opus file. |

### VoiceServerChannel

| Member | Description |
| --- | --- |
| `Name`, `IsOpen`, `Connection` | The channel. |
| `Routing`, `FilterInterval` | Writable; see Routing. |
| `SpeakerJoined(client)`, `SpeakerLeft(client, reason)` | A client joined or left the channel. Joins that happen before a script binds `SpeakerJoined` wait for the first binding. |
| `SpeakingChanged(client, speaking)` | A member started or stopped talking. |
| `Closed(reason)` | The channel closed (the server called `Disconnect` or the connection ended). |
| `GetSpeakers()`, `IsSpeaking(client)`, `GetLevel(client)` | Members and who is talking now. |
| `SetMuted(client, muted)`, `IsMuted(client)` | Server mute. Clients see it as `MutedByServer` / `IsMuted`. |
| `SetDeafened(client, deafened)`, `IsDeafened(client)` | The client hears nobody. |
| `SetGroup(client, name?)`, `GetGroup(client)` | Groups for `Routing = Groups`. |
| `SetListeners(speaker, clients?)`, `GetListeners(speaker)` | Explicit listener list (nil removes it). |
| `SetFilter(fn?)`, `Refresh()` | Filter routing. |
| `CanHear(listener, speaker)` | The current decision. |
| `Remove(client, reason?)` | Removes a client from the voice channel (not from the game). |
| `StartRecording(client, options?)` | Records a member: `{ Id, MaxDuration }`. |
| `SendRecording(recordingOrId, target?)` | Yields; returns how many clients it went to. |
| `Disconnect(reason?)` | Closes the channel for everyone. |

### VoiceClientChannel

| Member | Description |
| --- | --- |
| `Name`, `IsOpen`, `Connection` | The channel. |
| `Transmit`, `DefaultPlayback` | Writable; see `OpenChannel`. |
| `IsMuted`, `MutedChanged(muted)` | The server muted this client. |
| `SpeakerAdded(speaker)`, `SpeakerRemoved(speaker)` | Other members joined or left. Members already in the channel are announced too: speakers that arrive before a script binds `SpeakerAdded` wait for the first binding. |
| `RecordingReceived(recording)` | The server sent a recording. |
| `Disconnected(reason)` | The channel or connection closed. |
| `GetSpeakers()`, `GetSpeaker(id)` | Speakers by client id. |
| `Disconnect(reason?)` | Leaves the channel. |

### VoiceSpeaker

| Member | Description |
| --- | --- |
| `Id` | The speaker's ConnectionService client id (0 for `LocalSpeaker`). |
| `IsLocal`, `Channel` | `LocalSpeaker` or a channel member. |
| `IsSpeaking`, `Level`, `SpeakingChanged(speaking)` | Who is talking, for UI. `Level` is 0 to 1. A speaker can already be talking when `SpeakerAdded` runs, so read `IsSpeaking` once after binding `SpeakingChanged`. |
| `Volume` | Writable, 0 to 10, this player's playback volume for the speaker. |
| `Muted` | Writable. Remote speakers: don't play them here. `LocalSpeaker`: stop sending. |
| `MutedByServer`, `MutedChanged(muted)` | The server muted the speaker. |
| `BindSound(sound)`, `UnbindSound(sound)`, `GetSounds()` | Play the speaker through a `Sound` or `SoundEmitter` (it starts playing). A speaker can feed several. |
| `BindGraphInput(wiredSound, input)`, `UnbindGraphInput(wiredSound, input)` | Feed the speaker's voice into the graph's `StreamInput` nodes named `input` (the WiredSound starts playing). See Sound graphs. |
| `BindParameter(wiredSound, parameter, "Level" \| "Speaking")`, `UnbindParameter(wiredSound, parameter)` | Drive a sound graph `Parameter` node. |
| `StartRecording(options?)` | Records the speaker on this client. |

### VoiceRecording, VoiceRecorder, VoicePlayback

| Member | Description |
| --- | --- |
| `VoiceRecording.Id`, `SpeakerId`, `Duration`, `CreatedAt`, `Size` | Id, client id of the speaker, seconds, Unix time, encoded bytes. |
| `VoiceRecording:Save(id?)`, `Play(sound?, volume?)`, `PlayInto(wiredSound, input, volume?)`, `ToBuffer()` | See Recordings. |
| `VoiceRecorder.IsRecording`, `Duration`, `SpeakerId`, `Stopped(recording)`, `Stop()` | A recording in progress. |
| `VoicePlayback.IsPlaying`, `TimePosition`, `Recording`, `Ended()`, `Stop()` | A recording playing. |

## Privacy

- The microphone opens only when a client script calls `StartMicrophone`, and closes on `StopMicrophone`, when the scene ends, and when Play stops in Studio.
- `MicrophoneOpen` and `Transmitting` (with `GetPropertyChangedSignal`) and `LocalSpeaker.IsSpeaking` let the game show a "mic on" indicator; `SpeakingChanged` on the server and on every speaker shows who is transmitting.
- A client the server muted stops sending, and `LocalSpeaker.Muted = true` stops sending without closing the device.

## How it works

`OpenChannel` on the server opens two ConnectionService channels: `<Name>` (unreliable, voice frames) and `<Name>/VoiceControl` (reliable: roster, mutes, recording transfers). Both show up in `server:GetChannels()`. The microphone runs on the `shade-voice-capture` thread: it resamples to 48 kHz mono, cuts 20 ms frames, applies the transmit mode and encodes with Opus. The server relays frames on network threads without decoding them. Clients decode on arrival, use in-band FEC for a single lost frame and concealment for up to three, keep a 60 ms jitter buffer per talk spurt and drop audio that falls more than 250 ms behind. Speaking timeouts, parameter updates and playback pacing run on the `shade-voice` thread; Luau only ever sees signals through the scheduler.

Each voice frame is about 80 to 100 bytes plus headers at 32 kb/s, 50 per second per speaker.

## Limits

- Graph inputs need Shade 0.2.4 or newer; scripts can't produce audio for a `StreamInput` themselves, only bind a speaker or a recording to it.
- The server has no audio device: recordings play on clients.
- A recording transfer is at most 16 MB (more than an hour at 32 kb/s).
