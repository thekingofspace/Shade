# WiredSound

Plays a sound graph.

- **Inherits:** [BaseInstance](BaseInstance.md) › **WiredSound**
- **Creatable:** `Instance.new("WiredSound")`. Studio's Insert menu lists it under Sound.

`Graph` links to a `.shadsg` file; see [Sound graphs](../sound.md#sound-graphs). Scripts can't build or change a graph. They can play it, set its `Parameter` nodes and listen to its events. Rust extensions can also feed live audio into its `StreamInput` nodes (see [Extensions](../../extensions.md#feeding-a-sound-graph)).

The graph and any audio files it uses load in the background. Playback starts once everything is loaded. Changing `Graph` while playing restarts with the new graph. [Modifiers](SoundModifier.md) that are children of the WiredSound are applied to its output in child order; [SoundPitch](SoundPitch.md) has no effect on it. Like a Sound, it is 3D when it is inside a BasePart.

Also has everything from [BaseInstance](BaseInstance.md): the properties, methods and events of BaseInstance and the classes above it work on WiredSound too. They are listed on those pages and not repeated here.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Graph | [AssetRef](../datatypes.md#assetref)`?` (SoundGraph) | `nil` | The `.shadsg` sound graph to play. |
| Volume | `number` | `0.5` | Loudness (0 to 10). |
| Playing | `boolean` | `false` | True while playing. Setting it to true starts or continues; setting it to false pauses. Neither fires an event. |
| TimePosition | `number` | `0` | Seconds since the graph started. Does not fire `Changed`. *Read only.* *Not saved.* |
| RollOffMinDistance | `number` | `10` | 3D only. Full volume within this many studs (0 to 100000). |
| RollOffMaxDistance | `number` | `100` | 3D only. Silent beyond this many studs (0 to 100000). |

## Methods

| Method | Description |
| --- | --- |
| [Play](#play)`(): ()` | Starts the graph from the beginning, even if it is already playing. |
| [Stop](#stop)`(): ()` | Stops the graph and rewinds. |
| [Pause](#pause)`(): ()` | Pauses the graph. |
| [Resume](#resume)`(): ()` | Continues a paused graph. |
| [OnTick](#ontick)`(seconds: number): GameBindableInput<()>` | Returns a new signal that fires every `seconds` of graph time while playing. |
| [SetParameter](#setparameter)`(name: string, value: number): ()` | Sets the value of every `Parameter` node with that name. |
| [GetParameter](#getparameter)`(name: string): number?` | Returns the value set with `SetParameter`. |
| [GetInputNames](#getinputnames)`(): { string }` | Returns the `Name` of every `StreamInput` node in the graph, each name once: the inputs a Rust extension can feed with live audio. |
| [GetEventSignal](#geteventsignal)`(name: string): GameBindableInput<(number)>` | Returns the signal for the graph's `Event` or `Marker` nodes with that name. |

### Play

```lua
WiredSound:Play(): ()
```

Starts the graph from the beginning, even if it is already playing. Fires `Played`.

### Stop

```lua
WiredSound:Stop(): ()
```

Stops the graph and rewinds. Fires `Stopped`.

### Pause

```lua
WiredSound:Pause(): ()
```

Pauses the graph. Fires `Paused`.

### Resume

```lua
WiredSound:Resume(): ()
```

Continues a paused graph. Fires `Resumed`.

### OnTick

```lua
WiredSound:OnTick(seconds: number): GameBindableInput<()>
```

Returns a new signal that fires every `seconds` of graph time while playing. `seconds` must be a positive number.

### SetParameter

```lua
WiredSound:SetParameter(name: string, value: number): ()
```

Sets the value of every `Parameter` node with that name. The value glides over the node's `Smoothing` time. Values are kept on the instance, so they also apply after `Play`, and can be set before the graph loads. `value` must be a finite number.

### GetParameter

```lua
WiredSound:GetParameter(name: string): number?
```

Returns the value set with `SetParameter`. If none was set, returns the node's `Default`. Returns nil when the name was never set and the graph has no such parameter (or has not loaded yet).

### GetInputNames

```lua
WiredSound:GetInputNames(): { string }
```

Returns the `Name` of every `StreamInput` node in the graph, each name once: the inputs a Rust extension can feed with live audio. Empty until the graph has loaded (the WiredSound must be in the game).

### GetEventSignal

```lua
WiredSound:GetEventSignal(name: string): GameBindableInput<(number)>
```

Returns the signal for the graph's `Event` or `Marker` nodes with that name. It fires with the event's value.

## Events

| Event | Handler receives | Description |
| --- | --- | --- |
| [Played](#played) | nothing | `Play` was called. |
| [Paused](#paused) | nothing | `Pause` was called. |
| [Resumed](#resumed) | nothing | `Resume` was called. |
| [Stopped](#stopped) | nothing | `Stop` was called. |
| [Ended](#ended) | nothing | An `End` node in the graph fired. |
| [SoundEvent](#soundevent) | `name: string, value: number` | An `Event` or `Marker` node fired. |

### Played

```lua
WiredSound.Played: GameBindableInput<()>
```

The handler receives no arguments.

`Play` was called.

### Paused

```lua
WiredSound.Paused: GameBindableInput<()>
```

The handler receives no arguments.

`Pause` was called.

### Resumed

```lua
WiredSound.Resumed: GameBindableInput<()>
```

The handler receives no arguments.

`Resume` was called.

### Stopped

```lua
WiredSound.Stopped: GameBindableInput<()>
```

The handler receives no arguments.

`Stop` was called.

### Ended

```lua
WiredSound.Ended: GameBindableInput<()>
```

The handler receives no arguments.

An `End` node in the graph fired. `Playing` becomes false.

### SoundEvent

```lua
WiredSound.SoundEvent: GameBindableInput<string, number>
```

The handler receives `name: string, value: number`.

An `Event` or `Marker` node fired. Use `GetEventSignal` to listen to one name only.

## Example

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

```lua
engine.SoundEvent:BindAction("log", function(name, value)
	print(name, value)
end)
```

## See also

- [Audio › WiredSound](../sound.md#wiredsound)
