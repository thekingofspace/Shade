use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};

use super::graph::{GraphNode, ShaderGraph, ShaderTarget};
use super::nodes::{HELPERS, NodeDef, NodeLibrary, PortDef, ValueType};
use super::parameters::{MAX_PARAMETERS, ParameterKind};

pub const MAX_TEXTURES: usize = 4;

#[derive(Clone, Debug, PartialEq)]
pub struct CompiledShader {
    pub source: String,
    pub ui_source: String,
    pub medium_source: String,
    pub medium_ui_source: String,
    pub textures: Vec<String>,
    pub texture_names: Vec<String>,
    pub parameters: Vec<(String, [f32; 4])>,
    pub parameter_kinds: Vec<ParameterKind>,
    pub id: u64,
    pub unlit: bool,
    pub transparent: bool,
    pub edge_source: String,
    pub edge_helpers: Vec<String>,
    pub edge_graph: bool,
    pub post_source: String,
}

struct Context<'a> {
    graph: &'a ShaderGraph,
    library: &'a NodeLibrary,
    types: HashMap<u32, ValueType>,
    textures: Vec<String>,
    texture_names: Vec<String>,
    texture_slots: HashMap<u32, usize>,
    parameters: Vec<(String, [f32; 4])>,
    kinds: HashMap<String, ParameterKind>,
}

pub const PARAMETER_NAME: &str = "Name";
pub const PARAMETER_TYPE: &str = "Type";
pub const TEXTURE_NAME: &str = "Name";
pub const PARAMETER_DEFAULT: &str = "Default";

fn parameter_kinds(parameters: &[(String, [f32; 4])], kinds: &HashMap<String, ParameterKind>) -> Vec<ParameterKind> {
    parameters.iter().map(|(name, default)| kinds.get(name).copied().unwrap_or_else(|| ParameterKind::infer_from_default(name, *default))).collect()
}

fn pad(values: &[f32]) -> [f32; 4] {
    let mut padded = [0.0; 4];
    for (slot, value) in padded.iter_mut().zip(values) {
        *slot = if value.is_finite() { *value } else { 0.0 };
    }
    padded
}

fn parameter_slot(parameters: &mut Vec<(String, [f32; 4])>, name: &str, default: Option<[f32; 4]>) -> Result<usize, String> {
    if let Some(slot) = parameters.iter().position(|(existing, _)| existing == name) {
        if let Some(default) = default {
            parameters[slot].1 = default;
        }
        return Ok(slot);
    }
    if parameters.len() >= MAX_PARAMETERS {
        return Err(format!("A shader can use at most {MAX_PARAMETERS} parameters"));
    }
    parameters.push((name.to_string(), default.unwrap_or([0.0; 4])));
    Ok(parameters.len() - 1)
}

fn float(value: f32) -> String {
    if !value.is_finite() {
        return String::from("0.0");
    }
    let text = format!("{value:?}");
    if text.contains('.') || text.contains('e') { text } else { format!("{text}.0") }
}

fn literal(values: &[f32], value_type: ValueType) -> String {
    let dimension = value_type.dimension();
    let component = |index: usize| values.get(index).copied().or_else(|| (values.len() == 1).then(|| values[0])).unwrap_or(0.0);
    if dimension == 1 {
        return format!("f32({})", float(component(0)));
    }
    let parts: Vec<String> = (0..dimension)
        .map(|index| if index == 3 && values.len() < 4 && values.len() != 1 { String::from("1.0") } else { float(component(index)) })
        .collect();
    format!("{}({})", value_type.wgsl(), parts.join(", "))
}

pub fn convert(expression: &str, from: ValueType, to: ValueType) -> String {
    let (from, to) = (from.dimension(), to.dimension());
    if from == to {
        return expression.to_string();
    }
    match (from, to) {
        (1, n) => format!("{}({expression})", ValueType::from_dimension(n).wgsl()),
        (_, 1) => format!("({expression}).x"),
        (2, 3) => format!("vec3<f32>({expression}, 0.0)"),
        (2, 4) => format!("vec4<f32>({expression}, 0.0, 1.0)"),
        (3, 4) => format!("vec4<f32>({expression}, 1.0)"),
        (4, 3) => format!("({expression}).xyz"),
        (_, 2) => format!("({expression}).xy"),
        _ => expression.to_string(),
    }
}

fn variable(node: u32, port: &str) -> String {
    format!("n{node}_{}", port.chars().filter(char::is_ascii_alphanumeric).collect::<String>())
}

impl<'a> Context<'a> {
    fn definition(&self, node: &GraphNode) -> Result<&'a NodeDef, String> {
        self.library.get(&node.kind).ok_or_else(|| format!("Unknown node type {}", node.kind))
    }

    fn port_type(&self, node: u32, port: &PortDef) -> ValueType {
        if port.value_type == ValueType::Dynamic { self.types.get(&node).copied().unwrap_or(ValueType::Float) } else { port.value_type }
    }

    fn source_type(&self, node: u32, port: &str) -> Result<ValueType, String> {
        let graph_node = self.graph.node(node).ok_or_else(|| format!("Link from missing node {node}"))?;
        let definition = self.definition(graph_node)?;
        let output = definition.output_port(port).ok_or_else(|| format!("{} has no output named {port}", definition.name))?;
        Ok(self.port_type(node, output))
    }

    fn order(&self, root: u32) -> Result<Vec<u32>, String> {
        let mut order = Vec::new();
        let mut done = HashSet::new();
        let mut visiting = HashSet::new();
        self.visit(root, &mut order, &mut done, &mut visiting)?;
        Ok(order)
    }

    fn visit(&self, node: u32, order: &mut Vec<u32>, done: &mut HashSet<u32>, visiting: &mut HashSet<u32>) -> Result<(), String> {
        if done.contains(&node) {
            return Ok(());
        }
        if !visiting.insert(node) {
            return Err(String::from("The shader graph has a loop"));
        }
        for link in self.graph.links.iter().filter(|link| link.to.node == node) {
            self.visit(link.from.node, order, done, visiting)?;
        }
        visiting.remove(&node);
        done.insert(node);
        order.push(node);
        Ok(())
    }

    fn resolve_dynamic(&mut self, node: &GraphNode, definition: &NodeDef) -> Result<(), String> {
        if !definition.is_dynamic() {
            return Ok(());
        }
        let mut dimension = 1;
        for input in definition.inputs.iter().filter(|input| input.value_type == ValueType::Dynamic) {
            if let Some(source) = self.graph.incoming(node.id, &input.name) {
                dimension = dimension.max(self.source_type(source.node, &source.port)?.dimension());
            } else if let Some(values) = node.values.get(&input.name).and_then(|value| value.components()) {
                dimension = dimension.max(values.len().min(4));
            }
        }
        self.types.insert(node.id, ValueType::from_dimension(dimension));
        Ok(())
    }

    fn input_expression(&self, node: &GraphNode, input: &PortDef) -> Result<String, String> {
        let target = self.port_type(node.id, input);
        if let Some(source) = self.graph.incoming(node.id, &input.name) {
            let from = self.source_type(source.node, &source.port)?;
            return Ok(convert(&variable(source.node, &source.port), from, target));
        }
        if let Some(values) = node.values.get(&input.name).and_then(|value| value.components()) {
            return Ok(literal(&values, target));
        }
        if let Some(expression) = &input.default_expr {
            return Ok(expression.clone());
        }
        Ok(literal(&input.default, target))
    }

    fn emit(&mut self, node: &GraphNode, definition: &NodeDef, body: &mut String, declarations: &mut String) -> Result<(), String> {
        let mut code = definition.code.clone();
        if definition.texture {
            let path = node.values.get("Path").and_then(|value| value.text()).map(str::trim).unwrap_or("").replace('\\', "/");
            let name = node.values.get(TEXTURE_NAME).and_then(|value| value.text()).map(str::trim).unwrap_or("").to_string();
            let label = if name.is_empty() { format!("The {} node", definition.name) } else { format!("The {} node \"{name}\"", definition.name) };
            let slot = graph_texture_slot(&mut self.textures, &mut self.texture_names, &name, &path, &label)?;
            self.texture_slots.insert(node.id, slot);
            code = code
                .replace("{texture}", &format!("shad_texture_{slot}"))
                .replace("{sampler}", &format!("shad_sampler_{slot}"))
                .replace("{slot}", &slot.to_string());
        }
        if definition.parameter {
            let name = node.values.get(PARAMETER_NAME).and_then(|value| value.text()).map(str::trim).filter(|name| !name.is_empty()).unwrap_or("Parameter").to_string();
            let default = node.values.get(PARAMETER_DEFAULT).and_then(|value| value.components()).map(|values| pad(&values));
            let slot = parameter_slot(&mut self.parameters, &name, default)?;
            let kind = node
                .values
                .get(PARAMETER_TYPE)
                .and_then(|value| value.text())
                .and_then(ParameterKind::parse)
                .unwrap_or_else(|| ParameterKind::infer_from_default(&name, default.unwrap_or([0.0; 4])));
            self.kinds.insert(name, kind);
            code = code.replace("{parameter}", &format!("shad.params[{slot}]"));
        }
        for input in &definition.inputs {
            let expression = self.input_expression(node, input)?;
            code = code.replace(&format!("{{in.{}}}", input.name), &format!("({expression})"));
        }
        for output in &definition.outputs {
            let value_type = self.port_type(node.id, output);
            let name = variable(node.id, &output.name);
            declarations.push_str(&format!("    var {name}: {} = {};\n", value_type.wgsl(), literal(&[0.0], value_type)));
            code = code.replace(&format!("{{out.{}}}", output.name), &name);
        }
        let dynamic = self.types.get(&node.id).copied().unwrap_or(ValueType::Float);
        code = code.replace("{type}", dynamic.wgsl()).replace("{id}", &node.id.to_string());
        let code = substitute_builtins(&code);
        body.push_str(&format!("    {{\n        {}\n    }}\n", code.replace('\n', "\n        ")));
        Ok(())
    }
}

