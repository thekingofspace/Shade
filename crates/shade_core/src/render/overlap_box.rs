use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use bevy::asset::{RenderAssetUsages, uuid_handle};
use bevy::prelude::*;
use bevy::render::storage::ShaderBuffer;
use bevy::shader::Shader;

use super::shad::ShaderGraphs;
use crate::overlap_box::{BASE, LayerKey, MAX_BOXES, MAX_REGIONS, Snapshot};
use crate::scene::ActiveProject;
use crate::shading::CompiledShader;

pub const OVERLAP_DATA: Handle<ShaderBuffer> = uuid_handle!("4b8e1f27-6c3d-4a95-b0e8-2d71c5a9f346");
pub const PART_COLOR_SHADER: Handle<Shader> = uuid_handle!("9a3c5e17-2b84-4f60-8d19-7e4b2c6a1f05");
pub const PART_PREPASS_SHADER: Handle<Shader> = uuid_handle!("c71d4a08-5e92-4b3f-a6c1-0f8e2d9b7a34");
pub const SHAD_PREPASS_SHADER: Handle<Shader> = uuid_handle!("5f2b8c46-9d17-4e03-b8a5-6c1e7f4d2a90");
pub const SHAD_OVERLAP_PREPASS_SHADER: Handle<Shader> = uuid_handle!("e8a41c73-0f5b-4d26-9c87-3b6d1a2e5f08");
pub const HIGHLIGHT_SHADER: Handle<Shader> = uuid_handle!("2d6f9b31-7a48-4c05-8e1d-5b3a0c7e9f62");
pub const HIGHLIGHT_OVERLAP_SHADER: Handle<Shader> = uuid_handle!("71c3e5a9-4b06-4d82-a7f1-9e2c8b5d0a13");

pub const PART_KEY_BINDING: u32 = 100;
pub const PART_DATA_BINDING: u32 = 101;
pub const SHAD_DATA_BINDING: u32 = 11;
pub const MEDIUM_DATA_BINDING: u32 = 11;
pub const HIGHLIGHT_DATA_BINDING: u32 = 1;

const ORDER_VECS: usize = MAX_REGIONS / 4;
const REGION_VECS: usize = 7;
const BOXES_AT: usize = 1;
const ORDER_AT: usize = BOXES_AT + MAX_BOXES;
const REGIONS_AT: usize = ORDER_AT + ORDER_VECS;
pub const DATA_VECS: usize = REGIONS_AT + MAX_REGIONS * REGION_VECS;

static EDGE_GLOW: AtomicBool = AtomicBool::new(false);

pub fn edge_glow_active() -> bool {
    EDGE_GLOW.load(Ordering::Relaxed)
}

pub fn encode_key(key: Option<LayerKey>) -> f32 {
    match key {
        Some(key) => (key.slot as u32 * 65536 + key.code as u32 + 1) as f32,
        None => 0.0,
    }
}

pub fn key_vector(key: Option<LayerKey>) -> UVec4 {
    match key {
        Some(key) => UVec4::new(key.slot as u32, key.code as u32, 1, 0),
        None => UVec4::ZERO,
    }
}

const MODULE: &str = r#"
struct ShadeOverlapRegion {
    axis_x: vec4<f32>,
    axis_y: vec4<f32>,
    axis_z: vec4<f32>,
    center: vec4<f32>,
    half: vec4<f32>,
    edge: vec4<f32>,
    flags: vec4<f32>,
};

struct ShadeOverlapData {
    header: vec4<f32>,
    boxes: array<vec4<u32>, {max_boxes}>,
    order: array<vec4<u32>, {order_vecs}>,
    regions: array<ShadeOverlapRegion, {max_regions}>,
};

@group(constants::MATERIAL_BIND_GROUP) @binding({binding}) var<storage, read> shade_overlap: ShadeOverlapData;

struct ShadeOverlapResult {
    owner: u32,
    edge: u32,
    weight: f32,
    across: f32,
    signed: f32,
};

fn shade_overlap_empty() -> ShadeOverlapResult {
    var result: ShadeOverlapResult;
    result.owner = 0u;
    result.edge = 0u;
    result.weight = 0.0;
    result.across = 0.0;
    result.signed = 0.0;
    return result;
}

