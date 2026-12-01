Evens out loud and quiet parts.

## Properties

### Threshold

Level in decibels above which the sound is turned down (-60 to 0).

### Ratio

How much to turn it down (1 to 20). 4 means 4 dB over the threshold comes out as 1 dB.

### Attack

Seconds to react when the sound gets louder (0.001 to 1).

### Release

Seconds to recover when it gets quieter (0.01 to 2).

## Example

```lua
local muffle = Instance.new("SoundLowPass")
muffle.Cutoff = 500
muffle.Parent = music

local room = Instance.new("SoundReverb")
room.RoomSize = 0.8
room.Parent = music
```
