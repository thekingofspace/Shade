import bevy_pbr::render::forward_io::VertexOutput;
import bevy_pbr::render::view_transformations::position_world_to_view;

struct HighlightMask {
    slot: vec4<f32>,
};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> mask: HighlightMask;

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let distance = -position_world_to_view(in.world_position.xyz).z;
    return vec4<f32>(distance, mask.slot.x, 0.0, 1.0);
}
