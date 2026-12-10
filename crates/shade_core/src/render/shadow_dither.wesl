import bevy_pbr::{
    render::{
        pbr_prepass_functions,
        pbr_bindings,
        pbr_bindings::material,
        pbr_types,
        pbr_functions,
        pbr_functions::SampleBias,
        mesh_bindings::mesh,
        mesh_view_bindings::view,
    },
    prepass::io as prepass_io,
};

import bevy_render::bindless::{bindless_samplers_filtering, bindless_textures_2d};

@if(MESHLET_MESH_MATERIAL_PASS)
import bevy_pbr::meshlet::visibility_buffer_resolve::resolve_vertex_output;

@if(BINDLESS)
import bevy_pbr::render::pbr_bindings::material_indices;

@if(!MESHLET_MESH_MATERIAL_PASS)
fn shade_place_prepass(in: ptr<function, prepass_io::VertexOutput>, uv_transform: mat3x3<f32>) {
    let place = shade_place_decode(shade_part_tag(mesh[(*in).instance_index].tag));
    if (place.enabled) {
@if(VERTEX_UVS_A) {
        (*in).uv = shade_place_uv((*in).uv, place, shade_place_scale(uv_transform));
}
@if(VERTEX_TANGENTS) {
        (*in).world_tangent = shade_place_tangent((*in).world_normal, (*in).world_tangent, place.quarter);
}
    }
}

@if(SHADE_ORGANIC && !SHADE_TRIPLANAR && !MESHLET_MESH_MATERIAL_PASS)
fn shade_prepass_organic(in: prepass_io::VertexOutput, uv_transform: mat3x3<f32>) -> ShadeHex {
@if(BINDLESS)
    let slot = mesh[in.instance_index].material_and_lightmap_bind_group_slot & 0xffffu;
@if(BINDLESS)
    let flags = pbr_bindings::material_array[material_indices[slot].material].flags;
@if(BINDLESS)
    let base_color = pbr_bindings::material_array[material_indices[slot].material].base_color;
@if(BINDLESS)
    let alpha_cutoff = pbr_bindings::material_array[material_indices[slot].material].alpha_cutoff;
@if(!BINDLESS)
    let flags = pbr_bindings::material.flags;
@if(!BINDLESS)
    let base_color = pbr_bindings::material.base_color;
@if(!BINDLESS)
    let alpha_cutoff = pbr_bindings::material.alpha_cutoff;
    var uv = vec2<f32>(0.0);
@if(VERTEX_UVS_A)
    uv = (uv_transform * vec3<f32>(in.uv, 1.0)).xy;
    let mip = exp2(view.mip_bias);
    var hex = shade_hex_new(uv, dpdx(uv) * mip, dpdy(uv) * mip);
    var color = base_color;
@if(MAY_DISCARD || STANDARD_MATERIAL_NORMAL_MAP) {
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
        color = color * shade_hex_mix(taps, hex.weights);
    }
}
@if(MAY_DISCARD && STANDARD_MATERIAL_BASE_COLOR_UV_B)
    shade_prepass_discard(in);
@elif(MAY_DISCARD)
    pbr_prepass_functions::prepass_alpha_discard(flags, alpha_cutoff, vec4<f32>(color.rgb, color.a * shade_part_alpha(mesh[in.instance_index].tag)));
    return hex;
}

