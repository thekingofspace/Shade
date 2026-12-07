import bevy_pbr::render::forward_io::VertexOutput;
import bevy_pbr::render::view_transformations::position_world_to_view;

struct PostMask {
    slot: vec4<f32>,
};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> mask: PostMask;

fn post_encode_normal(normal: vec3<f32>) -> vec2<f32> {
    let folded = normal / max(abs(normal.x) + abs(normal.y) + abs(normal.z), 0.000001);
    if (folded.z >= 0.0) {
        return folded.xy;
    }
    return (vec2<f32>(1.0) - abs(folded.yx)) * select(vec2<f32>(-1.0), vec2<f32>(1.0), folded.xy >= vec2<f32>(0.0));
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> @location(0) vec4<f32> {
@if(SHADE_OVERLAP)
    _ = shade_overlap_clip(mask.slot.y, in.world_position.xyz, in.position.xy);
    let distance = -position_world_to_view(in.world_position.xyz).z;
    var normal = normalize(in.world_normal);
    if (!is_front) {
        normal = -normal;
    }
    let encoded = post_encode_normal(normal);
    return vec4<f32>(distance, mask.slot.x, encoded.x, encoded.y);
}
