use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

use super::graph::NODE_EXTENSION;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ValueType {
    Float,
    Vec2,
    Vec3,
    Vec4,
    Dynamic,
}

impl ValueType {
    pub fn dimension(self) -> usize {
        match self {
            ValueType::Float | ValueType::Dynamic => 1,
            ValueType::Vec2 => 2,
            ValueType::Vec3 => 3,
            ValueType::Vec4 => 4,
        }
    }

    pub fn from_dimension(dimension: usize) -> Self {
        match dimension {
            0 | 1 => ValueType::Float,
            2 => ValueType::Vec2,
            3 => ValueType::Vec3,
            _ => ValueType::Vec4,
        }
    }

    pub fn wgsl(self) -> &'static str {
        match self {
            ValueType::Float | ValueType::Dynamic => "f32",
            ValueType::Vec2 => "vec2<f32>",
            ValueType::Vec3 => "vec3<f32>",
            ValueType::Vec4 => "vec4<f32>",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct PortDef {
    pub name: String,
    #[serde(rename = "type")]
    pub value_type: ValueType,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub default: Vec<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_expr: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub color: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct NodeDef {
    pub name: String,
    #[serde(default = "custom_category")]
    pub category: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub inputs: Vec<PortDef>,
    #[serde(default)]
    pub outputs: Vec<PortDef>,
    pub code: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub functions: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub texture: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub output: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unlit: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub parameter: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub post: bool,
}

fn custom_category() -> String {
    String::from("Custom")
}

impl NodeDef {
    pub fn input(&self, name: &str) -> Option<&PortDef> {
        self.inputs.iter().find(|port| port.name == name)
    }

    pub fn output_port(&self, name: &str) -> Option<&PortDef> {
        self.outputs.iter().find(|port| port.name == name)
    }

    pub fn is_dynamic(&self) -> bool {
        self.inputs.iter().chain(&self.outputs).any(|port| port.value_type == ValueType::Dynamic)
    }
}

use ValueType::{Dynamic as D, Float as F, Vec2 as V2, Vec3 as V3, Vec4 as V4};

type In<'a> = (&'a str, ValueType, &'a [f32]);

fn port(name: &str, value_type: ValueType, default: &[f32]) -> PortDef {
    PortDef { name: name.to_string(), value_type, default: default.to_vec(), default_expr: None, color: false }
}

fn node(name: &str, category: &str, description: &str, inputs: &[In], outputs: &[(&str, ValueType)], code: &str) -> NodeDef {
    NodeDef {
        name: name.to_string(),
        category: category.to_string(),
        description: description.to_string(),
        inputs: inputs.iter().map(|(name, value_type, default)| port(name, *value_type, default)).collect(),
        outputs: outputs.iter().map(|(name, value_type)| port(name, *value_type, &[])).collect(),
        code: code.to_string(),
        functions: String::new(),
        texture: false,
        output: false,
        unlit: false,
        parameter: false,
        post: false,
    }
}

fn with_expr(mut def: NodeDef, input: &str, expression: &str) -> NodeDef {
    if let Some(port) = def.inputs.iter_mut().find(|port| port.name == input) {
        port.default_expr = Some(expression.to_string());
    }
    def
}

fn with_color(mut def: NodeDef, ports: &[&str]) -> NodeDef {
    for port in def.inputs.iter_mut().chain(def.outputs.iter_mut()) {
        if ports.contains(&port.name.as_str()) {
            port.color = true;
        }
    }
    def
}

fn post_node(def: NodeDef) -> NodeDef {
    NodeDef { post: true, ..def }
}

fn unary(name: &str, description: &str, expression: &str) -> NodeDef {
    node(name, "Math", description, &[("In", D, &[0.0])], &[("Out", D)], &format!("{{out.Out}} = {expression};"))
}

fn binary(name: &str, description: &str, expression: &str, a: f32, b: f32) -> NodeDef {
    node(name, "Math", description, &[("A", D, &[a]), ("B", D, &[b])], &[("Out", D)], &format!("{{out.Out}} = {expression};"))
}

pub const HELPERS: &str = r#"
struct EdgeInfo {
    distance: f32,
    signed: f32,
    inside: f32,
    cut_out: f32,
    claim: f32,
    center: vec3<f32>,
    size: vec3<f32>,
    shape: f32,
    local: vec3<f32>,
    color: vec3<f32>,
    glow: f32,
};

var<private> shade_edge: EdgeInfo;

fn edge_info() -> EdgeInfo {
    return shade_edge;
}

fn shade_hash2(p: vec2<f32>) -> f32 {
    var q = fract(vec3<f32>(p.x, p.y, p.x) * 0.1031);
    q += dot(q, q.yzx + 33.33);
    return fract((q.x + q.y) * q.z);
}

fn shade_hash22(p: vec2<f32>) -> vec2<f32> {
    var q = fract(vec3<f32>(p.x, p.y, p.x) * vec3<f32>(0.1031, 0.1030, 0.0973));
    q += dot(q, q.yzx + 33.33);
    return fract((q.xx + q.yz) * q.zy);
}

fn shade_noise(p: vec2<f32>) -> f32 {
    let cell = floor(p);
    let local = fract(p);
    let blend = local * local * (3.0 - 2.0 * local);
    let a = shade_hash2(cell);
    let b = shade_hash2(cell + vec2<f32>(1.0, 0.0));
    let c = shade_hash2(cell + vec2<f32>(0.0, 1.0));
    let d = shade_hash2(cell + vec2<f32>(1.0, 1.0));
    return mix(mix(a, b, blend.x), mix(c, d, blend.x), blend.y);
}

fn shade_fbm(p: vec2<f32>, octaves: i32) -> f32 {
    var total = 0.0;
    var amplitude = 0.5;
    var point = p;
    for (var octave = 0; octave < octaves; octave++) {
        total += amplitude * shade_noise(point);
        point = point * 2.03 + vec2<f32>(17.1, 9.2);
        amplitude *= 0.5;
    }
    return total;
}

fn shade_hash3(p: vec3<f32>) -> f32 {
    var q = fract(p * 0.1031);
    q += dot(q, q.zyx + 31.32);
    return fract((q.x + q.y) * q.z);
}

fn shade_noise3(p: vec3<f32>) -> f32 {
    let cell = floor(p);
    let local = fract(p);
    let blend = local * local * (3.0 - 2.0 * local);
    let a = mix(shade_hash3(cell), shade_hash3(cell + vec3<f32>(1.0, 0.0, 0.0)), blend.x);
    let b = mix(shade_hash3(cell + vec3<f32>(0.0, 1.0, 0.0)), shade_hash3(cell + vec3<f32>(1.0, 1.0, 0.0)), blend.x);
    let c = mix(shade_hash3(cell + vec3<f32>(0.0, 0.0, 1.0)), shade_hash3(cell + vec3<f32>(1.0, 0.0, 1.0)), blend.x);
    let d = mix(shade_hash3(cell + vec3<f32>(0.0, 1.0, 1.0)), shade_hash3(cell + vec3<f32>(1.0, 1.0, 1.0)), blend.x);
    return mix(mix(a, b, blend.y), mix(c, d, blend.y), blend.z);
}

fn shade_fbm3(p: vec3<f32>, octaves: i32) -> f32 {
    var total = 0.0;
    var amplitude = 0.5;
    var point = p;
    for (var octave = 0; octave < octaves; octave++) {
        total += amplitude * shade_noise3(point);
        point = point * 2.03 + vec3<f32>(17.1, 9.2, 4.7);
        amplitude *= 0.5;
    }
    return total;
}

fn shade_flipbook(uv: vec2<f32>, columns: f32, rows: f32, frame: f32) -> vec2<f32> {
    let count = max(columns * rows, 1.0);
    let index = floor(frame - floor(frame / count) * count);
    let cell = vec2<f32>(index - floor(index / columns) * columns, floor(index / columns));
    return (cell + fract(uv)) / vec2<f32>(columns, rows);
}

fn shade_voronoi(p: vec2<f32>) -> vec3<f32> {
    let cell = floor(p);
    let local = fract(p);
    var nearest = 8.0;
    var second = 8.0;
    var identity = 0.0;
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            let offset = vec2<f32>(f32(x), f32(y));
            let point = shade_hash22(cell + offset);
            let distance = length(offset + point - local);
            if (distance < nearest) {
                second = nearest;
                nearest = distance;
                identity = shade_hash2(cell + offset);
            } else if (distance < second) {
                second = distance;
            }
        }
    }
    return vec3<f32>(identity, nearest, second - nearest);
}
"#;

pub fn builtin_nodes() -> Vec<NodeDef> {
    let surface = NodeDef {
        output: true,
        ..node(
            "SurfaceOutput",
            "Output",
            "Final lit surface. Unconnected inputs use the part and Material values.",
            &[
                ("BaseColor", V3, &[]),
                ("Alpha", F, &[]),
                ("Roughness", F, &[]),
                ("Metallic", F, &[]),
                ("Emissive", V3, &[]),
                ("Occlusion", F, &[1.0]),
            ],
            &[],
            "",
        )
    };
    let surface = with_expr(surface, "BaseColor", "{color}");
    let surface = with_expr(surface, "Alpha", "{alpha}");
    let surface = with_expr(surface, "Roughness", "{roughness}");
    let surface = with_expr(surface, "Metallic", "{metalness}");
    let surface = with_expr(surface, "Emissive", "{emissive}");
    let surface = with_color(surface, &["BaseColor", "Emissive"]);
    let unlit = NodeDef {
        output: true,
        unlit: true,
        ..node("UnlitOutput", "Output", "Final colour without lighting.", &[("Color", V3, &[]), ("Alpha", F, &[])], &[], "")
    };
    let unlit = with_color(with_expr(with_expr(unlit, "Color", "{color}"), "Alpha", "{alpha}"), &["Color"]);
    let texture = NodeDef {
        texture: true,
        ..with_expr(
            node(
                "Texture",
                "Input",
                "Samples an image. Give it a Name to make it an image parameter: the Properties panel lists it and scripts set it with SetTexture(Name, asset). Path is the optional default image under assets/. Without an image it samples white and HasImage is 0.",
                &[("UV", V2, &[])],
                &[("Color", V4), ("RGB", V3), ("Alpha", F), ("HasImage", F)],
                "let sample = textureSample({texture}, {sampler}, {in.UV});\n{out.Color} = sample;\n{out.RGB} = sample.rgb;\n{out.Alpha} = sample.a;\n{out.HasImage} = select(0.0, 1.0, shade_has_texture({slot}u));",
            ),
            "UV",
            "{uv}",
        )
    };
    let parameter = NodeDef {
        parameter: true,
        ..node(
            "Parameter",
            "Input",
            "A value scripts set with SetParameter(Name, value) on the Material or Shadable. Uses Default until set.",
            &[],
            &[("Value", F), ("Vector", V3), ("Color", V4)],
            "{out.Value} = {parameter}.x;\n{out.Vector} = {parameter}.xyz;\n{out.Color} = {parameter};",
        )
    };
    let post_output = NodeDef {
        output: true,
        post: true,
        ..node(
            "PostOutput",
            "Output",
            "Final colour of a post shader used by a ShaderEffect in a PostProcessingVolume. Color replaces the scene colour where Alpha is 1; unconnected Color keeps the scene colour.",
            &[("Color", V3, &[]), ("Alpha", F, &[1.0])],
            &[],
            "",
        )
    };
    let post_output = with_color(with_expr(post_output, "Color", "{color}"), &["Color"]);
    let scene_color = post_node(with_expr(
        node(
            "SceneColor",
            "Post",
            "Post shaders only: the rendered scene at a screen UV, moved by Offset pixels. UV defaults to this pixel.",
            &[("UV", V2, &[]), ("Offset", V2, &[0.0, 0.0])],
            &[("Color", V4), ("RGB", V3)],
            "let sample = scene_color({in.UV} + {in.Offset} * shade_post_texel());\n{out.Color} = sample;\n{out.RGB} = sample.rgb;",
        ),
        "UV",
        "{uv}",
    ));
    vec![
        surface,
        unlit,
        post_output,
        scene_color,
        post_node(node(
            "SceneDepth",
            "Post",
            "Post shaders only: distance from the camera in studs at this pixel moved by Offset pixels. The sky is 1000000000.",
            &[("Offset", V2, &[0.0, 0.0])],
            &[("Depth", F)],
            "{out.Depth} = scene_depth_at({in.Offset});",
        )),
        post_node(node(
            "SceneNormal",
            "Post",
            "Post shaders only: world normal of the volume's own surface at this pixel moved by Offset pixels; zero where another object is drawn.",
            &[("Offset", V2, &[0.0, 0.0])],
            &[("Normal", V3)],
            "{out.Normal} = scene_normal_at({in.Offset});",
        )),
        post_node(node(
            "VolumeMask",
            "Post",
            "Post shaders only: 1 where the pixel moved by Offset pixels shows an object of this volume, 0 elsewhere.",
            &[("Offset", V2, &[0.0, 0.0])],
            &[("Mask", F)],
            "{out.Mask} = volume_mask_at({in.Offset});",
        )),
        post_node(node(
            "ScreenPosition",
            "Post",
            "Post shaders only: UV runs 0 to 1 across the view; Pixel is the position in pixels from its top left corner.",
            &[],
            &[("UV", V2), ("Pixel", V2)],
            "{out.UV} = shade_post_uv();\n{out.Pixel} = shade_post_pixel_position();",
        )),
        post_node(node(
            "PixelSize",
            "Post",
            "Post shaders only: Texel is the size of one pixel in UV units; Resolution is the view size in pixels.",
            &[],
            &[("Texel", V2), ("Resolution", V2)],
            "{out.Texel} = shade_post_texel();\n{out.Resolution} = shade_post_resolution();",
        )),
        parameter,
        node("Float", "Input", "A constant number.", &[("Value", F, &[1.0])], &[("Value", F)], "{out.Value} = {in.Value};"),
        node("Vector2", "Input", "A constant 2D vector.", &[("Value", V2, &[0.0, 0.0])], &[("Value", V2)], "{out.Value} = {in.Value};"),
        node("Vector3", "Input", "A constant 3D vector.", &[("Value", V3, &[0.0, 0.0, 0.0])], &[("Value", V3)], "{out.Value} = {in.Value};"),
        with_color(
            node(
                "Color",
                "Input",
                "A constant colour.",
                &[("Value", V4, &[1.0, 1.0, 1.0, 1.0])],
                &[("Color", V4), ("RGB", V3)],
                "{out.Color} = {in.Value};\n{out.RGB} = {in.Value}.rgb;",
            ),
            &["Value"],
        ),
        node("Time", "Input", "Seconds since start.", &[], &[("Time", F), ("Sine", F), ("Cosine", F)], "{out.Time} = {time};\n{out.Sine} = sin({time});\n{out.Cosine} = cos({time});"),
        node("UV", "Input", "Mesh texture coordinates.", &[], &[("UV", V2)], "{out.UV} = {uv};"),
        node("WorldPosition", "Input", "Position of the pixel in the world.", &[], &[("Position", V3)], "{out.Position} = {position};"),
        node("WorldNormal", "Input", "Surface normal in world space.", &[], &[("Normal", V3)], "{out.Normal} = {normal};"),
        node("ViewDirection", "Input", "Direction from the surface to the camera.", &[], &[("View", V3)], "{out.View} = {view};"),
        node("PartColor", "Input", "The part Color combined with the Material colour (and its ColorMap).", &[], &[("Color", V3), ("Alpha", F)], "{out.Color} = {color};\n{out.Alpha} = {alpha};"),
        node(
            "Surface",
            "Input",
            "Roughness, Metalness and Emissive from the Material, with its maps applied.",
            &[],
            &[("Roughness", F), ("Metalness", F), ("Emissive", V3)],
            "{out.Roughness} = {roughness};\n{out.Metalness} = {metalness};\n{out.Emissive} = {emissive};",
        ),
        with_expr(
            node(
                "MaterialMaps",
                "Input",
                "Samples the Material's own maps (ColorMap, NormalMap, RoughnessMap, MetalnessMap, EmissiveMap, OcclusionMap) with its Repeat. A map that isn't set reads as white; Normal reads as straight up. The SurfaceOutput defaults already include these maps.",
                &[("UV", V2, &[])],
                &[("Color", V4), ("Normal", V3), ("Roughness", F), ("Metalness", F), ("Emissive", V3), ("Occlusion", F)],
                "{out.Color} = shade_material_map(0u, {in.UV});\n{out.Normal} = select(vec3<f32>(0.0, 0.0, 1.0), shade_material_map(1u, {in.UV}).rgb * 2.0 - 1.0, shade_has_material_map(1u));\nlet shade_surface_map = shade_material_map(2u, {in.UV});\n{out.Roughness} = shade_surface_map.g;\n{out.Metalness} = shade_surface_map.b;\n{out.Emissive} = shade_material_map(3u, {in.UV}).rgb;\n{out.Occlusion} = shade_material_map(4u, {in.UV}).r;",
            ),
            "UV",
            "{uv}",
        ),
        texture,
        binary("Add", "A + B", "{in.A} + {in.B}", 0.0, 0.0),
        binary("Subtract", "A - B", "{in.A} - {in.B}", 0.0, 0.0),
        binary("Multiply", "A * B", "{in.A} * {in.B}", 1.0, 1.0),
        binary("Divide", "A / B", "{in.A} / {in.B}", 1.0, 1.0),
        binary("Minimum", "Smaller of A and B", "min({in.A}, {in.B})", 0.0, 0.0),
        binary("Maximum", "Larger of A and B", "max({in.A}, {in.B})", 0.0, 0.0),
        binary("Power", "A raised to B", "pow(max({in.A}, {type}(0.0)), {in.B})", 1.0, 2.0),
        binary("Modulo", "Remainder of A / B", "{in.A} - {in.B} * floor({in.A} / {in.B})", 0.0, 1.0),
        unary("OneMinus", "1 - In", "{type}(1.0) - {in.In}"),
        unary("Negate", "-In", "-{in.In}"),
        unary("Absolute", "|In|", "abs({in.In})"),
        unary("Floor", "Round down", "floor({in.In})"),
        unary("Ceiling", "Round up", "ceil({in.In})"),
        unary("Fraction", "Fractional part", "fract({in.In})"),
        unary("Sine", "sin(In)", "sin({in.In})"),
        unary("Cosine", "cos(In)", "cos({in.In})"),
        unary("SquareRoot", "sqrt(In)", "sqrt(max({in.In}, {type}(0.0)))"),
        unary("Saturate", "Clamp between 0 and 1", "clamp({in.In}, {type}(0.0), {type}(1.0))"),
        node(
            "Lerp",
            "Math",
            "Blend from A to B by T.",
            &[("A", D, &[0.0]), ("B", D, &[1.0]), ("T", D, &[0.5])],
            &[("Out", D)],
            "{out.Out} = mix({in.A}, {in.B}, {in.T});",
        ),
        node(
            "Clamp",
            "Math",
            "Keep In between Min and Max.",
            &[("In", D, &[0.0]), ("Min", D, &[0.0]), ("Max", D, &[1.0])],
            &[("Out", D)],
            "{out.Out} = clamp({in.In}, {in.Min}, {in.Max});",
        ),
        node("Step", "Math", "0 below Edge, 1 above.", &[("Edge", D, &[0.5]), ("In", D, &[0.0])], &[("Out", D)], "{out.Out} = step({in.Edge}, {in.In});"),
        node(
            "Smoothstep",
            "Math",
            "Smooth 0 to 1 between Low and High.",
            &[("Low", D, &[0.0]), ("High", D, &[1.0]), ("In", D, &[0.5])],
            &[("Out", D)],
            "{out.Out} = smoothstep({in.Low}, {in.High}, {in.In});",
        ),
        node(
            "Remap",
            "Math",
            "Map In from one range to another.",
            &[("In", D, &[0.5]), ("InMin", D, &[0.0]), ("InMax", D, &[1.0]), ("OutMin", D, &[0.0]), ("OutMax", D, &[1.0])],
            &[("Out", D)],
            "{out.Out} = {in.OutMin} + ({in.In} - {in.InMin}) / ({in.InMax} - {in.InMin}) * ({in.OutMax} - {in.OutMin});",
        ),
        node("Dot", "Vector", "Dot product.", &[("A", V3, &[0.0, 1.0, 0.0]), ("B", V3, &[0.0, 1.0, 0.0])], &[("Out", F)], "{out.Out} = dot({in.A}, {in.B});"),
        node("Cross", "Vector", "Cross product.", &[("A", V3, &[1.0, 0.0, 0.0]), ("B", V3, &[0.0, 1.0, 0.0])], &[("Out", V3)], "{out.Out} = cross({in.A}, {in.B});"),
        node("Length", "Vector", "Length of a vector.", &[("In", V3, &[0.0, 0.0, 0.0])], &[("Out", F)], "{out.Out} = length({in.In});"),
        node("Distance", "Vector", "Distance between two points.", &[("A", V3, &[0.0, 0.0, 0.0]), ("B", V3, &[0.0, 0.0, 0.0])], &[("Out", F)], "{out.Out} = distance({in.A}, {in.B});"),
        node("Normalize", "Vector", "Unit-length vector.", &[("In", V3, &[0.0, 1.0, 0.0])], &[("Out", V3)], "{out.Out} = normalize({in.In});"),
        node(
            "Split",
            "Vector",
            "Separate a vector into channels.",
            &[("In", V4, &[0.0, 0.0, 0.0, 0.0])],
            &[("R", F), ("G", F), ("B", F), ("A", F)],
            "{out.R} = {in.In}.x;\n{out.G} = {in.In}.y;\n{out.B} = {in.In}.z;\n{out.A} = {in.In}.w;",
        ),
        node(
            "Combine",
            "Vector",
            "Build a vector from channels.",
            &[("R", F, &[0.0]), ("G", F, &[0.0]), ("B", F, &[0.0]), ("A", F, &[1.0])],
            &[("RGBA", V4), ("RGB", V3), ("RG", V2)],
            "{out.RGBA} = vec4<f32>({in.R}, {in.G}, {in.B}, {in.A});\n{out.RGB} = vec3<f32>({in.R}, {in.G}, {in.B});\n{out.RG} = vec2<f32>({in.R}, {in.G});",
        ),
        with_expr(
            node(
                "Noise",
                "Procedural",
                "Smooth fractal noise.",
                &[("UV", V2, &[]), ("Scale", F, &[8.0]), ("Octaves", F, &[4.0])],
                &[("Value", F)],
                "{out.Value} = shade_fbm({in.UV} * {in.Scale}, i32(clamp({in.Octaves}, 1.0, 8.0)));",
            ),
            "UV",
            "{uv}",
        ),
        with_expr(
            node(
                "Voronoi",
                "Procedural",
                "Cellular pattern: a random value per cell, the distance to its centre and the distance to its edge.",
                &[("UV", V2, &[]), ("Scale", F, &[6.0])],
                &[("Cells", F), ("Distance", F), ("Edge", F)],
                "let cells = shade_voronoi({in.UV} * {in.Scale});\n{out.Cells} = cells.x;\n{out.Distance} = cells.y;\n{out.Edge} = cells.z;",
            ),
            "UV",
            "{uv}",
        ),
        with_expr(
            node(
                "Checker",
                "Procedural",
                "Alternating squares.",
                &[("UV", V2, &[]), ("Scale", F, &[8.0])],
                &[("Value", F)],
                "let cell = floor({in.UV} * {in.Scale});\n{out.Value} = abs(cell.x + cell.y) % 2.0;",
            ),
            "UV",
            "{uv}",
        ),
        node(
            "Fresnel",
            "Procedural",
            "Brighter where the surface faces away from the camera.",
            &[("Power", F, &[3.0])],
            &[("Value", F)],
            "{out.Value} = pow(1.0 - clamp(dot({normal}, {view}), 0.0, 1.0), max({in.Power}, 0.0001));",
        ),
        with_expr(
            node(
                "ScrollUV",
                "Procedural",
                "Moves texture coordinates over time.",
                &[("UV", V2, &[]), ("Speed", V2, &[0.1, 0.0])],
                &[("UV", V2)],
                "{out.UV} = {in.UV} + {in.Speed} * {time};",
            ),
            "UV",
            "{uv}",
        ),
        with_expr(
            node(
                "TilingOffset",
                "Procedural",
                "Scales and shifts texture coordinates.",
                &[("UV", V2, &[]), ("Tiling", V2, &[1.0, 1.0]), ("Offset", V2, &[0.0, 0.0])],
                &[("UV", V2)],
                "{out.UV} = {in.UV} * {in.Tiling} + {in.Offset};",
            ),
            "UV",
            "{uv}",
        ),
        node("Grayscale", "Color", "Perceived brightness of a colour.", &[("In", V3, &[1.0, 1.0, 1.0])], &[("Out", F)], "{out.Out} = dot({in.In}, vec3<f32>(0.2126, 0.7152, 0.0722));"),
        node(
            "Posterize",
            "Color",
            "Reduce to a number of steps.",
            &[("In", D, &[0.5]), ("Steps", F, &[4.0])],
            &[("Out", D)],
            "{out.Out} = floor({in.In} * {in.Steps}) / max({in.Steps}, 1.0);",
        ),
        node(
            "EdgeBand",
            "Edge",
            "Only meaningful in a LayerInstance EdgeShader: where this pixel sits in the edge band. Distance runs 0 to 1 across the band (0 on the cut-out side, 1 on the base side); Signed is the distance to the region surface in studs (negative inside); Inside is 1 inside the region; CutOut is 1 when the pixel belongs to the cut-out layer; Claim is the default ownership (connect it to Alpha for a plain cut). Outside an EdgeShader every output is 0.",
            &[],
            &[("Distance", F), ("Signed", F), ("Inside", F), ("CutOut", F), ("Claim", F)],
            "{out.Distance} = shade_edge.distance;\n{out.Signed} = shade_edge.signed;\n{out.Inside} = shade_edge.inside;\n{out.CutOut} = shade_edge.cut_out;\n{out.Claim} = shade_edge.claim;",
        ),
        node(
            "EdgeRegion",
            "Edge",
            "Only meaningful in a LayerInstance EdgeShader: the cut-out region being drawn. Center and Size are in studs; Shape is 0 for Box, 1 for Sphere, 2 for Cylinder; Local is the pixel position in region space (-0.5 to 0.5 inside); Color and Glow are the layer's EdgeColor and EdgeGlow.",
            &[],
            &[("Center", V3), ("Size", V3), ("Shape", F), ("Local", V3), ("Color", V3), ("Glow", F)],
            "{out.Center} = shade_edge.center;\n{out.Size} = shade_edge.size;\n{out.Shape} = shade_edge.shape;\n{out.Local} = shade_edge.local;\n{out.Color} = shade_edge.color;\n{out.Glow} = shade_edge.glow;",
        ),
        with_color(
            node(
                "Gradient",
                "Color",
                "Blend between two colours.",
                &[("From", V3, &[0.0, 0.0, 0.0]), ("To", V3, &[1.0, 1.0, 1.0]), ("T", F, &[0.5])],
                &[("Color", V3)],
                "{out.Color} = mix({in.From}, {in.To}, clamp({in.T}, 0.0, 1.0));",
            ),
            &["From", "To"],
        ),
    ]
}

#[derive(Clone, Debug)]
pub struct NodeLibrary {
    nodes: BTreeMap<String, NodeDef>,
}

impl Default for NodeLibrary {
    fn default() -> Self {
        Self::builtin()
    }
}

impl NodeLibrary {
    pub fn builtin() -> Self {
        Self { nodes: builtin_nodes().into_iter().map(|node| (node.name.clone(), node)).collect() }
    }

