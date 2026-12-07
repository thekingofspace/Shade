pub const MULTISAMPLED_DEF: &str = "MULTISAMPLED";

pub const COMMON: &str = r#"import bevy_core_pipeline::fullscreen_vertex_shader::FullscreenVertexOutput;

struct PostView {
    viewport: vec4<f32>,
    view_from_clip: mat4x4<f32>,
    world_from_clip: mat4x4<f32>,
    camera: vec4<f32>,
};

@group(0) @binding(0) var post_source: texture_2d<f32>;
@group(0) @binding(1) var post_sampler: sampler;
@group(0) @binding(2) var post_mask: texture_2d<f32>;
@if(MULTISAMPLED)
@group(0) @binding(3) var post_depth: texture_depth_multisampled_2d;
@if(!MULTISAMPLED)
@group(0) @binding(3) var post_depth: texture_depth_2d;

fn post_viewport() -> vec4<f32> {
    return shade_post.view.viewport;
}

fn post_clamp_pixel(pixel: vec2<i32>) -> vec2<i32> {
    let viewport = post_viewport();
    let low = vec2<i32>(viewport.xy);
    let high = max(low, vec2<i32>(viewport.xy + viewport.zw) - vec2<i32>(1));
    let size = vec2<i32>(textureDimensions(post_source)) - vec2<i32>(1);
    return clamp(clamp(pixel, low, high), vec2<i32>(0), size);
}

fn post_raw_depth(pixel: vec2<i32>) -> f32 {
    var depth = 0.0;
    @if(MULTISAMPLED) {
        depth = textureLoad(post_depth, pixel, 0);
    }
    @if(!MULTISAMPLED) {
        depth = textureLoad(post_depth, pixel, 0);
    }
    return depth;
}

fn post_distance(pixel: vec2<i32>) -> f32 {
    let depth = post_raw_depth(post_clamp_pixel(pixel));
    if (depth <= 0.0) {
        return 1.0e9;
    }
    let view = shade_post.view.view_from_clip * vec4<f32>(0.0, 0.0, depth, 1.0);
    return max(-view.z / view.w, 0.0);
}

fn post_world_position(pixel: vec2<i32>) -> vec3<f32> {
    let clamped = post_clamp_pixel(pixel);
    let viewport = post_viewport();
    let uv = (vec2<f32>(clamped) + vec2<f32>(0.5) - viewport.xy) / max(viewport.zw, vec2<f32>(1.0));
    let depth = max(post_raw_depth(clamped), 0.0000001);
    let ndc = vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, depth, 1.0);
    let world = shade_post.view.world_from_clip * ndc;
    return world.xyz / world.w;
}

fn post_mask_texel(pixel: vec2<i32>) -> vec4<f32> {
    let viewport = post_viewport();
    let low = max(vec2<i32>(viewport.xy), vec2<i32>(0));
    let high = min(vec2<i32>(viewport.xy + viewport.zw), vec2<i32>(textureDimensions(post_mask)));
    if (any(pixel < low) || any(pixel >= high)) {
        return vec4<f32>(0.0);
    }
    return textureLoad(post_mask, pixel, 0);
}

fn post_raw_slot(texel: vec4<f32>) -> i32 {
    return i32(round(texel.g));
}

fn post_texel_visible(pixel: vec2<i32>, texel: vec4<f32>) -> bool {
    return post_raw_slot(texel) > 0 && texel.r <= post_distance(pixel) * 1.003 + 0.03;
}

fn post_slot_at(pixel: vec2<i32>) -> i32 {
    let texel = post_mask_texel(pixel);
    if (post_texel_visible(pixel, texel)) {
        return post_raw_slot(texel);
    }
    return 0;
}

fn post_decode_normal(encoded: vec2<f32>) -> vec3<f32> {
    var normal = vec3<f32>(encoded.x, encoded.y, 1.0 - abs(encoded.x) - abs(encoded.y));
    let fold = max(-normal.z, 0.0);
    normal.x += select(fold, -fold, normal.x >= 0.0);
    normal.y += select(fold, -fold, normal.y >= 0.0);
    let length_squared = dot(normal, normal);
    if (length_squared < 0.000001) {
        return vec3<f32>(0.0);
    }
    return normal * inverseSqrt(length_squared);
}

