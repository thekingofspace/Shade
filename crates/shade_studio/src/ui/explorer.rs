use bevy_egui::egui;
use shade_core::instance::{ClassExt, Instance};

use super::icons::{self, Icon};
use super::{Action, DraggedInstance, insert_menu};
use crate::state::StudioState;

const INDENT: f32 = 10.0;
const ADD_BUTTON_MARGIN: f32 = 6.0;
const LIST_END_PADDING: f32 = 48.0;

fn visible(instance: &Instance) -> bool {
    !instance.class().hidden() && !instance.parent().is_some_and(|parent| parent.class_name() == "Union")
}

struct Row {
    instance: Instance,
    expandable: bool,
    open: bool,
}

#[derive(Default)]
struct Walk {
    order: Vec<Instance>,
    rows: Vec<Row>,
    range_to: Option<Instance>,
}

fn collapse_id(instance: &Instance) -> egui::Id {
    super::explorer_collapse_id(instance.uuid())
}

fn add_child_popup_id(instance: &Instance) -> egui::Id {
    egui::Id::new(("explorer_add_child", instance.uuid()))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Step {
    Up,
    Down,
    Left,
    Right,
}

fn navigate(ui: &egui::Ui, state: &StudioState, walk: &Walk, actions: &mut Vec<Action>) {
    if walk.rows.is_empty() {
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
    let current = state.selection.as_ref().and_then(|selected| walk.rows.iter().position(|row| &row.instance == selected));
    let last = walk.rows.len() - 1;
    let target = match (step, current) {
        (Step::Up | Step::Down, None) => Some(0),
        (Step::Down, Some(index)) => Some((index + 1).min(last)),
        (Step::Up, Some(index)) => Some(index.saturating_sub(1)),
        (Step::Right, Some(index)) => {
            let row = &walk.rows[index];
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
            let row = &walk.rows[index];
            if row.expandable && row.open {
                set_open(ui.ctx(), &row.instance, false);
                None
            } else {
                row.instance.parent().and_then(|parent| walk.rows.iter().position(|candidate| candidate.instance == parent))
            }
        }
        (Step::Left | Step::Right, None) => None,
    };
    let Some(target) = target.filter(|target| Some(*target) != current) else {
        return;
    };
    let instance = walk.rows[target].instance.clone();
    if shift && matches!(step, Step::Up | Step::Down) {
        actions.push(Action::SelectMany(vec![instance.clone()], true));
    } else {
        actions.push(Action::Select(Some(instance.clone())));
    }
    actions.push(Action::Reveal(instance));
}

fn set_open(ctx: &egui::Context, instance: &Instance, open: bool) {
    let mut collapsing = egui::collapsing_header::CollapsingState::load_with_default_open(ctx, collapse_id(instance), !open);
    collapsing.set_open(open);
    collapsing.store(ctx);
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
    let mut walk = Walk::default();
    let scroll = egui::ScrollArea::vertical().id_salt("explorer_scroll").auto_shrink([false, false]).show(ui, |ui| {
        ui.spacing_mut().indent = INDENT;
        ui.spacing_mut().item_spacing.y = 1.0;
        section(ui, Icon::Game, &state.scene, true);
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
            node(ui, state, &service, actions, &mut walk, 0);
        }
        section(ui, Icon::Shared, "Shared", false);
        for service in state.displayed_shared().children() {
            if visible(&service) && service.is_service() && service.class().meta.scope.in_shared() {
                node(ui, state, &service, actions, &mut walk, 0);
            }
        }
        if let Some(server) = state.displayed_server() {
            section(ui, Icon::Server, "Server", false);
            for service in server.children() {
                if visible(&service) && service.class().meta.scope == shade_core::instance::ServiceScope::Server {
                    node(ui, state, &service, actions, &mut walk, 0);
                }
            }
        }
        let custom = state.custom_panel();
        if !custom.is_empty() {
            section(ui, Icon::Extension, "Custom", false);
            for service in custom {
                node(ui, state, &service, actions, &mut walk, 0);
            }
        }
        ui.add_space(LIST_END_PADDING);
    });
    let area = scroll.inner_rect;
    if ui.input(|input| input.pointer.any_pressed()) {
        let inside = ui.input(|input| input.pointer.interact_pos()).is_some_and(|pointer| area.contains(pointer));
        ui.data_mut(|data| data.insert_temp(focus_id, inside));
    }
    let typing = ui.ctx().text_edit_focused();
    let focused = clicked_focus || (ui.rect_contains_pointer(area) && !typing);
    if focused && !popup_open && state.picking.is_none() && state.renaming.is_none() {
        navigate(ui, state, &walk, actions);
    }
    if let Some(target) = walk.range_to {
        let anchor = state.selection.as_ref().and_then(|anchor| walk.order.iter().position(|item| item == anchor));
        let end = walk.order.iter().position(|item| item == &target);
        match (anchor, end) {
            (Some(anchor), Some(end)) => {
                let (low, high) = if anchor <= end { (anchor, end) } else { (end, anchor) };
                let mut range: Vec<Instance> = walk.order[low..=high].to_vec();
                if anchor > end {
                    range.reverse();
                }
                actions.push(Action::SelectMany(range, false));
            }
            _ => actions.push(Action::Select(Some(target))),
        }
    }
}

fn section(ui: &mut egui::Ui, icon: Icon, title: &str, first: bool) {
    if !first {
        ui.add_space(4.0);
    }
    ui.horizontal(|ui| {
        icons::icon(ui, icon, 15.0);
        ui.label(egui::RichText::new(title).strong());
    });
}

fn node(ui: &mut egui::Ui, state: &StudioState, instance: &Instance, actions: &mut Vec<Action>, walk: &mut Walk, depth: usize) {
    let children: Vec<Instance> = instance.children().into_iter().filter(visible).collect();
    walk.order.push(instance.clone());
    if children.is_empty() {
        walk.rows.push(Row { instance: instance.clone(), expandable: false, open: false });
        ui.horizontal(|ui| {
            ui.add_space(ui.spacing().indent);
            row(ui, state, instance, actions, walk);
        });
        return;
    }
    let id = collapse_id(instance);
    let mut collapsing = egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, depth == 0 && instance.class_name() == "Workspace");
    if state.reveal.as_ref().is_some_and(|target| target.is_descendant_of(instance)) && !collapsing.is_open() {
        collapsing.set_open(true);
    }
    walk.rows.push(Row { instance: instance.clone(), expandable: true, open: collapsing.is_open() });
    collapsing
        .show_header(ui, |ui| row(ui, state, instance, actions, walk))
        .body(|ui| {
            for child in children {
                node(ui, state, &child, actions, walk, depth + 1);
            }
        });
}

fn row(ui: &mut egui::Ui, state: &StudioState, instance: &Instance, actions: &mut Vec<Action>, walk: &mut Walk) {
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
