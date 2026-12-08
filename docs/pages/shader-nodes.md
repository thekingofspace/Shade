# Shader graph nodes

Every node in Studio's shader graph editor, with its inputs, outputs and what it does. New to shader graphs? Start with [Shaders: first steps](shader-basics.md). For copy-paste effects, see [Shader recipes](shader-recipes.md).

The same one-line description shows when you hover a node in the editor or in the **Add Node** list. This page is generated from the node definitions by `cargo run -p shade_core --example shader_node_docs`, so it always matches the engine.

## Reading this page

Each pin has a type, and Studio colors the pin by it:

| Type | Pin color | Holds |
| --- | --- | --- |
| Number | gray | One number (`f32`). |
| Vec2 | green | Two numbers, such as a UV. |
| Vec3 | yellow | Three numbers: a color (RGB), a position or a direction. |
| Vec4 | pink | Four numbers: a color with alpha (RGBA). |
| Any | blue | A number or a vector. The node works on each component, and its output is as wide as its widest input. |

You can wire pins of different sizes together. Studio converts the value:

| From | To | Result |
| --- | --- | --- |
| Number | any vector | The number in every component. |
| any vector | Number | The first component (`x`, or red). |
| Vec2 | Vec3 | `(x, y, 0)` |
| Vec2 | Vec4 | `(x, y, 0, 1)` |
| Vec3 | Vec4 | `(x, y, z, 1)`: an opaque color. |
| Vec4 | Vec3 | `(x, y, z)`: the alpha is dropped. |
| Vec3 or Vec4 | Vec2 | `(x, y)` |

An input with no wire shows an editor for its value: a number field per component, or a color button for color inputs. Some inputs say **auto** instead: they use the part's own value (listed as the default below, such as "the mesh UV" or "the part color") until you click **auto** to type a constant. **×** goes back to auto.

## Output

A graph has exactly one output node. It decides what kind of shader the graph is: SurfaceOutput and UnlitOutput make a surface shader for a Material or a Shadable, PostOutput makes a post shader for a ShaderEffect.

### PostOutput node

Final colour of a post shader used by a ShaderEffect in a PostProcessingVolume. Color replaces the scene colour where Alpha is 1; unconnected Color keeps the scene colour.

| Input | Type | Default |
| --- | --- | --- |
| Color | Vec3 (color) | auto: the scene color |
| Alpha | Number | 1 |

### SurfaceOutput node

Final lit surface. Unconnected inputs use the part and Material values.

| Input | Type | Default |
| --- | --- | --- |
| BaseColor | Vec3 (color) | auto: the part color |
| Alpha | Number | auto: the part's opacity |
| Roughness | Number | auto: the Material's Roughness |
| Metallic | Number | auto: the Material's Metalness |
| Emissive | Vec3 (color) | auto: the Material's emissive light |
| Occlusion | Number | 1 |

### UnlitOutput node

Final colour without lighting.

| Input | Type | Default |
| --- | --- | --- |
| Color | Vec3 (color) | auto: the part color |
| Alpha | Number | auto: the part's opacity |

## Input

### Color node

A constant colour.

| Input | Type | Default |
| --- | --- | --- |
| Value | Vec4 (color) | (1, 1, 1, 1) |

Outputs: Color (Vec4), RGB (Vec3).

### Float node

A constant number.

| Input | Type | Default |
| --- | --- | --- |
| Value | Number | 1 |

Outputs: Value (Number).

### MaterialMaps node

Samples the Material's own maps (ColorMap, NormalMap, RoughnessMap, MetalnessMap, EmissiveMap, OcclusionMap) with its Repeat. A map that isn't set reads as white; Normal reads as straight up. The SurfaceOutput defaults already include these maps.

| Input | Type | Default |
| --- | --- | --- |
| UV | Vec2 | auto: the mesh UV |

Outputs: Color (Vec4), Normal (Vec3), Roughness (Number), Metalness (Number), Emissive (Vec3), Occlusion (Number).

### Parameter node

A value scripts set with SetParameter(Name, value) on the Material or Shadable. Uses Default until set.

Outputs: Value (Number), Vector (Vec3), Color (Vec4).

Settings: Name (text, the name scripts pass to `SetParameter`), Type (Auto / Number / Bool / Vector2 / Vector3 / Color3, the editor the Properties panel shows), Default (four numbers, used until a script sets the parameter).

### PartColor node

The part Color combined with the Material colour (and its ColorMap).

Outputs: Color (Vec3), Alpha (Number).

### Surface node

Roughness, Metalness and Emissive from the Material, with its maps applied.

Outputs: Roughness (Number), Metalness (Number), Emissive (Vec3).

