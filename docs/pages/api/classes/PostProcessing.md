# PostProcessing

Color grading and lens effects for the whole screen.

- **Inherits:** [BaseInstance](BaseInstance.md) › **PostProcessing**
- **Creatable:** `Instance.new("PostProcessing")`. Studio's Insert menu lists it under Lighting.
- **Parent:** Studio's Insert menu offers it inside a [LightingService](LightingService.md).

Put it inside [LightingService](LightingService.md).

The first enabled PostProcessing in LightingService is used. Without one, the defaults below apply, except that bloom is 0.08 with Realistic lighting and off with Soft. Either way, the engine lowers saturation and raises contrast a little at night.

Also has everything from [BaseInstance](BaseInstance.md): the properties, methods and events of BaseInstance and the classes above it work on PostProcessing too. They are listed on those pages and not repeated here. PostProcessing adds no methods or events of its own.

## Properties

| Name | Type | Default | Description |
| --- | --- | --- | --- |
| Enabled | `boolean` | `true` | A disabled PostProcessing is skipped. |
| Exposure | `number` | `0` | Exposure offset in stops (-8 to 8). |
| Brightness | `number` | `0` | Brightens or darkens the image (-1 to 1). |
| Contrast | `number` | `0` | Raises or lowers contrast (-1 to 1). |
| Saturation | `number` | `0` | Raises or lowers saturation; -1 is grayscale (-1 to 1). |
| Temperature | `number` | `0` | Shifts the white balance warmer or cooler (-1 to 1). |
| Tint | `number` | `0` | Shifts the white balance along the green and magenta axis (-1 to 1). |
| Hue | `number` | `0` | Rotates all hues, in degrees (-180 to 180). |
| TintColor | [Color3](../datatypes.md#color3) | `Color3.fromRGB(255, 255, 255)` | Multiplies the final image. White changes nothing. |
| BloomIntensity | `number` | `0.12` | Strength of the glow around bright areas (0 to 1). 0 turns bloom off. |
| BloomThreshold | `number` | `0` | Brightness above which areas start to bloom (0 to 10). |
| Vignette | `number` | `0` | Darkening of the screen edges (0 to 1). |
| VignetteColor | [Color3](../datatypes.md#color3) | `Color3.fromRGB(0, 0, 0)` | Color of the vignette. |
| ChromaticAberration | `number` | `0` | Color fringing toward the screen edges (0 to 1). |
| Shader | [AssetRef](../datatypes.md#assetref)`?` (Shader) | `nil` | A shader asset. It is stored and saved, but the current renderer does not apply it. |
| Tonemapper | [Enum.Tonemapper](../enums.md#tonemapper) | `Enum.Tonemapper.Automatic` | The curve that maps the bright, high-dynamic-range image to the screen. `Automatic`, the default, uses `TonyMcMapface` with Realistic lighting and `ReinhardLuminance` with Soft lighting. The others are `None` (no curve; bright areas clip to white), `Reinhard`, `ReinhardLuminance`, `AcesFitted`, `AgX`, `SomewhatBoringDisplayTransform`, `TonyMcMapface`, `BlenderFilmic` and `KhronosPbrNeutral`. |
| ColorGradingLUT | [AssetRef](../datatypes.md#assetref)`?` (Any) | `nil` | A color lookup table applied after tone mapping, as a last grading step. Two formats work: [More](#colorgradinglut) |
| LUTIntensity | `number` | `1` | How much of the LUT to apply (0 to 1). 0 turns the pass off. |
| DepthOfField | `boolean` | `false` | Blurs what is nearer or farther than `FocusDistance`, like a camera lens. It reads the existing depth buffer, so it adds no prepass, and works with every anti-aliasing mode. It costs two full-screen blur passes. |
| FocusDistance | `number` | `30` | Distance in studs that is sharp (0.1 to 10000). |
| Aperture | `number` | `2.8` | Works like a lens f-number (0.5 to 64): lower numbers blur more. The blur is about 50 times that of a real lens with the same field of view (a real wide-angle lens keeps nearly everything sharp), so it shows at game fields of view: with `FocusDistance` 10 and the default 2.8, a part 20 studs away blurs about 10 pixels at 1080p and the far background about 20, while f/8 blurs about a third as much. The blur also grows with the camera's zoom (a narrower field of view). |
| DepthOfFieldMode | [Enum.DepthOfFieldMode](../enums.md#depthoffieldmode) | `Enum.DepthOfFieldMode.Gaussian` | `Gaussian`, the default, is a cheap soft blur. `Bokeh` draws bright out-of-focus points as hexagonal discs, like a real lens, and costs more. |
| MaxBlur | `number` | `48` | The largest blur, in pixels across (1 to 128). It caps the cost of very blurry areas; the sky counts as 2000 studs away. |
| MotionBlur | `boolean` | `false` | Blurs moving objects and the whole image while the camera turns. It turns on a motion vector prepass, which costs an extra geometry pass; the prepass is removed again when motion blur is turned off (unless TAA still needs it). |
| ShutterAngle | `number` | `180` | How long the virtual shutter stays open, in degrees of a frame (0 to 360). 180 is the film look; 360 blurs across the whole frame. |
| MotionBlurSamples | `number` | `4` | Samples along each motion (1 to 32). More is smoother and slower. |
| ScreenSpaceReflections | `boolean` | `false` | Adds reflections traced through the image on screen to smooth surfaces (perceptual roughness below about 0.55). They are sharper than [ReflectionProbe](ReflectionProbe.md) reflections and follow moving objects, but can only show what is on screen, so they fade near the screen edges and behind objects. [More](#screenspacereflections) |
| ReflectionQuality | [Enum.ReflectionQuality](../enums.md#reflectionquality) | `Enum.ReflectionQuality.Medium` | How carefully reflections are traced: `Low` (6 steps), `Medium` (12, the default) or `High` (32). |

### ColorGradingLUT

A color lookup table applied after tone mapping, as a last grading step. Two formats work:

- a PNG strip N*N pixels wide and N tall (16, 32 or 64 slices are common, for example 256x16 or 1024x32): each N by N square is one blue level, red grows to the right and green grows downward, as in Unreal's and most editors' neutral LUT strips;
- an Adobe/Resolve `.cube` file with a `LUT_3D_SIZE` (2 to 128) and optional `DOMAIN_MIN`/`DOMAIN_MAX`.

Grade a screenshot in any image editor, apply the same edits to a neutral strip, and use the result. The table maps sRGB colors to sRGB colors. The file loads on a worker thread; the pass only runs while a LUT is set. A file that can't be read is reported in the Output and ignored.

### ScreenSpaceReflections

Adds reflections traced through the image on screen to smooth surfaces (perceptual roughness below about 0.55). They are sharper than [ReflectionProbe](ReflectionProbe.md) reflections and follow moving objects, but can only show what is on screen, so they fade near the screen edges and behind objects.

Screen-space reflections need deferred rendering. While this is on, every opaque part switches from forward to deferred rendering (transparent and transmissive parts stay forward), the camera gets a depth and deferred prepass, and every other camera that draws parts (ViewportFrames, reflection probe captures) gets them too so parts don't vanish there. Deferred rendering can't use MSAA, so the `MSAA` anti-aliasing mode, and `Automatic` with Soft lighting, switch to FXAA while it is on. Turning it off switches everything back.

Bevy's reflection tracing assumes the camera fills its window, so the reflections only appear in the player and in compiled games. Studio draws the game camera into a viewport inside its window, where the traced rays miss and surfaces fall back to their usual sky or [ReflectionProbe](ReflectionProbe.md) reflections.

## Example

```lua
local post = Instance.new("PostProcessing")
post.Saturation = -0.3
post.Vignette = 0.4
post.Parent = game:GetService("LightingService")
```

## See also

- [Lighting › PostProcessing](../lighting.md#postprocessing)
