const SLOTS: &str = r#"
struct VoxelSlots {
    colors: array<vec4<f32>, 4>,
    surface: array<vec4<f32>, 4>,
    emissive: array<vec4<f32>, 4>,
    waves: array<vec4<f32>, 4>,
    water_a: array<vec4<f32>, 4>,
    water_b: array<vec4<f32>, 4>,
    water_c: array<vec4<f32>, 4>,
    water_d: array<vec4<f32>, 4>,
    trains: array<vec4<f32>, VOXEL_TRAIN_SLOTS>,
};

fn voxel_hash(p: vec2<f32>) -> f32 {
    let q = vec2<u32>(bitcast<u32>(i32(p.x)), bitcast<u32>(i32(p.y)));
    var n = (q.x * 0x27d4eb2du) ^ ((q.y * 0x165667b1u) + 0x9e3779b9u);
    n = (n ^ (n >> 15u)) * 0x85ebca6bu;
    n = (n ^ (n >> 13u)) * 0xc2b2ae35u;
    n = n ^ (n >> 16u);
    return f32(n & 0x00ffffffu) / 16777215.0;
}

fn voxel_noise(p: vec2<f32>) -> f32 {
    let cell = floor(p);
    let local = fract(p);
    let blend = local * local * (3.0 - 2.0 * local);
    let a = voxel_hash(cell);
    let b = voxel_hash(cell + vec2<f32>(1.0, 0.0));
    let c = voxel_hash(cell + vec2<f32>(0.0, 1.0));
    let d = voxel_hash(cell + vec2<f32>(1.0, 1.0));
    return mix(mix(a, b, blend.x), mix(c, d, blend.x), blend.y);
}

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> voxel: VoxelSlots;

struct VoxelWave {
    offset: vec3<f32>,
    slope: vec3<f32>,
    fold: vec3<f32>,
    amplitude: f32,
};

fn voxel_wave_add(sum: ptr<function, VoxelWave>, flat: vec2<f32>, slot: i32, weight: f32, time: f32, blur: f32) {
    let count = i32(voxel.waves[slot].y);
    for (var index = 0; index < count; index++) {
        let base = (slot * VOXEL_WAVE_TRAINS + index) * 2;
        let motion = voxel.trains[base];
        let shape = voxel.trains[base + 1];
        let k = motion.z;
        let theta = k * dot(motion.xy, flat) - time * motion.w + shape.z;
        let s = sin(theta);
        let c = cos(theta);
        let length = 6.2831853 / max(k, 0.0001);
        let soft = (1.0 - smoothstep(length * 30.0, length * 110.0, blur)) * weight;
        (*sum).offset += vec3<f32>(motion.x * shape.y * c, shape.x * s, motion.y * shape.y * c) * weight;
        (*sum).slope += vec3<f32>(motion.x * k * shape.x * c, k * shape.y * s, motion.y * k * shape.x * c) * soft;
        (*sum).fold += vec3<f32>(motion.x * motion.x, motion.y * motion.y, motion.x * motion.y) * (k * shape.y * s * soft);
    }
    (*sum).amplitude += voxel.waves[slot].z * weight;
}

fn voxel_wave(flat: vec2<f32>, weights: vec4<f32>, time: f32, blur: f32) -> VoxelWave {
    var sum: VoxelWave;
    for (var slot = 0; slot < 4; slot++) {
        let weight = weights[slot];
        if (voxel.waves[slot].x < 0.5 || weight <= 0.0) {
            continue;
        }
        voxel_wave_add(&sum, flat, slot, weight, time, blur);
    }
    return sum;
}

fn voxel_wave_normal(normal: vec3<f32>, wave: VoxelWave) -> vec3<f32> {
    return normalize(normal - wave.slope * max(normal.y, 0.0));
}

fn voxel_weights(color: vec4<f32>) -> vec4<f32> {
    let weights = max(color, vec4<f32>(0.0));
    return weights / max(weights.x + weights.y + weights.z + weights.w, 0.0001);
}
"#;

const MAIN_HEAD: &str = r#"import bevy_pbr::render::{
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing},
    forward_io::{Vertex, VertexOutput, FragmentOutput, decompress_vertex},
    mesh_functions,
    mesh_view_bindings::{globals, view, lights},
    view_transformations::position_world_to_clip,
};
"#;

const MAIN_BODY: &str = r#"
@group(constants::MATERIAL_BIND_GROUP) @binding(101) var voxel_texture_0: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(102) var voxel_sampler_0: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(103) var voxel_texture_1: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(104) var voxel_sampler_1: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(105) var voxel_texture_2: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(106) var voxel_sampler_2: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(107) var voxel_texture_3: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(108) var voxel_sampler_3: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(109) var voxel_foam_map: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(110) var voxel_foam_sampler: sampler;

