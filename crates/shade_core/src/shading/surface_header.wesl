import bevy_pbr::render::{
    forward_io::{VertexOutput, FragmentOutput},
    pbr_fragment::pbr_input_from_vertex_output,
    pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing},
    pbr_types,
    mesh_view_bindings::{globals, view},
    mesh_functions::{get_tag, get_world_from_local},
};

@if(SCREEN_SPACE_AMBIENT_OCCLUSION)
import bevy_pbr::render::mesh_view_bindings::screen_space_ambient_occlusion_texture;

struct ShadUniform {
    color: vec4<f32>,
    surface: vec4<f32>,
    emissive: vec4<f32>,
    extra: vec4<f32>,
    params: array<vec4<f32>, 16>,
};

struct ShadPart {
    color: vec4<f32>,
    data: vec4<f32>,
};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> shad: ShadUniform;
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

@if(SHADE_INSTANCED)
@group(constants::MATERIAL_BIND_GROUP) @binding(12) var<storage, read> shad_parts: array<ShadPart>;

var<private> shade_part: ShadPart;
var<private> shade_uv_a: vec2<f32>;
var<private> shade_uv_a_dx: vec2<f32>;
var<private> shade_uv_a_dy: vec2<f32>;
var<private> shade_uv_b: vec2<f32>;
var<private> shade_uv_b_dx: vec2<f32>;
var<private> shade_uv_b_dy: vec2<f32>;
var<private> shade_has_uv_b: bool;

fn shade_water_disturbance(position: vec3<f32>, time: f32) -> f32 {
    let fade = 1.0 - smoothstep({foam_fade} * 0.8, {foam_fade}, length(position.xz - view.world_position.xz));
    let foam = textureSampleLevel(shad_foam_map, shad_foam_sampler, position.xz / {foam_span}, 0.0);
    return min(foam.r + foam.g, 1.0) * fade;
}

fn shade_has_texture(slot: u32) -> bool {
    return ((u32(shad.surface.w + 0.5) >> slot) & 1u) == 1u;
}

fn shade_vertex_uv(in: VertexOutput) -> vec2<f32> {
    var uv = vec2<f32>(0.0);
    @if(VERTEX_UVS_A)
    uv = in.uv;
    return uv;
}

struct ShadeBase {
    color: vec3<f32>,
    alpha: f32,
    roughness: f32,
    metalness: f32,
    emissive: vec3<f32>,
    occlusion: f32,
    normal: vec3<f32>,
};

fn shade_part_color() -> vec4<f32> {
    return shad.color * shade_part.color;
}

fn shade_map_code() -> u32 {
    return u32(max(shad.extra.x, 0.0) + 0.5);
}

fn shade_map_slot(map: u32) -> u32 {
    return (shade_map_code() >> (map * 3u)) & 7u;
}

fn shade_map_scale() -> f32 {
    return select(shad.extra.y, 1.0, shad.extra.y <= 0.0);
}

fn shade_slot_grad(slot: u32, uv: vec2<f32>, dx: vec2<f32>, dy: vec2<f32>) -> vec4<f32> {
    var sample = vec4<f32>(1.0);
    switch slot {
        case 1u: {
            sample = textureSampleGrad(shad_texture_0, shad_sampler_0, uv, dx, dy);
        }
        case 2u: {
            sample = textureSampleGrad(shad_texture_1, shad_sampler_1, uv, dx, dy);
        }
        case 3u: {
            sample = textureSampleGrad(shad_texture_2, shad_sampler_2, uv, dx, dy);
        }
        case 4u: {
            sample = textureSampleGrad(shad_texture_3, shad_sampler_3, uv, dx, dy);
        }
        default: {}
    }
    return sample;
}

fn shade_map_turn(value: vec2<f32>, quarter: u32) -> vec2<f32> {
    let half = select(value, -value, (quarter & 2u) != 0u);
    return select(half, vec2<f32>(half.y, -half.x), (quarter & 1u) != 0u);
}

