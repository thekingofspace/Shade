use bevy::math::{Mat2, Vec2};
use bevy_egui::egui;
use shade_core::datatypes::{UDim, UDim2};
use shade_core::gui::input::HitEntry;
use shade_core::gui::layout::{EditBasis, edit_basis};
use shade_core::instance::gui::{GuiObjectState, is_gui_object};
use shade_core::instance::{Instance, Variant};

use crate::history::Edit;
use crate::ui::icons::{self, Icon};
use crate::ui::{Action, StudioContext, record_group};

const HANDLE_SIZE: f32 = 7.0;
const HANDLE_REACH: f32 = 7.0;
const ROTATE_OFFSET: f32 = 24.0;
const ROTATE_RADIUS: f32 = 10.0;
const ROTATE_SNAP: f32 = 15.0;
const MOVE_SNAP: f32 = 8.0;
const NUDGE: f32 = 1.0;
const NUDGE_FAST: f32 = 10.0;
const OUTLINE: egui::Color32 = egui::Color32::from_rgb(64, 160, 255);
const HOVER: egui::Color32 = egui::Color32::from_rgb(150, 205, 255);

#[derive(Clone, Copy, Debug, PartialEq)]
enum Grip {
    Move,
    Resize { x: i8, y: i8 },
    Rotate,
}

const GRIPS: [(i8, i8); 8] = [(-1, -1), (0, -1), (1, -1), (1, 0), (1, 1), (0, 1), (-1, 1), (-1, 0)];

pub struct GuiDrag {
    instance: Instance,
    grip: Grip,
    start: Vec2,
    position: UDim2,
    size: UDim2,
    pixel_size: Vec2,
    basis: EditBasis,
    anchor: Vec2,
    own_rotation: f32,
    absolute_rotation: f32,
    center: Vec2,
}

#[derive(Default)]
pub struct GuiEditor {
    pub drag: Option<GuiDrag>,
    pub capturing: bool,
}

struct View {
    origin: egui::Pos2,
    zoom: f32,
}

impl View {
    fn to_gui(&self, point: egui::Pos2) -> Vec2 {
        Vec2::new((point.x - self.origin.x) * self.zoom, (point.y - self.origin.y) * self.zoom)
    }

    fn to_screen(&self, point: Vec2) -> egui::Pos2 {
        egui::pos2(self.origin.x + point.x / self.zoom, self.origin.y + point.y / self.zoom)
    }
}

fn editable(instance: &Instance) -> bool {
    is_gui_object(instance) && !instance.is_destroyed() && !instance.ancestors().any(|ancestor| ancestor.class_name() == "PluginGUI")
}

fn pickable(instance: &Instance) -> bool {
    if !editable(instance) {
        return false;
    }
    instance
        .with_state(|state: &GuiObjectState| {
            state.background_transparency < 1.0
                || (instance.class_name() == "TextLabel" && !state.text.is_empty() && state.text_transparency < 1.0)
                || (instance.class_name() == "ImageLabel" && !state.image.is_empty() && state.image_transparency < 1.0)
                || instance.class_name() == "ViewportFrame"
                || (instance.class_name() == "EffectMedium2D" && !state.medium_shader.is_empty() && state.medium_transparency < 1.0)
        })
        .unwrap_or(false)
}

fn corners(entry: &HitEntry) -> [Vec2; 4] {
    let transform = entry.inverse.inverse();
    let size = entry.size;
    [Vec2::ZERO, Vec2::new(size.x, 0.0), size, Vec2::new(0.0, size.y)].map(|corner| transform.transform_point2(corner))
}

fn grip_point(entry: &HitEntry, x: i8, y: i8) -> Vec2 {
    let local = Vec2::new((x as f32 + 1.0) * 0.5 * entry.size.x, (y as f32 + 1.0) * 0.5 * entry.size.y);
    entry.inverse.inverse().transform_point2(local)
}

