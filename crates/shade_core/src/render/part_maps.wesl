
@if(SHADE_PART_DATA)
struct ShadePartData {
    color: vec4<f32>,
    data: vec4<f32>,
};

@if(SHADE_PART_DATA)
@group(constants::MATERIAL_BIND_GROUP) @binding(102) var<storage, read> shade_part_data: array<ShadePartData>;

fn shade_part_tag(tag: u32) -> u32 {
    var classic = tag;
@if(SHADE_PART_DATA) {
    classic = 0u;
    if (tag < arrayLength(&shade_part_data)) {
        let data = shade_part_data[tag].data;
        classic = u32(data.x) | (u32(data.y) << 16u);
    }
}
    return classic;
}

@if(SHADE_PART_DATA)
fn shade_part_entry(tag: u32) -> ShadePartData {
    var entry: ShadePartData;
    entry.color = vec4<f32>(1.0);
    entry.data = vec4<f32>(0.0);
    if (tag < arrayLength(&shade_part_data)) {
        entry = shade_part_data[tag];
    }
    return entry;
}

fn shade_part_alpha(tag: u32) -> f32 {
    var alpha = 1.0;
@if(SHADE_PART_DATA)
    alpha = shade_part_entry(tag).color.a;
    return alpha;
}

struct ShadePlace {
    offset: vec2<f32>,
    quarter: u32,
    enabled: bool,
};

fn shade_place_decode(tag: u32) -> ShadePlace {
    var place: ShadePlace;
    place.offset = vec2<f32>(0.0);
    place.quarter = 0u;
    place.enabled = (tag & 0x80000000u) == 0u && (tag & 0x3FFF0000u) != 0u;
    if (place.enabled) {
        place.offset = vec2<f32>(f32((tag >> 16u) & 63u), f32((tag >> 22u) & 63u)) / 64.0;
        place.quarter = (tag >> 28u) & 3u;
    }
    return place;
}

fn shade_place_rotate(value: vec2<f32>, quarter: u32) -> vec2<f32> {
    if (quarter == 1u) {
        return vec2<f32>(value.y, -value.x);
    }
    if (quarter == 2u) {
        return -value;
    }
    if (quarter == 3u) {
        return vec2<f32>(-value.y, value.x);
    }
    return value;
}

fn shade_place_unrotate(value: vec2<f32>, quarter: u32) -> vec2<f32> {
    return shade_place_rotate(value, (4u - quarter) & 3u);
}

fn shade_place_scale(uv_transform: mat3x3<f32>) -> vec2<f32> {
    return max(abs(vec2<f32>(uv_transform[0][0], uv_transform[1][1])), vec2<f32>(0.0001));
}

fn shade_place_uv(uv: vec2<f32>, place: ShadePlace, scale: vec2<f32>) -> vec2<f32> {
    return shade_place_rotate(uv, place.quarter) + place.offset / scale;
}

fn shade_place_tangent(normal: vec3<f32>, tangent: vec4<f32>, quarter: u32) -> vec4<f32> {
    let bitangent = tangent.w * cross(normal, tangent.xyz);
    if (quarter == 1u) {
        return vec4<f32>(bitangent, tangent.w);
    }
    if (quarter == 2u) {
        return vec4<f32>(-tangent.xyz, tangent.w);
    }
    if (quarter == 3u) {
        return vec4<f32>(-bitangent, tangent.w);
    }
    return tangent;
}

fn shade_normal_decode(raw: vec3<f32>, flags: u32) -> vec3<f32> {
    var normal = raw * 2.0 - 1.0;
    if ((flags & pbr_types::STANDARD_MATERIAL_FLAGS_TWO_COMPONENT_NORMAL_MAP) != 0u) {
        normal = vec3<f32>(raw.rg * 2.0 - 1.0, 0.0);
        normal.z = sqrt(max(1.0 - normal.x * normal.x - normal.y * normal.y, 0.0));
    }
    if ((flags & pbr_types::STANDARD_MATERIAL_FLAGS_FLIP_NORMAL_MAP_Y) != 0u) {
        normal.y = -normal.y;
    }
    return normal;
}

@if(SHADE_TRIPLANAR)
fn shade_triplanar_project(axis: u32, p: vec3<f32>, signs: vec3<f32>) -> vec2<f32> {
    if (axis == 0u) {
        return vec2<f32>(-signs.x * p.z, -p.y);
    }
    if (axis == 1u) {
        return vec2<f32>(p.x, signs.y * p.z);
    }
    return vec2<f32>(signs.z * p.x, -p.y);
}

@if(SHADE_ORGANIC)
const SHADE_HEX_GRID: f32 = 3.4641016;

@if(SHADE_ORGANIC)
const SHADE_HEX_SHARPNESS: f32 = 7.0;

@if(SHADE_ORGANIC)
const SHADE_HEX_CONTRAST: f32 = 0.6;

@if(SHADE_ORGANIC)
struct ShadeHexTile {
    uv: vec2<f32>,
    dx: vec2<f32>,
    dy: vec2<f32>,
    rotation: mat2x2<f32>,
};

@if(SHADE_ORGANIC)
struct ShadeHex {
    a: ShadeHexTile,
    b: ShadeHexTile,
    c: ShadeHexTile,
    weights: vec3<f32>,
};

@if(SHADE_ORGANIC)
struct ShadeTaps {
    a: vec4<f32>,
    b: vec4<f32>,
    c: vec4<f32>,
};

