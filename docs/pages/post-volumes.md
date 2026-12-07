# Post-processing volumes

A [PostProcessingVolume](api/classes/PostProcessingVolume.md) gives one group of parts its own screen effects. Put one in a model with a [CelShadingEffect](api/classes/CelShadingEffect.md) and an [OutlineEffect](api/classes/OutlineEffect.md) and that model looks like a cartoon, while the rest of the scene keeps its normal look. The volume has no position and no size: the effects change exactly the pixels the target's parts draw.

## Setting one up

1. Select a [Model](api/classes/Model.md), [Folder](api/classes/Folder.md), part or [LayerInstance](api/classes/LayerInstance.md) in Workspace and insert a **PostProcessingVolume** (the Insert menu lists it under Lighting).
2. Select the volume and insert effects into it. They apply in child order.
3. Change their properties; the viewport updates as you type.

To keep the volume elsewhere, set its `Adornee` to the model instead. A volume parented straight to Workspace with no `Adornee` covers every part in Workspace.

```lua
local volume = Instance.new("PostProcessingVolume")
volume.Adornee = workspace.Hero

local cel = Instance.new("CelShadingEffect")
cel.Bands = 3
cel.Parent = volume

local outline = Instance.new("OutlineEffect")
outline.Thickness = 3
outline.Parent = volume

volume.Parent = workspace.Effects
```

## Effects

| Effect | What it does |
| --- | --- |
| [OutlineEffect](api/classes/OutlineEffect.md) | Lines around the visible silhouette and along creases. |
| [CelShadingEffect](api/classes/CelShadingEffect.md) | Flat bands of brightness, with a tint for the darker bands. |
| [PosterizeEffect](api/classes/PosterizeEffect.md) | A few levels per color channel. |
| [PixelateEffect](api/classes/PixelateEffect.md) | Large square pixels inside the parts. |
| [ColorGradeEffect](api/classes/ColorGradeEffect.md) | Exposure, contrast, saturation, white balance, hue and tint, like [PostProcessing](api/lighting.md#postprocessing). |
| [BlurEffect](api/classes/BlurEffect.md) | A soft blur inside the parts. |
| [ShaderEffect](api/classes/ShaderEffect.md) | Your own post shader. See [Post shaders](shaders.md#post-shaders). |

Every effect has `Enabled` and `Intensity` (0 to 1), which blends the effect over what came before it. Order matters: each effect works on the result of the one above it, so `PixelateEffect` then `OutlineEffect` gives sharp lines around blocky parts, and the other way round gives blocky lines.

## Which volume applies

Each part takes the effects of exactly one volume:

- The innermost volume wins. A volume on a car's wheel overrides the one on the car for the wheel's parts only.
- An enabled volume with no effects keeps its target plain, even inside an outer volume. Disabled volumes are ignored, so their parts use the outer volume.
- When two volumes target the same instance, the first one in the tree is used.
- At most 31 volumes with effects apply at a time and each uses at most 8 effects.

## Hidden parts and other objects

Effects only change pixels where the target's parts are the closest thing on screen. A part behind a wall is not affected through the wall, and an outline stops where the wall starts instead of running along the wall's edge.

The volume covers parts: Blocks, balls, cylinders, wedges, MeshParts, EditableMeshes and the parts of unions, whether they are drawn on their own, merged into a static batch or simplified by a [NaniteGroup](api/classes/NaniteGroup.md). Voxel terrain, GUI, EffectMediums, Shadable overlays and particles are never part of a volume. Transparent parts are affected where they are drawn, including what shows through them.

## Inside overlap boxes

A volume in a [LayerInstance](api/classes/LayerInstance.md) applies to that layer's parts, and only where the layer shows. Put the cartoon version of a room in a cut-out layer with a volume and sweep the region through it: the toon look appears only inside the region and the realistic base layer stays around it.

```lua
local reveal = workspace.Room.Layer2
local volume = Instance.new("PostProcessingVolume")
Instance.new("CelShadingEffect").Parent = volume
Instance.new("OutlineEffect").Parent = volume
volume.Parent = reveal
```

## How it is drawn

- A mask camera (render layer 27, `Rgba16Float`, MSAA off) follows the game camera and draws every covered part with a flat material that writes its distance, its volume's slot and its normal. Parts share one mask material per volume and overlap layer. Parts inside an overlap layer are clipped by the layer's region in the mask, exactly as they are on screen.
- After tone mapping, one full-screen pass runs per step of the longest effect stack: the first pass applies every volume's first built-in effect, the second every volume's second, and so on. Each [ShaderEffect](api/classes/ShaderEffect.md) adds its own pass at its step.
- A pixel belongs to a volume when the mask has that volume's slot and the mask distance is no farther than the scene's depth buffer, so hidden parts never count. The depth buffer is the one the camera already draws; no extra prepass is added.
- The effects run after tone mapping and Shade's glow, bloom, depth of field and screen-space reflections, and before the PostProcessing color lookup table (`ColorGradingLUT`) and FXAA. Bands, levels and grading therefore work on the colors you will see, the LUT grades the whole frame including stylized parts, and FXAA smooths the outlines.
- With no enabled volume that has an effect and a part, nothing is created: no mask camera, mask texture or pass.
- The effect passes are timed together as the `post_volumes` span when an extension adds Bevy's `RenderDiagnosticsPlugin`.

## Cost

Measured in the release player at 1920×1050 with 64 small figures (448 parts) on screen:

| Setup | Effect passes (GPU) | Whole frame |
| --- | --- | --- |
| No volume | none | baseline |
| 1 volume over all figures, cel shading + outline | 0.22 ms (2 passes) | about +0.8 ms |
| 8 volumes, cel shading + outline each | 0.22 ms (2 passes) | about +0.7 ms |
| 8 volumes, a different effect each (blur, pixelate, posterize, grade, cel, post shader) + outline | 0.28 ms (3 passes) | about +0.3 to +0.8 ms |

The mask pass drew the 448 parts in about 0.01 ms of GPU time. Most of the whole-frame difference is CPU work: copying each covered part into the mask every frame and the extra camera. The pass count depends on the longest stack, not on the number of volumes, so eight volumes cost about as much as one. Removing the volumes returns the frame time to the baseline.

The CPU part grows with the number of covered parts, so a volume on Workspace itself, which covers every part, costs the most in large scenes. Outline cost grows with `Thickness` (it searches a disc that wide around every pixel), blur and pixelate with how much of the screen the parts cover. Every effect step is one full-screen pass, so prefer few, short stacks.

## Limits

- 31 volumes with effects at once, 8 effects per volume.
- Only the game camera is affected, not ViewportFrames, SurfaceGuis' cameras or extension GameViews.
- The edge of the affected area is one pixel sharp; color effects can show a slightly jagged edge where FXAA is off.
- Post shaders run once per covered pixel and can't write outside the volume's pixels.
