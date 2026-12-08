use super::nodes::{NodeDef, PortDef, ValueType, builtin_nodes};

const CATEGORY_ORDER: [&str; 8] = ["Output", "Input", "Math", "Vector", "Procedural", "Color", "Post", "Edge"];

const INTRO: &str = r#"# Shader graph nodes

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

"#;

const CUSTOM: &str = r#"## Custom nodes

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
"#;

fn type_name(port: &PortDef) -> &'static str {
    match port.value_type {
        ValueType::Float => "Number",
        ValueType::Vec2 => "Vec2",
        ValueType::Vec3 if port.color => "Vec3 (color)",
        ValueType::Vec3 => "Vec3",
        ValueType::Vec4 if port.color => "Vec4 (color)",
        ValueType::Vec4 => "Vec4",
        ValueType::Dynamic => "Any",
    }
}

fn number(value: f32) -> String {
    format!("{value}")
}

fn default_value(def: &NodeDef, port: &PortDef) -> String {
    if let Some(expression) = &port.default_expr {
        let described = match expression.as_str() {
            "{uv}" if def.post => "auto: this pixel's screen UV",
            "{color}" if def.post => "auto: the scene color",
            "{uv}" => "auto: the mesh UV",
            "{color}" => "auto: the part color",
            "{alpha}" => "auto: the part's opacity",
            "{roughness}" => "auto: the Material's Roughness",
            "{metalness}" => "auto: the Material's Metalness",
            "{emissive}" => "auto: the Material's emissive light",
            "{time}" => "auto: the time",
            "{position}" => "auto: the world position",
            "{normal}" => "auto: the world normal",
            "{view}" => "auto: the view direction",
            other => other,
        };
        return described.to_string();
    }
    match port.default.as_slice() {
        [] => String::from("0"),
        [single] => number(*single),
        values => format!("({})", values.iter().map(|value| number(*value)).collect::<Vec<_>>().join(", ")),
    }
}

fn settings(def: &NodeDef) -> Option<&'static str> {
    if def.texture {
        return Some("Settings: Name (text; makes the node an image parameter that scripts set with `SetTexture`), Default (an image path under `assets/`, optional).");
    }
    if def.parameter {
        return Some("Settings: Name (text, the name scripts pass to `SetParameter`), Type (Auto / Number / Bool / Vector2 / Vector3 / Color3, the editor the Properties panel shows), Default (four numbers, used until a script sets the parameter).");
    }
    None
}

fn node_section(def: &NodeDef, out: &mut String) {
    out.push_str(&format!("### {} node\n\n", def.name));
    if !def.description.is_empty() {
        out.push_str(&def.description);
        out.push_str("\n\n");
    }
    if !def.inputs.is_empty() {
        out.push_str("| Input | Type | Default |\n| --- | --- | --- |\n");
        for input in &def.inputs {
            out.push_str(&format!("| {} | {} | {} |\n", input.name, type_name(input), default_value(def, input)));
        }
        out.push('\n');
    }
    if !def.outputs.is_empty() {
        let outputs: Vec<String> = def.outputs.iter().map(|output| format!("{} ({})", output.name, type_name(output))).collect();
        out.push_str(&format!("Outputs: {}.\n\n", outputs.join(", ")));
    }
    if let Some(settings) = settings(def) {
        out.push_str(settings);
        out.push_str("\n\n");
    }
}

fn category_note(category: &str) -> Option<&'static str> {
    match category {
        "Output" => Some("A graph has exactly one output node. It decides what kind of shader the graph is: SurfaceOutput and UnlitOutput make a surface shader for a Material or a Shadable, PostOutput makes a post shader for a ShaderEffect."),
        "Post" => Some("These only work in a graph that ends in a PostOutput node. Anywhere else the graph doesn't compile."),
        "Edge" => Some("These only mean something in a LayerInstance's `EdgeShader`. See [Overlap edges](shaders.md#overlap-edges)."),
        _ => None,
    }
}

pub fn node_reference() -> String {
    let nodes = builtin_nodes();
    let mut categories: Vec<&str> = CATEGORY_ORDER.to_vec();
    for node in &nodes {
        if !categories.contains(&node.category.as_str()) {
            categories.push(&node.category);
        }
    }
    let mut out = String::from(INTRO);
    for category in categories {
        let mut members: Vec<&NodeDef> = nodes.iter().filter(|node| node.category == category).collect();
        if members.is_empty() {
            continue;
        }
        members.sort_by(|a, b| a.name.cmp(&b.name));
        out.push_str(&format!("## {category}\n\n"));
        if let Some(note) = category_note(category) {
            out.push_str(note);
            out.push_str("\n\n");
        }
        for def in members {
            node_section(def, &mut out);
        }
    }
    out.push_str(CUSTOM);
    out
}