fn voxel_foam_coverage(position: vec3<f32>) -> f32 {
    let fade = 1.0 - smoothstep(VOXEL_FOAM_FADE * 0.8, VOXEL_FOAM_FADE, length(position.xz - view.world_position.xz));
    let foam = textureSampleLevel(voxel_foam_map, voxel_foam_sampler, position.xz / VOXEL_FOAM_SPAN, 0.0);
    return min(foam.r + foam.g, 1.0) * fade;
}

@vertex
fn vertex(vertex_in: Vertex) -> VertexOutput {
    var out: VertexOutput;
    let vertex = decompress_vertex(vertex_in, vertex_in.instance_index);
    let world_from_local = mesh_functions::get_world_from_local(vertex_in.instance_index);
    var world = mesh_functions::mesh_position_local_to_world(world_from_local, vec4<f32>(vertex.position, 1.0));
    var weights = vec4<f32>(1.0, 0.0, 0.0, 0.0);
    @if(VERTEX_COLORS) {
        weights = voxel_weights(vertex.color);
        out.color = vertex.color;
    }
    @if(VERTEX_UVS_A) {
        out.uv = vertex.uv;
    }
    let wave = voxel_wave(world.xz, weights, globals.time, 0.0);
    world = vec4<f32>(world.xyz + wave.offset, world.w);
    @if(VERTEX_NORMALS) {
        let normal = mesh_functions::mesh_normal_local_to_world(vertex.normal, vertex_in.instance_index);
        out.world_normal = voxel_wave_normal(normal, wave);
    }
    out.world_position = world;
    out.position = position_world_to_clip(world.xyz);
    @if(VERTEX_OUTPUT_INSTANCE_INDEX) {
        out.instance_index = vertex_in.instance_index;
    }
    @if(VISIBILITY_RANGE_DITHER) {
        out.visibility_range_dither = mesh_functions::get_visibility_range_dither_level(vertex_in.instance_index, world_from_local[3]);
    }
    return out;
}

