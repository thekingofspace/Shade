struct PostLayer {
    info: vec4<f32>,
    kinds: array<vec4<f32>, 32>,
    a: array<vec4<f32>, 32>,
    b: array<vec4<f32>, 32>,
    c: array<vec4<f32>, 32>,
};

struct PostPass {
    view: PostView,
    info: vec4<f32>,
    layers: array<PostLayer, 8>,
};

@group(0) @binding(4) var<uniform> shade_post: PostPass;
@group(0) @binding(5) var<storage, read> post_tiles: array<u32>;

const KIND_OUTLINE: i32 = 1;
const KIND_CEL: i32 = 2;
const KIND_POSTERIZE: i32 = 3;
const KIND_PIXELATE: i32 = 4;
const KIND_GRADE: i32 = 5;
const KIND_BLUR: i32 = 6;
const BLUR_TAPS: i32 = 32;
const STORED_LIMIT: f32 = 65504.0;
const TILE: i32 = 16;

fn kind_of(layer: u32, slot: i32) -> i32 {
    return i32(round(shade_post.layers[layer].kinds[slot].x));
}

fn edge_ramp(value: f32, threshold: f32) -> f32 {
    return clamp((value - threshold) / max(threshold * 0.5, 0.002), 0.0, 1.0);
}

fn in_front_of(scene: f32, surface: f32) -> bool {
    return scene < surface - (0.25 + surface * 0.01);
}

fn crease(layer: u32, pixel: vec2<i32>, slot: i32, texel: vec4<f32>) -> f32 {
    let settings = shade_post.layers[layer].b[slot];
    let reach = max(i32(round(shade_post.layers[layer].a[slot].w * 0.5)), 1);
    let center = post_distance(pixel);
    let normal = post_decode_normal(texel.ba);
    var edge = 0.0;
    for (var axis = 0; axis < 2; axis++) {
        let offset = select(vec2<i32>(0, reach), vec2<i32>(reach, 0), axis == 0);
        let before = pixel - offset;
        let after = pixel + offset;
        let before_texel = post_mask_texel(before);
        let after_texel = post_mask_texel(after);
        let before_ok = post_raw_slot(before_texel) == slot && post_texel_visible(before, before_texel);
        let after_ok = post_raw_slot(after_texel) == slot && post_texel_visible(after, after_texel);
        if (settings.y < 1.999) {
            if (before_ok) {
                edge = max(edge, edge_ramp(1.0 - dot(normal, post_decode_normal(before_texel.ba)), settings.y));
            }
            if (after_ok) {
                edge = max(edge, edge_ramp(1.0 - dot(normal, post_decode_normal(after_texel.ba)), settings.y));
            }
        }
        if (before_ok && after_ok && settings.x < 0.999) {
            let near = post_distance(before);
            let far = post_distance(after);
            let curvature = abs(1.0 / max(near, 0.0001) + 1.0 / max(far, 0.0001) - 2.0 / max(center, 0.0001)) * center;
            edge = max(edge, edge_ramp(curvature, settings.x));
        }
    }
    return edge;
}

fn outline_inside(layer: u32, pixel: vec2<i32>, slot: i32, texel: vec4<f32>, color: vec3<f32>) -> vec3<f32> {
    return mix(color, shade_post.layers[layer].a[slot].rgb, crease(layer, pixel, slot, texel));
}

fn silhouette_possible(layer: u32, pixel: vec2<i32>, reach: i32, own: i32, visible: bool) -> bool {
    let info = shade_post.layers[layer].info;
    var candidates = u32(info.y) | (u32(info.z) << 16u);
    if (visible) {
        candidates = candidates & ~(1u << u32(own));
    }
    let tiles = (vec2<i32>(textureDimensions(post_mask)) + vec2<i32>(TILE - 1)) / TILE;
    let low = clamp((pixel - vec2<i32>(reach)) / TILE, vec2<i32>(0), tiles - vec2<i32>(1));
    let high = clamp((pixel + vec2<i32>(reach)) / TILE, vec2<i32>(0), tiles - vec2<i32>(1));
    var present = 0u;
    for (var y = low.y; y <= high.y; y++) {
        for (var x = low.x; x <= high.x; x++) {
            present = present | post_tiles[y * tiles.x + x];
        }
    }
    return (present & candidates) != 0u;
}

