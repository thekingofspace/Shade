use bevy_egui::egui;
use shade_core::output::OutputLevel;

use super::StudioContext;
use crate::command_bar::{self, CommandTarget};

const COMMAND_MAX_ROWS: usize = 6;
const COMMAND_RUN_WIDTH: f32 = 40.0;
const COMMAND_TARGET_WIDTH: f32 = 62.0;
const COMMAND_EDIT_PADDING: f32 = 8.0;
const MIN_LOG_HEIGHT: f32 = 20.0;
const LAYOUT_SLACK: f32 = 2.0;
const FIRST_FRAME_ROWS: f32 = 4.0;

pub fn output_panel(ui: &mut egui::Ui, context: &mut StudioContext) {
    ui.horizontal(|ui| {
        ui.heading("Output");
        ui.separator();
        let filter = &mut context.state.output_filter;
        ui.checkbox(&mut filter.info, "Info");
        ui.checkbox(&mut filter.warnings, "Warnings");
        ui.checkbox(&mut filter.errors, "Errors");
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.button("Clear").clicked() {
                context.output.clear();
            }
        });
    });
    ui.separator();
    let bar_id = ui.id().with("command_bar_height");
    let bar_height = ui.data(|data| data.get_temp::<f32>(bar_id)).unwrap_or(ui.spacing().interact_size.y * FIRST_FRAME_ROWS);
    let log_height = (ui.available_height() - bar_height - LAYOUT_SLACK).max(MIN_LOG_HEIGHT);
    ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), log_height), egui::Layout::top_down(egui::Align::Min), |ui| {
        ui.set_max_height(log_height);
        output_log(ui, context);
    });
    let top = ui.cursor().top();
    ui.separator();
    command_input(ui, context);
    let used = ui.cursor().top() - top;
    ui.data_mut(|data| data.insert_temp(bar_id, used));
    let bottom = ui.max_rect().bottom();
    ui.expand_to_include_y(bottom);
}

fn move_cursor_to_end(ctx: &egui::Context, id: egui::Id, text: &str) {
    if let Some(mut state) = egui::TextEdit::load_state(ctx, id) {
        let end = egui::text::CCursor::new(text.chars().count());
        state.cursor.set_char_range(Some(egui::text::CCursorRange::one(end)));
        state.store(ctx, id);
    }
}

fn command_input(ui: &mut egui::Ui, context: &mut StudioContext) {
    let id = egui::Id::new("command_bar_input");
    let playing = context.state.is_playing();
    let focused = ui.memory(|memory| memory.has_focus(id));
    let single_line = !context.state.command_bar.source.contains('\n');
    let (submit, older, newer) = if focused {
        ui.input_mut(|input| {
            (
                input.consume_key(egui::Modifiers::NONE, egui::Key::Enter),
                single_line && input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp),
                single_line && input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown),
            )
        })
    } else {
        (false, false, false)
    };
    if older || newer {
        context.state.command_bar.recall(older);
        move_cursor_to_end(ui.ctx(), id, &context.state.command_bar.source);
    }
    let mut run = submit;
    let rows = context.state.command_bar.source.split('\n').count().clamp(1, COMMAND_MAX_ROWS);
    let row_height = ui.text_style_height(&egui::TextStyle::Monospace);
    let edit_height = rows as f32 * row_height + COMMAND_EDIT_PADDING;
    let line_height = ui.spacing().interact_size.y;
    let height = edit_height.max(line_height);
    ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), height), egui::Layout::left_to_right(egui::Align::Min), |ui| {
        ui.set_max_height(height);
        let bar = &mut context.state.command_bar;
        if !CommandTarget::choices(playing).contains(&bar.target) {
            bar.target = CommandTarget::Scene;
        }
        egui::ComboBox::from_id_salt("command_bar_target")
            .width(COMMAND_TARGET_WIDTH)
            .selected_text(bar.target.label(playing))
            .show_ui(ui, |ui| {
                for choice in CommandTarget::choices(playing) {
                    ui.selectable_value(&mut bar.target, *choice, choice.label(playing)).on_hover_text(choice.hint(playing));
                }
            })
            .response
            .on_hover_text(bar.target.hint(playing));
        let width = (ui.available_width() - COMMAND_RUN_WIDTH - ui.spacing().item_spacing.x).max(60.0);
        egui::ScrollArea::vertical()
            .id_salt("command_bar_scroll")
            .max_height(edit_height)
            .min_scrolled_height(edit_height)
            .max_width(width)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.add(
                    egui::TextEdit::multiline(&mut bar.source)
                        .id(id)
                        .code_editor()
                        .desired_rows(rows)
                        .desired_width(f32::INFINITY)
                        .hint_text("Run Luau (Enter runs, Shift+Enter new line, Up/Down history)"),
                );
            });
        if ui.add_sized([COMMAND_RUN_WIDTH, line_height], egui::Button::new("Run")).on_hover_text("Run the command (Enter)").clicked() {
            run = true;
        }
    });
    if run {
        command_bar::run(context);
        ui.memory_mut(|memory| memory.request_focus(id));
    }
}

