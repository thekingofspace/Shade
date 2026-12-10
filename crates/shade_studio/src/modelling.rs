use std::collections::HashSet;

use bevy::math::{Mat3, Quat, Vec3};
use bevy_egui::egui;
use shade_core::datatypes::{CFrame, Vector3};
use shade_core::instance::parts::{bounding_box, create_union, separate_union, union_ancestor};
use shade_core::animation::{bone_parent_frame, bone_world};
use shade_core::instance::{BasePart, Bone, ClassHandle, Instance, Model, Union, Variant, overlap};
use shade_core::raycast::{RayFilter, raycast, raycast_parts, workspace_parts};

use crate::history::Edit;
use crate::ui::{Action, StudioContext, record_group};

const HANDLE_PIXELS: f32 = 78.0;
const PICK_RADIUS: f32 = 9.0;
const MARQUEE_THRESHOLD: f32 = 4.0;
const SNAP_PIXELS: f32 = 14.0;
const BONE_PICK_PIXELS: f32 = 9.0;
const AXIS_COLORS: [egui::Color32; 3] =
    [egui::Color32::from_rgb(232, 72, 72), egui::Color32::from_rgb(96, 204, 96), egui::Color32::from_rgb(82, 142, 250)];
const ACTIVE_COLOR: egui::Color32 = egui::Color32::from_rgb(255, 214, 64);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tool {
    #[default]
    Select,
    Move,
    Scale,
    Rotate,
}

impl Tool {
    pub const ALL: [Tool; 4] = [Tool::Select, Tool::Move, Tool::Scale, Tool::Rotate];

