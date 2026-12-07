use std::collections::{HashMap, HashSet};

use bevy::light::{PointLight, RectLight, SpotLight, VolumetricLight};
use bevy::prelude::*;

use super::ActiveGame;
use super::environment::Environment;
use crate::datatypes::{CFrame, Vector3};
use crate::enums::NormalId;
use crate::instance::lighting::{LightManagerState, LightState};
use crate::instance::{BasePart, ClassHandle, Instance, Light};

pub const LUMENS_PER_BRIGHTNESS: f32 = 1_500_000.0;
const MAX_SPOT_ANGLE: f32 = std::f32::consts::FRAC_PI_2 - 0.01;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum LightKind {
    Point,
    Spot,
    Rect,
}

#[derive(Component)]
pub struct PartLightVisual;

struct Spawned {
    entity: Entity,
    kind: LightKind,
}

#[derive(Resource, Default)]
pub struct LightRenderer {
    lights: HashMap<usize, Spawned>,
}

impl LightRenderer {
    pub fn entity(&self, light: &Instance) -> Option<Entity> {
        self.lights.get(&light.ptr_id()).map(|spawned| spawned.entity)
    }
}

struct Resolved {
    kind: LightKind,
    transform: Transform,
    color: Color,
    intensity: f32,
    range: f32,
    radius: f32,
    shadows: bool,
    near: f32,
    angle: f32,
    width: f32,
    height: f32,
    volumetric: bool,
}

fn face_frame(part: &CFrame, size: Vector3, face: NormalId) -> (Vec3, Vec3, f32, (f32, f32)) {
    let local = face.local_direction();
    let rotation = Quat::from_mat3(&part.rotation).normalize();
    let direction = rotation * local.to_vec3();
    let half = size.to_vec3() * 0.5;
    let extent = (local.to_vec3() * half).abs().max_element();
    let dimensions = match face {
        NormalId::Front | NormalId::Back => (size.x, size.y),
        NormalId::Top | NormalId::Bottom => (size.x, size.z),
        NormalId::Left | NormalId::Right => (size.z, size.y),
    };
    (direction, part.position + direction * (extent + 0.01), extent, dimensions)
}

fn oriented(position: Vec3, direction: Vec3) -> Transform {
    let up = if direction.y.abs() > 0.99 { Vec3::Z } else { Vec3::Y };
    Transform::from_translation(position).looking_to(direction, up)
}

fn resolve(light: &Light, part: &BasePart, manager: &LightManagerState) -> Option<Resolved> {
    let state: LightState = light.read(Clone::clone);
    if !state.enabled || !manager.enabled {
        return None;
    }
    let (cframe, size) = part.read(|part| (part.cframe, part.size));
    let color = state.color.to_bevy();
    let intensity = state.brightness * manager.brightness * LUMENS_PER_BRIGHTNESS;
    let range = (state.range * manager.range_scale).max(0.01);
    let shadows = state.cast_shadow && manager.shadows_enabled;
    let angle = (state.angle.to_radians() * 0.5).clamp(0.01, MAX_SPOT_ANGLE);
    let center = cframe.position;
    let base = Resolved {
        kind: LightKind::Point,
        transform: Transform::from_translation(center),
        color,
        intensity,
        range,
        radius: 0.0,
        shadows,
        near: 0.1,
        angle,
        width: 1.0,
        height: 1.0,
        volumetric: super::fog_volumes::light_volumetric(state.volumetric, manager),
    };
    Some(match light.class_name() {
        "SpotLight" => {
            let (direction, _, _, _) = face_frame(&cframe, size, state.face);
            Resolved { kind: LightKind::Spot, transform: oriented(center, direction), ..base }
        }
        "SurfaceLight" => {
            let (direction, position, _, (width, height)) = face_frame(&cframe, size, state.face);
            let radius = width.min(height) * 0.5;
            if shadows {
                Resolved { kind: LightKind::Spot, transform: oriented(position, direction), radius, ..base }
            } else {
                Resolved { kind: LightKind::Rect, transform: oriented(position, direction), width, height, ..base }
            }
        }
        "PartLight" => {
            let half = size.to_vec3() * 0.5;
            Resolved { radius: half.min_element() * 0.9, near: half.max_element().max(0.1), ..base }
        }
        _ => base,
    })
}

fn spawn(commands: &mut Commands, resolved: &Resolved) -> Entity {
    let mut entity = commands.spawn((PartLightVisual, resolved.transform, Visibility::default()));
    match resolved.kind {
        LightKind::Point => entity.insert(PointLight::default()),
        LightKind::Spot => entity.insert(SpotLight::default()),
        LightKind::Rect => entity.insert(RectLight::default()),
    };
    if resolved.volumetric {
        entity.insert(VolumetricLight);
    }
    entity.id()
}

