# SoundService

SoundService holds sounds that play flat, with no 3D position, such as music and interface sounds. It also sets an acoustic preset that every game sound passes through, and controls sound occlusion: 3D sounds muffled by the parts between them and the camera. It exists in scene trees and runs on the client.

Sound sources inside SoundService play flat, with no distance roll-off and no panning. Sources under a [BasePart](../world.md#basepart) are 3D instead: their roll-off and pan follow the camera. See [Sound](../sound.md) for the sound classes.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| SoundDampeningMode | [Enum.SoundDampeningMode](../enums.md#sounddampeningmode) | `None` | An acoustic preset applied to the mix of all game sounds. |
| PlayWhenUnfocused | boolean | `true` | When false, game sounds are silent while the game window is unfocused. They keep playing, so they are in step when focus returns. Sounds inside a [popup](PopupService.md) always play. |
| SoundOcclusion | boolean | `false` | Muffles 3D sounds behind parts. See [Sound occlusion](../sound.md#sound-occlusion). |
| OcclusionVolumeReduction | number | `0.7` | The share of the volume that a part with dampening 1 takes away (0 to 1). |
| OcclusionMuffling | number | `1` | How strongly a part with muffle 1 muffles (0 to 1). |
| OcclusionCutoff | number | `400` | The low-pass cutoff in Hz of a fully muffled sound (50 to 20000). |
| OcclusionDefaultDampening | number | `0.5` | The dampening and muffle of a part with no setting of its own (0 to 1). |
| OcclusionSmoothing | number | `0.25` | Seconds a sound takes to fade to a new occlusion level (0 to 5). |

Studio shows the `Occlusion*` tuning properties only while `SoundOcclusion` is on.

## Methods

These set how much a part or a material blocks sound when occlusion is on. An amount runs from 0, where sound passes through, to 1, which blocks the most. The values live in the running game only and are not saved. See [Which setting wins](../sound.md#which-setting-wins) for how they combine with [SoundBehaviour](../sound.md#soundbehaviour).

| Method | Description |
| --- | --- |
| `SetPartDampening(part: BasePart, amount: number): ()` | Sets the amount for one part. Errors unless `part` is a BasePart and `amount` is from 0 to 1. |
| `GetPartDampening(part: BasePart): number?` | Returns the part's amount, or `nil`. |
| `ClearPartDampening(part: BasePart): ()` | Removes the part's amount. |
| `SetMaterialDampening(material: Material, amount: number): ()` | Sets the amount for every part with this Material, and terrain made of it. |
| `GetMaterialDampening(material: Material): number?` | Returns the material's amount, or `nil`. |
| `ClearMaterialDampening(material: Material): ()` | Removes the material's amount. |

### SoundDampeningMode

Every game sound mixes into one master bus, and this preset is applied to that bus. `None` leaves the sound dry. The other presets add filtering, echo and reverb to make the game sound like a place or a device: `Room`, `Bathroom`, `Hallway`, `StoneCorridor`, `Cave`, `Tunnel`, `SewerPipe`, `Hangar`, `Arena`, `ConcertHall`, `Cathedral`, `Forest`, `Canyon`, `City`, `Underwater`, `Muffled`, `Radio`, `Telephone` and `Megaphone`.

Changing the preset crossfades from the old one to the new one over about a third of a second.

```lua
local SoundService = game:GetService("SoundService")

workspace.Water.Touched:BindAction("dive", function()
	SoundService.SoundDampeningMode = Enum.SoundDampeningMode.Underwater
end)
```

### SoundOcclusion

```lua
local SoundService = game:GetService("SoundService")
SoundService.SoundOcclusion = true
SoundService:SetMaterialDampening(workspace.Materials.Concrete, 0.9)
```