    pub fn label(self) -> &'static str {
        match self {
            Tool::Select => "Select",
            Tool::Move => "Move",
            Tool::Scale => "Scale",
            Tool::Rotate => "Rotate",
        }
    }

    pub fn shortcut(self) -> &'static str {
        match self {
            Tool::Select => "Ctrl+1",
            Tool::Move => "Ctrl+2",
            Tool::Scale => "Ctrl+3",
            Tool::Rotate => "Ctrl+4",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Space {
    #[default]
    World,
    Local,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Handle {
    Move { axis: usize, sign: f32 },
    Scale { axis: usize, sign: f32 },
    Rotate { axis: usize },
    Free,
}

impl Handle {
    fn axis(self) -> usize {
        match self {
            Handle::Move { axis, .. } | Handle::Scale { axis, .. } | Handle::Rotate { axis } => axis,
            Handle::Free => 1,
        }
    }
}

struct FreeDrag {
    grab: Vec3,
    offset: Vec3,
    half: Vec3,
    start_center: Vec3,
    surfaces: Vec<BasePart>,
    excluded: Vec<Instance>,
}

struct Original {
    part: BasePart,
    cframe: CFrame,
    size: Vector3,
    pivot: CFrame,
}

struct ModelOriginal {
    model: Model,
    pivot: CFrame,
    stored_pivot: Option<CFrame>,
    scale: f32,
    extents: Vec3,
    regions: Vec<(Instance, CFrame)>,
}

struct RegionOriginal {
    layer: Instance,
    cframe: CFrame,
    size: Vector3,
}

fn region_originals(model: &Model) -> Vec<(Instance, CFrame)> {
    overlap::inner_layers(model.instance()).into_iter().filter_map(|layer| overlap::layer_region(&layer).map(|region| (layer, region))).collect()
}

fn move_regions(model: &ModelOriginal, transform: impl Fn(CFrame) -> CFrame) {
    for (layer, region) in &model.regions {
        overlap::set_region(layer, transform(*region));
    }
}

fn selected_layer(state: &crate::state::StudioState) -> Option<Instance> {
    match state.selected_instances().as_slice() {
        [single] if overlap::is_layer(single) => Some(single.clone()),
        _ => None,
    }
}

fn selected_region(state: &crate::state::StudioState) -> Option<RegionOriginal> {
    let layer = selected_layer(state).filter(|layer| !overlap::is_base_layer(layer))?;
    let cframe = overlap::layer_region(&layer)?;
    let size = overlap::layer_state(&layer)?.size;
    Some(RegionOriginal { layer, cframe, size })
}

struct BoneDrag {
    bone: Bone,
    posing: bool,
    cframe: CFrame,
    transform: CFrame,
    parent: CFrame,
}

impl BoneDrag {
    fn apply(&self, moved: Option<Vec3>, spin: Option<Mat3>) {
        let base = self.parent * self.cframe;
        let world = base * self.transform;
        let target = match (moved, spin) {
            (Some(offset), _) => CFrame::from_parts(world.position + offset, world.rotation),
            (None, Some(spin)) => CFrame::from_parts(world.position, spin * world.rotation).orthonormalize(),
            (None, None) => world,
        };
        if self.posing {
            let transform = base.inverse() * target;
            self.bone.update(|state| state.transform = transform);
        } else {
            let cframe = self.parent.inverse() * target * self.transform.inverse();
            self.bone.update(|state| state.cframe = cframe);
        }
    }
}

pub struct Drag {
    handle: Handle,
    bone: Option<BoneDrag>,
    center: Vec3,
    axis: Vec3,
    start: f32,
    start_vector: Vec3,
    originals: Vec<Original>,
    model: Option<ModelOriginal>,
    obstacles: Vec<[Vec3; 8]>,
    amount: f32,
    symmetric: bool,
    free: Option<FreeDrag>,
    region: Option<RegionOriginal>,
}

fn corners(cframe: &CFrame, size: Vector3) -> [Vec3; 8] {
    let half = size.to_vec3() * 0.5;
    std::array::from_fn(|index| {
        let local = Vec3::new(
            if index & 1 == 0 { -half.x } else { half.x },
            if index & 2 == 0 { -half.y } else { half.y },
            if index & 4 == 0 { -half.z } else { half.z },
        );
        cframe.position + cframe.rotation * local
    })
}

fn interval(points: &[Vec3], axis: Vec3) -> (f32, f32) {
    points.iter().fold((f32::INFINITY, f32::NEG_INFINITY), |(low, high), point| {
        let value = point.dot(axis);
        (low.min(value), high.max(value))
    })
}

fn overlaps_across(selection: &[Vec3], other: &[Vec3; 8], axis: Vec3, margin: f32) -> bool {
    let reference = if axis.y.abs() < 0.9 { Vec3::Y } else { Vec3::X };
    let first = axis.cross(reference).normalize_or_zero();
    let second = axis.cross(first).normalize_or_zero();
    [first, second].iter().all(|direction| {
        let (a_low, a_high) = interval(selection, *direction);
        let (b_low, b_high) = interval(other, *direction);
        a_low <= b_high + margin && b_low <= a_high + margin
    })
}

fn snap_to_parts(drag: &Drag, amount: f32, threshold: f32) -> f32 {
    let selection: Vec<Vec3> = drag
        .originals
        .iter()
        .flat_map(|original| corners(&original.cframe, original.size))
        .map(|point| point + drag.axis * amount)
        .collect();
    if selection.is_empty() {
        return amount;
    }
    let (low, high) = interval(&selection, drag.axis);
    let mut best: Option<f32> = None;
    for other in &drag.obstacles {
        if !overlaps_across(&selection, other, drag.axis, 0.05) {
            continue;
        }
        let (other_low, other_high) = interval(other, drag.axis);
        for correction in [other_high - low, other_low - high, other_low - low, other_high - high] {
            if correction.abs() <= threshold && best.is_none_or(|current: f32| correction.abs() < current.abs()) {
                best = Some(correction);
            }
        }
    }
    amount + best.unwrap_or(0.0)
}

pub struct ModellingState {
    pub tool: Tool,
    pub space: Space,
    pub move_snap: f32,
    pub snap_move: bool,
    pub rotate_snap: f32,
    pub snap_rotate: bool,
    pub edit_pivot: bool,
    pub snap_parts: bool,
    drag: Option<Drag>,
    marquee: Option<egui::Pos2>,
}

impl Default for ModellingState {
    fn default() -> Self {
        Self {
            tool: Tool::Select,
            space: Space::World,
            move_snap: 1.0,
            snap_move: true,
            rotate_snap: 15.0,
            snap_rotate: true,
            edit_pivot: false,
            snap_parts: true,
            drag: None,
            marquee: None,
        }
    }
}

pub enum Command {
    SetTool(Tool),
    SetSpace(Space),
    ToggleSpace,
    SetMoveSnap(f32),
    SetSnapMove(bool),
    SetRotateSnap(f32),
    SetSnapRotate(bool),
    SetEditPivot(bool),
    SetSnapParts(bool),
    ResetPivot,
    Union,
    Ununion,
}

pub struct View {
    origin: Vec3,
    rotation: Mat3,
    tan_half: f32,
    rect: egui::Rect,
}

impl View {
    pub fn new(camera: &shade_core::instance::Camera, rect: egui::Rect) -> Self {
        let (cframe, fov) = camera.read(|state| (state.cframe, state.field_of_view));
        Self { origin: cframe.position, rotation: cframe.rotation, tan_half: (fov.to_radians() * 0.5).tan(), rect }
    }

    fn aspect(&self) -> f32 {
        self.rect.width() / self.rect.height().max(1.0)
    }

    pub fn project(&self, point: Vec3) -> Option<egui::Pos2> {
        let local = self.rotation.transpose() * (point - self.origin);
        if local.z > -0.05 {
            return None;
        }
        let x = local.x / (-local.z * self.tan_half * self.aspect());
        let y = local.y / (-local.z * self.tan_half);
        Some(egui::pos2(self.rect.center().x + x * self.rect.width() * 0.5, self.rect.center().y - y * self.rect.height() * 0.5))
    }

    pub fn ray(&self, position: egui::Pos2) -> (Vec3, Vec3) {
        let x = (position.x - self.rect.center().x) / (self.rect.width() * 0.5);
        let y = -(position.y - self.rect.center().y) / (self.rect.height() * 0.5);
        let local = Vec3::new(x * self.tan_half * self.aspect(), y * self.tan_half, -1.0).normalize();
        (self.origin, self.rotation * local)
    }

    fn world_per_pixel(&self, point: Vec3) -> f32 {
        let depth = (self.rotation.transpose() * (point - self.origin)).z.abs().max(0.1);
        2.0 * depth * self.tan_half / self.rect.height().max(1.0)
    }
}

fn axis_parameter(center: Vec3, axis: Vec3, origin: Vec3, direction: Vec3) -> f32 {
    let w = center - origin;
    let b = axis.dot(direction);
    let denominator = 1.0 - b * b;
    if denominator.abs() < 1e-5 {
        return 0.0;
    }
    (b * direction.dot(w) - axis.dot(w)) / denominator
}

fn plane_hit(center: Vec3, normal: Vec3, origin: Vec3, direction: Vec3) -> Option<Vec3> {
    let denominator = normal.dot(direction);
    if denominator.abs() < 1e-4 {
        return None;
    }
    let distance = normal.dot(center - origin) / denominator;
    (distance > 0.0).then(|| origin + direction * distance)
}

fn segment_distance(point: egui::Pos2, a: egui::Pos2, b: egui::Pos2) -> f32 {
    let ab = b - a;
    let t = ((point - a).dot(ab) / ab.length_sq().max(1e-4)).clamp(0.0, 1.0);
    (a + ab * t).distance(point)
}

fn snap(value: f32, step: f32, enabled: bool) -> f32 {
    if enabled && step > 0.0 { (value / step).round() * step } else { value }
}

pub fn selectable_target(part: &BasePart) -> Instance {
    let model = part
        .ancestors()
        .take_while(|ancestor| !ancestor.is_service())
        .filter(|ancestor| ancestor.class_name() == "Model")
        .last();
    model.or_else(|| union_ancestor(part.instance())).unwrap_or_else(|| part.instance().clone())
}

fn selected_model(state: &crate::state::StudioState) -> Option<Model> {
    let selected = state.selected_instances();
    match selected.as_slice() {
        [single] => Model::cast(single),
        _ => None,
    }
}

fn top_level_parts(state: &crate::state::StudioState) -> Vec<BasePart> {
    let selected = state.selected_instances();
    let mut parts: Vec<BasePart> = selected.iter().filter_map(BasePart::cast).collect();
    for model in selected.iter().filter_map(Model::cast) {
        parts.extend(model.parts());
    }
    let members: HashSet<Instance> = parts.iter().map(|part| part.instance().clone()).collect();
    parts.into_iter().filter(|part| !part.ancestors().any(|ancestor| members.contains(&ancestor))).collect()
}

fn primary_part(state: &crate::state::StudioState) -> Option<BasePart> {
    state.selection.as_ref().and_then(BasePart::cast).or_else(|| top_level_parts(state).into_iter().last())
}

struct Gizmo {
    center: Vec3,
    axes: [Vec3; 3],
    scale_center: Vec3,
    scale_axes: [Vec3; 3],
    half: Vec3,
    length: f32,
}

fn gizmo(state: &crate::state::StudioState, view: &View) -> Option<Gizmo> {
    if let Some(bone) = selected_bone(state) {
        let world = bone_world(&bone);
        let axes = match state.modelling.space {
            Space::World => [Vec3::X, Vec3::Y, Vec3::Z],
            Space::Local => [world.rotation.col(0), world.rotation.col(1), world.rotation.col(2)],
        };
        return Some(Gizmo {
            center: world.position,
            axes,
            scale_center: world.position,
            scale_axes: axes,
            half: Vec3::ZERO,
            length: HANDLE_PIXELS * view.world_per_pixel(world.position),
        });
    }
    if let Some(region) = selected_region(state) {
        let rotation = region.cframe.rotation;
        let axes = match state.modelling.space {
            Space::World => [Vec3::X, Vec3::Y, Vec3::Z],
            Space::Local => [rotation.col(0), rotation.col(1), rotation.col(2)],
        };
        return Some(Gizmo {
            center: region.cframe.position,
            axes,
            scale_center: region.cframe.position,
            scale_axes: [rotation.col(0), rotation.col(1), rotation.col(2)],
            half: region.size.to_vec3() * 0.5,
            length: HANDLE_PIXELS * view.world_per_pixel(region.cframe.position),
        });
    }
    if selected_layer(state).is_some() {
        return None;
    }
    if let Some(model) = selected_model(state) {
        let pivot = state.geometry.pivot(&model);
        let (center, size) = state.geometry.bounding_box(&model)?;
        let axes = match state.modelling.space {
            Space::World => [Vec3::X, Vec3::Y, Vec3::Z],
            Space::Local => [pivot.rotation.col(0), pivot.rotation.col(1), pivot.rotation.col(2)],
        };
        return Some(Gizmo {
            center: pivot.position,
            axes,
            scale_center: center.to_vec3(),
            scale_axes: [Vec3::X, Vec3::Y, Vec3::Z],
            half: size.to_vec3() * 0.5,
            length: HANDLE_PIXELS * view.world_per_pixel(pivot.position),
        });
    }
    let parts = top_level_parts(state);
    let primary = primary_part(state)?;
    let (cframe, size, pivot) = primary.read(|part| (part.cframe, part.size, part.world_pivot()));
    let center = if parts.len() > 1 && !state.modelling.edit_pivot {
        bounding_box(&parts).map(|(center, _)| center.to_vec3()).unwrap_or(pivot.position)
    } else {
        pivot.position
    };
    let frame = if state.modelling.edit_pivot { pivot.rotation } else { cframe.rotation };
    let axes = match state.modelling.space {
        Space::World => [Vec3::X, Vec3::Y, Vec3::Z],
        Space::Local => [frame.col(0), frame.col(1), frame.col(2)],
    };
    Some(Gizmo {
        center,
        axes,
        scale_center: cframe.position,
        scale_axes: [cframe.rotation.col(0), cframe.rotation.col(1), cframe.rotation.col(2)],
        half: size.to_vec3() * 0.5,
        length: HANDLE_PIXELS * view.world_per_pixel(center),
    })
}

enum Shape {
    Segment(egui::Pos2, egui::Pos2),
    Dot(egui::Pos2, f32),
    Ring(Vec<egui::Pos2>),
}

fn handle_shapes(tool: Tool, gizmo: &Gizmo, view: &View) -> Vec<(Handle, Shape)> {
    let mut shapes = Vec::new();
    match tool {
        Tool::Select => {}
        Tool::Move => {
            for (axis, direction) in gizmo.axes.iter().enumerate() {
                for sign in [1.0, -1.0] {
                    let start = gizmo.center + *direction * sign * gizmo.length * 0.18;
                    let end = gizmo.center + *direction * sign * gizmo.length;
                    if let (Some(a), Some(b)) = (view.project(start), view.project(end)) {
                        shapes.push((Handle::Move { axis, sign }, Shape::Segment(a, b)));
                    }
                }
            }
        }
        Tool::Scale => {
            for (axis, direction) in gizmo.scale_axes.iter().enumerate() {
                for sign in [1.0, -1.0] {
                    let offset = gizmo.half[axis] + gizmo.length * 0.25;
                    let point = gizmo.scale_center + *direction * sign * offset;
                    if let Some(position) = view.project(point) {
                        shapes.push((Handle::Scale { axis, sign }, Shape::Dot(position, 7.0)));
                    }
                }
            }
        }
        Tool::Rotate => {
            for (axis, normal) in gizmo.axes.iter().enumerate() {
                let tangent = if normal.x.abs() < 0.9 { normal.cross(Vec3::X).normalize() } else { normal.cross(Vec3::Y).normalize() };
                let bitangent = normal.cross(tangent);
                let radius = gizmo.length * 0.85;
                let points: Vec<egui::Pos2> = (0..=64)
                    .filter_map(|step| {
                        let angle = step as f32 / 64.0 * std::f32::consts::TAU;
                        view.project(gizmo.center + (tangent * angle.cos() + bitangent * angle.sin()) * radius)
                    })
                    .collect();
                if points.len() > 2 {
                    shapes.push((Handle::Rotate { axis }, Shape::Ring(points)));
                }
            }
        }
    }
    shapes
}

fn hovered_handle(shapes: &[(Handle, Shape)], pointer: egui::Pos2) -> Option<Handle> {
    let mut best: Option<(Handle, f32)> = None;
    for (handle, shape) in shapes {
        let distance = match shape {
            Shape::Segment(a, b) => segment_distance(pointer, *a, *b),
            Shape::Dot(center, radius) => (center.distance(pointer) - radius).max(0.0),
            Shape::Ring(points) => points.windows(2).map(|pair| segment_distance(pointer, pair[0], pair[1])).fold(f32::INFINITY, f32::min),
        };
        if distance < PICK_RADIUS && best.is_none_or(|(_, current)| distance < current) {
            best = Some((*handle, distance));
        }
    }
    best.map(|(handle, _)| handle)
}

fn paint(painter: &egui::Painter, shapes: &[(Handle, Shape)], hovered: Option<Handle>, active: Option<Handle>) {
    for (handle, shape) in shapes {
        let highlighted = Some(*handle) == hovered || Some(*handle) == active;
        let color = if highlighted { ACTIVE_COLOR } else { AXIS_COLORS[handle.axis()] };
        match shape {
            Shape::Segment(a, b) => {
                painter.line_segment([*a, *b], egui::Stroke::new(if highlighted { 4.0 } else { 3.0 }, color));
                let direction = (*b - *a).normalized();
                let side = egui::vec2(-direction.y, direction.x);
                let tip = *b + direction * 10.0;
                painter.add(egui::Shape::convex_polygon(vec![tip, *b + side * 6.0, *b - side * 6.0], color, egui::Stroke::NONE));
            }
            Shape::Dot(center, radius) => {
                painter.circle(*center, *radius + if highlighted { 2.0 } else { 0.0 }, color, egui::Stroke::new(1.5, egui::Color32::BLACK));
            }
            Shape::Ring(points) => {
                painter.add(egui::Shape::line(points.clone(), egui::Stroke::new(if highlighted { 4.0 } else { 2.5 }, color)));
            }
        }
    }
}

fn update_region_drag(drag: &mut Drag, modelling: &ModellingState, view: &View, pointer: egui::Pos2, symmetric: bool) {
    let Some(region) = &drag.region else {
        return;
    };
    let (origin, direction) = view.ray(pointer);
    match drag.handle {
        Handle::Move { .. } => {
            let raw = axis_parameter(drag.center, drag.axis, origin, direction) - drag.start;
            let amount = snap(raw, modelling.move_snap, modelling.snap_move);
            if amount == drag.amount {
                return;
            }
            drag.amount = amount;
            overlap::set_region(&region.layer, CFrame::from_parts(region.cframe.position + drag.axis * amount, region.cframe.rotation));
        }
        Handle::Scale { axis, sign } => {
            let raw = (axis_parameter(drag.center, drag.axis, origin, direction) - drag.start) * sign;
            let amount = snap(raw, modelling.move_snap, modelling.snap_move);
            if amount == drag.amount && symmetric == drag.symmetric {
                return;
            }
            drag.amount = amount;
            drag.symmetric = symmetric;
            let growth = if symmetric { amount * 2.0 } else { amount };
            let mut size = region.size.to_vec3();
            let grown = (size[axis] + growth).max(0.05);
            let delta = grown - size[axis];
            size[axis] = grown;
            let along = region.cframe.rotation.col(axis);
            let position = if symmetric { region.cframe.position } else { region.cframe.position + along * sign * delta * 0.5 };
            overlap::set_region(&region.layer, CFrame::from_parts(position, region.cframe.rotation));
            let _ = region.layer.set_property("Size", Variant::Vector3(Vector3::from_vec3(size)));
        }
        Handle::Rotate { .. } => {
            let Some(point) = plane_hit(drag.center, drag.axis, origin, direction) else {
                return;
            };
            let current = point - drag.center;
            if current.length_squared() < 1e-6 || drag.start_vector.length_squared() < 1e-6 {
                return;
            }
            let angle = drag.axis.dot(drag.start_vector.cross(current)).atan2(drag.start_vector.dot(current));
            let degrees = snap(angle.to_degrees(), modelling.rotate_snap, modelling.snap_rotate);
            if degrees == drag.amount {
                return;
            }
            drag.amount = degrees;
            let rotation = Quat::from_axis_angle(drag.axis, degrees.to_radians());
            let turned = CFrame::from_parts(drag.center + rotation * (region.cframe.position - drag.center), Mat3::from_quat(rotation) * region.cframe.rotation);
            overlap::set_region(&region.layer, turned.orthonormalize());
        }
        Handle::Free => {}
    }
}

fn finish_region_drag(context: &mut StudioContext, drag: &Drag) {
    let Some(region) = &drag.region else {
        return;
    };
    let mut edits = Vec::new();
    if let Some(cframe) = overlap::layer_region(&region.layer)
        && cframe != region.cframe
    {
        edits.push(Edit::Property { instance: region.layer.clone(), property: "CFrame", from: Variant::CFrame(region.cframe), to: Variant::CFrame(cframe) });
    }
    if let Some(state) = overlap::layer_state(&region.layer)
        && state.size != region.size
    {
        edits.push(Edit::Property { instance: region.layer.clone(), property: "Size", from: Variant::Vector3(region.size), to: Variant::Vector3(state.size) });
    }
    if edits.is_empty() {
        return;
    }
    let label = match drag.handle {
        Handle::Scale { .. } => "resize region",
        Handle::Rotate { .. } => "rotate region",
        _ => "move region",
    };
    record_group(context, label, edits);
    context.state.mark_dirty();
}

fn begin_region_drag(region: RegionOriginal, handle: Handle, gizmo: &Gizmo, view: &View, pointer: egui::Pos2) -> Option<Drag> {
    let (origin, direction) = view.ray(pointer);
    let (center, axis) = match handle {
        Handle::Move { axis, .. } | Handle::Rotate { axis } => (gizmo.center, gizmo.axes[axis]),
        Handle::Scale { axis, .. } => (gizmo.scale_center, gizmo.scale_axes[axis]),
        Handle::Free => return None,
    };
    let start = axis_parameter(center, axis, origin, direction);
    let start_vector = plane_hit(center, axis, origin, direction).map(|point| point - center).unwrap_or(Vec3::ZERO);
    Some(Drag {
        handle,
        bone: None,
        center,
        axis,
        start,
        start_vector,
        originals: Vec::new(),
        model: None,
        obstacles: Vec::new(),
        amount: 0.0,
        symmetric: false,
        free: None,
        region: Some(region),
    })
}

fn begin_drag(state: &crate::state::StudioState, handle: Handle, gizmo: &Gizmo, view: &View, pointer: egui::Pos2) -> Option<Drag> {
    if let Some(region) = selected_region(state) {
        return begin_region_drag(region, handle, gizmo, view, pointer);
    }
    let originals: Vec<Original> = top_level_parts(state)
        .into_iter()
        .map(|part| {
            let (cframe, size, pivot) = part.read(|state| (state.cframe, state.size, state.pivot));
            Original { part, cframe, size, pivot }
        })
        .collect();
    if originals.is_empty() {
        return None;
    }
    let (origin, direction) = view.ray(pointer);
    let (center, axis) = match handle {
        Handle::Move { axis, .. } | Handle::Rotate { axis } => (gizmo.center, gizmo.axes[axis]),
        Handle::Scale { axis, .. } => (gizmo.scale_center, gizmo.scale_axes[axis]),
        Handle::Free => (gizmo.center, Vec3::Y),
    };
    let start = axis_parameter(center, axis, origin, direction);
    let start_vector = plane_hit(center, axis, origin, direction).map(|point| point - center).unwrap_or(Vec3::ZERO);
    let model = selected_model(state).map(|model| ModelOriginal {
        pivot: model.pivot(),
        stored_pivot: model.get_property("WorldPivot").ok().and_then(|_| {
            model.primary_part().is_none().then(|| model.pivot())
        }),
        scale: model.scale(),
        extents: model.extents_size().to_vec3(),
        regions: region_originals(&model),
        model,
    });
    let selected: HashSet<Instance> = originals.iter().map(|original| original.part.instance().clone()).collect();
    let obstacles = if matches!(handle, Handle::Move { .. }) && state.modelling.snap_parts {
        workspace_parts(&state.displayed_game())
            .into_iter()
            .filter(|part| part.class_name() != "Union")
            .filter(|part| !selected.contains(part.instance()) && !part.ancestors().any(|ancestor| selected.contains(&ancestor)))
            .map(|part| part.read(|state| corners(&state.cframe, state.size)))
            .collect()
    } else {
        Vec::new()
    };
    Some(Drag { handle, bone: None, center, axis, start, start_vector, originals, model, obstacles, amount: 0.0, symmetric: false, free: None, region: None })
}

fn selected_bone(state: &crate::state::StudioState) -> Option<Bone> {
    match state.selected_instances().as_slice() {
        [single] => Bone::cast(single),
        _ => None,
    }
}

fn begin_bone_drag(state: &crate::state::StudioState, bone: Bone, handle: Handle, gizmo: &Gizmo, view: &View, pointer: egui::Pos2) -> Option<Drag> {
    let (origin, direction) = view.ray(pointer);
    let axis = match handle {
        Handle::Move { axis, .. } | Handle::Rotate { axis } => gizmo.axes[axis],
        Handle::Scale { .. } | Handle::Free => return None,
    };
    let (cframe, transform) = bone.read(|state| (state.cframe, state.transform));
    let posing = state.animation_editor.is_posing(&bone);
    let center = gizmo.center;
    Some(Drag {
        handle,
        bone: Some(BoneDrag { parent: bone_parent_frame(&bone), bone, posing, cframe, transform }),
        center,
        axis,
        start: axis_parameter(center, axis, origin, direction),
        start_vector: plane_hit(center, axis, origin, direction).map(|point| point - center).unwrap_or(Vec3::ZERO),
        originals: Vec::new(),
        model: None,
        obstacles: Vec::new(),
        amount: 0.0,
        symmetric: false,
        free: None,
        region: None,
    })
}

fn update_bone_drag(drag: &mut Drag, modelling: &ModellingState, view: &View, pointer: egui::Pos2) -> bool {
    let Some(bone) = &drag.bone else {
        return false;
    };
    let (origin, direction) = view.ray(pointer);
    match drag.handle {
        Handle::Move { .. } => {
            let raw = axis_parameter(drag.center, drag.axis, origin, direction) - drag.start;
            let amount = snap(raw, modelling.move_snap, modelling.snap_move);
            if amount == drag.amount {
                return false;
            }
            drag.amount = amount;
            bone.apply(Some(drag.axis * amount), None);
            true
        }
        Handle::Rotate { .. } => {
            let Some(point) = plane_hit(drag.center, drag.axis, origin, direction) else {
                return false;
            };
            let current = point - drag.center;
            if current.length_squared() < 1e-6 || drag.start_vector.length_squared() < 1e-6 {
                return false;
            }
            let angle = drag.axis.dot(drag.start_vector.cross(current)).atan2(drag.start_vector.dot(current));
            let degrees = snap(angle.to_degrees(), modelling.rotate_snap, modelling.snap_rotate);
            if degrees == drag.amount {
                return false;
            }
            drag.amount = degrees;
            bone.apply(None, Some(Mat3::from_quat(Quat::from_axis_angle(drag.axis, degrees.to_radians()))));
            true
        }
        Handle::Scale { .. } | Handle::Free => false,
    }
}

fn visible_bones(state: &crate::state::StudioState) -> Vec<Bone> {
    let mut roots: Vec<Instance> = Vec::new();
    let mut push = |instance: Instance| {
        if !roots.iter().any(|root| root == &instance || instance.is_descendant_of(root)) {
            roots.retain(|root| !root.is_descendant_of(&instance));
            roots.push(instance);
        }
    };
    if state.animation_editor.open
        && let Some(model) = state.animation_editor.rig_model()
    {
        push(model.instance().clone());
    }
    for selected in state.selected_instances() {
        let top = selected
            .ancestors()
            .take_while(|ancestor| !ancestor.is_service())
            .filter(|ancestor| ancestor.class_name() == "Model")
            .last()
            .or_else(|| (selected.class_name() == "Model").then(|| selected.clone()))
            .or_else(|| {
                (selected.class_name() == "Bone")
                    .then(|| selected.ancestors().take_while(|ancestor| !ancestor.is_service()).last())
                    .flatten()
            })
            .or_else(|| BasePart::cast(&selected).map(|_| selected.clone()));
        if let Some(top) = top {
            push(top);
        }
    }
    roots.iter().flat_map(|root| root.cached_descendants().iter().filter_map(Bone::cast).collect::<Vec<_>>()).collect()
}

fn pick_bone(bones: &[(Bone, egui::Pos2)], pointer: egui::Pos2) -> Option<Bone> {
    bones
        .iter()
        .map(|(bone, position)| (bone, position.distance(pointer)))
        .filter(|(_, distance)| *distance < BONE_PICK_PIXELS)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(bone, _)| bone.clone())
}

fn paint_bones(painter: &egui::Painter, view: &View, bones: &[(Bone, egui::Pos2)], selected: Option<&Bone>) {
    for (bone, position) in bones {
        if let Some(parent) = bone.parent().and_then(|parent| Bone::cast(&parent))
            && let Some(from) = view.project(bone_world(&parent).position)
        {
            painter.line_segment([from, *position], egui::Stroke::new(2.0, egui::Color32::from_rgba_unmultiplied(255, 255, 255, 170)));
        }
    }
    for (bone, position) in bones {
        let active = selected.is_some_and(|selected| selected.instance() == bone.instance());
        let fill = if active { ACTIVE_COLOR } else { egui::Color32::from_rgb(235, 235, 245) };
        painter.circle(*position, if active { 6.5 } else { 5.0 }, fill, egui::Stroke::new(1.5, egui::Color32::from_rgb(40, 40, 60)));
    }
}

fn begin_free_drag(state: &crate::state::StudioState, grab: Vec3) -> Option<Drag> {
    let originals: Vec<Original> = top_level_parts(state)
        .into_iter()
        .filter(|part| !part.locked())
        .map(|part| {
            let (cframe, size, pivot) = part.read(|state| (state.cframe, state.size, state.pivot));
            Original { part, cframe, size, pivot }
        })
        .collect();
    if originals.is_empty() {
        return None;
    }
    let (low, high) = originals
        .iter()
        .flat_map(|original| corners(&original.cframe, original.size))
        .fold((Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY)), |(low, high), point| (low.min(point), high.max(point)));
    let start_center = (low + high) * 0.5;
    let model = selected_model(state).map(|model| ModelOriginal {
        pivot: model.pivot(),
        stored_pivot: model.primary_part().is_none().then(|| model.pivot()),
        scale: model.scale(),
        extents: model.extents_size().to_vec3(),
        regions: region_originals(&model),
        model,
    });
    let excluded = state.selected_instances();
    let chosen: HashSet<Instance> = excluded.iter().cloned().collect();
    let surfaces = workspace_parts(&state.displayed_game())
        .into_iter()
        .filter(|part| !chosen.contains(part.instance()) && !part.ancestors().any(|ancestor| chosen.contains(&ancestor)))
        .collect();
    Some(Drag {
        handle: Handle::Free,
        bone: None,
        center: start_center,
        axis: Vec3::Y,
        start: 0.0,
        start_vector: Vec3::ZERO,
        originals,
        model,
        obstacles: Vec::new(),
        amount: 0.0,
        symmetric: false,
        free: Some(FreeDrag { grab, offset: start_center - grab, half: (high - low) * 0.5, start_center, surfaces, excluded }),
        region: None,
    })
}

