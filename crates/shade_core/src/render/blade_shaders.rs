const UNIFORM: &str = r#"
struct BladeUniform {
    color: vec4<f32>,
    tip: vec4<f32>,
    wind: vec4<f32>,
    flags: vec4<f32>,
    benders: array<vec4<f32>, 16>,
};

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> blade: BladeUniform;

fn blade_bend(root: vec3<f32>, world: vec3<f32>, t: f32, height: f32, phase: f32, time: f32) -> vec3<f32> {
    var bend = vec3<f32>(0.0);
    let stiffness = clamp(blade.wind.w, 0.0, 1.0);
    let idle = sin(time * 1.3 + phase * 6.2831853 + root.x * 0.37 + root.z * 0.29);
    bend += vec3<f32>(idle, 0.0, cos(time * 1.1 + phase * 4.0 + root.z * 0.31)) * 0.04 * (1.0 - stiffness * 0.7);
    if (blade.flags.x > 0.5) {
        let wind = blade.wind.xyz;
        let strength = length(wind);
        if (strength > 0.0001) {
            let direction = wind / strength;
            let gust = 0.65 + 0.35 * sin(time * 0.8 + dot(root.xz, direction.xz) * 0.06 + phase);
            let flutter = sin(time * (2.4 + phase) + root.x * 0.5 + root.z * 0.5) * 0.25;
            let amount = min(strength * 0.035 / (0.25 + stiffness), 1.4);
            bend += vec3<f32>(direction.x, 0.0, direction.z) * amount * (gust + flutter);
        }
    }
    if (blade.flags.y > 0.5) {
        for (var index = 0; index < 16; index++) {
            let bender = blade.benders[index];
            if (bender.w <= 0.0) {
                continue;
            }
            let offset = root - bender.xyz;
            let flat = vec2<f32>(offset.x, offset.z);
            let distance = length(flat);
            let reach = bender.w + height;
            if (distance < reach && abs(offset.y) < bender.w + height) {
                let push = (1.0 - distance / reach);
                let away = select(vec2<f32>(1.0, 0.0), flat / max(distance, 0.0001), distance > 0.0001);
                bend += vec3<f32>(away.x * push * 1.8, -push * 0.8, away.y * push * 1.8);
            }
        }
    }
    let offset = world - root;
    let length_offset = length(offset);
    if (length_offset < 0.00001) {
        return world;
    }
    let bent = offset + bend * height * t * t;
    return root + normalize(bent) * length_offset;
}
"#;

const MAIN_HEAD: &str = r#"import bevy_pbr::render::{
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing},
    forward_io::{Vertex, VertexOutput, FragmentOutput, decompress_vertex},
    mesh_functions,
    mesh_view_bindings::globals,
    view_transformations::position_world_to_clip,
};
"#;

const MAIN_BODY: &str = r#"
@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    var pbr_input = pbr_input_from_standard_material(in, is_front);
    var t = 0.5;
    @if(VERTEX_UVS_A) {
        t = in.uv.y;
    }
    var tint = vec3<f32>(1.0);
    @if(VERTEX_COLORS) {
        tint = in.color.rgb;
    }
    let gradient = mix(blade.color.rgb, blade.tip.rgb, t) * tint;
    pbr_input.material.base_color = vec4<f32>(pbr_input.material.base_color.rgb * gradient, 1.0);
    pbr_input.diffuse_occlusion = pbr_input.diffuse_occlusion * mix(0.35, 1.0, t);
    var out: FragmentOutput;
    out.color = apply_pbr_lighting(pbr_input);
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
    return out;
}
"#;

const VERTEX_HEAD: &str = r#"import bevy_pbr::render::{
    forward_io::{Vertex, VertexOutput, decompress_vertex},
    mesh_functions,
    mesh_view_bindings::globals,
    view_transformations::position_world_to_clip,
};
"#;

