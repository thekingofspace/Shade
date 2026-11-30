use bevy::math::{Mat3, Vec2, Vec3};

use crate::datatypes::CFrame;
use crate::enums::PartShape;
use crate::instance::parts::BasePartState;
use crate::instance::{BasePart, ClassHandle, Instance};
use crate::raycast::FilterMode;

const EPSILON: f32 = 1e-5;

#[derive(Clone, Copy, Debug)]
pub enum Volume {
    Box { cframe: CFrame, size: Vec3 },
    Sphere { center: Vec3, radius: f32 },
}

#[derive(Clone, Debug, Default)]
pub struct OverlapFilter {
    pub instances: Vec<Instance>,
    pub mode: FilterMode,
    pub respect_can_collide: bool,
    pub max_parts: usize,
    pub collision_group: Option<String>,
}

struct Obb {
    center: Vec3,
    axes: Mat3,
    half: Vec3,
}

fn obb(cframe: CFrame, size: Vec3) -> Obb {
    Obb { center: cframe.position, axes: cframe.rotation, half: size.abs() / 2.0 }
}

fn project(obb: &Obb, axis: Vec3) -> f32 {
    obb.half.x * obb.axes.x_axis.dot(axis).abs() + obb.half.y * obb.axes.y_axis.dot(axis).abs() + obb.half.z * obb.axes.z_axis.dot(axis).abs()
}

fn boxes_overlap(a: &Obb, b: &Obb) -> bool {
    let offset = b.center - a.center;
    let a_axes = [a.axes.x_axis, a.axes.y_axis, a.axes.z_axis];
    let b_axes = [b.axes.x_axis, b.axes.y_axis, b.axes.z_axis];
    let mut axes: Vec<Vec3> = a_axes.iter().chain(b_axes.iter()).copied().collect();
    for first in a_axes {
        for second in b_axes {
            let cross = first.cross(second);
            if cross.length_squared() > EPSILON {
                axes.push(cross.normalize());
            }
        }
    }
    axes.into_iter().all(|axis| offset.dot(axis).abs() <= project(a, axis) + project(b, axis) + EPSILON)
}

fn sphere_box(center: Vec3, radius: f32, b: &Obb) -> bool {
    let local = b.axes.transpose() * (center - b.center);
    let closest = local.clamp(-b.half, b.half);
    (local - closest).length_squared() <= radius * radius + EPSILON
}

fn part_volume(state: &BasePartState) -> Volume {
    let size = state.size.to_vec3();
    match state.shape {
        PartShape::Ball => Volume::Sphere { center: state.cframe.position, radius: size.min_element() / 2.0 },
        _ => Volume::Box { cframe: state.cframe, size },
    }
}

pub fn volumes_overlap(a: &Volume, b: &Volume) -> bool {
    match (a, b) {
        (Volume::Box { cframe: ca, size: sa }, Volume::Box { cframe: cb, size: sb }) => boxes_overlap(&obb(*ca, *sa), &obb(*cb, *sb)),
        (Volume::Sphere { center, radius }, Volume::Box { cframe, size }) | (Volume::Box { cframe, size }, Volume::Sphere { center, radius }) => {
            sphere_box(*center, *radius, &obb(*cframe, *size))
        }
        (Volume::Sphere { center: a, radius: ra }, Volume::Sphere { center: b, radius: rb }) => a.distance_squared(*b) <= (ra + rb) * (ra + rb),
    }
}

fn bounding_sphere(volume: &Volume) -> (Vec3, f32) {
    match volume {
        Volume::Box { cframe, size } => (cframe.position, size.length() / 2.0),
        Volume::Sphere { center, radius } => (*center, *radius),
    }
}

pub(crate) fn accepts(filter: &OverlapFilter, part: &BasePart, state: &BasePartState, masks: Option<(u32, u32)>, groups: &crate::instance::collision::CollisionGroups) -> bool {
    if !state.can_query || (filter.respect_can_collide && !state.can_collide) {
        return false;
    }
    if let Some((memberships, filters)) = masks {
        let (part_memberships, part_filters) = groups.masks(&state.collision_group);
        if part_memberships & filters == 0 || memberships & part_filters == 0 {
            return false;
        }
    }
    let listed = filter.instances.iter().any(|instance| instance == part.instance() || part.is_descendant_of(instance));
    match filter.mode {
        FilterMode::Exclude => !listed,
        FilterMode::Include => listed,
    }
}

