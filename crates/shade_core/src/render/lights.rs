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
const SHADOW_KEEP_MARGIN: f32 = 8.0;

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
    shadowed: HashSet<usize>,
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

fn shadow_views(kind: LightKind) -> usize {
    match kind {
        LightKind::Point => 6,
        LightKind::Spot | LightKind::Rect => 1,
    }
}

fn limit_shadows(resolved: &mut [(usize, Resolved)], budget: usize, camera: Vec3, shadowed: &mut HashSet<usize>) {
    let mut ranked: Vec<(f32, usize)> = resolved
        .iter()
        .enumerate()
        .filter(|(_, (_, light))| light.shadows)
        .map(|(index, (key, light))| {
            let reach = (light.transform.translation.distance(camera) - light.range).max(0.0);
            let kept = if shadowed.contains(key) { SHADOW_KEEP_MARGIN } else { 0.0 };
            (reach - kept, index)
        })
        .collect();
    ranked.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    shadowed.clear();
    let mut used = 0;
    for (_, index) in ranked {
        let (key, light) = &mut resolved[index];
        let views = shadow_views(light.kind);
        if used + views <= budget {
            used += views;
            shadowed.insert(*key);
        } else {
            light.shadows = false;
        }
    }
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
    mut shadow_map: ResMut<bevy::light::PointLightShadowMap>,
    cameras: Query<&GlobalTransform, With<super::GameCamera>>,
) {
    let map_size = super::quality::light_shadow_map(environment.quality.shadow_detail);
    if shadow_map.size != map_size {
        shadow_map.size = map_size;
    }
    let found = game.0.as_ref().map(collect).unwrap_or_default();
    let mut seen = HashSet::with_capacity(found.len());
    let mut resolved_lights: Vec<(usize, Resolved)> =
        found.iter().filter_map(|(light, part)| resolve(light, part, &environment.manager).map(|resolved| (light.ptr_id(), resolved))).collect();
    match environment.quality.light_shadow_views {
        Some(budget) => {
            let camera = cameras.iter().next().map(GlobalTransform::translation).unwrap_or_default();
            limit_shadows(&mut resolved_lights, budget, camera, &mut renderer.shadowed);
        }
        None => renderer.shadowed.clear(),
    }
    for (key, resolved) in resolved_lights {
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

#[cfg(test)]
mod tests {
    use super::*;

    fn light(kind: LightKind, position: Vec3) -> Resolved {
        Resolved {
            kind,
            transform: Transform::from_translation(position),
            color: Color::WHITE,
            intensity: 1.0,
            range: 10.0,
            radius: 0.0,
            shadows: true,
            near: 0.1,
            angle: 0.5,
            width: 1.0,
            height: 1.0,
            volumetric: false,
        }
    }

    fn casting(lights: &[(usize, Resolved)]) -> Vec<usize> {
        lights.iter().filter(|(_, light)| light.shadows).map(|(key, _)| *key).collect()
    }

    fn reset(lights: &mut [(usize, Resolved)]) {
        for (_, light) in lights {
            light.shadows = true;
        }
    }

    #[test]
    fn shadow_budget_keeps_the_nearest_lights_and_holds_them() {
        let mut lights = vec![
            (1, light(LightKind::Point, Vec3::new(100.0, 0.0, 0.0))),
            (2, light(LightKind::Spot, Vec3::new(20.0, 0.0, 0.0))),
            (3, light(LightKind::Point, Vec3::new(30.0, 0.0, 0.0))),
            (4, light(LightKind::Spot, Vec3::new(200.0, 0.0, 0.0))),
        ];
        let mut shadowed = HashSet::new();
        limit_shadows(&mut lights, 7, Vec3::ZERO, &mut shadowed);
        assert_eq!(casting(&lights), vec![2, 3], "a spot (1 view) and the nearer point light (6 views) fit in 7");
        assert_eq!(shadowed, HashSet::from([2, 3]));
        reset(&mut lights);
        lights[0].1.transform.translation.x = 27.0;
        limit_shadows(&mut lights, 7, Vec3::ZERO, &mut shadowed);
        assert_eq!(casting(&lights), vec![2, 3], "a light that already casts keeps its slot against a slightly nearer one");
        reset(&mut lights);
        lights[0].1.transform.translation.x = 12.0;
        limit_shadows(&mut lights, 7, Vec3::ZERO, &mut shadowed);
        assert_eq!(casting(&lights), vec![1, 2]);
        reset(&mut lights);
        limit_shadows(&mut lights, 0, Vec3::ZERO, &mut shadowed);
        assert!(casting(&lights).is_empty() && shadowed.is_empty());
    }
}