fn free_target(free: &FreeDrag, modelling: &ModellingState, view: &View, pointer: egui::Pos2) -> Option<Vec3> {
    let (origin, direction) = view.ray(pointer);
    let filter = RayFilter { instances: free.excluded.clone(), ignore_can_query: true, ..RayFilter::default() };
    let hit = raycast_parts(free.surfaces.iter(), Vector3::from_vec3(origin), Vector3::from_vec3(direction * 10_000.0), &filter);
    let (mut center, normal) = match hit {
        Some(hit) => {
            let normal = hit.normal.to_vec3().normalize_or_zero();
            let extent = free.half.x * normal.x.abs() + free.half.y * normal.y.abs() + free.half.z * normal.z.abs();
            let tangent = free.offset - normal * free.offset.dot(normal);
            (hit.position.to_vec3() + tangent + normal * extent, normal)
        }
        None => {
            let point = plane_hit(free.grab, Vec3::Y, origin, direction)?;
            if point.distance(origin) > 5_000.0 {
                return None;
            }
            (point + free.offset, Vec3::Y)
        }
    };
    for axis in 0..3 {
        if normal[axis].abs() < 0.5 {
            let low = center[axis] - free.half[axis];
            center[axis] = snap(low, modelling.move_snap, modelling.snap_move) + free.half[axis];
        }
    }
    Some(center)
}