@if(PREPASS_FRAGMENT)
@fragment
fn fragment(
@if(MESHLET_MESH_MATERIAL_PASS)
    @builtin(position) frag_coord: vec4<f32>,
@if(!MESHLET_MESH_MATERIAL_PASS)
    vertex_output: prepass_io::VertexOutput,
@if(!MESHLET_MESH_MATERIAL_PASS)
    @builtin(front_facing) is_front: bool,
) -> prepass_io::FragmentOutput {
@if(MESHLET_MESH_MATERIAL_PASS)
    let in = resolve_vertex_output(frag_coord);
@if(MESHLET_MESH_MATERIAL_PASS)
    let is_front = true;
@if(!MESHLET_MESH_MATERIAL_PASS)
    var in = vertex_output;

@if(!MESHLET_MESH_MATERIAL_PASS && BINDLESS)
    let slot = mesh[in.instance_index].material_and_lightmap_bind_group_slot & 0xffffu;
@if(!MESHLET_MESH_MATERIAL_PASS && BINDLESS)
    let flags = pbr_bindings::material_array[material_indices[slot].material].flags;
@if(!MESHLET_MESH_MATERIAL_PASS && BINDLESS)
    let uv_transform = pbr_bindings::material_array[material_indices[slot].material].uv_transform;
@if(!MESHLET_MESH_MATERIAL_PASS && !BINDLESS)
    let flags = pbr_bindings::material.flags;
@if(!MESHLET_MESH_MATERIAL_PASS && !BINDLESS)
    let uv_transform = pbr_bindings::material.uv_transform;

@if(!MESHLET_MESH_MATERIAL_PASS && VISIBILITY_RANGE_DITHER)
    pbr_functions::visibility_range_dither(in.position, in.visibility_range_dither);

@if(!MESHLET_MESH_MATERIAL_PASS && SHADE_OVERLAP)
    shade_overlap_prepass(in.world_position.xyz, in.position.xy, shade_overlap_prepass_uv(in));

@if(!MESHLET_MESH_MATERIAL_PASS)
    shade_place_prepass(&in, uv_transform);

@if(SHADE_ORGANIC && !SHADE_TRIPLANAR && !MESHLET_MESH_MATERIAL_PASS)
    let shade_hex = shade_prepass_organic(in, uv_transform);
@elif(!MESHLET_MESH_MATERIAL_PASS)
    shade_prepass_discard(in);

    var out: prepass_io::FragmentOutput;

@if(UNCLIPPED_DEPTH_ORTHO_EMULATION)
    out.frag_depth = in.unclipped_depth;

@if(NORMAL_PREPASS)
    if (flags & pbr_types::STANDARD_MATERIAL_FLAGS_UNLIT_BIT) == 0u {
        let double_sided = (flags & pbr_types::STANDARD_MATERIAL_FLAGS_DOUBLE_SIDED_BIT) != 0u;
@if(MESHLET_MESH_MATERIAL_PASS)
        let mesh_flags = in.mesh_flags;
@else
        let mesh_flags = mesh[in.instance_index].flags;
        let is_logically_front = pbr_functions::winding_corrected_front_facing(mesh_flags, is_front);

        let world_normal = pbr_functions::prepare_world_normal(
            in.world_normal,
            double_sided,
            is_logically_front,
        );

        var normal = world_normal;

@if(VERTEX_UVS) {
@if(VERTEX_TANGENTS) {
@if(STANDARD_MATERIAL_NORMAL_MAP) {

@if(SHADE_ORGANIC && !SHADE_TRIPLANAR && !STANDARD_MATERIAL_NORMAL_MAP_UV_B && !MESHLET_MESH_MATERIAL_PASS) {
@if(BINDLESS)
        let organic_texture = bindless_textures_2d[material_indices[slot].normal_map_texture];
@else
        let organic_texture = pbr_bindings::normal_map_texture;
@if(BINDLESS)
        let organic_sampler = bindless_samplers_filtering[material_indices[slot].normal_map_sampler];
@else
        let organic_sampler = pbr_bindings::normal_map_sampler;
        var organic_normal = shade_hex_normal(organic_texture, organic_sampler, shade_hex, flags);
        if (double_sided && !is_logically_front) {
            organic_normal = -organic_normal;
        }
        let organic_tbn = pbr_functions::calculate_tbn_mikktspace(normal, in.world_tangent);
        normal = normalize(organic_normal.x * organic_tbn[0] + organic_normal.y * organic_tbn[1] + organic_normal.z * organic_tbn[2]);
}
@else {

@if(STANDARD_MATERIAL_NORMAL_MAP_UV_B)
        let uv = (uv_transform * vec3(in.uv_b, 1.0)).xy;
@else
        let uv = (uv_transform * vec3(in.uv, 1.0)).xy;

        var bias: SampleBias;
@if(MESHLET_MESH_MATERIAL_PASS) {
        let mip_scale = exp2(view.mip_bias);
        bias.ddx_uv = in.ddx_uv * mip_scale;
        bias.ddy_uv = in.ddy_uv * mip_scale;
}
@if(!MESHLET_MESH_MATERIAL_PASS)
        bias.mip_bias = view.mip_bias;

@if(BINDLESS)
        let texture = bindless_textures_2d[material_indices[slot].normal_map_texture];
@else
        let texture = pbr_bindings::normal_map_texture;
@if(BINDLESS)
        let sampler_ = bindless_samplers_filtering[material_indices[slot].normal_map_sampler];
@else
        let sampler_ = pbr_bindings::normal_map_sampler;
@if(MESHLET_MESH_MATERIAL_PASS)
        let Nt =
            textureSampleGrad(
                texture,
                sampler_,
                uv,
                bias.ddx_uv,
                bias.ddy_uv,
            ).rgb;
@if(!MESHLET_MESH_MATERIAL_PASS)
        let Nt =
            textureSampleBias(
                texture,
                sampler_,
                uv,
                bias.mip_bias,
            ).rgb;
        let TBN = pbr_functions::calculate_tbn_mikktspace(normal, in.world_tangent);

        normal = pbr_functions::apply_normal_mapping(
            flags,
            TBN,
            double_sided,
            is_logically_front,
            Nt,
        );

}
}
}
}

        out.normal = vec4(normal * 0.5 + vec3(0.5), 1.0);
    } else {
        out.normal = vec4(in.world_normal * 0.5 + vec3(0.5), 1.0);
    }

@if(MOTION_VECTOR_PREPASS && MESHLET_MESH_MATERIAL_PASS)
    out.motion_vector = in.motion_vector;
@if(MOTION_VECTOR_PREPASS && !MESHLET_MESH_MATERIAL_PASS)
    out.motion_vector = pbr_prepass_functions::calculate_motion_vector(in.world_position, in.previous_world_position);

    return out;
}
@else
@fragment
fn fragment(vertex_output: prepass_io::VertexOutput) {
    var in = vertex_output;
@if(SHADE_OVERLAP)
    shade_overlap_prepass(in.world_position.xyz, in.position.xy, shade_overlap_prepass_uv(in));
@if(BINDLESS)
    let slot = mesh[in.instance_index].material_and_lightmap_bind_group_slot & 0xffffu;
@if(BINDLESS)
    let uv_transform = pbr_bindings::material_array[material_indices[slot].material].uv_transform;
@else
    let uv_transform = pbr_bindings::material.uv_transform;
@if(!MESHLET_MESH_MATERIAL_PASS)
    shade_place_prepass(&in, uv_transform);
@if(SHADE_ORGANIC && !SHADE_TRIPLANAR && !MESHLET_MESH_MATERIAL_PASS)
    _ = shade_prepass_organic(in, uv_transform);
@else
    shade_prepass_discard(in);
@if(BINDLESS)
    var alpha = pbr_bindings::material_array[material_indices[slot].material].base_color.a;
@if(!BINDLESS)
    var alpha = pbr_bindings::material.base_color.a;
@if(SHADE_PART_DATA)
    alpha = alpha * shade_part_alpha(mesh[in.instance_index].tag);
@if(BINDLESS)
    let transmission = pbr_bindings::material_array[material_indices[slot].material].specular_transmission;
@if(!BINDLESS)
    let transmission = pbr_bindings::material.specular_transmission;
    shade_shadow_dither(in.position, alpha * (1.0 - 0.85 * clamp(transmission, 0.0, 1.0)));
}