fn shade_overlap_index(position: u32) -> u32 {
    let clamped = min(position, {max_regions}u - 1u);
    return min(shade_overlap.order[clamped / 4u][clamped % 4u], {max_regions}u - 1u);
}

fn shade_overlap_local(index: u32, point: vec3<f32>) -> vec3<f32> {
    let region = shade_overlap.regions[index];
    let offset = point - region.center.xyz;
    return vec3<f32>(dot(region.axis_x.xyz, offset), dot(region.axis_y.xyz, offset), dot(region.axis_z.xyz, offset));
}

fn shade_overlap_ellipse(point: vec2<f32>, radii: vec2<f32>) -> f32 {
    let safe = max(radii, vec2<f32>(0.0001));
    let k0 = length(point / safe);
    let k1 = length(point / (safe * safe));
    if (k1 <= 0.000001) {
        return -min(safe.x, safe.y);
    }
    return k0 * (k0 - 1.0) / k1;
}

fn shade_overlap_distance(index: u32, point: vec3<f32>) -> f32 {
    let region = shade_overlap.regions[index];
    let local = shade_overlap_local(index, point);
    let half = max(region.half.xyz, vec3<f32>(0.0001));
    let shape = u32(region.center.w + 0.5);
    if (shape == 1u) {
        if (abs(half.x - half.y) < 0.0001 && abs(half.y - half.z) < 0.0001) {
            return length(local) - half.x;
        }
        let k0 = length(local / half);
        let k1 = length(local / (half * half));
        if (k1 <= 0.000001) {
            return -min(half.x, min(half.y, half.z));
        }
        return k0 * (k0 - 1.0) / k1;
    }
    if (shape == 2u) {
        let radial = shade_overlap_ellipse(local.xz, half.xz);
        let vertical = abs(local.y) - half.y;
        let outside = vec2<f32>(radial, vertical);
        return length(max(outside, vec2<f32>(0.0))) + min(max(outside.x, outside.y), 0.0);
    }
    let outside = abs(local) - half;
    return length(max(outside, vec3<f32>(0.0))) + min(max(outside.x, max(outside.y, outside.z)), 0.0);
}

fn shade_overlap_bayer(position: vec2<f32>) -> f32 {
    var bayer = array<f32, 16>(0.0, 8.0, 2.0, 10.0, 12.0, 4.0, 14.0, 6.0, 3.0, 11.0, 1.0, 9.0, 15.0, 7.0, 13.0, 5.0);
    let cell = vec2<u32>(floor(max(position, vec2<f32>(0.0)))) % vec2<u32>(4u);
    return (bayer[cell.y * 4u + cell.x] + 0.5) / 16.0;
}

fn shade_overlap_resolve(slot: u32, point: vec3<f32>, dither: f32) -> ShadeOverlapResult {
    var result = shade_overlap_empty();
    let info = shade_overlap.boxes[min(slot, {max_boxes}u - 1u)];
    let count = min(info.y, {max_regions}u);
    for (var step = 0u; step < count; step++) {
        let index = shade_overlap_index(info.x + step);
        let region = shade_overlap.regions[index];
        let distance = shade_overlap_distance(index, point);
        let band = region.half.w * 0.5;
        if (band > 0.0 && abs(distance) < band) {
            let across = (distance + band) / (2.0 * band);
            let weight = 1.0 - abs(distance) / band;
            var claim = 1.0 - across;
{edge_eval}
            if (weight > result.weight) {
                result.edge = index + 1u;
                result.weight = weight;
                result.across = across;
                result.signed = distance;
            }
            let threshold = select(0.5, dither, region.flags.x > 0.5);
            if (claim > threshold) {
                result.owner = index + 1u;
                return result;
            }
        } else if (distance < 0.0) {
            result.owner = index + 1u;
            return result;
        }
    }
    return result;
}

