import bevy_render::view::View;
import bevy_core_pipeline::fullscreen_vertex_shader::FullscreenVertexOutput;

struct CloudSettings {
    shape: vec4<f32>,
    noise: vec4<f32>,
    wind: vec4<f32>,
    light_direction: vec4<f32>,
    light_color: vec4<f32>,
    ambient_top: vec4<f32>,
    ambient_bottom: vec4<f32>,
    albedo: vec4<f32>,
    fog: vec4<f32>,
    fog_params: vec4<f32>,
    march: vec4<f32>,
    extra: vec4<f32>,
};

struct CloudFrame {
    previous_clip_from_world: mat4x4<f32>,
    size: vec4<f32>,
    params: vec4<f32>,
};

struct LowOutput {
    @location(0) color: vec4<f32>,
    @location(1) info: vec4<f32>,
};

@group(0) @binding(0) var<uniform> view: View;
@group(0) @binding(1) var<uniform> settings: CloudSettings;
@group(0) @binding(2) var<uniform> frame: CloudFrame;
@if(MULTISAMPLED)
@group(0) @binding(3) var depth_texture: texture_depth_multisampled_2d;
@else
@group(0) @binding(3) var depth_texture: texture_depth_2d;
@group(0) @binding(4) var shape_texture: texture_3d<f32>;
@group(0) @binding(5) var detail_texture: texture_3d<f32>;
@group(0) @binding(6) var weather_texture: texture_2d<f32>;
@group(0) @binding(7) var repeat_sampler: sampler;
@group(0) @binding(8) var clamp_sampler: sampler;
@group(0) @binding(9) var current_color: texture_2d<f32>;
@group(0) @binding(10) var current_info: texture_2d<f32>;
@group(0) @binding(11) var history_color: texture_2d<f32>;
@group(0) @binding(13) var resolved_color: texture_2d<f32>;
@group(0) @binding(14) var resolved_info: texture_2d<f32>;

const FAR: f32 = 10000000.0;
const PI: f32 = 3.14159265;
const SUN_SCALE: f32 = 10.0;
const SHADOW_SAMPLES: i32 = 4;
const WEATHER_SPREAD: f32 = 1.6;

fn remap(value: f32, low: f32, high: f32, new_low: f32, new_high: f32) -> f32 {
    return new_low + (value - low) / max(high - low, 0.00001) * (new_high - new_low);
}

fn ndc_from_pixel(pixel: vec2<f32>) -> vec2<f32> {
    let uv = (pixel - view.viewport.xy) / view.viewport.zw;
    return vec2<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0);
}

fn ray_direction(pixel: vec2<f32>) -> vec3<f32> {
    let near = view.world_from_clip * vec4<f32>(ndc_from_pixel(pixel), 1.0, 1.0);
    return normalize(near.xyz / near.w - view.world_position);
}

fn scene_distance(pixel: vec2<f32>, depth: f32) -> f32 {
    if (depth <= settings.extra.w) {
        return FAR;
    }
    let world = view.world_from_clip * vec4<f32>(ndc_from_pixel(pixel), depth, 1.0);
    return length(world.xyz / world.w - view.world_position);
}

fn scene_depth(pixel: vec2<f32>) -> f32 {
    let clamped = clamp(vec2<i32>(pixel), vec2<i32>(0), vec2<i32>(textureDimensions(depth_texture)) - 1);
    return textureLoad(depth_texture, clamped, 0);
}

fn slab(origin: vec3<f32>, direction: vec3<f32>) -> vec2<f32> {
    let bottom = settings.shape.x;
    let top = settings.shape.y;
    if (abs(direction.y) < 0.00001) {
        if (origin.y >= bottom && origin.y <= top) {
            return vec2<f32>(0.0, FAR);
        }
        return vec2<f32>(1.0, 0.0);
    }
    let a = (bottom - origin.y) / direction.y;
    let b = (top - origin.y) / direction.y;
    return vec2<f32>(max(min(a, b), 0.0), max(a, b));
}