fn substitute_builtins(code: &str) -> String {
    code.replace("{uv}", "shade_uv")
        .replace("{time}", "globals.time")
        .replace("{position}", "in.world_position.xyz")
        .replace("{normal}", "pbr_input.N")
        .replace("{view}", "pbr_input.V")
        .replace("{color}", "shade_base.color")
        .replace("{alpha}", "shade_base.alpha")
        .replace("{roughness}", "shade_base.roughness")
        .replace("{metalness}", "shade_base.metalness")
        .replace("{emissive}", "shade_base.emissive")
}

fn to_edge(code: &str, parameters: &[(String, [f32; 4])]) -> String {
    let mut edge = code
        .replace("in.world_position.xyz", "input.position")
        .replace("pbr_input.N", "input.normal")
        .replace("pbr_input.V", "input.view")
        .replace("globals.time", "input.time")
        .replace("shade_has_material_map(", "shade_edge_has_material_map(")
        .replace("shade_material_map(", "shade_edge_material_map(")
        .replace("shade_has_texture(", "shade_edge_has_texture(")
        .replace("shade_water_disturbance(", "shade_edge_water(");
    for slot in 0..MAX_TEXTURES {
        edge = edge
            .replace(&format!("textureSampleLevel(shad_texture_{slot}, shad_sampler_{slot}, "), &format!("shade_edge_sample_level({slot}u, "))
            .replace(&format!("textureSample(shad_texture_{slot}, shad_sampler_{slot}, "), &format!("shade_edge_sample({slot}u, "));
    }
    for (slot, (_, default)) in parameters.iter().enumerate().rev() {
        edge = edge.replace(&format!("shad.params[{slot}]"), &literal(default, ValueType::Vec4));
    }
    edge
}

pub fn edge_prelude() -> String {
    format!("{CODE_PRELUDE}{MEDIUM_PRELUDE}{POST_STUBS}{BASE_STRUCT}{HELPERS}")
}

const POST_STUBS: &str = r#"
struct PostInput {
    uv: vec2<f32>,
    pixel: vec2<f32>,
    pixel_size: vec2<f32>,
    resolution: vec2<f32>,
    time: f32,
    color: vec4<f32>,
    depth: f32,
    normal: vec3<f32>,
    position: vec3<f32>,
    view: vec3<f32>,
};

fn scene_color(uv: vec2<f32>) -> vec4<f32> {
    return vec4<f32>(0.0);
}

fn scene_color_at(offset: vec2<f32>) -> vec4<f32> {
    return vec4<f32>(0.0);
}

fn scene_depth(uv: vec2<f32>) -> f32 {
    return 0.0;
}

fn scene_depth_at(offset: vec2<f32>) -> f32 {
    return 0.0;
}

fn scene_normal(uv: vec2<f32>) -> vec3<f32> {
    return vec3<f32>(0.0);
}

fn scene_normal_at(offset: vec2<f32>) -> vec3<f32> {
    return vec3<f32>(0.0);
}

fn volume_mask(uv: vec2<f32>) -> f32 {
    return 0.0;
}

fn volume_mask_at(offset: vec2<f32>) -> f32 {
    return 0.0;
}
"#;

pub fn material_map_index(name: &str) -> Option<u32> {
    match name {
        "ColorMap" => Some(0),
        "NormalMap" => Some(1),
        "EmissiveMap" => Some(3),
        "OcclusionMap" => Some(4),
        "RoughnessMap" => Some(5),
        "MetalnessMap" => Some(6),
        _ => None,
    }
}

const BASE_STRUCT: &str = r#"
struct ShadeBase {
    color: vec3<f32>,
    alpha: f32,
    roughness: f32,
    metalness: f32,
    emissive: vec3<f32>,
    occlusion: f32,
    normal: vec3<f32>,
};
"#;

const MAP_STUBS: &str = r#"
fn shade_material_map(map: u32, uv: vec2<f32>) -> vec4<f32> {
    return vec4<f32>(1.0);
}

fn shade_has_material_map(map: u32) -> bool {
    return false;
}
"#;

const HEADER: &str = concat!(include_str!("surface_header.wesl"), include_str!("../render/part_maps.wesl"));

const UI_HEADER: &str = r#"import bevy_render::globals::Globals;

struct ShadeUiInput {
    @location(0) uv: vec2<f32>,
    @location(1) border_widths: vec4<f32>,
    @location(2) border_radius_x: vec4<f32>,
    @location(3) border_radius_y: vec4<f32>,
    @location(4) @interpolate(flat) size: vec2<f32>,
    @builtin(position) position: vec4<f32>,
};

struct ShadUniform {
    color: vec4<f32>,
    surface: vec4<f32>,
    emissive: vec4<f32>,
    extra: vec4<f32>,
    params: array<vec4<f32>, 16>,
};

@group(0) @binding(1) var<uniform> globals: Globals;
@group(1) @binding(0) var<uniform> shad: ShadUniform;
@group(1) @binding(1) var shad_texture_0: texture_2d<f32>;
@group(1) @binding(2) var shad_sampler_0: sampler;
@group(1) @binding(3) var shad_texture_1: texture_2d<f32>;
@group(1) @binding(4) var shad_sampler_1: sampler;
@group(1) @binding(5) var shad_texture_2: texture_2d<f32>;
@group(1) @binding(6) var shad_sampler_2: sampler;
@group(1) @binding(7) var shad_texture_3: texture_2d<f32>;
@group(1) @binding(8) var shad_sampler_3: sampler;

fn shade_water_disturbance(position: vec3<f32>, time: f32) -> f32 {
    return 0.0;
}

fn shade_has_texture(slot: u32) -> bool {
    return ((u32(shad.surface.w + 0.5) >> slot) & 1u) == 1u;
}

fn shade_ui_base() -> ShadeBase {
    var base: ShadeBase;
    base.color = shad.color.rgb;
    base.alpha = shad.color.a;
    base.roughness = shad.surface.x;
    base.metalness = shad.surface.y;
    base.emissive = shad.emissive.rgb;
    base.occlusion = 1.0;
    base.normal = vec3<f32>(0.0, 0.0, 1.0);
    return base;
}

fn shade_ui_corner(in: ShadeUiInput) -> f32 {
    let half = in.size * 0.5;
    let point = (in.uv - vec2<f32>(0.5)) * in.size;
    let top = select(in.border_radius_x.y, in.border_radius_x.x, point.x < 0.0);
    let bottom = select(in.border_radius_x.z, in.border_radius_x.w, point.x < 0.0);
    let radius = min(select(bottom, top, point.y < 0.0), min(half.x, half.y));
    let corner = abs(point) - half + vec2<f32>(radius);
    let distance = length(max(corner, vec2<f32>(0.0))) + min(max(corner.x, corner.y), 0.0) - radius;
    return clamp(0.5 - distance, 0.0, 1.0);
}
"#;

const UI_CODE_FRAGMENT: &str = r#"
@fragment
fn fragment(in: ShadeUiInput) -> @location(0) vec4<f32> {
    var input: ShadeInput;
    input.uv = in.uv;
    input.position = vec3<f32>(in.uv * in.size, 0.0);
    input.normal = vec3<f32>(0.0, 0.0, 1.0);
    input.view = vec3<f32>(0.0, 0.0, 1.0);
    input.time = globals.time;
    input.color = shad.color.rgb;
    input.alpha = shad.color.a;
    input.roughness = shad.surface.x;
    input.metalness = shad.surface.y;
    input.emissive = shad.emissive.rgb;
    let result = surface(input);
    var color = result.color;
    if (result.lit) {
        color = color + max(result.emissive, vec3<f32>(0.0));
    }
    return vec4<f32>(color, clamp(result.alpha, 0.0, 1.0) * shade_ui_corner(in));
}
"#;

fn to_ui(code: &str) -> String {
    code.replace("in.world_position.xyz", "shade_ui_position").replace("pbr_input.N", "vec3<f32>(0.0, 0.0, 1.0)").replace("pbr_input.V", "vec3<f32>(0.0, 0.0, 1.0)")
}