fn shade_overlap_weight(slot: u32, code: u32, point: vec3<f32>) -> f32 {
    if (code == 65535u) {
        return 0.0;
    }
    let info = shade_overlap.boxes[min(slot, {max_boxes}u - 1u)];
    let count = min(info.y, {max_regions}u);
    var remaining = 1.0;
    for (var step = 0u; step < count; step++) {
        let index = shade_overlap_index(info.x + step);
        let region = shade_overlap.regions[index];
        let distance = shade_overlap_distance(index, point);
        let band = region.half.w * 0.5;
        var claim = select(0.0, 1.0, distance < 0.0);
        if (band > 0.0) {
            claim = 1.0 - smoothstep(-band, band, distance);
        }
        if (index + 1u == code) {
            return remaining * claim;
        }
        remaining = remaining * (1.0 - claim);
        if (remaining <= 0.0) {
            return 0.0;
        }
    }
    return select(0.0, remaining, code == 0u);
}

fn shade_overlap_decode(value: f32) -> vec4<u32> {
    let encoded = u32(max(value, 0.0) + 0.5);
    if (encoded == 0u) {
        return vec4<u32>(0u);
    }
    let packed = encoded - 1u;
    return vec4<u32>(packed / 65536u, packed % 65536u, 1u, 0u);
}

fn shade_overlap_luminance(strength: f32) -> f32 {
    return strength * 250.0 / (250.0 + strength);
}

fn shade_overlap_tint(result: ShadeOverlapResult, color: vec3<f32>) -> vec3<f32> {
    if (result.edge == 0u) {
        return color;
    }
    return mix(color, shade_overlap.regions[result.edge - 1u].edge.rgb, result.weight);
}

fn shade_overlap_light(result: ShadeOverlapResult) -> vec3<f32> {
    if (result.edge == 0u) {
        return vec3<f32>(0.0);
    }
    let region = shade_overlap.regions[result.edge - 1u];
    return region.edge.rgb * shade_overlap_luminance(region.edge.w) * result.weight;
}

fn shade_overlap_glow(result: ShadeOverlapResult) -> f32 {
    if (result.edge == 0u) {
        return 0.0;
    }
    return clamp(shade_overlap.regions[result.edge - 1u].edge.w * 0.1, 0.0, 2.0) * result.weight;
}

fn shade_overlap_glow_alpha(result: ShadeOverlapResult, alpha: f32) -> f32 {
    let glow = shade_overlap_glow(result);
    if (glow > 0.0 && alpha >= 0.999) {
        return max(alpha, 1.0 + glow);
    }
    return alpha;
}

fn shade_overlap_clip(value: f32, point: vec3<f32>, frag: vec2<f32>) -> ShadeOverlapResult {
    let key = shade_overlap_decode(value);
    if (key.z == 0u) {
        return shade_overlap_empty();
    }
    let result = shade_overlap_resolve(key.x, point, shade_overlap_bayer(frag));
    if (result.owner != key.y) {
        discard;
    }
    return result;
}

fn shade_overlap_weight_encoded(value: f32, point: vec3<f32>) -> f32 {
    let key = shade_overlap_decode(value);
    if (key.z == 0u) {
        return 1.0;
    }
    return shade_overlap_weight(key.x, key.y, point);
}
"#;

const PART_FUNCTIONS: &str = r#"
@group(constants::MATERIAL_BIND_GROUP) @binding({key_binding}) var<uniform> shade_overlap_key: vec4<u32>;

fn shade_overlap_part(point: vec3<f32>, frag: vec2<f32>, uv: vec2<f32>, pbr_input: ptr<function, pbr_types::PbrInput>) -> f32 {
    let key = shade_overlap_key;
{part_prepare}
    let result = shade_overlap_resolve(key.x, point, shade_overlap_bayer(frag));
    if (result.owner != key.y) {
        discard;
    }
    if (result.edge == 0u) {
        return 0.0;
    }
{part_shaded}
    let color = (*pbr_input).material.base_color;
    (*pbr_input).material.base_color = vec4<f32>(shade_overlap_tint(result, color.rgb), color.a);
    let emissive = (*pbr_input).material.emissive;
    (*pbr_input).material.emissive = vec4<f32>(emissive.rgb + shade_overlap_light(result), emissive.a);
    return shade_overlap_glow(result);
}

fn shade_overlap_prepass(point: vec3<f32>, frag: vec2<f32>, uv: vec2<f32>) {
    let key = shade_overlap_key;
{prepass_prepare}
    let result = shade_overlap_resolve(key.x, point, shade_overlap_bayer(frag));
    if (result.owner != key.y) {
        discard;
    }
}
"#;

