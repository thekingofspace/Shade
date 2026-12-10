import bevy_pbr::{
    render::{
        pbr_types,
        pbr_bindings,
        pbr_functions,
        pbr_functions::alpha_discard,
        pbr_fragment::pbr_input_from_standard_material,
        mesh_functions::get_tag,
        mesh_bindings::mesh,
        mesh_view_bindings::view,
    },
    decal::clustered::apply_decals,
};

@if(PREPASS_PIPELINE)
import bevy_pbr::{
    prepass::io::{VertexOutput, FragmentOutput},
    deferred::functions::deferred_output,
};
@else
import bevy_pbr::render::{
    forward_io::{VertexOutput, FragmentOutput},
    pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing},
    pbr_types::STANDARD_MATERIAL_FLAGS_UNLIT_BIT,
};

@if(VISIBILITY_RANGE_DITHER)
import bevy_pbr::render::pbr_functions::visibility_range_dither;

@if(MESHLET_MESH_MATERIAL_PASS)
import bevy_pbr::meshlet::visibility_buffer_resolve::resolve_vertex_output;

@if(MATERIAL_OIT_ENABLED)
import bevy_core_pipeline::oit::draw::oit_draw;

@if(FORWARD_DECAL)
import bevy_pbr::decal::forward::get_forward_decal_info;

@if(SHADE_TRIPLANAR)
import bevy_pbr::render::mesh_functions::get_world_from_local;

@if(BINDLESS)
import bevy_render::bindless::{bindless_samplers_filtering, bindless_textures_2d};

@if(BINDLESS)
import bevy_pbr::render::pbr_bindings::material_indices;

@if(SCREEN_SPACE_AMBIENT_OCCLUSION)
import bevy_pbr::render::mesh_view_bindings::screen_space_ambient_occlusion_texture;

@if(SCREEN_SPACE_AMBIENT_OCCLUSION)
import bevy_pbr::ssao::utils::ssao_multibounce;

@if(SHADE_OVERLAP)
fn shade_overlap_uv(in: VertexOutput) -> vec2<f32> {
    var uv = vec2<f32>(0.0);
@if(VERTEX_UVS_A)
    uv = in.uv;
    return uv;
}

@if(SHADE_PART_DATA && SCREEN_SPACE_AMBIENT_OCCLUSION)
var<private> shade_occlusion_base: vec3<f32>;

fn srgb_channel(value: f32) -> f32 {
    if value <= 0.04045 {
        return value / 12.92;
    }
    return pow((value + 0.055) / 1.055, 2.4);
}

fn tag_color(tag: u32) -> vec3<f32> {
    let red = f32((tag >> 20u) & 1023u) / 1023.0;
    let green = f32((tag >> 10u) & 1023u) / 1023.0;
    let blue = f32(tag & 1023u) / 1023.0;
    return vec3<f32>(srgb_channel(red), srgb_channel(green), srgb_channel(blue));
}

fn shade_uv_scale(instance_index: u32) -> vec2<f32> {
@if(BINDLESS)
    let slot = mesh[instance_index].material_and_lightmap_bind_group_slot & 0xffffu;
@if(BINDLESS)
    let uv_transform = pbr_bindings::material_array[material_indices[slot].material].uv_transform;
@else
    let uv_transform = pbr_bindings::material.uv_transform;
    return shade_place_scale(uv_transform);
}

@if(!MESHLET_MESH_MATERIAL_PASS)
fn shade_place_vertex(in: ptr<function, VertexOutput>) {
    let place = shade_place_decode(shade_part_tag(get_tag((*in).instance_index)));
    if (place.enabled) {
@if(VERTEX_UVS_A) {
        (*in).uv = shade_place_uv((*in).uv, place, shade_uv_scale((*in).instance_index));
}
@if(VERTEX_TANGENTS) {
        (*in).world_tangent = shade_place_tangent((*in).world_normal, (*in).world_tangent, place.quarter);
}
    }
}

