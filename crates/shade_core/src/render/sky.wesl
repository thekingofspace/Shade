import bevy_pbr::render::{
    forward_io::{Vertex, VertexOutput, decompress_vertex},
    mesh_functions,
    mesh_view_bindings::view,
    view_transformations::position_world_to_clip,
};

struct SkyUniform {
    sun_direction: vec4<f32>,
    moon_direction: vec4<f32>,
    sun_color: vec4<f32>,
    moon_color: vec4<f32>,
    zenith_color: vec4<f32>,
    horizon_color: vec4<f32>,
    haze_color: vec4<f32>,
    cloud_motion: vec4<f32>,
    haze: vec4<f32>,
    decay_color: vec4<f32>,
    stars: vec4<f32>,
    star_axis: vec4<f32>,
    rays: vec4<f32>,
    textures: vec4<f32>,
    image: vec4<f32>,
    image_tint: vec4<f32>,
    image_rotation: vec4<f32>,
    clouds: array<CloudLayer, 4>,
};

struct CloudLayer {
    color: vec4<f32>,
    shape: vec4<f32>,
    motion: vec4<f32>,
};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> sky: SkyUniform;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var sun_texture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var sun_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var moon_texture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(4) var moon_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(5) var star_texture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(6) var star_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(7) var image_texture: texture_cube<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(8) var image_sampler: sampler;

struct SkyOutput {
    @location(0) color: vec4<f32>,
    @if(SKY_DEPTH)
    @builtin(frag_depth) depth: f32,
};

@vertex
fn vertex(vertex_in: Vertex) -> VertexOutput {
    var out: VertexOutput;
    let vertex = decompress_vertex(vertex_in, vertex_in.instance_index);
    let world_from_local = mesh_functions::get_world_from_local(vertex_in.instance_index);
    out.world_position = mesh_functions::mesh_position_local_to_world(world_from_local, vec4<f32>(vertex.position, 1.0));
    out.position = position_world_to_clip(out.world_position.xyz);
    @if(!SKY_DEPTH)
    out.position.z = 0.0;
    @if(VERTEX_OUTPUT_INSTANCE_INDEX)
    out.instance_index = vertex_in.instance_index;
    return out;
}

fn hash_cell(p: vec3<f32>) -> vec4<f32> {
    var q = fract(p * vec3<f32>(0.1031, 0.1030, 0.0973));
    q += dot(q, q.yzx + 33.33);
    let a = fract((q.xxy + q.yzz) * q.zyx);
    return vec4<f32>(a, fract(a.x * 7.13 + a.y * 3.71 + a.z * 1.37));
}

fn hash_point(p: vec2<f32>) -> f32 {
    var q = fract(vec3<f32>(p.x, p.y, p.x) * 0.1031);
    q += dot(q, q.yzx + 33.33);
    return fract((q.x + q.y) * q.z);
}

fn value_noise(p: vec2<f32>) -> f32 {
    let cell = floor(p);
    let local = fract(p);
    let blend = local * local * (3.0 - 2.0 * local);
    let a = hash_point(cell);
    let b = hash_point(cell + vec2<f32>(1.0, 0.0));
    let c = hash_point(cell + vec2<f32>(0.0, 1.0));
    let d = hash_point(cell + vec2<f32>(1.0, 1.0));
    return mix(mix(a, b, blend.x), mix(c, d, blend.x), blend.y);
}

fn fbm(p: vec2<f32>) -> f32 {
    var total = 0.0;
    var amplitude = 0.5;
    var point = p;
    for (var octave = 0; octave < 5; octave++) {
        total += amplitude * value_noise(point);
        point = point * 2.03 + vec2<f32>(17.1, 9.2);
        amplitude *= 0.5;
    }
    return total;
}

fn disk_coordinates(direction: vec3<f32>, axis: vec3<f32>, radius: f32) -> vec3<f32> {
    let reference = select(vec3<f32>(0.0, 1.0, 0.0), vec3<f32>(1.0, 0.0, 0.0), abs(axis.y) > 0.99);
    let right = normalize(cross(reference, axis));
    let up = cross(axis, right);
    let facing = dot(direction, axis);
    let scale = tan(clamp(radius, 0.0001, 1.5));
    let local = vec2<f32>(dot(direction, right), dot(direction, up)) / max(facing, 0.0001) / scale;
    return vec3<f32>(local, facing);
}

fn rotate(direction: vec3<f32>, axis: vec3<f32>, angle: f32) -> vec3<f32> {
    let c = cos(angle);
    let s = sin(angle);
    return direction * c + cross(axis, direction) * s + axis * dot(axis, direction) * (1.0 - c);
}

fn quat_rotate(q: vec4<f32>, v: vec3<f32>) -> vec3<f32> {
    let t = 2.0 * cross(q.xyz, v);
    return v + q.w * t + cross(q.xyz, t);
}