### Texture node

Samples an image. Give it a Name to make it an image parameter: the Properties panel lists it and scripts set it with SetTexture(Name, asset). Path is the optional default image under assets/. Without an image it samples white and HasImage is 0.

| Input | Type | Default |
| --- | --- | --- |
| UV | Vec2 | auto: the mesh UV |

Outputs: Color (Vec4), RGB (Vec3), Alpha (Number), HasImage (Number).

Settings: Name (text; makes the node an image parameter that scripts set with `SetTexture`), Default (an image path under `assets/`, optional).

### Time node

Seconds since start.

Outputs: Time (Number), Sine (Number), Cosine (Number).

### UV node

Mesh texture coordinates.

Outputs: UV (Vec2).

### Vector2 node

A constant 2D vector.

| Input | Type | Default |
| --- | --- | --- |
| Value | Vec2 | (0, 0) |

Outputs: Value (Vec2).

### Vector3 node

A constant 3D vector.

| Input | Type | Default |
| --- | --- | --- |
| Value | Vec3 | (0, 0, 0) |

Outputs: Value (Vec3).

### ViewDirection node

Direction from the surface to the camera.

Outputs: View (Vec3).

### WorldNormal node

Surface normal in world space.

Outputs: Normal (Vec3).

### WorldPosition node

Position of the pixel in the world.

Outputs: Position (Vec3).

## Math

### Absolute node

|In|

| Input | Type | Default |
| --- | --- | --- |
| In | Any | 0 |

Outputs: Out (Any).

### Add node

A + B

| Input | Type | Default |
| --- | --- | --- |
| A | Any | 0 |
| B | Any | 0 |

Outputs: Out (Any).

### Ceiling node

Round up

| Input | Type | Default |
| --- | --- | --- |
| In | Any | 0 |

Outputs: Out (Any).

### Clamp node

Keep In between Min and Max.

| Input | Type | Default |
| --- | --- | --- |
| In | Any | 0 |
| Min | Any | 0 |
| Max | Any | 1 |

Outputs: Out (Any).

### Cosine node

cos(In)

| Input | Type | Default |
| --- | --- | --- |
| In | Any | 0 |

Outputs: Out (Any).

### Divide node

A / B

| Input | Type | Default |
| --- | --- | --- |
| A | Any | 1 |
| B | Any | 1 |

Outputs: Out (Any).

### Floor node

Round down

| Input | Type | Default |
| --- | --- | --- |
| In | Any | 0 |

Outputs: Out (Any).

### Fraction node

Fractional part

| Input | Type | Default |
| --- | --- | --- |
| In | Any | 0 |

Outputs: Out (Any).

### Lerp node

Blend from A to B by T.

| Input | Type | Default |
| --- | --- | --- |
| A | Any | 0 |
| B | Any | 1 |
| T | Any | 0.5 |

Outputs: Out (Any).

### Maximum node

Larger of A and B

| Input | Type | Default |
| --- | --- | --- |
| A | Any | 0 |
| B | Any | 0 |

Outputs: Out (Any).

### Minimum node

Smaller of A and B

| Input | Type | Default |
| --- | --- | --- |
| A | Any | 0 |
| B | Any | 0 |

Outputs: Out (Any).

### Modulo node

Remainder of A / B

| Input | Type | Default |
| --- | --- | --- |
| A | Any | 0 |
| B | Any | 1 |

Outputs: Out (Any).

### Multiply node

A * B

| Input | Type | Default |
| --- | --- | --- |
| A | Any | 1 |
| B | Any | 1 |

Outputs: Out (Any).

### Negate node

-In

| Input | Type | Default |
| --- | --- | --- |
| In | Any | 0 |

Outputs: Out (Any).

### OneMinus node

1 - In

| Input | Type | Default |
| --- | --- | --- |
| In | Any | 0 |

Outputs: Out (Any).

### Power node

A raised to B

| Input | Type | Default |
| --- | --- | --- |
| A | Any | 1 |
| B | Any | 2 |

Outputs: Out (Any).

### Remap node

Map In from one range to another.

| Input | Type | Default |
| --- | --- | --- |
| In | Any | 0.5 |
| InMin | Any | 0 |
| InMax | Any | 1 |
| OutMin | Any | 0 |
| OutMax | Any | 1 |

Outputs: Out (Any).

### Saturate node

Clamp between 0 and 1

| Input | Type | Default |
| --- | --- | --- |
| In | Any | 0 |

Outputs: Out (Any).

### Sine node

sin(In)

| Input | Type | Default |
| --- | --- | --- |
| In | Any | 0 |