@if(SHADE_TRIPLANAR)
struct ShadeTriplanar {
    uv_x: vec2<f32>,
    uv_y: vec2<f32>,
    uv_z: vec2<f32>,
    dx_x: vec2<f32>,
    dx_y: vec2<f32>,
    dx_z: vec2<f32>,
    dy_x: vec2<f32>,
    dy_y: vec2<f32>,
    dy_z: vec2<f32>,
    weights: vec3<f32>,
    signs: vec3<f32>,
    normal: vec3<f32>,
    axis_x: vec3<f32>,
    axis_y: vec3<f32>,
    axis_z: vec3<f32>,
    quarter: u32,
@if(SHADE_ORGANIC)
    hex_x: ShadeHex,
@if(SHADE_ORGANIC)
    hex_y: ShadeHex,
@if(SHADE_ORGANIC)
    hex_z: ShadeHex,
};

@if(SHADE_TRIPLANAR)
fn shade_triplanar_uv(axis: u32, p: vec3<f32>, signs: vec3<f32>, uv_transform: mat3x3<f32>, place: ShadePlace) -> vec2<f32> {
    let coords = shade_place_rotate(shade_triplanar_project(axis, p, signs), place.quarter);
    return (uv_transform * vec3<f32>(coords, 1.0)).xy + place.offset;
}

@if(SHADE_TRIPLANAR)
fn shade_triplanar_delta(axis: u32, delta: vec3<f32>, signs: vec3<f32>, uv_transform: mat3x3<f32>, place: ShadePlace) -> vec2<f32> {
    let coords = shade_place_rotate(shade_triplanar_project(axis, delta, signs), place.quarter);
    return (uv_transform * vec3<f32>(coords, 0.0)).xy;
}

@if(SHADE_TRIPLANAR)
fn shade_triplanar(in: VertexOutput, world_normal: vec3<f32>, uv_transform: mat3x3<f32>) -> ShadeTriplanar {
    var t: ShadeTriplanar;
    let world_from_local = get_world_from_local(in.instance_index);
    t.axis_x = normalize(world_from_local[0].xyz);
    t.axis_y = normalize(world_from_local[1].xyz);
    t.axis_z = normalize(world_from_local[2].xyz);
    let offset = in.world_position.xyz - world_from_local[3].xyz;
    let p = vec3<f32>(dot(offset, t.axis_x), dot(offset, t.axis_y), dot(offset, t.axis_z)) / 4.0;
    let mip = exp2(view.mip_bias);
    let p_dx = dpdx(p) * mip;
    let p_dy = dpdy(p) * mip;
    let n = normalize(vec3<f32>(dot(world_normal, t.axis_x), dot(world_normal, t.axis_y), dot(world_normal, t.axis_z)));
    t.normal = n;
    t.signs = select(vec3<f32>(-1.0), vec3<f32>(1.0), n >= vec3<f32>(0.0));
    var weights = pow(abs(n), vec3<f32>(6.0));
    weights = weights / max(weights.x + weights.y + weights.z, 0.00001);
    t.weights = weights;
    let place = shade_place_decode(shade_part_tag(get_tag(in.instance_index)));
    t.quarter = place.quarter;
    t.uv_x = shade_triplanar_uv(0u, p, t.signs, uv_transform, place);
    t.uv_y = shade_triplanar_uv(1u, p, t.signs, uv_transform, place);
    t.uv_z = shade_triplanar_uv(2u, p, t.signs, uv_transform, place);
    t.dx_x = shade_triplanar_delta(0u, p_dx, t.signs, uv_transform, place);
    t.dx_y = shade_triplanar_delta(1u, p_dx, t.signs, uv_transform, place);
    t.dx_z = shade_triplanar_delta(2u, p_dx, t.signs, uv_transform, place);
    t.dy_x = shade_triplanar_delta(0u, p_dy, t.signs, uv_transform, place);
    t.dy_y = shade_triplanar_delta(1u, p_dy, t.signs, uv_transform, place);
    t.dy_z = shade_triplanar_delta(2u, p_dy, t.signs, uv_transform, place);
@if(SHADE_ORGANIC) {
    t.hex_x = shade_hex_new(t.uv_x, t.dx_x, t.dy_x);
    t.hex_y = shade_hex_new(t.uv_y, t.dx_y, t.dy_y);
    t.hex_z = shade_hex_new(t.uv_z, t.dx_z, t.dy_z);
}
    return t;
}