const SHAD_FUNCTIONS: &str = r#"
fn shade_overlap_shad_tint(result: ShadeOverlapResult, pbr_input: ptr<function, pbr_types::PbrInput>) {
    if (result.edge == 0u) {
        return;
    }
    let color = (*pbr_input).material.base_color;
    (*pbr_input).material.base_color = vec4<f32>(shade_overlap_tint(result, color.rgb), color.a);
    let emissive = (*pbr_input).material.emissive;
    (*pbr_input).material.emissive = vec4<f32>(emissive.rgb + shade_overlap_light(result) / max(view.exposure, 0.000001), emissive.a);
}
"#;

const EDGE_EVAL: &str = r#"            let shader = u32(region.flags.y + 0.5);
            if (shader > 0u) {
                shade_edge.distance = across;
                shade_edge.signed = distance;
                shade_edge.inside = select(0.0, 1.0, distance < 0.0);
                shade_edge.cut_out = shade_overlap_cut;
                shade_edge.claim = claim;
                shade_edge.center = region.center.xyz;
                shade_edge.size = region.half.xyz * 2.0;
                shade_edge.shape = region.center.w;
                shade_edge.local = shade_overlap_local(index, point) / max(region.half.xyz * 2.0, vec3<f32>(0.0001));
                shade_edge.color = region.edge.rgb;
                shade_edge.glow = region.edge.w;
                var edge_input = shade_overlap_input;
                edge_input.alpha = claim;
                edge_input.position = point;
                let edge_output = shade_overlap_dispatch(shader, edge_input);
                claim = edge_output.alpha;
                if (weight > result.weight) {
                    shade_overlap_output = edge_output;
                    shade_overlap_shaded = true;
                }
            } else if (weight > result.weight) {
                shade_overlap_shaded = false;
            }
"#;

const PART_PREPARE: &str = r#"    shade_overlap_cut = select(0.0, 1.0, key.y != 0u);
    shade_overlap_shaded = false;
    shade_overlap_input.uv = uv;
    shade_overlap_input.position = point;
    shade_overlap_input.normal = (*pbr_input).N;
    shade_overlap_input.view = (*pbr_input).V;
    shade_overlap_input.time = shade_overlap.header.x;
    shade_overlap_input.color = (*pbr_input).material.base_color.rgb;
    shade_overlap_input.alpha = 1.0;
    shade_overlap_input.roughness = (*pbr_input).material.perceptual_roughness;
    shade_overlap_input.metalness = (*pbr_input).material.metallic;
    shade_overlap_input.emissive = (*pbr_input).material.emissive.rgb;
"#;

const PART_SHADED: &str = r#"    if (shade_overlap_shaded) {
        let output = shade_overlap_output;
        let color = (*pbr_input).material.base_color;
        (*pbr_input).material.base_color = vec4<f32>(output.color, color.a);
        (*pbr_input).material.perceptual_roughness = clamp(output.roughness, 0.045, 1.0);
        (*pbr_input).material.metallic = clamp(output.metallic, 0.0, 1.0);
        let emissive = (*pbr_input).material.emissive;
        (*pbr_input).material.emissive = vec4<f32>(max(output.emissive, vec3<f32>(0.0)), emissive.a);
        return shade_overlap_glow(result);
    }
"#;

const PREPASS_PREPARE: &str = r#"    shade_overlap_cut = select(0.0, 1.0, key.y != 0u);
    shade_overlap_shaded = false;
    shade_overlap_input.uv = uv;
    shade_overlap_input.position = point;
    shade_overlap_input.normal = vec3<f32>(0.0, 1.0, 0.0);
    shade_overlap_input.view = vec3<f32>(0.0, 1.0, 0.0);
    shade_overlap_input.time = shade_overlap.header.x;
    shade_overlap_input.color = vec3<f32>(1.0);
    shade_overlap_input.alpha = 1.0;
    shade_overlap_input.roughness = 0.5;
    shade_overlap_input.metalness = 0.0;
    shade_overlap_input.emissive = vec3<f32>(0.0);
"#;

