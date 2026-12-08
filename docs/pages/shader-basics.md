# Shaders: first steps

This page takes you from never having written a shader to a glowing, script-controlled part. It assumes you know Luau, and nothing about graphics programming. When you are done, [Shader recipes](shader-recipes.md) has effects to copy, [Shader graph nodes](shader-nodes.md) lists every node, and [Shaders](shaders.md) is the full reference.

## What a shader is

A shader is a small function that the graphics card runs for every pixel of a surface, every frame. It gets facts about one pixel: where it is in the world, which way the surface faces there, its texture coordinate, the part's color and the time. It returns how that pixel looks: its color, how much it glows, how shiny it is and how see-through.

In Luau terms, think of a function `surface(input)` that receives a table of facts and returns a table describing the look, which the engine calls millions of times per frame, all at once. Each call is on its own. It can't remember anything from the last frame, can't see the pixel next to it, and can't call your scripts. Scripts talk to it the other way round, by setting [parameters](#drive-it-from-a-script).

Use a shader when a look has to move or depend on where you are looking:

- surfaces that animate: lava, force fields, flickering neon, water ripples;
- patterns worked out from the position: stripes, grids, colors that change with height;
- effects that depend on the view angle: rim glow, holograms;
- dissolving objects, smoke and fire, outlines.

You don't need one for a plain color or a texture. A [Material](api/world.md#material)'s `Color`, `ColorMap`, `Emissive` and `Roughness` already do that, and parts that share a Material without a shader are the cheapest to draw.

## Which instance to use