@if(SHADE_TRIPLANAR)
fn shade_triplanar_sample(texture: texture_2d<f32>, sampler_: sampler, t: ShadeTriplanar) -> vec4<f32> {
    var result = vec4<f32>(0.0);
    if (t.weights.x > 0.001) {
@if(SHADE_ORGANIC)
        result += shade_hex_sample(texture, sampler_, t.hex_x) * t.weights.x;
@else
        result += textureSampleGrad(texture, sampler_, t.uv_x, t.dx_x, t.dy_x) * t.weights.x;
    }
    if (t.weights.y > 0.001) {
@if(SHADE_ORGANIC)
        result += shade_hex_sample(texture, sampler_, t.hex_y) * t.weights.y;
@else
        result += textureSampleGrad(texture, sampler_, t.uv_y, t.dx_y, t.dy_y) * t.weights.y;
    }
    if (t.weights.z > 0.001) {
@if(SHADE_ORGANIC)
        result += shade_hex_sample(texture, sampler_, t.hex_z) * t.weights.z;
@else
        result += textureSampleGrad(texture, sampler_, t.uv_z, t.dx_z, t.dy_z) * t.weights.z;
    }
    return result;
}

@if(SHADE_TRIPLANAR && SHADE_ORGANIC)
fn shade_triplanar_weigh(texture: texture_2d<f32>, sampler_: sampler, t: ptr<function, ShadeTriplanar>) -> vec4<f32> {
    var result = vec4<f32>(0.0);
    if ((*t).weights.x > 0.001) {
        let taps = shade_hex_taps(texture, sampler_, (*t).hex_x);
        (*t).hex_x.weights = shade_hex_contrast((*t).hex_x, taps);
        result += shade_hex_mix(taps, (*t).hex_x.weights) * (*t).weights.x;
    }
    if ((*t).weights.y > 0.001) {
        let taps = shade_hex_taps(texture, sampler_, (*t).hex_y);
        (*t).hex_y.weights = shade_hex_contrast((*t).hex_y, taps);
        result += shade_hex_mix(taps, (*t).hex_y.weights) * (*t).weights.y;
    }
    if ((*t).weights.z > 0.001) {
        let taps = shade_hex_taps(texture, sampler_, (*t).hex_z);
        (*t).hex_z.weights = shade_hex_contrast((*t).hex_z, taps);
        result += shade_hex_mix(taps, (*t).hex_z.weights) * (*t).weights.z;
    }
    return result;
}

@if(SHADE_TRIPLANAR)
fn shade_triplanar_normal_tap(texture: texture_2d<f32>, sampler_: sampler, t: ShadeTriplanar, axis: u32, flags: u32) -> vec3<f32> {
    var normal = vec3<f32>(0.0, 0.0, 1.0);
@if(SHADE_ORGANIC) {
    var hex = t.hex_x;
    if (axis == 1u) {
        hex = t.hex_y;
    } else if (axis == 2u) {
        hex = t.hex_z;
    }
    normal = shade_hex_normal(texture, sampler_, hex, flags);
}
@else {
    var uv = t.uv_x;
    var dx = t.dx_x;
    var dy = t.dy_x;
    if (axis == 1u) {
        uv = t.uv_y;
        dx = t.dx_y;
        dy = t.dy_y;
    } else if (axis == 2u) {
        uv = t.uv_z;
        dx = t.dx_z;
        dy = t.dy_z;
    }
    normal = shade_normal_decode(textureSampleGrad(texture, sampler_, uv, dx, dy).rgb, flags);
}
    return vec3<f32>(shade_place_unrotate(normal.xy, t.quarter), normal.z);
}