fn shade_map_placement() -> u32 {
    return u32(max(shade_part.data.x, 0.0) + 0.5);
}

fn shade_map_quarter() -> u32 {
    return (shade_map_placement() >> 12u) & 3u;
}

fn shade_map_place(uv: vec2<f32>) -> vec2<f32> {
    let place = shade_map_placement();
    let offset = vec2<f32>(f32(place & 63u), f32((place >> 6u) & 63u)) / 64.0;
    return shade_map_turn(uv, (place >> 12u) & 3u) + offset;
}

fn shade_map_authored(map: u32) -> bool {
    let code = shade_map_code();
    let mesh = ((code >> 17u) & 1u) == 1u;
    let color = ((code >> 18u) & 1u) == 1u;
    return shade_has_uv_b & (mesh | (color & (map == 0u)));
}

@if(SHADE_ORGANIC)
var<private> shade_hex_keys: array<vec2<f32>, 3>;

@if(SHADE_ORGANIC)
var<private> shade_hex_weights: array<vec3<f32>, 3>;

@if(SHADE_ORGANIC)
var<private> shade_hex_known: array<bool, 3>;

@if(SHADE_ORGANIC)
fn shade_slot_taps(slot: u32, hex: ShadeHex) -> ShadeTaps {
    var taps: ShadeTaps;
    taps.a = shade_slot_grad(slot, hex.a.uv, hex.a.dx, hex.a.dy);
    taps.b = shade_slot_grad(slot, hex.b.uv, hex.b.dx, hex.b.dy);
    taps.c = shade_slot_grad(slot, hex.c.uv, hex.c.dx, hex.c.dy);
    return taps;
}

@if(SHADE_ORGANIC)
fn shade_hex_remember(site: u32, st: vec2<f32>, weights: vec3<f32>) {
    shade_hex_known[site] = true;
    shade_hex_keys[site] = st;
    shade_hex_weights[site] = weights;
}

@if(SHADE_ORGANIC)
fn shade_hex_recall(site: u32, st: vec2<f32>) -> bool {
    return shade_hex_known[site] & all(shade_hex_keys[site] == st);
}

@if(SHADE_ORGANIC)
fn shade_organic_weights(hex: ShadeHex, site: u32, st: vec2<f32>) -> vec3<f32> {
    var weights = hex.weights;
    if (shade_hex_recall(site, st)) {
        weights = shade_hex_weights[site];
    } else {
        let color_slot = shade_map_slot(0u);
        if (color_slot > 0u && !shade_map_authored(0u)) {
            weights = shade_hex_contrast(hex, shade_slot_taps(color_slot, hex));
        }
        shade_hex_remember(site, st, weights);
    }
    return weights;
}

@if(SHADE_ORGANIC)
fn shade_organic_slope(sample: vec4<f32>, tile: ShadeHexTile) -> vec2<f32> {
    let normal = sample.rgb * 2.0 - 1.0;
    return transpose(tile.rotation) * (normal.xy / max(normal.z, 0.0078125));
}

@if(SHADE_ORGANIC)
fn shade_organic_site(map: u32, slot: u32, st: vec2<f32>, dx: vec2<f32>, dy: vec2<f32>, site: u32) -> vec4<f32> {
    let hex = shade_hex_new(st, dx, dy);
    let taps = shade_slot_taps(slot, hex);
    var weights = hex.weights;
    if (map == 0u) {
        if (shade_hex_recall(site, st)) {
            weights = shade_hex_weights[site];
        } else {
            weights = shade_hex_contrast(hex, taps);
            shade_hex_remember(site, st, weights);
        }
    } else {
        weights = shade_organic_weights(hex, site, st);
    }
    var sample = shade_hex_mix(taps, weights);
    if (map == 1u) {
        let slope = shade_organic_slope(taps.a, hex.a) * weights.x + shade_organic_slope(taps.b, hex.b) * weights.y + shade_organic_slope(taps.c, hex.c) * weights.z;
        sample = vec4<f32>(normalize(vec3<f32>(slope, 1.0)) * 0.5 + 0.5, sample.a);
    }
    return sample;
}