fn silhouette(layer: u32, pixel: vec2<i32>, own: i32, visible: bool, scene: f32, color: vec3<f32>) -> vec3<f32> {
    let limit = shade_post.layers[layer].info.x;
    let reach = i32(ceil(limit));
    if (!silhouette_possible(layer, pixel, reach, own, visible)) {
        return color;
    }
    var best = 0.0;
    var line = vec3<f32>(0.0);
    for (var y = -reach; y <= reach; y++) {
        for (var x = -reach; x <= reach; x++) {
            let distance = length(vec2<f32>(f32(x), f32(y)));
            if (distance > limit + 0.5 || (x == 0 && y == 0)) {
                continue;
            }
            let other = pixel + vec2<i32>(x, y);
            let texel = post_mask_texel(other);
            let slot = post_raw_slot(texel);
            if (slot <= 0 || slot >= 32 || kind_of(layer, slot) != KIND_OUTLINE) {
                continue;
            }
            if (visible && own == slot) {
                continue;
            }
            let coverage = clamp(shade_post.layers[layer].a[slot].w + 0.5 - distance, 0.0, 1.0) * shade_post.layers[layer].kinds[slot].y;
            if (coverage <= best) {
                continue;
            }
            if (!post_texel_visible(other, texel) || in_front_of(scene, texel.r)) {
                continue;
            }
            best = coverage;
            line = shade_post.layers[layer].a[slot].rgb;
        }
    }
    return mix(color, line, best);
}

fn cel(layer: u32, color: vec3<f32>, slot: i32) -> vec3<f32> {
    let settings = shade_post.layers[layer].a[slot];
    let bands = max(settings.x, 2.0);
    let width = max(settings.y, 0.0001);
    let luminance = post_luminance(color);
    let value = pow(clamp(luminance, 0.0, 1.0), 1.0 / 2.2);
    let scaled = value * bands;
    let band = min(floor(scaled), bands - 1.0);
    let ramp = select(smoothstep(1.0 - width, 1.0, fract(scaled)), 0.0, band >= bands - 1.0);
    let stepped = band + ramp;
    let level = (stepped + 1.0) / bands;
    let ratio = min(pow(level, 2.2) / max(luminance, 0.0001), 8.0);
    let shadow = 1.0 - stepped / (bands - 1.0);
    return color * ratio * mix(vec3<f32>(1.0), shade_post.layers[layer].b[slot].rgb, clamp(shadow, 0.0, 1.0));
}

fn posterize(layer: u32, color: vec3<f32>, slot: i32) -> vec3<f32> {
    let steps = max(shade_post.layers[layer].a[slot].x - 1.0, 1.0);
    let gamma = clamp(post_to_gamma(color), vec3<f32>(0.0), vec3<f32>(1.0));
    return post_to_linear(floor(gamma * steps + vec3<f32>(0.5)) / steps);
}

fn pixelate(layer: u32, pixel: vec2<i32>, slot: i32, color: vec3<f32>) -> vec3<f32> {
    let size = max(shade_post.layers[layer].a[slot].x, 1.0);
    let origin = shade_post.view.viewport.xy;
    let block = floor((vec2<f32>(pixel) - origin) / size) * size + origin;
    let taps = i32(min(size, 4.0));
    let spacing = size / f32(taps);
    var sum = vec3<f32>(0.0);
    var count = 0.0;
    for (var j = 0; j < taps; j++) {
        for (var i = 0; i < taps; i++) {
            let sample = vec2<i32>(floor(block + (vec2<f32>(f32(i), f32(j)) + vec2<f32>(0.5)) * spacing));
            if (post_slot_at(sample) == slot) {
                sum += textureLoad(post_source, post_clamp_pixel(sample), 0).rgb;
                count += 1.0;
            }
        }
    }
    if (count < 0.5) {
        return color;
    }
    return sum / count;
}