@if(SHADE_TRIPLANAR)
fn shade_triplanar_normal(texture: texture_2d<f32>, sampler_: sampler, t: ShadeTriplanar, flags: u32) -> vec3<f32> {
    let n = t.normal;
    var tangents = array<vec3<f32>, 3>(vec3<f32>(0.0, 0.0, -t.signs.x), vec3<f32>(1.0, 0.0, 0.0), vec3<f32>(t.signs.z, 0.0, 0.0));
    var bitangents = array<vec3<f32>, 3>(vec3<f32>(0.0, -1.0, 0.0), vec3<f32>(0.0, 0.0, t.signs.y), vec3<f32>(0.0, -1.0, 0.0));
    var weights = array<f32, 3>(t.weights.x, t.weights.y, t.weights.z);
    var blended = vec3<f32>(0.0);
    for (var axis = 0u; axis < 3u; axis++) {
        if (weights[axis] > 0.001) {
            let sample = shade_triplanar_normal_tap(texture, sampler_, t, axis, flags);
            let tangent = tangents[axis] - n * dot(n, tangents[axis]);
            let bitangent = bitangents[axis] - n * dot(n, bitangents[axis]);
            blended += (sample.x * tangent + sample.y * bitangent + max(sample.z, 0.0) * n) * weights[axis];
        }
    }
    if (dot(blended, blended) < 0.000001) {
        blended = n;
    }
    let local = normalize(blended);
    return normalize(t.axis_x * local.x + t.axis_y * local.y + t.axis_z * local.z);
}

