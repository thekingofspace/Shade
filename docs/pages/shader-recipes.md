# Shader recipes

Effects to copy into a `.shadcode` file and adjust. Each one says what it does, which instance it goes on, and, where it fits, the same thing as a chain of graph nodes. New to shaders? Read [Shaders: first steps](shader-basics.md) first; it shows how to create the file and hook it up. Every field and function used here is in the [Shaders reference](shaders.md), and every node in [Shader graph nodes](shader-nodes.md).

All the tunable numbers are [parameters](shader-basics.md#drive-it-from-a-script), so you can change them in the Properties panel's **Shader Parameters** section or from a script with `SetParameter`, without editing the file.

| Recipe | Goes on |
| --- | --- |
| [Pulsing glow](#pulsing-glow) | Material |
| [Scrolling texture](#scrolling-texture) | Material |
| [Rim glow](#rim-glow) | Material or Shadable |
| [Hologram](#hologram) | Shadable |
| [Dissolve with a burning edge](#dissolve-with-a-burning-edge) | Material |
| [Color by height](#color-by-height) | Material |
| [World-space grid](#world-space-grid) | Material |
| [Water ripples](#water-ripples) | Material |
| [Flickering neon](#flickering-neon) | Material |
| [Flowing lava](#flowing-lava) | Material |
| [Toon bands](#toon-bands) | Material |
| [Swapping images](#swapping-images) | Material |
| [Damage flash on a Shadable](#damage-flash-on-a-shadable) | Shadable |
| [Rising smoke](#rising-smoke) | EffectMedium |
| [Outline and tint after the fact](#outline-and-tint-after-the-fact) | ShaderEffect |

![A row of parts on a glowing grid floor: a dark blue ball with a light blue rim, a see-through cyan hologram block with scan lines, a crate half burned away with glowing edges, an orange ball in flat toon bands and a pink neon tube with a halo](images/shader-recipes.jpg)

From left to right: rim glow, hologram, dissolve, toon bands and flickering neon, on a floor with the world-space grid.

## Pulsing glow

The surface breathes light in and out.

```wgsl
@parameter("GlowColor", Color3) 1, 0.35, 0.05
@parameter("Speed") 2

fn surface(input: ShadeInput) -> ShadeOutput {
    var out = shade_output(input);
    let pulse = 0.5 + 0.5 * sin(input.time * parameter("Speed").x);
    out.emissive = out.emissive + parameter("GlowColor").rgb * pulse;
    return out;
}
```

Adding to `out.emissive` keeps any glow the Material already has.

In a graph: **Time** (Time) → **Multiply** (B = speed) → **Sine** → **Remap** (InMin -1) → **Multiply** with a **Color** → SurfaceOutput **Emissive**.

## Scrolling texture

An image slides across the surface: conveyor belts, waterfalls, scrolling screens.

```wgsl
@texture("Pattern")
@parameter("Speed", Vector2) 0, 0.5
@parameter("Tiling", Vector2) 1, 1

fn surface(input: ShadeInput) -> ShadeOutput {
    var out = shade_output(input);
    let uv = input.uv * parameter("Tiling").xy + parameter("Speed").xy * input.time;
    out.color = out.color * texture("Pattern", uv).rgb;
    return out;
}
```

Select the Material, click **Pattern** in **Shader Parameters**, then click an image in the Assets panel. Images repeat outside 0 to 1, so the UV can grow forever. Each face of a block runs 0 to 1 in UV, so the image stretches with the part; raise `Tiling` on long parts. If the Material has its own texture maps, `input.uv` is a box projection with one unit per 4 studs instead.

In a graph: **TilingOffset** (Tiling) → **ScrollUV** UV (Speed) → **Texture** UV (Name `Pattern`); the Texture's **RGB** → **Multiply** with **PartColor** Color → SurfaceOutput **BaseColor**. TilingOffset's UV input is auto, so it starts from the mesh UV.

## Rim glow

Edges that face away from the camera light up, like a force field or a magic outline.

```wgsl
@parameter("RimColor", Color3) 0.3, 0.7, 1
@parameter("Power") 3
@parameter("Strength") 1.5

fn surface(input: ShadeInput) -> ShadeOutput {
    var out = shade_output(input);
    let facing = clamp(dot(input.normal, input.view), 0.0, 1.0);
    let rim = pow(1.0 - facing, parameter("Power").x);
    out.emissive = out.emissive + parameter("RimColor").rgb * rim * parameter("Strength").x;
    return out;
}
```

`dot(input.normal, input.view)` is 1 where the surface looks straight at the camera and 0 at the silhouette. A higher `Power` makes the rim thinner. On a Shadable, use `out.alpha = rim;` instead to draw only the rim over the part.

In a graph: **Fresnel** (Power) → **Multiply** with a **Color** → SurfaceOutput **Emissive**.

## Hologram

Glowing scan lines that crawl up a part, brighter at its edges, with a slight flicker.

```wgsl
@parameter("Tint", Color3) 0.2, 0.9, 1
@parameter("LineSpacing") 0.25
@parameter("Speed") 0.5

fn surface(input: ShadeInput) -> ShadeOutput {
    var out = shade_output(input);
    let facing = clamp(dot(input.normal, input.view), 0.0, 1.0);
    let rim = pow(1.0 - facing, 2.0);
    let lines = step(0.5, fract(input.position.y / parameter("LineSpacing").x - input.time * parameter("Speed").x));
    let flicker = 0.9 + 0.1 * sin(input.time * 40.0);
    out.color = parameter("Tint").rgb * (0.6 + 1.4 * rim) * flicker;
    out.alpha = input.alpha * clamp(0.15 + 0.35 * lines + rim, 0.0, 1.0);
    out.lit = false;
    return out;
}
```

Select a part, insert a **Shadable** into it (the Insert menu only offers Shadable while a part or GUI object is selected) and set its `Shader`. The Shadable draws over the part, so the part still shows underneath. For a part that is only a hologram, set the part's `Transparency` to 0.95: at exactly 1 the part and its Shadables are not drawn at all. The lines are in world space (`input.position.y`), so they stay level however the part turns.

`out.lit = false` shows `out.color` as is, without lighting, so the hologram looks the same in light and shadow, and color values above 1 make it extra bright. Shadables always blend, so `out.alpha` works without `@transparent`.

## Dissolve with a burning edge

The part burns away in noisy holes with a glowing rim. Drive `Amount` from 0 (whole) to 1 (gone).

```wgsl
@transparent
@parameter("Amount") 0
@parameter("EdgeColor", Color3) 1, 0.45, 0.1
@parameter("EdgeWidth") 0.06
@parameter("Scale") 0.8

fn surface(input: ShadeInput) -> ShadeOutput {
    var out = shade_output(input);
    let noise = shade_fbm3(input.position * parameter("Scale").x, 4);
    let cut = parameter("Amount").x * 0.95;
    let burn = 1.0 - smoothstep(cut, cut + parameter("EdgeWidth").x, noise);
    out.alpha = input.alpha * step(cut, noise);
    out.emissive = out.emissive + parameter("EdgeColor").rgb * burn * 4.0;
    return out;
}
```

`@transparent` is what lets `out.alpha` cut holes. The noise is in world space, so neighboring parts dissolve as one. The shadow stays whole, because shadows are drawn from the part's shape, not by your shader.

```lua
local crate = workspace.Crate
local material = crate.Material

for step = 0, 60 do
	material:SetParameter("Amount", step / 60)
	task.wait(1 / 30)
end
crate:Destroy()
```

In a graph: **Noise** → **Step** In, with the Value of a **Parameter** named `Amount` wired into Edge → SurfaceOutput **Alpha**. Wiring Alpha makes a graph transparent by itself.

## Color by height

Grass green low down, snow white up high, with a smooth blend between.

```wgsl
@parameter("Low") 0
@parameter("High") 40
@parameter("LowColor", Color3) 0.15, 0.35, 0.1
@parameter("HighColor", Color3) 0.95, 0.95, 1

fn surface(input: ShadeInput) -> ShadeOutput {
    var out = shade_output(input);
    let t = smoothstep(parameter("Low").x, parameter("High").x, input.position.y);
    out.color = mix(parameter("LowColor").rgb, parameter("HighColor").rgb, t);
    return out;
}
```

`Low` and `High` are heights in studs. Use `input.position.x` or `.z` to blend along the ground instead, or `length(input.position.xz)` for rings around the world's origin.

In a graph: **WorldPosition** → **Split** G (the height) → **Smoothstep** In (Low 0, High 40) → **Gradient** T (set its From and To colors) → SurfaceOutput **BaseColor**.

## World-space grid

Glowing grid lines on floors, every few studs, the same on every part however big. No texture and no UV seams.

```wgsl
@parameter("Spacing") 4
@parameter("LineWidth") 0.08
@parameter("LineColor", Color3) 0.1, 0.8, 1

fn surface(input: ShadeInput) -> ShadeOutput {
    var out = shade_output(input);
    let cell = fract(input.position.xz / parameter("Spacing").x);
    let edge = min(cell, vec2<f32>(1.0) - cell) * parameter("Spacing").x;
    let top = step(0.5, input.normal.y);
    let line = (1.0 - smoothstep(parameter("LineWidth").x, parameter("LineWidth").x + 0.03, min(edge.x, edge.y))) * top;
    out.color = mix(out.color, parameter("LineColor").rgb, line);
    out.emissive = out.emissive + parameter("LineColor").rgb * line * 0.6;
    return out;
}
```

`edge` is the distance in studs to the nearest line. `top` keeps the lines on faces that point up; without it, a side face that happens to lie on a grid line lights up completely. For walls that face along Z, use `input.position.xy`, and `step(0.5, abs(input.normal.z))` in place of `top`; for walls that face along X, `input.position.zy` and `abs(input.normal.x)`. For stripes in one direction, use only `edge.x`.

In a graph, stripes every 4 studs along X: **WorldPosition** → **Split** R → **Multiply** (B 0.25) → **Fraction** → **Step** In (Edge 0.95) → **Multiply** with a **Color** → SurfaceOutput **Emissive**.

## Water ripples

Moving ripples on a flat surface, made by bending the normal that lighting uses. The mesh stays flat; only the reflections and highlights move.

```wgsl
@parameter("Strength") 0.25
@parameter("Scale") 0.6
@parameter("WaterColor", Color3) 0.03, 0.2, 0.3

fn surface(input: ShadeInput) -> ShadeOutput {
    var out = shade_output(input);
    let p = input.position.xz * parameter("Scale").x;
    let t = input.time;
    let wave = cos(p.x + p.y - t * 1.5);
    let slope = vec2<f32>(cos(p.x * 3.0 + t * 2.0) + wave, cos(p.y * 2.5 - t * 1.7) + wave) * parameter("Strength").x;
    out.normal = normalize(input.normal + vec3<f32>(-slope.x, 0.0, -slope.y));
    out.color = parameter("WaterColor").rgb;
    out.roughness = 0.05;
    return out;
}
```

Use it on the top of a flat part. Low roughness makes the ripples show in reflections, so they read best with a sky or nearby lights. Graphs can't set the normal; this one is code only. For real moving water with waves, see [Water](api/voxels.md#water).

## Flickering neon

A tube light that hums and now and then drops out.

```wgsl
@parameter("GlowColor", Color3) 1, 0.2, 0.6
@parameter("Strength") 2
@parameter("Seed") 0

fn surface(input: ShadeInput) -> ShadeOutput {
    var out = shade_output(input);
    let seed = parameter("Seed").x * 13.0;
    let hum = shade_noise(vec2<f32>(input.time * 12.0, seed));
    let dropout = step(0.15, shade_noise(vec2<f32>(input.time * 3.0, seed + 7.0)));
    let brightness = (0.75 + 0.25 * hum) * dropout;
    out.color = parameter("GlowColor").rgb;
    out.emissive = parameter("GlowColor").rgb * brightness * parameter("Strength").x;
    return out;
}
```

`shade_noise` of a point that moves with time gives a smoothly changing random value from 0 to 1, so `hum` wobbles and `dropout` is 0 for short random moments. Parts that share a Material flicker together; give signs their own Materials with different `Seed` values to set them apart. Set the Material's `Glow` for a halo around the tube.

In a graph: **Time** Time → **Combine** R; Combine **RG** → **Noise** UV (Scale 12, Octaves 1) → **Multiply** with a **Color** → SurfaceOutput **Emissive**.

## Flowing lava

Dark crust with glowing cracks and hot pools that slowly drift.

```wgsl
@parameter("Flow", Vector2) 0.05, 0.02
@parameter("Scale") 0.15

fn surface(input: ShadeInput) -> ShadeOutput {
    var out = shade_output(input);
    let flow = input.position.xz * parameter("Scale").x + parameter("Flow").xy * input.time;
    let heat = shade_fbm(flow + shade_fbm(flow * 2.0, 3), 5);
    let crack = 1.0 - smoothstep(0.0, 0.05, abs(heat - 0.5));
    let glow = max(crack, smoothstep(0.6, 0.8, heat));
    out.color = mix(vec3<f32>(0.03, 0.01, 0.01), vec3<f32>(0.5, 0.12, 0.02), glow);
    out.emissive = vec3<f32>(2.5, 0.6, 0.05) * glow * glow;
    out.roughness = mix(0.9, 0.4, glow);
    return out;
}
```

Feeding one `shade_fbm` into another warps the pattern, which makes it look like it flows rather than slides. `crack` is 1 where the noise is close to 0.5, which draws thin winding lines; the second `smoothstep` adds the pools where the noise is high.

In a graph, the pools without the cracks, using the part's UV instead of the world position: **ScrollUV** (Speed `0.05, 0.02`) → **Noise** UV → **Smoothstep** In (Low 0.6, High 0.8) → **Gradient** T → SurfaceOutput **BaseColor**, and the Smoothstep's Out → **Multiply** with an orange **Color** → **Emissive**.

## Toon bands

Flat bands of light and shade for a cartoon look, lit by a direction you choose.

```wgsl
@parameter("LightDirection", Vector3) 0.4, 1, 0.3
@parameter("Bands") 3
@parameter("ShadowTint", Color3) 0.35, 0.4, 0.6

fn surface(input: ShadeInput) -> ShadeOutput {
    var out = shade_output(input);
    let light = normalize(parameter("LightDirection").xyz);
    let diffuse = clamp(dot(input.normal, light), 0.0, 1.0);
    let bands = max(parameter("Bands").x, 1.0);
    let level = ceil(diffuse * bands) / bands;
    out.color = input.color * mix(parameter("ShadowTint").rgb, vec3<f32>(1.0), level);
    out.lit = false;
    return out;
}
```

`out.lit = false` turns the engine's lighting off, so the shader decides all the shading itself. Shaders don't receive the scene's lights, which is why the light direction is a parameter. To band the real lighting, sun and lamps included, use a [CelShadingEffect](api/classes/CelShadingEffect.md) in a [PostProcessingVolume](post-volumes.md) instead.

In a graph: **WorldNormal** → **Dot** A (B is the light direction, straight up by default) → **Saturate** → **Posterize** (Steps 3) → **Multiply** with **PartColor** Color → **UnlitOutput** Color. A graph has one output node, so delete SurfaceOutput before adding UnlitOutput.

## Swapping images

A screen or sign whose picture a script changes, with a dark "no signal" look while nothing is set.

```wgsl
@texture("Screen")

fn surface(input: ShadeInput) -> ShadeOutput {
    var out = shade_output(input);
    var picture = vec3<f32>(0.02);
    if (has_texture("Screen")) {
        picture = texture("Screen", input.uv).rgb;
    }
    out.color = picture;
    out.emissive = picture * 0.8;
    out.roughness = 0.2;
    return out;
}
```

```lua
local assets = game:GetService("AssetService")
local screen = workspace.Billboard.Material
local slides = { "textures/slide1.png", "textures/slide2.png", "textures/slide3.png" }

local index = 1
while true do
	screen:SetTexture("Screen", assets:GetAsset(slides[index]))
	index = index % #slides + 1
	task.wait(5)
end
```

`SetTexture` takes an image asset from `AssetService:GetAsset` (or an [EditableImage](api/editable.md#editableimage) for pixels drawn by a script), and `ClearTexture("Screen")` goes back to no image. Images load in the background, so a new slide shows as soon as it is ready. Each face of a block shows the whole image.

In a graph: **Texture** (Name `Screen`) **RGB** → SurfaceOutput **BaseColor** and **Emissive**; its **HasImage** output is 1 while an image is set.

## Damage flash on a Shadable

The part flashes red for a moment when it is hit, then fades back. A script drives it, so every part flashes on its own.

```wgsl
@parameter("Flash") 0
@parameter("FlashColor", Color3) 1, 0.1, 0.05

fn surface(input: ShadeInput) -> ShadeOutput {
    var out = shade_output(input);
    let strength = parameter("Flash").x;
    let edge = 1.0 - clamp(dot(input.normal, input.view), 0.0, 1.0);
    out.color = parameter("FlashColor").rgb * (1.0 + 2.0 * edge);
    out.alpha = strength * 0.8;
    out.lit = false;
    return out;
}
```

Insert a **Shadable** into the part, name it `DamageFlash` and set its `Shader`. At `Flash` 0 the layer is fully see-through.

```lua
local dummy = workspace.Dummy
local flash = dummy.DamageFlash

local function hit()
	for step = 10, 0, -1 do
		flash:SetParameter("Flash", step / 10)
		task.wait(0.03)
	end
end

local detector = Instance.new("InputSinkDetector")
detector.Parent = dummy
detector.InputBegan:BindAction("flash", function()
	hit()
end)
```

Here a click stands in for a hit; in a game, call `hit()` from your damage code.

A Shadable's parameters belong to that Shadable alone, unlike a Material's, which all its parts share. That is why per-object effects go on Shadables.

## Rising smoke

A soft column of smoke that drifts upward inside a box.

![A column of gray smoke rising from a pool of flowing lava, next to a pool of rippled water with a green ball outlined in yellow by a post shader](images/shader-effects.jpg)

Rising smoke over flowing lava, and water ripples under a ball with the post shader outline from the last recipe.

```wgsl
@parameter("Rise") 1.5
@parameter("Scale") 0.5

fn medium(input: MediumInput) -> MediumSample {
    var sample = shade_medium(input);
    let column = 1.0 - smoothstep(0.2, 0.5, length(input.uvw.xz - vec2<f32>(0.5)));
    let fade = 1.0 - smoothstep(0.6, 1.0, input.uvw.y);
    sample.density = 0.0;
    if (column * fade > 0.0) {
        let drift = vec3<f32>(0.0, input.time * parameter("Rise").x, 0.0);
        let noise = shade_fbm3(input.position * parameter("Scale").x - drift, 4);
        sample.density = smoothstep(0.35, 0.65, noise) * column * fade * 2.0;
    }
    sample.color = input.color * mix(0.5, 1.0, input.uvw.y);
    return sample;
}
```

Insert an **EffectMedium** into Workspace, set its `Size` to about `8, 20, 8`, its `Color` to a light gray, and its `Shader` to this file. **New Medium Shader** in the Assets panel starts a medium file for you. `input.uvw` runs 0 to 1 across the box on each axis, so `column` keeps the smoke near the middle and `fade` thins it toward the top; without them the box's edges show. Mediums are code only. See [Effect mediums](shaders.md#effect-mediums) for the rest of `MediumInput`.

## Outline and tint after the fact

Post shaders change the pixels a group of parts covers on screen, after everything is drawn. This one draws a colored line along the inside of their silhouette, for a selected or highlighted object.

```wgsl
@parameter("OutlineColor", Color3) 1, 0.85, 0.2
@parameter("Thickness") 2

fn post(input: PostInput) -> vec4<f32> {
    let t = parameter("Thickness").x;
    let inside = volume_mask_at(vec2<f32>(t, 0.0)) * volume_mask_at(vec2<f32>(-t, 0.0)) * volume_mask_at(vec2<f32>(0.0, t)) * volume_mask_at(vec2<f32>(0.0, -t));
    return vec4<f32>(parameter("OutlineColor").rgb, 1.0 - inside);
}
```

`volume_mask_at(offset)` is 1 when the pixel `offset` pixels away still belongs to the group. A pixel whose four neighbors `Thickness` pixels away are all inside is not on the edge. The returned alpha blends the color in: 1 on the edge, 0 elsewhere.

Select the model, insert a **PostProcessingVolume** (Lighting), then insert a **ShaderEffect** into the volume and set its `Shader`. **New Post Shader** in the Assets panel starts a post file. `input.color` is the pixel as drawn so far, so a post shader can also restyle the whole group, for example with a red "you can't place this here" tint:

```wgsl
@parameter("Tint", Color3) 1, 0.25, 0.2

fn post(input: PostInput) -> vec4<f32> {
    let gray = dot(input.color.rgb, vec3<f32>(0.2126, 0.7152, 0.0722));
    return vec4<f32>(parameter("Tint").rgb * (0.3 + gray), 0.7);
}
```

In a graph that ends in **PostOutput** instead of SurfaceOutput: four **VolumeMask** nodes (Offset `2, 0`, `-2, 0`, `0, 2` and `0, -2`) multiplied together with three **Multiply** nodes → **OneMinus** → PostOutput **Alpha**, and a **Color** node's RGB → PostOutput **Color**. See [Post shaders](shaders.md#post-shaders).
