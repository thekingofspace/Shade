use std::collections::HashMap;

use bevy_egui::egui;
use egui::emath::TSTransform;
use egui::{Pos2, Rect, Vec2, pos2, vec2};
use egui_snarl::{NodeId, Snarl};
use shade_core::shading::GraphComment;

const HEADER: f32 = 30.0;
const PADDING: f32 = 20.0;
const MIN_SIZE: Vec2 = vec2(160.0, 80.0);
const GRAB: f32 = 8.0;
const TITLE_SIZE: f32 = 15.0;
const ROUNDING: u8 = 6;
const PLACEHOLDER: &str = "Comment";
const SHORTCUT: egui::Key = egui::Key::C;

const COLORS: [(&str, [f32; 3]); 8] = [
    ("Slate", GraphComment::DEFAULT_COLOR),
    ("Blue", [0.27, 0.5, 0.88]),
    ("Teal", [0.22, 0.66, 0.68]),
    ("Green", [0.36, 0.68, 0.36]),
    ("Yellow", [0.86, 0.72, 0.26]),
    ("Orange", [0.9, 0.52, 0.22]),
    ("Red", [0.84, 0.32, 0.32]),
    ("Purple", [0.6, 0.42, 0.86]),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Grip {
    Move,
    Left,
    Right,
    Top,
    Bottom,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

impl Grip {
    const EDGES: [Grip; 8] = [Grip::Left, Grip::Right, Grip::Top, Grip::Bottom, Grip::TopLeft, Grip::TopRight, Grip::BottomLeft, Grip::BottomRight];

    fn cursor(self) -> egui::CursorIcon {
        match self {
            Grip::Move => egui::CursorIcon::Grab,
            Grip::Left | Grip::Right => egui::CursorIcon::ResizeHorizontal,
            Grip::Top | Grip::Bottom => egui::CursorIcon::ResizeVertical,
            Grip::TopLeft | Grip::BottomRight => egui::CursorIcon::ResizeNwSe,
            Grip::TopRight | Grip::BottomLeft => egui::CursorIcon::ResizeNeSw,
        }
    }

    fn zone(self, rect: Rect, grab: f32) -> Rect {
        let half = grab * 0.5;
        let (left, right, top, bottom) = (rect.left(), rect.right(), rect.top(), rect.bottom());
        let corner = |x: f32, y: f32| Rect::from_center_size(pos2(x, y), Vec2::splat(grab * 2.0));
        match self {
            Grip::Move => header(rect),
            Grip::Left => Rect::from_min_max(pos2(left - half, top + grab), pos2(left + half, bottom - grab)),
            Grip::Right => Rect::from_min_max(pos2(right - half, top + grab), pos2(right + half, bottom - grab)),
            Grip::Top => Rect::from_min_max(pos2(left + grab, top - half), pos2(right - grab, top + half)),
            Grip::Bottom => Rect::from_min_max(pos2(left + grab, bottom - half), pos2(right - grab, bottom + half)),
            Grip::TopLeft => corner(left, top),
            Grip::TopRight => corner(right, top),
            Grip::BottomLeft => corner(left, bottom),
            Grip::BottomRight => corner(right, bottom),
        }
    }

    fn apply(self, start: Rect, delta: Vec2) -> Rect {
        if self == Grip::Move {
            return start.translate(delta);
        }
        let (mut min, mut max) = (start.min, start.max);
        if matches!(self, Grip::Left | Grip::TopLeft | Grip::BottomLeft) {
            min.x = (min.x + delta.x).min(max.x - MIN_SIZE.x);
        }
        if matches!(self, Grip::Right | Grip::TopRight | Grip::BottomRight) {
            max.x = (max.x + delta.x).max(min.x + MIN_SIZE.x);
        }
        if matches!(self, Grip::Top | Grip::TopLeft | Grip::TopRight) {
            min.y = (min.y + delta.y).min(max.y - MIN_SIZE.y);
        }
        if matches!(self, Grip::Bottom | Grip::BottomLeft | Grip::BottomRight) {
            max.y = (max.y + delta.y).max(min.y + MIN_SIZE.y);
        }
        Rect::from_min_max(min, max)
    }
}

struct Drag {
    comment: u32,
    grip: Grip,
    origin: Pos2,
    start: Rect,
    nodes: Vec<(NodeId, Pos2)>,
    nested: Vec<(u32, Rect)>,
    moved: bool,
}

struct Editing {
    comment: u32,
    fresh: bool,
    selected: bool,
}

enum MenuAction {
    Delete(u32),
    Rename(u32),
}

pub struct Comments {
    items: Vec<GraphComment>,
    canvas: egui::Id,
    node_rects: HashMap<NodeId, Rect>,
    to_global: TSTransform,
    drag: Option<Drag>,
    selected: Option<u32>,
    editing: Option<Editing>,
    hovered: bool,
    wrap: Option<NodeId>,
    changed: bool,
}

fn rect(comment: &GraphComment) -> Rect {
    Rect::from_min_size(pos2(comment.position[0], comment.position[1]), vec2(comment.size[0], comment.size[1]))
}

fn header(rect: Rect) -> Rect {
    Rect::from_min_size(rect.min, vec2(rect.width(), HEADER.min(rect.height())))
}

fn set_rect(comment: &mut GraphComment, rect: Rect) {
    comment.position = [rect.min.x, rect.min.y];
    comment.size = [rect.width(), rect.height()];
}

fn color(rgb: [f32; 3]) -> egui::Color32 {
    let channel = |value: f32| (value.clamp(0.0, 1.0) * 255.0).round() as u8;
    egui::Color32::from_rgb(channel(rgb[0]), channel(rgb[1]), channel(rgb[2]))
}

fn around(rects: impl IntoIterator<Item = Rect>) -> Option<Rect> {
    let bounds = rects.into_iter().fold(Rect::NOTHING, |bounds, rect| bounds.union(rect));
    bounds.is_positive().then(|| Rect::from_min_max(bounds.min - vec2(PADDING, PADDING + HEADER), bounds.max + Vec2::splat(PADDING)))
}

fn positions<T>(snarl: &Snarl<T>) -> Vec<(NodeId, Pos2)> {
    snarl.nodes_pos_ids().map(|(id, position, _)| (id, position)).collect()
}

pub fn layer(ui: &egui::Ui, canvas: egui::Id) -> egui::LayerId {
    egui::LayerId::new(ui.layer_id().order, canvas)
}

impl Comments {
    pub fn new(canvas: egui::Id, items: Vec<GraphComment>) -> Self {
        Self {
            items,
            canvas,
            node_rects: HashMap::new(),
            to_global: TSTransform::IDENTITY,
            drag: None,
            selected: None,
            editing: None,
            hovered: false,
            wrap: None,
            changed: false,
        }
    }

    pub fn canvas(&self) -> egui::Id {
        self.canvas
    }

    pub fn items(&self) -> &[GraphComment] {
        &self.items
    }

    pub fn note_node(&mut self, node: NodeId, rect: Rect) {
        self.node_rects.insert(node, rect);
    }

    pub fn wrap_node(&mut self, node: NodeId) {
        self.wrap = Some(node);
    }

    pub fn begin<T>(&mut self, ctx: &egui::Context, to_global: TSTransform, snarl: &mut Snarl<T>) {
        self.to_global = to_global;
        let Some(drag) = &mut self.drag else {
            return;
        };
        let (pointer, down, cancel) = ctx.input(|input| (input.pointer.latest_pos(), input.pointer.primary_down(), input.key_pressed(egui::Key::Escape)));
        let delta = if cancel { Vec2::ZERO } else { pointer.map(|pointer| to_global.inverse() * pointer - drag.origin).unwrap_or(Vec2::ZERO) };
        if delta != Vec2::ZERO {
            drag.moved = true;
        }
        let target = drag.grip.apply(drag.start, delta);
        if let Some(comment) = self.items.iter_mut().find(|comment| comment.id == drag.comment) {
            set_rect(comment, target);
        }
        if drag.grip == Grip::Move {
            for (node, start) in &drag.nodes {
                if let Some(info) = snarl.get_node_info_mut(*node) {
                    info.pos = *start + delta;
                }
            }
            for (nested, start) in &drag.nested {
                if let Some(comment) = self.items.iter_mut().find(|comment| comment.id == *nested) {
                    set_rect(comment, start.translate(delta));
                }
            }
        }
        if cancel || !down {
            self.changed |= drag.moved && !cancel;
            self.drag = None;
        }
    }

    pub fn show<T>(&mut self, painter: &egui::Painter, viewport: &Rect, snarl: &Snarl<T>) {
        let ctx = painter.ctx().clone();
        let zoom = self.to_global.scaling.max(1e-3);
        let grab = GRAB / zoom;
        let mut ui = egui::Ui::new(ctx.clone(), self.canvas.with("comments"), egui::UiBuilder::new().layer_id(painter.layer_id()).max_rect(*viewport));
        ui.set_clip_rect(painter.clip_rect());
        let mut order: Vec<usize> = (0..self.items.len()).collect();
        order.sort_by(|a, b| rect(&self.items[*b]).area().total_cmp(&rect(&self.items[*a]).area()));
        let mut started = None;
        let mut actions = Vec::new();
        self.hovered = false;
        for index in order {
            let area = rect(&self.items[index]);
            if !area.expand(grab).intersects(*viewport) {
                continue;
            }
            let id = self.canvas.with(("comment", self.items[index].id));
            let comment_id = self.items[index].id;
            let editing = self.editing.as_ref().is_some_and(|editing| editing.comment == comment_id);
            paint(painter, &self.items[index], area, self.selected == Some(comment_id), editing, zoom);
            let title = ui.interact(header(area), id.with("header"), egui::Sense::click_and_drag());
            self.hovered |= title.hovered();
            if title.hovered() || title.dragged() {
                ctx.set_cursor_icon(if title.dragged() { egui::CursorIcon::Grabbing } else { Grip::Move.cursor() });
            }
            if title.drag_started_by(egui::PointerButton::Primary) {
                started = Some((index, Grip::Move));
            }
            if title.clicked() || title.secondary_clicked() {
                self.selected = Some(comment_id);
            }
            if title.double_clicked() {
                self.editing = Some(Editing { comment: comment_id, fresh: true, selected: false });
            }
            egui::Popup::context_menu(&title).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
                if menu(ui, &mut self.items[index], &mut actions) {
                    self.changed = true;
                }
            });
            for grip in Grip::EDGES {
                let response = ui.interact(grip.zone(area, grab), id.with(grip), egui::Sense::drag());
                self.hovered |= response.hovered();
                if response.hovered() || response.dragged() {
                    ctx.set_cursor_icon(grip.cursor());
                }
                if response.drag_started_by(egui::PointerButton::Primary) {
                    started = Some((index, grip));
                }
            }
            if editing {
                self.title_field(&mut ui, index, area);
            }
        }
        for action in actions {
            match action {
                MenuAction::Delete(comment) => self.remove(comment),
                MenuAction::Rename(comment) => self.editing = Some(Editing { comment, fresh: true, selected: false }),
            }
        }
        if let Some((index, grip)) = started {
            self.start_drag(&ctx, index, grip, snarl);
        }
    }

    fn title_field(&mut self, ui: &mut egui::Ui, index: usize, area: Rect) {
        let field = header(area).shrink2(vec2(8.0, 4.0));
        let field_id = self.canvas.with(("comment_title", self.items[index].id));
        let mut title = self.items[index].title.clone();
        let focused = ui.memory(|memory| memory.has_focus(field_id));
        if let Some(editing) = &mut self.editing
            && focused
            && !editing.selected
        {
            let mut state = egui::text_edit::TextEditState::load(ui.ctx(), field_id).unwrap_or_default();
            let everything = egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(title.chars().count()));
            state.cursor.set_char_range(Some(everything));
            state.store(ui.ctx(), field_id);
            editing.selected = true;
        }
        let response = ui.put(
            field,
            egui::TextEdit::singleline(&mut title).id(field_id).cursor_at_end(false).font(egui::FontId::proportional(TITLE_SIZE)).hint_text(PLACEHOLDER).desired_width(field.width()).margin(vec2(4.0, 2.0)),
        );
        if response.changed() {
            self.items[index].title = title;
            self.changed = true;
        }
        let Some(editing) = &mut self.editing else {
            return;
        };
        if editing.fresh {
            response.request_focus();
            editing.fresh = false;
        } else if !response.has_focus() {
            self.editing = None;
        }
    }

    fn start_drag<T>(&mut self, ctx: &egui::Context, index: usize, grip: Grip, snarl: &Snarl<T>) {
        let Some(pointer) = ctx.input(|input| input.pointer.press_origin().or(input.pointer.latest_pos())) else {
            return;
        };
        let start = rect(&self.items[index]);
        let comment = self.items[index].id;
        let (nodes, nested) = if grip == Grip::Move {
            let nodes = snarl
                .nodes_pos_ids()
                .filter(|(node, position, _)| start.contains(self.node_rects.get(node).map(|rect| rect.center()).unwrap_or(*position)))
                .map(|(node, position, _)| (node, position))
                .collect();
            let nested = self.items.iter().filter(|other| other.id != comment && start.contains_rect(rect(other))).map(|other| (other.id, rect(other))).collect();
            (nodes, nested)
        } else {
            (Vec::new(), Vec::new())
        };
        self.selected = Some(comment);
        self.drag = Some(Drag { comment, grip, origin: self.to_global.inverse() * pointer, start, nodes, nested, moved: false });
    }

    fn remove(&mut self, comment: u32) {
        let before = self.items.len();
        self.items.retain(|item| item.id != comment);
        if self.items.len() != before {
            self.changed = true;
        }
        if self.selected == Some(comment) {
            self.selected = None;
        }
        if self.editing.as_ref().is_some_and(|editing| editing.comment == comment) {
            self.editing = None;
        }
        if self.drag.as_ref().is_some_and(|drag| drag.comment == comment) {
            self.drag = None;
        }
    }

    pub fn add<T>(&mut self, ctx: &egui::Context, at: Pos2, snarl: &Snarl<T>) {
        let selected = egui_snarl::ui::get_selected_nodes(self.canvas, ctx);
        let area = around(selected.iter().filter_map(|node| self.node_rect(*node, snarl))).unwrap_or_else(|| Rect::from_min_size(at, vec2(GraphComment::DEFAULT_SIZE[0], GraphComment::DEFAULT_SIZE[1])));
        self.insert(area);
    }

    fn node_rect<T>(&self, node: NodeId, snarl: &Snarl<T>) -> Option<Rect> {
        let position = snarl.get_node_info(node)?.pos;
        Some(self.node_rects.get(&node).copied().unwrap_or(Rect::from_min_size(position, Vec2::ZERO)))
    }

    fn insert(&mut self, area: Rect) {
        let id = self.items.iter().map(|comment| comment.id).max().unwrap_or(0) + 1;
        let mut comment = GraphComment { id, title: String::new(), color: GraphComment::DEFAULT_COLOR, position: [0.0, 0.0], size: GraphComment::DEFAULT_SIZE };
        set_rect(&mut comment, area);
        self.items.push(comment);
        self.selected = Some(id);
        self.editing = Some(Editing { comment: id, fresh: true, selected: false });
        self.changed = true;
    }

    pub fn arrangement<T>(&self, snarl: &Snarl<T>) -> Option<Vec<(NodeId, Pos2)>> {
        self.drag.is_none().then(|| positions(snarl))
    }

    pub fn finish<T>(&mut self, ctx: &egui::Context, canvas_hovered: bool, snarl: &Snarl<T>, before: Option<Vec<(NodeId, Pos2)>>) -> bool {
        self.node_rects.retain(|node, _| snarl.get_node_info(*node).is_some());
        if let Some(node) = self.wrap.take() {
            let selected = egui_snarl::ui::get_selected_nodes(self.canvas, ctx);
            let nodes = if selected.contains(&node) { selected } else { vec![node] };
            if let Some(area) = around(nodes.iter().filter_map(|node| self.node_rect(*node, snarl))) {
                self.insert(area);
            }
        }
        let typing = ctx.egui_wants_keyboard_input();
        if canvas_hovered && !typing && self.drag.is_none() {
            if ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, SHORTCUT))
                && let Some(pointer) = ctx.input(|input| input.pointer.latest_pos())
            {
                self.add(ctx, self.to_global.inverse() * pointer, snarl);
            }
            if let Some(selected) = self.selected
                && ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Delete) || input.consume_key(egui::Modifiers::NONE, egui::Key::Backspace))
            {
                self.remove(selected);
            }
        }
        if canvas_hovered && !self.hovered && self.drag.is_none() && ctx.input(|input| input.pointer.primary_pressed()) {
            self.selected = None;
        }
        let moved = before.is_some_and(|before| before != positions(snarl));
        std::mem::take(&mut self.changed) || moved
    }
}

