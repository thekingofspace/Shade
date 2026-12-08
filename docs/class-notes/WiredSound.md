Plays a sound graph.

`Graph` links to a `.shadsg` file; see [Sound graphs](../sound.md#sound-graphs). Scripts can't build or change a graph. They can play it, set its `Parameter` nodes and listen to its events. Rust extensions can also feed live audio into its `StreamInput` nodes (see [Extensions](../../extensions.md#feeding-a-sound-graph)).

The graph and any audio files it uses load in the background. Playback starts once everything is loaded. Changing `Graph` while playing restarts with the new graph. [Modifiers](SoundModifier.md) that are children of the WiredSound are applied to its output in child order; [SoundPitch](SoundPitch.md) has no effect on it. Like a Sound, it is 3D when it is inside a BasePart.

## Properties

### Graph

The `.shadsg` sound graph to play.

### Volume

Loudness (0 to 10).

### Playing

True while playing. Setting it to true starts or continues; setting it to false pauses. Neither fires an event.

### TimePosition

Seconds since the graph started. Does not fire `Changed`.

### RollOffMinDistance

3D only. Full volume within this many studs (0 to 100000).

### RollOffMaxDistance

3D only. Silent beyond this many studs (0 to 100000).

## Methods

### Play

Starts the graph from the beginning, even if it is already playing. Fires `Played`.

### Stop

Stops the graph and rewinds. Fires `Stopped`.

### Pause

Pauses the graph. Fires `Paused`.

### Resume

Continues a paused graph. Fires `Resumed`.

### OnTick

Returns a new signal that fires every `seconds` of graph time while playing. `seconds` must be a positive number.

### SetParameter

Sets the value of every `Parameter` node with that name. The value glides over the node's `Smoothing` time. Values are kept on the instance, so they also apply after `Play`, and can be set before the graph loads. `value` must be a finite number.

### GetParameter

Returns the value set with `SetParameter`. If none was set, returns the node's `Default`. Returns nil when the name was never set and the graph has no such parameter (or has not loaded yet).

### GetInputNames

Returns the `Name` of every `StreamInput` node in the graph, each name once: the inputs a Rust extension can feed with live audio. Empty until the graph has loaded (the WiredSound must be in the game).

### GetEventSignal

Returns the signal for the graph's `Event` or `Marker` nodes with that name. It fires with the event's value.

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

An `End` node in the graph fired. `Playing` becomes false.

### SoundEvent(name, value)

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