pub fn compile(graph: &ShaderGraph, library: &NodeLibrary) -> Result<CompiledShader, String> {
    if graph.target != ShaderTarget::Surface {
        return Err(String::from("Only surface shaders are supported"));
    }
    let outputs: Vec<&GraphNode> =
        graph.nodes.iter().filter(|node| library.get(&node.kind).is_some_and(|definition| definition.output)).collect();
    let output = match outputs.as_slice() {
        [output] => *output,
        [] => return Err(String::from("The shader graph needs a SurfaceOutput or UnlitOutput node")),
        _ => return Err(String::from("The shader graph can only have one output node")),
    };
    let mut context = Context { graph, library, types: HashMap::new(), textures: Vec::new(), texture_names: Vec::new(), texture_slots: HashMap::new(), parameters: Vec::new(), kinds: HashMap::new() };
    let post = context.definition(output)?.post;
    let order = context.order(output.id)?;
    let mut functions: Vec<String> = Vec::new();
    let mut declarations = String::new();
    let mut body = String::new();
    for id in &order {
        let node = graph.node(*id).ok_or_else(|| format!("Missing node {id}"))?;
        let definition = context.definition(node)?;
        if definition.post && !definition.output && !post {
            return Err(format!("{} only works in a post shader graph, one that ends in a PostOutput node", definition.name));
        }
        context.resolve_dynamic(node, definition)?;
        if !definition.functions.is_empty() && !functions.contains(&definition.functions) {
            functions.push(definition.functions.clone());
        }
        if !definition.output {
            context.emit(node, definition, &mut body, &mut declarations)?;
        }
    }
    let output_definition = context.definition(output)?;
    let value = |name: &str| -> Result<String, String> {
        let port = output_definition.input(name).ok_or_else(|| format!("Output node has no {name} input"))?;
        Ok(substitute_builtins(&context.input_expression(output, port)?))
    };
    if post {
        let mut post_source = post_header();
        for function in &functions {
            post_source.push('\n');
            post_source.push_str(function);
            post_source.push('\n');
        }
        post_source.push_str(&super::post::graph_function(&declarations, &body, &value("Color")?, &value("Alpha")?));
        post_source.push_str(super::post::FRAGMENT);
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        post_source.hash(&mut hasher);
        context.textures.hash(&mut hasher);
        return Ok(CompiledShader {
            source: String::new(),
            ui_source: String::new(),
            medium_source: String::new(),
            medium_ui_source: String::new(),
            textures: context.textures,
            texture_names: context.texture_names,
            parameter_kinds: parameter_kinds(&context.parameters, &context.kinds),
            parameters: context.parameters,
            id: hasher.finish(),
            unlit: true,
            transparent: false,
            edge_source: String::new(),
            edge_helpers: Vec::new(),
            edge_graph: false,
            post_source,
        });
    }
    let (ui_color, ui_alpha) = if output_definition.unlit {
        (value("Color")?, value("Alpha")?)
    } else {
        (format!("({}) + max({}, vec3<f32>(0.0))", value("BaseColor")?, value("Emissive")?), value("Alpha")?)
    };
    let mut ui_source = ui_header();
    ui_source.push_str(HELPERS);
    for function in &functions {
        ui_source.push('\n');
        ui_source.push_str(function);
        ui_source.push('\n');
    }
    ui_source.push_str("\n@fragment\nfn fragment(in: ShadeUiInput) -> @location(0) vec4<f32> {\n    let shade_uv = in.uv;\n    let shade_ui_position = vec3<f32>(in.uv * in.size, 0.0);\n    let shade_base = shade_ui_base();\n");
    ui_source.push_str(&declarations);
    ui_source.push_str(&to_ui(&body));
    ui_source.push_str(&format!(
        "    return vec4<f32>({}, clamp({}, 0.0, 1.0) * shade_ui_corner(in));\n}}\n",
        to_ui(&ui_color),
        to_ui(&ui_alpha)
    ));
    let mut finish = String::new();
    if output_definition.unlit {
        finish.push_str(&format!(
            "    var out: FragmentOutput;\n    out.color = vec4<f32>({}, clamp({}, 0.0, 1.0));\n    @if(SHADE_OVERLAP)\n    out.color = vec4<f32>(shade_overlap_tint(shade_overlap_result, out.color.rgb), out.color.a);\n    out.color = main_pass_post_lighting_processing(pbr_input, out.color);\n    out.color.a = shade_glow_alpha(out.color.a);\n    @if(SHADE_OVERLAP)\n    out.color.a = shade_overlap_glow_alpha(shade_overlap_result, out.color.a);\n    return out;\n",
            value("Color")?,
            value("Alpha")?
        ));
    } else {
        finish.push_str(&format!(
            "    let shad_alpha = clamp({alpha}, 0.0, 1.0);\n    pbr_input.material.base_color = vec4<f32>({base}, shad_alpha);\n    pbr_input.material.perceptual_roughness = clamp({roughness}, 0.045, 1.0);\n    pbr_input.material.metallic = clamp({metallic}, 0.0, 1.0);\n    pbr_input.material.emissive = vec4<f32>(max({emissive}, vec3<f32>(0.0)) / max(view.exposure, 0.000001), 1.0);\n    pbr_input.diffuse_occlusion = pbr_input.diffuse_occlusion * shade_base.occlusion * clamp({occlusion}, 0.0, 1.0);\n    if (shad_alpha < 0.999) {{\n        pbr_input.material.flags = pbr_input.material.flags | pbr_types::STANDARD_MATERIAL_FLAGS_ALPHA_MODE_BLEND;\n    }}\n    @if(SHADE_OVERLAP)\n    shade_overlap_shad_tint(shade_overlap_result, &pbr_input);\n    var out: FragmentOutput;\n    out.color = apply_pbr_lighting(pbr_input);\n    out.color = main_pass_post_lighting_processing(pbr_input, out.color);\n    out.color.a = shade_glow_alpha(out.color.a);\n    @if(SHADE_OVERLAP)\n    out.color.a = shade_overlap_glow_alpha(shade_overlap_result, out.color.a);\n    return out;\n",
            alpha = value("Alpha")?,
            base = value("BaseColor")?,
            roughness = value("Roughness")?,
            metallic = value("Metallic")?,
            emissive = value("Emissive")?,
            occlusion = value("Occlusion")?,
        ));
    }
    let edge_finish = if output_definition.unlit {
        format!("    out.color = {};\n    out.alpha = {};\n    out.lit = false;\n", value("Color")?, value("Alpha")?)
    } else {
        format!(
            "    out.color = {};\n    out.alpha = {};\n    out.roughness = {};\n    out.metallic = {};\n    out.emissive = {};\n    out.occlusion = {};\n",
            value("BaseColor")?,
            value("Alpha")?,
            value("Roughness")?,
            value("Metallic")?,
            value("Emissive")?,
            value("Occlusion")?
        )
    };
    let edge_source = to_edge(
        &format!(
            "fn shade_edge_main(input: ShadeInput) -> ShadeOutput {{\n    let shade_uv = input.uv;\n    var shade_base: ShadeBase;\n    shade_base.color = input.color;\n    shade_base.alpha = input.alpha;\n    shade_base.roughness = input.roughness;\n    shade_base.metalness = input.metalness;\n    shade_base.emissive = input.emissive;\n    shade_base.occlusion = 1.0;\n    shade_base.normal = input.normal;\n{declarations}{body}    var out = shade_output(input);\n{edge_finish}    return out;\n}}\n"
        ),
        &context.parameters,
    );
    let edge_helpers = functions.iter().map(|function| to_edge(function, &context.parameters)).collect();
    let mut source = with_foam(HEADER);
    source.push_str(HELPERS);
    for function in &functions {
        source.push('\n');
        source.push_str(function);
        source.push('\n');
    }
    source.push_str(
        "\n@fragment\nfn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {\n    shade_begin(in);\n    @if(SHADE_OVERLAP)\n    let shade_overlap_result = shade_overlap_clip(shad.extra.w, in.world_position.xyz, in.position.xy);\n    var pbr_input = pbr_input_from_vertex_output(in, is_front, false);\n    pbr_input.N = normalize(pbr_input.world_normal);\n    let shade_base = shade_base_surface(in, pbr_input.N);\n    pbr_input.N = shade_base.normal;\n    @if(SCREEN_SPACE_AMBIENT_OCCLUSION) {\n        if (shade_part_color().a > 0.999) {\n            let ambient = textureLoad(screen_space_ambient_occlusion_texture, vec2<i32>(in.position.xy - view.viewport.xy), 0i).r;\n            pbr_input.diffuse_occlusion = min(pbr_input.diffuse_occlusion, vec3<f32>(ambient));\n        }\n    }\n    let shade_uv = shade_vertex_uv(in);\n",
    );
    source.push_str(&declarations);
    source.push_str(&body);
    source.push_str(&finish);
    source.push_str("}\n");
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    source.hash(&mut hasher);
    context.textures.hash(&mut hasher);
    let transparent = graph.incoming(output.id, "Alpha").is_some()
        || output.values.get("Alpha").and_then(|value| value.components()).is_some_and(|values| values.first().is_some_and(|alpha| *alpha < 1.0));
    Ok(CompiledShader {
        source,
        ui_source,
        medium_source: String::new(),
        medium_ui_source: String::new(),
        textures: context.textures,
        texture_names: context.texture_names,
        parameter_kinds: parameter_kinds(&context.parameters, &context.kinds),
        parameters: context.parameters,
        id: hasher.finish(),
        unlit: output_definition.unlit,
        transparent,
        edge_source,
        edge_helpers,
        edge_graph: true,
        post_source: String::new(),
    })
}

const CODE_PRELUDE: &str = r#"
struct ShadeInput {
    uv: vec2<f32>,
    position: vec3<f32>,
    normal: vec3<f32>,
    view: vec3<f32>,
    time: f32,
    color: vec3<f32>,
    alpha: f32,
    roughness: f32,
    metalness: f32,
    emissive: vec3<f32>,
};

struct ShadeOutput {
    color: vec3<f32>,
    alpha: f32,
    roughness: f32,
    metallic: f32,
    emissive: vec3<f32>,
    occlusion: f32,
    lit: bool,
    normal: vec3<f32>,
};

fn shade_output(input: ShadeInput) -> ShadeOutput {
    var out: ShadeOutput;
    out.color = input.color;
    out.alpha = input.alpha;
    out.roughness = input.roughness;
    out.metallic = input.metalness;
    out.emissive = input.emissive;
    out.occlusion = 1.0;
    out.lit = true;
    out.normal = input.normal;
    return out;
}
"#;

