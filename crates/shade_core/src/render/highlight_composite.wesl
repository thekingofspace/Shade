import bevy_pbr::render::forward_io::VertexOutput;
import bevy_pbr::render::view_transformations::depth_ndc_to_view_z;

@if(DEPTH_PREPASS)
import bevy_pbr::prepass::utils::prepass_depth;

struct HighlightComposite {
    fill: array<vec4<f32>, 32>,
    outline: array<vec4<f32>, 32>,
    flags: array<vec4<f32>, 32>,
    settings: vec4<f32>,
    viewport: vec4<f32>,
};

struct FullscreenVertex {
    @location(0) position: vec3<f32>,
};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> composite: HighlightComposite;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var mask_texture: texture_2d<f32>;

@vertex
fn vertex(vertex: FullscreenVertex) -> VertexOutput {
    var out: VertexOutput;
    out.position = vec4<f32>(vertex.position.xy * 2.0, 0.5, 1.0);
    return out;
}

fn scene_distance(pixel: vec2<i32>) -> f32 {
    var distance = 1.0e30;
    @if(DEPTH_PREPASS) {
        let depth = prepass_depth(vec4<f32>(vec2<f32>(pixel) + vec2<f32>(0.5), 0.0, 1.0), 0u);
        if (depth > 0.0) {
            distance = -depth_ndc_to_view_z(depth);
        }
    }
    return distance;
}

fn visible_slot(pixel: vec2<i32>, size: vec2<i32>) -> i32 {
    let low = max(vec2<i32>(composite.viewport.xy), vec2<i32>(0));
    let high = min(vec2<i32>(composite.viewport.xy + composite.viewport.zw), size);
    if (any(pixel < low) || any(pixel >= high)) {
        return -1;
    }
    let value = textureLoad(mask_texture, pixel, 0);
    let slot = i32(round(value.g)) - 1;
    if (slot < 0 || slot >= 32) {
        return -1;
    }
    if (composite.flags[slot].x < 0.5 && value.r > scene_distance(pixel) * 1.003 + 0.03) {
        return -1;
    }
    return slot;
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let size = vec2<i32>(textureDimensions(mask_texture));
    let pixel = vec2<i32>(in.position.xy);
    let own = visible_slot(pixel, size);
    let width = composite.settings.x;
    let reach = i32(ceil(width));
    var nearest = -1;
    var nearest_distance = 1.0e9;
    for (var y = -reach; y <= reach; y++) {
        for (var x = -reach; x <= reach; x++) {
            let distance = length(vec2<f32>(f32(x), f32(y)));
            if (distance > width + 0.5 || distance >= nearest_distance) {
                continue;
            }
            let slot = visible_slot(pixel + vec2<i32>(x, y), size);
            if (slot >= 0 && slot != own) {
                nearest = slot;
                nearest_distance = distance;
            }
        }
    }
    var color = vec3<f32>(0.0);
    var alpha = 0.0;
    if (own >= 0) {
        color = composite.fill[own].rgb;
        alpha = composite.fill[own].a;
    }
    if (nearest >= 0) {
        let line = composite.outline[nearest];
        let coverage = line.a * clamp(width + 0.5 - nearest_distance, 0.0, 1.0);
        let combined = coverage + alpha * (1.0 - coverage);
        if (combined > 0.0) {
            color = (line.rgb * coverage + color * alpha * (1.0 - coverage)) / combined;
        }
        alpha = combined;
    }
    if (alpha <= 0.001) {
        discard;
    }
    return vec4<f32>(color, alpha);
}