fn rotate_handle(entry: &HitEntry, view: &View) -> (egui::Pos2, egui::Pos2) {
    let top = view.to_screen(grip_point(entry, 0, -1));
    let up = entry.inverse.inverse().transform_vector2(Vec2::NEG_Y).normalize_or(Vec2::NEG_Y);
    (top, top + egui::vec2(up.x, up.y) * ROTATE_OFFSET)
}

fn grip_at(entry: &HitEntry, view: &View, pointer: egui::Pos2) -> Option<Grip> {
    if rotate_handle(entry, view).1.distance(pointer) <= ROTATE_RADIUS + 2.0 {
        return Some(Grip::Rotate);
    }
    for (x, y) in GRIPS {
        if view.to_screen(grip_point(entry, x, y)).distance(pointer) <= HANDLE_REACH {
            return Some(Grip::Resize { x, y });
        }
    }
    entry.contains(view.to_gui(pointer)).then_some(Grip::Move)
}

fn adjust(start: UDim, delta: f32, basis: f32, unit: f32) -> UDim {
    if start.offset == 0.0 && start.scale != 0.0 && basis > 0.0 {
        UDim::new(((start.scale + delta / basis) * 1000.0).round() / 1000.0, 0.0)
    } else {
        UDim::new(start.scale, (start.offset + delta / unit.max(1e-4)).round())
    }
}

fn begin(instance: &Instance, grip: Grip, start: Vec2, center: Vec2) -> Option<GuiDrag> {
    let state = instance.with_state(|state: &GuiObjectState| state.clone())?;
    Some(GuiDrag {
        instance: instance.clone(),
        grip,
        start,
        position: state.position,
        size: state.size,
        pixel_size: Vec2::new(state.computed.size.x, state.computed.size.y),
        basis: edit_basis(instance),
        anchor: Vec2::new(state.anchor_point.x, state.anchor_point.y),
        own_rotation: state.rotation,
        absolute_rotation: state.computed.rotation,
        center,
    })
}

fn rotate(vector: Vec2, degrees: f32) -> Vec2 {
    Mat2::from_angle(degrees.to_radians()) * vector
}

fn shift_position(position: UDim2, shift: Vec2, basis: &EditBasis) -> UDim2 {
    UDim2::new(adjust(position.x, shift.x, basis.area.x, basis.parent_scale), adjust(position.y, shift.y, basis.area.y, basis.parent_scale))
}

fn resized(drag: &GuiDrag, x: i8, y: i8, delta: Vec2, snap: bool) -> (UDim2, UDim2) {
    let local = rotate(delta, -drag.absolute_rotation);
    let mut grow = Vec2::new(x as f32 * local.x, y as f32 * local.y);
    if snap {
        grow = (grow / MOVE_SNAP).round() * MOVE_SNAP;
    }
    grow = grow.max(-drag.pixel_size);
    let center = rotate(Vec2::new(x as f32 * grow.x, y as f32 * grow.y) * 0.5, drag.own_rotation);
    let shift = center + (drag.anchor - Vec2::splat(0.5)) * grow;
    let own = drag.basis.own_scale.max(1e-4);
    let unit = drag.basis.parent_scale;
    let size = UDim2::new(
        if x != 0 { adjust(drag.size.x, grow.x / own, drag.basis.size_basis.x, unit) } else { drag.size.x },
        if y != 0 { adjust(drag.size.y, grow.y / own, drag.basis.size_basis.y, unit) } else { drag.size.y },
    );
    (size, shift_position(drag.position, shift, &drag.basis))
}

fn rotated(drag: &GuiDrag, pointer: Vec2, snap: bool) -> f32 {
    let from = drag.start - drag.center;
    let to = pointer - drag.center;
    let turn = if from.length_squared() < 1.0 || to.length_squared() < 1.0 { 0.0 } else { from.perp_dot(to).atan2(from.dot(to)).to_degrees() };
    let rotation = drag.own_rotation + turn;
    if snap { (rotation / ROTATE_SNAP).round() * ROTATE_SNAP } else { (rotation * 10.0).round() / 10.0 }
}

