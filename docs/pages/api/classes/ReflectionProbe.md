# ReflectionProbe

Captures the surroundings at a point and uses them as the reflections of every surface inside a box, so shiny and metallic parts reflect the room they are in instead of the sky.

- **Inherits:** [BaseInstance](BaseInstance.md) › **ReflectionProbe**
- **Creatable:** `Instance.new("ReflectionProbe")`. Studio's Insert menu lists it under Lighting.

Only ReflectionProbes inside [Workspace](Workspace.md) work. The box is centered on `CFrame` and `Size` studs across; the capture is taken from its center. As with [FogVolume](FogVolume.md), `CFrame` is relative to a parent [BasePart](BasePart.md), [Model](Model.md), [Bone](Bone.md) or [EffectMedium](EffectMedium.md). Make the box match the room: with `BoxProjection` on, reflections are projected onto the box's walls, so they line up with the real walls of a box-shaped room.

A capture renders the scene six times from the probe (one cube face per frame, so a capture takes six frames), then filters it into blurry and sharp reflections for rough and smooth surfaces. It all runs on the GPU; the main thread only switches the capture cameras on and off. The capture sees parts, terrain, part lights, the sky and the distance fog of the [Atmosphere](Atmosphere.md) (with Realistic lighting each capture also draws the physical sky), but not [FogVolume](FogVolume.md)s, lens flares or post-processing. The sky dome follows the game camera, so a probe far from the camera sees a distorted sky; outdoors, keep probes near where the player is or rely on the sky reflections surfaces get without a probe.

Where boxes overlap, Bevy blends them using `Falloff`. Surfaces outside every probe reflect the sky as before. A probe only changes the reflections (and the ambient light) of surfaces inside its box; how shiny a surface is comes from its [Material](Material.md).

Also has everything from [BaseInstance](BaseInstance.md): the properties, methods and events of BaseInstance and the classes above it work on ReflectionProbe too. They are listed on those pages and not repeated here. ReflectionProbe adds no events of its own.

## Cost

- `Baked` probes capture once when they appear, again when `Mode` or `Resolution` changes or `:Refresh()` is called, and cost nothing in between: their capture cameras are removed after each capture.
- `Realtime` probes keep their six cameras and recapture every `UpdateInterval` seconds (0 means continuously). Each frame of a capture renders the whole scene once more at `Resolution` by `Resolution` pixels. The GPU part is small (a few tenths of a millisecond at 256), but the extra camera also has to be culled and prepared on the CPU, shadow maps included, which costs about as much as a second game camera. A continuous probe pays that every frame; an `UpdateInterval` of 1 second or more pays it for six frames per interval.
- `LightManager.ReflectionProbesEnabled = false` turns every probe off and frees them.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| CFrame | [CFrame](../datatypes.md#cframe) | `CFrame.identity` | Position and rotation of the box's center. Relative to the parent when the parent is a BasePart, Model, Bone or EffectMedium. |
| Position | [Vector3](../datatypes.md#vector3) | `Vector3.new(0, 0, 0)` | The position part of `CFrame`. Not saved; `CFrame` is. |
| Size | [Vector3](../datatypes.md#vector3) | `Vector3.new(32, 16, 32)` | Size of the box in studs. |
| Enabled | `boolean` | `true` | Turns the probe off and frees it when `false`. |
| Mode | [Enum.ReflectionProbeMode](../enums.md#reflectionprobemode) | `Enum.ReflectionProbeMode.Baked` | `Baked` captures once (and on `:Refresh()`); `Realtime` recaptures every `UpdateInterval` seconds. |
| Resolution | `number` | `256` | Size of each cube face in pixels (16 to 1024), rounded to the nearest power of two. 128 or 256 is plenty for most rooms. |
| Intensity | `number` | `1` | Multiplies the brightness of the reflections (0 to 10). |
| Falloff | `number` | `0.2` | How far into the box the reflections fade in from its edges (0 to 1), as a fraction of the box. 0 is a hard edge. |
| UpdateInterval | `number` | `1` | Seconds between captures of a `Realtime` probe (0 to 600). 0 captures continuously. |
| BoxProjection | `boolean` | `true` | Projects reflections onto the walls of the box (parallax correction). Turn it off for a probe that should reflect things far away, as if at infinity. |

## Methods

| Method | Description |
| --- | --- |
| [Refresh](#refresh)`(): ()` | Captures the probe again. |

### Refresh

```lua
ReflectionProbe:Refresh(): ()
```

Captures the probe again. Use it on `Baked` probes after the room changes. The new reflections appear about ten frames later.

```lua
workspace.Room.ReflectionProbe:Refresh()
```

## Example

```lua
local probe = Instance.new("ReflectionProbe")
probe.Size = Vector3.new(40, 14, 30)
probe.Position = Vector3.new(0, 7, 0)
probe.Resolution = 256
probe.Parent = workspace
```

## See also

- [Lighting › ReflectionProbe](../lighting.md#reflectionprobe)