fn shade_map_site(map: u32, slot: u32, st: vec2<f32>, dx: vec2<f32>, dy: vec2<f32>, site: u32) -> vec4<f32> {
    var sample = vec4<f32>(1.0);
    @if(SHADE_ORGANIC)
    sample = shade_organic_site(map, slot, st, dx, dy, site);
    @else
    sample = shade_slot_grad(slot, st, dx, dy);
    return sample;
}

@if(SHADE_TRIPLANAR)
struct ShadeTri {
    p: vec3<f32>,
    dx: vec3<f32>,
    dy: vec3<f32>,
    weights: vec3<f32>,
    signs: vec3<f32>,
    normal: vec3<f32>,
    axis_x: vec3<f32>,
    axis_y: vec3<f32>,
    axis_z: vec3<f32>,
};

@if(SHADE_TRIPLANAR)
struct ShadeTriSite {
    st: vec2<f32>,
    dx: vec2<f32>,
    dy: vec2<f32>,
};

@if(SHADE_TRIPLANAR)
var<private> shade_tri: ShadeTri;

@if(SHADE_TRIPLANAR)
fn shade_tri_begin(in: VertexOutput, mip: f32) {
    let world_from_local = get_world_from_local(in.instance_index);
    shade_tri.axis_x = normalize(world_from_local[0].xyz);
    shade_tri.axis_y = normalize(world_from_local[1].xyz);
    shade_tri.axis_z = normalize(world_from_local[2].xyz);
    let offset = in.world_position.xyz - world_from_local[3].xyz;
    let p = vec3<f32>(dot(offset, shade_tri.axis_x), dot(offset, shade_tri.axis_y), dot(offset, shade_tri.axis_z)) / 4.0;
    shade_tri.p = p;
    shade_tri.dx = dpdx(p) * mip;
    shade_tri.dy = dpdy(p) * mip;
    let world_normal = normalize(in.world_normal);
    let n = normalize(vec3<f32>(dot(world_normal, shade_tri.axis_x), dot(world_normal, shade_tri.axis_y), dot(world_normal, shade_tri.axis_z)));
    shade_tri.normal = n;
    shade_tri.signs = select(vec3<f32>(-1.0), vec3<f32>(1.0), n >= vec3<f32>(0.0));
    let weights = pow(abs(n), vec3<f32>(6.0));
    shade_tri.weights = weights / max(weights.x + weights.y + weights.z, 0.00001);
}

@if(SHADE_TRIPLANAR)
fn shade_tri_site(axis: u32, delta: vec2<f32>) -> ShadeTriSite {
    let scale = shade_map_scale();
    let quarter = shade_map_quarter();
    var site: ShadeTriSite;
    site.st = shade_map_place((shade_triplanar_project(axis, shade_tri.p, shade_tri.signs) + delta) * scale);
    site.dx = shade_map_turn(shade_triplanar_project(axis, shade_tri.dx, shade_tri.signs) * scale, quarter);
    site.dy = shade_map_turn(shade_triplanar_project(axis, shade_tri.dy, shade_tri.signs) * scale, quarter);
    return site;
}

@if(SHADE_TRIPLANAR)
fn shade_tri_read(map: u32, slot: u32, delta: vec2<f32>) -> vec4<f32> {
    var result = vec4<f32>(0.0);
    for (var axis = 0u; axis < 3u; axis++) {
        let weight = shade_tri.weights[axis];
        if (weight > 0.001) {
            let site = shade_tri_site(axis, delta);
            result += shade_map_site(map, slot, site.st, site.dx, site.dy, axis) * weight;
        }
    }
    return result;
}