fn height_fraction(y: f32) -> f32 {
    return (y - settings.shape.x) / max(settings.shape.y - settings.shape.x, 1.0);
}

fn drifted(point: vec3<f32>) -> vec3<f32> {
    return point - vec3<f32>(settings.wind.x, 0.0, settings.wind.y);
}

fn cloud_density(point: vec3<f32>, height: f32, detailed: bool) -> f32 {
    if (height <= 0.0 || height >= 1.0) {
        return 0.0;
    }
    let moved = drifted(point);
    let weather = textureSampleLevel(weather_texture, repeat_sampler, moved.xz * settings.noise.z, 0.0).rg;
    let cover = settings.shape.z;
    let local = clamp(cover * (1.0 + (weather.r - 0.5) * WEATHER_SPREAD), 0.0, 1.0);
    let coverage = mix(local, 1.0, smoothstep(0.8, 1.0, cover));
    if (coverage <= 0.001) {
        return 0.0;
    }
    let bottom = clamp(remap(height, 0.0, 0.08, 0.0, 1.0), 0.0, 1.0);
    let top = clamp(remap(height, 0.3 + 0.6 * weather.g, 1.0, 1.0, 0.0), 0.0, 1.0);
    let profile = bottom * top;
    let base = textureSampleLevel(shape_texture, repeat_sampler, moved * vec3<f32>(1.0, 2.0, 1.0) * settings.noise.x, 0.0).r;
    var density = remap(base * profile, 1.0 - coverage, 1.0, 0.0, 1.0) * coverage;
    if (density <= 0.0) {
        return 0.0;
    }
    if (detailed && settings.march.z > 0.5 && settings.noise.w > 0.0) {
        let fine = textureSampleLevel(detail_texture, repeat_sampler, (moved + vec3<f32>(0.0, settings.wind.x * 0.1, 0.0)) * settings.noise.y, 0.0).rgb;
        let wisps = fine.r * 0.625 + fine.g * 0.25 + fine.b * 0.125;
        let erosion = mix(wisps, 1.0 - wisps, clamp(height * 5.0, 0.0, 1.0));
        density = remap(density, erosion * 0.4 * settings.noise.w, 1.0, 0.0, 1.0);
    }
    return clamp(density, 0.0, 1.0);
}

fn henyey_greenstein(cosine: f32, g: f32) -> f32 {
    let g2 = g * g;
    return (1.0 - g2) / (4.0 * PI * pow(max(1.0 + g2 - 2.0 * g * cosine, 0.0001), 1.5));
}

fn sun_scattering(depth: f32, cosine: f32) -> f32 {
    var total = 0.0;
    var strength = 1.0;
    var reach = 1.0;
    var forward = settings.light_direction.w;
    for (var octave = 0; octave < 4; octave++) {
        let phase = mix(henyey_greenstein(cosine, forward), henyey_greenstein(cosine, -0.25 * forward), 0.3);
        total += strength * phase * exp(-depth * reach);
        strength *= 0.5;
        reach *= 0.5;
        forward *= 0.5;
    }
    return total;
}

fn light_depth(point: vec3<f32>) -> f32 {
    let direction = settings.light_direction.xyz;
    let steps = i32(settings.march.y);
    let span = settings.extra.y;
    var total = 0.0;
    var travelled = 0.0;
    let denominator = pow(2.0, f32(steps)) - 1.0;
    for (var index = 0; index < steps; index++) {
        let segment = span * pow(2.0, f32(index)) / denominator;
        let sample_point = point + direction * (travelled + segment * 0.5);
        let height = height_fraction(sample_point.y);
        if (height >= 1.0) {
            break;
        }
        total += cloud_density(sample_point, height, false) * segment;
        travelled += segment;
    }
    return total * settings.shape.w;
}

fn fog_amount(direction: vec3<f32>, distance: f32) -> f32 {
    let density = settings.fog.w;
    if (density <= 0.0) {
        return 0.0;
    }
    let scale = settings.fog_params.x;
    let rise = direction.y * distance / scale;
    var depth = density * distance;
    if (rise > 0.001) {
        depth = density * distance * (1.0 - exp(-rise)) / rise;
    }
    return 1.0 - exp(-depth);
}