fn sky_image(direction: vec3<f32>) -> vec3<f32> {
    let turned = quat_rotate(sky.image_rotation, direction);
    let texel = textureSampleLevel(image_texture, image_sampler, vec3<f32>(turned.x, turned.y, -turned.z), 0.0).rgb;
    return texel * sky.image_tint.rgb * sky.image.y;
}

fn cloud_layer(layer: CloudLayer, direction: vec3<f32>, height: f32, sun_dot: f32) -> vec4<f32> {
    let along = vec2<f32>(cos(layer.motion.w), sin(layer.motion.w));
    var planar = direction.xz / (height + 0.12) * 0.55 * layer.shape.w / max(layer.shape.z, 0.05);
    if (layer.motion.z > 1.0) {
        let across = vec2<f32>(-along.y, along.x);
        planar = along * (dot(planar, along) / layer.motion.z) + across * dot(planar, across);
    }
    let projected = planar + layer.motion.xy;
    let base = fbm(projected);
    let detail = fbm(projected * 3.1 + vec2<f32>(4.2, 1.7));
    let shape = base * 0.78 + detail * 0.22;
    let threshold = mix(0.72, 0.18, layer.shape.x);
    let coverage = smoothstep(threshold, threshold + 0.2, shape);
    let alpha = coverage * layer.shape.y * smoothstep(0.0, 0.14, height);
    let thickness = smoothstep(threshold, threshold + 0.45, shape);
    let shade = mix(1.0, 0.58, thickness) * (0.85 + 0.3 * detail);
    let lining = sky.sun_color.rgb * sky.sun_color.a * pow(sun_dot, 5.0) * (1.0 - thickness) * 0.9;
    return vec4<f32>(layer.color.rgb * shade + lining, alpha);
}