const EDGE_STUBS: &str = r#"
var<private> shade_overlap_input: ShadeInput;
var<private> shade_overlap_output: ShadeOutput;
var<private> shade_overlap_shaded: bool;
var<private> shade_overlap_cut: f32;

fn shade_edge_sample(slot: u32, uv: vec2<f32>) -> vec4<f32> {
    return vec4<f32>(1.0);
}

fn shade_edge_sample_level(slot: u32, uv: vec2<f32>, level: f32) -> vec4<f32> {
    return vec4<f32>(1.0);
}

fn shade_edge_has_texture(slot: u32) -> bool {
    return false;
}

fn shade_edge_material_map(map: u32, uv: vec2<f32>) -> vec4<f32> {
    return vec4<f32>(1.0);
}

fn shade_edge_has_material_map(map: u32) -> bool {
    return false;
}

fn shade_edge_water(position: vec3<f32>, time: f32) -> f32 {
    return 0.0;
}
"#;

pub struct EdgeProgram {
    pub shaders: Vec<Arc<CompiledShader>>,
}

fn fill(template: &str, binding: u32) -> String {
    template
        .replace("{binding}", &binding.to_string())
        .replace("{key_binding}", &PART_KEY_BINDING.to_string())
        .replace("{max_boxes}", &MAX_BOXES.to_string())
        .replace("{max_regions}", &MAX_REGIONS.to_string())
        .replace("{order_vecs}", &ORDER_VECS.to_string())
}

pub fn basic_module(binding: u32) -> String {
    fill(MODULE, binding).replace("{edge_eval}\n", "")
}

pub fn shad_module() -> String {
    let mut module = basic_module(SHAD_DATA_BINDING);
    module.push_str(SHAD_FUNCTIONS);
    module
}

fn is_identifier(character: char) -> bool {
    character.is_ascii_alphanumeric() || character == '_'
}

fn replace_word(text: &str, word: &str, replacement: &str) -> String {
    let mut output = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(found) = rest.find(word) {
        let before = rest[..found].chars().next_back();
        let after = rest[found + word.len()..].chars().next();
        output.push_str(&rest[..found]);
        if before.is_some_and(is_identifier) || after.is_some_and(is_identifier) {
            output.push_str(word);
        } else {
            output.push_str(replacement);
        }
        rest = &rest[found + word.len()..];
    }
    output.push_str(rest);
    output
}

fn top_level_functions(code: &str) -> Vec<String> {
    let mut names = Vec::new();
    for line in code.lines() {
        let Some(rest) = line.strip_prefix("fn ") else {
            continue;
        };
        let name: String = rest.trim_start().chars().take_while(|character| is_identifier(*character)).collect();
        if !name.is_empty() && !names.contains(&name) {
            names.push(name);
        }
    }
    names
}

fn edge_function(shader: &CompiledShader, index: usize) -> (String, String) {
    let name = format!("shade_edge_fn_{index}");
    if shader.edge_graph {
        return (replace_word(&shader.edge_source, "shade_edge_main", &name), name);
    }
    let mut code = shader.edge_source.clone();
    for function in top_level_functions(&shader.edge_source) {
        code = replace_word(&code, &function, &format!("{function}_e{index}"));
    }
    (code, format!("surface_e{index}"))
}

pub fn part_module(binding: u32, program: Option<&EdgeProgram>) -> String {
    let shaders = program.map(|program| program.shaders.as_slice()).unwrap_or(&[]);
    if shaders.is_empty() {
        let mut module = fill(MODULE, binding).replace("{edge_eval}\n", "");
        module.push_str(&fill(PART_FUNCTIONS, binding).replace("{part_prepare}\n", "").replace("{part_shaded}\n", "").replace("{prepass_prepare}\n", ""));
        return module;
    }
    let mut module = fill(MODULE, binding).replace("{edge_eval}\n", EDGE_EVAL);
    module.push_str(&fill(PART_FUNCTIONS, binding).replace("{part_prepare}\n", PART_PREPARE).replace("{part_shaded}\n", PART_SHADED).replace("{prepass_prepare}\n", PREPASS_PREPARE));
    module.push_str(&crate::shading::compile::edge_prelude());
    module.push_str(EDGE_STUBS);
    let mut helpers: Vec<&String> = Vec::new();
    for shader in shaders {
        for helper in &shader.edge_helpers {
            if !helpers.contains(&helper) {
                helpers.push(helper);
            }
        }
    }
    for helper in helpers {
        module.push('\n');
        module.push_str(helper);
        module.push('\n');
    }
    let mut dispatch = String::from("\nfn shade_overlap_dispatch(shader: u32, input: ShadeInput) -> ShadeOutput {\n    switch shader {\n");
    for (index, shader) in shaders.iter().enumerate() {
        let (code, entry) = edge_function(shader, index + 1);
        module.push('\n');
        module.push_str(&code);
        module.push('\n');
        dispatch.push_str(&format!("        case {}u: {{\n            return {entry}(input);\n        }}\n", index + 1));
    }
    dispatch.push_str("        default: {\n            return shade_output(input);\n        }\n    }\n}\n");
    module.push_str(&dispatch);
    module
}