| You want to | Use | The shader defines |
| --- | --- | --- |
| Change the surface of every part that uses a look | A [Material](api/world.md#material) with a `Shader`. Parts point at it with their `Material` property. | `fn surface` |
| Add a layer on top of one part or GUI object, keeping its own look: a hologram sheen, a damage flash, a shield | A [Shadable](api/world.md#shadable) inside the part or GUI object | `fn surface` |
| Fill a box with smoke, fire or mist | An [EffectMedium](api/world.md#effectmedium) in Workspace | `fn medium` |
| The same volume inside a GUI rectangle | An [EffectMedium2D](api/gui-objects.md#effectmedium2d) | `fn medium` |
| Restyle the on-screen pixels of a group of parts: outlines, tints, scan lines | A [ShaderEffect](api/classes/ShaderEffect.md) in a [PostProcessingVolume](post-volumes.md) | `fn post` |
| Shape the edge of an OverlapBox cut-out | A [LayerInstance](api/classes/LayerInstance.md)'s `EdgeShader` | `fn surface` |

A shader is a file in `assets/`. There are two kinds:

| Kind | File | Good for |
| --- | --- | --- |
| Shader graph | `.shad` | Building an effect from nodes in Studio, without writing code. Works for Materials, Shadables and post shaders. |
| Code shader | `.shadcode` | Anything a graph can do, plus loops, your own functions, changing the surface normal, and `fn medium` for EffectMediums. |

The rest of this page builds the same effect both ways: a part that slowly pulses with an orange glow.

## Your first shader graph

### 1. Create the graph

In the **Assets** panel, right-click the **Assets** header and choose **New Shader Graph**. Studio creates `assets/shaders/NewShader.shad` (`NewShader1.shad` if that name is taken) and opens it in the shader graph editor. Right-click a folder instead to create the file there.

![The shader graph editor showing a lava shader made of noise, gradient and multiply nodes](images/shader-graph.jpg)

The editor is a window with a canvas. Its header has a **Save** button and a status message, which reads **Compiled (0 textures)** in green while the graph is fine. The title shows `*` while there are unsaved changes.

### 2. Meet SurfaceOutput

A new graph has one node, **SurfaceOutput**. Every surface graph ends in it, and whatever you wire into its inputs becomes the pixel's look:

| Input | What it sets |
| --- | --- |
| BaseColor | The surface color. |
| Alpha | Opacity, 0 to 1. |
| Roughness | 0 is a mirror, 1 is matte. |
| Metallic | 0 is plastic or wood, 1 is metal. |
| Emissive | Light the surface gives off. It is added on top and shows even in the dark. |
| Occlusion | Darkens ambient light in creases. 1 is none. |

Most inputs show **auto**. An auto input uses the part's own value, so this empty graph looks exactly like the part without a shader. You only wire the inputs you want to change.

### 3. Add a Time node

Right-click empty canvas. The **Add Node** list opens with a search field. Type `time` and press Enter. A **Time** node appears with three outputs: `Time` (seconds), `Sine` and `Cosine`.

`Sine` is `sin(Time)`: a wave that swings from -1 to 1 and back about every 6 seconds.

### 4. Turn the wave into a brightness

Brightness should go from 0 to 1, not -1 to 1. Drag from the **Sine** pin into empty canvas and let go: the **Add Node** list opens again, and the node you pick is wired to that pin already. Type `remap` and press Enter.

**Remap** maps `In` from the range `InMin` to `InMax` onto `OutMin` to `OutMax`. Click its **InMin** field and type `-1`. Leave the rest at their defaults (`InMax` 1, `OutMin` 0, `OutMax` 1). Its `Out` now goes from 0 to 1.

### 5. Give it a color

Add a **Color** node (Input category) and click its color button to pick orange. Then add a **Multiply** node.

Wire them by dragging from an output pin to an input pin:

- the Color node's **RGB** to Multiply's **A**;
- Remap's **Out** to Multiply's **B**.

Pins are colored by type: gray for one number, yellow for a three-number color or vector. Multiply's inputs are blue, which means "any size": multiplying a color by a number scales all three channels. See [Reading the node list](shader-nodes.md#reading-this-page) for every pin color and how Studio converts between sizes.

### 6. Connect the output

Drag Multiply's **Out** to SurfaceOutput's **Emissive**. The header should still say **Compiled**. If it shows red text instead, it names the problem, for example a loop in the wiring.

To keep the graph tidy, Shift-drag a box around the Time, Remap, Color and Multiply nodes and press **C**. They are wrapped in a comment box. Type `Pulse` and press Enter. Comments don't change the shader; see [Comment boxes](studio.md#comment-boxes).

![The finished graph: Time's Sine runs through Remap, is multiplied by an orange Color and goes into SurfaceOutput's Emissive, inside a comment box named Pulse. The part on the right glows orange.](images/shader-first-graph.jpg)

### 7. Save

Click **Save**. The `*` leaves the title. Parts that use the file update within a second.

### 8. Make a Material that uses it

1. In the **Explorer**, select **Workspace**.
2. Open **Insert** in the menu bar, type `Material` and press Enter. A Material appears in Workspace. Inserting doesn't change the selection, so click the new Material in the Explorer, press F2, type `GlowMaterial` and press Enter.
3. With the Material selected, find **Shader** in **Properties** (it reads **None**) and press it. The Assets panel shows *Picking Shader for GlowMaterial* and only shader files can be clicked.
4. Click `NewShader.shad` in the Assets panel. The field now shows the file name.

This is how every asset property is set in Studio: press the field, then click the file. Esc cancels.

### 9. Put the Material on a part

1. Select **Workspace** again and insert a **Part** the same way. It appears 12 studs in front of the camera. (With the Material still selected, the part would go inside the Material.)
2. Select the part. In **Properties**, under Appearance, press **Material** (it reads **nil**). The Explorer shows *Picking Material for Part*.
3. Click **GlowMaterial** in the Explorer.

The part now pulses orange. Every part whose `Material` is GlowMaterial pulses with it, in step, because they all run the same shader with the same clock.

## The same effect in code

### Create the file

Right-click the **Assets** header and choose **New Code Shader**. Studio creates `assets/shaders/NewShader.shadcode` with a starter shader and opens it in your system's default program for that file type. If nothing opens, right-click the file, choose **Show in Folder** and open it in any text editor.

Replace its contents with this:

```wgsl
fn surface(input: ShadeInput) -> ShadeOutput {
    var out = shade_output(input);
    let pulse = 0.5 + 0.5 * sin(input.time);
    out.emissive = vec3<f32>(1.0, 0.4, 0.0) * pulse;
    return out;
}
```

Save the file. Select GlowMaterial and point its **Shader** at `NewShader.shadcode` instead. From now on, every time you save the file, Studio notices within a second and every part using it updates. You don't need to restart anything.

### What each line does

| Line | Meaning |
| --- | --- |
| `fn surface(input: ShadeInput) -> ShadeOutput {` | A function named `surface` that takes the pixel's facts and returns its look. The engine calls it for you. |
| `var out = shade_output(input);` | Start from the part's normal look: its color, roughness, Material maps and so on. |
| `let pulse = 0.5 + 0.5 * sin(input.time);` | The same 0 to 1 wave the Time and Remap nodes made. |
| `out.emissive = vec3<f32>(1.0, 0.4, 0.0) * pulse;` | Orange light, scaled by the wave. This is the Color and Multiply nodes. |
| `return out;` | Hand the look back. Everything you didn't change stays as it was. |

The language is WGSL, the shading language of WebGPU. Shade adds a few things on top: the `@parameter` and `@texture` lines and the `parameter()` and `texture()` calls described below. The [Shaders reference](shaders.md#code-shaders) lists every field of `ShadeInput` and `ShadeOutput`.

## WGSL for Luau programmers

### Types

Luau has one `number` type and lets a variable hold anything. In WGSL every value has a fixed type, and the most common ones are:

| WGSL | Holds | Luau equivalent | Example |
| --- | --- | --- | --- |
| `f32` | a number with a fractional part | `number` | `1.5` |
| `i32` | a whole number | `number` | `3` |
| `bool` | true or false | `boolean` | `true` |
| `vec2<f32>` | two `f32`s | `Vector2` | `vec2<f32>(1.0, 2.0)` |
| `vec3<f32>` | three `f32`s: a position, a direction or a color | `Vector3`, `Color3` | `vec3<f32>(1.0, 0.4, 0.0)` |
| `vec4<f32>` | four `f32`s: a color with alpha | | `vec4<f32>(1.0, 1.0, 1.0, 0.5)` |

`vec3<f32>(0.5)` fills all three components with 0.5. Colors are plain vectors: red, green and blue from 0 to 1.

Functions name the type of every parameter and of the result. Statements end with `;`, blocks use `{ }`, and `if` needs no `then`:

```wgsl
fn brighten(color: vec3<f32>, amount: f32) -> vec3<f32> {
    if (amount > 1.0) {
        return color * 2.0;
    }
    return color * amount;
}

fn surface(input: ShadeInput) -> ShadeOutput {
    var out = shade_output(input);
    out.color = brighten(input.color, 0.8);
    return out;
}
```

You can put helper functions like `brighten` in the same file, above or below `surface`.

### 1.0 versus 1

Write numbers with a decimal point: `2.0`, not `2`. A bare `2` works where WGSL can see a float is needed, as in `input.time * 2`. But `let speed = 2;` makes `speed` a whole number (`i32`), and `input.time * speed` then fails, because WGSL never mixes `f32` and `i32` by itself. `let speed = 2.0;` always works. To convert on purpose, write `f32(count)`.

### let and var

`let` names a value that never changes after it is set. `var` is a variable you can change later. `out` is a `var` because you change its fields; most other values are `let`. Assigning to a `let` is a compile error.

```wgsl
fn surface(input: ShadeInput) -> ShadeOutput {
    var out = shade_output(input);
    let height = input.position.y;
    var glow = 0.0;
    if (height > 10.0) {
        glow = 1.0;
    }
    out.emissive = vec3<f32>(glow);
    return out;
}
```

### Picking components

Read a vector's parts with `.x`, `.y`, `.z`, `.w` or, for colors, `.r`, `.g`, `.b`, `.a` (the same parts under other names). Several letters at once make a smaller or reordered vector. This is called a swizzle:

| Expression | Gives |
| --- | --- |
| `input.position.y` | The height of the pixel in studs, an `f32`. |
| `input.position.xz` | Its position on the ground plane, a `vec2<f32>`. |
| `color.rgb` | The color part of a `vec4<f32>`, dropping alpha. |
| `input.uv.yx` | The UV with its two parts swapped. |

You can assign to one component, but not to several at once. This paints a red ramp that repeats every 4 studs along the ground:

```wgsl
fn surface(input: ShadeInput) -> ShadeOutput {
    var out = shade_output(input);
    let ground = input.position.xz;
    out.color.r = fract(ground.x / 4.0);
    return out;
}
```

### Math works per component

Arithmetic on vectors works on each component:

| Expression | Result |
| --- | --- |
| `vec3<f32>(1.0, 0.5, 0.2) * 2.0` | `(2.0, 1.0, 0.4)`: every part scaled. |
| `input.color * vec3<f32>(1.0, 0.0, 0.0)` | Each part times its partner: only the red stays. Good for tinting. |
| `a + b` | Added part by part. |

Both sides must have the same size: a `vec3<f32>` plus a `vec2<f32>` is an error. A vector and a single number mix fine.

### Built-in functions

These cover most effects. They all work on numbers and, per component, on vectors.

| Function | What it does | Luau equivalent |
| --- | --- | --- |
| `mix(a, b, t)` | Blends from `a` (`t` = 0) to `b` (`t` = 1). | `a + (b - a) * t`, `Color3:Lerp` |
| `smoothstep(low, high, x)` | 0 below `low`, 1 above `high`, a smooth curve between. Soft edges and fades. | |
| `step(edge, x)` | 0 where `x` is below `edge`, 1 otherwise. Hard edges. | `x < edge and 0 or 1` |
| `fract(x)` | The part after the decimal point, so it repeats 0 to 1. Stripes and repeating patterns. | `x % 1` |
| `sin(x)`, `cos(x)` | Waves from -1 to 1, repeating every 6.28 (2π). | `math.sin`, `math.cos` |
| `clamp(x, low, high)` | Keeps `x` between `low` and `high`. | `math.clamp` |
| `abs`, `floor`, `min`, `max`, `pow` | As in Luau. | `math.abs`, ... |
| `dot(a, b)` | For two directions of length 1: 1 when they point the same way, 0 at right angles, -1 when opposite. | `a:Dot(b)` |
| `length(v)` | The length of a vector. | `v.Magnitude` |
| `distance(a, b)` | The distance between two points. | `(a - b).Magnitude` |
| `normalize(v)` | The same direction with length 1. | `v.Unit` |

Shade adds noise functions such as `shade_noise` and `shade_fbm` for natural-looking randomness. See [Helpers](shaders.md#helpers).

### Where input.time comes from

`input.time` is the number of seconds since the game started (in Studio, since Studio started), the same for every pixel and every shader in a frame. It keeps running in edit mode, so effects animate while you build. It goes back to 0 every hour; a slow pattern can jump once when that happens.

Because every part shares the clock, two parts with the same shader pulse in step. To start an effect at a chosen moment, such as a hit, drive it from a script with a parameter instead (see the [damage flash](shader-recipes.md#damage-flash-on-a-shadable)).

### Why there is no print

The shader runs on the graphics card, millions of times per frame, with no console to print to. To see a value, show it as a color instead: see [Show a value as a color](#show-a-value-as-a-color). Shaders also have no strings, tables or recursion, and nothing they compute ever reaches Luau.

## Drive it from a script

Parameters are named values that scripts can change while the game runs. Declare them at the top of the file, then read them with `parameter("Name")`:

```wgsl
@parameter("GlowColor", Color3) 1, 0.4, 0
@parameter("Speed") 1

fn surface(input: ShadeInput) -> ShadeOutput {
    var out = shade_output(input);
    let pulse = 0.5 + 0.5 * sin(input.time * parameter("Speed").x);
    out.emissive = parameter("GlowColor").rgb * pulse;
    return out;
}
```

- `@parameter("Name", Type) default` declares one. The type is `Number`, `Bool`, `Vector2`, `Vector3` or `Color3`, and decides the editor Studio shows.
- `parameter("Name")` is always a `vec4<f32>`. Read `.x` for a number or a bool (1 or 0), `.xy` for a Vector2, `.xyz` for a Vector3 and `.rgb` for a color.

Save, then select GlowMaterial. Its Properties panel now has a **Shader Parameters** section with a color button for GlowColor and a number for Speed. A value you change there is stored on this Material, the same value `SetParameter` changes, and is saved with the scene. **↺** goes back to the shader's default.

From Luau, call `SetParameter` on the Material. Rename the part `Lamp`, select **GameScriptService** in the Explorer, insert a **Script** and give it this code:

```lua
local lamp = workspace.Lamp
local glow = lamp.Material

local detector = Instance.new("InputSinkDetector")
detector.Parent = lamp

detector.InputBegan:BindAction("alarm", function()
	glow:SetParameter("GlowColor", Color3.new(1, 0, 0))
	glow:SetParameter("Speed", 8)
	task.wait(3)
	glow:SetParameter("GlowColor", Color3.new(1, 0.4, 0))
	glow:SetParameter("Speed", 1)
end)
```

Press Play and click the lamp: it flashes red for three seconds, then goes back to its slow orange pulse. The [InputSinkDetector](api/classes/InputSinkDetector.md) reports clicks on the part. `GetParameter` reads a value back and `ClearParameter` returns to the default. Shadables, EffectMediums, EffectMedium2Ds and ShaderEffects have the same three methods.

A Material's parameters apply to every part that uses it. For a value per part, give each part its own Material, or put a [Shadable](api/world.md#shadable) on each part and set its parameters instead.

In a graph, use a **Parameter** node. Set its **Name** to `GlowColor`, **Type** to Color3 and **Default** to `1, 0.4, 0`, and wire its **Vector** output where the Color node's RGB went. Its **Value** output is the first number, for a Number parameter.

## Troubleshooting

### Where errors show up

There are two kinds of error, and they appear in different places.

**Shade's own checks** catch problems with the shader as a whole: a graph with a loop or no output node, a code shader without `fn surface`, a `texture("Name", ...)` without its `@texture` line, too many parameters or textures.

- The graph editor's header shows them in red while you edit.
- When the engine loads the file, the **Output** panel shows a warning: `Shader graph error: <path>: <message>`.
- The **Shader Parameters** section of the selected Material (or Shadable, ...) shows `Shader error: ...`.
- Parts keep their normal look until the file compiles.

**WGSL errors** are mistakes in the code itself: a missing `;`, a misspelled name, mixing `f32` and `i32`. Shade passes your code on, and the graphics library finds these when it builds the shader. They are printed to the terminal Studio was started from, not to the Output panel, so start Studio from a terminal (`shade-studio` on Linux) while you write shaders. Until you save a version that compiles, the part is not drawn: it disappears, or shows as a flat shape in the sky's color that still casts a shadow.

A WGSL error quotes the line it is about, with a marker under the problem, so search your file for that text. The line number counts lines in the full shader Shade builds around your code, not in your file. Syntax errors start with `failed to process shader error:`, type errors with `failed to create shader module:`.

### Common WGSL mistakes

Each example below is broken on purpose, followed by the important part of the message it prints.

#### A whole number where a float is needed

```wgsl-error
fn surface(input: ShadeInput) -> ShadeOutput {
    var out = shade_output(input);
    let speed = 2;
    out.emissive = vec3<f32>(1.0, 0.4, 0.0) * sin(input.time * speed);
    return out;
}
```

In the terminal:

```text
ERROR bevy_render::render_resource::pipeline_cache: failed to create shader module: Validation Error

Caused by:
  In Device::create_shader_module

Shader '' parsing error: wrong type passed as argument #1 to `sin`
    ┌─ wgsl:263:47
    │
263 │     out.emissive = vec3<f32>(1.0, 0.4, 0.0) * sin(input.time * speed);
    │                                               ^^^ ^^^^^^^^^^^^^^^^^^ argument #1 has type `i32`
    │
    = note: `sin` accepts the following types for argument #1:
    = note: allowed type: {AbstractFloat}
    = note: allowed type: f32
```

A list of every allowed type follows. `let speed = 2;` made `speed` an `i32`. Write `let speed = 2.0;`.

#### Vectors of different sizes

```wgsl-error
fn surface(input: ShadeInput) -> ShadeOutput {
    var out = shade_output(input);
    out.color = input.color + input.uv;
    return out;
}
```

```text
Shader validation error: Function [18] 'surface' is invalid
    │     out.color = input.color + input.uv;
    │                 ^^^^^^^^^^^^^^^^^^^^^^ naga::ir::Expression [6]
    = Operation Add can't work with [4] (of type Vector { size: Tri, ... }) and [5] (of type Vector { size: Bi, ... })
```

`Tri` is a `vec3`, `Bi` a `vec2` (and `Quad` a `vec4`). Make the sizes match, for example `input.color + vec3<f32>(input.uv, 0.0)`.

#### A vec4 where a vec3 is needed

```wgsl-error
@texture("Pattern")

fn surface(input: ShadeInput) -> ShadeOutput {
    var out = shade_output(input);
    out.color = texture("Pattern", input.uv);
    return out;
}
```

```text
Shader validation error: Function [18] 'surface' is invalid
    │     out.color = textureSampleLevel(shad_texture_0, shad_sampler_0, input.uv, 0.0);
    = The type of [8] doesn't match the type stored in [3]
```

`texture()` returns a `vec4<f32>` (color and alpha), and `out.color` is a `vec3<f32>`. Write `texture("Pattern", input.uv).rgb`. The quoted line shows `textureSampleLevel(shad_texture_0, ...)` because Shade turns `texture("Pattern", ...)` into that before the check.

#### A missing semicolon

```wgsl-error
fn surface(input: ShadeInput) -> ShadeOutput {
    var out = shade_output(input)
    return out;
}
```

```text
ERROR bevy_render::render_resource::pipeline_cache: failed to process shader error:
error: chars 28162..28168: unexpected token `return`, expected `"&", "&&", "/", "[", "==", ... ";", "*", "^"`
   --> shade_graphs/716fe7d7ea1ba346.wesl:835:5
    |
835 |     return out;
    |     ^^^^^^ unexpected token `return`
```

The marker points at the line after the missing `;`, where the next statement starts. Add the `;` at the end of the line above.

#### Changing a let

```wgsl-error
fn surface(input: ShadeInput) -> ShadeOutput {
    let out = shade_output(input);
    out.color = vec3<f32>(1.0, 0.0, 0.0);
    return out;
}
```

```text
Shader '' parsing error: invalid left-hand side of assignment
    │     let out = shade_output(input);
    │         ^^^ this is an immutable binding
    │     out.color = vec3<f32>(1.0, 0.0, 0.0);
    │     ^^^^^^^^^ cannot assign to this expression
    = note: consider declaring `out` with `var` instead of `let`
```

#### A misspelled name

```wgsl-error
fn surface(input: ShadeInput) -> ShadeOutput {
    var out = shade_output(input);
    out.color = input.colour;
    return out;
}
```

```text
Shader '' parsing error: invalid field accessor `colour`
    │     out.color = input.colour;
    │                       ^^^^^^ invalid accessor
```

The fields are spelled as in the [reference](shaders.md#shadeinput): `color`, not `colour`.

#### A texture without its @texture line

```wgsl-error
fn surface(input: ShadeInput) -> ShadeOutput {
    var out = shade_output(input);
    out.color = texture("Pattern", input.uv).rgb;
    return out;
}
```

This one is caught by Shade itself, so it shows in the **Output** panel, and the part keeps its normal look:

```text
Shader graph error: /home/you/MyGame/assets/shaders/Glow.shadcode: texture("Pattern") has no matching @texture("Pattern") line
```

Add `@texture("Pattern")` at the top of the file, or use one of the [Material map names](shaders.md#material-maps) such as `ColorMap`.

### The part shows nothing

The part vanished, or turned into a flat shape in the sky's color, after you changed the shader: the code has a WGSL error. Look in the terminal. The part comes back when you save a version that compiles.

A part with `Transparency` 1 is never drawn, shader or not, and neither are its Shadables.

### The part turns white or looks flat

- `texture("Name", uv)` reads white while the slot has no image. Check `has_texture("Name")`, the default path after `@texture` (relative to `assets/`) and the image set in **Shader Parameters**.
- `out.emissive` is light added on top of everything, and about 1 is already full brightness. Values of 3 or more turn the surface white. Start at 0.1 to 0.5 for a soft glow.
- `out.lit = false` shows `out.color` exactly, with no lighting or shading. That looks flat by design.
- `out.color` well above 1 also washes out to white.

### Transparency doesn't work

In a code shader, `out.alpha` below 1 only blends when the file has a line with `@transparent` on its own, usually at the top. Without it, the part stays solid. Graphs turn blending on by themselves when anything is wired into Alpha. Shadables always blend, so they don't need it.

```wgsl
@transparent

fn surface(input: ShadeInput) -> ShadeOutput {
    var out = shade_output(input);
    out.alpha = 0.5 + 0.5 * sin(input.time);
    return out;
}
```

### A color parameter looks paler than the color you picked

The colors you pick in Properties and the colors in the shader are in linear light, which is what lighting math needs. A part's `Color` and `Color3` values elsewhere in Shade are converted to linear light first, but a `Color3` passed to `SetParameter` reaches the shader as it is, so `Color3.new(1, 0.4, 0)` looks lighter than a part with that `Color`. To match, convert it in the shader with `pow(parameter("GlowColor").rgb, vec3<f32>(2.2))`.

### Show a value as a color

With no `print`, the way to look at a number is to paint it. Put the value into `out.color`, turn lighting off so nothing else changes it, and look at the part:

```wgsl
fn surface(input: ShadeInput) -> ShadeOutput {
    var out = shade_output(input);
    out.color = vec3<f32>(fract(input.uv), 0.0);
    out.emissive = vec3<f32>(0.0);
    out.lit = false;
    return out;
}
```

This shows the UV as red and green. Black is 0, full red or green is 1. Some useful checks:

| Show | To see |
| --- | --- |
| `vec3<f32>(fract(input.uv), 0.0)` | How UVs run over the part. |
| `input.normal * 0.5 + vec3<f32>(0.5)` | Which way each face points. Up is light green. |
| `vec3<f32>(fract(input.position.y))` | Height, one band per stud. |
| `vec3<f32>(step(0.5, value))` | Whether `value` is above 0.5: white or black. |
| `vec3<f32>(value / 10.0)` | A value from 0 to 10 as gray. |

Values below 0 show as black and above 1 as full color, so scale a value into 0 to 1 first.