pub fn overlap(root: &Instance, volume: &Volume, filter: &OverlapFilter, skip: Option<&Instance>) -> Vec<BasePart> {
    let game = if root.class_name() == "DataModel" { Some(root.clone()) } else { root.ancestors().find(|ancestor| ancestor.class_name() == "DataModel") };
    let groups = game.as_ref().map(crate::instance::collision::groups_of).unwrap_or_default();
    let masks = filter.collision_group.as_ref().map(|group| groups.masks(group));
    let (center, radius) = bounding_sphere(volume);
    let mut found = Vec::new();
    for part in crate::raycast::workspace_parts(root) {
        if part.class_name() == "Union" || skip.is_some_and(|skip| skip == part.instance()) {
            continue;
        }
        let state = part.read(Clone::clone);
        if !accepts(filter, &part, &state, masks, &groups) {
            continue;
        }
        let candidate = part_volume(&state);
        let (other_center, other_radius) = bounding_sphere(&candidate);
        if center.distance(other_center) > radius + other_radius + EPSILON {
            continue;
        }
        if volumes_overlap(volume, &candidate) {
            found.push(part);
            if filter.max_parts > 0 && found.len() >= filter.max_parts {
                break;
            }
        }
    }
    found
}

pub fn state_volume(state: &BasePartState) -> Volume {
    part_volume(state)
}

pub fn part_query_volume(part: &BasePart) -> Volume {
    part.read(part_volume)
}

pub fn rectangles_overlap(a: [Vec2; 4], b: [Vec2; 4]) -> bool {
    let edges = |corners: &[Vec2; 4]| [corners[1] - corners[0], corners[3] - corners[0]];
    let range = |corners: &[Vec2; 4], axis: Vec2| {
        corners.iter().map(|corner| corner.dot(axis)).fold((f32::INFINITY, f32::NEG_INFINITY), |(low, high), value| (low.min(value), high.max(value)))
    };
    edges(&a).into_iter().chain(edges(&b)).filter(|edge| edge.length_squared() > EPSILON).all(|edge| {
        let axis = Vec2::new(-edge.y, edge.x);
        let (a_low, a_high) = range(&a, axis);
        let (b_low, b_high) = range(&b, axis);
        a_high >= b_low - EPSILON && b_high >= a_low - EPSILON
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::datatypes::Vector3;
    use crate::instance::{DataModel, Part, Variant};

    #[test]
    fn overlap_queries_find_rotated_boxes_and_spheres() {
        let game = DataModel::new(None);
        let workspace = game.workspace().unwrap();
        let near = Part::new();
        near.set_cframe(CFrame::from_euler_angles_yxz(0.0, 0.785, 0.0).with_position(Vector3::new(3.0, 0.0, 0.0)));
        near.instance().set_parent(Some(workspace.instance())).unwrap();
        let far = Part::new();
        far.set_cframe(CFrame::new(Vector3::new(40.0, 0.0, 0.0)));
        far.instance().set_parent(Some(workspace.instance())).unwrap();
        let hidden = Part::new();
        hidden.instance().set_property("CanQuery", Variant::Bool(false)).unwrap();
        hidden.instance().set_parent(Some(workspace.instance())).unwrap();
        let in_box = overlap(game.instance(), &Volume::Box { cframe: CFrame::IDENTITY, size: Vec3::new(4.0, 4.0, 4.0) }, &OverlapFilter::default(), None);
        assert_eq!(in_box.len(), 1);
        assert!(in_box[0].instance() == near.instance());
        let in_radius = overlap(game.instance(), &Volume::Sphere { center: Vec3::new(40.0, 0.0, 0.0), radius: 1.0 }, &OverlapFilter::default(), None);
        assert_eq!(in_radius.len(), 1);
        assert!(in_radius[0].instance() == far.instance());
        let a = [Vec2::new(0.0, 0.0), Vec2::new(10.0, 0.0), Vec2::new(10.0, 10.0), Vec2::new(0.0, 10.0)];
        let rotated = [Vec2::new(12.0, 5.0), Vec2::new(17.0, 0.0), Vec2::new(22.0, 5.0), Vec2::new(17.0, 10.0)];
        assert!(!rectangles_overlap(a, rotated));
        let touching = [Vec2::new(8.0, 5.0), Vec2::new(13.0, 0.0), Vec2::new(18.0, 5.0), Vec2::new(13.0, 10.0)];
        assert!(rectangles_overlap(a, touching));
    }
}
