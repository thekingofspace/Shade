# LightManager

Global settings for every part light and for the ambient light, and the master switches for every expensive lighting and effect feature.

- **Inherits:** [BaseInstance](BaseInstance.md) › **LightManager**
- **Creatable:** `Instance.new("LightManager")`. Studio's Insert menu lists it under Lighting.
- **Parent:** Studio's Insert menu offers it inside a [LightingService](LightingService.md).

Put it inside [LightingService](LightingService.md).

The first LightManager in LightingService is used. Without one, the defaults below apply.

Every `...Enabled` switch turns a feature off everywhere at once without touching the instances that use it, and frees what the feature keeps on the GPU; switching it back on brings everything back. Use them for a graphics settings menu or to find what makes a scene slow. The [Performance](../../performance.md) guide lists what each one costs. [RunService](RunService.md)`.GraphicsQuality` can lower them further on a player's machine without changing these values.

Also has everything from [BaseInstance](BaseInstance.md): the properties, methods and events of BaseInstance and the classes above it work on LightManager too. They are listed on those pages and not repeated here. LightManager adds no methods or events of its own.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Enabled | `boolean` | `true` | When `false`, no part light shines and no [PartLight](PartLight.md) glows. |
| Brightness | `number` | `1` | Multiplies the `Brightness` of every light (0 to 10). |
| RangeScale | `number` | `1` | Multiplies the `Range` of every light (0 to 10). |
| ShadowsEnabled | `boolean` | `true` | When `false`, no part light casts shadows. |
| ShadowDrawDistance | `number` | `150` | How far from the camera, in studs, the sun and moon cast shadows (10 to 20000, default 150). Past it, nothing gets a sun shadow. Raise it for games whose camera sits far away, such as top-down or strategy views, where everything on screen can be hundreds of studs from the camera. [More](#shadowdrawdistance) |
| AmbientColor | [Color3](../datatypes.md#color3) | `Color3.fromRGB(255, 255, 255)` | Multiplies the ambient light color. |
| AmbientBrightness | `number` | `1` | Multiplies the ambient light brightness (0 to 10). |
| VolumetricsEnabled | `boolean` | `true` | Master switch for volumetric lighting. When `false`, no [FogVolume](FogVolume.md) is drawn and no light shines beams, which removes their cost entirely. |
| VolumetricSteps | `number` | `64` | Raymarching steps through each FogVolume (4 to 256). More steps make beams and fog edges smoother and cost more GPU time per covered pixel. The default is 64; 24 to 32 is a good low setting. |
| SunVolumetric | `boolean` | `false` | Lets the sun (and the moon at night) light FogVolumes and cast shafts through them. Shafts follow the sun's shadows, so they need Realistic lighting. Beams only appear inside FogVolumes; use a FogVolume with `FollowCamera` for shafts everywhere. |
| ReflectionProbesEnabled | `boolean` | `true` | Master switch for [ReflectionProbe](ReflectionProbe.md)s. When `false`, every probe is turned off and its textures and capture cameras are freed. |
| SkyLightingEnabled | `boolean` | `true` | Master switch for [SkyImage](SkyImage.md) `UseForLighting`. When `false`, sky images still show but no longer light the scene, and their lighting maps are freed. |
| VolumetricCloudsEnabled | `boolean` | `true` | Master switch for [VolumetricClouds](VolumetricClouds.md). When `false`, no clouds are drawn and their noise textures are freed after a few seconds. |
| GlowEnabled | `boolean` | `true` | Master switch for [Material](Material.md) `Glow` and OverlapBox `EdgeGlow`. When `false`, glowing parts keep their emissive color but lose the halo, and the glow passes stop. |
| LensFlaresEnabled | `boolean` | `true` | Master switch for [LensFlare](LensFlare.md)s. When `false`, no flare is drawn and the occlusion raycasts stop. |
| LightTexturesEnabled | `boolean` | `true` | Master switch for [LightTexture](LightTexture.md)s. While it is `false`, lights shine without their texture. |
| PostVolumesEnabled | `boolean` | `true` | Master switch for [PostProcessingVolume](PostProcessingVolume.md)s. When `false`, no volume effect runs and the mask camera and its texture are freed. |
| TrailsEnabled | `boolean` | `true` | Master switch for [Trail](Trail.md)s. When `false`, no trail is drawn or updated and their meshes are freed; trails start fresh when it is turned back on. |
| EffectMediumsEnabled | `boolean` | `true` | Master switch for [EffectMedium](EffectMedium.md)s. When `false`, none is drawn and their materials are freed. A medium filling much of the screen is one of the most expensive effects (several milliseconds of GPU time at 1080p), so this is worth offering in a graphics menu when a game uses big ones. |
| TransmissionEnabled | `boolean` | `true` | Master switch for Material `Transmission`. When `false`, glass is drawn as an ordinary opaque surface and the extra scene copies used for refraction stop. |
| OrganicPatternsEnabled | `boolean` | `true` | When `false`, Materials with `Pattern = Organic` draw their maps with `Regular` tiling. |
| TriplanarMappingEnabled | `boolean` | `true` | When `false`, Materials with `Mapping = Triplanar` use `Tiled` mapping (box-projected, one sample per map) instead. |

### ShadowDrawDistance

How far from the camera, in studs, the sun and moon cast shadows (10 to 20000, default 150). Past it, nothing gets a sun shadow. Raise it for games whose camera sits far away, such as top-down or strategy views, where everything on screen can be hundreds of studs from the camera.

The shadow map is spread over the whole distance, so a larger value gives softer, blockier shadows close up. Use the smallest distance that covers what your camera sees. Sun shadows are drawn with `Realistic` lighting.

```lua
local manager = game:GetService("LightingService").LightManager
manager.ShadowDrawDistance = 800
```

## In Studio

`VolumetricSteps` and `SunVolumetric` are hidden in the Properties panel while `VolumetricsEnabled` is off.

## Example

```lua
local manager = game:GetService("LightingService").LightManager
manager.Brightness = 0.5
manager.ShadowsEnabled = false
manager.VolumetricCloudsEnabled = false
```

## See also

- [Lighting › LightManager](../lighting.md#lightmanager)
