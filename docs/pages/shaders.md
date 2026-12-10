# Shaders

Shaders change how surfaces and volumes look. This page is the reference. New to shaders? Start with [Shaders: first steps](shader-basics.md), which builds a first effect as a graph and as code and explains WGSL for Luau programmers. [Shader recipes](shader-recipes.md) has effects to copy, and [Shader graph nodes](shader-nodes.md) lists every graph node.

Shade has two kinds of shader file.

| File | What it is | How you edit it |
| --- | --- | --- |
| `.shad` | A JSON node graph | Studio's shader graph editor |
| `.shadcode` | WGSL code | Any text editor |

These instances use a shader through their `Shader` property:

| Instance | What the shader draws |
| --- | --- |
| [Material](api/world.md#material) | The surface of every part that uses the Material. |
| [Shadable](api/world.md#shadable) | A blended layer on top of a part or a GUI object. |
| [EffectMedium](api/world.md#effectmedium) | A volume inside a box. Code shaders only. |
| [EffectMedium2D](api/gui-objects.md#effectmedium2d) | The same volume shader drawn inside a GUI rectangle. |
| [LayerInstance](api/classes/LayerInstance.md) | The edge band of an OverlapBox cut-out (`EdgeShader`). See [Overlap edges](#overlap-edges). |
| [ShaderEffect](api/classes/ShaderEffect.md) | The pixels of a [PostProcessingVolume](post-volumes.md)'s parts, after tone mapping. Post shaders only. See [Post shaders](#post-shaders). |
| [PostProcessing](api/lighting.md#postprocessing) | Stored, but not drawn yet. |

Shaders compile on a background thread. When you save the file, everything that uses it updates within a second. Problems Shade finds itself (a missing `fn surface`, an undeclared texture, a graph with a loop) go to the Output panel as `Shader graph error: ...` warnings; mistakes in the WGSL code are reported by the graphics library in the terminal Studio runs in. See [Troubleshooting](shader-basics.md#troubleshooting).

## Code shaders

Create one with **New Code Shader** in the Assets panel. A code shader defines `fn surface`:

```wgsl
fn surface(input: ShadeInput) -> ShadeOutput {
    var out = shade_output(input);
    let pulse = 0.5 + 0.5 * sin(input.time * 2.0);
    out.emissive = vec3<f32>(0.1, 0.3, 0.8) * pulse;
    return out;
}
```

`shade_output(input)` returns the part's normal look. Change only the fields you need.

### ShadeInput

| Field | Type | Meaning |
| --- | --- | --- |
| `uv` | `vec2<f32>` | Texture coordinate. On blocks each face runs from 0 to 1; when the Material has texture maps and `Mapping` is `Tiled`, it is a box projection with one unit per 4 studs. In GUI shaders it runs from 0 to 1 across the rectangle. |
| `position` | `vec3<f32>` | World position of the pixel, in studs. In GUI shaders, the position in pixels inside the rectangle. |
| `normal` | `vec3<f32>` | World normal. |
| `view` | `vec3<f32>` | Direction from the pixel to the camera. |
| `time` | `f32` | Seconds since start. It goes back to 0 every hour. |
| `color` | `vec3<f32>` | The part's color, in linear light. On a Shadable, the Shadable's `Color`. |
| `alpha` | `f32` | 1 minus the part's transparency. |
| `roughness`, `metalness` | `f32` | From the Material. |
| `emissive` | `vec3<f32>` | From the Material. |

### ShadeOutput

| Field | Type | Meaning |
| --- | --- | --- |
| `color` | `vec3<f32>` | Base color. |
| `alpha` | `f32` | Opacity. In a code shader for a Material, add `@transparent` on its own line so values under 1 blend; without it an opaque part stays solid. Graphs blend when their Alpha input is wired or set below 1, and Shadables always blend. |
| `roughness`, `metallic` | `f32` | Surface response. |
| `emissive` | `vec3<f32>` | Glow added on top. |
| `occlusion` | `f32` | Ambient occlusion, 1 is none. |
| `lit` | `bool` | `false` skips lighting and shows `color` as is. `emissive` is ignored then. |
| `normal` | `vec3<f32>` | World normal used for lighting. Starts as `input.normal`. Change it for waves, bumps or ripples without changing the mesh. |

### Helpers

Every shader can call these:

| Function | Returns |
| --- | --- |
| `shade_noise(p: vec2<f32>)` | Smooth noise from 0 to 1, one feature per unit. |
| `shade_fbm(p: vec2<f32>, octaves: i32)` | Layered noise: `octaves` layers, each twice as fine and half as strong. From 0 to just under 1. Pass a whole number such as `4`. |
| `shade_noise3(p: vec3<f32>)` | 3D noise. |
| `shade_fbm3(p: vec3<f32>, octaves: i32)` | Layered 3D noise. |
| `shade_voronoi(p: vec2<f32>)` | Cell noise as a `vec3<f32>`: `x` is a random value per cell, `y` the distance to the cell's center, `z` the distance to its edge. |
| `shade_hash2(p: vec2<f32>)`, `shade_hash3(p: vec3<f32>)` | A random number from 0 to 1 for a position. The same position always gives the same number. |
| `shade_hash22(p: vec2<f32>)` | Two random numbers for a position, as a `vec2<f32>`. |
| `shade_flipbook(uv: vec2<f32>, columns: f32, rows: f32, frame: f32)` | The UV of one frame in a sprite sheet. |
| `shade_water_disturbance(position: vec3<f32>, time: f32)` | Foam on voxel water at a world position, from 0 to 1: wakes, splashes and [AddFoam](api/services/VoxelService.md#addfoam). Use it to put the same wakes on a water shader. Always 0 in GUI shaders. |

```wgsl
fn surface(input: ShadeInput) -> ShadeOutput {
    var out = shade_output(input);
    let foam = shade_water_disturbance(input.position, input.time);
    let bubbles = shade_fbm(input.position.xz * 1.5 + vec2<f32>(input.time * 0.2, 0.0), 3);
    out.color = mix(out.color, vec3<f32>(0.92, 0.95, 0.97), smoothstep(1.0 - foam, 1.1 - foam, bubbles));
    return out;
}
```

## Parameters

Parameters pass values from scripts to the shader. Declare a default at the top of the file, then read it with `parameter("Name")`. It is always a `vec4<f32>`.

```wgsl
@parameter("Tint") 1, 0.4, 0
@parameter("Speed") 2

fn surface(input: ShadeInput) -> ShadeOutput {
    var out = shade_output(input);
    out.emissive = parameter("Tint").rgb * (0.5 + 0.5 * sin(input.time * parameter("Speed").x));
    return out;
}
```

```lua
workspace.Lamp.Material:SetParameter("Tint", Color3.new(0, 1, 0.5))
workspace.Lamp.Material:SetParameter("Speed", 6)
```

A shader can have 16 parameters. In a graph, use the Parameter node.

### Parameter types

Each parameter has a type: `Number`, `Bool`, `Vector2`, `Vector3` or `Color3`. Studio uses it to pick the editor in the Properties panel. Name the type after the parameter's name:

```wgsl
@parameter("Glow", Color3) 1, 0.5, 0
@parameter("Enabled", Bool) 1
@parameter("Offset", Vector2) 0, 0
```

Without a type, Shade guesses from the number of default values: 1 is `Number`, 2 is `Vector2`, 3 is `Vector3`. A name containing "Color", "Colour" or "Tint" makes it `Color3`. A parameter used with `parameter("Name")` but never declared has a default of 0 and is a `Number`, or a `Color3` if its name says so.

Color parameters are used as they are, in linear light, the same as the Properties panel's color picker shows them. A part's `Color` is converted to linear light first, so `SetParameter("Tint", Color3.new(1, 0.4, 0))` looks paler than a part with that `Color`. Use `pow(parameter("Tint").rgb, vec3<f32>(2.2))` in the shader to match.

In a graph, the Parameter node has a **Type** field. **Auto** guesses the same way from its default.

## Editing in Studio

Select a Material, Shadable, EffectMedium or EffectMedium2D that has a `Shader`. The Properties panel shows a **Shader Parameters** section:

- One row per parameter, with an editor for its type. The value starts at the shader's default.
- A changed value shows its name in bold. **↺** goes back to the default.
- One row per image parameter, including slots with no default image. Click it, then click an image in the Assets panel. **×** goes back to the shader's own image. Hover the name to see the slot and its default.
- Values the instance stores but the shader no longer declares are listed at the bottom, with **×** to remove them.

The section is rebuilt when you save the shader file, so new parameters appear and removed ones move to the bottom list. It is only built for the selected instance and is dropped when you select something else.

Edits are undoable and are saved with the scene, under `shader_parameters` and `shader_textures`. `SetParameter` and `SetTexture` from scripts change the same values; run from the command bar in edit mode, they are undoable too.

## Image parameters

An image parameter is a named image slot. The shader declares it and samples it; each Material, Shadable, EffectMedium or EffectMedium2D that uses the shader picks its own image for it. The default image is optional, so a shader can introduce a slot that only instances fill in.

```wgsl
@texture("Pattern")
@texture("Detail") "textures/noise.png"

fn surface(input: ShadeInput) -> ShadeOutput {
    var out = shade_output(input);
    let pattern = texture("Pattern", input.uv);
    out.color = mix(input.color, pattern.rgb, pattern.a);
    if (has_texture("Pattern")) {
        out.color = out.color * texture("Detail", input.uv * 4.0).rgb;
    }
    return out;
}
```

- `@texture("Name")` declares a slot with no default image. Add a path to give it a default: `@texture("Name") "textures/file.png"`. Paths are relative to `assets/`; quote a path that contains spaces.
- `texture("Name", uv)` samples the slot and returns a `vec4<f32>`. Image assets repeat outside 0 to 1. It reads the full-size image (mip level 0) at exactly the `uv` you pass, so lookup tables and ramps stay sharp; a pattern tiled many times can shimmer in the distance. Graph **Texture** nodes and the Material maps below sample the image's mipmaps instead.
- A slot with no image samples opaque white, so multiplying by it leaves a color unchanged. Images load on a background thread, and the slot is white until its image is ready.
- `has_texture("Name")` is `true` while an image is bound to the slot: the instance's image, else the shader's default. Use it to skip work, or to draw something else when nothing is set.

In a graph, give the **Texture** node a **Name**. Its **Default** field is the optional default image. The node's **HasImage** output is 1 while an image is bound and 0 otherwise. Texture nodes with the same Name share one slot.

### Setting images

Every instance that uses a shader has the same three methods: [Material](api/world.md#material), [Shadable](api/world.md#shadable) (on a part, on a GUI object, or inside a BladeModifier), [EffectMedium](api/world.md#effectmedium) and [EffectMedium2D](api/gui-objects.md#effectmedium2d).

| Method | What it does |
| --- | --- |
| `SetTexture(name, image)` | Sets the slot's image. `image` is an `AssetRef` from `AssetService:GetAsset` or an [EditableImage](api/editable.md#editableimage). `nil` clears it. |
| `GetTexture(name)` | Returns the image set on this instance as an `AssetRef`, or `nil`. The shader's default is not returned. |
| `ClearTexture(name)` | Clears the instance's image, so the shader's default (or white) is used again. |

```lua
local assets = game:GetService("AssetService")
local overlay = workspace.Crate.Shadable
overlay:SetTexture("Pattern", assets:GetAsset("textures/stripes.png"))
print(overlay:GetTexture("Pattern").Path)
overlay:ClearTexture("Pattern")
```

`SetTexture` only accepts images (`png`, `jpg`, `jpeg`, `webp`, `bmp`, `tga`, `gif`, `hdr`, `exr`). A plain path string is an error, the same as for asset properties. The name doesn't have to be declared by the current shader: the value is kept, and is used once the shader declares that name.

An EditableImage gives a slot pixels drawn by a script. The slot shows the image while it exists and follows its edits:

```lua
local canvas = Instance.new("EditableImage")
canvas:DrawCircle(Vector2.new(128, 128), 96, Color3.new(1, 0.8, 0.2), 0)
workspace.Crate.Shadable:SetTexture("Pattern", canvas)
```

Images set from scripts, in the Properties panel or by undo are the same values. They are saved with the scene under `shader_textures`, copied by `Clone`, and kept in exported models. An EditableImage only lives while the game runs, so a saved reference to one samples white after loading.

### Limits

A shader can use up to 4 image slots. Named slots and numbered slots (`@texture(0)` to `@texture(3)`) share them, and so do graph Texture nodes (one slot per Name, or per Path for unnamed nodes). A fifth image fails to compile with an error that names it, for example `@texture("Glow") would be texture 5, but a shader can use at most 4 textures`. Each instance stores up to 64 image names.

The older form `@texture(0) "path"` puts an image in a fixed slot. You sample it with `textureSample(shad_texture_0, shad_sampler_0, uv)`. Numbered slots can't be set from scripts.

## Material maps

A [Material](api/classes/Material.md) with a `Shader` passes its own surface to the shader. `input.color`, `input.alpha`, `input.roughness`, `input.metalness`, `input.emissive` and `input.normal` (the graph's `PartColor`, `Surface` and `WorldNormal` nodes and the `SurfaceOutput` defaults) already include its `ColorMap`, `NormalMap`, `RoughnessMap`/`MetalnessMap`, `EmissiveMap` and `OcclusionMap`, sampled the way the Material says: its `Repeat`, the part's random offset and rotation, `Pattern = Organic`, and the mesh's UVs when `Mapping` is `Mesh` or three part-space projections when it is `Triplanar` (no seams on balls, cylinders and wedge slopes). The maps are mipmapped and filtered like the Material without a shader. A shader that just returns `shade_output(input)` therefore looks like the Material without a shader, and one that only animates `out.emissive` keeps the Material's textures.

The maps use the image slots the shader leaves free, in the order colour, normal, roughness/metalness, emissive, occlusion. A shader that declares all 4 slots gets no maps; one that declares 2 gets the colour and normal maps. A [Texture](api/classes/Texture.md) on the part replaces the Material's maps here too. Shadables, blades, mediums and GUI shaders have no Material maps.

Code shaders can also sample a map by name without declaring it:

```wgsl
fn surface(input: ShadeInput) -> ShadeOutput {
    var out = shade_output(input);
    if (has_texture("EmissiveMap")) {
        let glow = texture("EmissiveMap", input.uv).rgb;
        out.emissive = glow * (2.0 + sin(input.time * 3.0));
    }
    return out;
}
```

- The names are `ColorMap`, `NormalMap`, `RoughnessMap`, `MetalnessMap`, `EmissiveMap` and `OcclusionMap`. `RoughnessMap` and `MetalnessMap` return the value in every channel.
- The Material's `Repeat`, the part's placement and `Pattern` are applied to the `uv` you pass. With `Mapping = Triplanar` the three projections take the place of the mesh UV: `texture("ColorMap", input.uv)` returns the blended projections, and an offset from `input.uv` (such as `input.uv + vec2<f32>(input.time, 0.0)`) shifts all of them; a scaled `uv` isn't meaningful there. A `NormalMap` sampled this way returns the projections' texels blended by weight (the alpha channel works as a mask), while `input.normal` gets properly blended triplanar normals. A map that isn't set (or has no free slot) samples white and `has_texture` is `false`.
- Mipmap levels for these samples come from how fast `input.uv` changes on screen, so a `uv` that is a scaled copy of `input.uv` picks a slightly too sharp or too soft level.
- Declaring the name yourself (`@texture("ColorMap")`) makes it an ordinary image slot instead. Such a slot, and any slot whose name matches a map, uses the image set with `SetTexture` first, then the Material's map of that name, then the shader's default path.
- In a graph, the **MaterialMaps** node samples them all at its **UV** input.

### Sharing between parts

Parts whose Materials have the same shader, parameters, images, maps, `Repeat`, `Mapping` and `Pattern` share one GPU material, so they are drawn as instances like plain parts. What differs per part — its colour (with the Material's `Color` and a Texture's colour), its transparency, its map placement and its glow — is passed per part and reaches the shader as `input.color`, `input.alpha` and the map coordinates, so nothing changes in shader code. Opaque and see-through parts use separate materials. [Shadable](api/classes/Shadable.md) overlays share the same way: Shadables with the same shader, parameters and images share a material and keep their own `Color` and `Transparency`.

## Overlap edges

A [LayerInstance](api/classes/LayerInstance.md)'s `EdgeShader` runs for every pixel inside the edge band of an OverlapBox cut-out, on both layers. It is an ordinary `fn surface` shader, except that `out.alpha` decides who owns the pixel (above 0.5 the cut-out, otherwise the base) instead of blending.

- In code, `edge_info()` returns an `EdgeInfo` with `distance` (0 to 1 across the band, 0 inside the region), `signed` (studs to the region's surface, negative inside), `inside`, `cut_out` (1 when drawing the cut-out layer), `claim` (the plain cut), `center`, `size`, `shape` (0 Box, 1 Sphere, 2 Cylinder), `local` (region space, -0.5 to 0.5 inside), `color` and `glow` (the layer's `EdgeColor` and `EdgeGlow`).
- In a graph, the **EdgeBand** node outputs Distance, Signed, Inside, CutOut and Claim, and the **EdgeRegion** node Center, Size, Shape, Local, Color and Glow.
- Outside an edge shader every field is 0.
- Edge shaders use parameter defaults and no image textures, and `alpha` must depend only on the position, time and `edge_info()`.

See [Overlap boxes](overlap-boxes.md#edge-shaders) for a dissolve and a glowing rim.

## Post shaders

A [ShaderEffect](api/classes/ShaderEffect.md) inside a [PostProcessingVolume](post-volumes.md) runs a post shader on every visible pixel of the volume's parts. **New Post Shader** in the Assets panel creates one. A code post shader defines `fn post`, which gets the pixel and returns its new color; the alpha of the result blends it over the old color (1 replaces it, 0 keeps it), and the effect's `Intensity` scales that blend.

```wgsl
@parameter("Tint", Color3) 0.35, 0.9, 1
@parameter("LineSpacing") 4

fn post(input: PostInput) -> vec4<f32> {
    let grey = dot(input.color.rgb, vec3<f32>(0.2126, 0.7152, 0.0722));
    let lines = 0.7 + 0.3 * step(0.5, fract(input.pixel.y / max(parameter("LineSpacing").x, 1.0) + input.time * 0.5));
    let inside = volume_mask_at(vec2<f32>(2.0, 0.0)) * volume_mask_at(vec2<f32>(-2.0, 0.0)) * volume_mask_at(vec2<f32>(0.0, 2.0)) * volume_mask_at(vec2<f32>(0.0, -2.0));
    let rim = 1.0 - inside;
    let color = parameter("Tint").rgb * (grey * 1.6 * lines + rim * 0.8);
    return vec4<f32>(color, 1.0);
}
```

This is the template: a scan-lined hologram with a bright rim where the parts' silhouette is within 2 pixels.

Post shaders run after tone mapping, so colors are the displayed ones: 0 to 1, in linear light. A file can also define `fn surface` or `fn medium`; Materials, Shadables and EffectMediums use those and ShaderEffects use `post`.

### PostInput

| Field | Type | Meaning |
| --- | --- | --- |
| `uv` | `vec2<f32>` | Position on screen, 0 to 1 across the view from the top left. |
| `pixel` | `vec2<f32>` | Position in pixels from the view's top left corner (pixel centers). |
| `pixel_size` | `vec2<f32>` | The size of one pixel in `uv` units. |
| `resolution` | `vec2<f32>` | The view's size in pixels. |
| `time` | `f32` | Seconds since start. |
| `color` | `vec4<f32>` | The scene color at this pixel, after the effects above this one. |
| `depth` | `f32` | Distance from the camera to the surface, in studs. |
| `normal` | `vec3<f32>` | World normal of the volume's part at this pixel. |
| `position` | `vec3<f32>` | World position of the surface. |
| `view` | `vec3<f32>` | Direction from the surface to the camera. |

### Functions

| Function | Returns |
| --- | --- |
| `scene_color(uv)` | The scene color at a screen `uv`, filtered. |
| `scene_color_at(offset)` | The scene color `offset` pixels away from this pixel. |
| `scene_depth(uv)`, `scene_depth_at(offset)` | Distance in studs there. The sky is 1000000000. |
| `scene_normal(uv)`, `scene_normal_at(offset)` | World normal there when it is one of this volume's visible pixels, otherwise zero. |
| `volume_mask(uv)`, `volume_mask_at(offset)` | 1 where this volume's parts are the visible surface, otherwise 0. |

Parameters (`parameter("Name")`, set with `SetParameter` on the ShaderEffect), image parameters (`texture("Name", uv)`, `has_texture`) and the helper functions work as in surface shaders. `shade_water_disturbance` always returns 0 and the Material maps are not available.

### Post graphs

A shader graph is a post shader when it ends in a **PostOutput** node instead of SurfaceOutput: `Color` is the new color (unconnected, the scene color) and `Alpha` blends it in. The **Post** category has the nodes that only work there:

| Node | Outputs |
| --- | --- |
| **SceneColor** | `Color`, `RGB`: the scene at `UV` (this pixel when unconnected) moved by `Offset` pixels. |
| **SceneDepth** | `Depth`: distance in studs at this pixel moved by `Offset` pixels. |
| **SceneNormal** | `Normal`: the volume's world normal there, zero elsewhere. |
| **VolumeMask** | `Mask`: 1 where the volume's parts show there, 0 elsewhere. |
| **ScreenPosition** | `UV` from 0 to 1 and `Pixel` in pixels. |
| **PixelSize** | `Texel`, the size of a pixel in UV units, and `Resolution` in pixels. |

In a post graph the **UV** node is the screen UV, **WorldPosition**, **WorldNormal** and **ViewDirection** describe the surface under the pixel, and **PartColor** is the scene color. Using a Post node in a surface graph is a compile error.

## Effect mediums

An [EffectMedium](api/world.md#effectmedium) fills a box with a volume, like smoke or fire. Its shader defines `fn medium`. **New Medium Shader** in the Assets panel creates one. An [EffectMedium2D](api/gui-objects.md#effectmedium2d) runs the same shader inside a GUI rectangle.

```wgsl
@parameter("Speed") 0.6
@parameter("Scale") 0.8
fn medium(input: MediumInput) -> MediumSample {
    var sample = shade_medium(input);
    let edge = 1.0 - smoothstep(0.25, 0.5, length(input.uvw - vec3<f32>(0.5)));
    sample.density = 0.0;
    if (edge > 0.0) {
        let drift = vec3<f32>(0.0, input.time * parameter("Speed").x, 0.0);
        let warp = shade_fbm3(input.position * parameter("Scale").x * 0.5 + drift * 0.3, 3);
        let noise = shade_fbm3(input.position * parameter("Scale").x - drift + vec3<f32>(warp * 2.0), 5);
        let puff = smoothstep(0.48, 0.68, noise) * edge;
        sample.density = puff * 3.0;
        sample.color = input.color * mix(0.45, 1.0, clamp(input.uvw.y + noise * 0.5, 0.0, 1.0));
    }
    return sample;
}
```

The engine walks each pixel's ray through the box in `Steps` samples and calls `medium` at each one.

### MediumInput

| Field | Type | Meaning |
| --- | --- | --- |
| `position` | `vec3<f32>` | Position in studs, relative to the box center, in the box's rotation. |
| `uvw` | `vec3<f32>` | Position in the box from 0 to 1 on each axis. |
| `world` | `vec3<f32>` | World position. |
| `direction` | `vec3<f32>` | World direction of the ray. |
| `size` | `vec3<f32>` | Size of the box in studs. |
| `time` | `f32` | Seconds since start. |
| `color` | `vec3<f32>` | The EffectMedium's `Color`. |
| `alpha` | `f32` | 1 minus its `Transparency`. |

### MediumSample

| Field | Type | Meaning |
| --- | --- | --- |
| `color` | `vec3<f32>` | Color of the medium at this point. |
| `density` | `f32` | How much it blocks. 0 is empty. Multiplied by the `Density` property. |
| `emissive` | `vec3<f32>` | Light it gives off, even where density is 0. |

`shade_medium(input)` returns `color = input.color`, `density = 1` and no emissive.

### Example: a flipbook fire

A medium can sample a sprite sheet. This shader shows one frame of a 4 by 4 sheet, facing the camera's side of the box:

```wgsl
@texture("Flipbook") "textures/fire_sheet.png"
@parameter("Frame") 0

fn medium(input: MediumInput) -> MediumSample {
    var sample = shade_medium(input);
    let uv = shade_flipbook(vec2<f32>(input.uvw.x, 1.0 - input.uvw.y), 4.0, 4.0, parameter("Frame").x);
    let image = texture("Flipbook", uv);
    let center = 1.0 - smoothstep(0.0, 0.5, abs(input.uvw.z - 0.5));
    sample.color = image.rgb * input.color;
    sample.density = image.a * center * 4.0;
    sample.emissive = image.rgb * image.a * center * 3.0;
    return sample;
}
```

```lua
local fire = workspace.Campfire.Flames
game:GetService("RunService").Heartbeat:BindAction("flipbook", function()
    fire:SetParameter("Frame", math.floor(os.clock() * 24) % 16)
end)
```

Swap the sheet with `fire:SetTexture("Flipbook", ...)` to reuse the same shader for other effects. Several EffectMediums with one shader and different textures and parameters make a simple VFX emitter.

### Tips

- Keep `Steps` low (24 to 64) for large boxes. Each step runs your shader once per pixel.
- Fade `density` to 0 near the box edges, or the box shape shows.
- Compute the shape mask first and only run the noise where it is above 0, like `edge` in the example above. The shader runs once per step per pixel, so skipping the noise in the empty corners of the box can cut the cost by half or more (the template went from 8.5 to 3.2 ms filling a 1080p view) without changing the picture.
- A file can define both `fn surface` and `fn medium`. Materials and Shadables use `surface`; EffectMediums use `medium`.