@if(SHADE_TRIPLANAR)
fn shade_tri_normal(slot: u32) -> vec3<f32> {
    let n = shade_tri.normal;
    let signs = shade_tri.signs;
    var tangents = array<vec3<f32>, 3>(vec3<f32>(0.0, 0.0, -signs.x), vec3<f32>(1.0, 0.0, 0.0), vec3<f32>(signs.z, 0.0, 0.0));
    var bitangents = array<vec3<f32>, 3>(vec3<f32>(0.0, -1.0, 0.0), vec3<f32>(0.0, 0.0, signs.y), vec3<f32>(0.0, -1.0, 0.0));
    let unturn = (4u - shade_map_quarter()) & 3u;
    var blended = vec3<f32>(0.0);
    for (var axis = 0u; axis < 3u; axis++) {
        let weight = shade_tri.weights[axis];
        if (weight > 0.001) {
            let site = shade_tri_site(axis, vec2<f32>(0.0));
            let decoded = shade_map_site(1u, slot, site.st, site.dx, site.dy, axis).rgb * 2.0 - 1.0;
            let sample = vec3<f32>(shade_map_turn(decoded.xy, unturn), decoded.z);
            let tangent = tangents[axis] - n * dot(n, tangents[axis]);
            let bitangent = bitangents[axis] - n * dot(n, bitangents[axis]);
            blended += (sample.x * tangent + sample.y * bitangent + max(sample.z, 0.0) * n) * weight;
        }
    }
    if (dot(blended, blended) < 0.000001) {
        blended = n;
    }
    let local = normalize(blended);
    return normalize(shade_tri.axis_x * local.x + shade_tri.axis_y * local.y + shade_tri.axis_z * local.z);
}

fn shade_map_regular(map: u32, slot: u32, uv: vec2<f32>) -> vec4<f32> {
    let scale = shade_map_scale();
    let quarter = shade_map_quarter();
    let st = shade_map_place(uv * scale);
    return shade_map_site(map, slot, st, shade_map_turn(shade_uv_a_dx * scale, quarter), shade_map_turn(shade_uv_a_dy * scale, quarter), 0u);
}

fn shade_map_read(map: u32, slot: u32, uv: vec2<f32>) -> vec4<f32> {
    var sample = vec4<f32>(1.0);
    @if(SHADE_TRIPLANAR)
    sample = shade_tri_read(map, slot, uv - shade_uv_a);
    @else
    sample = shade_map_regular(map, slot, uv);
    return sample;
}

fn shade_base_map(map: u32, slot: u32) -> vec4<f32> {
    let authored = shade_map_authored(map);
    var sample = vec4<f32>(1.0);
    @if(SHADE_TRIPLANAR) {
        if (authored) {
            let scale = shade_map_scale();
            sample = shade_slot_grad(slot, shade_uv_b * scale, shade_uv_b_dx * scale, shade_uv_b_dy * scale);
        } else {
            sample = shade_tri_read(map, slot, vec2<f32>(0.0));
        }
    }
    @if(!SHADE_TRIPLANAR) {
        let scale = shade_map_scale();
        let quarter = shade_map_quarter();
        let st = select(shade_map_place(shade_uv_a * scale), shade_uv_b * scale, authored);
        let dx = select(shade_map_turn(shade_uv_a_dx * scale, quarter), shade_uv_b_dx * scale, authored);
        let dy = select(shade_map_turn(shade_uv_a_dy * scale, quarter), shade_uv_b_dy * scale, authored);
        @if(SHADE_ORGANIC) {
            if (authored) {
                sample = shade_slot_grad(slot, st, dx, dy);
            } else {
                sample = shade_organic_site(map, slot, st, dx, dy, 0u);
            }
        }
        @if(!SHADE_ORGANIC)
        sample = shade_slot_grad(slot, st, dx, dy);
    }
    return sample;
}

fn shade_material_map(map: u32, uv: vec2<f32>) -> vec4<f32> {
    let source = select(map, 2u, map == 5u || map == 6u);
    let slot = shade_map_slot(source);
    let sample = shade_map_read(source, slot, uv);
    let channel = vec4<f32>(vec3<f32>(select(sample.b, sample.g, map == 5u)), 1.0);
    return select(sample, channel, map == 5u || map == 6u);
}