fn output_log(ui: &mut egui::Ui, context: &mut StudioContext) {
    let revision = context.output.revision();
    let grew = context.state.output_cache.0 != revision;
    if grew {
        context.state.output_cache = (revision, context.output.snapshot());
    }
    let filter = &context.state.output_filter;
    let selecting = ui.input(|input| input.pointer.primary_down() && input.pointer.press_origin().is_some());
    let pointer = ui.input(|input| input.pointer.interact_pos());
    let area = ui.available_rect_before_wrap();
    let started_inside = ui.input(|input| input.pointer.press_origin()).is_some_and(|origin| area.contains(origin));
    ui.style_mut().interaction.selectable_labels = true;
    let font = egui::TextStyle::Monospace.resolve(ui.style());
    let char_width = ui.fonts_mut(|fonts| fonts.glyph_width(&font, 'M')).max(1.0);
    let row_height = ui.text_style_height(&egui::TextStyle::Monospace);
    let spacing = ui.spacing().item_spacing.y;
    let shown = egui::ScrollArea::vertical()
        .id_salt("output_scroll")
        .auto_shrink([false, false])
        .stick_to_bottom(context.state.output_at_bottom && !selecting)
        .scroll_source(egui::containers::scroll_area::ScrollSource { drag: egui::containers::scroll_area::DragScroll::Never, ..Default::default() })
        .show_viewport(ui, |ui, viewport| {
            if selecting
                && started_inside
                && let Some(pointer) = pointer
            {
                let speed = if pointer.y < area.top() {
                    (area.top() - pointer.y).min(120.0) * 0.4 + 4.0
                } else if pointer.y > area.bottom() {
                    -((pointer.y - area.bottom()).min(120.0) * 0.4 + 4.0)
                } else {
                    0.0
                };
                let wheel = if area.contains(pointer) { ui.input(|input| input.smooth_scroll_delta().y) } else { 0.0 };
                if speed + wheel != 0.0 {
                    ui.scroll_with_delta(egui::vec2(0.0, speed + wheel));
                    ui.ctx().request_repaint();
                }
            }
            let columns = ((ui.available_width() / char_width).floor() as usize).max(8);
            let estimate = |message: &str| message.split('\n').map(|line| line.chars().count().max(1).div_ceil(columns)).sum::<usize>() as f32 * row_height + spacing;
            let margin = row_height * 6.0;
            let mut top = 0.0;
            let mut before = 0.0;
            let mut after = 0.0;
            let mut drawn = Vec::new();
            for entry in &context.state.output_cache.1 {
                let (visible, color) = match entry.level {
                    OutputLevel::Info => (filter.info, ui.visuals().text_color()),
                    OutputLevel::Warning => (filter.warnings, egui::Color32::from_rgb(240, 190, 70)),
                    OutputLevel::Error => (filter.errors, egui::Color32::from_rgb(240, 90, 90)),
                };
                if !visible {
                    continue;
                }
                let height = estimate(&entry.message);
                if top + height < viewport.min.y - margin {
                    before += height;
                } else if top > viewport.max.y + margin {
                    after += height;
                } else {
                    drawn.push((entry, color));
                }
                top += height;
            }
            if before > 0.0 {
                ui.add_space(before);
            }
            for (entry, color) in drawn {
                ui.add(egui::Label::new(egui::RichText::new(&entry.message).monospace().color(color)).wrap());
            }
            if after > 0.0 {
                ui.add_space(after);
            }
            if grew && context.state.output_at_bottom && !selecting {
                ui.scroll_to_cursor(Some(egui::Align::BOTTOM));
            }
        });
    let bottom = (shown.content_size.y - shown.inner_rect.height()).max(0.0);
    if !selecting {
        context.state.output_at_bottom = shown.state.offset.y >= bottom - 4.0;
    }
}