fn collect(game: &Instance) -> Vec<(Light, BasePart)> {
    let Some(workspace) = game.find_first_child_of_class("Workspace") else {
        return Vec::new();
    };
    workspace
        .cached_class_matching("lights", &["Light"], |instance| Light::cast(instance).is_some())
        .iter()
        .filter_map(|instance| {
            let light = Light::cast(instance)?;
            let part = instance.parent().and_then(|parent| BasePart::cast(&parent))?;
            Some((light, part))
        })
        .collect()
}

type LightComponents<'a> = (
    &'a mut Transform,
    Option<&'a mut PointLight>,
    Option<&'a mut SpotLight>,
    Option<&'a mut RectLight>,
    Has<VolumetricLight>,
);

pub fn render_lights(
    mut commands: Commands,
    game: Res<ActiveGame>,
    environment: Res<Environment>,
    mut renderer: ResMut<LightRenderer>,
    mut lights: Query<LightComponents, With<PartLightVisual>>,
) {
    let found = game.0.as_ref().map(collect).unwrap_or_default();
    let mut seen = HashSet::with_capacity(found.len());
    for (light, part) in found {
        let Some(resolved) = resolve(&light, &part, &environment.manager) else {
            continue;
        };
        let key = light.ptr_id();
        seen.insert(key);
        let stale = renderer.lights.get(&key).is_some_and(|spawned| spawned.kind != resolved.kind);
        if stale && let Some(spawned) = renderer.lights.remove(&key) {
            commands.entity(spawned.entity).despawn();
        }
        let Some(spawned) = renderer.lights.get(&key) else {
            let entity = spawn(&mut commands, &resolved);
            renderer.lights.insert(key, Spawned { entity, kind: resolved.kind });
            continue;
        };
        let Ok((mut transform, point, spot, rect, volumetric)) = lights.get_mut(spawned.entity) else {
            continue;
        };
        if volumetric != resolved.volumetric {
            if resolved.volumetric {
                commands.entity(spawned.entity).insert(VolumetricLight);
            } else {
                commands.entity(spawned.entity).remove::<VolumetricLight>();
            }
        }
        if *transform != resolved.transform {
            *transform = resolved.transform;
        }
        if let Some(mut point) = point {
            let desired = PointLight {
                color: resolved.color,
                intensity: resolved.intensity,
                range: resolved.range,
                radius: resolved.radius,
                shadow_maps_enabled: resolved.shadows,
                shadow_map_near_z: resolved.near,
                ..*point
            };
            if point.color != desired.color
                || point.intensity != desired.intensity
                || point.range != desired.range
                || point.radius != desired.radius
                || point.shadow_maps_enabled != desired.shadow_maps_enabled
                || point.shadow_map_near_z != desired.shadow_map_near_z
            {
                *point = desired;
            }
        }
        if let Some(mut spot) = spot {
            let inner = resolved.angle * 0.8;
            if spot.color != resolved.color
                || spot.intensity != resolved.intensity
                || spot.range != resolved.range
                || spot.radius != resolved.radius
                || spot.shadow_maps_enabled != resolved.shadows
                || spot.outer_angle != resolved.angle
            {
                spot.color = resolved.color;
                spot.intensity = resolved.intensity;
                spot.range = resolved.range;
                spot.radius = resolved.radius;
                spot.shadow_maps_enabled = resolved.shadows;
                spot.outer_angle = resolved.angle;
                spot.inner_angle = inner;
            }
        }
        if let Some(mut rect) = rect {
            let desired = RectLight {
                color: resolved.color,
                intensity: resolved.intensity,
                range: resolved.range,
                width: resolved.width,
                height: resolved.height,
            };
            if rect.color != desired.color
                || rect.intensity != desired.intensity
                || rect.range != desired.range
                || rect.width != desired.width
                || rect.height != desired.height
            {
                *rect = desired;
            }
        }
    }
    renderer.lights.retain(|key, spawned| {
        let keep = seen.contains(key);
        if !keep {
            commands.entity(spawned.entity).despawn();
        }
        keep
    });
}

pub fn part_glow(part: &Instance, manager: &LightManagerState) -> Option<(crate::datatypes::Color3, f32)> {
    if !manager.enabled {
        return None;
    }
    part.children().iter().filter(|child| child.class_name() == "PartLight").find_map(|child| {
        let light = Light::cast(child)?;
        let (enabled, color, brightness) = light.read(|state| (state.enabled, state.color, state.brightness));
        enabled.then_some((color, brightness * manager.brightness))
    })
}
