# SoundService

SoundService holds sounds that play flat, with no 3D position, such as music and interface sounds.

- **Inherits:** [BaseInstance](BaseInstance.md) › [ServiceInstance](ServiceInstance.md) › **SoundService**
- **Service:** get it with `game:GetService("SoundService")`. Services can't be created, reparented, cloned or destroyed.
- **Scope:** Game: game (client) scripts only. Each scene tree has one.

It also sets an acoustic preset that every game sound passes through. It exists in scene trees and runs on the client.

Sound sources inside SoundService play flat, with no distance roll-off and no panning. Sources under a [BasePart](BasePart.md) are 3D instead: their roll-off and pan follow the camera. See [Sound](../sound.md) for the sound classes.

Also has everything from [ServiceInstance](ServiceInstance.md): the properties, methods and events of ServiceInstance and the classes above it work on SoundService too. They are listed on those pages and not repeated here. SoundService adds no events of its own.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| SoundDampeningMode | [Enum.SoundDampeningMode](../enums.md#sounddampeningmode) | `Enum.SoundDampeningMode.None` | An acoustic preset applied to the mix of all game sounds. [More](#sounddampeningmode) |
| PlayWhenUnfocused | `boolean` | `true` | When false, game sounds are silent while the game window is unfocused. They keep playing, so they are in step when focus returns. Sounds inside a [popup](PopupService.md) always play. |
| SoundOcclusion | `boolean` | `false` | Muffles 3D sounds behind parts. See [Sound occlusion](../sound.md#sound-occlusion). [More](#soundocclusion) |
| OcclusionVolumeReduction | `number` | `0.7` | The share of the volume that a part with dampening 1 takes away (0 to 1). |
| OcclusionMuffling | `number` | `1` | How strongly a part with muffle 1 muffles (0 to 1). |
| OcclusionCutoff | `number` | `400` | The low-pass cutoff in Hz of a fully muffled sound (50 to 20000). |
| OcclusionDefaultDampening | `number` | `0.5` | The dampening and muffle of a part with no setting of its own (0 to 1). |
| OcclusionSmoothing | `number` | `0.25` | Seconds a sound takes to fade to a new occlusion level (0 to 5). |

### SoundDampeningMode

An acoustic preset applied to the mix of all game sounds.

Every game sound mixes into one master bus, and this preset is applied to that bus. `None` leaves the sound dry. The other presets add filtering, echo and reverb to make the game sound like a place or a device: `Room`, `Bathroom`, `Hallway`, `StoneCorridor`, `Cave`, `Tunnel`, `SewerPipe`, `Hangar`, `Arena`, `ConcertHall`, `Cathedral`, `Forest`, `Canyon`, `City`, `Underwater`, `Muffled`, `Radio`, `Telephone` and `Megaphone`.

Changing the preset crossfades from the old one to the new one over about a third of a second.

```lua
local SoundService = game:GetService("SoundService")

workspace.Water.Touched:BindAction("dive", function()
	SoundService.SoundDampeningMode = Enum.SoundDampeningMode.Underwater
end)
```

### SoundOcclusion

Muffles 3D sounds behind parts. See [Sound occlusion](../sound.md#sound-occlusion).

Each playing 3D sound casts a ray from the camera to its emitter part about ten times a second, and every part in between lowers its volume and muffles it. Studio shows the `Occlusion*` tuning properties only while this is on.

```lua
local SoundService = game:GetService("SoundService")
SoundService.SoundOcclusion = true
SoundService:SetMaterialDampening(workspace.Materials.Concrete, 0.9)
```

## Methods

| Method | Description |
| --- | --- |
| [SetPartDampening](#setpartdampening)`(part: BasePart, amount: number): ()` | Sets how much one part blocks sound when occlusion is on, from 0 (sound passes through) to 1 (blocks the most). |
| [GetPartDampening](#getpartdampening)`(part: BasePart): number?` | Returns the part's amount set with `SetPartDampening`, or `nil`. |
| [ClearPartDampening](#clearpartdampening)`(part: BasePart): ()` | Removes the part's amount set with `SetPartDampening`. |
| [SetMaterialDampening](#setmaterialdampening)`(material: Material, amount: number): ()` | Sets how much every part with this Material, and terrain made of it, blocks sound when occlusion is on (0 to 1). |
| [GetMaterialDampening](#getmaterialdampening)`(material: Material): number?` | Returns the material's amount set with `SetMaterialDampening`, or `nil`. |
| [ClearMaterialDampening](#clearmaterialdampening)`(material: Material): ()` | Removes the material's amount set with `SetMaterialDampening`. |

### SetPartDampening

```lua
SoundService:SetPartDampening(part: BasePart, amount: number): ()
```

Sets how much one part blocks sound when occlusion is on, from 0 (sound passes through) to 1 (blocks the most). Errors unless `part` is a BasePart and `amount` is from 0 to 1. The value lives in the running game only and is not saved. See [Which setting wins](../sound.md#which-setting-wins) for how it combines with [SoundBehaviour](SoundBehaviour.md).

### GetPartDampening

```lua
SoundService:GetPartDampening(part: BasePart): number?
```

Returns the part's amount set with `SetPartDampening`, or `nil`.

### ClearPartDampening

```lua
SoundService:ClearPartDampening(part: BasePart): ()
```

Removes the part's amount set with `SetPartDampening`.

### SetMaterialDampening

```lua
SoundService:SetMaterialDampening(material: Material, amount: number): ()
```

Sets how much every part with this Material, and terrain made of it, blocks sound when occlusion is on (0 to 1). The value lives in the running game only and is not saved.

### GetMaterialDampening

```lua
SoundService:GetMaterialDampening(material: Material): number?
```

Returns the material's amount set with `SetMaterialDampening`, or `nil`.

### ClearMaterialDampening

```lua
SoundService:ClearMaterialDampening(material: Material): ()
```

Removes the material's amount set with `SetMaterialDampening`.

## Example

```lua
local soundService = game:GetService("SoundService")
```

## See also

- [SoundService guide](../services/SoundService.md)