fn post_luminance(color: vec3<f32>) -> f32 {
    return dot(color, vec3<f32>(0.2126, 0.7152, 0.0722));
}

fn post_to_gamma(color: vec3<f32>) -> vec3<f32> {
    return pow(max(color, vec3<f32>(0.0)), vec3<f32>(1.0 / 2.2));
}

fn post_to_linear(color: vec3<f32>) -> vec3<f32> {
    return pow(max(color, vec3<f32>(0.0)), vec3<f32>(2.2));
}
"#;

pub const SHADER_HEADER: &str = r#"
struct PostShaderPass {
    view: PostView,
    info: vec4<f32>,
    params: array<vec4<f32>, 16>,
};

@group(0) @binding(4) var<uniform> shade_post: PostShaderPass;
@group(0) @binding(5) var shad_texture_0: texture_2d<f32>;
@group(0) @binding(6) var shad_sampler_0: sampler;
@group(0) @binding(7) var shad_texture_1: texture_2d<f32>;
@group(0) @binding(8) var shad_sampler_1: sampler;
@group(0) @binding(9) var shad_texture_2: texture_2d<f32>;
@group(0) @binding(10) var shad_sampler_2: sampler;
@group(0) @binding(11) var shad_texture_3: texture_2d<f32>;
@group(0) @binding(12) var shad_sampler_3: sampler;

struct ShadUniform {
    color: vec4<f32>,
    surface: vec4<f32>,
    emissive: vec4<f32>,
    extra: vec4<f32>,
    params: array<vec4<f32>, 16>,
};

var<private> shad: ShadUniform;
var<private> shade_post_pixel: vec2<i32>;

fn shade_water_disturbance(position: vec3<f32>, time: f32) -> f32 {
    return 0.0;
}

fn shade_has_texture(slot: u32) -> bool {
    return ((u32(shade_post.info.z + 0.5) >> slot) & 1u) == 1u;
}

struct PostInput {
    uv: vec2<f32>,
    pixel: vec2<f32>,
    pixel_size: vec2<f32>,
    resolution: vec2<f32>,
    time: f32,
    color: vec4<f32>,
    depth: f32,
    normal: vec3<f32>,
    position: vec3<f32>,
    view: vec3<f32>,
};

fn shade_post_texel() -> vec2<f32> {
    return vec2<f32>(1.0) / max(post_viewport().zw, vec2<f32>(1.0));
}

fn shade_post_resolution() -> vec2<f32> {
    return post_viewport().zw;
}

fn shade_post_pixel_position() -> vec2<f32> {
    return vec2<f32>(shade_post_pixel) + vec2<f32>(0.5) - post_viewport().xy;
}

fn shade_post_uv() -> vec2<f32> {
    return shade_post_pixel_position() * shade_post_texel();
}

fn shade_post_pixel_of(uv: vec2<f32>) -> vec2<i32> {
    let viewport = post_viewport();
    return vec2<i32>(floor(viewport.xy + uv * viewport.zw));
}

fn shade_post_offset_pixel(offset: vec2<f32>) -> vec2<i32> {
    return shade_post_pixel + vec2<i32>(round(offset));
}

fn scene_color(uv: vec2<f32>) -> vec4<f32> {
    let viewport = post_viewport();
    let size = vec2<f32>(textureDimensions(post_source));
    let low = (viewport.xy + vec2<f32>(0.5)) / size;
    let high = (viewport.xy + viewport.zw - vec2<f32>(0.5)) / size;
    let sample_uv = clamp((viewport.xy + uv * viewport.zw) / size, low, high);
    return textureSampleLevel(post_source, post_sampler, sample_uv, 0.0);
}

fn scene_color_at(offset: vec2<f32>) -> vec4<f32> {
    return textureLoad(post_source, post_clamp_pixel(shade_post_offset_pixel(offset)), 0);
}

fn scene_depth(uv: vec2<f32>) -> f32 {
    return post_distance(shade_post_pixel_of(uv));
}

fn scene_depth_at(offset: vec2<f32>) -> f32 {
    return post_distance(shade_post_offset_pixel(offset));
}