fn update_drag(drag: &mut Drag, modelling: &ModellingState, view: &View, pointer: egui::Pos2, symmetric: bool) {
    if drag.region.is_some() {
        update_region_drag(drag, modelling, view, pointer, symmetric);
        return;
    }
    let (origin, direction) = view.ray(pointer);
    match drag.handle {
        Handle::Free => {
            let Some(free) = &drag.free else {
                return;
            };
            let Some(center) = free_target(free, modelling, view, pointer) else {
                return;
            };
            let offset = center - free.start_center;
            drag.amount = offset.length();
            if let Some(model) = &drag.model {
                if model.stored_pivot.is_some() {
                    model.model.set_world_pivot(CFrame::from_parts(model.pivot.position + offset, model.pivot.rotation));
                }
                move_regions(model, |region| CFrame::from_parts(region.position + offset, region.rotation));
            }
            for original in &drag.originals {
                let target = CFrame::from_parts(original.cframe.position + offset, original.cframe.rotation);
                if original.part.cframe() != target {
                    original.part.set_cframe(target);
                }
            }
        }
        Handle::Move { .. } => {
            let raw = axis_parameter(drag.center, drag.axis, origin, direction) - drag.start;
            let mut amount = snap(raw, modelling.move_snap, modelling.snap_move);
            if modelling.snap_parts && !modelling.edit_pivot && !drag.obstacles.is_empty() {
                let threshold = (view.world_per_pixel(drag.center) * SNAP_PIXELS).max(0.15);
                amount = snap_to_parts(drag, raw, threshold).max(f32::MIN);
                if (amount - raw).abs() < 1e-5 {
                    amount = snap(raw, modelling.move_snap, modelling.snap_move);
                }
            }
            if amount == drag.amount {
                return;
            }
            drag.amount = amount;
            let offset = drag.axis * amount;
            if let Some(model) = &drag.model {
                let moved = CFrame::from_parts(model.pivot.position + offset, model.pivot.rotation);
                if modelling.edit_pivot {
                    model.model.set_world_pivot(moved);
                    return;
                }
                if model.stored_pivot.is_some() {
                    model.model.set_world_pivot(moved);
                }
                move_regions(model, |region| CFrame::from_parts(region.position + offset, region.rotation));
            }
            for original in &drag.originals {
                if modelling.edit_pivot {
                    let world = original.cframe * original.pivot;
                    let moved = CFrame::from_parts(world.position + offset, world.rotation);
                    original.part.update(|state| state.pivot = original.cframe.inverse() * moved);
                } else {
                    original.part.set_cframe(CFrame::from_parts(original.cframe.position + offset, original.cframe.rotation));
                }
            }
        }
        Handle::Scale { axis, sign } => {
            let raw = (axis_parameter(drag.center, drag.axis, origin, direction) - drag.start) * sign;
            let amount = snap(raw, modelling.move_snap, modelling.snap_move);
            if amount == drag.amount && symmetric == drag.symmetric {
                return;
            }
            drag.amount = amount;
            drag.symmetric = symmetric;
            let growth = if symmetric { amount * 2.0 } else { amount };
            if let Some(model) = &drag.model {
                let extent = model.extents[axis].max(0.01);
                let factor = ((extent + growth) / extent).max(0.01);
                model.model.scale_to(model.scale * factor);
                return;
            }
            for original in &drag.originals {
                let mut size = original.size.to_vec3();
                let grown = (size[axis] + growth).max(shade_core::instance::parts::MIN_PART_SIZE.max(modelling.move_snap.min(0.05)));
                let delta = grown - size[axis];
                size[axis] = grown;
                let direction = original.cframe.rotation.col(axis);
                let position = if symmetric { original.cframe.position } else { original.cframe.position + direction * sign * delta * 0.5 };
                original.part.set_cframe(CFrame::from_parts(position, original.cframe.rotation));
                let _ = original.part.set_property("Size", Variant::Vector3(Vector3::from_vec3(size)));
            }
        }
        Handle::Rotate { .. } => {
            let Some(point) = plane_hit(drag.center, drag.axis, origin, direction) else {
                return;
            };
            let current = point - drag.center;
            if current.length_squared() < 1e-6 || drag.start_vector.length_squared() < 1e-6 {
                return;
            }
            let angle = drag.axis.dot(drag.start_vector.cross(current)).atan2(drag.start_vector.dot(current));
            let degrees = snap(angle.to_degrees(), modelling.rotate_snap, modelling.snap_rotate);
            if degrees == drag.amount {
                return;
            }
            drag.amount = degrees;
            let rotation = Quat::from_axis_angle(drag.axis, degrees.to_radians());
            let spin = Mat3::from_quat(rotation);
            if let Some(model) = &drag.model {
                let turned = CFrame::from_parts(drag.center + rotation * (model.pivot.position - drag.center), spin * model.pivot.rotation);
                if modelling.edit_pivot {
                    model.model.set_world_pivot(turned);
                    return;
                }
                if model.stored_pivot.is_some() {
                    model.model.set_world_pivot(turned);
                }
                move_regions(model, |region| CFrame::from_parts(drag.center + rotation * (region.position - drag.center), spin * region.rotation).orthonormalize());
            }
            for original in &drag.originals {
                if modelling.edit_pivot {
                    let world = original.cframe * original.pivot;
                    let turned = CFrame::from_parts(drag.center + rotation * (world.position - drag.center), spin * world.rotation);
                    original.part.update(|state| state.pivot = original.cframe.inverse() * turned);
                } else {
                    let position = drag.center + rotation * (original.cframe.position - drag.center);
                    original.part.set_cframe(CFrame::from_parts(position, spin * original.cframe.rotation).orthonormalize());
                }
            }
        }
    }
}