@if(SHADE_ORGANIC)
fn shade_hex_random(corner_id: vec2<i32>) -> u32 {
    var hash = bitcast<u32>(corner_id.x) * 0x8da6b343u + bitcast<u32>(corner_id.y) * 0xd8163841u + 0x9e3779b9u;
    hash = (hash ^ (hash >> 16u)) * 0x7feb352du;
    hash = (hash ^ (hash >> 15u)) * 0x846ca68bu;
    return hash ^ (hash >> 16u);
}

@if(SHADE_ORGANIC)
fn shade_hex_tile(st: vec2<f32>, dx: vec2<f32>, dy: vec2<f32>, corner_id: vec2<i32>) -> ShadeHexTile {
    let random = shade_hex_random(corner_id);
    let angle = f32(random >> 20u) * (6.2831853 / 4096.0);
    let cosine = cos(angle);
    let sine = sin(angle);
    let rotation = mat2x2<f32>(cosine, sine, -sine, cosine);
    let corner = vec2<f32>(corner_id);
    let center = vec2<f32>(corner.x + 0.5 * corner.y, 0.8660254 * corner.y) / SHADE_HEX_GRID;
    let shift = vec2<f32>(f32(random & 1023u), f32((random >> 10u) & 1023u)) / 1024.0;
    var tile: ShadeHexTile;
    tile.uv = rotation * (st - center) + center + shift;
    tile.dx = rotation * dx;
    tile.dy = rotation * dy;
    tile.rotation = rotation;
    return tile;
}

@if(SHADE_ORGANIC)
fn shade_hex_new(st: vec2<f32>, dx: vec2<f32>, dy: vec2<f32>) -> ShadeHex {
    let scaled = st * SHADE_HEX_GRID;
    let skewed = vec2<f32>(scaled.x - 0.57735027 * scaled.y, 1.15470054 * scaled.y);
    let cell = floor(skewed);
    let base = vec2<i32>(cell);
    let local = skewed - cell;
    let rest = 1.0 - local.x - local.y;
    let upper = select(0.0, 1.0, rest <= 0.0);
    let direction = 2.0 * upper - 1.0;
    let barycentric = vec3<f32>(-rest * direction, upper - local.y * direction, upper - local.x * direction);
    let flip = i32(upper);
    var hex: ShadeHex;
    hex.a = shade_hex_tile(st, dx, dy, base + vec2<i32>(flip, flip));
    hex.b = shade_hex_tile(st, dx, dy, base + vec2<i32>(flip, 1 - flip));
    hex.c = shade_hex_tile(st, dx, dy, base + vec2<i32>(1 - flip, flip));
    let shaped = pow(max(barycentric, vec3<f32>(0.0)), vec3<f32>(SHADE_HEX_SHARPNESS));
    hex.weights = shaped / max(shaped.x + shaped.y + shaped.z, 0.000001);
    return hex;
}

@if(SHADE_ORGANIC)
fn shade_hex_taps(texture: texture_2d<f32>, sampler_: sampler, hex: ShadeHex) -> ShadeTaps {
    var taps: ShadeTaps;
    taps.a = textureSampleGrad(texture, sampler_, hex.a.uv, hex.a.dx, hex.a.dy);
    taps.b = textureSampleGrad(texture, sampler_, hex.b.uv, hex.b.dx, hex.b.dy);
    taps.c = textureSampleGrad(texture, sampler_, hex.c.uv, hex.c.dx, hex.c.dy);
    return taps;
}

@if(SHADE_ORGANIC)
fn shade_hex_contrast(hex: ShadeHex, taps: ShadeTaps) -> vec3<f32> {
    let luma = vec3<f32>(0.299, 0.587, 0.114);
    let brightness = vec3<f32>(dot(taps.a.rgb, luma), dot(taps.b.rgb, luma), dot(taps.c.rgb, luma));
    let weights = mix(vec3<f32>(1.0), brightness, SHADE_HEX_CONTRAST) * hex.weights;
    return weights / max(weights.x + weights.y + weights.z, 0.000001);
}

@if(SHADE_ORGANIC)
fn shade_hex_mix(taps: ShadeTaps, weights: vec3<f32>) -> vec4<f32> {
    return taps.a * weights.x + taps.b * weights.y + taps.c * weights.z;
}

@if(SHADE_ORGANIC)
fn shade_hex_sample(texture: texture_2d<f32>, sampler_: sampler, hex: ShadeHex) -> vec4<f32> {
    return shade_hex_mix(shade_hex_taps(texture, sampler_, hex), hex.weights);
}

@if(SHADE_ORGANIC)
fn shade_hex_slope(texture: texture_2d<f32>, sampler_: sampler, tile: ShadeHexTile, flags: u32) -> vec2<f32> {
    let normal = shade_normal_decode(textureSampleGrad(texture, sampler_, tile.uv, tile.dx, tile.dy).rgb, flags);
    return transpose(tile.rotation) * (normal.xy / max(normal.z, 0.0078125));
}

@if(SHADE_ORGANIC)
fn shade_hex_normal(texture: texture_2d<f32>, sampler_: sampler, hex: ShadeHex, flags: u32) -> vec3<f32> {
    let slope = shade_hex_slope(texture, sampler_, hex.a, flags) * hex.weights.x
        + shade_hex_slope(texture, sampler_, hex.b, flags) * hex.weights.y
        + shade_hex_slope(texture, sampler_, hex.c, flags) * hex.weights.z;
    return normalize(vec3<f32>(slope, 1.0));
}
