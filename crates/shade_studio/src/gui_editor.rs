use bevy::math::{Mat2, Vec2};
use bevy_egui::egui;
use shade_core::datatypes::{UDim, UDim2};
use shade_core::gui::input::HitEntry;
use shade_core::instance::gui::{GuiObjectState, computed_rect, is_gui_object};
use shade_core::instance::{Instance, Variant};

use crate::history::Edit;
use crate::ui::{Action, StudioContext, record_group};

const HANDLE_SIZE: f32 = 7.0;
const HANDLE_REACH: f32 = 7.0;
const NUDGE: f32 = 1.0;
const NUDGE_FAST: f32 = 10.0;
const OUTLINE: egui::Color32 = egui::Color32::from_rgb(64, 160, 255);
const HOVER: egui::Color32 = egui::Color32::from_rgb(150, 205, 255);

#[derive(Clone, Copy, Debug, PartialEq)]
enum Grip {
    Move,
    Resize { x: i8, y: i8 },
}

const GRIPS: [(i8, i8); 8] = [(-1, -1), (0, -1), (1, -1), (1, 0), (1, 1), (0, 1), (-1, 1), (-1, 0)];

pub struct GuiDrag {
    instance: Instance,
    grip: Grip,
    start: Vec2,
    position: UDim2,
    size: UDim2,
    pixel_size: Vec2,
    parent_size: Vec2,
    anchor: Vec2,
    own_rotation: f32,
    absolute_rotation: f32,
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

fn grip_at(entry: &HitEntry, view: &View, pointer: egui::Pos2) -> Option<Grip> {
    for (x, y) in GRIPS {
        if view.to_screen(grip_point(entry, x, y)).distance(pointer) <= HANDLE_REACH {
            return Some(Grip::Resize { x, y });
        }
    }
    entry.contains(view.to_gui(pointer)).then_some(Grip::Move)
}

fn parent_size(instance: &Instance) -> Vec2 {
    instance
        .parent()
        .and_then(|parent| computed_rect(&parent))
        .map(|rect| Vec2::new(rect.size.x, rect.size.y))
        .unwrap_or(Vec2::ONE)
}

fn adjust(start: UDim, delta: f32, parent: f32) -> UDim {
    if start.offset == 0.0 && start.scale != 0.0 && parent > 0.0 {
        UDim::new(((start.scale + delta / parent) * 1000.0).round() / 1000.0, 0.0)
    } else {
        UDim::new(start.scale, (start.offset + delta).round())
    }
}

fn begin(instance: &Instance, grip: Grip, start: Vec2) -> Option<GuiDrag> {
    let state = instance.with_state(|state: &GuiObjectState| state.clone())?;
    Some(GuiDrag {
        instance: instance.clone(),
        grip,
        start,
        position: state.position,
        size: state.size,
        pixel_size: Vec2::new(state.computed.size.x, state.computed.size.y),
        parent_size: parent_size(instance),
        anchor: Vec2::new(state.anchor_point.x, state.anchor_point.y),
        own_rotation: state.rotation,
        absolute_rotation: state.computed.rotation,
    })
}

fn rotate(vector: Vec2, degrees: f32) -> Vec2 {
    Mat2::from_angle(degrees.to_radians()) * vector
}

fn update(drag: &GuiDrag, pointer: Vec2, snap: bool) {
    let delta = pointer - drag.start;
    let parent_rotation = drag.absolute_rotation - drag.own_rotation;
    match drag.grip {
        Grip::Move => {
            let mut moved = rotate(delta, -parent_rotation);
            if snap {
                moved = (moved / 8.0).round() * 8.0;
            }
            let position = UDim2::new(adjust(drag.position.x, moved.x, drag.parent_size.x), adjust(drag.position.y, moved.y, drag.parent_size.y));
            let _ = drag.instance.set_property("Position", Variant::UDim2(position));
        }
        Grip::Resize { x, y } => {
            let local = rotate(delta, -drag.absolute_rotation);
            let mut grow = Vec2::new(x as f32 * local.x, y as f32 * local.y);
            if snap {
                grow = (grow / 8.0).round() * 8.0;
            }
            grow = grow.max(-drag.pixel_size);
            let axis = |side: i8, amount: f32, anchor: f32| match side {
                1 => anchor * amount,
                -1 => -(1.0 - anchor) * amount,
                _ => 0.0,
            };
            let shift = rotate(Vec2::new(axis(x, grow.x, drag.anchor.x), axis(y, grow.y, drag.anchor.y)), drag.own_rotation);
            let size = UDim2::new(
                if x != 0 { adjust(drag.size.x, grow.x, drag.parent_size.x) } else { drag.size.x },
                if y != 0 { adjust(drag.size.y, grow.y, drag.parent_size.y) } else { drag.size.y },
            );
            let position = UDim2::new(adjust(drag.position.x, shift.x, drag.parent_size.x), adjust(drag.position.y, shift.y, drag.parent_size.y));
            let _ = drag.instance.set_property("Size", Variant::UDim2(size));
            let _ = drag.instance.set_property("Position", Variant::UDim2(position));
        }
    }
}

fn finish(context: &mut StudioContext, drag: GuiDrag) {
    let state = drag.instance.with_state(|state: &GuiObjectState| (state.position, state.size));
    let Some((position, size)) = state else {
        return;
    };
    let mut edits = Vec::new();
    if position != drag.position {
        edits.push(Edit::Property { instance: drag.instance.clone(), property: "Position", from: Variant::UDim2(drag.position), to: Variant::UDim2(position) });
    }
    if size != drag.size {
        edits.push(Edit::Property { instance: drag.instance.clone(), property: "Size", from: Variant::UDim2(drag.size), to: Variant::UDim2(size) });
    }
    if !edits.is_empty() {
        let label = if drag.grip == Grip::Move { "move GUI" } else { "resize GUI" };
        record_group(context, label, edits);
        context.state.mark_dirty();
    }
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
    let parent = parent_size(instance);
    let moved = rotate(amount, -(state.computed.rotation - state.rotation));
    let position = UDim2::new(adjust(state.position.x, moved.x, parent.x), adjust(state.position.y, moved.y, parent.y));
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
            context.state.gui_editor.drag = begin(&instance, grip, view.to_gui(press));
        }
    }
    let snap = ui.input(|input| input.modifiers.command);
    if let (Some(drag), Some(pointer)) = (&context.state.gui_editor.drag, pointer) {
        update(drag, view.to_gui(pointer), snap);
        let name = drag.instance.name();
        context.state.status = match drag.grip {
            Grip::Move => format!("Move {name} (hold Ctrl to snap to 8 px)"),
            Grip::Resize { .. } => format!("Resize {name} (hold Ctrl to snap to 8 px)"),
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
    match grip.or(picked.as_ref().map(|_| Grip::Move)) {
        Some(Grip::Resize { x, y }) => {
            let icon = match (x, y) {
                (0, _) => egui::CursorIcon::ResizeVertical,
                (_, 0) => egui::CursorIcon::ResizeHorizontal,
                (a, b) if a == b => egui::CursorIcon::ResizeNwSe,
                _ => egui::CursorIcon::ResizeNeSw,
            };
            ui.ctx().set_cursor_icon(icon);
        }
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

    fn drag(instance: &Instance, grip: Grip) -> GuiDrag {
        GuiDrag {
            instance: instance.clone(),
            grip,
            start: Vec2::ZERO,
            position: UDim2::new(UDim::new(0.5, 0.0), UDim::new(0.0, 20.0)),
            size: UDim2::from_offset(100.0, 50.0),
            pixel_size: Vec2::new(100.0, 50.0),
            parent_size: Vec2::new(800.0, 600.0),
            anchor: Vec2::new(0.5, 0.0),
            own_rotation: 0.0,
            absolute_rotation: 0.0,
        }
    }

    #[test]
    fn dragging_moves_and_resizes_against_the_anchor() {
        let instance = frame();
        update(&drag(&instance, Grip::Move), Vec2::new(80.0, 10.0), false);
        assert_eq!(instance.get_property("Position").unwrap(), Variant::UDim2(UDim2::new(UDim::new(0.6, 0.0), UDim::new(0.0, 30.0))));
        let instance = frame();
        update(&drag(&instance, Grip::Resize { x: 1, y: 0 }), Vec2::new(40.0, 99.0), false);
        assert_eq!(instance.get_property("Size").unwrap(), Variant::UDim2(UDim2::from_offset(140.0, 50.0)));
        assert_eq!(instance.get_property("Position").unwrap(), Variant::UDim2(UDim2::new(UDim::new(0.525, 0.0), UDim::new(0.0, 20.0))));
        let instance = frame();
        update(&drag(&instance, Grip::Resize { x: -1, y: 1 }), Vec2::new(20.0, 10.0), true);
        assert_eq!(instance.get_property("Size").unwrap(), Variant::UDim2(UDim2::from_offset(76.0, 58.0)));
    }
}