@fragment
fn fragment(in: VertexOutput) -> SkyOutput {
    let direction = normalize(in.world_position.xyz - view.world_position);
    let height = direction.y;
    let elevation = max(height, 0.0);
    let sun = normalize(sky.sun_direction.xyz);
    let moon = normalize(sky.moon_direction.xyz);
    let sun_dot = max(dot(direction, sun), 0.0);
    let offset = max(sky.haze.z, 0.02);

    var color = mix(sky.horizon_color.rgb, sky.zenith_color.rgb, pow(elevation, 0.45));
    let band = 1.0 - smoothstep(0.0, 0.4, abs(height));
    color = mix(color, sky.decay_color.rgb, clamp(sky.decay_color.a * band * pow(sun_dot, 2.5), 0.0, 1.0));
    if (height < 0.0) {
        color = mix(sky.horizon_color.rgb, sky.haze_color.rgb, smoothstep(0.0, 0.12, -height));
    }
    if (sky.image.x > 0.5) {
        color = sky_image(direction);
    }

    var moon_alpha = 0.0;
    let moon_coordinates = disk_coordinates(direction, moon, sky.moon_direction.w);
    let moon_distance = length(moon_coordinates.xy);
    let moon_visible = smoothstep(-0.03, 0.03, height) * sky.moon_color.a;
    if (moon_coordinates.z > 0.0 && moon_distance < 1.0 && moon_visible > 0.0) {
        let normal = vec3<f32>(moon_coordinates.x, moon_coordinates.y, sqrt(max(1.0 - moon_distance * moon_distance, 0.0)));
        let phase = sky.rays.w * 6.2831853;
        let light = vec3<f32>(sin(phase), 0.0, -cos(phase));
        let lit = smoothstep(-0.05, 0.12, dot(normal, light));
        var albedo = vec3<f32>(0.82 + 0.18 * value_noise(moon_coordinates.xy * 5.0 + vec2<f32>(3.0, 1.0)));
        moon_alpha = 1.0 - smoothstep(0.9, 1.0, moon_distance);
        if (sky.textures.y > 0.5) {
            let texel = textureSampleLevel(moon_texture, moon_sampler, vec2<f32>(moon_coordinates.x * 0.5 + 0.5, 0.5 - moon_coordinates.y * 0.5), 0.0);
            albedo = texel.rgb;
            moon_alpha *= texel.a;
        }
        let surface = sky.moon_color.rgb * albedo * (0.04 + lit * 2.5);
        moon_alpha *= moon_visible;
        color = mix(color, surface, moon_alpha * max(lit, 0.35));
    }
    color += sky.moon_color.rgb * sky.moon_color.a * 0.08 * pow(max(dot(direction, moon), 0.0), 48.0) * moon_visible;

    let night = sky.stars.z;
    if (night > 0.001 && height > -0.05) {
        let rotated = rotate(direction, normalize(sky.star_axis.xyz), sky.star_axis.w);
        var star_light = vec3<f32>(0.0);
        if (sky.textures.z > 0.5) {
            let longitude = atan2(rotated.z, rotated.x) / 6.2831853 + 0.5;
            let latitude = acos(clamp(rotated.y, -1.0, 1.0)) / 3.1415927;
            star_light = textureSampleLevel(star_texture, star_sampler, vec2<f32>(longitude, latitude), 0.0).rgb;
        } else {
            let point = rotated * 140.0;
            let cell = floor(point);
            let random = hash_cell(cell);
            if (random.w < sky.stars.x) {
                let center = cell + 0.2 + random.xyz * 0.6;
                let distance_to_star = length(point - center);
                let twinkle = 0.7 + 0.3 * sin(sky.cloud_motion.w * (1.5 + random.x * 4.0) + random.y * 40.0);
                let intensity = (1.0 - smoothstep(0.0, 0.1 + random.z * 0.08, distance_to_star)) * (0.35 + random.x * 1.4) * twinkle;
                star_light = intensity * mix(vec3<f32>(0.72, 0.82, 1.0), vec3<f32>(1.0, 0.88, 0.72), random.y);
            }
        }
        color += star_light * night * sky.stars.y * smoothstep(-0.02, 0.2, height) * (1.0 - moon_alpha) * (1.0 - sky.stars.w);
    }

    let physical = sky.haze.w > 0.5 && sky.haze.w < 1.5;
    let fog_mode = sky.haze.w > 1.5;
    let sun_visible = smoothstep(-0.03, 0.02, height) * sky.sun_color.a;
    let glare = sky.haze.y;
    if (!physical) {
        color += sky.sun_color.rgb * sky.sun_color.a * (0.06 * pow(sun_dot, 6.0) + 0.12 * (0.2 + glare) * pow(sun_dot, 48.0 / (1.0 + glare)));
    }
    let sun_coordinates = disk_coordinates(direction, sun, sky.sun_direction.w);
    let sun_distance = length(sun_coordinates.xy);
    var sun_light = vec3<f32>(0.0);
    if (!physical && sun_coordinates.z > 0.0 && sun_distance < 1.2 && sun_visible > 0.0) {
        var disk = 1.0 - smoothstep(0.82, 1.0, sun_distance);
        var tint = vec3<f32>(1.0);
        if (sky.textures.x > 0.5) {
            disk = 0.0;
            if (sun_distance < 1.0) {
                let texel = textureSampleLevel(sun_texture, sun_sampler, vec2<f32>(sun_coordinates.x * 0.5 + 0.5, 0.5 - sun_coordinates.y * 0.5), 0.0);
                disk = texel.a;
                tint = texel.rgb;
            }
        }
        sun_light = sky.sun_color.rgb * tint * disk * 30.0 * sun_visible;
    }
    color += sun_light * (1.0 - moon_alpha);

    var cloud_clear = 1.0;
    if (height > 0.0) {
        let layers = u32(sky.cloud_motion.x + 0.5);
        for (var index = 0u; index < min(layers, 4u); index++) {
            let cloud = cloud_layer(sky.clouds[index], direction, height, sun_dot);
            color = mix(color, cloud.rgb, cloud.a);
            cloud_clear *= 1.0 - cloud.a;
        }
    }
    let cloud_alpha = 1.0 - cloud_clear;

    if (sky.rays.z > 0.5 && sun_visible > 0.0) {
        let angle = atan2(sun_coordinates.y, sun_coordinates.x);
        let wave = sin(angle * 13.0) * 0.5 + sin(angle * 29.0 + 1.3) * 0.3 + sin(angle * 7.0 + 2.1) * 0.2;
        let streak = pow(clamp(wave * 0.5 + 0.5, 0.0, 1.0), 3.0);
        let angular = acos(clamp(dot(direction, sun), -1.0, 1.0));
        let falloff = exp(-angular / (0.04 + sky.rays.y * 0.45));
        let through_clouds = 1.0 - cloud_alpha * 0.5;
        color += sky.sun_color.rgb * sky.rays.x * streak * falloff * sun_visible * through_clouds * 1.6;
    }

    let reach = offset * (1.0 + sky.haze.x * 0.12);
    let haze = clamp(sky.haze.x * 0.12, 0.0, 0.97) * (1.0 - smoothstep(0.0, reach, max(height, 0.0)));
    let below = select(haze, clamp(haze * 1.2 + 0.2, 0.0, 1.0), height < 0.0);
    color = mix(color, sky.haze_color.rgb, below * (1.0 - sky.image.z));

    let cover = select(sky.stars.w * mix(1.0, 0.75, elevation), clamp(sky.stars.w * 1.6, 0.0, 1.0), fog_mode);
    color = mix(color, sky.haze_color.rgb, cover);

    var output: SkyOutput;
    output.color = vec4<f32>(max(color, vec3<f32>(0.0)), 1.0);
    @if(SKY_DEPTH)
    output.depth = select(select(0.0, sky.cloud_motion.z, physical && height < 0.0), sky.cloud_motion.z, fog_mode);
    return output;
}