pub fn part_color_source(program: Option<&EdgeProgram>) -> String {
    let mut source = String::from(super::shadow_dither::PART_COLOR_SOURCE);
    source.push_str(&part_module(PART_DATA_BINDING, program));
    source
}

pub fn part_prepass_source(program: Option<&EdgeProgram>) -> String {
    let mut source = String::from(super::shadow_dither::PREPASS_SOURCE);
    source.push_str(&part_module(PART_DATA_BINDING, program));
    source
}

const SHAD_PREPASS: &str = r#"import bevy_pbr::{
    prepass::{bindings as prepass_bindings, io as prepass_io},
    render::mesh_view_bindings::view,
};

struct ShadUniform {
    color: vec4<f32>,
    surface: vec4<f32>,
    emissive: vec4<f32>,
    extra: vec4<f32>,
    params: array<vec4<f32>, 16>,
};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> shad: ShadUniform;

@if(PREPASS_FRAGMENT)
@fragment
fn fragment(in: prepass_io::VertexOutput) -> prepass_io::FragmentOutput {
@if(SHADE_OVERLAP)
    _ = shade_overlap_clip(shad.extra.w, in.world_position.xyz, in.position.xy);
    var out: prepass_io::FragmentOutput;
@if(NORMAL_PREPASS)
    out.normal = vec4(in.world_normal * 0.5 + vec3(0.5), 1.0);
@if(UNCLIPPED_DEPTH_ORTHO_EMULATION)
    out.frag_depth = in.unclipped_depth;
@if(MOTION_VECTOR_PREPASS) {
    let clip_position_t = view.unjittered_clip_from_world * in.world_position;
    let clip_position = clip_position_t.xy / clip_position_t.w;
    let previous_clip_position_t = prepass_bindings::previous_view_uniforms.unjittered_clip_from_world * in.previous_world_position;
    let previous_clip_position = previous_clip_position_t.xy / previous_clip_position_t.w;
    out.motion_vector = (clip_position - previous_clip_position) * vec2(0.5, -0.5);
}
    return out;
}
@else
@fragment
fn fragment(in: prepass_io::VertexOutput) {
@if(SHADE_OVERLAP)
    _ = shade_overlap_clip(shad.extra.w, in.world_position.xyz, in.position.xy);
}
"#;

const HIGHLIGHT: &str = include_str!("highlight.wesl");

pub fn register_static_shaders(shaders: &mut Assets<Shader>) {
    let insert = |shaders: &mut Assets<Shader>, handle: &Handle<Shader>, source: String, path: &str| {
        shaders.insert(handle.id(), Shader::from_wesl(source, path)).expect("overlap shader handles are free");
    };
    insert(shaders, &PART_COLOR_SHADER, part_color_source(None), "shade/overlap_part_color.wesl");
    insert(shaders, &PART_PREPASS_SHADER, part_prepass_source(None), "shade/overlap_shadow_dither.wesl");
    insert(shaders, &SHAD_PREPASS_SHADER, String::from(SHAD_PREPASS), "shade/shad_prepass.wesl");
    insert(shaders, &SHAD_OVERLAP_PREPASS_SHADER, format!("{SHAD_PREPASS}{}", basic_module(SHAD_DATA_BINDING)), "shade/overlap_shad_prepass.wesl");
    insert(shaders, &HIGHLIGHT_SHADER, String::from(HIGHLIGHT), "shade/highlight_mask.wesl");
    insert(shaders, &HIGHLIGHT_OVERLAP_SHADER, format!("{HIGHLIGHT}{}", basic_module(HIGHLIGHT_DATA_BINDING)), "shade/overlap_highlight_mask.wesl");
}