@if(SHADE_TRIPLANAR)
fn shade_apply_triplanar(in: VertexOutput, pbr_input: ptr<function, pbr_types::PbrInput>) {
@if(BINDLESS)
    let slot = mesh[in.instance_index].material_and_lightmap_bind_group_slot & 0xffffu;
@if(BINDLESS)
    let material = pbr_bindings::material_array[material_indices[slot].material];
@else
    let material = pbr_bindings::material;
    let flags = material.flags;
    var t = shade_triplanar(in, (*pbr_input).world_normal, material.uv_transform);
    if ((flags & pbr_types::STANDARD_MATERIAL_FLAGS_BASE_COLOR_TEXTURE_BIT) != 0u) {
@if(BINDLESS)
        let texture = bindless_textures_2d[material_indices[slot].base_color_texture];
@else
        let texture = pbr_bindings::base_color_texture;
@if(BINDLESS)
        let sampler_ = bindless_samplers_filtering[material_indices[slot].base_color_sampler];
@else
        let sampler_ = pbr_bindings::base_color_sampler;
@if(SHADE_ORGANIC)
        let color = shade_triplanar_weigh(texture, sampler_, &t);
@else
        let color = shade_triplanar_sample(texture, sampler_, t);
        (*pbr_input).material.base_color = material.base_color * color;
    }
    if ((flags & pbr_types::STANDARD_MATERIAL_FLAGS_EMISSIVE_TEXTURE_BIT) != 0u) {
@if(BINDLESS)
        let texture = bindless_textures_2d[material_indices[slot].emissive_texture];
@else
        let texture = pbr_bindings::emissive_texture;
@if(BINDLESS)
        let sampler_ = bindless_samplers_filtering[material_indices[slot].emissive_sampler];
@else
        let sampler_ = pbr_bindings::emissive_sampler;
        let emissive = shade_triplanar_sample(texture, sampler_, t).rgb;
        (*pbr_input).material.emissive = vec4<f32>(material.emissive.rgb * emissive, material.emissive.a);
    }
    if ((flags & pbr_types::STANDARD_MATERIAL_FLAGS_METALLIC_ROUGHNESS_TEXTURE_BIT) != 0u) {
@if(BINDLESS)
        let texture = bindless_textures_2d[material_indices[slot].metallic_roughness_texture];
@else
        let texture = pbr_bindings::metallic_roughness_texture;
@if(BINDLESS)
        let sampler_ = bindless_samplers_filtering[material_indices[slot].metallic_roughness_sampler];
@else
        let sampler_ = pbr_bindings::metallic_roughness_sampler;
        let metallic_roughness = shade_triplanar_sample(texture, sampler_, t);
        (*pbr_input).material.perceptual_roughness = material.perceptual_roughness * metallic_roughness.g;
        (*pbr_input).material.metallic = material.metallic * metallic_roughness.b;
    }
    if ((flags & pbr_types::STANDARD_MATERIAL_FLAGS_OCCLUSION_TEXTURE_BIT) != 0u) {
@if(BINDLESS)
        let texture = bindless_textures_2d[material_indices[slot].occlusion_texture];
@else
        let texture = pbr_bindings::occlusion_texture;
@if(BINDLESS)
        let sampler_ = bindless_samplers_filtering[material_indices[slot].occlusion_sampler];
@else
        let sampler_ = pbr_bindings::occlusion_sampler;
        var occlusion = vec3<f32>(shade_triplanar_sample(texture, sampler_, t).r);
@if(SCREEN_SPACE_AMBIENT_OCCLUSION) {
        let ambient = textureLoad(screen_space_ambient_occlusion_texture, vec2<i32>(in.position.xy - view.viewport.xy), 0i).r;
        occlusion = min(occlusion, ssao_multibounce(ambient, (*pbr_input).material.base_color.rgb));
@if(SHADE_PART_DATA)
        shade_occlusion_base = (*pbr_input).material.base_color.rgb;
}
        (*pbr_input).diffuse_occlusion = occlusion;
    }
@if(STANDARD_MATERIAL_NORMAL_MAP) {
@if(BINDLESS)
    let normal_texture = bindless_textures_2d[material_indices[slot].normal_map_texture];
@else
    let normal_texture = pbr_bindings::normal_map_texture;
@if(BINDLESS)
    let normal_sampler = bindless_samplers_filtering[material_indices[slot].normal_map_sampler];
@else
    let normal_sampler = pbr_bindings::normal_map_sampler;
    (*pbr_input).N = shade_triplanar_normal(normal_texture, normal_sampler, t, flags);
}
}

