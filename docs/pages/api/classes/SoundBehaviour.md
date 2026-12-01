# SoundBehaviour

Sets how much its parent blocks sound when [sound occlusion](../sound.md#sound-occlusion) is on (`SoundService.SoundOcclusion`).

- **Inherits:** [BaseInstance](BaseInstance.md) › **SoundBehaviour**
- **Creatable:** `Instance.new("SoundBehaviour")`. Studio's Insert menu lists it under Sound.
- **Parent:** Studio's Insert menu offers it inside a [BasePart](BasePart.md) or a [Material](Material.md).

Put it inside a [BasePart](BasePart.md) to make that part block sound, or inside a [Material](Material.md) to make every part using that material (and voxel terrain made of it) block sound. Setting its `Parent` to anything else raises an error. Only 3D sounds, the ones inside a BasePart, are occluded; sounds in SoundService play unaffected.

A SoundBehaviour inside the part wins over `SoundService:SetPartDampening`, which wins over a SoundBehaviour in the part's Material, then `SetMaterialDampening`, then `SoundService.OcclusionDefaultDampening`. See [Which setting wins](../sound.md#which-setting-wins). Unlike the SoundService methods, a SoundBehaviour is saved with the scene.

Also has everything from [BaseInstance](BaseInstance.md): the properties, methods and events of BaseInstance and the classes above it work on SoundBehaviour too. They are listed on those pages and not repeated here. SoundBehaviour adds no methods or events of its own.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Enabled | `boolean` | `true` | When false, the SoundBehaviour is skipped and the next rule applies. |
| Dampening | `number` | `0.8` | How much volume the part takes away from a sound behind it, from 0 (none) to 1 (as much as `SoundService.OcclusionVolumeReduction` allows). Several blocking parts multiply. |
| Muffle | `number` | `0.8` | How much the part muffles a sound behind it, from 0 (clear) to 1 (down to `SoundService.OcclusionCutoff`). |

## Example

```lua
local SoundService = game:GetService("SoundService")
SoundService.SoundOcclusion = true

local seal = Instance.new("SoundBehaviour")
seal.Dampening = 1
seal.Muffle = 1
seal.Parent = workspace.Vault.Door

local curtain = Instance.new("SoundBehaviour")
curtain.Dampening = 0.2
curtain.Muffle = 0.6
curtain.Parent = workspace.Stage.Curtain
```

## See also

- [Audio › SoundBehaviour](../sound.md#soundbehaviour)