#[derive(Resource, Default)]
pub struct OverlapRenderer {
    seen: Option<Arc<Snapshot>>,
    program: Vec<u64>,
    paths: Vec<String>,
    timed: bool,
    pending: bool,
}

fn pack(snapshot: &Snapshot, program: &[String], time: f32) -> Vec<[f32; 4]> {
    let mut data = vec![[0.0f32; 4]; DATA_VECS];
    data[0] = [time, snapshot.regions.len() as f32, 0.0, 0.0];
    let bits = |value: u32| f32::from_bits(value);
    let mut cursor = 0u32;
    for entry in &snapshot.boxes {
        let start = cursor;
        for region in snapshot.ordered(entry.slot) {
            if cursor as usize >= MAX_REGIONS {
                break;
            }
            let index = region.code.saturating_sub(1) as u32;
            data[ORDER_AT + cursor as usize / 4][cursor as usize % 4] = bits(index);
            cursor += 1;
        }
        if (entry.slot as usize) < MAX_BOXES {
            data[BOXES_AT + entry.slot as usize] = [bits(start), bits(cursor - start), 0.0, 0.0];
        }
    }
    for region in &snapshot.regions {
        if region.code == BASE || region.code as usize > MAX_REGIONS {
            continue;
        }
        let at = REGIONS_AT + (region.code as usize - 1) * REGION_VECS;
        let rotation = region.cframe.rotation;
        let center = region.cframe.position;
        let color = region.edge_color.to_bevy().to_linear();
        let shader = program.iter().position(|path| !region.edge_shader.is_empty() && *path == region.edge_shader).map_or(0.0, |index| (index + 1) as f32);
        let shape = match region.shape {
            crate::enums::LayerShape::Box => 0.0,
            crate::enums::LayerShape::Sphere => 1.0,
            crate::enums::LayerShape::Cylinder => 2.0,
        };
        data[at] = [rotation.x_axis.x, rotation.x_axis.y, rotation.x_axis.z, 0.0];
        data[at + 1] = [rotation.y_axis.x, rotation.y_axis.y, rotation.y_axis.z, 0.0];
        data[at + 2] = [rotation.z_axis.x, rotation.z_axis.y, rotation.z_axis.z, 0.0];
        data[at + 3] = [center.x, center.y, center.z, shape];
        data[at + 4] = [region.half.x, region.half.y, region.half.z, region.edge_width.max(0.0)];
        data[at + 5] = [color.red, color.green, color.blue, region.edge_glow.max(0.0)];
        data[at + 6] = [if region.edge_feather { 1.0 } else { 0.0 }, shader, region.code as f32, 0.0];
    }
    data
}

pub struct OverlapRenderPlugin;

impl Plugin for OverlapRenderPlugin {
    fn build(&self, app: &mut App) {
        app.world_mut()
            .resource_mut::<Assets<ShaderBuffer>>()
            .insert(OVERLAP_DATA.id(), ShaderBuffer::new(vec![[0.0f32; 4]; DATA_VECS], RenderAssetUsages::RENDER_WORLD))
            .expect("overlap data handle is free");
        register_static_shaders(&mut app.world_mut().resource_mut::<Assets<Shader>>());
        app.init_resource::<OverlapRenderer>();
    }
}

fn edge_paths(snapshot: &Snapshot) -> Vec<String> {
    let mut paths: Vec<String> = Vec::new();
    for region in &snapshot.regions {
        if !region.edge_shader.is_empty() && !paths.contains(&region.edge_shader) {
            paths.push(region.edge_shader.clone());
        }
    }
    paths
}

