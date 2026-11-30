use crate::datatypes::{CFrame, Vector3};
use crate::enums::PartShape;
use crate::instance::parts::BasePartState;
use crate::instance::{BasePart, ClassHandle, Instance};

const EPSILON: f32 = 1e-6;

#[derive(Clone, Debug)]
pub struct RayHit {
    pub part: BasePart,
    pub position: Vector3,
    pub normal: Vector3,
    pub distance: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FilterMode {
    #[default]
    Exclude,
    Include,
}

#[derive(Clone, Debug, Default)]
pub struct RayFilter {
    pub instances: Vec<Instance>,
    pub mode: FilterMode,
    pub respect_can_collide: bool,
    pub include_hidden: bool,
    pub ignore_can_query: bool,
}

impl RayFilter {
    fn accepts(&self, part: &BasePart, state: &BasePartState) -> bool {
        if (self.respect_can_collide && !state.can_collide) || (!self.ignore_can_query && !state.can_query) {
            return false;
        }
        if !self.include_hidden && state.transparency >= 1.0 {
            return false;
        }
        let listed = self.instances.iter().any(|instance| instance == part.instance() || part.is_descendant_of(instance));
        match self.mode {
            FilterMode::Exclude => !listed,
            FilterMode::Include => listed,
        }
    }
}

struct Plane {
    normal: [f32; 3],
    offset: f32,
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn convex(planes: &[Plane], origin: [f32; 3], direction: [f32; 3]) -> Option<(f32, [f32; 3])> {
    let mut enter = f32::NEG_INFINITY;
    let mut exit = f32::INFINITY;
    let mut normal = [0.0; 3];
    for plane in planes {
        let denominator = dot(plane.normal, direction);
        let numerator = plane.offset - dot(plane.normal, origin);
        if denominator.abs() < EPSILON {
            if numerator < 0.0 {
                return None;
            }
            continue;
        }
        let t = numerator / denominator;
        if denominator < 0.0 {
            if t > enter {
                enter = t;
                normal = plane.normal;
            }
        } else if t < exit {
            exit = t;
        }
        if enter > exit {
            return None;
        }
    }
    (enter >= 0.0 && enter <= exit).then_some((enter, normal))
}

fn box_planes(half: [f32; 3]) -> Vec<Plane> {
    let mut planes = Vec::with_capacity(6);
    for axis in 0..3 {
        for sign in [1.0, -1.0] {
            let mut normal = [0.0; 3];
            normal[axis] = sign;
            planes.push(Plane { normal, offset: half[axis] });
        }
    }
    planes
}

fn wedge_planes(half: [f32; 3]) -> Vec<Plane> {
    let length = (half[2] * half[2] + half[1] * half[1]).sqrt().max(EPSILON);
    vec![
        Plane { normal: [1.0, 0.0, 0.0], offset: half[0] },
        Plane { normal: [-1.0, 0.0, 0.0], offset: half[0] },
        Plane { normal: [0.0, -1.0, 0.0], offset: half[1] },
        Plane { normal: [0.0, 0.0, 1.0], offset: half[2] },
        Plane { normal: [0.0, half[2] / length, -half[1] / length], offset: 0.0 },
    ]
}

fn sphere(radius: f32, origin: [f32; 3], direction: [f32; 3]) -> Option<(f32, [f32; 3])> {
    let a = dot(direction, direction);
    let b = 2.0 * dot(origin, direction);
    let c = dot(origin, origin) - radius * radius;
    let discriminant = b * b - 4.0 * a * c;
    if discriminant < 0.0 || a < EPSILON {
        return None;
    }
    let t = (-b - discriminant.sqrt()) / (2.0 * a);
    if t < 0.0 {
        return None;
    }
    let point = [origin[0] + direction[0] * t, origin[1] + direction[1] * t, origin[2] + direction[2] * t];
    Some((t, [point[0] / radius, point[1] / radius, point[2] / radius]))
}

fn cylinder(radius: f32, half_length: f32, origin: [f32; 3], direction: [f32; 3]) -> Option<(f32, [f32; 3])> {
    let mut enter = f32::NEG_INFINITY;
    let mut exit = f32::INFINITY;
    let mut normal = [0.0; 3];
    if direction[0].abs() < EPSILON {
        if origin[0].abs() > half_length {
            return None;
        }
    } else {
        let a = (-half_length - origin[0]) / direction[0];
        let b = (half_length - origin[0]) / direction[0];
        let (near, far) = if a < b { (a, b) } else { (b, a) };
        enter = near;
        exit = far;
        normal = [-direction[0].signum(), 0.0, 0.0];
    }
    let a = direction[1] * direction[1] + direction[2] * direction[2];
    let b = 2.0 * (origin[1] * direction[1] + origin[2] * direction[2]);
    let c = origin[1] * origin[1] + origin[2] * origin[2] - radius * radius;
    if a < EPSILON {
        if c > 0.0 {
            return None;
        }
    } else {
        let discriminant = b * b - 4.0 * a * c;
        if discriminant < 0.0 {
            return None;
        }
        let root = discriminant.sqrt();
        let near = (-b - root) / (2.0 * a);
        let far = (-b + root) / (2.0 * a);
        if near > enter {
            enter = near;
            let y = origin[1] + direction[1] * near;
            let z = origin[2] + direction[2] * near;
            normal = [0.0, y / radius, z / radius];
        }
        exit = exit.min(far);
    }
    (enter >= 0.0 && enter <= exit).then_some((enter, normal))
}

pub fn intersect_part(state: &BasePartState, origin: Vector3, direction: Vector3) -> Option<(f32, Vector3)> {
    if !state.mesh_id.is_empty()
        && let Some(data) = crate::mesh::registered_mesh(&state.mesh_id)
    {
        let scale = state.size.to_vec3() / data.size.max(bevy::math::Vec3::splat(1e-4));
        let inverse = state.cframe.inverse();
        let local_origin = inverse.point_to_world_space(origin).to_vec3() / scale;
        let local_direction = inverse.vector_to_world_space(direction).to_vec3() / scale;
        let (distance, normal) = crate::mesh::intersect_mesh(&data, local_origin, local_direction)?;
        let world_normal = state.cframe.vector_to_world_space(Vector3::from_vec3((normal / scale).normalize_or_zero())).unit();
        return Some((distance, world_normal));
    }
    intersect_shape(state.shape, state.cframe, state.size, origin, direction)
}

pub fn intersect_shape(shape: PartShape, cframe: CFrame, size: Vector3, origin: Vector3, direction: Vector3) -> Option<(f32, Vector3)> {
    let inverse = cframe.inverse();
    let local_origin = inverse.point_to_world_space(origin);
    let local_direction = inverse.vector_to_world_space(direction);
    let o = [local_origin.x, local_origin.y, local_origin.z];
    let d = [local_direction.x, local_direction.y, local_direction.z];
    let half = [size.x * 0.5, size.y * 0.5, size.z * 0.5];
    let hit = match shape {
        PartShape::Block => convex(&box_planes(half), o, d),
        PartShape::Wedge => convex(&wedge_planes(half), o, d),
        PartShape::Ball => sphere(half[0].min(half[1]).min(half[2]), o, d),
        PartShape::Cylinder => cylinder(half[1].min(half[2]), half[0], o, d),
    }?;
    let normal = cframe.vector_to_world_space(Vector3::new(hit.1[0], hit.1[1], hit.1[2])).unit();
    Some((hit.0, normal))
}

fn bounding_radius(state: &BasePartState) -> f32 {
    state.size.magnitude() * 0.5
}

fn sphere_reachable(center: Vector3, radius: f32, origin: Vector3, direction: Vector3, length: f32) -> bool {
    let offset = center - origin;
    let along = offset.dot(direction).clamp(0.0, length);
    let closest = origin + direction * along;
    (center - closest).magnitude() <= radius
}

pub fn raycast_parts<'a>(parts: impl IntoIterator<Item = &'a BasePart>, origin: Vector3, direction: Vector3, filter: &RayFilter) -> Option<RayHit> {
    let length = direction.magnitude();
    if length < EPSILON {
        return None;
    }
    let unit = direction * (1.0 / length);
    let mut best: Option<RayHit> = None;
    for part in parts {
        let state = part.read(Clone::clone);
        if part.class_name() == "Union" || !filter.accepts(part, &state) {
            continue;
        }
        if !sphere_reachable(Vector3::from_vec3(state.cframe.position), bounding_radius(&state), origin, unit, length) {
            continue;
        }
        let Some((distance, normal)) = intersect_part(&state, origin, unit) else {
            continue;
        };
        if distance > length || best.as_ref().is_some_and(|best| best.distance <= distance) {
            continue;
        }
        best = Some(RayHit { part: part.clone(), position: origin + unit * distance, normal, distance });
    }
    best
}

pub fn workspace_parts(root: &Instance) -> Vec<BasePart> {
    let workspace = if root.class_name() == "Workspace" { Some(root.clone()) } else { root.find_first_child_of_class("Workspace") };
    workspace
        .map(|workspace| workspace.descendants().iter().filter_map(BasePart::cast).collect())
        .unwrap_or_default()
}

pub fn raycast(root: &Instance, origin: Vector3, direction: Vector3, filter: &RayFilter) -> Option<RayHit> {
    let parts = workspace_parts(root);
    raycast_parts(parts.iter(), origin, direction, filter)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::instance::{DataModel, Part, Variant};

    #[test]
    fn rays_hit_every_shape_and_respect_filters() {
        let game = DataModel::new(None);
        let workspace = game.workspace().unwrap();
        let shapes = [PartShape::Block, PartShape::Ball, PartShape::Cylinder, PartShape::Wedge];
        let mut parts = Vec::new();
        for (index, shape) in shapes.into_iter().enumerate() {
            let part = Part::new();
            part.set_shape(shape);
            part.set_size(Vector3::new(2.0, 2.0, 2.0));
            part.set_position(Vector3::new(index as f32 * 10.0, 0.0, 0.0));
            part.set_parent(Some(workspace.instance())).unwrap();
            parts.push(part);
        }
        for (index, part) in parts.iter().enumerate() {
            let origin = Vector3::new(index as f32 * 10.0, 10.0, -0.5);
            let hit = raycast(game.instance(), origin, Vector3::new(0.0, -20.0, 0.0), &RayFilter::default()).expect("ray hits the shape");
            assert_eq!(hit.part.instance(), part.instance());
            assert!(hit.normal.y > 0.5, "{:?} normal {}", part.shape(), hit.normal);
        }
        let block = raycast(game.instance(), Vector3::new(0.0, 10.0, 0.0), Vector3::new(0.0, -20.0, 0.0), &RayFilter::default()).unwrap();
        assert!((block.position.y - 1.0).abs() < 1e-4);
        assert!((block.distance - 9.0).abs() < 1e-4);
        let side = raycast(game.instance(), Vector3::new(-10.0, 0.0, 0.0), Vector3::new(20.0, 0.0, 0.0), &RayFilter::default()).unwrap();
        assert!(side.normal.x < -0.9);
        let excluded = RayFilter { instances: vec![parts[0].instance().clone()], ..RayFilter::default() };
        assert!(raycast(game.instance(), Vector3::new(0.0, 10.0, 0.0), Vector3::new(0.0, -20.0, 0.0), &excluded).is_none());
        let short = raycast(game.instance(), Vector3::new(0.0, 10.0, 0.0), Vector3::new(0.0, -5.0, 0.0), &RayFilter::default());
        assert!(short.is_none());
        parts[0].set_property("CanCollide", Variant::Bool(false)).unwrap();
        let solid = RayFilter { respect_can_collide: true, ..RayFilter::default() };
        assert!(raycast(game.instance(), Vector3::new(0.0, 10.0, 0.0), Vector3::new(0.0, -20.0, 0.0), &solid).is_none());
    }
}