fn menu(ui: &mut egui::Ui, comment: &mut GraphComment, actions: &mut Vec<MenuAction>) -> bool {
    let mut changed = false;
    ui.set_min_width(190.0);
    ui.horizontal(|ui| {
        ui.label("Title");
        changed |= ui.add(egui::TextEdit::singleline(&mut comment.title).hint_text(PLACEHOLDER).desired_width(130.0)).changed();
    });
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        for (name, rgb) in COLORS {
            let (swatch, response) = ui.allocate_exact_size(Vec2::splat(18.0), egui::Sense::click());
            let current = comment.color == rgb;
            ui.painter().rect_filled(swatch, 3.0, color(rgb));
            if current || response.hovered() {
                ui.painter().rect_stroke(swatch, 3.0, egui::Stroke::new(1.5, ui.visuals().strong_text_color()), egui::StrokeKind::Outside);
            }
            if response.on_hover_text(name).clicked() {
                comment.color = rgb;
                changed = true;
            }
        }
    });
    egui::CollapsingHeader::new("Custom").id_salt(("comment_custom_color", comment.id)).show(ui, |ui| {
        let mut current = color(comment.color);
        if egui::widgets::color_picker::color_picker_color32(ui, &mut current, egui::widgets::color_picker::Alpha::Opaque) {
            comment.color = [current.r(), current.g(), current.b()].map(|channel| channel as f32 / 255.0);
            changed = true;
        }
    });
    ui.separator();
    if ui.button("Rename").clicked() {
        actions.push(MenuAction::Rename(comment.id));
        ui.close();
    }
    if ui.button("Delete Comment").on_hover_text("Removes the comment; the nodes inside stay").clicked() {
        actions.push(MenuAction::Delete(comment.id));
        ui.close();
    }
    changed
}