const CODE_FRAGMENT: &str = r#"
@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    shade_begin(in);
    @if(SHADE_OVERLAP)
    let shade_overlap_result = shade_overlap_clip(shad.extra.w, in.world_position.xyz, in.position.xy);
    var pbr_input = pbr_input_from_vertex_output(in, is_front, false);
    pbr_input.N = normalize(pbr_input.world_normal);
    let shade_base = shade_base_surface(in, pbr_input.N);
    pbr_input.N = shade_base.normal;
    var input: ShadeInput;
    input.uv = shade_vertex_uv(in);
    input.position = in.world_position.xyz;
    input.normal = pbr_input.N;
    input.view = pbr_input.V;
    input.time = globals.time;
    input.color = shade_base.color;
    input.alpha = shade_base.alpha;
    input.roughness = shade_base.roughness;
    input.metalness = shade_base.metalness;
    input.emissive = shade_base.emissive;
    let result = surface(input);
    let shad_alpha = clamp(result.alpha, 0.0, 1.0);
    var out: FragmentOutput;
    if (!result.lit) {
        out.color = vec4<f32>(result.color, shad_alpha);
        @if(SHADE_OVERLAP)
        out.color = vec4<f32>(shade_overlap_tint(shade_overlap_result, out.color.rgb), out.color.a);
        out.color = main_pass_post_lighting_processing(pbr_input, out.color);
        out.color.a = shade_glow_alpha(out.color.a);
        @if(SHADE_OVERLAP)
        out.color.a = shade_overlap_glow_alpha(shade_overlap_result, out.color.a);
        return out;
    }
    @if(SCREEN_SPACE_AMBIENT_OCCLUSION) {
        if (shade_part_color().a > 0.999) {
            let ambient = textureLoad(screen_space_ambient_occlusion_texture, vec2<i32>(in.position.xy - view.viewport.xy), 0i).r;
            pbr_input.diffuse_occlusion = min(pbr_input.diffuse_occlusion, vec3<f32>(ambient));
        }
    }
    pbr_input.material.base_color = vec4<f32>(result.color, shad_alpha);
    pbr_input.material.perceptual_roughness = clamp(result.roughness, 0.045, 1.0);
    pbr_input.material.metallic = clamp(result.metallic, 0.0, 1.0);
    pbr_input.material.emissive = vec4<f32>(max(result.emissive, vec3<f32>(0.0)) / max(view.exposure, 0.000001), 1.0);
    pbr_input.diffuse_occlusion = pbr_input.diffuse_occlusion * shade_base.occlusion * clamp(result.occlusion, 0.0, 1.0);
    if (length(result.normal) > 0.0001) {
        pbr_input.N = normalize(result.normal);
        pbr_input.world_normal = pbr_input.N;
    }
    if (shad_alpha < 0.999) {
        pbr_input.material.flags = pbr_input.material.flags | pbr_types::STANDARD_MATERIAL_FLAGS_ALPHA_MODE_BLEND;
    }
    @if(SHADE_OVERLAP)
    shade_overlap_shad_tint(shade_overlap_result, &pbr_input);
    out.color = apply_pbr_lighting(pbr_input);
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
    out.color.a = shade_glow_alpha(out.color.a);
    @if(SHADE_OVERLAP)
    out.color.a = shade_overlap_glow_alpha(shade_overlap_result, out.color.a);
    return out;
}
"#;

pub const CODE_TEMPLATE: &str = r#"fn surface(input: ShadeInput) -> ShadeOutput {
    var out = shade_output(input);
    let pulse = 0.5 + 0.5 * sin(input.time * 2.0);
    let pattern = shade_fbm(input.uv * 6.0 + vec2<f32>(input.time * 0.1, 0.0), 4);
    out.color = mix(input.color, vec3<f32>(0.2, 0.6, 1.0), pattern);
    out.emissive = vec3<f32>(0.1, 0.3, 0.8) * pattern * pulse;
    return out;
}
"#;

fn directive_parameter(line: &str) -> Option<(String, [f32; 4], ParameterKind)> {
    let rest = line.trim().strip_prefix("@parameter(")?;
    let (inside, rest) = rest.split_once(')')?;
    let (name, kind) = match inside.rsplit_once(',') {
        Some((name, kind)) if !kind.contains('"') => (name, ParameterKind::parse(kind)),
        _ => (inside, None),
    };
    let name = name.trim().trim_matches('"').trim().to_string();
    let values: Vec<f32> = rest.split([',', ' ']).filter_map(|item| item.trim().parse().ok()).collect();
    let kind = kind.unwrap_or_else(|| ParameterKind::infer(&name, values.len()));
    Some((name, pad(&values), kind))
}

fn substitute_parameters(body: &str, parameters: &mut Vec<(String, [f32; 4])>) -> Result<String, String> {
    const CALL: &str = "parameter(";
    let mut output = String::with_capacity(body.len());
    let mut rest = body;
    while let Some(start) = rest.find(CALL) {
        let preceded = rest[..start].chars().next_back().is_some_and(|character| character.is_alphanumeric() || character == '_');
        let after = &rest[start + CALL.len()..];
        let Some(close) = after.find(')') else {
            break;
        };
        let argument = after[..close].trim();
        if preceded || !argument.starts_with('"') || !argument.ends_with('"') || argument.len() < 2 {
            output.push_str(&rest[..start + CALL.len()]);
            rest = after;
            continue;
        }
        let name = &argument[1..argument.len() - 1];
        let slot = parameter_slot(parameters, name, None)?;
        output.push_str(&rest[..start]);
        output.push_str(&format!("shad.params[{slot}]"));
        rest = &after[close + 1..];
    }
    output.push_str(rest);
    Ok(output)
}

enum TextureDirective {
    Slot(usize, String),
    Named(String, String),
}

fn directive_path(rest: &str) -> String {
    let rest = rest.trim();
    let path = if let Some(quoted) = rest.strip_prefix('"') {
        quoted.split('"').next().unwrap_or("")
    } else if rest.starts_with("//") {
        ""
    } else {
        rest.split_whitespace().next().unwrap_or("")
    };
    path.trim().replace('\\', "/")
}

fn directive_texture(line: &str) -> Option<Result<TextureDirective, String>> {
    let rest = line.trim().strip_prefix("@texture(")?;
    let Some((key, rest)) = rest.split_once(')') else {
        return Some(Err(String::from("@texture( is missing a closing parenthesis")));
    };
    let path = directive_path(rest);
    let key = key.trim();
    if let Some(quoted) = key.strip_prefix('"') {
        let name = quoted.strip_suffix('"').unwrap_or(quoted).trim();
        if name.is_empty() {
            return Some(Err(String::from("@texture(\"\") needs a name")));
        }
        if name.contains('"') {
            return Some(Err(format!("@texture({key}) has a malformed name")));
        }
        return Some(Ok(TextureDirective::Named(name.to_string(), path)));
    }
    Some(match key.parse() {
        Ok(slot) => Ok(TextureDirective::Slot(slot, path)),
        Err(_) => Err(format!("@texture({key}) needs a quoted name, like @texture(\"Pattern\"), or a slot number from 0 to {}", MAX_TEXTURES - 1)),
    })
}

fn too_many_textures(what: &str) -> String {
    format!("{what} would be texture {}, but a shader can use at most {MAX_TEXTURES} textures (named and numbered textures share the slots)", MAX_TEXTURES + 1)
}

fn graph_texture_slot(textures: &mut Vec<String>, names: &mut Vec<String>, name: &str, path: &str, label: &str) -> Result<usize, String> {
    let existing = if name.is_empty() {
        textures.iter().zip(names.iter()).position(|(existing, existing_name)| existing == path && existing_name.is_empty())
    } else {
        names.iter().position(|existing_name| existing_name == name)
    };
    if let Some(slot) = existing {
        if textures[slot].is_empty() && !path.is_empty() {
            textures[slot] = path.to_string();
        }
        return Ok(slot);
    }
    if textures.len() >= MAX_TEXTURES {
        return Err(too_many_textures(label));
    }
    textures.push(path.to_string());
    names.push(name.to_string());
    Ok(textures.len() - 1)
}

fn named_slot(names: &[String], name: &str, call: &str) -> Result<usize, String> {
    names.iter().position(|existing| existing == name).ok_or_else(|| format!("{call}(\"{name}\") has no matching @texture(\"{name}\") line"))
}

enum TextureSource {
    Slot(usize),
    Map(u32),
}

fn texture_source(names: &[String], name: &str, call: &str) -> Result<TextureSource, String> {
    match named_slot(names, name, call) {
        Ok(slot) => Ok(TextureSource::Slot(slot)),
        Err(error) => material_map_index(name).map(TextureSource::Map).ok_or(error),
    }
}

fn substitute_texture_checks(body: &str, names: &[String]) -> Result<String, String> {
    const CALL: &str = "has_texture(";
    let mut output = String::with_capacity(body.len());
    let mut rest = body;
    while let Some(start) = rest.find(CALL) {
        let preceded = rest[..start].chars().next_back().is_some_and(|character| character.is_alphanumeric() || character == '_');
        let after = &rest[start + CALL.len()..];
        let trimmed = after.trim_start();
        if preceded || !trimmed.starts_with('"') {
            output.push_str(&rest[..start + CALL.len()]);
            rest = after;
            continue;
        }
        let close = trimmed[1..].find('"').ok_or_else(|| String::from("has_texture(\"...\") has an unterminated name"))?;
        let name = &trimmed[1..1 + close];
        let source = texture_source(names, name, "has_texture")?;
        let remainder = trimmed[close + 2..].trim_start().strip_prefix(')').ok_or_else(|| format!("has_texture(\"{name}\") takes only the name"))?;
        output.push_str(&rest[..start]);
        match source {
            TextureSource::Slot(slot) => output.push_str(&format!("shade_has_texture({slot}u)")),
            TextureSource::Map(map) => output.push_str(&format!("shade_has_material_map({map}u)")),
        }
        rest = remainder;
    }
    output.push_str(rest);
    Ok(output)
}