fn finish_drag(context: &mut StudioContext, drag: Drag) {
    if drag.region.is_some() {
        finish_region_drag(context, &drag);
        return;
    }
    if let Some(bone) = &drag.bone {
        let (cframe, transform) = bone.bone.read(|state| (state.cframe, state.transform));
        let instance = bone.bone.instance().clone();
        if !bone.posing && cframe != bone.cframe {
            record_group(context, "move bone", vec![Edit::Property { instance, property: "CFrame", from: Variant::CFrame(bone.cframe), to: Variant::CFrame(cframe) }]);
            context.state.mark_dirty();
        }
        let _ = transform;
        return;
    }
    let mut edits = Vec::new();
    if let Some(model) = &drag.model {
        let instance = model.model.instance().clone();
        if matches!(drag.handle, Handle::Scale { .. }) {
            let scale = model.model.scale();
            if scale != model.scale {
                record_group(context, "scale model", vec![Edit::Property {
                    instance,
                    property: "Scale",
                    from: Variant::Number(model.scale as f64),
                    to: Variant::Number(scale as f64),
                }]);
                context.state.mark_dirty();
            }
            return;
        }
        let pivot = model.model.pivot();
        if pivot != model.pivot && (context.state.modelling.edit_pivot || model.stored_pivot.is_some()) {
            edits.push(Edit::Property { instance, property: "WorldPivot", from: Variant::CFrame(model.pivot), to: Variant::CFrame(pivot) });
        }
        for (layer, region) in &model.regions {
            if let Some(now) = overlap::layer_region(layer)
                && now != *region
            {
                edits.push(Edit::Property { instance: layer.clone(), property: "CFrame", from: Variant::CFrame(*region), to: Variant::CFrame(now) });
            }
        }
    }
    for original in &drag.originals {
        let instance = original.part.instance().clone();
        let (cframe, size, pivot) = original.part.read(|state| (state.cframe, state.size, state.pivot));
        if cframe != original.cframe {
            edits.push(Edit::Property { instance: instance.clone(), property: "CFrame", from: Variant::CFrame(original.cframe), to: Variant::CFrame(cframe) });
        }
        if size != original.size {
            edits.push(Edit::Property { instance: instance.clone(), property: "Size", from: Variant::Vector3(original.size), to: Variant::Vector3(size) });
        }
        if pivot != original.pivot {
            edits.push(Edit::Property { instance, property: "Pivot", from: Variant::CFrame(original.pivot), to: Variant::CFrame(pivot) });
        }
    }
    if edits.is_empty() {
        return;
    }
    let label = match drag.handle {
        Handle::Move { .. } | Handle::Free => "move",
        Handle::Scale { .. } => "resize",
        Handle::Rotate { .. } => "rotate",
    };
    record_group(context, label, edits);
    context.state.mark_dirty();
}