fn triplanar(texture: texture_2d<f32>, texture_sampler: sampler, position: vec3<f32>, normal: vec3<f32>, tile: f32) -> vec3<f32> {
    let weights = pow(abs(normal), vec3<f32>(4.0));
    let blend = weights / max(weights.x + weights.y + weights.z, 0.0001);
    let scale = 1.0 / max(tile, 0.01);
    let x = textureSample(texture, texture_sampler, position.zy * scale).rgb;
    let y = textureSample(texture, texture_sampler, position.xz * scale).rgb;
    let z = textureSample(texture, texture_sampler, position.xy * scale).rgb;
    return x * blend.x + y * blend.y + z * blend.z;
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    var pbr_input = pbr_input_from_standard_material(in, is_front);
    var weights = vec4<f32>(1.0, 0.0, 0.0, 0.0);
    @if(VERTEX_COLORS) {
        weights = voxel_weights(in.color);
    }
    let position = in.world_position.xyz;
    let normal = normalize(in.world_normal);
    var samples = array<vec3<f32>, 4>(
        triplanar(voxel_texture_0, voxel_sampler_0, position, normal, voxel.surface[0].z),
        triplanar(voxel_texture_1, voxel_sampler_1, position, normal, voxel.surface[1].z),
        triplanar(voxel_texture_2, voxel_sampler_2, position, normal, voxel.surface[2].z),
        triplanar(voxel_texture_3, voxel_sampler_3, position, normal, voxel.surface[3].z),
    );
    var color = vec3<f32>(0.0);
    var roughness = 0.0;
    var metallic = 0.0;
    var emissive = vec3<f32>(0.0);
    for (var slot = 0; slot < 4; slot++) {
        let weight = weights[slot];
        var albedo = voxel.colors[slot].rgb;
        if (voxel.colors[slot].a > 0.5) {
            albedo = albedo * samples[slot];
        }
        color += albedo * weight;
        roughness += voxel.surface[slot].x * weight;
        metallic += voxel.surface[slot].y * weight;
        emissive += voxel.emissive[slot].rgb * weight;
    }
    var water = 0.0;
    for (var slot = 0; slot < 4; slot++) {
        if (voxel.waves[slot].x > 0.5) {
            water += weights[slot];
        }
    }
    var scatter = vec3<f32>(0.0);
    var reflectance = 0.5;
    var shallow = vec3<f32>(0.0);
    var deep = vec3<f32>(0.0);
    var clarity = 0.0;
    var custom = 0.0;
    var tuning = vec4<f32>(0.0);
    var foam_tone = vec3<f32>(0.0);
    var water_reflectance = 0.0;
    for (var slot = 0; slot < 4; slot++) {
        if (voxel.waves[slot].x > 0.5) {
            let share = weights[slot] / max(water, 0.0001);
            shallow += voxel.water_a[slot].rgb * share;
            clarity += voxel.water_a[slot].w * share;
            deep += voxel.water_b[slot].rgb * share;
            custom += voxel.water_b[slot].w * share;
            tuning += voxel.water_c[slot] * share;
            foam_tone += voxel.water_d[slot].rgb * share;
            water_reflectance += voxel.water_d[slot].w * share;
        }
    }
    var depth = -1.0;
    @if(VERTEX_UVS_A) {
        if (in.uv.y > 0.5) {
            depth = in.uv.x;
        }
    }
    if (water > 0.01) {
        let time = globals.time;
        let to_eye = view.world_position - position;
        let distance = length(to_eye);
        var origin = position.xz;
        for (var iteration = 0; iteration < 3; iteration++) {
            let guess = voxel_wave(origin, weights, time, 0.0);
            let error = origin + guess.offset.xz - position.xz;
            let determinant = max((1.0 - guess.fold.x) * (1.0 - guess.fold.y) - guess.fold.z * guess.fold.z, 0.05);
            origin -= vec2<f32>((1.0 - guess.fold.y) * error.x + guess.fold.z * error.y, guess.fold.z * error.x + (1.0 - guess.fold.x) * error.y) / determinant;
        }
        let wave = voxel_wave(origin, weights, time, distance);
        let height = wave.offset.y / max(wave.amplitude, 0.01);
        let top = smoothstep(0.2, 0.6, normal.y);
        let surface = normalize(vec3<f32>(-wave.slope.x, 1.0 - wave.slope.y, -wave.slope.z));
        var shading = normalize(mix(normal, surface, water * top));
        let near = 1.0 - smoothstep(25.0, 160.0, distance);
        let detail_a = origin * 0.8 + vec2<f32>(time * 0.45, time * 0.3);
        let detail_b = origin * 2.1 + vec2<f32>(-time * 0.7, time * 0.55);
        let e = 0.08;
        let base_a = voxel_noise(detail_a);
        let base_b = voxel_noise(detail_b);
        let slope_a = vec2<f32>(voxel_noise(detail_a + vec2<f32>(e, 0.0)) - base_a, voxel_noise(detail_a + vec2<f32>(0.0, e)) - base_a) / e;
        let slope_b = vec2<f32>(voxel_noise(detail_b + vec2<f32>(e, 0.0)) - base_b, voxel_noise(detail_b + vec2<f32>(0.0, e)) - base_b) / e;
        let ripple = (slope_a * 0.1 + slope_b * 0.045) * water * top * near * tuning.z;
        shading = normalize(shading + vec3<f32>(-ripple.x, 0.0, -ripple.y));
        let eye = to_eye / max(distance, 0.0001);
        let mirrored = reflect(-eye, shading);
        let below = smoothstep(0.0, 0.3, -mirrored.y) * water * top;
        let lifted = eye + normalize(vec3<f32>(mirrored.x, max(mirrored.y, 0.02), mirrored.z));
        if (mirrored.y < 0.02 && length(lifted) > 0.001) {
            shading = normalize(mix(shading, normalize(lifted), water * top));
        }
        let streaks = voxel_noise(origin * 0.45 + vec2<f32>(time * 0.12, time * 0.05)) * 0.55 + voxel_noise(origin * 1.6 - vec2<f32>(0.0, time * 0.3)) * 0.3 + voxel_noise(origin * 4.0 + vec2<f32>(time * 0.5)) * 0.15;
        let jacobian = (1.0 - wave.fold.x) * (1.0 - wave.fold.y) - wave.fold.z * wave.fold.z;
        let rough_sea = smoothstep(0.6, 3.2, wave.amplitude / max(water, 0.01));
        let breaking = smoothstep(mix(0.42, 0.22, rough_sea), mix(0.6, 0.42, rough_sea), 1.0 - jacobian) * smoothstep(-0.05, 0.35, height);
        let whitecap = breaking * mix(0.4, 1.0, rough_sea) * smoothstep(0.3, 0.6, streaks) * top * tuning.x;
        let shore = smoothstep(0.2, 0.6, water) * (1.0 - smoothstep(0.82, 0.97, water));
        let surge = 0.5 + 0.5 * sin(time * 1.6 - (origin.x + origin.y) * 0.12);
        let wake = min(voxel_foam_coverage(vec3<f32>(origin.x, position.y, origin.y)), 1.0) * 0.84;
        let coverage = clamp(wake + whitecap * 1.3 + shore * (0.35 + 0.45 * surge) * tuning.y, 0.0, 1.0);
        let bubbles = voxel_noise(origin * 1.3 + vec2<f32>(time * 0.21, -time * 0.16)) * 0.5 + voxel_noise(origin * 3.7 - vec2<f32>(time * 0.35, time * 0.27)) * 0.33 + voxel_noise(origin * 9.0 + vec2<f32>(time * 0.6, 0.0)) * 0.17;
        let threshold = 1.0 - coverage * 0.88;
        let foam = smoothstep(threshold - 0.12, threshold + 0.16, bubbles) * smoothstep(0.01, 0.12, coverage) * water;
        if (custom > 0.01 && depth >= 0.0) {
            let murk = 1.0 - exp(-depth / max(clarity, 0.01));
            let body = mix(shallow, deep, murk);
            color = mix(color, body, custom * 0.85 * water * (1.0 - foam));
        }
        let hue = color / max(max(color.r, color.g), max(color.b, 0.0001));
        let tint = mix(mix(hue, vec3<f32>(0.1, 0.85, 0.7), 0.55) * 0.3, shallow * 0.45, custom);
        let thickness = smoothstep(-0.3, 1.0, height);
        color = mix(color, tint * 0.6, (thickness * thickness * 0.22 + shore * 0.4) * water * (1.0 - foam));
        if (lights.n_directional_lights > 0u) {
            let sun = lights.directional_lights[0];
            let to_sun = sun.direction_to_light;
            let through = normalize(to_sun + shading * 0.6);
            let back = pow(clamp(dot(eye, -through), 0.0, 1.0), 3.0);
            let daylight = clamp(to_sun.y * 5.0 + 0.2, 0.0, 1.0);
            let amount = (0.1 + 1.8 * back) * thickness * thickness * daylight * water * (1.0 - foam) * top;
            scatter = tint * amount * sun.color.rgb * view.exposure * 0.3183 * tuning.w;
        }
        color = mix(color, foam_tone * (0.86 + 0.14 * bubbles), foam * 0.9);
        roughness = mix(roughness, max(roughness, 0.14), smoothstep(80.0, 400.0, distance) * water);
        roughness = mix(roughness, 0.7, foam);
        reflectance = mix(mix(0.5, water_reflectance, water), 0.2, below);
        pbr_input.N = normalize(mix(shading, surface, foam * 0.6));
    }
    pbr_input.material.base_color = vec4<f32>(color, 1.0);
    pbr_input.material.perceptual_roughness = clamp(roughness, 0.089, 1.0);
    pbr_input.material.metallic = clamp(metallic, 0.0, 1.0);
    pbr_input.material.emissive = vec4<f32>(emissive, 1.0);
    pbr_input.material.reflectance = vec3<f32>(reflectance);
    var out: FragmentOutput;
    out.color = apply_pbr_lighting(pbr_input);
    out.color = vec4<f32>(out.color.rgb + scatter, out.color.a);
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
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
    var world = mesh_functions::mesh_position_local_to_world(world_from_local, vec4<f32>(vertex.position, 1.0));
    var weights = vec4<f32>(1.0, 0.0, 0.0, 0.0);
    @if(VERTEX_COLORS) {
        weights = voxel_weights(vertex.color);
        out.color = vertex.color;
    }
    let wave = voxel_wave(world.xz, weights, globals.time, 0.0);
    world = vec4<f32>(world.xyz + wave.offset, world.w);
    out.world_position = world;
    out.position = position_world_to_clip(world.xyz);
    @if(UNCLIPPED_DEPTH_ORTHO_EMULATION) {
        out.unclipped_depth = out.position.z;
        out.position.z = min(out.position.z, 1.0);
    }
    @if(NORMAL_PREPASS_OR_DEFERRED_PREPASS && VERTEX_NORMALS) {
        let normal = mesh_functions::mesh_normal_local_to_world(vertex.normal, vertex_in.instance_index);
        out.world_normal = voxel_wave_normal(normal, wave);
    }
    @if(MOTION_VECTOR_PREPASS) {
        out.previous_world_position = world;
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

fn wave_constants() -> String {
    let trains = crate::voxel::field::MAX_WAVE_TRAINS;
    format!("const VOXEL_WAVE_TRAINS: i32 = {trains};\nconst VOXEL_TRAIN_SLOTS: u32 = {}u;\n", trains * 2 * 4)
}

pub fn main_source() -> String {
    let constants = format!("const VOXEL_FOAM_SPAN: f32 = {:.3};\nconst VOXEL_FOAM_FADE: f32 = {:.3};\n", crate::voxel::foam::FOAM_SPAN, crate::voxel::foam::FOAM_FADE);
    format!("{MAIN_HEAD}{constants}{}{SLOTS}{MAIN_BODY}", wave_constants())
}

pub fn prepass_source() -> String {
    format!("{PREPASS_HEAD}{}{SLOTS}{PREPASS_BODY}", wave_constants())
}