fn substitute_textures(body: &str, names: &[String]) -> Result<String, String> {
    const CALL: &str = "texture(";
    let mut output = String::with_capacity(body.len());
    let mut rest = body;
    while let Some(start) = rest.find(CALL) {
        let preceded = rest[..start].chars().next_back().is_some_and(|character| character.is_alphanumeric() || character == '_');
        let after = &rest[start + CALL.len()..];
        let trimmed = after.trim_start();
        if preceded || !trimmed.starts_with('"') {
            output.push_str(&rest[..start + CALL.len()]);
            rest = after;
            continue;
        }
        let close = trimmed[1..].find('"').ok_or_else(|| String::from("texture(\"...\") has an unterminated name"))?;
        let name = &trimmed[1..1 + close];
        let source = texture_source(names, name, "texture")?;
        let remainder = trimmed[close + 2..].trim_start().strip_prefix(',').ok_or_else(|| format!("texture(\"{name}\", uv) needs a UV argument"))?;
        let end = find_call_end(remainder).ok_or_else(|| format!("texture(\"{name}\", uv) is missing a closing parenthesis"))?;
        output.push_str(&rest[..start]);
        match source {
            TextureSource::Slot(slot) => output.push_str(&format!("textureSampleLevel(shad_texture_{slot}, shad_sampler_{slot}, {}, 0.0)", remainder[..end].trim())),
            TextureSource::Map(map) => output.push_str(&format!("shade_material_map({map}u, {})", remainder[..end].trim())),
        }
        rest = &remainder[end + 1..];
    }
    output.push_str(rest);
    Ok(output)
}

fn find_call_end(text: &str) -> Option<usize> {
    let mut depth = 0i32;
    for (index, character) in text.char_indices() {
        match character {
            '(' => depth += 1,
            ')' if depth == 0 => return Some(index),
            ')' => depth -= 1,
            _ => {}
        }
    }
    None
}

pub fn compile_code(source: &str) -> Result<CompiledShader, String> {
    let mut textures: Vec<String> = Vec::new();
    let mut texture_names: Vec<String> = Vec::new();
    let mut parameters: Vec<(String, [f32; 4])> = Vec::new();
    let mut kinds: HashMap<String, ParameterKind> = HashMap::new();
    let mut transparent = false;
    let mut body = String::new();
    let mut named: Vec<(String, String)> = Vec::new();
    for line in source.lines() {
        let trimmed = line.trim();
        if let Some((name, default, kind)) = directive_parameter(trimmed) {
            parameter_slot(&mut parameters, &name, Some(default))?;
            kinds.insert(name, kind);
            body.push('\n');
            continue;
        }
        if let Some(directive) = directive_texture(trimmed) {
            match directive? {
                TextureDirective::Slot(slot, path) => {
                    if slot >= MAX_TEXTURES {
                        return Err(format!("@texture slot {slot} is out of range; use 0 to {}", MAX_TEXTURES - 1));
                    }
                    if textures.len() <= slot {
                        textures.resize(slot + 1, String::new());
                        texture_names.resize(slot + 1, String::new());
                    }
                    textures[slot] = path;
                }
                TextureDirective::Named(name, path) => named.push((name, path)),
            }
            body.push('\n');
            continue;
        }
        if trimmed == "@transparent" {
            transparent = true;
            body.push('\n');
            continue;
        }
        body.push_str(line);
        body.push('\n');
    }
    for (name, path) in named {
        if let Some(slot) = texture_names.iter().position(|existing| existing == &name) {
            if textures[slot].is_empty() {
                textures[slot] = path;
            }
            continue;
        }
        let slot = match textures.iter().zip(&texture_names).position(|(existing, existing_name)| existing.is_empty() && existing_name.is_empty()) {
            Some(slot) => slot,
            None if textures.len() < MAX_TEXTURES => {
                textures.push(String::new());
                texture_names.push(String::new());
                textures.len() - 1
            }
            None => return Err(too_many_textures(&format!("@texture(\"{name}\")"))),
        };
        textures[slot] = path;
        texture_names[slot] = name;
    }
    let has_surface = body.contains("fn surface(");
    let has_medium = body.contains("fn medium(");
    let has_post = body.contains("fn post(");
    if !has_surface && !has_medium && !has_post {
        return Err(String::from(
            "A code shader must define fn surface(input: ShadeInput) -> ShadeOutput, fn medium(input: MediumInput) -> MediumSample or fn post(input: PostInput) -> vec4<f32>",
        ));
    }
    if !has_surface {
        body.push_str("\nfn surface(input: ShadeInput) -> ShadeOutput {\n    return shade_output(input);\n}\n");
    }
    let body = substitute_parameters(&body, &mut parameters)?;
    let body = substitute_texture_checks(&body, &texture_names)?;
    let body = substitute_textures(&body, &texture_names)?;
    let post_stubs = if has_post { POST_STUBS } else { "" };
    let mut full = with_foam(HEADER);
    full.push_str(HELPERS);
    full.push_str(CODE_PRELUDE);
    full.push_str(MEDIUM_PRELUDE);
    full.push_str(post_stubs);
    full.push_str(&body);
    full.push_str(CODE_FRAGMENT);
    let mut ui_source = ui_header();
    ui_source.push_str(HELPERS);
    ui_source.push_str(CODE_PRELUDE);
    ui_source.push_str(MEDIUM_PRELUDE);
    ui_source.push_str(post_stubs);
    ui_source.push_str(&body);
    ui_source.push_str(UI_CODE_FRAGMENT);
    let (medium_source, medium_ui_source) = if has_medium {
        let mut medium = with_foam(MEDIUM_HEADER);
        medium.push_str(MAP_STUBS);
        medium.push_str(HELPERS);
        medium.push_str(CODE_PRELUDE);
        medium.push_str(MEDIUM_PRELUDE);
        medium.push_str(post_stubs);
        medium.push_str(&body);
        medium.push_str(MEDIUM_FRAGMENT);
        let mut medium_ui = ui_header();
        medium_ui.push_str(HELPERS);
        medium_ui.push_str(CODE_PRELUDE);
        medium_ui.push_str(MEDIUM_PRELUDE);
        medium_ui.push_str(post_stubs);
        medium_ui.push_str(&body);
        medium_ui.push_str(MEDIUM_UI_FRAGMENT);
        (medium, medium_ui)
    } else {
        (String::new(), String::new())
    };
    let post_source = if has_post {
        let mut post = post_header();
        post.push_str(CODE_PRELUDE);
        post.push_str(MEDIUM_PRELUDE);
        post.push_str(&body);
        post.push_str(super::post::FRAGMENT);
        post
    } else {
        String::new()
    };
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    full.hash(&mut hasher);
    medium_source.hash(&mut hasher);
    post_source.hash(&mut hasher);
    textures.hash(&mut hasher);
    texture_names.hash(&mut hasher);
    let parameter_kinds = parameters.iter().map(|(name, _)| kinds.get(name).copied().unwrap_or_else(|| ParameterKind::infer(name, 1))).collect();
    let edge_source = to_edge(&body, &parameters);
    Ok(CompiledShader {
        source: full,
        ui_source,
        medium_source,
        medium_ui_source,
        textures,
        texture_names,
        parameters,
        parameter_kinds,
        id: hasher.finish(),
        unlit: false,
        transparent,
        edge_source,
        edge_helpers: Vec::new(),
        edge_graph: false,
        post_source,
    })
}

fn post_header() -> String {
    let mut header = String::from(super::post::COMMON);
    header.push_str(super::post::SHADER_HEADER);
    header.push_str(BASE_STRUCT);
    header.push_str(MAP_STUBS);
    header.push_str(HELPERS);
    header
}

fn ui_header() -> String {
    let mut header = String::from(UI_HEADER);
    header.push_str(BASE_STRUCT);
    header.push_str(MAP_STUBS);
    header
}

fn with_foam(header: &str) -> String {
    header.replace("{foam_span}", &format!("{:.3}", crate::voxel::foam::FOAM_SPAN)).replace("{foam_fade}", &format!("{:.3}", crate::voxel::foam::FOAM_FADE))
}

const MEDIUM_PRELUDE: &str = r#"
struct MediumInput {
    position: vec3<f32>,
    uvw: vec3<f32>,
    world: vec3<f32>,
    direction: vec3<f32>,
    size: vec3<f32>,
    time: f32,
    color: vec3<f32>,
    alpha: f32,
};

struct MediumSample {
    color: vec3<f32>,
    density: f32,
    emissive: vec3<f32>,
};

fn shade_medium(input: MediumInput) -> MediumSample {
    var sample: MediumSample;
    sample.color = input.color;
    sample.density = 1.0;
    sample.emissive = vec3<f32>(0.0);
    return sample;
}
"#;

const MEDIUM_HEADER: &str = r#"import bevy_pbr::render::{
    forward_io::VertexOutput,
    mesh_view_bindings::{globals, view},
};

@if(DEPTH_PREPASS)
import bevy_pbr::prepass::utils::prepass_depth;
@if(DEPTH_PREPASS)
import bevy_pbr::render::view_transformations::{frag_coord_to_ndc, position_ndc_to_world};

struct MediumUniform {
    color: vec4<f32>,
    settings: vec4<f32>,
    size: vec4<f32>,
    world_to_local: mat4x4<f32>,
    local_to_world: mat4x4<f32>,
    params: array<vec4<f32>, 16>,
};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> shad: MediumUniform;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var shad_texture_0: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var shad_sampler_0: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var shad_texture_1: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(4) var shad_sampler_1: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(5) var shad_texture_2: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(6) var shad_sampler_2: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(7) var shad_texture_3: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(8) var shad_sampler_3: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(9) var shad_foam_map: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(10) var shad_foam_sampler: sampler;

fn shade_water_disturbance(position: vec3<f32>, time: f32) -> f32 {
    let fade = 1.0 - smoothstep({foam_fade} * 0.8, {foam_fade}, length(position.xz - view.world_position.xz));
    let foam = textureSampleLevel(shad_foam_map, shad_foam_sampler, position.xz / {foam_span}, 0.0);
    return min(foam.r + foam.g, 1.0) * fade;
}

fn shade_has_texture(slot: u32) -> bool {
    return ((u32(shad.settings.w + 0.5) >> slot) & 1u) == 1u;
}
"#;

