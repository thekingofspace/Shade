import bevy_pbr::render::mesh_view_bindings::view;

struct LensFlares {
    sources: array<vec4<f32>, 8>,
    colors: array<vec4<f32>, 8>,
    params: array<vec4<f32>, 8>,
    camera: vec4<f32>,
    screen: vec4<f32>,
};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> flares: LensFlares;

struct FlareVertex {
    @location(0) position: vec3<f32>,
};

struct FlareOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) local: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) kind: vec4<f32>,
};

const SPRITES: u32 = 10u;

fn ghost_offset(index: u32) -> f32 {
    var offsets = array<f32, 8>(0.62, 0.3, -0.18, -0.42, -0.7, -1.02, -1.38, 1.3);
    return offsets[index];
}

fn ghost_size(index: u32) -> f32 {
    var sizes = array<f32, 8>(0.05, 0.028, 0.085, 0.045, 0.13, 0.07, 0.2, 0.035);
    return sizes[index];
}

fn ghost_tint(index: u32) -> vec3<f32> {
    var tints = array<vec3<f32>, 8>(
        vec3<f32>(1.0, 0.85, 0.5),
        vec3<f32>(0.5, 1.0, 0.7),
        vec3<f32>(0.55, 0.7, 1.0),
        vec3<f32>(1.0, 0.55, 0.85),
        vec3<f32>(0.6, 0.9, 1.0),
        vec3<f32>(1.0, 0.7, 0.45),
        vec3<f32>(0.75, 0.6, 1.0),
        vec3<f32>(0.9, 1.0, 0.6),
    );
    return tints[index];
}

fn hidden() -> FlareOutput {
    var out: FlareOutput;
    out.position = vec4<f32>(2.0, 2.0, 0.0, 1.0);
    out.local = vec2<f32>(0.0);
    out.color = vec4<f32>(0.0);
    out.kind = vec4<f32>(0.0);
    return out;
}

@vertex
fn vertex(vertex: FlareVertex) -> FlareOutput {
    let index = u32(vertex.position.z + 0.5);
    let source = index / SPRITES;
    let sprite = index % SPRITES;
    if (source >= u32(flares.camera.w + 0.5)) {
        return hidden();
    }
    if (distance(view.world_position, flares.camera.xyz) > 0.05) {
        return hidden();
    }
    let data = flares.sources[source];
    if (data.z <= 0.0005) {
        return hidden();
    }
    let color = flares.colors[source];
    let style = u32(color.w + 0.5);
    let ghosts = u32(flares.params[source].x + 0.5);
    let aspect = max(flares.screen.x, 0.01);
    let size = data.w;
    var center = data.xy;
    var extent = vec2<f32>(0.3 * size);
    var kind = 0.0;
    var tint = vec3<f32>(1.0);
    var strength = 1.0;
    if (sprite == 1u) {
        if (style == 2u) {
            extent = vec2<f32>(1.4 * size, 0.035 * size);
            kind = 1.0;
            tint = vec3<f32>(0.55, 0.75, 1.0);
            strength = 0.8;
        } else {
            extent = vec2<f32>(0.55 * size);
            kind = 2.0;
            strength = 0.35;
        }
    } else if (sprite >= 2u) {
        let ghost = sprite - 2u;
        if (style == 0u || ghost >= ghosts) {
            return hidden();
        }
        center = data.xy * ghost_offset(ghost);
        extent = vec2<f32>(ghost_size(ghost) * size);
        kind = 3.0 + f32(ghost % 2u);
        tint = ghost_tint(ghost);
        strength = 0.22;
    }
    var out: FlareOutput;
    out.position = vec4<f32>(center + vertex.position.xy * vec2<f32>(extent.x / aspect, extent.y), 0.0, 1.0);
    out.local = vertex.position.xy;
    out.color = vec4<f32>(color.rgb * tint * strength * data.z, 0.0);
    out.kind = vec4<f32>(kind, 0.0, 0.0, 0.0);
    return out;
}

@fragment
fn fragment(in: FlareOutput) -> @location(0) vec4<f32> {
    let radius = length(in.local);
    let kind = u32(in.kind.x + 0.5);
    var shape = 0.0;
    if (kind == 0u) {
        shape = exp(-radius * radius * 5.0) * (1.0 - smoothstep(0.75, 1.0, radius)) + exp(-radius * radius * 60.0) * 2.0;
    } else if (kind == 1u) {
        let across = abs(in.local.y);
        let along = abs(in.local.x);
        shape = exp(-across * across * 6.0) * pow(max(1.0 - along, 0.0), 2.0);
    } else if (kind == 2u) {
        let angle = atan2(in.local.y, in.local.x);
        let rays = pow(abs(cos(angle * 3.0)), 24.0) + pow(abs(cos(angle * 3.0 + 0.5236)), 40.0) * 0.6;
        shape = rays * pow(max(1.0 - radius, 0.0), 3.0);
    } else if (kind == 3u) {
        shape = (1.0 - smoothstep(0.7, 1.0, radius)) * (0.35 + 0.65 * radius * radius);
    } else {
        let ring = 1.0 - smoothstep(0.0, 0.18, abs(radius - 0.82));
        shape = ring + (1.0 - smoothstep(0.6, 1.0, radius)) * 0.15;
    }
    return vec4<f32>(in.color.rgb * max(shape, 0.0), 0.0);
}