@if(SHADE_OVERLAP)
fn shade_overlap_prepass_uv(in: prepass_io::VertexOutput) -> vec2<f32> {
    var uv = vec2<f32>(0.0);
@if(VERTEX_UVS_A)
    uv = in.uv;
    return uv;
}

fn shade_prepass_discard(in: prepass_io::VertexOutput) {
@if(!SHADE_PART_DATA)
    pbr_prepass_functions::prepass_sample_color_and_alpha_discard(in);
@if(SHADE_PART_DATA && MAY_DISCARD) {
@if(BINDLESS)
    let slot = mesh[in.instance_index].material_and_lightmap_bind_group_slot & 0xffffu;
@if(BINDLESS)
    var output_color: vec4<f32> = pbr_bindings::material_array[material_indices[slot].material].base_color;
@if(BINDLESS)
    let flags = pbr_bindings::material_array[material_indices[slot].material].flags;
@if(BINDLESS)
    let alpha_cutoff = pbr_bindings::material_array[material_indices[slot].material].alpha_cutoff;
@if(BINDLESS)
    let uv_transform = pbr_bindings::material_array[material_indices[slot].material].uv_transform;
@if(!BINDLESS)
    var output_color: vec4<f32> = pbr_bindings::material.base_color;
@if(!BINDLESS)
    let flags = pbr_bindings::material.flags;
@if(!BINDLESS)
    let alpha_cutoff = pbr_bindings::material.alpha_cutoff;
@if(!BINDLESS)
    let uv_transform = pbr_bindings::material.uv_transform;
@if(VERTEX_UVS) {
@if(STANDARD_MATERIAL_BASE_COLOR_UV_B)
    var uv = in.uv_b;
@else
    var uv = in.uv;
    uv = (uv_transform * vec3(uv, 1.0)).xy;
    if (flags & pbr_types::STANDARD_MATERIAL_FLAGS_BASE_COLOR_TEXTURE_BIT) != 0u {
@if(BINDLESS)
        let texture = bindless_textures_2d[material_indices[slot].base_color_texture];
@else
        let texture = pbr_bindings::base_color_texture;
@if(BINDLESS)
        let sampler_ = bindless_samplers_filtering[material_indices[slot].base_color_sampler];
@else
        let sampler_ = pbr_bindings::base_color_sampler;
        output_color = output_color * textureSampleBias(texture, sampler_, uv, view.mip_bias);
    }
}
    output_color.a = output_color.a * shade_part_alpha(mesh[in.instance_index].tag);
    pbr_prepass_functions::prepass_alpha_discard(flags, alpha_cutoff, output_color);
}
}

fn shade_shadow_dither(position: vec4<f32>, alpha: f32) {
    if (alpha >= 0.999) {
        return;
    }
    var bayer = array<f32, 16>(0.0, 8.0, 2.0, 10.0, 12.0, 4.0, 14.0, 6.0, 3.0, 11.0, 1.0, 9.0, 15.0, 7.0, 13.0, 5.0);
    let cell = vec2<u32>(floor(position.xy)) % vec2<u32>(4u);
    let threshold = (bayer[cell.y * 4u + cell.x] + 0.5) / 16.0;
    if (alpha < threshold) {
        discard;
    }
}