fn shade_has_material_map(map: u32) -> bool {
    let code = shade_map_code();
    let rough = ((code >> 15u) & 1u) == 1u;
    let metal = ((code >> 16u) & 1u) == 1u;
    return select(select(shade_map_slot(map) > 0u, metal, map == 6u), rough, map == 5u);
}

fn shade_begin(in: VertexOutput) {
    let mip = exp2(view.mip_bias);
    shade_uv_a = shade_vertex_uv(in);
    shade_uv_a_dx = dpdx(shade_uv_a) * mip;
    shade_uv_a_dy = dpdy(shade_uv_a) * mip;
    shade_uv_b = shade_uv_a;
    shade_uv_b_dx = shade_uv_a_dx;
    shade_uv_b_dy = shade_uv_a_dy;
    shade_has_uv_b = false;
    @if(VERTEX_UVS_B) {
        shade_uv_b = in.uv_b;
        shade_uv_b_dx = dpdx(in.uv_b) * mip;
        shade_uv_b_dy = dpdy(in.uv_b) * mip;
        shade_has_uv_b = true;
    }
    @if(SHADE_TRIPLANAR)
    shade_tri_begin(in, mip);
    shade_part.color = vec4<f32>(1.0);
    shade_part.data = vec4<f32>(0.0);
    @if(SHADE_INSTANCED) {
        let slot = get_tag(in.instance_index);
        if (slot < arrayLength(&shad_parts)) {
            shade_part = shad_parts[slot];
        }
    }
}

fn shade_base_normal(slot: u32, normal: vec3<f32>, in: VertexOutput) -> vec3<f32> {
    var result = normal;
    @if(SHADE_TRIPLANAR)
    result = shade_tri_normal(slot);
    @if(VERTEX_TANGENTS && !SHADE_TRIPLANAR) {
        let sample = shade_base_map(1u, slot).rgb * 2.0 - 1.0;
        let turned = shade_map_turn(sample.xy, (4u - shade_map_quarter()) & 3u);
        let tangent = in.world_tangent.xyz;
        let bitangent = in.world_tangent.w * cross(normal, tangent);
        result = normalize(turned.x * tangent + turned.y * bitangent + sample.z * normal);
    }
    return result;
}

fn shade_base_surface(in: VertexOutput, normal: vec3<f32>) -> ShadeBase {
    let tint = shade_part_color();
    var base: ShadeBase;
    base.color = tint.rgb;
    base.alpha = tint.a;
    base.roughness = shad.surface.x;
    base.metalness = shad.surface.y;
    base.emissive = shad.emissive.rgb + tint.rgb * shad.emissive.w;
    base.occlusion = 1.0;
    base.normal = normal;
    let color_slot = shade_map_slot(0u);
    if (color_slot > 0u) {
        let sample = shade_base_map(0u, color_slot);
        base.color = base.color * sample.rgb;
        base.alpha = base.alpha * sample.a;
    }
    let normal_slot = shade_map_slot(1u);
    if (normal_slot > 0u) {
        base.normal = shade_base_normal(normal_slot, normal, in);
    }
    let surface_slot = shade_map_slot(2u);
    if (surface_slot > 0u) {
        let sample = shade_base_map(2u, surface_slot);
        base.roughness = base.roughness * sample.g;
        base.metalness = base.metalness * sample.b;
    }
    let emissive_slot = shade_map_slot(3u);
    if (emissive_slot > 0u) {
        base.emissive = base.emissive * shade_base_map(3u, emissive_slot).rgb;
    }
    let occlusion_slot = shade_map_slot(4u);
    if (occlusion_slot > 0u) {
        base.occlusion = shade_base_map(4u, occlusion_slot).r;
    }
    return base;
}

fn shade_glow_alpha(alpha: f32) -> f32 {
    let glow = shad.extra.z + shade_part.data.y;
    return select(alpha, 1.0 + glow, glow > 0.0 && alpha >= 0.999);
}