fn pick_hit(context: &StudioContext, view: &View, pointer: egui::Pos2) -> Option<(Instance, Vec3)> {
    let (origin, direction) = view.ray(pointer);
    let hit = raycast(&context.state.displayed_game(), Vector3::from_vec3(origin), Vector3::from_vec3(direction * 10_000.0), &RayFilter { ignore_can_query: true, ..RayFilter::default() })?;
    if hit.part.locked() {
        return None;
    }
    if let Some(bone) = context.state.animation_editor.bone_for_part(&hit.part) {
        return Some((bone.into_instance(), hit.position.to_vec3()));
    }
    Some((selectable_target(&hit.part), hit.position.to_vec3()))
}

fn pick(context: &StudioContext, view: &View, pointer: egui::Pos2) -> Option<Instance> {
    pick_hit(context, view, pointer).map(|(target, _)| target)
}

fn marquee_selection(context: &StudioContext, view: &View, area: egui::Rect) -> Vec<Instance> {
    let mut found: Vec<Instance> = Vec::new();
    for part in workspace_parts(&context.state.displayed_game()) {
        if part.locked() {
            continue;
        }
        let position = part.read(|state| state.cframe.position);
        if view.project(position).is_some_and(|screen| area.contains(screen)) {
            let target = selectable_target(&part);
            if !found.contains(&target) && !target.is_identity_locked() {
                found.push(target);
            }
        }
    }
    found
}