fn update(drag: &GuiDrag, pointer: Vec2, snap: bool, fine: bool) {
    let delta = pointer - drag.start;
    let parent_rotation = drag.absolute_rotation - drag.own_rotation;
    match drag.grip {
        Grip::Move => {
            let mut moved = rotate(delta, -parent_rotation);
            if snap {
                moved = (moved / MOVE_SNAP).round() * MOVE_SNAP;
            }
            let _ = drag.instance.set_property("Position", Variant::UDim2(shift_position(drag.position, moved, &drag.basis)));
        }
        Grip::Resize { x, y } => {
            let (size, position) = resized(drag, x, y, delta, snap);
            let _ = drag.instance.set_property("Size", Variant::UDim2(size));
            let _ = drag.instance.set_property("Position", Variant::UDim2(position));
        }
        Grip::Rotate => {
            let _ = drag.instance.set_property("Rotation", Variant::Number(rotated(drag, pointer, fine) as f64));
        }
    }
}

fn finish(context: &mut StudioContext, drag: GuiDrag) {
    let state = drag.instance.with_state(|state: &GuiObjectState| (state.position, state.size, state.rotation));
    let Some((position, size, rotation)) = state else {
        return;
    };
    let mut edits = Vec::new();
    if position != drag.position {
        edits.push(Edit::Property { instance: drag.instance.clone(), property: "Position", from: Variant::UDim2(drag.position), to: Variant::UDim2(position) });
    }
    if size != drag.size {
        edits.push(Edit::Property { instance: drag.instance.clone(), property: "Size", from: Variant::UDim2(drag.size), to: Variant::UDim2(size) });
    }
    if rotation != drag.own_rotation {
        edits.push(Edit::Property { instance: drag.instance.clone(), property: "Rotation", from: Variant::Number(drag.own_rotation as f64), to: Variant::Number(rotation as f64) });
    }
    if !edits.is_empty() {
        let label = match drag.grip {
            Grip::Move => "move GUI",
            Grip::Resize { .. } => "resize GUI",
            Grip::Rotate => "rotate GUI",
        };
        record_group(context, label, edits);
        context.state.mark_dirty();
    }
}

fn center_of(entry: &HitEntry) -> Vec2 {
    entry.inverse.inverse().transform_point2(entry.size * 0.5)
}

fn resize_cursor(x: i8, y: i8, rotation: f32) -> egui::CursorIcon {
    let direction = rotate(Vec2::new(x as f32, y as f32), rotation);
    let angle = direction.y.atan2(direction.x).to_degrees().rem_euclid(180.0);
    match ((angle + 22.5) / 45.0).floor() as i32 % 4 {
        0 => egui::CursorIcon::ResizeHorizontal,
        1 => egui::CursorIcon::ResizeNwSe,
        2 => egui::CursorIcon::ResizeVertical,
        _ => egui::CursorIcon::ResizeNeSw,
    }
}

fn paint_rotate_handle(painter: &egui::Painter, entry: &HitEntry, view: &View, hot: bool) {
    let (top, handle) = rotate_handle(entry, view);
    painter.line_segment([top, handle], egui::Stroke::new(1.0, OUTLINE));
    painter.circle_filled(handle, ROTATE_RADIUS, if hot { OUTLINE } else { egui::Color32::WHITE });
    painter.circle_stroke(handle, ROTATE_RADIUS, egui::Stroke::new(1.0, OUTLINE));
    let glyph = egui::Rect::from_center_size(handle, egui::Vec2::splat(ROTATE_RADIUS * 1.5));
    icons::paint(painter, glyph, Icon::RotateHandle, if hot { egui::Color32::WHITE } else { OUTLINE });
}

fn outline(painter: &egui::Painter, view: &View, entry: &HitEntry, color: egui::Color32, width: f32) {
    let points: Vec<egui::Pos2> = corners(entry).into_iter().map(|corner| view.to_screen(corner)).collect();
    painter.add(egui::Shape::closed_line(points, egui::Stroke::new(width, color)));
}