fn paint(painter: &egui::Painter, comment: &GraphComment, area: Rect, selected: bool, editing: bool, zoom: f32) {
    let base = color(comment.color);
    let line = (1.5f32).max(1.0 / zoom);
    let outline = if selected { egui::Stroke::new(line * 1.8, base.lerp_to_gamma(egui::Color32::WHITE, 0.45)) } else { egui::Stroke::new(line, base.gamma_multiply(0.85)) };
    let rounding = egui::CornerRadius::same(ROUNDING);
    let top = header(area);
    painter.rect_filled(area, rounding, base.gamma_multiply(0.14));
    painter.rect_filled(top, egui::CornerRadius { nw: ROUNDING, ne: ROUNDING, sw: 0, se: 0 }, base.gamma_multiply(0.5));
    painter.rect_stroke(area, rounding, outline, egui::StrokeKind::Inside);
    let corner = area.right_bottom();
    for step in 1..=3 {
        let offset = step as f32 * 4.0;
        painter.line_segment([corner - vec2(offset + 2.0, 2.0), corner - vec2(2.0, offset + 2.0)], egui::Stroke::new(line * 0.8, base.gamma_multiply(0.9)));
    }
    if editing {
        return;
    }
    let dark = painter.ctx().global_style().visuals.dark_mode;
    let (text, text_color) = match (comment.title.trim().is_empty(), dark) {
        (true, true) => (PLACEHOLDER, egui::Color32::from_white_alpha(120)),
        (true, false) => (PLACEHOLDER, egui::Color32::from_black_alpha(120)),
        (false, true) => (comment.title.as_str(), egui::Color32::from_gray(245)),
        (false, false) => (comment.title.as_str(), egui::Color32::from_gray(25)),
    };
    let clip = top.shrink2(vec2(6.0, 0.0)).intersect(painter.clip_rect());
    painter.with_clip_rect(clip).text(pos2(top.left() + 10.0, top.center().y), egui::Align2::LEFT_CENTER, text, egui::FontId::proportional(TITLE_SIZE), text_color);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resizing_keeps_a_minimum_size_and_the_far_edges() {
        let start = Rect::from_min_size(pos2(100.0, 100.0), vec2(300.0, 200.0));
        let grown = Grip::BottomRight.apply(start, vec2(50.0, 40.0));
        assert_eq!(grown, Rect::from_min_size(start.min, vec2(350.0, 240.0)));
        let squashed = Grip::Left.apply(start, vec2(1000.0, 0.0));
        assert_eq!(squashed.right(), start.right());
        assert_eq!(squashed.width(), MIN_SIZE.x);
        let flattened = Grip::TopRight.apply(start, vec2(-20.0, 500.0));
        assert_eq!(flattened.bottom(), start.bottom());
        assert_eq!(flattened.height(), MIN_SIZE.y);
        assert_eq!(flattened.width(), 280.0);
        assert_eq!(Grip::Move.apply(start, vec2(-5.0, 7.0)), start.translate(vec2(-5.0, 7.0)));
    }

    #[test]
    fn grips_cover_the_frame_edges() {
        let area = Rect::from_min_size(pos2(0.0, 0.0), vec2(300.0, 200.0));
        assert!(Grip::Move.zone(area, 8.0).contains(pos2(150.0, 15.0)));
        assert!(Grip::Right.zone(area, 8.0).contains(pos2(301.0, 100.0)));
        assert!(Grip::Bottom.zone(area, 8.0).contains(pos2(150.0, 199.0)));
        assert!(Grip::BottomRight.zone(area, 8.0).contains(pos2(302.0, 203.0)));
        for grip in Grip::EDGES {
            assert!(!grip.zone(area, 8.0).contains(area.center()), "{grip:?}");
        }
    }

    #[test]
    fn wrapping_pads_the_selection_and_leaves_room_for_the_title() {
        let wrapped = around([Rect::from_min_size(pos2(10.0, 50.0), vec2(100.0, 80.0)), Rect::from_min_size(pos2(200.0, 40.0), vec2(120.0, 60.0))]).unwrap();
        assert_eq!(wrapped.min, pos2(10.0 - PADDING, 40.0 - PADDING - HEADER));
        assert_eq!(wrapped.max, pos2(320.0 + PADDING, 130.0 + PADDING));
        assert!(around(std::iter::empty()).is_none());
    }

    #[test]
    fn every_editor_keeps_the_comments_it_opened_with() {
        use std::path::PathBuf;
        let comment = GraphComment { id: 7, title: String::from("Group"), color: [0.3, 0.6, 0.9], position: [10.0, 20.0], size: [300.0, 200.0] };
        let mut shader = shade_core::shading::ShaderGraph::new();
        shader.comments.push(comment.clone());
        assert_eq!(crate::shader_editor::ShaderEditor::open(PathBuf::from("Group.shad"), None, shader).graph().comments, vec![comment.clone()]);
        let mut sound = shade_core::sound::graph::SoundGraph::new();
        sound.comments.push(comment.clone());
        assert_eq!(crate::sound_graph_editor::SoundGraphEditor::open(PathBuf::from("Group.shadsg"), PathBuf::from("."), sound).graph().comments, vec![comment.clone()]);
        let mut terrain = shade_core::voxel::terrain::TerrainGraph::new();
        terrain.comments.push(comment.clone());
        let mut editor = crate::terrain_graph_editor::TerrainGraphEditor::open(PathBuf::from("Group.shadterrain"), terrain);
        assert_eq!(editor.graph().comments, vec![comment.clone()]);
        let saved = shade_core::voxel::terrain::TerrainGraph::parse(editor.saved_json().as_bytes()).unwrap();
        assert_eq!(saved.comments, vec![comment]);
        let plain = crate::shader_editor::ShaderEditor::open(PathBuf::from("Plain.shad"), None, shade_core::shading::ShaderGraph::new()).graph().to_json();
        assert!(!plain.contains("comments"));
    }

    #[test]
    fn dragging_a_comment_moves_the_nodes_inside_and_nested_comments() {
        let ctx = egui::Context::default();
        let mut snarl = Snarl::new();
        let inside = snarl.insert_node(pos2(40.0, 60.0), ());
        let outside = snarl.insert_node(pos2(900.0, 60.0), ());
        let outer = GraphComment { id: 1, title: String::from("Outer"), color: GraphComment::DEFAULT_COLOR, position: [0.0, 0.0], size: [400.0, 300.0] };
        let inner = GraphComment { id: 2, title: String::new(), color: GraphComment::DEFAULT_COLOR, position: [20.0, 150.0], size: [200.0, 100.0] };
        let mut comments = Comments::new(egui::Id::new("test_canvas"), vec![outer, inner]);
        comments.note_node(inside, Rect::from_min_size(pos2(40.0, 60.0), vec2(120.0, 60.0)));
        comments.note_node(outside, Rect::from_min_size(pos2(900.0, 60.0), vec2(120.0, 60.0)));
        let start = rect(&comments.items[0]);
        let nodes: Vec<(NodeId, Pos2)> = snarl.nodes_pos_ids().filter(|(node, position, _)| start.contains(comments.node_rects.get(node).map(|rect| rect.center()).unwrap_or(*position))).map(|(node, position, _)| (node, position)).collect();
        comments.drag = Some(Drag { comment: 1, grip: Grip::Move, origin: pos2(100.0, 10.0), start, nodes, nested: vec![(2, rect(&comments.items[1]))], moved: false });
        let mut input = egui::RawInput::default();
        input.events.push(egui::Event::PointerMoved(pos2(150.0, 40.0)));
        input.events.push(egui::Event::PointerButton { pos: pos2(150.0, 40.0), button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE });
        ctx.run_ui(input, |ui| comments.begin(ui.ctx(), TSTransform::IDENTITY, &mut snarl)).textures_delta.clear();
        assert_eq!(snarl.get_node_info(inside).unwrap().pos, pos2(90.0, 90.0));
        assert_eq!(snarl.get_node_info(outside).unwrap().pos, pos2(900.0, 60.0));
        assert_eq!(comments.items[0].position, [50.0, 30.0]);
        assert_eq!(comments.items[1].position, [70.0, 180.0]);
        assert!(comments.drag.is_some());
        let mut release = egui::RawInput::default();
        release.events.push(egui::Event::PointerButton { pos: pos2(150.0, 40.0), button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE });
        ctx.run_ui(release, |ui| comments.begin(ui.ctx(), TSTransform::IDENTITY, &mut snarl)).textures_delta.clear();
        assert!(comments.drag.is_none());
        assert!(std::mem::take(&mut comments.changed));
        let start = rect(&comments.items[0]);
        comments.drag = Some(Drag { comment: 1, grip: Grip::Move, origin: pos2(150.0, 40.0), start, nodes: vec![(inside, pos2(90.0, 90.0))], nested: Vec::new(), moved: false });
        let mut press = egui::RawInput::default();
        press.events.push(egui::Event::PointerButton { pos: pos2(150.0, 40.0), button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE });
        press.events.push(egui::Event::PointerMoved(pos2(250.0, 140.0)));
        ctx.run_ui(press, |ui| comments.begin(ui.ctx(), TSTransform::IDENTITY, &mut snarl)).textures_delta.clear();
        assert_eq!(snarl.get_node_info(inside).unwrap().pos, pos2(190.0, 190.0));
        let mut escape = egui::RawInput::default();
        escape.events.push(egui::Event::Key { key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE });
        ctx.run_ui(escape, |ui| comments.begin(ui.ctx(), TSTransform::IDENTITY, &mut snarl)).textures_delta.clear();
        assert!(comments.drag.is_none(), "Esc ends the drag");
        assert_eq!(rect(&comments.items[0]), start, "Esc puts the comment back");
        assert_eq!(snarl.get_node_info(inside).unwrap().pos, pos2(90.0, 90.0), "Esc puts the nodes back");
        assert!(!comments.changed);
    }
}