const MEDIUM_FRAGMENT: &str = r#"
fn shade_safe_inverse(value: f32) -> f32 {
    if (abs(value) < 0.000001) {
        return select(-1000000.0, 1000000.0, value >= 0.0);
    }
    return 1.0 / value;
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let camera = view.world_position;
    let origin = (shad.world_to_local * vec4<f32>(camera, 1.0)).xyz;
    let surface = (shad.world_to_local * vec4<f32>(in.world_position.xyz, 1.0)).xyz;
    let direction = normalize(surface - origin);
    let inverse = vec3<f32>(shade_safe_inverse(direction.x), shade_safe_inverse(direction.y), shade_safe_inverse(direction.z));
    let low = (vec3<f32>(-0.5) - origin) * inverse;
    let high = (vec3<f32>(0.5) - origin) * inverse;
    let near = min(low, high);
    let far = max(low, high);
    let enter = max(max(max(near.x, near.y), near.z), 0.0);
    var leave = min(min(far.x, far.y), far.z);
    @if(DEPTH_PREPASS) {
        let depth = prepass_depth(in.position, 0u);
        if (depth > 0.0) {
            let scene = position_ndc_to_world(vec3<f32>(frag_coord_to_ndc(in.position).xy, depth));
            let scene_local = (shad.world_to_local * vec4<f32>(scene, 1.0)).xyz;
            leave = min(leave, dot(scene_local - origin, direction));
        }
    }
    if (leave <= enter) {
        discard;
    }
    let steps = i32(clamp(shad.settings.x, 1.0, 256.0));
    let span = (leave - enter) / f32(steps);
    let world_direction = normalize((shad.local_to_world * vec4<f32>(direction, 0.0)).xyz);
    let world_span = length((shad.local_to_world * vec4<f32>(direction * span, 0.0)).xyz);
    var light = vec3<f32>(0.0);
    var transmittance = 1.0;
    for (var step = 0; step < steps; step++) {
        let local = origin + direction * (enter + (f32(step) + 0.5) * span);
        var input: MediumInput;
        input.position = local * shad.size.xyz;
        input.uvw = local + vec3<f32>(0.5);
        input.world = (shad.local_to_world * vec4<f32>(local, 1.0)).xyz;
        input.direction = world_direction;
        input.size = shad.size.xyz;
        input.time = globals.time;
        input.color = shad.color.rgb;
        input.alpha = shad.color.a;
        let sample = medium(input);
        var density = max(sample.density, 0.0) * shad.settings.y;
        @if(SHADE_OVERLAP)
        if (density > 0.0) {
            density = density * shade_overlap_weight_encoded(shad.size.w, input.world);
        }
        let absorbed = 1.0 - exp(-density * world_span);
        light += transmittance * (absorbed * sample.color + max(sample.emissive, vec3<f32>(0.0)) * world_span);
        transmittance *= 1.0 - absorbed;
        if (transmittance < 0.01) {
            break;
        }
    }
    let opacity = clamp((1.0 - transmittance) * shad.color.a, 0.0, 1.0);
    return vec4<f32>(light * shad.color.a, opacity);
}
"#;

const MEDIUM_UI_FRAGMENT: &str = r#"
@fragment
fn fragment(in: ShadeUiInput) -> @location(0) vec4<f32> {
    let steps = i32(clamp(shad.surface.x, 1.0, 256.0));
    let size = max(shad.emissive.xyz, vec3<f32>(0.0001));
    let span = size.z / f32(steps);
    var light = vec3<f32>(0.0);
    var transmittance = 1.0;
    for (var step = 0; step < steps; step++) {
        let depth = (f32(step) + 0.5) / f32(steps);
        let uvw = vec3<f32>(in.uv.x, 1.0 - in.uv.y, 1.0 - depth);
        var input: MediumInput;
        input.uvw = uvw;
        input.position = (uvw - vec3<f32>(0.5)) * size;
        input.world = input.position;
        input.direction = vec3<f32>(0.0, 0.0, -1.0);
        input.size = size;
        input.time = globals.time;
        input.color = shad.color.rgb;
        input.alpha = shad.color.a;
        let sample = medium(input);
        let density = max(sample.density, 0.0) * shad.surface.y;
        let absorbed = 1.0 - exp(-density * span);
        light += transmittance * (absorbed * sample.color + max(sample.emissive, vec3<f32>(0.0)) * span);
        transmittance *= 1.0 - absorbed;
        if (transmittance < 0.01) {
            break;
        }
    }
    let corner = shade_ui_corner(in);
    let opacity = clamp((1.0 - transmittance) * shad.color.a, 0.0, 1.0) * corner;
    return vec4<f32>(light * shad.color.a * corner, opacity);
}
"#;