Outputs: Out (Any).

### Smoothstep node

Smooth 0 to 1 between Low and High.

| Input | Type | Default |
| --- | --- | --- |
| Low | Any | 0 |
| High | Any | 1 |
| In | Any | 0.5 |

Outputs: Out (Any).

### SquareRoot node

sqrt(In)

| Input | Type | Default |
| --- | --- | --- |
| In | Any | 0 |

Outputs: Out (Any).

### Step node

0 below Edge, 1 above.

| Input | Type | Default |
| --- | --- | --- |
| Edge | Any | 0.5 |
| In | Any | 0 |

Outputs: Out (Any).

### Subtract node

A - B

| Input | Type | Default |
| --- | --- | --- |
| A | Any | 0 |
| B | Any | 0 |

Outputs: Out (Any).

## Vector

### Combine node

Build a vector from channels.

| Input | Type | Default |
| --- | --- | --- |
| R | Number | 0 |
| G | Number | 0 |
| B | Number | 0 |
| A | Number | 1 |

Outputs: RGBA (Vec4), RGB (Vec3), RG (Vec2).

### Cross node

Cross product.

| Input | Type | Default |
| --- | --- | --- |
| A | Vec3 | (1, 0, 0) |
| B | Vec3 | (0, 1, 0) |

Outputs: Out (Vec3).

### Distance node

Distance between two points.

| Input | Type | Default |
| --- | --- | --- |
| A | Vec3 | (0, 0, 0) |
| B | Vec3 | (0, 0, 0) |

Outputs: Out (Number).

### Dot node

Dot product.

| Input | Type | Default |
| --- | --- | --- |
| A | Vec3 | (0, 1, 0) |
| B | Vec3 | (0, 1, 0) |

Outputs: Out (Number).

### Length node

Length of a vector.

| Input | Type | Default |
| --- | --- | --- |
| In | Vec3 | (0, 0, 0) |

Outputs: Out (Number).

### Normalize node

Unit-length vector.

| Input | Type | Default |
| --- | --- | --- |
| In | Vec3 | (0, 1, 0) |

Outputs: Out (Vec3).

### Split node

Separate a vector into channels.

| Input | Type | Default |
| --- | --- | --- |
| In | Vec4 | (0, 0, 0, 0) |

Outputs: R (Number), G (Number), B (Number), A (Number).

## Procedural

### Checker node

Alternating squares.

| Input | Type | Default |
| --- | --- | --- |
| UV | Vec2 | auto: the mesh UV |
| Scale | Number | 8 |

Outputs: Value (Number).

### Fresnel node

Brighter where the surface faces away from the camera.

| Input | Type | Default |
| --- | --- | --- |
| Power | Number | 3 |

Outputs: Value (Number).

### Noise node

Smooth fractal noise.

| Input | Type | Default |
| --- | --- | --- |
| UV | Vec2 | auto: the mesh UV |
| Scale | Number | 8 |
| Octaves | Number | 4 |

Outputs: Value (Number).

### ScrollUV node

Moves texture coordinates over time.

| Input | Type | Default |
| --- | --- | --- |
| UV | Vec2 | auto: the mesh UV |
| Speed | Vec2 | (0.1, 0) |

Outputs: UV (Vec2).

### TilingOffset node

Scales and shifts texture coordinates.

| Input | Type | Default |
| --- | --- | --- |
| UV | Vec2 | auto: the mesh UV |
| Tiling | Vec2 | (1, 1) |
| Offset | Vec2 | (0, 0) |

Outputs: UV (Vec2).

### Voronoi node

Cellular pattern: a random value per cell, the distance to its centre and the distance to its edge.

| Input | Type | Default |
| --- | --- | --- |
| UV | Vec2 | auto: the mesh UV |
| Scale | Number | 6 |

Outputs: Cells (Number), Distance (Number), Edge (Number).

## Color

### Gradient node

Blend between two colours.

| Input | Type | Default |
| --- | --- | --- |
| From | Vec3 (color) | (0, 0, 0) |
| To | Vec3 (color) | (1, 1, 1) |
| T | Number | 0.5 |

Outputs: Color (Vec3).

### Grayscale node

Perceived brightness of a colour.

| Input | Type | Default |
| --- | --- | --- |
| In | Vec3 | (1, 1, 1) |

Outputs: Out (Number).

### Posterize node

Reduce to a number of steps.

| Input | Type | Default |
| --- | --- | --- |
| In | Any | 0.5 |
| Steps | Number | 4 |

Outputs: Out (Any).

## Post

These only work in a graph that ends in a PostOutput node. Anywhere else the graph doesn't compile.