@if(SHADE_ORGANIC && !SHADE_TRIPLANAR && !MESHLET_MESH_MATERIAL_PASS)
fn shade_apply_organic(in: VertexOutput, pbr_input: ptr<function, pbr_types::PbrInput>, is_front: bool) {
@if(BINDLESS)
    let slot = mesh[in.instance_index].material_and_lightmap_bind_group_slot & 0xffffu;
@if(BINDLESS)
    let material = pbr_bindings::material_array[material_indices[slot].material];
@else
    let material = pbr_bindings::material;
    let flags = material.flags;
    var uv = vec2<f32>(0.0);
@if(VERTEX_UVS_A)
    uv = (material.uv_transform * vec3<f32>(in.uv, 1.0)).xy;
    let mip = exp2(view.mip_bias);
    var hex = shade_hex_new(uv, dpdx(uv) * mip, dpdy(uv) * mip);
@if(!STANDARD_MATERIAL_BASE_COLOR_UV_B) {
    if ((flags & pbr_types::STANDARD_MATERIAL_FLAGS_BASE_COLOR_TEXTURE_BIT) != 0u) {
@if(BINDLESS)
        let texture = bindless_textures_2d[material_indices[slot].base_color_texture];
@else
        let texture = pbr_bindings::base_color_texture;
@if(BINDLESS)
        let sampler_ = bindless_samplers_filtering[material_indices[slot].base_color_sampler];
@else
        let sampler_ = pbr_bindings::base_color_sampler;
        let taps = shade_hex_taps(texture, sampler_, hex);
        hex.weights = shade_hex_contrast(hex, taps);
        (*pbr_input).material.base_color = material.base_color * shade_hex_mix(taps, hex.weights);
    }
}
@if(!STANDARD_MATERIAL_EMISSIVE_UV_B) {
    if ((flags & pbr_types::STANDARD_MATERIAL_FLAGS_EMISSIVE_TEXTURE_BIT) != 0u) {
@if(BINDLESS)
        let texture = bindless_textures_2d[material_indices[slot].emissive_texture];
@else
        let texture = pbr_bindings::emissive_texture;
@if(BINDLESS)
        let sampler_ = bindless_samplers_filtering[material_indices[slot].emissive_sampler];
@else
        let sampler_ = pbr_bindings::emissive_sampler;
        let emissive = shade_hex_sample(texture, sampler_, hex).rgb;
        (*pbr_input).material.emissive = vec4<f32>(material.emissive.rgb * emissive, material.emissive.a);
    }
}
@if(!STANDARD_MATERIAL_METALLIC_ROUGHNESS_UV_B) {
    if ((flags & pbr_types::STANDARD_MATERIAL_FLAGS_METALLIC_ROUGHNESS_TEXTURE_BIT) != 0u) {
@if(BINDLESS)
        let texture = bindless_textures_2d[material_indices[slot].metallic_roughness_texture];
@else
        let texture = pbr_bindings::metallic_roughness_texture;
@if(BINDLESS)
        let sampler_ = bindless_samplers_filtering[material_indices[slot].metallic_roughness_sampler];
@else
        let sampler_ = pbr_bindings::metallic_roughness_sampler;
        let metallic_roughness = shade_hex_sample(texture, sampler_, hex);
        if ((flags & pbr_types::STANDARD_MATERIAL_FLAGS_METALLIC_ROUGHNESS_RG_BIT) != 0u) {
            (*pbr_input).material.perceptual_roughness = material.perceptual_roughness * metallic_roughness.r;
            (*pbr_input).material.metallic = material.metallic * metallic_roughness.g;
        } else {
            (*pbr_input).material.perceptual_roughness = material.perceptual_roughness * metallic_roughness.g;
            (*pbr_input).material.metallic = material.metallic * metallic_roughness.b;
        }
    }
}
@if(!STANDARD_MATERIAL_OCCLUSION_UV_B) {
    if ((flags & pbr_types::STANDARD_MATERIAL_FLAGS_OCCLUSION_TEXTURE_BIT) != 0u) {
@if(BINDLESS)
        let texture = bindless_textures_2d[material_indices[slot].occlusion_texture];
@else
        let texture = pbr_bindings::occlusion_texture;
@if(BINDLESS)
        let sampler_ = bindless_samplers_filtering[material_indices[slot].occlusion_sampler];
@else
        let sampler_ = pbr_bindings::occlusion_sampler;
        var occlusion = vec3<f32>(shade_hex_sample(texture, sampler_, hex).r);
@if(SCREEN_SPACE_AMBIENT_OCCLUSION) {
        let ambient = textureLoad(screen_space_ambient_occlusion_texture, vec2<i32>(in.position.xy - view.viewport.xy), 0i).r;
        occlusion = min(occlusion, ssao_multibounce(ambient, (*pbr_input).material.base_color.rgb));
@if(SHADE_PART_DATA)
        shade_occlusion_base = (*pbr_input).material.base_color.rgb;
}
        (*pbr_input).diffuse_occlusion = occlusion;
    }
}
@if(STANDARD_MATERIAL_NORMAL_MAP && VERTEX_TANGENTS && !STANDARD_MATERIAL_NORMAL_MAP_UV_B && !LOAD_PREPASS_NORMALS) {
@if(BINDLESS)
    let normal_texture = bindless_textures_2d[material_indices[slot].normal_map_texture];
@else
    let normal_texture = pbr_bindings::normal_map_texture;
@if(BINDLESS)
    let normal_sampler = bindless_samplers_filtering[material_indices[slot].normal_map_sampler];
@else
    let normal_sampler = pbr_bindings::normal_map_sampler;
    var normal = shade_hex_normal(normal_texture, normal_sampler, hex, flags);
    let double_sided = (flags & pbr_types::STANDARD_MATERIAL_FLAGS_DOUBLE_SIDED_BIT) != 0u;
    if (double_sided && !pbr_functions::winding_corrected_front_facing((*pbr_input).flags, is_front)) {
        normal = -normal;
    }
    let tbn = pbr_functions::calculate_tbn_mikktspace((*pbr_input).world_normal, in.world_tangent);
    (*pbr_input).N = normalize(normal.x * tbn[0] + normal.y * tbn[1] + normal.z * tbn[2]);
}
}

