import bevy_pbr::render::{
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing},
    forward_io::{VertexOutput, FragmentOutput},
};

struct TrailShading {
    settings: vec4<f32>,
};

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> trail: TrailShading;

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    let pbr_input = pbr_input_from_standard_material(in, is_front);
    let base = pbr_input.material.base_color;
    var color = base.rgb * trail.settings.z;
    if (trail.settings.y > 0.0) {
        let lit = apply_pbr_lighting(pbr_input);
        color = mix(color, lit.rgb, trail.settings.y);
    }
    let shaded = main_pass_post_lighting_processing(pbr_input, vec4<f32>(color, base.a));
    let alpha = clamp(base.a, 0.0, 1.0);
    var out: FragmentOutput;
    out.color = vec4<f32>(shaded.rgb * alpha, alpha * (1.0 - trail.settings.x));
    return out;
}
