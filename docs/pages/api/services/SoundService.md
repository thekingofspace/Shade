# SoundService

SoundService holds sounds that play flat, with no 3D position, such as music and interface sounds. It also sets an acoustic preset that every game sound passes through. It exists in scene trees and runs on the client.

Sound sources inside SoundService play flat, with no distance roll-off and no panning. Sources under a [BasePart](../world.md#basepart) are 3D instead: their roll-off and pan follow the camera. See [Sound](../sound.md) for the sound classes.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| SoundDampeningMode | [Enum.SoundDampeningMode](../enums.md#sounddampeningmode) | `None` | An acoustic preset applied to the mix of all game sounds. |
| PlayWhenUnfocused | boolean | `true` | When false, game sounds are silent while the game window is unfocused. They keep playing, so they are in step when focus returns. Sounds inside a [popup](PopupService.md) always play. |

### SoundDampeningMode

Every game sound mixes into one master bus, and this preset is applied to that bus. `None` leaves the sound dry. The other presets add filtering, echo and reverb to make the game sound like a place or a device: `Room`, `Bathroom`, `Hallway`, `StoneCorridor`, `Cave`, `Tunnel`, `SewerPipe`, `Hangar`, `Arena`, `ConcertHall`, `Cathedral`, `Forest`, `Canyon`, `City`, `Underwater`, `Muffled`, `Radio`, `Telephone` and `Megaphone`.

Changing the preset crossfades from the old one to the new one over about a third of a second.

```lua
local SoundService = game:GetService("SoundService")

workspace.Water.Touched:BindAction("dive", function()
	SoundService.SoundDampeningMode = Enum.SoundDampeningMode.Underwater
end)
```