    pub fn get(&self, name: &str) -> Option<&NodeDef> {
        self.nodes.get(name)
    }

    pub fn all(&self) -> impl Iterator<Item = &NodeDef> {
        self.nodes.values()
    }

    pub fn categories(&self) -> Vec<String> {
        let mut categories: Vec<String> = self.nodes.values().map(|node| node.category.clone()).collect();
        categories.sort();
        categories.dedup();
        categories
    }

    pub fn insert(&mut self, node: NodeDef) {
        self.nodes.insert(node.name.clone(), node);
    }

    pub fn load_custom(&mut self, folder: &Path) -> Vec<String> {
        let mut problems = Vec::new();
        let paths: Vec<std::path::PathBuf> = match crate::pack::files_under(folder) {
            Some(files) => files.iter().filter(|file| !file.contains('/')).map(|file| folder.join(file)).collect(),
            None => match std::fs::read_dir(folder) {
                Ok(entries) => entries.flatten().map(|entry| entry.path()).collect(),
                Err(_) => return problems,
            },
        };
        for path in paths {
            if path.extension().and_then(|extension| extension.to_str()) != Some(NODE_EXTENSION) {
                continue;
            }
            match crate::pack::read(&path).map_err(|error| error.to_string()).and_then(|bytes| {
                serde_json::from_slice::<NodeDef>(&bytes).map_err(|error| error.to_string())
            }) {
                Ok(node) if self.nodes.get(&node.name).is_some_and(|existing| existing.category != "Custom") => {
                    problems.push(format!("{}: {} is a built-in node name", path.display(), node.name));
                }
                Ok(node) => self.insert(node),
                Err(error) => problems.push(format!("{}: {error}", path.display())),
            }
        }
        problems
    }
}