pub fn upload_overlap(
    mut renderer: ResMut<OverlapRenderer>,
    mut buffers: ResMut<Assets<ShaderBuffer>>,
    mut shaders: ResMut<Assets<Shader>>,
    mut graphs: ResMut<ShaderGraphs>,
    project: Option<Res<ActiveProject>>,
    time: Res<Time>,
) {
    let snapshot = crate::overlap_box::snapshot();
    let fresh = renderer.seen.as_ref().is_none_or(|seen| !Arc::ptr_eq(seen, &snapshot));
    if !fresh && !renderer.timed && !renderer.pending {
        return;
    }
    let root = project.as_ref().map(|project| project.vfs.root().to_path_buf());
    let wanted = edge_paths(&snapshot);
    let mut compiled = Vec::new();
    let mut pending = false;
    if let Some(root) = root.as_deref() {
        for path in &wanted {
            match compile_edge(&mut graphs, root, path) {
                Some(shader) => compiled.push((path.clone(), shader)),
                None => pending |= graphs.error_for(&root.join(path)).is_none(),
            }
        }
    }
    let ids: Vec<u64> = compiled.iter().map(|(_, shader)| shader.id).collect();
    if ids != renderer.program {
        let program = EdgeProgram { shaders: compiled.iter().map(|(_, shader)| shader.clone()).collect() };
        let program = (!program.shaders.is_empty()).then_some(&program);
        let _ = shaders.insert(PART_COLOR_SHADER.id(), Shader::from_wesl(part_color_source(program), "shade/overlap_part_color.wesl"));
        let _ = shaders.insert(PART_PREPASS_SHADER.id(), Shader::from_wesl(part_prepass_source(program), "shade/overlap_shadow_dither.wesl"));
        renderer.program = ids;
        renderer.paths = compiled.iter().map(|(path, _)| path.clone()).collect();
    }
    EDGE_GLOW.store(snapshot.regions.iter().any(|region| region.edge_width > 0.0 && region.edge_glow > 0.0), Ordering::Relaxed);
    let data = pack(&snapshot, &renderer.paths, time.elapsed_secs_wrapped());
    if let Some(mut buffer) = buffers.get_mut(OVERLAP_DATA.id()) {
        *buffer = ShaderBuffer::new(data, RenderAssetUsages::RENDER_WORLD);
    }
    renderer.timed = compiled.iter().any(|(_, shader)| shader.edge_source.contains(".time"));
    renderer.pending = pending;
    renderer.seen = Some(snapshot);
}

fn compile_edge(graphs: &mut ShaderGraphs, root: &Path, path: &str) -> Option<Arc<CompiledShader>> {
    let full = super::parts::map_path(root, path)?;
    graphs.compiled(&full, Some(root)).filter(|shader| !shader.edge_source.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edge_code_is_renamed_per_program_slot() {
        let code = crate::shading::compile_code("fn helper(x: f32) -> f32 {\n    return x * 2.0;\n}\n\nfn surface(input: ShadeInput) -> ShadeOutput {\n    var out = shade_output(input);\n    out.alpha = helper(edge_info().distance);\n    return out;\n}\n").unwrap();
        let (renamed, entry) = edge_function(&code, 3);
        assert_eq!(entry, "surface_e3");
        assert!(renamed.contains("fn helper_e3(x: f32)") && renamed.contains("helper_e3(edge_info().distance)"), "{renamed}");
        assert!(renamed.contains("fn surface_e3(input: ShadeInput)"));
        assert!(!renamed.contains("fn surface("));
        let module = part_module(PART_DATA_BINDING, Some(&EdgeProgram { shaders: vec![Arc::new(code)] }));
        assert!(module.contains("case 1u: {\n            return surface_e1(input);"), "{module}");
        assert!(module.contains("var<private> shade_overlap_input: ShadeInput;"));
        assert!(part_module(PART_DATA_BINDING, None).contains("fn shade_overlap_part("));
        assert!(!part_module(PART_DATA_BINDING, None).contains("shade_overlap_dispatch"));
    }

    #[test]
    fn keys_encode_exactly_in_floats() {
        let key = LayerKey { slot: 63, code: u16::MAX };
        let encoded = encode_key(Some(key)) as u32 - 1;
        assert_eq!((encoded / 65536, encoded % 65536), (63, u16::MAX as u32));
        assert_eq!(encode_key(None), 0.0);
        assert_eq!(DATA_VECS, 1 + MAX_BOXES + MAX_REGIONS / 4 + MAX_REGIONS * 7);
    }
}