fn blur(layer: u32, pixel: vec2<i32>, slot: i32, color: vec3<f32>) -> vec3<f32> {
    let radius = shade_post.layers[layer].a[slot].x;
    let size = vec2<f32>(textureDimensions(post_source));
    let rotation = 6.2831853 * fract(52.9829189 * fract(dot(vec2<f32>(pixel), vec2<f32>(0.06711056, 0.00583715))));
    var sum = color;
    var weight = 1.0;
    for (var tap = 0; tap < BLUR_TAPS; tap++) {
        let fraction = (f32(tap) + 0.5) / f32(BLUR_TAPS);
        let distance = sqrt(fraction) * radius;
        let angle = f32(tap) * 2.39996323 + rotation;
        let offset = vec2<f32>(cos(angle), sin(angle)) * distance;
        let spot = pixel + vec2<i32>(round(offset));
        if (post_slot_at(spot) != slot) {
            continue;
        }
        let tap_weight = exp(-2.0 * fraction);
        let uv = (vec2<f32>(post_clamp_pixel(spot)) + vec2<f32>(0.5) + fract(offset + vec2<f32>(0.5)) - vec2<f32>(0.5)) / size;
        sum += textureSampleLevel(post_source, post_sampler, uv, 0.0).rgb * tap_weight;
        weight += tap_weight;
    }
    return sum / weight;
}

fn hue_rotate(color: vec3<f32>, angle: f32) -> vec3<f32> {
    let axis = vec3<f32>(0.57735027);
    let cosine = cos(angle);
    return color * cosine + cross(axis, color) * sin(angle) + axis * dot(axis, color) * (1.0 - cosine);
}

fn grade(layer: u32, color: vec3<f32>, slot: i32) -> vec3<f32> {
    let a = shade_post.layers[layer].a[slot];
    let b = shade_post.layers[layer].b[slot];
    var result = color * exp2(a.x);
    let warm = vec3<f32>(1.0 + 0.25 * b.x, 1.0, 1.0 - 0.25 * b.x);
    let tint = vec3<f32>(1.0 + 0.1 * b.y, 1.0 - 0.2 * b.y, 1.0 + 0.1 * b.y);
    result = result * warm * tint * (1.0 + a.y);
    var gamma = post_to_gamma(result);
    gamma = (gamma - vec3<f32>(0.5)) * (1.0 + a.z) + vec3<f32>(0.5);
    result = post_to_linear(gamma);
    let luminance = post_luminance(result);
    result = mix(vec3<f32>(luminance), result, 1.0 + a.w);
    result = hue_rotate(result, b.z);
    return max(result * shade_post.layers[layer].c[slot].rgb, vec3<f32>(0.0));
}

fn stored(color: vec3<f32>) -> vec3<f32> {
    let limited = clamp(color, vec3<f32>(-STORED_LIMIT), vec3<f32>(STORED_LIMIT));
    let truncated = bitcast<vec3<f32>>(bitcast<vec3<u32>>(limited) & vec3<u32>(0xFFFFE000u));
    let tiny = trunc(limited * 16777216.0) / 16777216.0;
    return select(truncated, tiny, abs(limited) < vec3<f32>(0.00006103515625));
}

@fragment
fn fragment(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let pixel = vec2<i32>(floor(in.position.xy));
    let source = textureLoad(post_source, pixel, 0);
    var color = source.rgb;
    let texel = post_mask_texel(pixel);
    let own = post_raw_slot(texel);
    let scene = post_distance(pixel);
    let visible = own > 0 && own < 32 && texel.r <= scene * 1.003 + 0.03;
    let count = u32(shade_post.info.x);
    for (var layer = 0u; layer < count; layer++) {
        if (layer > 0u) {
            color = stored(color);
        }
        if (visible) {
            let kind = kind_of(layer, own);
            var result = color;
            switch kind {
                case 1: {
                    result = outline_inside(layer, pixel, own, texel, color);
                }
                case 2: {
                    result = cel(layer, color, own);
                }
                case 3: {
                    result = posterize(layer, color, own);
                }
                case 4: {
                    result = pixelate(layer, pixel, own, color);
                }
                case 5: {
                    result = grade(layer, color, own);
                }
                case 6: {
                    result = blur(layer, pixel, own, color);
                }
                default: {}
            }
            color = mix(color, result, clamp(shade_post.layers[layer].kinds[own].y, 0.0, 1.0));
        }
        if (shade_post.layers[layer].info.x > 0.0) {
            color = silhouette(layer, pixel, own, visible, scene, color);
        }
    }
    return vec4<f32>(color, source.a);
}