pub const MEDIUM_TEMPLATE: &str = r#"@parameter("Speed") 0.6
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
"#;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shading::graph::{Endpoint, NodeValue};

    #[test]
    fn graphs_compile_with_conversions_dynamic_types_and_textures() {
        let library = NodeLibrary::builtin();
        let mut graph = ShaderGraph::new();
        let output = graph.nodes[0].id;
        let noise = graph.add_node("Noise", [0.0, 0.0]);
        let color = graph.add_node("Color", [0.0, 0.0]);
        graph.set_value(color, "Value", NodeValue::Vector(vec![1.0, 0.3, 0.0, 1.0]));
        let multiply = graph.add_node("Multiply", [0.0, 0.0]);
        let texture = graph.add_node("Texture", [0.0, 0.0]);
        graph.set_value(texture, "Path", NodeValue::Text("textures/rock.png".into()));
        graph.connect(Endpoint { node: color, port: "RGB".into() }, Endpoint { node: multiply, port: "A".into() });
        graph.connect(Endpoint { node: noise, port: "Value".into() }, Endpoint { node: multiply, port: "B".into() });
        graph.connect(Endpoint { node: multiply, port: "Out".into() }, Endpoint { node: output, port: "Emissive".into() });
        graph.connect(Endpoint { node: texture, port: "RGB".into() }, Endpoint { node: output, port: "BaseColor".into() });
        graph.connect(Endpoint { node: noise, port: "Value".into() }, Endpoint { node: output, port: "Roughness".into() });
        let compiled = compile(&graph, &library).unwrap();
        assert_eq!(compiled.textures, vec![String::from("textures/rock.png")]);
        assert!(compiled.source.contains(&format!("var n{multiply}_Out: vec3<f32>")), "{}", compiled.source);
        assert!(compiled.source.contains(&format!("vec3<f32>(n{noise}_Value)")));
        assert!(compiled.source.contains("textureSample(shad_texture_0, shad_sampler_0, (shade_uv))"));
        assert!(compiled.source.contains("shade_part_color().a > 0.999"));
        assert!(compiled.ui_source.contains("fn fragment(in: ShadeUiInput)") && !compiled.ui_source.contains("pbr_input"), "{}", compiled.ui_source);
        let reparsed = ShaderGraph::parse(graph.to_json().as_bytes()).unwrap();
        assert_eq!(compile(&reparsed, &library).unwrap().id, compiled.id);

        graph.connect(Endpoint { node: multiply, port: "Out".into() }, Endpoint { node: noise, port: "Scale".into() });
        assert_eq!(compile(&graph, &library).unwrap_err(), "The shader graph has a loop");
        assert_eq!(convert("x", ValueType::Vec4, ValueType::Vec3), "(x).xyz");
        assert_eq!(convert("x", ValueType::Float, ValueType::Vec2), "vec2<f32>(x)");

        let code = compile_code(&format!("@texture(0) \"textures/example.png\"\n{CODE_TEMPLATE}")).unwrap();
        assert_eq!(code.textures, vec![String::from("textures/example.png")]);
        assert!(compile_code(CODE_TEMPLATE).unwrap().textures.is_empty());
        assert!(code.source.contains("let result = surface(input);"));
        assert!(!code.source.contains("@texture("));
        assert!(compile_code("@transparent\nfn surface(input: ShadeInput) -> ShadeOutput { return shade_output(input); }").unwrap().transparent);
        assert!(compile_code("fn nothing() {}").is_err());

        let coded = compile_code("@parameter(\"Tint\") 0.2, 0.6, 1\nfn surface(input: ShadeInput) -> ShadeOutput {\n    var out = shade_output(input);\n    out.color = parameter(\"Tint\").rgb * parameter(\"Strength\").x;\n    return out;\n}").unwrap();
        assert_eq!(coded.parameters, vec![(String::from("Tint"), [0.2, 0.6, 1.0, 0.0]), (String::from("Strength"), [0.0; 4])]);
        assert!(coded.source.contains("shad.params[0].rgb * shad.params[1].x"), "{}", coded.source);
        let mut graph = ShaderGraph::new();
        let output = graph.nodes[0].id;
        let parameter = graph.add_node("Parameter", [0.0, 0.0]);
        graph.set_value(parameter, "Name", NodeValue::Text("Glow".into()));
        graph.set_value(parameter, "Default", NodeValue::Vector(vec![1.0, 0.5, 0.0, 1.0]));
        graph.connect(Endpoint { node: parameter, port: "Vector".into() }, Endpoint { node: output, port: "Emissive".into() });
        let compiled = compile(&graph, &library).unwrap();
        assert_eq!(compiled.parameters, vec![(String::from("Glow"), [1.0, 0.5, 0.0, 1.0])]);
        assert!(compiled.source.contains("shad.params[0].xyz"), "{}", compiled.source);
    }

    #[test]
    fn post_shaders_compile_from_code_and_graphs() {
        let code = compile_code(crate::shading::post::TEMPLATE).unwrap();
        assert!(code.post_source.contains("let result = post(input);"), "{}", code.post_source);
        assert!(code.post_source.contains("shad.params[0].rgb"), "{}", code.post_source);
        assert!(code.post_source.contains("var<uniform> shade_post: PostShaderPass"));
        assert!(code.source.contains("fn surface(input: ShadeInput)"), "a post-only file still gets a default surface");
        assert_eq!(code.parameters[0].0, "Tint");
        assert_eq!(code.parameter_kinds[0], ParameterKind::Color3);
        assert!(compile_code(CODE_TEMPLATE).unwrap().post_source.is_empty());
        let textured = compile_code("@texture(\"Paper\")\nfn post(input: PostInput) -> vec4<f32> {\n    return vec4<f32>(texture(\"Paper\", input.uv).rgb * scene_color_at(vec2<f32>(1.0, 0.0)).rgb, 1.0);\n}").unwrap();
        assert_eq!(textured.texture_names, vec![String::from("Paper")]);
        assert!(textured.post_source.contains("textureSampleLevel(shad_texture_0, shad_sampler_0, input.uv, 0.0)"), "{}", textured.post_source);

        let library = NodeLibrary::builtin();
        let mut graph = ShaderGraph::new();
        let surface = graph.nodes[0].id;
        let scene = graph.add_node("SceneColor", [0.0, 0.0]);
        graph.connect(Endpoint { node: scene, port: "RGB".into() }, Endpoint { node: surface, port: "BaseColor".into() });
        assert_eq!(compile(&graph, &library).unwrap_err(), "SceneColor only works in a post shader graph, one that ends in a PostOutput node");
        graph.nodes.retain(|node| node.id != surface);
        graph.links.clear();
        let output = graph.add_node("PostOutput", [0.0, 0.0]);
        let mask = graph.add_node("VolumeMask", [0.0, 0.0]);
        graph.set_value(mask, "Offset", NodeValue::Vector(vec![3.0, 0.0]));
        let grey = graph.add_node("Grayscale", [0.0, 0.0]);
        graph.set_value(scene, "Offset", NodeValue::Vector(vec![2.0, 0.0]));
        graph.connect(Endpoint { node: scene, port: "RGB".into() }, Endpoint { node: grey, port: "In".into() });
        graph.connect(Endpoint { node: grey, port: "Out".into() }, Endpoint { node: output, port: "Color".into() });
        graph.connect(Endpoint { node: mask, port: "Mask".into() }, Endpoint { node: output, port: "Alpha".into() });
        let compiled = compile(&graph, &library).unwrap();
        assert!(compiled.source.is_empty() && compiled.ui_source.is_empty() && compiled.edge_source.is_empty());
        assert!(compiled.post_source.contains("fn post(input: PostInput) -> vec4<f32>"), "{}", compiled.post_source);
        assert!(compiled.post_source.contains("scene_color((shade_uv) + (vec2<f32>(2.0, 0.0)) * shade_post_texel())"), "{}", compiled.post_source);
        assert!(compiled.post_source.contains("volume_mask_at((vec2<f32>(3.0, 0.0)))"), "{}", compiled.post_source);
        assert!(!compiled.post_source.contains("in.world_position") && !compiled.post_source.contains("globals.time"));
        let mut plain = ShaderGraph::new();
        plain.nodes.clear();
        let lone = plain.add_node("PostOutput", [0.0, 0.0]);
        let time = plain.add_node("Time", [0.0, 0.0]);
        plain.connect(Endpoint { node: time, port: "Sine".into() }, Endpoint { node: lone, port: "Alpha".into() });
        let compiled = compile(&plain, &library).unwrap();
        assert!(compiled.post_source.contains("return vec4<f32>(shade_base.color, "), "{}", compiled.post_source);
        assert!(compiled.post_source.contains("input.time"));
    }

    #[test]
    fn media_and_named_textures_compile() {
        let medium = compile_code(MEDIUM_TEMPLATE).unwrap();
        assert!(medium.medium_source.contains("let sample = medium(input);"));
        assert!(medium.medium_ui_source.contains("fn fragment(in: ShadeUiInput)") && medium.medium_ui_source.contains("let sample = medium(input);"));
        assert!(medium.source.contains("fn surface(input: ShadeInput)"));
        assert_eq!(medium.parameters[0].0, "Speed");
        assert_eq!(medium.parameter_kinds[0], ParameterKind::Number);
        let typed = compile_code("@parameter(\"Glow\", Color3) 1, 0.5, 0\n@parameter(\"Offset\") 1, 2\n@parameter(\"Tint\") 1, 1, 1\nfn medium(input: MediumInput) -> MediumSample {\n    var sample = shade_medium(input);\n    sample.color = parameter(\"Glow\").rgb + parameter(\"Tint\").rgb * parameter(\"Strength\").x + vec3<f32>(parameter(\"Offset\").xy, 0.0);\n    return sample;\n}").unwrap();
        assert_eq!(typed.parameters.iter().map(|(name, _)| name.as_str()).collect::<Vec<_>>(), vec!["Glow", "Offset", "Tint", "Strength"]);
        assert_eq!(typed.parameter_kinds, vec![ParameterKind::Color3, ParameterKind::Vector2, ParameterKind::Color3, ParameterKind::Number]);
        assert_eq!(typed.parameters[0].1, [1.0, 0.5, 0.0, 0.0]);
        assert!(compile_code(CODE_TEMPLATE).unwrap().medium_source.is_empty());

        let named = compile_code(
            "@texture(\"Smoke\") \"textures/smoke.png\"\n@texture(1) \"textures/fixed.png\"\nfn medium(input: MediumInput) -> MediumSample {\n    var sample = shade_medium(input);\n    sample.color = texture(\"Smoke\", vec2<f32>(input.uvw.x, 0.5)).rgb;\n    return sample;\n}",
        )
        .unwrap();
        assert_eq!(named.textures, vec![String::from("textures/smoke.png"), String::from("textures/fixed.png")]);
        assert_eq!(named.texture_names, vec![String::from("Smoke"), String::new()]);
        assert!(named.medium_source.contains("textureSampleLevel(shad_texture_0, shad_sampler_0, vec2<f32>(input.uvw.x, 0.5), 0.0).rgb"), "{}", named.medium_source);
        assert!(compile_code("fn medium(input: MediumInput) -> MediumSample {\n    let x = texture(\"Missing\", vec2<f32>(0.0));\n    return shade_medium(input);\n}").is_err());

        let library = NodeLibrary::builtin();
        let mut graph = ShaderGraph::new();
        let output = graph.nodes[0].id;
        let texture = graph.add_node("Texture", [0.0, 0.0]);
        graph.set_value(texture, "Path", NodeValue::Text("textures/a.png".into()));
        graph.set_value(texture, TEXTURE_NAME, NodeValue::Text("Albedo".into()));
        graph.connect(Endpoint { node: texture, port: "RGB".into() }, Endpoint { node: output, port: "BaseColor".into() });
        let compiled = compile(&graph, &library).unwrap();
        assert_eq!(compiled.texture_names, vec![String::from("Albedo")]);
    }

    fn surface_with(header: &str, body: &str) -> String {
        format!("{header}\nfn surface(input: ShadeInput) -> ShadeOutput {{\n    var out = shade_output(input);\n{body}\n    return out;\n}}")
    }

    #[test]
    fn image_parameters_parse_with_and_without_defaults() {
        let sample = "    out.color = texture(\"Pattern\", input.uv).rgb;";
        let bare = compile_code(&surface_with("@texture(\"Pattern\")", sample)).unwrap();
        assert_eq!(bare.texture_names, vec![String::from("Pattern")]);
        assert_eq!(bare.textures, vec![String::new()]);
        assert!(bare.source.contains("textureSampleLevel(shad_texture_0, shad_sampler_0, input.uv, 0.0).rgb"), "{}", bare.source);
        assert!(bare.ui_source.contains("textureSampleLevel(shad_texture_0, shad_sampler_0, input.uv, 0.0).rgb"));
        assert!(!bare.source.contains("@texture("));
        for header in ["@texture(\"Pattern\") // set from scripts", "@texture( \"Pattern\" )", "@texture(\"Pattern\")   "] {
            let parsed = compile_code(&surface_with(header, sample)).unwrap();
            assert_eq!((parsed.texture_names.clone(), parsed.textures.clone()), (vec![String::from("Pattern")], vec![String::new()]), "{header}");
        }
        for header in ["@texture(\"Pattern\") \"textures/dots.png\"", "@texture(\"Pattern\") textures\\dots.png", "@texture(\"Pattern\") \"textures/dots.png\" // stripes"] {
            let parsed = compile_code(&surface_with(header, sample)).unwrap();
            assert_eq!(parsed.textures, vec![String::from("textures/dots.png")], "{header}");
        }
        let repeated = compile_code(&surface_with("@texture(\"Pattern\")\n@texture(\"Pattern\") \"textures/a.png\"", sample)).unwrap();
        assert_eq!((repeated.texture_names, repeated.textures), (vec![String::from("Pattern")], vec![String::from("textures/a.png")]));
        assert_ne!(bare.id, compile_code(&surface_with("@texture(\"Pattern\") \"textures/a.png\"", sample)).unwrap().id);

        let checked = compile_code(&surface_with(
            "@texture(\"Pattern\")\n@texture(\"Detail\") \"textures/detail.png\"",
            "    if (has_texture(\"Detail\")) {\n        out.color = texture(\"Detail\", input.uv * 4.0).rgb;\n    }\n    out.alpha = select(0.0, 1.0, has_texture( \"Pattern\" ));",
        ))
        .unwrap();
        assert_eq!(checked.texture_names, vec![String::from("Pattern"), String::from("Detail")]);
        for source in [&checked.source, &checked.ui_source] {
            assert!(source.contains("if (shade_has_texture(1u))") && source.contains("select(0.0, 1.0, shade_has_texture(0u))"), "{source}");
            assert!(source.contains("textureSampleLevel(shad_texture_1, shad_sampler_1, input.uv * 4.0, 0.0).rgb"));
            assert!(source.contains("fn shade_has_texture(slot: u32) -> bool") && source.contains("shad.surface.w"));
        }
        let medium = compile_code("@texture(\"Smoke\")\nfn medium(input: MediumInput) -> MediumSample {\n    var sample = shade_medium(input);\n    sample.density = select(1.0, texture(\"Smoke\", input.uvw.xy).a, has_texture(\"Smoke\"));\n    return sample;\n}").unwrap();
        assert!(medium.medium_source.contains("shad.settings.w") && medium.medium_source.contains("shade_has_texture(0u)"), "{}", medium.medium_source);
        assert!(medium.medium_ui_source.contains("shad.surface.w") && medium.medium_ui_source.contains("shade_has_texture(0u)"));

        let missing = compile_code(&surface_with("", "    out.alpha = select(0.0, 1.0, has_texture(\"Missing\"));")).unwrap_err();
        assert!(missing.contains("has_texture(\"Missing\") has no matching @texture(\"Missing\")"), "{missing}");
        let unnamed = compile_code(&surface_with("@texture(\"\")", "")).unwrap_err();
        assert!(unnamed.contains("needs a name"), "{unnamed}");
        let unquoted = compile_code(&surface_with("@texture(Pattern)", "")).unwrap_err();
        assert!(unquoted.contains("quoted name"), "{unquoted}");
        let range = compile_code(&surface_with("@texture(4) \"textures/a.png\"", "")).unwrap_err();
        assert!(range.contains("out of range"), "{range}");
    }

    #[test]
    fn surface_shaders_read_per_part_data_and_sample_maps_with_gradients() {
        let code = compile_code(&surface_with("", "    out.color = mix(texture(\"ColorMap\", input.uv).rgb, input.color, texture(\"NormalMap\", input.uv).a);")).unwrap();
        let fragment = &code.source[code.source.find("@fragment").unwrap()..];
        assert!(fragment.contains("FragmentOutput {\n    shade_begin(in);\n    @if(SHADE_OVERLAP)"), "{fragment}");
        assert!(code.source.contains("@group(constants::MATERIAL_BIND_GROUP) @binding(12) var<storage, read> shad_parts: array<ShadPart>;"));
        assert!(code.source.contains("shade_part = shad_parts[slot];") && code.source.contains("get_tag(in.instance_index)"));
        assert!(code.source.contains("return shad.color * shade_part.color;"));
        assert!(code.source.contains("u32(max(shade_part.data.x, 0.0) + 0.5)"));
        assert!(code.source.contains("shad.extra.z + shade_part.data.y"));
        assert!(code.source.contains("dpdx(shade_uv_a)") && code.source.contains("exp2(view.mip_bias)"));
        let sampler = &code.source[code.source.find("fn shade_slot_grad").unwrap()..code.source.find("fn shade_map_turn").unwrap()];
        assert_eq!(sampler.matches("textureSampleGrad(").count(), 4);
        assert!(!sampler.contains("textureSampleLevel"));
        for name in ["fn shade_tri_begin", "fn shade_tri_read", "fn shade_tri_normal", "fn shade_organic_site", "fn shade_triplanar_project", "fn shade_hex_new"] {
            assert!(code.source.contains(name), "{name}");
        }
        let base_map = &code.source[code.source.find("fn shade_base_map").unwrap()..code.source.find("fn shade_material_map(").unwrap()];
        assert_eq!(base_map.matches("return").count(), 1, "{base_map}");
        assert!(code.ui_source.contains("fn shade_material_map(map: u32, uv: vec2<f32>) -> vec4<f32> {\n    return vec4<f32>(1.0);"));
        assert!(!code.ui_source.contains("shad_parts") && !code.medium_source.contains("shad_parts"));
    }

    #[test]
    fn material_maps_are_reachable_by_name() {
        let code = compile_code(&surface_with(
            "",
            "    if (has_texture(\"ColorMap\")) {\n        out.color = texture(\"ColorMap\", input.uv).rgb * texture(\"RoughnessMap\", input.uv).r;\n    }",
        ))
        .unwrap();
        assert!(code.texture_names.is_empty());
        for source in [&code.source, &code.ui_source] {
            assert!(source.contains("if (shade_has_material_map(0u))"), "{source}");
            assert!(source.contains("shade_material_map(0u, input.uv).rgb * shade_material_map(5u, input.uv).r"), "{source}");
        }
        assert!(code.source.contains("let shade_base = shade_base_surface(in, pbr_input.N);") && code.source.contains("input.color = shade_base.color;"));
        assert!(code.source.contains("out.color.a = shade_glow_alpha(out.color.a);"));
        assert!(code.ui_source.contains("fn shade_material_map(map: u32, uv: vec2<f32>) -> vec4<f32> {\n    return vec4<f32>(1.0);"));

        let declared = compile_code(&surface_with("@texture(\"ColorMap\")", "    out.color = texture(\"ColorMap\", input.uv).rgb;")).unwrap();
        assert_eq!(declared.texture_names, vec![String::from("ColorMap")]);
        assert!(declared.source.contains("textureSampleLevel(shad_texture_0, shad_sampler_0, input.uv, 0.0).rgb"));

        let height = compile_code(&surface_with("", "    out.color = texture(\"HeightMap\", input.uv).rgb;")).unwrap_err();
        assert!(height.contains("no matching @texture(\"HeightMap\")"), "{height}");

        let medium = compile_code("fn medium(input: MediumInput) -> MediumSample {\n    var sample = shade_medium(input);\n    sample.color = texture(\"ColorMap\", input.uvw.xy).rgb;\n    return sample;\n}").unwrap();
        assert!(medium.medium_source.contains("fn shade_material_map(") && medium.medium_source.contains("shade_material_map(0u, input.uvw.xy)"));
        assert!(medium.medium_ui_source.contains("fn shade_material_map("));

        let library = NodeLibrary::builtin();
        let mut graph = ShaderGraph::new();
        let output = graph.nodes[0].id;
        let maps = graph.add_node("MaterialMaps", [0.0, 0.0]);
        graph.connect(Endpoint { node: maps, port: "Emissive".into() }, Endpoint { node: output, port: "Emissive".into() });
        let compiled = compile(&graph, &library).unwrap();
        assert!(compiled.textures.is_empty());
        assert!(compiled.source.contains("shade_material_map(3u, (shade_uv)).rgb"), "{}", compiled.source);
        assert!(compiled.source.contains("shade_base.color") && compiled.source.contains("shade_base.occlusion"));
        assert!(compiled.ui_source.contains("let shade_base = shade_ui_base();") && compiled.ui_source.contains("shade_base.color"));
    }

    #[test]
    fn texture_slots_are_limited_with_a_clear_error() {
        let four = "@texture(\"A\")\n@texture(\"B\")\n@texture(\"C\")\n@texture(\"D\")";
        assert_eq!(compile_code(&surface_with(four, "")).unwrap().texture_names.len(), MAX_TEXTURES);
        let error = compile_code(&surface_with(&format!("{four}\n@texture(\"E\")"), "")).unwrap_err();
        assert!(error.contains("@texture(\"E\") would be texture 5") && error.contains("at most 4 textures"), "{error}");
        let mixed = compile_code(&surface_with("@texture(\"A\")\n@texture(\"B\")\n@texture(\"C\")\n@texture(3) \"textures/fixed.png\"\n@texture(\"D\")", "")).unwrap_err();
        assert!(mixed.contains("@texture(\"D\")") && mixed.contains("share the slots"), "{mixed}");

        let library = NodeLibrary::builtin();
        let mut graph = ShaderGraph::new();
        let output = graph.nodes[0].id;
        let first = graph.add_node("Texture", [0.0, 0.0]);
        graph.set_value(first, TEXTURE_NAME, NodeValue::Text("Pattern".into()));
        let second = graph.add_node("Texture", [0.0, 0.0]);
        graph.set_value(second, TEXTURE_NAME, NodeValue::Text("Pattern".into()));
        graph.set_value(second, "Path", NodeValue::Text("textures\\stripes.png".into()));
        let add = graph.add_node("Add", [0.0, 0.0]);
        graph.connect(Endpoint { node: first, port: "RGB".into() }, Endpoint { node: add, port: "A".into() });
        graph.connect(Endpoint { node: second, port: "HasImage".into() }, Endpoint { node: add, port: "B".into() });
        graph.connect(Endpoint { node: add, port: "Out".into() }, Endpoint { node: output, port: "BaseColor".into() });
        let compiled = compile(&graph, &library).unwrap();
        assert_eq!(compiled.texture_names, vec![String::from("Pattern")]);
        assert_eq!(compiled.textures, vec![String::from("textures/stripes.png")]);
        assert!(compiled.source.contains("select(0.0, 1.0, shade_has_texture(0u))"), "{}", compiled.source);
        assert!(compiled.ui_source.contains("select(0.0, 1.0, shade_has_texture(0u))"));

        let mut graph = ShaderGraph::new();
        let output = graph.nodes[0].id;
        let mut previous: Option<u32> = None;
        for index in 0..5 {
            let texture = graph.add_node("Texture", [0.0, 0.0]);
            graph.set_value(texture, TEXTURE_NAME, NodeValue::Text(format!("T{index}")));
            let add = graph.add_node("Add", [0.0, 0.0]);
            graph.connect(Endpoint { node: texture, port: "RGB".into() }, Endpoint { node: add, port: "A".into() });
            if let Some(previous) = previous {
                graph.connect(Endpoint { node: previous, port: "Out".into() }, Endpoint { node: add, port: "B".into() });
            }
            previous = Some(add);
        }
        graph.connect(Endpoint { node: previous.unwrap(), port: "Out".into() }, Endpoint { node: output, port: "BaseColor".into() });
        let error = compile(&graph, &library).unwrap_err();
        assert!(error.starts_with("The Texture node \"T") && error.contains("would be texture 5, but a shader can use at most 4 textures"), "{error}");
    }
}