fn shade_post_normal_of(pixel: vec2<i32>) -> vec3<f32> {
    let texel = post_mask_texel(pixel);
    if (post_raw_slot(texel) != i32(shade_post.info.x) || !post_texel_visible(pixel, texel)) {
        return vec3<f32>(0.0);
    }
    return post_decode_normal(texel.ba);
}

fn scene_normal(uv: vec2<f32>) -> vec3<f32> {
    return shade_post_normal_of(shade_post_pixel_of(uv));
}

fn scene_normal_at(offset: vec2<f32>) -> vec3<f32> {
    return shade_post_normal_of(shade_post_offset_pixel(offset));
}

fn volume_mask(uv: vec2<f32>) -> f32 {
    return select(0.0, 1.0, post_slot_at(shade_post_pixel_of(uv)) == i32(shade_post.info.x));
}

fn volume_mask_at(offset: vec2<f32>) -> f32 {
    return select(0.0, 1.0, post_slot_at(shade_post_offset_pixel(offset)) == i32(shade_post.info.x));
}
"#;

pub const FRAGMENT: &str = r#"
@fragment
fn fragment(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let pixel = vec2<i32>(floor(in.position.xy));
    let source = textureLoad(post_source, pixel, 0);
    if (post_slot_at(pixel) != i32(shade_post.info.x)) {
        return source;
    }
    shade_post_pixel = pixel;
    for (var index = 0; index < 16; index++) {
        shad.params[index] = shade_post.params[index];
    }
    shad.surface = vec4<f32>(0.5, 0.0, 0.0, shade_post.info.z);
    var input: PostInput;
    input.uv = shade_post_uv();
    input.pixel = shade_post_pixel_position();
    input.pixel_size = shade_post_texel();
    input.resolution = shade_post_resolution();
    input.time = shade_post.view.camera.w;
    input.color = source;
    input.depth = post_distance(pixel);
    input.normal = shade_post_normal_of(pixel);
    input.position = post_world_position(pixel);
    input.view = normalize(shade_post.view.camera.xyz - input.position);
    let result = post(input);
    let blend = clamp(result.a, 0.0, 1.0) * clamp(shade_post.info.y, 0.0, 1.0);
    return vec4<f32>(mix(source.rgb, max(result.rgb, vec3<f32>(0.0)), blend), source.a);
}
"#;

pub const TEMPLATE: &str = r#"@parameter("Tint", Color3) 0.35, 0.9, 1
@parameter("LineSpacing") 4

fn post(input: PostInput) -> vec4<f32> {
    let grey = dot(input.color.rgb, vec3<f32>(0.2126, 0.7152, 0.0722));
    let lines = 0.7 + 0.3 * step(0.5, fract(input.pixel.y / max(parameter("LineSpacing").x, 1.0) + input.time * 0.5));
    let inside = volume_mask_at(vec2<f32>(2.0, 0.0)) * volume_mask_at(vec2<f32>(-2.0, 0.0)) * volume_mask_at(vec2<f32>(0.0, 2.0)) * volume_mask_at(vec2<f32>(0.0, -2.0));
    let rim = 1.0 - inside;
    let color = parameter("Tint").rgb * (grey * 1.6 * lines + rim * 0.8);
    return vec4<f32>(color, 1.0);
}
"#;

pub fn to_post(code: &str) -> String {
    code.replace("in.world_position.xyz", "input.position")
        .replace("pbr_input.N", "input.normal")
        .replace("pbr_input.V", "input.view")
        .replace("globals.time", "input.time")
}

pub fn graph_function(declarations: &str, body: &str, color: &str, alpha: &str) -> String {
    format!(
        "fn post(input: PostInput) -> vec4<f32> {{\n    let shade_uv = input.uv;\n    var shade_base: ShadeBase;\n    shade_base.color = input.color.rgb;\n    shade_base.alpha = 1.0;\n    shade_base.roughness = 0.5;\n    shade_base.metalness = 0.0;\n    shade_base.emissive = vec3<f32>(0.0);\n    shade_base.occlusion = 1.0;\n    shade_base.normal = input.normal;\n{declarations}{}    return vec4<f32>({}, {});\n}}\n",
        to_post(body),
        to_post(color),
        to_post(alpha)
    )
}