@fragment
fn fragment(
@if(MESHLET_MESH_MATERIAL_PASS)
    @builtin(position) frag_coord: vec4<f32>,
@if(!MESHLET_MESH_MATERIAL_PASS)
    vertex_output: VertexOutput,
@if(!MESHLET_MESH_MATERIAL_PASS)
    @builtin(front_facing) is_front: bool,
) -> FragmentOutput {
@if(MESHLET_MESH_MATERIAL_PASS)
    let vertex_output = resolve_vertex_output(frag_coord);
@if(MESHLET_MESH_MATERIAL_PASS)
    let is_front = true;

    var in = vertex_output;

@if(VISIBILITY_RANGE_DITHER)
    visibility_range_dither(in.position, in.visibility_range_dither);

@if(FORWARD_DECAL)
    let forward_decal_info = get_forward_decal_info(in);
@if(FORWARD_DECAL)
    in.world_position = forward_decal_info.world_position;
@if(FORWARD_DECAL)
    in.uv = forward_decal_info.uv;

@if(SHADE_OVERLAP && !MESHLET_MESH_MATERIAL_PASS)
    let shade_overlap_coords = shade_overlap_uv(in);

@if(!MESHLET_MESH_MATERIAL_PASS)
    shade_place_vertex(&in);

    var pbr_input = pbr_input_from_standard_material(in, is_front);

@if(SHADE_PART_DATA && SCREEN_SPACE_AMBIENT_OCCLUSION && !MESHLET_MESH_MATERIAL_PASS)
    shade_occlusion_base = pbr_input.material.base_color.rgb;

@if(SHADE_TRIPLANAR && !MESHLET_MESH_MATERIAL_PASS)
    shade_apply_triplanar(in, &pbr_input);

@if(SHADE_ORGANIC && !SHADE_TRIPLANAR && !MESHLET_MESH_MATERIAL_PASS)
    shade_apply_organic(in, &pbr_input, is_front);

@if(!MESHLET_MESH_MATERIAL_PASS) {
    let tag = get_tag(in.instance_index);
    if (tag & 0x80000000u) != 0u {
        pbr_input.material.base_color = vec4<f32>(pbr_input.material.base_color.rgb * tag_color(tag), pbr_input.material.base_color.a);
    }
}

@if(SHADE_PART_DATA && !MESHLET_MESH_MATERIAL_PASS) {
    let shade_entry = shade_part_entry(get_tag(in.instance_index));
    let shade_packed = u32(shade_entry.data.z) | (u32(shade_entry.data.w) << 16u);
    if (shade_packed & 0x80000000u) != 0u {
        pbr_input.material.base_color = vec4<f32>(pbr_input.material.base_color.rgb * tag_color(shade_packed), pbr_input.material.base_color.a * shade_entry.color.a);
    } else {
        pbr_input.material.base_color = vec4<f32>(pbr_input.material.base_color.rgb * shade_entry.color.rgb, pbr_input.material.base_color.a * shade_entry.color.a);
@if(SCREEN_SPACE_AMBIENT_OCCLUSION && !PREPASS_PIPELINE) {
        let shade_ssao = textureLoad(screen_space_ambient_occlusion_texture, vec2<i32>(in.position.xy - view.viewport.xy), 0i).r;
        pbr_input.diffuse_occlusion = min(pbr_input.diffuse_occlusion, ssao_multibounce(shade_ssao, shade_occlusion_base * shade_entry.color.rgb));
}
    }
}

@if(SHADE_OVERLAP && !MESHLET_MESH_MATERIAL_PASS)
    let shade_overlap_extra = shade_overlap_part(in.world_position.xyz, in.position.xy, shade_overlap_coords, &pbr_input);

    pbr_input.material.base_color = alpha_discard(
        pbr_input.material.flags,
        pbr_input.material.alpha_cutoff,
        pbr_input.material.base_color
    );

    apply_decals(&pbr_input);

@if(PREPASS_PIPELINE)
    let out = deferred_output(in, pbr_input);
@if(!PREPASS_PIPELINE)
    var out: FragmentOutput;
@if(!PREPASS_PIPELINE)
    if (pbr_input.material.flags & STANDARD_MATERIAL_FLAGS_UNLIT_BIT) == 0u {
        out.color = apply_pbr_lighting(pbr_input);
    } else {
        out.color = pbr_input.material.base_color;
    }

@if(!PREPASS_PIPELINE)
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);