### PixelSize node

Post shaders only: Texel is the size of one pixel in UV units; Resolution is the view size in pixels.

Outputs: Texel (Vec2), Resolution (Vec2).

### SceneColor node

Post shaders only: the rendered scene at a screen UV, moved by Offset pixels. UV defaults to this pixel.

| Input | Type | Default |
| --- | --- | --- |
| UV | Vec2 | auto: this pixel's screen UV |
| Offset | Vec2 | (0, 0) |

Outputs: Color (Vec4), RGB (Vec3).

### SceneDepth node

Post shaders only: distance from the camera in studs at this pixel moved by Offset pixels. The sky is 1000000000.

| Input | Type | Default |
| --- | --- | --- |
| Offset | Vec2 | (0, 0) |

Outputs: Depth (Number).

### SceneNormal node

Post shaders only: world normal of the volume's own surface at this pixel moved by Offset pixels; zero where another object is drawn.

| Input | Type | Default |
| --- | --- | --- |
| Offset | Vec2 | (0, 0) |

Outputs: Normal (Vec3).

### ScreenPosition node

Post shaders only: UV runs 0 to 1 across the view; Pixel is the position in pixels from its top left corner.

Outputs: UV (Vec2), Pixel (Vec2).

### VolumeMask node

Post shaders only: 1 where the pixel moved by Offset pixels shows an object of this volume, 0 elsewhere.

| Input | Type | Default |
| --- | --- | --- |
| Offset | Vec2 | (0, 0) |

Outputs: Mask (Number).

## Edge

These only mean something in a LayerInstance's `EdgeShader`. See [Overlap edges](shaders.md#overlap-edges).

### EdgeBand node

Only meaningful in a LayerInstance EdgeShader: where this pixel sits in the edge band. Distance runs 0 to 1 across the band (0 on the cut-out side, 1 on the base side); Signed is the distance to the region surface in studs (negative inside); Inside is 1 inside the region; CutOut is 1 when the pixel belongs to the cut-out layer; Claim is the default ownership (connect it to Alpha for a plain cut). Outside an EdgeShader every output is 0.

Outputs: Distance (Number), Signed (Number), Inside (Number), CutOut (Number), Claim (Number).

### EdgeRegion node

Only meaningful in a LayerInstance EdgeShader: the cut-out region being drawn. Center and Size are in studs; Shape is 0 for Box, 1 for Sphere, 2 for Cylinder; Local is the pixel position in region space (-0.5 to 0.5 inside); Color and Glow are the layer's EdgeColor and EdgeGlow.

Outputs: Center (Vec3), Size (Vec3), Shape (Number), Local (Vec3), Color (Vec3), Glow (Number).

## Custom nodes

A project can add its own nodes. Each one is a `.shadnode` JSON file directly in `assets/shaders/nodes/` (not in a subfolder). Studio reads them when it opens a shader graph, and the engine reads them when it compiles one. A custom node can't reuse a built-in node's name.

```json
{
  "name": "Stripes",
  "category": "My Nodes",
  "description": "Bands across UV.y: 1 on a stripe, 0 between.",
  "inputs": [
    { "name": "UV", "type": "vec2", "default_expr": "{uv}" },
    { "name": "Count", "type": "float", "default": [8.0] },
    { "name": "Width", "type": "float", "default": [0.5] }
  ],
  "outputs": [
    { "name": "Mask", "type": "float" }
  ],
  "code": "{out.Mask} = step(1.0 - {in.Width}, fract({in.UV}.y * {in.Count}));"
}
```

| Field | Meaning |
| --- | --- |
| `name` | The node's name in the editor. |
| `category` | The group in the **Add Node** list. Defaults to `Custom`. |
| `description` | The hover text. |
| `inputs`, `outputs` | Pins: `name`, `type` (`float`, `vec2`, `vec3`, `vec4` or `dynamic` for Any), optional `default` (a list of numbers), `default_expr` (a built-in value used while the pin shows **auto**) and `color` (`true` for a color button). |
| `code` | WGSL statements. `{in.Name}` is an input's value and `{out.Name}` the output variable to assign. `{uv}`, `{time}`, `{position}`, `{normal}`, `{view}`, `{color}`, `{alpha}`, `{roughness}`, `{metalness}` and `{emissive}` are the same values as the UV, Time, WorldPosition, WorldNormal, ViewDirection, PartColor and Surface nodes. `{type}` is the WGSL type of an Any node's output. |
| `functions` | Optional WGSL functions the code calls. They are added once per shader. |

A file that doesn't parse is skipped without a message, so if a custom node is missing from the **Add Node** list, check its JSON.
