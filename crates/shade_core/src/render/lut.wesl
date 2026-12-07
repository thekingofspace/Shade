import bevy_core_pipeline::fullscreen_vertex_shader::FullscreenVertexOutput;

struct LutSettings {
    values: vec4<f32>,
};

@group(0) @binding(0) var screen_texture: texture_2d<f32>;
@group(0) @binding(1) var screen_sampler: sampler;
@group(0) @binding(2) var lut_texture: texture_2d<f32>;
@group(0) @binding(3) var lut_sampler: sampler;
@group(0) @binding(4) var<uniform> settings: LutSettings;

fn encode_channel(value: f32) -> f32 {
    if (value <= 0.0031308) {
        return value * 12.92;
    }
    return 1.055 * pow(value, 1.0 / 2.4) - 0.055;
}

fn decode_channel(value: f32) -> f32 {
    if (value <= 0.04045) {
        return value / 12.92;
    }
    return pow((value + 0.055) / 1.055, 2.4);
}

fn encode(color: vec3<f32>) -> vec3<f32> {
    return vec3<f32>(encode_channel(color.r), encode_channel(color.g), encode_channel(color.b));
}

fn decode(color: vec3<f32>) -> vec3<f32> {
    return vec3<f32>(decode_channel(color.r), decode_channel(color.g), decode_channel(color.b));
}

fn lookup(color: vec3<f32>, size: f32) -> vec3<f32> {
    let scaled = clamp(color, vec3<f32>(0.0), vec3<f32>(1.0)) * (size - 1.0);
    let slice = floor(scaled.b);
    let next = min(slice + 1.0, size - 1.0);
    let blend = scaled.b - slice;
    let width = size * size;
    let u = (scaled.r + 0.5) / width;
    let v = (scaled.g + 0.5) / size;
    let low = textureSampleLevel(lut_texture, lut_sampler, vec2<f32>(u + slice * size / width, v), 0.0).rgb;
    let high = textureSampleLevel(lut_texture, lut_sampler, vec2<f32>(u + next * size / width, v), 0.0).rgb;
    return mix(low, high, blend);
}

@fragment
fn fragment(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let color = textureSample(screen_texture, screen_sampler, in.uv);
    let graded = decode(lookup(encode(clamp(color.rgb, vec3<f32>(0.0), vec3<f32>(1.0))), settings.values.x));
    return vec4<f32>(mix(color.rgb, graded, settings.values.y), color.a);
}
