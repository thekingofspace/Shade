The abstract base class of part lights: [PointLight](PointLight.md), [SpotLight](SpotLight.md), [SurfaceLight](SurfaceLight.md) and [PartLight](PartLight.md).

A light shines only when its parent is a [BasePart](BasePart.md) inside [Workspace](Workspace.md); it follows the part. Studio's insert menu only adds lights to parts. The [LightManager](LightManager.md) scales every light: the final brightness is `Brightness * LightManager.Brightness`, the final range is `Range * LightManager.RangeScale`, and a light casts shadows only when both `CastShadow` and `LightManager.ShadowsEnabled` are on.

## Properties

### Enabled

Turns the light off when `false`.

### Color

Color of the light.

### Brightness

Strength of the light (0 to 100).

### Range

How far the light reaches, in studs (0 to 120).

### CastShadow

Whether the light casts shadows.

### Volumetric

Makes the light shine visible beams through [FogVolume](FogVolume.md)s. With `CastShadow` on, parts carve shafts out of the beam; without it the fog just glows. A [SurfaceLight](SurfaceLight.md) only does this while it casts shadows. Outside FogVolumes it has no effect, and `LightManager.VolumetricsEnabled` turns it off everywhere.
