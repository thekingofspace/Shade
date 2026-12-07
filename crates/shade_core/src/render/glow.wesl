import bevy_core_pipeline::fullscreen_vertex_shader::FullscreenVertexOutput;

struct GlowSettings {
    viewport: vec4<f32>,
    step: vec4<f32>,
    strength: vec4<f32>,
};

@group(0) @binding(0) var source_texture: texture_2d<f32>;
@group(0) @binding(1) var source_sampler: sampler;
@group(0) @binding(2) var<uniform> settings: GlowSettings;

@group(0) @binding(3) var near_texture: texture_2d<f32>;
@group(0) @binding(4) var middle_texture: texture_2d<f32>;
@group(0) @binding(5) var far_texture: texture_2d<f32>;

fn capped(color: vec3<f32>) -> vec3<f32> {
    let luminance = dot(color, vec3<f32>(0.2126, 0.7152, 0.0722));
    return color * min(1.0, settings.strength.z / max(luminance, 0.0001));
}

@fragment
fn extract(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let size = vec2<i32>(textureDimensions(source_texture));
    let low = clamp(vec2<i32>(settings.viewport.xy), vec2<i32>(0), size - vec2<i32>(1));
    let high = clamp(vec2<i32>(settings.viewport.xy + settings.viewport.zw) - vec2<i32>(1), low, size - vec2<i32>(1));
    let start = low + vec2<i32>(floor(in.position.xy)) * 4;
    var sum = vec3<f32>(0.0);
    for (var y = 0; y < 4; y++) {
        for (var x = 0; x < 4; x++) {
            let pixel = clamp(start + vec2<i32>(x, y), low, high);
            let sample = textureLoad(source_texture, pixel, 0);
            let glow = sample.a - 1.0;
            if (glow > 0.0) {
                sum += capped(max(sample.rgb, vec3<f32>(0.0))) * glow;
            }
        }
    }
    return vec4<f32>(sum / 16.0, 1.0);
}

@fragment
fn blur(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let step = settings.step.xy;
    var sum = textureSampleLevel(source_texture, source_sampler, in.uv, 0.0).rgb * 0.13357122;
    var offsets = array<f32, 4>(1.4584295, 3.4039848, 5.3518058, 7.3029407);
    var weights = array<f32, 4>(0.23330843, 0.13592781, 0.05138318, 0.01259497);
    for (var tap = 0; tap < 4; tap++) {
        let offset = step * offsets[tap];
        sum += (textureSampleLevel(source_texture, source_sampler, in.uv + offset, 0.0).rgb + textureSampleLevel(source_texture, source_sampler, in.uv - offset, 0.0).rgb) * weights[tap];
    }
    return vec4<f32>(sum, 1.0);
}

@fragment
fn downsample(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let step = settings.step.xy;
    let a = textureSampleLevel(source_texture, source_sampler, in.uv + vec2<f32>(-step.x, -step.y), 0.0).rgb;
    let b = textureSampleLevel(source_texture, source_sampler, in.uv + vec2<f32>(step.x, -step.y), 0.0).rgb;
    let c = textureSampleLevel(source_texture, source_sampler, in.uv + vec2<f32>(-step.x, step.y), 0.0).rgb;
    let d = textureSampleLevel(source_texture, source_sampler, in.uv + vec2<f32>(step.x, step.y), 0.0).rgb;
    return vec4<f32>((a + b + c + d) * 0.25, 1.0);
}

@fragment
fn composite(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let color = textureLoad(source_texture, vec2<i32>(floor(in.position.xy)), 0);
    let local = (in.position.xy - settings.viewport.xy) / max(settings.viewport.zw, vec2<f32>(1.0));
    var glow = vec3<f32>(0.0);
    if (all(local >= vec2<f32>(0.0)) && all(local <= vec2<f32>(1.0))) {
        glow = textureSampleLevel(near_texture, source_sampler, local, 0.0).rgb * settings.strength.x
            + textureSampleLevel(middle_texture, source_sampler, local, 0.0).rgb * settings.strength.y
            + textureSampleLevel(far_texture, source_sampler, local, 0.0).rgb * settings.strength.w;
    }
    return vec4<f32>(color.rgb + glow, min(color.a, 1.0));
}
