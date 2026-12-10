use std::collections::HashMap;
use std::sync::Arc;

use bevy_egui::egui;
use bevy_egui::egui::collapsing_header::{CollapsingState, paint_default_icon};
use shade_core::instance::{ClassExt, Instance};

use super::icons::{self, Icon};
use super::{Action, DraggedInstance, insert_menu};
use crate::state::StudioState;

const INDENT: f32 = 10.0;
const ADD_BUTTON_MARGIN: f32 = 6.0;
const LIST_END_PADDING: f32 = 48.0;
const SECTION_GAP: f32 = 4.0;
const OVERSCAN_ROWS: f32 = 4.0;
const VLINE_INSET: f32 = 2.0;

fn visible(instance: &Instance) -> bool {
    !instance.class().hidden() && !instance.parent().is_some_and(|parent| parent.class_name() == "Union")
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Section {
    Game,
    Shared,
    Server,
    Custom,
}

#[derive(Clone, Copy)]
enum Line {
    Section(Section),
    Row(usize),
}

struct Row {
    instance: Instance,
    depth: usize,
    expandable: bool,
    open: bool,
    line: usize,
    end: usize,
    revision: u64,
}

#[derive(Default)]
struct Tree {
    roots: Vec<(Instance, u64)>,
    generation: u64,
    lines: Vec<Line>,
    rows: Vec<Row>,
    collapsed: HashMap<Instance, (u64, bool)>,
    open_rows: HashMap<Instance, usize>,
}

#[derive(Clone, Copy, PartialEq)]
struct Metrics {
    row: f32,
    section: f32,
}

#[derive(Default)]
struct Walk {
    range_to: Option<Instance>,
}

fn collapse_id(instance: &Instance) -> egui::Id {
    super::explorer_collapse_id(instance.uuid())
}

fn add_child_popup_id(instance: &Instance) -> egui::Id {
    egui::Id::new(("explorer_add_child", instance.uuid()))
}

fn tree_id() -> egui::Id {
    egui::Id::new("explorer_tree")
}

fn metrics_id() -> egui::Id {
    egui::Id::new("explorer_metrics")
}

fn default_open(instance: &Instance, depth: usize) -> bool {
    depth == 0 && instance.class_name() == "Workspace"
}

fn roots(state: &StudioState) -> Vec<(Instance, u64)> {
    let mut roots = vec![state.displayed_game(), state.displayed_shared()];
    roots.extend(state.displayed_server());
    roots.push(state.displayed_custom());
    roots
        .into_iter()
        .map(|root| {
            let revision = root.subtree_revision();
            (root, revision)
        })
        .collect()
}

fn still_valid(ctx: &egui::Context, state: &StudioState, tree: &Tree, roots: &[(Instance, u64)], generation: u64) -> bool {
    state.reveal.is_none()
        && tree.generation == generation
        && tree.roots == roots
        && tree.rows.iter().filter(|row| row.expandable).all(|row| {
            CollapsingState::load_with_default_open(ctx, collapse_id(&row.instance), default_open(&row.instance, row.depth)).is_open() == row.open
        })
}

fn current_tree(ctx: &egui::Context, state: &StudioState) -> Arc<Tree> {
    let roots = roots(state);
    let generation = shade_core::custom::generation();
    let previous = ctx.data(|data| data.get_temp::<Arc<Tree>>(tree_id()));
    if let Some(tree) = &previous
        && still_valid(ctx, state, tree, &roots, generation)
    {
        return tree.clone();
    }
    let known = previous.as_deref().filter(|tree| tree.generation == generation);
    let tree = Arc::new(build(ctx, state, roots, generation, known));
    ctx.data_mut(|data| data.insert_temp(tree_id(), tree.clone()));
    tree
}

fn build(ctx: &egui::Context, state: &StudioState, roots: Vec<(Instance, u64)>, generation: u64, known: Option<&Tree>) -> Tree {
    let mut tree = Tree { roots, generation, ..Tree::default() };
    tree.lines.push(Line::Section(Section::Game));
    let mut services: Vec<Instance> = state
        .displayed_game()
        .children()
        .into_iter()
        .filter(|service| visible(service) && !service.class().meta.scope.in_shared() && !shade_core::instance::game::is_custom_panel_service(service))
        .collect();
    if let Some(input) = services.iter().position(|service| service.class_name() == "UserInputService") {
        let input = services.remove(input);
        let after = services.iter().position(|service| service.class_name() == "SoundService").map(|index| index + 1).unwrap_or(services.len());
        services.insert(after, input);
    }
    for service in services {
        flatten(ctx, state, &service, 0, &mut tree, known);
    }
    tree.lines.push(Line::Section(Section::Shared));
    for service in state.displayed_shared().children() {
        if visible(&service) && service.is_service() && service.class().meta.scope.in_shared() {
            flatten(ctx, state, &service, 0, &mut tree, known);
        }
    }
    if let Some(server) = state.displayed_server() {
        tree.lines.push(Line::Section(Section::Server));
        for service in server.children() {
            if visible(&service) && service.class().meta.scope == shade_core::instance::ServiceScope::Server {
                flatten(ctx, state, &service, 0, &mut tree, known);
            }
        }
    }
    let custom = state.custom_panel();
    if !custom.is_empty() {
        tree.lines.push(Line::Section(Section::Custom));
        for service in custom {
            flatten(ctx, state, &service, 0, &mut tree, known);
        }
    }
    tree
}

fn shown_children(instance: &Instance) -> Vec<Instance> {
    instance.children().into_iter().filter(|child| !child.class().hidden()).collect()
}

fn has_shown_child(instance: &Instance, known: Option<&Tree>, collapsed: &mut HashMap<Instance, (u64, bool)>) -> bool {
    let revision = instance.subtree_revision();
    let shown = match known.and_then(|known| known.collapsed.get(instance)) {
        Some((seen, shown)) if *seen == revision => *shown,
        _ => instance.children().iter().any(|child| !child.class().hidden()),
    };
    collapsed.insert(instance.clone(), (revision, shown));
    shown
}

fn reusable(ctx: &egui::Context, known: &Tree, at: usize) -> bool {
    known.rows[at + 1..known.rows[at].end].iter().filter(|row| row.expandable).all(|row| {
        CollapsingState::load_with_default_open(ctx, collapse_id(&row.instance), default_open(&row.instance, row.depth)).is_open() == row.open
    })
}

fn copy_rows(known: &Tree, at: usize, depth: usize, tree: &mut Tree) {
    let first = tree.rows.len();
    for row in &known.rows[at + 1..known.rows[at].end] {
        let index = tree.rows.len();
        let line = tree.lines.len();
        tree.lines.push(Line::Row(index));
        if row.open {
            tree.open_rows.insert(row.instance.clone(), index);
        }
        if row.expandable
            && !row.open
            && let Some(memo) = known.collapsed.get(&row.instance)
        {
            tree.collapsed.insert(row.instance.clone(), *memo);
        }
        tree.rows.push(Row {
            instance: row.instance.clone(),
            depth: row.depth - known.rows[at].depth + depth,
            expandable: row.expandable,
            open: row.open,
            line,
            end: row.end + first - (at + 1),
            revision: row.revision,
        });
    }
}

fn flatten(ctx: &egui::Context, state: &StudioState, instance: &Instance, depth: usize, tree: &mut Tree, known: Option<&Tree>) {
    let index = tree.rows.len();
    let line = tree.lines.len();
    tree.lines.push(Line::Row(index));
    let leaf = Row { instance: instance.clone(), depth, expandable: false, open: false, line, end: index + 1, revision: 0 };
    if instance.child_count() == 0 || instance.class_name() == "Union" {
        tree.rows.push(leaf);
        return;
    }
    let mut collapsing = CollapsingState::load_with_default_open(ctx, collapse_id(instance), default_open(instance, depth));
    if state.reveal.as_ref().is_some_and(|target| target.is_descendant_of(instance)) && !collapsing.is_open() {
        collapsing.set_open(true);
    }
    let open = collapsing.is_open();
    let revision = if open { instance.subtree_revision() } else { 0 };
    if open
        && state.reveal.is_none()
        && let Some(known) = known
        && let Some(&at) = known.open_rows.get(instance)
        && known.rows[at].revision == revision
        && reusable(ctx, known, at)
    {
        collapsing.store(ctx);
        tree.open_rows.insert(instance.clone(), index);
        tree.rows.push(Row { expandable: true, open, revision, ..leaf });
        copy_rows(known, at, depth, tree);
        tree.rows[index].end = tree.rows.len();
        return;
    }
    let children = if open { shown_children(instance) } else { Vec::new() };
    let expandable = if open { !children.is_empty() } else { has_shown_child(instance, known, &mut tree.collapsed) };
    if !expandable {
        tree.rows.push(leaf);
        return;
    }
    collapsing.store(ctx);
    if open {
        tree.open_rows.insert(instance.clone(), index);
    }
    tree.rows.push(Row { expandable: true, open, revision, ..leaf });
    if open {
        for child in children {
            flatten(ctx, state, &child, depth + 1, tree, known);
        }
    }
    tree.rows[index].end = tree.rows.len();
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Step {
    Up,
    Down,
    Left,
    Right,
}

fn navigate(ui: &egui::Ui, state: &StudioState, rows: &[Row], actions: &mut Vec<Action>) {
    if rows.is_empty() {
        return;
    }
    let shift = ui.input(|input| input.modifiers.shift);
    let modifiers = if shift { egui::Modifiers::SHIFT } else { egui::Modifiers::NONE };
    let step = ui.input_mut(|input| {
        [(egui::Key::ArrowUp, Step::Up), (egui::Key::ArrowDown, Step::Down), (egui::Key::ArrowLeft, Step::Left), (egui::Key::ArrowRight, Step::Right)]
            .into_iter()
            .find(|(key, _)| input.consume_key(modifiers, *key))
            .map(|(_, step)| step)
    });
    let Some(step) = step else {
        return;
    };
    let current = state.selection.as_ref().and_then(|selected| rows.iter().position(|row| &row.instance == selected));
    let last = rows.len() - 1;
    let target = match (step, current) {
        (Step::Up | Step::Down, None) => Some(0),
        (Step::Down, Some(index)) => Some((index + 1).min(last)),
        (Step::Up, Some(index)) => Some(index.saturating_sub(1)),
        (Step::Right, Some(index)) => {
            let row = &rows[index];
            if row.expandable && !row.open {
                set_open(ui.ctx(), &row.instance, true);
                None
            } else if row.expandable {
                Some((index + 1).min(last))
            } else {
                None
            }
        }
        (Step::Left, Some(index)) => {
            let row = &rows[index];
            if row.expandable && row.open {
                set_open(ui.ctx(), &row.instance, false);
                None
            } else {
                row.instance.parent().and_then(|parent| rows.iter().position(|candidate| candidate.instance == parent))
            }
        }
        (Step::Left | Step::Right, None) => None,
    };
    let Some(target) = target.filter(|target| Some(*target) != current) else {
        return;
    };
    let instance = rows[target].instance.clone();
    if shift && matches!(step, Step::Up | Step::Down) {
        actions.push(Action::SelectMany(vec![instance.clone()], true));
    } else {
        actions.push(Action::Select(Some(instance.clone())));
    }
    actions.push(Action::Reveal(instance));
}

fn set_open(ctx: &egui::Context, instance: &Instance, open: bool) {
    let mut collapsing = CollapsingState::load_with_default_open(ctx, collapse_id(instance), !open);
    collapsing.set_open(open);
    collapsing.store(ctx);
}

struct Layout {
    tops: Vec<f32>,
    total: f32,
    metrics: Metrics,
    spacing: f32,
}

impl Layout {
    fn new(tree: &Tree, metrics: Metrics, spacing: f32) -> Self {
        let mut tops = Vec::with_capacity(tree.lines.len());
        let mut y = 0.0;
        for (index, line) in tree.lines.iter().enumerate() {
            if matches!(line, Line::Section(_)) && index > 0 {
                y += SECTION_GAP;
            }
            tops.push(y);
            y += Self::height_of(metrics, line) + spacing;
        }
        Self { tops, total: y, metrics, spacing }
    }

    fn height_of(metrics: Metrics, line: &Line) -> f32 {
        match line {
            Line::Section(_) => metrics.section,
            Line::Row(_) => metrics.row,
        }
    }

    fn end(&self, tree: &Tree, index: usize) -> f32 {
        self.tops[index] + Self::height_of(self.metrics, &tree.lines[index]) + self.spacing
    }
}

pub fn forget(ctx: &egui::Context) {
    ctx.data_mut(|data| data.remove::<Arc<Tree>>(tree_id()));
}

pub fn explorer_panel(ui: &mut egui::Ui, state: &StudioState, actions: &mut Vec<Action>) {
    ui.heading("Explorer");
    if let Some((target, property)) = &state.picking {
        ui.colored_label(
            ui.visuals().warn_fg_color,
            format!("Picking {property} for {} (Esc to cancel)", target.name()),
        );
    }
    ui.separator();
    let focus_id = egui::Id::new("explorer_keyboard_focus");
    let clicked_focus = ui.data(|data| data.get_temp::<bool>(focus_id)).unwrap_or(false);
    let popup_open = egui::Popup::is_any_open(ui.ctx());
    if clicked_focus && state.renaming.is_none() && !popup_open
        && let Some(focused) = ui.memory(|memory| memory.focused())
    {
        ui.memory_mut(|memory| memory.surrender_focus(focused));
    }
    let tree = current_tree(ui.ctx(), state);
    let mut walk = Walk::default();
    let measured = ui.data(|data| data.get_temp::<Metrics>(metrics_id()));
    let scroll = egui::ScrollArea::vertical().id_salt("explorer_scroll").auto_shrink([false, false]).show_viewport(ui, |ui, viewport| {
        ui.spacing_mut().indent = INDENT;
        ui.spacing_mut().item_spacing.y = 1.0;
        let fallback = ui.spacing().interact_size.y;
        let metrics = measured.unwrap_or(Metrics { row: fallback, section: fallback });
        let layout = Layout::new(&tree, metrics, ui.spacing().item_spacing.y);
        let origin = ui.cursor().min;
        let margin = metrics.row * OVERSCAN_ROWS;
        let first = layout.tops.partition_point(|top| *top + metrics.row.max(metrics.section) < viewport.min.y - margin);
        let last = layout.tops.partition_point(|top| *top <= viewport.max.y + margin).max(first);
        let mut seen = metrics;
        let mut seen_row = false;
        let mut seen_section = false;
        if first < last {
            if layout.tops[first] > 0.0 {
                ui.add_space(layout.tops[first]);
            }
            for index in first..last {
                match tree.lines[index] {
                    Line::Section(section) => {
                        if index > first {
                            ui.add_space(SECTION_GAP);
                        }
                        let height = section_line(ui, state, section).rect.height();
                        if !seen_section {
                            seen.section = height;
                            seen_section = true;
                        }
                    }
                    Line::Row(row) => {
                        let row = &tree.rows[row];
                        let renaming = state.renaming.as_ref().is_some_and(|(renaming, _)| renaming == &row.instance);
                        let height = draw_row(ui, state, row, actions, &mut walk).rect.height();
                        if !seen_row && !renaming {
                            seen.row = height;
                            seen_row = true;
                        }
                    }
                }
            }
            ui.add_space(layout.total - layout.end(&tree, last - 1));
        } else {
            ui.add_space(layout.total);
        }
        ui.add_space(LIST_END_PADDING);
        if ui.visuals().indent_has_left_vline {
            let stroke = ui.visuals().widgets.noninteractive.bg_stroke;
            for (index, row) in tree.rows.iter().enumerate() {
                if !row.open || row.end <= index + 1 {
                    continue;
                }
                let top_line = tree.rows[index + 1].line;
                let bottom_line = tree.rows[row.end - 1].line;
                if top_line >= last || bottom_line < first {
                    continue;
                }
                let x = origin.x + row.depth as f32 * INDENT + INDENT * 0.5;
                let top = origin.y + layout.tops[top_line];
                let bottom = origin.y + layout.tops[bottom_line] + metrics.row - VLINE_INSET;
                ui.painter().line_segment([egui::pos2(x, top), egui::pos2(x, bottom)], stroke);
            }
        }
        if let Some(target) = &state.reveal
            && let Some(row) = tree.rows.iter().find(|row| &row.instance == target)
            && !(first..last).contains(&row.line)
        {
            let rect = egui::Rect::from_min_size(origin + egui::vec2(0.0, layout.tops[row.line]), egui::vec2(ui.available_width(), metrics.row));
            ui.scroll_to_rect(rect, Some(egui::Align::Center));
        }
        if (seen_row || seen_section) && seen != metrics {
            ui.data_mut(|data| data.insert_temp(metrics_id(), seen));
            ui.ctx().request_repaint();
        }
    });
    let area = scroll.inner_rect;
    if ui.input(|input| input.pointer.any_pressed()) {
        let inside = ui.input(|input| input.pointer.interact_pos()).is_some_and(|pointer| area.contains(pointer));
        ui.data_mut(|data| data.insert_temp(focus_id, inside));
    }
    let typing = ui.ctx().text_edit_focused();
    let focused = clicked_focus || (ui.rect_contains_pointer(area) && !typing);
    if focused && !popup_open && state.picking.is_none() && state.renaming.is_none() {
        navigate(ui, state, &tree.rows, actions);
    }
    if let Some(target) = walk.range_to {
        let anchor = state.selection.as_ref().and_then(|anchor| tree.rows.iter().position(|row| &row.instance == anchor));
        let end = tree.rows.iter().position(|row| row.instance == target);
        match (anchor, end) {
            (Some(anchor), Some(end)) => {
                let (low, high) = if anchor <= end { (anchor, end) } else { (end, anchor) };
                let mut range: Vec<Instance> = tree.rows[low..=high].iter().map(|row| row.instance.clone()).collect();
                if anchor > end {
                    range.reverse();
                }
                actions.push(Action::SelectMany(range, false));
            }
            _ => actions.push(Action::Select(Some(target))),
        }
    }
}

fn section_line(ui: &mut egui::Ui, state: &StudioState, section: Section) -> egui::Response {
    let (icon, title) = match section {
        Section::Game => (Icon::Game, state.scene.as_str()),
        Section::Shared => (Icon::Shared, "Shared"),
        Section::Server => (Icon::Server, "Server"),
        Section::Custom => (Icon::Extension, "Custom"),
    };
    ui.horizontal(|ui| {
        icons::icon(ui, icon, 15.0);
        ui.label(egui::RichText::new(title).strong());
    })
    .response
}

fn draw_row(ui: &mut egui::Ui, state: &StudioState, row: &Row, actions: &mut Vec<Action>, walk: &mut Walk) -> egui::Response {
    ui.push_id(("explorer_row", row.instance.ptr_id()), |ui| {
        ui.horizontal(|ui| {
            ui.add_space(row.depth as f32 * ui.spacing().indent);
            if row.expandable {
                let mut collapsing = CollapsingState::load_with_default_open(ui.ctx(), collapse_id(&row.instance), row.open);
                let previous = ui.spacing().item_spacing;
                ui.spacing_mut().item_spacing.x = 0.0;
                collapsing.show_toggle_button(ui, paint_default_icon);
                ui.spacing_mut().item_spacing = previous;
                if collapsing.is_open() != row.open {
                    collapsing.store(ui.ctx());
                }
            } else {
                ui.add_space(ui.spacing().indent);
            }
            row_contents(ui, state, &row.instance, actions, walk);
        })
        .response
    })
    .inner
}

fn row_contents(ui: &mut egui::Ui, state: &StudioState, instance: &Instance, actions: &mut Vec<Action>, walk: &mut Walk) {
    if let Some((renaming, name)) = &state.renaming
        && renaming == instance
    {
        let mut text = name.clone();
        let response = ui.add(egui::TextEdit::singleline(&mut text).desired_width(160.0));
        response.request_focus();
        if response.changed() {
            actions.push(Action::BeginRenameText(instance.clone(), text.clone()));
        }
        if ui.input(|input| input.key_pressed(egui::Key::Enter)) {
            actions.push(Action::Rename(instance.clone(), text));
        } else if ui.input(|input| input.key_pressed(egui::Key::Escape)) || response.lost_focus() {
            actions.push(Action::CancelRename);
        }
        return;
    }
    let selected = state.is_selected(instance);
    icons::instance_icon(ui, instance, 15.0);
    let label = instance.name();
    let response = ui.add(egui::Button::selectable(selected, label).sense(egui::Sense::click_and_drag()));
    if state.reveal.as_ref() == Some(instance) {
        response.scroll_to_me(Some(egui::Align::Center));
        actions.push(Action::ClearReveal);
    }
    let popup_id = add_child_popup_id(instance);
    let row_rect = egui::Rect::from_min_max(response.rect.min, egui::pos2(ui.max_rect().right(), response.rect.max.y));
    let adding = egui::Popup::is_id_open(ui.ctx(), popup_id);
    if state.picking.is_none() && (adding || ui.rect_contains_pointer(row_rect)) {
        let scroll = ui.spacing().scroll;
        let gutter = scroll.bar_width.max(scroll.floating_width) + scroll.bar_inner_margin + scroll.bar_outer_margin + ADD_BUTTON_MARGIN;
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.add_space(gutter);
            let plus = ui.add(egui::Button::new(egui::RichText::new("+").strong()).small().frame(adding)).on_hover_text(format!("Insert into {}", instance.name()));
            egui::Popup::menu(&plus).id(popup_id).show(|ui| insert_menu(ui, Some(instance.clone()), actions));
        });
    }
    let movable = !instance.is_service() && !instance.is_data_model();
    if response.clicked() {
        let modifiers = ui.input(|input| input.modifiers);
        if state.picking.is_some() {
            actions.push(Action::FinishPick(instance.clone()));
        } else if modifiers.shift {
            walk.range_to = Some(instance.clone());
        } else if modifiers.command {
            actions.push(Action::ToggleSelect(instance.clone()));
        } else {
            actions.push(Action::Select(Some(instance.clone())));
        }
    }
    if response.double_clicked() && state.picking.is_none() {
        if instance.is_a("BaseScript") {
            actions.push(Action::OpenScript(instance.clone()));
        } else if !instance.is_identity_locked() {
            actions.push(Action::BeginRename(instance.clone()));
        }
    }
    if movable {
        response.dnd_set_drag_payload(DraggedInstance(instance.clone()));
        if response.dragged()
            && let Some(pointer) = ui.ctx().pointer_interact_pos()
        {
            let count = if selected { state.selected_instances().len().max(1) } else { 1 };
            let text = if count > 1 { format!("{count} instances") } else { instance.name() };
            let painter = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::new("explorer_drag")));
            let galley = painter.layout_no_wrap(text, egui::FontId::proportional(12.0), ui.visuals().strong_text_color());
            let rect = egui::Rect::from_min_size(pointer + egui::vec2(14.0, 6.0), galley.size() + egui::vec2(12.0, 6.0));
            painter.rect(rect, 4.0, ui.visuals().extreme_bg_color, ui.visuals().widgets.noninteractive.bg_stroke, egui::StrokeKind::Inside);
            painter.galley(rect.min + egui::vec2(6.0, 3.0), galley, ui.visuals().strong_text_color());
        }
    }
    if let Some(dragged) = response.dnd_hover_payload::<DraggedInstance>()
        && &dragged.0 != instance
    {
        ui.painter().rect_stroke(
            response.rect,
            2.0,
            egui::Stroke::new(1.5, ui.visuals().selection.stroke.color),
            egui::StrokeKind::Inside,
        );
    }
    if let Some(dragged) = response.dnd_release_payload::<DraggedInstance>()
        && &dragged.0 != instance
    {
        actions.push(Action::Reparent { child: dragged.0.clone(), parent: instance.clone() });
    }
    response.context_menu(|ui| {
        ui.menu_button("Insert Object", |ui| insert_menu(ui, Some(instance.clone()), actions));
        if movable {
            if ui.button("Rename").clicked() {
                actions.push(Action::BeginRename(instance.clone()));
                ui.close();
            }
            if ui.button("Duplicate").clicked() {
                actions.push(Action::Duplicate(instance.clone()));
                ui.close();
            }
            if ui.button("Delete").clicked() {
                actions.push(Action::Delete(instance.clone()));
                ui.close();
            }
            if ui.button("Export as Model").clicked() {
                actions.push(Action::ExportModel(instance.clone()));
                ui.close();
            }
            if instance.class_name() == "SarFolder" && ui.button("Export as SAR…").clicked() {
                actions.push(Action::ExportSar(instance.clone()));
                ui.close();
            }
        }
        if instance.is_a("BaseScript") && ui.button("Open Source File").clicked() {
            actions.push(Action::OpenScript(instance.clone()));
            ui.close();
        }
        if ui.button("Copy UUID").clicked() {
            ui.ctx().copy_text(instance.uuid().to_string());
            ui.close();
        }
    });
}
