# Light

The abstract base class of part lights: [PointLight](PointLight.md), [SpotLight](SpotLight.md), [SurfaceLight](SurfaceLight.md) and [PartLight](PartLight.md).

- **Inherits:** [BaseInstance](BaseInstance.md) › **Light**
- **Inherited by:** [PartLight](PartLight.md), [PointLight](PointLight.md), [SpotLight](SpotLight.md), [SurfaceLight](SurfaceLight.md)
- **Abstract:** it can't be created. It describes what the classes that inherit it share.
- **Parent:** Studio's Insert menu offers it inside a [BasePart](BasePart.md).

A light shines only when its parent is a [BasePart](BasePart.md) inside [Workspace](Workspace.md); it follows the part. Studio's insert menu only adds lights to parts. The [LightManager](LightManager.md) scales every light: the final brightness is `Brightness * LightManager.Brightness`, the final range is `Range * LightManager.RangeScale`, and a light casts shadows only when both `CastShadow` and `LightManager.ShadowsEnabled` are on.

Also has everything from [BaseInstance](BaseInstance.md): the properties, methods and events of BaseInstance and the classes above it work on Light too. They are listed on those pages and not repeated here. Light adds no methods or events of its own.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Enabled | `boolean` | `true` | Turns the light off when `false`. |
| Color | [Color3](../datatypes.md#color3) | `Color3.fromRGB(255, 255, 255)` | Color of the light. |
| Brightness | `number` | `1` | Strength of the light (0 to 100). |
| Range | `number` | Varies by class | How far the light reaches, in studs (0 to 120). |
| CastShadow | `boolean` | `false` | Whether the light casts shadows. |
| Volumetric | `boolean` | `false` | Makes the light shine visible beams through [FogVolume](FogVolume.md)s. With `CastShadow` on, parts carve shafts out of the beam; without it the fog just glows. A [SurfaceLight](SurfaceLight.md) only does this while it casts shadows. Outside FogVolumes it has no effect, and `LightManager.VolumetricsEnabled` turns it off everywhere. |

## See also

- [Lighting › Light](../lighting.md#light)
