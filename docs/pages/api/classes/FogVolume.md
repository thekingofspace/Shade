# FogVolume

A box of local fog: a misty valley, a smoky room, a cave. Lights with `Volumetric` on shine visible beams through it.

- **Inherits:** [BaseInstance](BaseInstance.md) › **FogVolume**
- **Creatable:** `Instance.new("FogVolume")`. Studio's Insert menu lists it under Lighting.

Only FogVolumes inside [Workspace](Workspace.md) are drawn. The box is centered on `CFrame` and `Size` studs across. When the parent is a [BasePart](BasePart.md), a [Model](Model.md) (its pivot), a [Bone](Bone.md) or an [EffectMedium](EffectMedium.md), `CFrame` is relative to it and the fog moves with it; directly in a [LayerInstance](LayerInstance.md) or under anything else `CFrame` is in world space.

Fog is drawn by raymarching each box on the screen, so its cost grows with how much of the screen the boxes cover and with `LightManager.VolumetricSteps`. The camera only pays for fog while at least one enabled FogVolume exists; `LightManager.VolumetricsEnabled = false` turns every FogVolume and every light beam off at once.

Also has everything from [BaseInstance](BaseInstance.md): the properties, methods and events of BaseInstance and the classes above it work on FogVolume too. They are listed on those pages and not repeated here. FogVolume adds no methods or events of its own.

## Light beams

Fog is lit by the ambient light and by every light whose `Volumetric` property is on: [PointLight](PointLight.md), [SpotLight](SpotLight.md), [PartLight](PartLight.md) and [SurfaceLight](SurfaceLight.md) when it casts shadows (a SurfaceLight without shadows is a rectangle light, which fog ignores). A light with `CastShadow` on carves shafts out of the fog wherever parts block it; without shadows it gives a soft glow. The sun and the moon light the fog when `LightManager.SunVolumetric` is on; their shafts need sun shadows, so they only appear with Realistic lighting.

Beams only show inside a FogVolume: a volumetric light in clear air looks like any other light. For sun shafts everywhere, set `FollowCamera` on a large FogVolume (for example 200 by 60 by 200 studs) with a low `Density`; it stays centered on the camera, so the shafts follow you around the map.

## In an OverlapBox

A FogVolume inside a [LayerInstance](LayerInstance.md) belongs to that layer, like a part: fog in the base layer is cleared wherever a cut-out region shows, and fog in a cut-out layer only fills its region. Light beams stop where the fog is cut, so a volumetric spot light shining through a cleared bubble lights the fog above and below it but not the bubble. A `FollowCamera` haze in the base layer works too: the bubble stays where its region is while the haze follows the camera.

Across a region's surface the fog fades over the layer's `EdgeWidth`, like an [EffectMedium](EffectMedium.md); `EdgeColor`, `EdgeGlow`, `EdgeFeather` and edge shaders only affect surfaces. The cut is baked into a small 3D density texture (32 to 64 texels along each axis, about one every 2 studs) on a worker thread, so:

- the fog's edge is never sharper than about one texel: roughly 2 studs in a 160-stud box, under 1 stud in a 40-stud one. Fog in a cut-out layer is only drawn across its region's bounds, so its texels follow the region's size, its edge is sharper and it costs less to draw;
- while a region or the box moves, the fog follows a frame or so behind the parts' cut;
- a box that no region reaches costs the same as fog outside an OverlapBox, and a box that is cut away entirely isn't drawn at all. Otherwise each move of a region that reaches the box, of the box itself (every camera move for `FollowCamera`), or each `Wind` step of `Noise` rebakes the texture, at most once per frame: about half a millisecond of worker time for a 32-texel box and one to two for a 64-texel one with noise, spread over the worker threads;
- partly cleared fog at a cut's edge can look brighter than the full fog, so a thin glowing shell shows around a bubble, when the fog is thick across its own box (`Density` × half the box's diagonal × (`Absorption` + `Scattering`) well above 1). The fog shader dims the light reaching each point by that point's density over the whole box, so thinner fog there receives more light; patchy `Noise` does the same. Keep that product near 1 or below: the camera-sized haze suggested above is well under it;
- the faint haze drawn along the box's faces at grazing angles ignores the cut, so the box of a cut-out layer's fog (shrunk to its region's bounds) can still show as a faint outline.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| CFrame | [CFrame](../datatypes.md#cframe) | `CFrame.identity` | Position and rotation of the box's center. Relative to the parent when the parent is a BasePart, Model, Bone or EffectMedium. |
| Position | [Vector3](../datatypes.md#vector3) | `Vector3.new(0, 0, 0)` | The position part of `CFrame`. Not saved; `CFrame` is. |
| Size | [Vector3](../datatypes.md#vector3) | `Vector3.new(32, 12, 32)` | Size of the box in studs. |
| FollowCamera | `boolean` | `false` | Centers the box on the camera every frame. `CFrame.Position` becomes an offset from the camera and the rotation is kept. |
| Enabled | `boolean` | `true` | Hides the fog when `false`. |
| Color | [Color3](../datatypes.md#color3) | `Color3.fromRGB(255, 255, 255)` | Color the fog scatters. Fog only shows this color where light reaches it. |
| Density | `number` | `0.03` | How thick the fog is per stud (0 to 10). 0 hides it. Thickness adds up across the box, so big boxes need small values: in a 30-stud room 0.01 is a light haze and 0.05 thick smoke; a camera-sized haze for sun shafts wants about 0.003 to 0.01. Light reaching the fog is dimmed as if it crossed half the box, so beams stay visible in large volumes; raise `LightIntensity` for stronger beams in thick fog. |
| Absorption | `number` | `0.3` | How much light the fog swallows at each step (0 to 10). Higher values make it darker. |
| Scattering | `number` | `0.3` | How much light the fog scatters (0 to 10). Higher values make it brighter and the beams stronger. |
| ScatteringAsymmetry | `number` | `0.5` | How much light scatters toward the camera rather than away from it (-0.95 to 0.95). High values make beams bright when you look toward their light and faint when you look away. |
| LightIntensity | `number` | `1` | Multiplies the light the fog receives (0 to 100). It is an artistic control: 1 is physical. |
| LightTint | [Color3](../datatypes.md#color3) | `Color3.fromRGB(255, 255, 255)` | Tints the light the fog receives. |
| Noise | `number` | `0` | How patchy the fog is (0 to 1). 0 is even fog; 1 breaks it into drifting clumps. The noise texture spans the whole box once, so bigger boxes have bigger clumps. |
| Wind | [Vector3](../datatypes.md#vector3) | `Vector3.new(0, 0, 0)` | How fast the noise drifts, in studs per second. Has no effect while `Noise` is 0. |

## Example

```lua
local fog = Instance.new("FogVolume")
fog.Size = Vector3.new(60, 12, 60)
fog.Position = Vector3.new(0, 6, 0)
fog.Density = 0.02
fog.Noise = 0.6
fog.Wind = Vector3.new(2, 0, 1)
fog.Parent = workspace

local lamp = workspace.Lamp.SpotLight
lamp.Volumetric = true
lamp.CastShadow = true
```

## See also

- [Lighting › FogVolume](../lighting.md#fogvolume)