fn interleaved_noise(pixel: vec2<f32>, index: f32) -> f32 {
    let shifted = pixel + 5.588238 * index;
    return fract(52.9829189 * fract(0.06711056 * shifted.x + 0.00583715 * shifted.y));
}

struct MarchResult {
    light: vec3<f32>,
    transmittance: f32,
    distance: f32,
};

fn march_clouds(origin: vec3<f32>, direction: vec3<f32>, scene: f32, jitter: f32) -> MarchResult {
    var result: MarchResult;
    result.light = vec3<f32>(0.0);
    result.transmittance = 1.0;
    result.distance = FAR;
    let interval = slab(origin, direction);
    let start = interval.x;
    let finish = min(min(interval.y, scene), settings.fog_params.w);
    if (finish <= start) {
        return result;
    }
    let span = finish - start;
    let curve = mix(2.0, 1.0, clamp(start / max(span, 1.0), 0.0, 1.0));
    let steps = max(settings.march.x, 1.0);
    let cosine = dot(direction, settings.light_direction.xyz);
    let absorption = settings.ambient_top.w;
    let albedo = 1.0 - 0.45 * absorption;
    let fade_start = settings.fog_params.z;
    let fade_end = settings.fog_params.w;
    var transmittance = 1.0;
    var light = vec3<f32>(0.0);
    var weighted = 0.0;
    var weight = 0.0;
    for (var index = 0.0; index < steps; index += 1.0) {
        let a = index / steps;
        let b = (index + 1.0) / steps;
        let segment = span * (pow(b, curve) - pow(a, curve));
        let t = start + span * pow((index + jitter) / steps, curve);
        let point = origin + direction * t;
        let height = height_fraction(point.y);
        let fade = 1.0 - smoothstep(fade_start, fade_end, t);
        let density = cloud_density(point, height, true) * fade;
        if (density > 0.002) {
            let extinction = density * settings.shape.w;
            let depth = light_depth(point) * (1.0 + 2.0 * absorption);
            let sun = settings.light_color.rgb * sun_scattering(depth, cosine) * SUN_SCALE;
            let ambient = mix(settings.ambient_bottom.rgb, settings.ambient_top.rgb, clamp(height, 0.0, 1.0));
            let radiance = (sun + ambient) * settings.albedo.rgb * albedo;
            let step_transmittance = exp(-extinction * segment);
            let absorbed = transmittance * (1.0 - step_transmittance);
            light += radiance * absorbed;
            weighted += t * absorbed;
            weight += absorbed;
            transmittance *= step_transmittance;
            if (transmittance < 0.01) {
                break;
            }
        }
    }
    if (weight > 0.00001) {
        result.distance = weighted / weight;
        let fogged = fog_amount(direction, result.distance);
        light = light * (1.0 - fogged) + settings.fog.rgb * (1.0 - transmittance) * fogged;
    }
    result.light = light;
    result.transmittance = transmittance;
    return result;
}

fn full_pixel(low: vec2<f32>) -> vec2<f32> {
    let divisor = settings.march.w;
    return view.viewport.xy + min(floor(low) * divisor + divisor * 0.5, view.viewport.zw - 0.5);
}

@fragment
fn march(in: FullscreenVertexOutput) -> LowOutput {
    let pixel = full_pixel(in.position.xy);
    let scene = scene_distance(pixel, scene_depth(pixel));
    let direction = ray_direction(pixel);
    let jitter = interleaved_noise(floor(in.position.xy), frame.params.x);
    let result = march_clouds(view.world_position, direction, scene, jitter);
    var output: LowOutput;
    output.color = vec4<f32>(result.light, result.transmittance);
    output.info = vec4<f32>(result.distance, scene, 0.0, 0.0);
    return output;
}