pub fn viewport(ui: &mut egui::Ui, context: &mut StudioContext, response: &egui::Response, actions: &mut Vec<Action>) {
    let Some(camera) = context.state.data_model().and_then(|game| game.current_camera()) else {
        return;
    };
    let view = View::new(&camera, response.rect);
    let painter = ui.painter_at(response.rect);
    let editing = !context.state.is_playing();
    let tool = if editing { context.state.modelling.tool } else { Tool::Select };
    let gizmo = gizmo(&context.state, &view);
    let bone_selected = selected_bone(&context.state);
    let shapes = match (&bone_selected, tool) {
        (Some(_), Tool::Scale) => Vec::new(),
        _ => gizmo.as_ref().map(|gizmo| handle_shapes(tool, gizmo, &view)).unwrap_or_default(),
    };
    let bones: Vec<(Bone, egui::Pos2)> = if editing {
        visible_bones(&context.state).into_iter().filter_map(|bone| view.project(bone_world(&bone).position).map(|position| (bone, position))).collect()
    } else {
        Vec::new()
    };
    let pointer = response.hover_pos().or_else(|| ui.ctx().pointer_interact_pos());
    let modifiers = ui.input(|input| input.modifiers);
    let hovered = if context.state.modelling.drag.is_none() { pointer.and_then(|pointer| hovered_handle(&shapes, pointer)) } else { None };
    let gui_blocked = shade_core::gui::input::pointer_blocked() || context.state.gui_editor.capturing;

    if response.drag_started_by(egui::PointerButton::Primary)
        && let Some(press) = ui.input(|input| input.pointer.press_origin())
        && (!gui_blocked || hovered_handle(&shapes, press).is_some())
    {
        let handle = hovered_handle(&shapes, press);
        let grabbed = if handle.is_none() && editing && context.state.picking.is_none() && !context.state.modelling.edit_pivot {
            pick_hit(context, &view, press)
        } else {
            None
        };
        let grabbed = if pick_bone(&bones, press).is_some() { None } else { grabbed };
        match (handle, gizmo.as_ref(), grabbed) {
            (Some(handle), Some(gizmo), _) if bone_selected.is_some() => {
                context.state.modelling.drag = bone_selected.clone().and_then(|bone| begin_bone_drag(&context.state, bone, handle, gizmo, &view, press));
            }
            (Some(handle), Some(gizmo), _) => context.state.modelling.drag = begin_drag(&context.state, handle, gizmo, &view, press),
            (None, _, Some((target, grab))) => {
                if !context.state.is_selected(&target) {
                    if modifiers.command || modifiers.shift {
                        context.state.toggle_selected(target.clone());
                    } else {
                        context.state.select(Some(target.clone()));
                    }
                    actions.push(Action::Reveal(target));
                }
                context.state.modelling.drag = begin_free_drag(&context.state, grab);
            }
            _ if editing => context.state.modelling.marquee = Some(press),
            _ => {}
        }
    }
    if let (Some(pointer), Some(mut drag)) = (pointer, context.state.modelling.drag.take()) {
        if drag.bone.is_some() {
            if update_bone_drag(&mut drag, &context.state.modelling, &view, pointer) && drag.bone.as_ref().is_some_and(|bone| bone.posing) {
                context.state.animation_editor.pose_current();
            }
        } else {
            let symmetric = ui.input(|input| input.modifiers.command);
            update_drag(&mut drag, &context.state.modelling, &view, pointer, symmetric);
        }
        context.state.status = match drag.handle {
            Handle::Rotate { .. } => format!("Rotate {:.1}°", drag.amount),
            Handle::Scale { .. } if drag.symmetric => format!("Resize {:+.2} studs on both sides", drag.amount),
            Handle::Scale { .. } => format!("Resize {:+.2} studs (hold Ctrl for both sides)", drag.amount),
            Handle::Move { .. } => format!("Move {:+.2} studs", drag.amount),
            Handle::Free => format!("Drag {:.2} studs", drag.amount),
        };
        if let Some(bone) = &drag.bone {
            context.state.status = format!("{} {}", if bone.posing { "Posing" } else { "Bone offset" }, context.state.status);
        }
        context.state.modelling.drag = Some(drag);
    }
    if let (Some(start), Some(pointer)) = (context.state.modelling.marquee, pointer) {
        let area = egui::Rect::from_two_pos(start, pointer);
        if area.width().max(area.height()) > MARQUEE_THRESHOLD {
            let fill = ui.visuals().selection.bg_fill.gamma_multiply(0.25);
            painter.rect(area, 0.0, fill, egui::Stroke::new(1.0, ui.visuals().selection.stroke.color), egui::StrokeKind::Inside);
        }
    }
    if response.drag_stopped_by(egui::PointerButton::Primary) {
        if let Some(drag) = context.state.modelling.drag.take() {
            finish_drag(context, drag);
        }
        if let (Some(start), Some(pointer)) = (context.state.modelling.marquee.take(), pointer) {
            let area = egui::Rect::from_two_pos(start, pointer);
            if area.width().max(area.height()) > MARQUEE_THRESHOLD {
                let found = marquee_selection(context, &view, area);
                if let Some(last) = found.last() {
                    actions.push(Action::Reveal(last.clone()));
                }
                actions.push(Action::SelectMany(found, modifiers.command || modifiers.shift));
            }
        }
    }
    if response.clicked_by(egui::PointerButton::Primary)
        && !gui_blocked
        && (editing || context.state.picking.is_some())
        && let Some(pointer) = response.interact_pointer_pos()
        && hovered_handle(&shapes, pointer).is_none()
    {
        let hit = pick_bone(&bones, pointer).map(ClassHandle::into_instance).or_else(|| pick(context, &view, pointer));
        match (context.state.picking.is_some(), hit) {
            (true, Some(target)) => actions.push(Action::FinishPick(target)),
            (true, None) => actions.push(Action::CancelPick),
            (false, Some(target)) if modifiers.command || modifiers.shift => {
                actions.push(Action::ToggleSelect(target.clone()));
                actions.push(Action::Reveal(target));
            }
            (false, Some(target)) => {
                actions.push(Action::Select(Some(target.clone())));
                actions.push(Action::Reveal(target));
            }
            (false, None) if !(modifiers.command || modifiers.shift) => actions.push(Action::Select(None)),
            _ => {}
        }
    }
    let active = context.state.modelling.drag.as_ref().map(|drag| drag.handle);
    let refreshed: Vec<(Bone, egui::Pos2)> = bones.iter().filter_map(|(bone, _)| view.project(bone_world(bone).position).map(|position| (bone.clone(), position))).collect();
    paint_bones(&painter, &view, &refreshed, bone_selected.as_ref());
    paint(&painter, &shapes, hovered, active);
    if editing
        && context.state.modelling.edit_pivot
        && let Some(gizmo) = &gizmo
        && let Some(center) = view.project(gizmo.center)
    {
        painter.circle(center, 6.0, egui::Color32::WHITE, egui::Stroke::new(2.0, egui::Color32::BLACK));
    }
}