fn nudge(ui: &egui::Ui, instance: &Instance, actions: &mut Vec<Action>) {
    if ui.ctx().egui_wants_keyboard_input() {
        return;
    }
    let (fast, arrows) = ui.input(|input| {
        let step = |key: egui::Key| input.key_pressed(key) as i32 as f32;
        (input.modifiers.shift, Vec2::new(step(egui::Key::ArrowRight) - step(egui::Key::ArrowLeft), step(egui::Key::ArrowDown) - step(egui::Key::ArrowUp)))
    });
    if arrows == Vec2::ZERO {
        return;
    }
    let Some(state) = instance.with_state(|state: &GuiObjectState| state.clone()) else {
        return;
    };
    let amount = arrows * if fast { NUDGE_FAST } else { NUDGE };
    let moved = rotate(amount, -(state.computed.rotation - state.rotation));
    let position = shift_position(state.position, moved, &edit_basis(instance));
    actions.push(Action::SetProperty { instance: instance.clone(), property: "Position", value: Variant::UDim2(position) });
}

pub fn viewport(ui: &mut egui::Ui, context: &mut StudioContext, response: &egui::Response, zoom: f32, actions: &mut Vec<Action>) {
    context.state.gui_editor.capturing = false;
    if context.state.is_playing() || context.state.picking.is_some() || context.state.asset_picking.is_some() {
        context.state.gui_editor.drag = None;
        return;
    }
    let view = View { origin: response.rect.min, zoom };
    let painter = ui.painter_at(response.rect);
    let pointer = response.hover_pos().or_else(|| ui.ctx().pointer_interact_pos());
    let selected = context.state.selection.clone().filter(editable);
    let selected_entry = selected.as_ref().and_then(shade_core::gui::input::entry_for);
    let picked = pointer
        .filter(|pointer| response.rect.contains(*pointer))
        .and_then(|pointer| shade_core::gui::input::hits_at(view.to_gui(pointer)).into_iter().find(|entry| pickable(&entry.instance)));
    let grip = match (&selected_entry, pointer) {
        (Some(entry), Some(pointer)) => grip_at(entry, &view, pointer),
        _ => None,
    };
    if response.drag_started_by(egui::PointerButton::Primary)
        && let Some(press) = ui.input(|input| input.pointer.press_origin())
    {
        let press_grip = selected_entry.as_ref().and_then(|entry| grip_at(entry, &view, press));
        let target = match press_grip {
            Some(grip) => selected.clone().map(|instance| (instance, grip)),
            None => shade_core::gui::input::hits_at(view.to_gui(press))
                .into_iter()
                .find(|entry| pickable(&entry.instance))
                .map(|entry| (entry.instance, Grip::Move)),
        };
        if let Some((instance, grip)) = target {
            if selected.as_ref() != Some(&instance) {
                actions.push(Action::Select(Some(instance.clone())));
                actions.push(Action::Reveal(instance.clone()));
            }
            let center = shade_core::gui::input::entry_for(&instance).map(|entry| center_of(&entry)).unwrap_or_else(|| view.to_gui(press));
            context.state.gui_editor.drag = begin(&instance, grip, view.to_gui(press), center);
        }
    }
    let (snap, fine) = ui.input(|input| (input.modifiers.command, input.modifiers.shift));
    if let (Some(drag), Some(pointer)) = (&context.state.gui_editor.drag, pointer) {
        update(drag, view.to_gui(pointer), snap, fine);
        let name = drag.instance.name();
        context.state.status = match drag.grip {
            Grip::Move => format!("Move {name} (hold Ctrl to snap to 8 px)"),
            Grip::Resize { .. } => format!("Resize {name} (hold Ctrl to snap to 8 px)"),
            Grip::Rotate => format!("Rotate {name} to {:.1}\u{b0} (hold Shift to snap to 15\u{b0})", drag.instance.with_state(|state: &GuiObjectState| state.rotation).unwrap_or_default()),
        };
    }
    if response.drag_stopped_by(egui::PointerButton::Primary)
        && let Some(drag) = context.state.gui_editor.drag.take()
    {
        finish(context, drag);
    }
    if response.clicked_by(egui::PointerButton::Primary)
        && grip.is_none()
        && let Some(entry) = &picked
        && selected.as_ref() != Some(&entry.instance)
    {
        actions.push(Action::Select(Some(entry.instance.clone())));
        actions.push(Action::Reveal(entry.instance.clone()));
    }
    let dragging = context.state.gui_editor.drag.is_some();
    context.state.gui_editor.capturing = dragging || grip.is_some() || picked.is_some();
    if let Some(entry) = picked.as_ref().filter(|entry| selected.as_ref() != Some(&entry.instance)) {
        if !dragging {
            outline(&painter, &view, entry, HOVER, 1.0);
        }
    }
    if let Some(instance) = &selected {
        if let Some(entry) = shade_core::gui::input::entry_for(instance) {
            outline(&painter, &view, &entry, OUTLINE, 1.5);
            let rotating = context.state.gui_editor.drag.as_ref().is_some_and(|drag| drag.grip == Grip::Rotate);
            paint_rotate_handle(&painter, &entry, &view, rotating || grip == Some(Grip::Rotate));
            for (x, y) in GRIPS {
                let center = view.to_screen(grip_point(&entry, x, y));
                let hot = grip == Some(Grip::Resize { x, y });
                let rect = egui::Rect::from_center_size(center, egui::vec2(HANDLE_SIZE, HANDLE_SIZE));
                painter.rect_filled(rect, 1.0, if hot { OUTLINE } else { egui::Color32::WHITE });
                painter.rect_stroke(rect, 1.0, egui::Stroke::new(1.0, OUTLINE), egui::StrokeKind::Middle);
            }
        }
        if !dragging {
            nudge(ui, instance, actions);
        }
    }
    let active = context.state.gui_editor.drag.as_ref().map(|drag| (drag.grip, drag.absolute_rotation));
    let rotation = selected.as_ref().and_then(|instance| instance.with_state(|state: &GuiObjectState| state.computed.rotation)).unwrap_or_default();
    match active.map(|(grip, _)| grip).or(grip).or(picked.as_ref().map(|_| Grip::Move)) {
        Some(Grip::Resize { x, y }) => ui.ctx().set_cursor_icon(resize_cursor(x, y, active.map_or(rotation, |(_, rotation)| rotation))),
        Some(Grip::Rotate) => ui.ctx().set_cursor_icon(if dragging { egui::CursorIcon::Grabbing } else { egui::CursorIcon::Grab }),
        Some(Grip::Move) if dragging || grip.is_some() => ui.ctx().set_cursor_icon(egui::CursorIcon::Move),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame() -> Instance {
        let frame = Instance::new("Frame").unwrap();
        frame.set_property("Size", Variant::UDim2(UDim2::from_offset(100.0, 50.0))).unwrap();
        frame.set_property("Position", Variant::UDim2(UDim2::new(UDim::new(0.5, 0.0), UDim::new(0.0, 20.0)))).unwrap();
        frame.set_property("AnchorPoint", Variant::Vector2(shade_core::datatypes::Vector2::new(0.5, 0.0))).unwrap();
        frame
    }

    fn basis(parent_scale: f32, own_scale: f32) -> EditBasis {
        EditBasis { area: Vec2::new(800.0, 600.0), size_basis: Vec2::new(800.0, 600.0), parent_scale, own_scale }
    }

    fn drag(instance: &Instance, grip: Grip) -> GuiDrag {
        GuiDrag {
            instance: instance.clone(),
            grip,
            start: Vec2::ZERO,
            position: UDim2::new(UDim::new(0.5, 0.0), UDim::new(0.0, 20.0)),
            size: UDim2::from_offset(100.0, 50.0),
            pixel_size: Vec2::new(100.0, 50.0),
            basis: basis(1.0, 1.0),
            anchor: Vec2::new(0.5, 0.0),
            own_rotation: 0.0,
            absolute_rotation: 0.0,
            center: Vec2::new(400.0, 45.0),
        }
    }

    #[test]
    fn dragging_moves_and_resizes_against_the_anchor() {
        let instance = frame();
        update(&drag(&instance, Grip::Move), Vec2::new(80.0, 10.0), false, false);
        assert_eq!(instance.get_property("Position").unwrap(), Variant::UDim2(UDim2::new(UDim::new(0.6, 0.0), UDim::new(0.0, 30.0))));
        let instance = frame();
        update(&drag(&instance, Grip::Resize { x: 1, y: 0 }), Vec2::new(40.0, 99.0), false, false);
        assert_eq!(instance.get_property("Size").unwrap(), Variant::UDim2(UDim2::from_offset(140.0, 50.0)));
        assert_eq!(instance.get_property("Position").unwrap(), Variant::UDim2(UDim2::new(UDim::new(0.525, 0.0), UDim::new(0.0, 20.0))));
        let instance = frame();
        update(&drag(&instance, Grip::Resize { x: -1, y: 1 }), Vec2::new(20.0, 10.0), true, false);
        assert_eq!(instance.get_property("Size").unwrap(), Variant::UDim2(UDim2::from_offset(76.0, 58.0)));
    }

    fn pixels(udim: UDim, length: f32, unit: f32) -> f32 {
        udim.scale * length + udim.offset * unit
    }

    fn corners(position: UDim2, size: UDim2, anchor: Vec2, rotation: f32, basis: &EditBasis) -> [Vec2; 4] {
        let size = Vec2::new(pixels(size.x, basis.size_basis.x, basis.parent_scale), pixels(size.y, basis.size_basis.y, basis.parent_scale)) * basis.own_scale;
        let position = Vec2::new(pixels(position.x, basis.area.x, basis.parent_scale), pixels(position.y, basis.area.y, basis.parent_scale));
        let center = position - anchor * size + size * 0.5;
        [Vec2::new(-0.5, -0.5), Vec2::new(0.5, -0.5), Vec2::new(0.5, 0.5), Vec2::new(-0.5, 0.5)].map(|corner| center + rotate(corner * size, rotation))
    }

    fn rotated_drag(instance: &Instance, grip: Grip, anchor: Vec2, own: f32, parent: f32, basis: EditBasis) -> GuiDrag {
        let position = UDim2::new(UDim::new(0.0, 300.0), UDim::new(0.25, 40.0));
        let size = UDim2::new(UDim::new(0.0, 120.0), UDim::new(0.1, 0.0));
        instance.set_property("Position", Variant::UDim2(position)).unwrap();
        instance.set_property("Size", Variant::UDim2(size)).unwrap();
        let pixel_size = Vec2::new(pixels(size.x, basis.size_basis.x, basis.parent_scale), pixels(size.y, basis.size_basis.y, basis.parent_scale)) * basis.own_scale;
        GuiDrag {
            instance: instance.clone(),
            grip,
            start: Vec2::ZERO,
            position,
            size,
            pixel_size,
            basis,
            anchor,
            own_rotation: own,
            absolute_rotation: own + parent,
            center: Vec2::ZERO,
        }
    }

    fn current(instance: &Instance) -> (UDim2, UDim2) {
        match (instance.get_property("Position").unwrap(), instance.get_property("Size").unwrap()) {
            (Variant::UDim2(position), Variant::UDim2(size)) => (position, size),
            other => panic!("{other:?}"),
        }
    }

    fn assert_near(a: Vec2, b: Vec2, tolerance: f32, what: &str) {
        assert!(a.distance(b) <= tolerance, "{what}: {a} vs {b}");
    }

    #[test]
    fn resizing_a_rotated_frame_keeps_the_opposite_side_fixed() {
        for (own, parent, anchor, scales) in [
            (30.0, 0.0, Vec2::splat(0.5), (1.0, 1.0)),
            (-65.0, 0.0, Vec2::new(0.0, 1.0), (1.0, 1.0)),
            (40.0, 25.0, Vec2::new(1.0, 0.0), (1.0, 1.0)),
            (120.0, -10.0, Vec2::new(0.25, 0.75), (2.0, 1.5)),
        ] {
            let basis = basis(scales.0, scales.1);
            let tolerance = 1.5 * basis.parent_scale * basis.own_scale.max(1.0);
            for (x, y) in GRIPS {
                let instance = Instance::new("Frame").unwrap();
                let drag = rotated_drag(&instance, Grip::Resize { x, y }, anchor, own, parent, basis);
                let before = corners(drag.position, drag.size, anchor, own, &basis);
                let along = Vec2::new(x as f32 * 36.0, y as f32 * 24.0);
                let sideways = Vec2::new(if x == 0 { 17.0 } else { 0.0 }, if y == 0 { -13.0 } else { 0.0 });
                let pointer = rotate(along + sideways, own + parent);
                update(&drag, pointer, false, false);
                let (position, size) = current(&instance);
                let after = corners(position, size, anchor, own, &basis);
                let grown = Vec2::new(if x != 0 { 36.0 } else { 0.0 }, if y != 0 { 24.0 } else { 0.0 });
                let expected = drag.pixel_size + grown;
                let width = after[0].distance(after[1]);
                let height = after[1].distance(after[2]);
                assert!((width - expected.x).abs() <= tolerance && (height - expected.y).abs() <= tolerance, "grip ({x}, {y}) at {own}°: {width}x{height}, wanted {expected}");
                let opposite = |corner: usize| {
                    let sign = [Vec2::new(-1.0, -1.0), Vec2::new(1.0, -1.0), Vec2::new(1.0, 1.0), Vec2::new(-1.0, 1.0)][corner];
                    (x == 0 || sign.x == -(x as f32)) && (y == 0 || sign.y == -(y as f32))
                };
                for corner in (0..4).filter(|corner| opposite(*corner)) {
                    assert_near(after[corner], before[corner], tolerance, &format!("grip ({x}, {y}) at {own}° in a {parent}° parent moved corner {corner}"));
                }
            }
        }
    }

    #[test]
    fn moving_and_nudging_respect_ui_scale() {
        let instance = frame();
        let mut moving = drag(&instance, Grip::Move);
        moving.position = UDim2::from_offset(10.0, 10.0);
        moving.basis = basis(2.0, 1.0);
        update(&moving, Vec2::new(40.0, -20.0), false, false);
        assert_eq!(instance.get_property("Position").unwrap(), Variant::UDim2(UDim2::from_offset(30.0, 0.0)));
    }

    #[test]
    fn the_rotate_handle_turns_around_the_center_and_snaps_with_shift() {
        let instance = frame();
        let mut turning = drag(&instance, Grip::Rotate);
        turning.start = Vec2::new(400.0, -4.0);
        update(&turning, Vec2::new(449.0, 45.0), false, false);
        assert_eq!(instance.get_property("Rotation").unwrap(), Variant::Number(90.0));
        turning.own_rotation = 10.0;
        let angle = 41.0f32.to_radians();
        update(&turning, Vec2::new(400.0 + 49.0 * angle.sin(), 45.0 - 49.0 * angle.cos()), true, true);
        assert_eq!(instance.get_property("Rotation").unwrap(), Variant::Number(45.0));
        update(&turning, Vec2::new(400.0, 45.0), false, false);
        assert_eq!(instance.get_property("Rotation").unwrap(), Variant::Number(10.0), "a pointer on the center does not spin the frame");
    }

    #[test]
    fn resize_cursors_follow_the_rotation() {
        assert_eq!(resize_cursor(1, 0, 0.0), egui::CursorIcon::ResizeHorizontal);
        assert_eq!(resize_cursor(1, 0, 90.0), egui::CursorIcon::ResizeVertical);
        assert_eq!(resize_cursor(1, 1, 0.0), egui::CursorIcon::ResizeNwSe);
        assert_eq!(resize_cursor(1, 1, 90.0), egui::CursorIcon::ResizeNeSw);
        assert_eq!(resize_cursor(0, -1, 45.0), egui::CursorIcon::ResizeNeSw);
    }
}
