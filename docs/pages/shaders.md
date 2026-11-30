# Shaders

Shaders change how surfaces and volumes look. Shade has two kinds of shader file.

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
| [PostProcessing](api/lighting.md#postprocessing) | Stored, but not drawn yet. |

Shaders compile on a background thread. When you save the file, everything that uses it updates.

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
| `uv` | `vec2<f32>` | Texture coordinate. |
| `position` | `vec3<f32>` | World position of the pixel. |
| `normal` | `vec3<f32>` | World normal. |
| `view` | `vec3<f32>` | Direction from the pixel to the camera. |
| `time` | `f32` | Seconds since start. |
| `color` | `vec3<f32>` | The part's color. |
| `alpha` | `f32` | 1 minus the part's transparency. |
| `roughness`, `metalness` | `f32` | From the Material. |
| `emissive` | `vec3<f32>` | From the Material. |

### ShadeOutput

| Field | Type | Meaning |
| --- | --- | --- |
| `color` | `vec3<f32>` | Base color. |
| `alpha` | `f32` | Opacity. Add `@transparent` on its own line so values under 1 blend. |
| `roughness`, `metallic` | `f32` | Surface response. |
| `emissive` | `vec3<f32>` | Glow added on top. |
| `occlusion` | `f32` | Ambient occlusion, 1 is none. |
| `lit` | `bool` | `false` skips lighting and shows `color` as is. |
| `normal` | `vec3<f32>` | World normal used for lighting. Starts as `input.normal`. Change it for waves, bumps or ripples without changing the mesh. |

### Helpers

Every shader can call these:

| Function | Returns |
| --- | --- |
| `shade_noise(p: vec2<f32>)` | Smooth noise from 0 to 1. |
| `shade_fbm(p: vec2<f32>, octaves: i32)` | Layered noise. |
| `shade_noise3(p: vec3<f32>)` | 3D noise. |
| `shade_fbm3(p: vec3<f32>, octaves: i32)` | Layered 3D noise. |
| `shade_voronoi(p: vec2<f32>)` | Cell noise. |
| `shade_hash2`, `shade_hash3` | A random number from a position. |
| `shade_flipbook(uv, columns, rows, frame)` | The UV of one frame in a sprite sheet. |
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

Without a type, Shade guesses from the number of default values: 1 is `Number`, 2 is `Vector2`, 3 is `Vector3`. A name containing "Color", "Colour" or "Tint" makes it `Color3`. A parameter used with `parameter("Name")` but never declared is a `Number` with a default of 0.

In a graph, the Parameter node has a **Type** field. **Auto** guesses the same way from its default.

## Editing in Studio

Select a Material, Shadable, EffectMedium or EffectMedium2D that has a `Shader`. The Properties panel shows a **Shader Parameters** section:

- One row per parameter, with an editor for its type. The value starts at the shader's default.
- A changed value shows its name in bold. **↺** goes back to the default.
- One row per named texture. Click it, then click an image in the Assets panel. **×** goes back to the shader's own image.
- Values the instance stores but the shader no longer declares are listed at the bottom, with **×** to remove them.

The section is rebuilt when you save the shader file, so new parameters appear and removed ones move to the bottom list. It is only built for the selected instance and is dropped when you select something else.

Edits are undoable and are saved with the scene, under `shader_parameters` and `shader_textures`. `SetParameter` and `SetTexture` from scripts change the same values.

## Textures

A shader can sample up to 4 images. Give each one a name and a default image:

```wgsl
@texture("Pattern") "textures/stripes.png"

fn surface(input: ShadeInput) -> ShadeOutput {
    var out = shade_output(input);
    out.color = texture("Pattern", input.uv).rgb;
    return out;
}
```

`texture("Name", uv)` returns a `vec4<f32>`. Paths are relative to `assets/`. Leave the path out (`@texture("Pattern")`) to have no default image.

Scripts can swap a named texture at runtime:

```lua
local assets = game:GetService("AssetService")
local material = workspace.Floor.Material
material:SetTexture("Pattern", assets:GetAsset("textures/dots.png"))
print(material:GetTexture("Pattern"))
material:ClearTexture("Pattern")
```

In a graph, set the Texture node's **Name** field. `SetTexture` then replaces that node's image.

The older form `@texture(0) "path"` puts an image in a fixed slot. You sample it with `textureSample(shad_texture_0, shad_sampler_0, uv)`.

## Effect mediums

An [EffectMedium](api/world.md#effectmedium) fills a box with a volume, like smoke or fire. Its shader defines `fn medium`. **New Medium Shader** in the Assets panel creates one. An [EffectMedium2D](api/gui-objects.md#effectmedium2d) runs the same shader inside a GUI rectangle.

```wgsl
@parameter("Speed") 0.6
@parameter("Scale") 0.8
fn medium(input: MediumInput) -> MediumSample {
    var sample = shade_medium(input);
    let drift = vec3<f32>(0.0, input.time * parameter("Speed").x, 0.0);
    let warp = shade_fbm3(input.position * parameter("Scale").x * 0.5 + drift * 0.3, 3);
    let noise = shade_fbm3(input.position * parameter("Scale").x - drift + vec3<f32>(warp * 2.0), 5);
    let edge = 1.0 - smoothstep(0.25, 0.5, length(input.uvw - vec3<f32>(0.5)));
    let puff = smoothstep(0.48, 0.68, noise) * edge;
    sample.density = puff * 3.0;
    sample.color = input.color * mix(0.45, 1.0, clamp(input.uvw.y + noise * 0.5, 0.0, 1.0));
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
game:GetService("RunService").Heartbeat:Connect(function()
    fire:SetParameter("Frame", math.floor(os.clock() * 24) % 16)
end)
```

Swap the sheet with `fire:SetTexture("Flipbook", ...)` to reuse the same shader for other effects. Several EffectMediums with one shader and different textures and parameters make a simple VFX emitter.

### Tips

- Keep `Steps` low (24 to 64) for large boxes. Each step runs your shader once per pixel.
- Fade `density` to 0 near the box edges, or the box shape shows.
- A file can define both `fn surface` and `fn medium`. Materials and Shadables use `surface`; EffectMediums use `medium`.