pub fn shortcuts(ctx: &egui::Context, actions: &mut Vec<Action>) {
    use egui::{Key, KeyboardShortcut, Modifiers};
    for (key, tool) in [(Key::Num1, Tool::Select), (Key::Num2, Tool::Move), (Key::Num3, Tool::Scale), (Key::Num4, Tool::Rotate)] {
        if ctx.input_mut(|input| input.consume_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND, key))) {
            actions.push(Action::Modelling(Command::SetTool(tool)));
        }
    }
    if ctx.input_mut(|input| input.consume_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND, Key::L))) {
        actions.push(Action::Modelling(Command::ToggleSpace));
    }
}

pub fn apply_command(context: &mut StudioContext, command: Command) {
    let modelling = &mut context.state.modelling;
    match command {
        Command::SetTool(tool) => {
            modelling.tool = tool;
            context.state.status = format!("{} tool", tool.label());
        }
        Command::SetSpace(space) => modelling.space = space,
        Command::ToggleSpace => {
            modelling.space = if modelling.space == Space::World { Space::Local } else { Space::World };
            context.state.status = format!("{:?} space", modelling.space);
        }
        Command::SetMoveSnap(step) => modelling.move_snap = step.clamp(0.001, 1000.0),
        Command::SetSnapMove(enabled) => modelling.snap_move = enabled,
        Command::SetRotateSnap(step) => modelling.rotate_snap = step.clamp(0.01, 180.0),
        Command::SetSnapRotate(enabled) => modelling.snap_rotate = enabled,
        Command::SetEditPivot(enabled) => modelling.edit_pivot = enabled,
        Command::SetSnapParts(enabled) => modelling.snap_parts = enabled,
        Command::ResetPivot => {
            let edits: Vec<Edit> = top_level_parts(&context.state)
                .into_iter()
                .filter_map(|part| {
                    let pivot = part.read(|state| state.pivot);
                    (pivot != CFrame::IDENTITY).then(|| {
                        part.update(|state| state.pivot = CFrame::IDENTITY);
                        Edit::Property {
                            instance: part.instance().clone(),
                            property: "Pivot",
                            from: Variant::CFrame(pivot),
                            to: Variant::CFrame(CFrame::IDENTITY),
                        }
                    })
                })
                .collect();
            if !edits.is_empty() {
                record_group(context, "reset pivot", edits);
                context.state.mark_dirty();
            }
        }
        Command::Union => union_selection(context),
        Command::Ununion => ununion_selection(context),
    }
}

fn union_selection(context: &mut StudioContext) {
    let sources: Vec<BasePart> = top_level_parts(&context.state).into_iter().filter(|part| !part.is_identity_locked()).collect();
    if sources.len() < 2 {
        context.state.status = String::from("Select at least two parts to union");
        return;
    }
    let parents: Vec<(Option<Instance>, Option<usize>)> = sources.iter().map(|part| (part.parent(), part.instance().child_index())).collect();
    match create_union(&sources) {
        Ok(union) => {
            let mut edits = vec![Edit::parent(union.instance(), None, None)];
            for (source, (parent, index)) in sources.iter().zip(parents) {
                edits.push(Edit::parent(source.instance(), parent, index));
            }
            record_group(context, "union", edits);
            context.state.status = format!("Unioned {} parts", sources.len());
            context.state.select(Some(union.instance().clone()));
            context.state.mark_dirty();
        }
        Err(error) => context.state.status = error.to_string(),
    }
}

fn ununion_selection(context: &mut StudioContext) {
    let unions: Vec<Union> = context.state.selected_instances().iter().filter_map(Union::cast).collect();
    if unions.is_empty() {
        context.state.status = String::from("Select a Union to separate");
        return;
    }
    let mut edits = Vec::new();
    let mut released = Vec::new();
    for union in unions {
        let parent = union.parent();
        let union_index = union.instance().child_index();
        let inside: Vec<Instance> = union.instance().children();
        match separate_union(&union) {
            Ok(sources) => {
                for source in &sources {
                    let index = inside.iter().position(|child| child == source.instance());
                    edits.push(Edit::parent(source.instance(), Some(union.instance().clone()), index));
                }
                edits.push(Edit::parent(union.instance(), parent, union_index));
                released.extend(sources.into_iter().map(ClassHandle::into_instance));
            }
            Err(error) => context.state.status = error.to_string(),
        }
    }
    if !edits.is_empty() {
        let count = released.len();
        record_group(context, "separate", edits);
        context.state.select_many(released, false);
        context.state.status = format!("Separated into {count} parts");
        context.state.mark_dirty();
    }
}