@fragment
fn temporal(in: FullscreenVertexOutput) -> LowOutput {
    let texel = vec2<i32>(in.position.xy);
    let limit = vec2<i32>(frame.size.xy) - 1;
    let current = textureLoad(current_color, texel, 0);
    let info = textureLoad(current_info, texel, 0);
    var output: LowOutput;
    output.color = current;
    output.info = info;
    if (frame.params.y < 0.5) {
        return output;
    }
    var low = current;
    var high = current;
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            let neighbour = textureLoad(current_color, clamp(texel + vec2<i32>(x, y), vec2<i32>(0), limit), 0);
            low = min(low, neighbour);
            high = max(high, neighbour);
        }
    }
    let direction = ray_direction(full_pixel(in.position.xy));
    var clip: vec4<f32>;
    if (info.x >= FAR * 0.5) {
        clip = frame.previous_clip_from_world * vec4<f32>(direction, 0.0);
    } else {
        clip = frame.previous_clip_from_world * vec4<f32>(view.world_position + direction * info.x, 1.0);
    }
    if (clip.w <= 0.00001) {
        return output;
    }
    let ndc = clip.xy / clip.w;
    let uv = vec2<f32>(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5);
    if (any(uv < vec2<f32>(0.0)) || any(uv > vec2<f32>(1.0))) {
        return output;
    }
    let history = clamp(textureSampleLevel(history_color, clamp_sampler, uv, 0.0), low, high);
    output.color = mix(history, current, settings.extra.z);
    return output;
}

fn cloud_shadow(point: vec3<f32>, distance: f32) -> f32 {
    let strength = settings.light_color.w * (1.0 - smoothstep(settings.extra.x * 0.7, settings.extra.x, distance));
    let direction = settings.light_direction.xyz;
    if (strength <= 0.0 || direction.y < 0.02) {
        return 1.0;
    }
    let interval = slab(point, direction);
    if (interval.y <= interval.x) {
        return 1.0;
    }
    let span = min(interval.y - interval.x, (settings.shape.y - settings.shape.x) * 3.0);
    let segment = span / f32(SHADOW_SAMPLES);
    var depth = 0.0;
    for (var index = 0; index < SHADOW_SAMPLES; index++) {
        let sample_point = point + direction * (interval.x + segment * (f32(index) + 0.5));
        depth += cloud_density(sample_point, height_fraction(sample_point.y), false) * segment;
    }
    return mix(1.0, exp(-depth * settings.shape.w * 0.6), strength);
}

@fragment
fn composite(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let pixel = in.position.xy;
    let depth = scene_depth(pixel);
    let scene = scene_distance(pixel, depth);
    let local = (pixel - view.viewport.xy) / settings.march.w - 0.5;
    let base = floor(local);
    let blend = local - base;
    let limit = vec2<i32>(frame.size.xy) - 1;
    var total = vec4<f32>(0.0);
    var weight = 0.0;
    var nearest = vec4<f32>(0.0, 0.0, 0.0, 1.0);
    var nearest_gap = FAR * 4.0;
    for (var y = 0; y <= 1; y++) {
        for (var x = 0; x <= 1; x++) {
            let texel = clamp(vec2<i32>(base) + vec2<i32>(x, y), vec2<i32>(0), limit);
            let color = textureLoad(resolved_color, texel, 0);
            let stored = textureLoad(resolved_info, texel, 0).y;
            let bilinear = select(1.0 - blend.x, blend.x, x == 1) * select(1.0 - blend.y, blend.y, y == 1);
            let gap = abs(stored - scene) / max(min(stored, scene), 1.0);
            let tap = bilinear / (0.02 + gap);
            total += color * tap;
            weight += tap;
            if (gap < nearest_gap) {
                nearest_gap = gap;
                nearest = color;
            }
        }
    }
    var cloud = nearest;
    if (weight > 0.0001) {
        cloud = total / weight;
    }
    var shadow = 1.0;
    if (depth > 0.0) {
        let direction = ray_direction(pixel);
        shadow = cloud_shadow(view.world_position + direction * scene, scene);
    }
    return vec4<f32>(max(cloud.rgb, vec3<f32>(0.0)), clamp(cloud.a, 0.0, 1.0) * shadow);
}