const VERTEX_BODY: &str = r#"
@vertex
fn vertex(vertex_in: Vertex) -> VertexOutput {
    var out: VertexOutput;
    let vertex = decompress_vertex(vertex_in, vertex_in.instance_index);
    let world_from_local = mesh_functions::get_world_from_local(vertex_in.instance_index);
    var world = mesh_functions::mesh_position_local_to_world(world_from_local, vec4<f32>(vertex.position, 1.0)).xyz;
    var t = 0.0;
    var phase = 0.0;
    var root = world;
    var height = 1.0;
    @if(VERTEX_UVS_A) {
        t = vertex.uv.y;
        out.uv = vertex.uv;
    }
    @if(VERTEX_COLORS) {
        out.color = vertex.color;
    }
    @if(VERTEX_UVS_B) {
        height = vertex.uv_b.x;
        phase = vertex.uv_b.y;
        out.uv_b = vertex.uv_b;
    }
    root = world - vec3<f32>(0.0, t * height, 0.0);
    world = blade_bend(root, world, t, height, phase, globals.time);
    @if(VERTEX_NORMALS) {
        out.world_normal = mesh_functions::mesh_normal_local_to_world(vertex.normal, vertex_in.instance_index);
    }
    out.world_position = vec4<f32>(world, 1.0);
    out.position = position_world_to_clip(world);
    @if(VERTEX_OUTPUT_INSTANCE_INDEX) {
        out.instance_index = vertex_in.instance_index;
    }
    @if(VISIBILITY_RANGE_DITHER) {
        out.visibility_range_dither = mesh_functions::get_visibility_range_dither_level(vertex_in.instance_index, world_from_local[3]);
    }
    return out;
}

"#;

const PREPASS_HEAD: &str = r#"import bevy_pbr::{
    prepass::io::{Vertex, VertexOutput, decompress_vertex},
    render::{mesh_functions, view_transformations::position_world_to_clip},
};
import bevy_render::globals::Globals;

@group(0) @binding(1) var<uniform> globals: Globals;
"#;

const PREPASS_BODY: &str = r#"
@vertex
fn vertex(vertex_in: Vertex) -> VertexOutput {
    var out: VertexOutput;
    let vertex = decompress_vertex(vertex_in, vertex_in.instance_index);
    let world_from_local = mesh_functions::get_world_from_local(vertex_in.instance_index);
    var world = mesh_functions::mesh_position_local_to_world(world_from_local, vec4<f32>(vertex.position, 1.0)).xyz;
    var t = 0.0;
    var phase = 0.0;
    var root = world;
    var height = 1.0;
    @if(VERTEX_UVS_A) {
        t = vertex.uv.y;
        out.uv = vertex.uv;
    }
    @if(VERTEX_COLORS) {
        out.color = vertex.color;
    }
    @if(VERTEX_UVS_B) {
        height = vertex.uv_b.x;
        phase = vertex.uv_b.y;
        out.uv_b = vertex.uv_b;
    }
    root = world - vec3<f32>(0.0, t * height, 0.0);
    world = blade_bend(root, world, t, height, phase, globals.time);
    out.world_position = vec4<f32>(world, 1.0);
    out.position = position_world_to_clip(world);
    @if(UNCLIPPED_DEPTH_ORTHO_EMULATION) {
        out.unclipped_depth = out.position.z;
        out.position.z = min(out.position.z, 1.0);
    }
    @if(NORMAL_PREPASS_OR_DEFERRED_PREPASS && VERTEX_NORMALS) {
        out.world_normal = mesh_functions::mesh_normal_local_to_world(vertex.normal, vertex_in.instance_index);
    }
    @if(MOTION_VECTOR_PREPASS) {
        out.previous_world_position = vec4<f32>(world, 1.0);
    }
    @if(VERTEX_OUTPUT_INSTANCE_INDEX) {
        out.instance_index = vertex_in.instance_index;
    }
    @if(VISIBILITY_RANGE_DITHER) {
        out.visibility_range_dither = mesh_functions::get_visibility_range_dither_level(vertex_in.instance_index, world_from_local[3]);
    }
    return out;
}
"#;

pub fn main_source() -> String {
    format!("{MAIN_HEAD}{UNIFORM}{VERTEX_BODY}{MAIN_BODY}")
}

pub fn vertex_source() -> String {
    format!("{VERTEX_HEAD}{UNIFORM}{VERTEX_BODY}")
}

pub fn prepass_source() -> String {
    format!("{PREPASS_HEAD}{UNIFORM}{PREPASS_BODY}")
}