@if(!PREPASS_PIPELINE && !MESHLET_MESH_MATERIAL_PASS) {
    let glow_tag = shade_part_tag(get_tag(in.instance_index));
    let alpha_bits = pbr_input.material.flags & pbr_types::STANDARD_MATERIAL_FLAGS_ALPHA_MODE_RESERVED_BITS;
    if (glow_tag & 0xC0000000u) == 0x40000000u
        && (alpha_bits == pbr_types::STANDARD_MATERIAL_FLAGS_ALPHA_MODE_OPAQUE || alpha_bits == pbr_types::STANDARD_MATERIAL_FLAGS_ALPHA_MODE_MASK) {
        out.color.a = 1.0 + f32(glow_tag & 0xffffu) / 1000.0;
    }
}

@if(SHADE_OVERLAP && !PREPASS_PIPELINE && !MESHLET_MESH_MATERIAL_PASS) {
    let overlap_alpha_bits = pbr_input.material.flags & pbr_types::STANDARD_MATERIAL_FLAGS_ALPHA_MODE_RESERVED_BITS;
    if (shade_overlap_extra > 0.0 && out.color.a >= 0.999
        && (overlap_alpha_bits == pbr_types::STANDARD_MATERIAL_FLAGS_ALPHA_MODE_OPAQUE || overlap_alpha_bits == pbr_types::STANDARD_MATERIAL_FLAGS_ALPHA_MODE_MASK)) {
        out.color.a = max(out.color.a, 1.0 + shade_overlap_extra);
    }
}

@if(MATERIAL_OIT_ENABLED) {
    let alpha_mode = pbr_input.material.flags & pbr_types::STANDARD_MATERIAL_FLAGS_ALPHA_MODE_RESERVED_BITS;
    if alpha_mode == pbr_types::STANDARD_MATERIAL_FLAGS_ALPHA_MODE_BLEND {
        oit_draw(in.position, vec4(out.color.rgb * out.color.a, out.color.a));
        discard;
    }
    if alpha_mode == pbr_types::STANDARD_MATERIAL_FLAGS_ALPHA_MODE_PREMULTIPLIED
        || alpha_mode == pbr_types::STANDARD_MATERIAL_FLAGS_ALPHA_MODE_ADD {
        oit_draw(in.position, out.color);
        discard;
    }
}

@if(FORWARD_DECAL)
        out.color.a = min(forward_decal_info.alpha, out.color.a);

        return out;
}
