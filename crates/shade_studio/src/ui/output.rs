use std::collections::{HashMap, HashSet};
use std::time::Duration;

use bevy_egui::egui;
use bevy_egui::egui::text::LayoutJob;
use bevy_egui::egui::{Color32, FontId, Stroke, TextFormat};
use shade_core::gui::text::parse_rich_text;
use shade_core::instance::{BaseScript, Instance};
use shade_core::output::{OutputEntry, OutputLevel, OutputLocation, OutputPart, OutputSink, OutputTable, OutputValue, join_parts};

use super::StudioContext;
use crate::command_bar::{self, CommandTarget};
use crate::appearance::Palette;
use crate::settings::OutputSettings;

const COMMAND_MAX_ROWS: usize = 6;
const COMMAND_RUN_WIDTH: f32 = 40.0;
const COMMAND_TARGET_WIDTH: f32 = 62.0;
const COMMAND_EDIT_PADDING: f32 = 8.0;
const MIN_LOG_HEIGHT: f32 = 20.0;
const LAYOUT_SLACK: f32 = 2.0;
const FIRST_FRAME_ROWS: f32 = 4.0;
const SEARCH_WIDTH: f32 = 150.0;
const TREE_INDENT: f32 = 18.0;
const SOURCE_WIDTH: usize = 7;
const STUDIO_SOURCE: &str = "Studio";

pub fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

pub fn studio_note(output: &OutputSink, message: &str) {
    output.write(OutputLevel::Info, message.to_string(), true, None);
}

pub fn duration_label(duration: Duration) -> String {
    let seconds = duration.as_secs();
    if seconds < 60 {
        format!("{}.{}s", seconds, duration.subsec_millis() / 100)
    } else if seconds < 3600 {
        format!("{}m {:02}s", seconds / 60, seconds % 60)
    } else {
        format!("{}h {:02}m", seconds / 3600, (seconds % 3600) / 60)
    }
}

fn source_name(entry: &OutputEntry) -> &str {
    entry.source.as_deref().unwrap_or(STUDIO_SOURCE)
}

fn source_color(ui: &egui::Ui, palette: &Palette, source: &str) -> Color32 {
    match source {
        STUDIO_SOURCE | "Compile" | "Studio Build" => ui.visuals().weak_text_color(),
        "Client" => palette.client,
        "Server" => palette.server,
        "Command" => palette.command,
        other if other.starts_with("Server:") => palette.thread,
        other => {
            let hash = other.bytes().fold(0usize, |hash, byte| hash.wrapping_mul(31).wrapping_add(byte as usize));
            palette.sources[hash % palette.sources.len()]
        }
    }
}

fn level_color(ui: &egui::Ui, palette: &Palette, level: OutputLevel) -> Color32 {
    match level {
        OutputLevel::Info => ui.visuals().text_color(),
        OutputLevel::Warning => palette.warning,
        OutputLevel::Error => palette.error,
    }
}

fn timestamp(entry: &OutputEntry) -> String {
    chrono::DateTime::<chrono::Local>::from(entry.time).format("%H:%M:%S%.3f").to_string()
}

fn contains_ignore_case(haystack: &str, needle: &str) -> bool {
    if needle.is_empty() {
        return true;
    }
    let needle = needle.as_bytes();
    haystack.as_bytes().windows(needle.len()).any(|window| window.iter().zip(needle).all(|(a, b)| a.to_ascii_lowercase() == *b))
}

#[derive(Clone, PartialEq)]
struct GroupKey {
    info: bool,
    warnings: bool,
    errors: bool,
    hidden: Vec<String>,
    needle: String,
    collapse: bool,
}

impl GroupKey {
    fn new(filter: &crate::state::OutputFilter, needle: &str, collapse: bool) -> Self {
        let mut hidden: Vec<String> = filter.hidden_sources.iter().cloned().collect();
        hidden.sort();
        Self { info: filter.info, warnings: filter.warnings, errors: filter.errors, hidden, needle: needle.to_string(), collapse }
    }

    fn shows(&self, entry: &OutputEntry) -> bool {
        let level = match entry.level {
            OutputLevel::Info => self.info,
            OutputLevel::Warning => self.warnings,
            OutputLevel::Error => self.errors,
        };
        level
            && !self.hidden.iter().any(|hidden| hidden == source_name(entry))
            && (contains_ignore_case(entry.text(), &self.needle) || entry.location.as_ref().is_some_and(|location| contains_ignore_case(&location.label(), &self.needle)))
    }
}

#[derive(Clone, Copy, PartialEq)]
struct HeightKey {
    columns: usize,
    prefix: usize,
    locations: bool,
    line_height: f32,
    row_height: f32,
    spacing: f32,
    open: u64,
}

#[derive(Default)]
struct Tally {
    warnings: usize,
    errors: usize,
    sources: HashMap<String, usize>,
}

impl Tally {
    fn count(&mut self, entry: &OutputEntry, added: bool) {
        let step = |count: &mut usize| *count = if added { *count + 1 } else { count.saturating_sub(1) };
        match entry.level {
            OutputLevel::Warning => step(&mut self.warnings),
            OutputLevel::Error => step(&mut self.errors),
            OutputLevel::Info => {}
        }
        let name = source_name(entry);
        if added {
            *self.sources.entry(name.to_string()).or_default() += 1;
        } else if let Some(count) = self.sources.get_mut(name) {
            *count -= 1;
            if *count == 0 {
                self.sources.remove(name);
            }
        }
    }
}

pub struct LogCache {
    revision: u64,
    entries: Vec<OutputEntry>,
    tally: Tally,
    group_key: Option<GroupKey>,
    groups: Vec<(usize, usize)>,
    heights: Vec<Option<f32>>,
    height_key: Option<HeightKey>,
    open: u64,
}

impl Default for LogCache {
    fn default() -> Self {
        Self {
            revision: u64::MAX,
            entries: Vec::new(),
            tally: Tally::default(),
            group_key: None,
            groups: Vec::new(),
            heights: Vec::new(),
            height_key: None,
            open: 0,
        }
    }
}

fn release(entries: Vec<OutputEntry>) {
    if !entries.is_empty() {
        shade_core::tasks::spawn_blocking(move || drop(entries));
    }
}

fn same_entry(a: &OutputEntry, b: &OutputEntry) -> bool {
    a.id == b.id && a.time == b.time && a.message == b.message
}

fn contiguous(entries: &[OutputEntry]) -> bool {
    match (entries.first(), entries.last()) {
        (Some(first), Some(last)) => last.id.checked_sub(first.id) == Some(entries.len() as u64 - 1),
        _ => true,
    }
}

fn continuation(old: &[OutputEntry], new: &[OutputEntry]) -> Option<usize> {
    if old.is_empty() {
        return Some(0);
    }
    let (first_old, first_new) = (old.first()?, new.first()?);
    if !contiguous(old) || !contiguous(new) || first_new.id < first_old.id || first_new.id + (new.len() as u64) < first_old.id + old.len() as u64 {
        return None;
    }
    let trimmed = (first_new.id - first_old.id).min(old.len() as u64) as usize;
    let kept = old.len() - trimmed;
    if kept > 0 && !(same_entry(&old[trimmed], &new[0]) && same_entry(&old[old.len() - 1], &new[kept - 1])) {
        return None;
    }
    Some(trimmed)
}

impl LogCache {
    fn refresh(&mut self, output: &OutputSink, open: &mut HashSet<(u64, Vec<u32>)>) -> bool {
        let revision = output.revision();
        if revision == self.revision {
            return false;
        }
        let entries = output.snapshot();
        match continuation(&self.entries, &entries) {
            Some(trimmed) => self.advance(entries, trimmed),
            None => self.reset(entries),
        }
        self.revision = revision;
        if self.entries.is_empty() {
            open.clear();
            self.open += 1;
        }
        true
    }

    fn reset(&mut self, entries: Vec<OutputEntry>) {
        self.tally = Tally::default();
        for entry in &entries {
            self.tally.count(entry, true);
        }
        release(std::mem::replace(&mut self.entries, entries));
        self.group_key = None;
        self.groups.clear();
        self.heights.clear();
    }

    fn advance(&mut self, entries: Vec<OutputEntry>, trimmed: usize) {
        let kept = self.entries.len() - trimmed;
        let old = std::mem::replace(&mut self.entries, entries);
        for entry in &old[..trimmed] {
            self.tally.count(entry, false);
        }
        release(old);
        for entry in &self.entries[kept..] {
            self.tally.count(entry, true);
        }
        let appended = kept..self.entries.len();
        let Some(key) = self.group_key.clone() else {
            return;
        };
        if trimmed > 0 {
            let first_kept = self.groups.partition_point(|(start, _)| *start < trimmed);
            let region_end = self.groups.get(first_kept).map_or(kept, |(start, _)| *start - trimmed);
            let mut head: Vec<(usize, usize)> = Vec::new();
            for index in 0..region_end {
                let entry = &self.entries[index];
                if !key.shows(entry) {
                    continue;
                }
                if key.collapse
                    && let Some((start, count)) = head.last_mut()
                    && self.entries[*start].same_as(entry)
                {
                    *count += 1;
                    continue;
                }
                head.push((index, 1));
            }
            let mut groups = Vec::with_capacity(head.len() + self.groups.len() - first_kept);
            let mut heights = Vec::with_capacity(groups.capacity());
            heights.extend(head.iter().map(|_| None));
            groups.extend(head);
            groups.extend(self.groups[first_kept..].iter().map(|(start, count)| (start - trimmed, *count)));
            heights.extend_from_slice(&self.heights[first_kept..]);
            self.groups = groups;
            self.heights = heights;
        }
        for index in appended {
            let entry = &self.entries[index];
            if !key.shows(entry) {
                continue;
            }
            if key.collapse
                && let Some((start, count)) = self.groups.last_mut()
                && self.entries[*start].same_as(entry)
            {
                *count += 1;
                if let Some(height) = self.heights.last_mut() {
                    *height = None;
                }
                continue;
            }
            self.groups.push((index, 1));
            self.heights.push(None);
        }
    }

    fn regroup(&mut self, key: GroupKey) {
        if self.group_key.as_ref() == Some(&key) {
            return;
        }
        self.groups.clear();
        for (index, entry) in self.entries.iter().enumerate() {
            if !key.shows(entry) {
                continue;
            }
            if key.collapse
                && let Some((start, count)) = self.groups.last_mut()
                && self.entries[*start].same_as(entry)
            {
                *count += 1;
                continue;
            }
            self.groups.push((index, 1));
        }
        self.heights = vec![None; self.groups.len()];
        self.group_key = Some(key);
    }
}

pub fn output_panel(ui: &mut egui::Ui, context: &mut StudioContext) {
    let grew = {
        let state = &mut *context.state;
        state.output_log.refresh(&context.output, &mut state.output_open)
    };
    header(ui, context);
    ui.separator();
    let bar_id = ui.id().with("command_bar_height");
    let bar_height = ui.data(|data| data.get_temp::<f32>(bar_id)).unwrap_or(ui.spacing().interact_size.y * FIRST_FRAME_ROWS);
    let log_height = (ui.available_height() - bar_height - LAYOUT_SLACK).max(MIN_LOG_HEIGHT);
    ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), log_height), egui::Layout::top_down(egui::Align::Min), |ui| {
        ui.set_max_height(log_height);
        output_log(ui, context, grew);
    });
    let top = ui.cursor().top();
    ui.separator();
    command_input(ui, context);
    let used = ui.cursor().top() - top;
    ui.data_mut(|data| data.insert_temp(bar_id, used));
    let bottom = ui.max_rect().bottom();
    ui.expand_to_include_y(bottom);
}

fn header(ui: &mut egui::Ui, context: &mut StudioContext) {
    let tally = &context.state.output_log.tally;
    let (warnings, errors) = (tally.warnings, tally.errors);
    let mut sources: Vec<String> = tally.sources.keys().cloned().collect();
    for hidden in &context.state.output_filter.hidden_sources {
        if !sources.contains(hidden) {
            sources.push(hidden.clone());
        }
    }
    sources.sort_by_key(|source| match source.as_str() {
        STUDIO_SOURCE => (0, String::new()),
        "Client" => (1, String::new()),
        "Server" => (2, String::new()),
        other if other.starts_with("Server:") => (2, other.to_string()),
        other => (3, other.to_string()),
    });
    ui.horizontal_wrapped(|ui| {
        ui.heading("Output");
        ui.separator();
        let filter = &mut context.state.output_filter;
        ui.checkbox(&mut filter.info, "Info");
        let warning_label = egui::RichText::new(format!("Warnings {warnings}"));
        let palette = crate::appearance::palette(ui.ctx());
        ui.checkbox(&mut filter.warnings, if warnings > 0 { warning_label.color(palette.warning) } else { warning_label });
        let error_label = egui::RichText::new(format!("Errors {errors}"));
        ui.checkbox(&mut filter.errors, if errors > 0 { error_label.color(palette.error) } else { error_label });
        if !sources.is_empty() {
            ui.separator();
            for source in &sources {
                let shown = !filter.hidden_sources.contains(source);
                let color = if shown { source_color(ui, &palette, source) } else { ui.visuals().weak_text_color() };
                let mut text = egui::RichText::new(source.as_str()).color(color);
                if !shown {
                    text = text.strikethrough();
                }
                let response = ui.add(egui::Button::new(text).frame(false)).on_hover_text(if shown { format!("Hide {source} output") } else { format!("Show {source} output") });
                if response.clicked() {
                    if shown {
                        filter.hidden_sources.insert(source.clone());
                    } else {
                        filter.hidden_sources.remove(source);
                    }
                }
            }
        }
        ui.separator();
        ui.add(egui::TextEdit::singleline(&mut filter.search).hint_text("Search").desired_width(SEARCH_WIDTH));
        if !filter.search.is_empty() && ui.small_button("x").on_hover_text("Clear the search").clicked() {
            filter.search.clear();
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.button("Clear").clicked() {
                context.output.clear();
            }
            let options = ui.button("Options");
            egui::Popup::menu(&options).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
                options_menu(ui, &mut context.settings.output);
            });
        });
    });
}

pub fn options_menu(ui: &mut egui::Ui, settings: &mut OutputSettings) {
    ui.checkbox(&mut settings.timestamps, "Show timestamps");
    ui.checkbox(&mut settings.sources, "Show where output came from");
    ui.checkbox(&mut settings.locations, "Show script locations");
    ui.checkbox(&mut settings.collapse, "Group repeated messages");
    ui.separator();
    ui.checkbox(&mut settings.clear_on_play, "Clear when Play starts");
    ui.checkbox(&mut settings.log_saves, "Log every save");
    ui.separator();
    ui.label("Open scripts with");
    ui.add(egui::TextEdit::singleline(&mut settings.editor_command).hint_text("code --goto {file}:{line}").desired_width(220.0));
    ui.weak("Empty opens the file with the system default app.");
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
        let custom = !context.state.custom_tree.children().is_empty();
        let bar = &mut context.state.command_bar;
        if !CommandTarget::choices(playing, custom).contains(&bar.target) {
            bar.target = CommandTarget::Scene;
        }
        egui::ComboBox::from_id_salt("command_bar_target")
            .width(COMMAND_TARGET_WIDTH)
            .selected_text(bar.target.label(playing))
            .show_ui(ui, |ui| {
                for choice in CommandTarget::choices(playing, custom) {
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

fn open_lines(table: &OutputTable, id: u64, path: &mut Vec<u32>, open: &HashSet<(u64, Vec<u32>)>) -> usize {
    let mut lines = 1 + usize::from(table.omitted > 0);
    for (index, field) in table.fields.iter().enumerate() {
        lines += 1;
        if let OutputValue::Table(inner) = &field.value
            && !inner.is_empty()
        {
            path.push(index as u32);
            if open.contains(&(id, path.clone())) {
                lines += open_lines(inner, id, path, open);
            }
            path.pop();
        }
    }
    lines
}

struct LogStyle {
    font: FontId,
    char_width: f32,
    line_height: f32,
    weak: Color32,
    strong: Color32,
    text: Color32,
    palette: Palette,
}

struct LogOutcome {
    toggles: Vec<(u64, Vec<u32>)>,
    open: Option<OutputLocation>,
    copy_all: bool,
}

fn format(style: &LogStyle, color: Color32) -> TextFormat {
    TextFormat::simple(style.font.clone(), color)
}

fn to_color(color: shade_core::datatypes::Color3) -> Color32 {
    let channel = |value: f32| (value.clamp(0.0, 1.0) * 255.0).round() as u8;
    Color32::from_rgb(channel(color.r), channel(color.g), channel(color.b))
}

fn append_message(job: &mut LayoutJob, style: &LogStyle, text: &str, rich: bool, color: Color32) {
    if !rich || !(text.contains('<') || text.contains('&')) {
        job.append(text, 0.0, format(style, color));
        return;
    }
    for run in parse_rich_text(text) {
        let mut run_format = format(style, run.color.map(to_color).unwrap_or(if run.bold { style.strong } else { color }));
        if let Some(transparency) = run.transparency {
            run_format.color = run_format.color.gamma_multiply(1.0 - transparency);
        }
        run_format.italics = run.italic;
        if run.underline {
            run_format.underline = Stroke::new(1.0, run_format.color);
        }
        if run.strikethrough {
            run_format.strikethrough = Stroke::new(1.0, run_format.color);
        }
        job.append(&run.text, 0.0, run_format);
    }
}

fn value_color(style: &LogStyle, text: &str) -> Color32 {
    if text.starts_with('"') {
        style.palette.string
    } else if text.parse::<f64>().is_ok() || matches!(text, "inf" | "-inf" | "nan" | "-nan") {
        style.palette.number
    } else if matches!(text, "true" | "false" | "nil") {
        style.palette.keyword
    } else {
        style.text
    }
}

fn arrow(ui: &mut egui::Ui, style: &LogStyle, open: bool) -> bool {
    let (_, response) = ui.allocate_exact_size(egui::vec2(style.line_height, style.line_height), egui::Sense::click());
    egui::collapsing_header::paint_default_icon(ui, if open { 1.0 } else { 0.0 }, &response);
    response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

fn tree_line(ui: &mut egui::Ui, style: &LogStyle, base: f32, depth: usize, job: LayoutJob) -> egui::Response {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.add_space(base + depth as f32 * TREE_INDENT + style.line_height);
        ui.add(egui::Label::new(job).wrap())
    })
    .inner
}

#[allow(clippy::too_many_arguments)]
fn draw_table(ui: &mut egui::Ui, style: &LogStyle, base: f32, table: &OutputTable, id: u64, path: &mut Vec<u32>, depth: usize, open: &HashSet<(u64, Vec<u32>)>, outcome: &mut LogOutcome) {
    let count = table.fields.len();
    for (index, field) in table.fields.iter().enumerate() {
        let comma = if index + 1 < count || table.omitted > 0 { "," } else { "" };
        path.push(index as u32);
        let mut job = LayoutJob::default();
        job.append(&field.key, 0.0, format(style, style.text));
        job.append(" = ", 0.0, format(style, style.weak));
        match &field.value {
            OutputValue::Table(inner) if !inner.is_empty() => {
                let is_open = open.contains(&(id, path.clone()));
                job.append(if is_open { "{" } else { "{...}" }, 0.0, format(style, style.weak));
                if !is_open {
                    job.append(comma, 0.0, format(style, style.weak));
                }
                let toggled = ui
                    .horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        ui.add_space(base + depth as f32 * TREE_INDENT);
                        let arrow_clicked = arrow(ui, style, is_open);
                        let label = ui.add(egui::Label::new(job).wrap().selectable(false).sense(egui::Sense::click()));
                        arrow_clicked || label.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
                    })
                    .inner;
                if toggled {
                    outcome.toggles.push((id, path.clone()));
                }
                if is_open {
                    draw_table(ui, style, base, inner, id, path, depth + 1, open, outcome);
                    let mut close = LayoutJob::default();
                    close.append(&format!("}}{comma}"), 0.0, format(style, style.weak));
                    tree_line(ui, style, base, depth, close);
                }
            }
            OutputValue::Table(_) => {
                job.append(&format!("{{}}{comma}"), 0.0, format(style, style.weak));
                tree_line(ui, style, base, depth, job);
            }
            OutputValue::Text(text) => {
                job.append(text, 0.0, format(style, value_color(style, text)));
                job.append(comma, 0.0, format(style, style.weak));
                tree_line(ui, style, base, depth, job);
            }
        }
        path.pop();
    }
    if table.omitted > 0 {
        let mut job = LayoutJob::default();
        job.append(&format!("... {} more", table.omitted), 0.0, format(style, style.weak));
        tree_line(ui, style, base, depth, job);
    }
}

fn copy_text(entry: &OutputEntry, count: usize, settings: &OutputSettings) -> String {
    let mut text = String::new();
    if settings.timestamps {
        text.push_str(&timestamp(entry));
        text.push_str("  ");
    }
    if settings.sources {
        text.push_str(&format!("{:<SOURCE_WIDTH$}  ", source_name(entry)));
    }
    match &entry.parts {
        Some(parts) => text.push_str(&shade_core::gui::text::content_text(&join_parts(parts, true), entry.rich)),
        None => text.push_str(entry.text()),
    }
    if count > 1 {
        text.push_str(&format!("  x{count}"));
    }
    if let Some(location) = &entry.location {
        text.push_str("  -- ");
        text.push_str(&location.label());
    }
    text
}

#[allow(clippy::too_many_arguments)]
fn draw_group(ui: &mut egui::Ui, style: &LogStyle, entries: &[OutputEntry], start: usize, count: usize, settings: &OutputSettings, open: &HashSet<(u64, Vec<u32>)>, outcome: &mut LogOutcome) {
    let first = &entries[start];
    let entry = &entries[start + count - 1];
    let color = match entry.level {
        OutputLevel::Info => style.text,
        level => level_color(ui, &style.palette, level),
    };
    let mut prefix = LayoutJob::default();
    let mut prefix_chars = 0;
    if settings.timestamps {
        prefix_chars += 14;
        prefix.append(&timestamp(entry), 0.0, format(style, style.weak));
        prefix.append("  ", 0.0, format(style, style.weak));
    }
    if settings.sources {
        let name = source_name(entry);
        prefix_chars += name.chars().count().max(SOURCE_WIDTH) + 2;
        prefix.append(&format!("{name:<SOURCE_WIDTH$}"), 0.0, format(style, source_color(ui, &style.palette, name)));
        prefix.append("  ", 0.0, format(style, style.weak));
    }
    let mut responses: Vec<egui::Response> = Vec::new();
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        match &entry.parts {
            None => {
                let mut job = prefix;
                append_message(&mut job, style, entry.message.trim_end(), entry.rich, color);
                responses.push(ui.add(egui::Label::new(job).wrap()));
            }
            Some(parts) => {
                if !prefix.sections.is_empty() {
                    responses.push(ui.add(egui::Label::new(prefix).wrap()));
                }
                for (index, part) in parts.iter().enumerate() {
                    if index > 0 {
                        responses.push(ui.add(egui::Label::new(LayoutJob::single_section(String::from(" "), format(style, color)))));
                    }
                    match part {
                        OutputPart::Text(text) => {
                            let mut job = LayoutJob::default();
                            append_message(&mut job, style, text, entry.rich, color);
                            responses.push(ui.add(egui::Label::new(job).wrap()));
                        }
                        OutputPart::Table(table) if table.is_empty() => {
                            responses.push(ui.add(egui::Label::new(LayoutJob::single_section(String::from("{}"), format(style, style.weak)))));
                        }
                        OutputPart::Table(_) => {
                            let key = (first.id, vec![index as u32]);
                            let is_open = open.contains(&key);
                            let arrow_clicked = arrow(ui, style, is_open);
                            let label = ui.add(
                                egui::Label::new(LayoutJob::single_section(String::from(if is_open { "{" } else { "{...}" }), format(style, style.weak)))
                                    .selectable(false)
                                    .sense(egui::Sense::click()),
                            );
                            if arrow_clicked || label.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                                outcome.toggles.push(key);
                            }
                        }
                    }
                }
            }
        }
        if count > 1 {
            responses.push(ui.add(egui::Label::new(LayoutJob::single_section(format!("  x{count}"), format(style, style.weak)))));
        }
        if settings.locations
            && let Some(location) = &entry.location
        {
            let link = ui
                .add(egui::Label::new(LayoutJob::single_section(format!("  {}", location.label()), format(style, style.weak))).selectable(false).sense(egui::Sense::click()))
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text("Open the script at this line");
            if link.clicked() {
                outcome.open = Some(location.clone());
            }
        }
    });
    if let Some(response) = responses.into_iter().reduce(|a, b| a.union(b)) {
        response.context_menu(|ui| {
            if ui.button("Copy").clicked() {
                ui.ctx().copy_text(copy_text(entry, count, settings));
            }
            if ui.button("Copy all").clicked() {
                outcome.copy_all = true;
            }
            if let Some(location) = &entry.location
                && ui.button(format!("Open {}", location.label())).clicked()
            {
                outcome.open = Some(location.clone());
            }
        });
    }
    if let Some(parts) = &entry.parts {
        for (index, part) in parts.iter().enumerate() {
            if let OutputPart::Table(table) = part {
                let mut path = vec![index as u32];
                if !table.is_empty() && open.contains(&(first.id, path.clone())) {
                    let base = prefix_chars as f32 * style.char_width;
                    draw_table(ui, style, base, table, first.id, &mut path, 1, open, outcome);
                    let mut close = LayoutJob::default();
                    close.append("}", 0.0, format(style, style.weak));
                    tree_line(ui, style, base, 0, close);
                }
            }
        }
    }
}

fn output_log(ui: &mut egui::Ui, context: &mut StudioContext, grew: bool) {
    let settings = context.settings.output.clone();
    let selecting = ui.input(|input| input.pointer.primary_down() && input.pointer.press_origin().is_some());
    let pointer = ui.input(|input| input.pointer.interact_pos());
    let area = ui.available_rect_before_wrap();
    let started_inside = ui.input(|input| input.pointer.press_origin()).is_some_and(|origin| area.contains(origin));
    ui.style_mut().interaction.selectable_labels = true;
    let font = egui::TextStyle::Monospace.resolve(ui.style());
    let char_width = ui.fonts_mut(|fonts| fonts.glyph_width(&font, 'M')).max(1.0);
    let row_height = ui.text_style_height(&egui::TextStyle::Monospace);
    let line_height = row_height.max(ui.spacing().interact_size.y);
    let spacing = ui.spacing().item_spacing.y;
    let style = LogStyle {
        font,
        char_width,
        line_height: row_height,
        weak: ui.visuals().weak_text_color(),
        strong: ui.visuals().strong_text_color(),
        text: ui.visuals().text_color(),
        palette: crate::appearance::palette(ui.ctx()),
    };
    let needle = context.state.output_filter.search.to_ascii_lowercase();
    let key = GroupKey::new(&context.state.output_filter, &needle, settings.collapse);
    let mut log = std::mem::take(&mut context.state.output_log);
    log.regroup(key);
    let state = &*context.state;
    let entries = &log.entries;
    let groups = &log.groups;
    let heights = &mut log.heights;
    let height_key = &mut log.height_key;
    let open_generation = log.open;
    let mut outcome = LogOutcome { toggles: Vec::new(), open: None, copy_all: false };
    let shown = egui::ScrollArea::vertical()
        .id_salt("output_scroll")
        .auto_shrink([false, false])
        .stick_to_bottom(state.output_at_bottom && !selecting)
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
            let prefix = if settings.timestamps { 14 } else { 0 } + if settings.sources { SOURCE_WIDTH + 2 } else { 0 };
            let estimate = |start: usize, count: usize| {
                let entry = &entries[start + count - 1];
                let extra = prefix + entry.location.as_ref().filter(|_| settings.locations).map_or(0, |location| location.label().len() + 2) + if count > 1 { 6 } else { 0 };
                let rows: usize = entry.text().split('\n').enumerate().map(|(line, text)| (text.chars().count() + if line == 0 { extra } else { 0 }).max(1).div_ceil(columns)).sum();
                let mut height = if rows <= 1 { line_height } else { rows as f32 * row_height } + spacing;
                if let Some(parts) = &entry.parts {
                    let id = entries[start].id;
                    for (index, part) in parts.iter().enumerate() {
                        if let OutputPart::Table(table) = part {
                            let mut path = vec![index as u32];
                            if state.output_open.contains(&(id, path.clone())) {
                                height += open_lines(table, id, &mut path, &state.output_open) as f32 * (line_height + spacing);
                            }
                        }
                    }
                }
                height
            };
            let wanted = HeightKey { columns, prefix, locations: settings.locations, line_height, row_height, spacing, open: open_generation };
            if *height_key != Some(wanted) {
                heights.iter_mut().for_each(|height| *height = None);
                *height_key = Some(wanted);
            }
            let margin = row_height * 6.0;
            let mut top = 0.0;
            let mut before = 0.0;
            let mut after = 0.0;
            let mut drawn = Vec::new();
            for (&(start, count), known) in groups.iter().zip(heights.iter_mut()) {
                let height = *known.get_or_insert_with(|| estimate(start, count));
                if top + height < viewport.min.y - margin {
                    before += height;
                } else if top > viewport.max.y + margin {
                    after += height;
                } else {
                    drawn.push((start, count));
                }
                top += height;
            }
            if before > 0.0 {
                ui.add_space(before);
            }
            for (start, count) in drawn {
                draw_group(ui, &style, entries, start, count, &settings, &state.output_open, &mut outcome);
            }
            if after > 0.0 {
                ui.add_space(after);
            }
            if grew && state.output_at_bottom && !selecting {
                ui.scroll_to_cursor(Some(egui::Align::BOTTOM));
            }
        });
    if outcome.copy_all {
        let text = groups.iter().map(|&(start, count)| copy_text(&entries[start + count - 1], count, &settings)).collect::<Vec<_>>().join("\n");
        ui.ctx().copy_text(text);
    }
    let bottom = (shown.content_size.y - shown.inner_rect.height()).max(0.0);
    if !selecting {
        context.state.output_at_bottom = shown.state.offset.y >= bottom - 4.0;
    }
    if !outcome.toggles.is_empty() {
        log.open += 1;
    }
    for key in outcome.toggles {
        if !context.state.output_open.remove(&key) {
            context.state.output_open.insert(key);
        }
    }
    context.state.output_log = log;
    if let Some(location) = outcome.open {
        open_location(context, &location);
    }
}

fn script_path(context: &StudioContext, chunk: &str) -> Option<String> {
    let mut roots: Vec<Instance> = Vec::new();
    if let Some(game) = context.active.0.clone() {
        roots.push(game);
    }
    roots.extend(context.state.trees());
    roots.iter().find_map(|root| {
        root.descendants()
            .into_iter()
            .filter(|instance| instance.full_name() == chunk)
            .find_map(|instance| instance.cast::<BaseScript>().map(|script| script.source_path()))
            .filter(|path| !path.trim().is_empty())
    })
}

fn open_location(context: &mut StudioContext, location: &OutputLocation) {
    let path = location.path.as_deref().map(str::to_string).filter(|path| !path.trim().is_empty()).or_else(|| script_path(context, &location.chunk));
    let Some(path) = path else {
        context.state.status = format!("Could not find the script {}", location.chunk);
        return;
    };
    let absolute = context.state.project.resolve(&path);
    let command = context.settings.output.editor_command.trim().to_string();
    context.state.open_in_editor(&command, absolute, location.line);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn next(seed: &mut u64) -> u64 {
        *seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        *seed >> 33
    }

    fn key(variant: u64) -> GroupKey {
        let mut filter = crate::state::OutputFilter::default();
        filter.info = variant % 5 != 1;
        filter.warnings = variant % 7 != 2;
        if variant % 3 == 0 {
            filter.hidden_sources.insert(String::from("Client"));
        }
        let needle = if variant % 4 == 3 { "b" } else { "" };
        GroupKey::new(&filter, needle, variant % 6 != 5)
    }

    #[test]
    fn incremental_output_matches_a_fresh_scan() {
        for variant in 0..24u64 {
            let sink = OutputSink::with_limits(40, usize::MAX);
            let sources = [sink.clone(), sink.with_source("Client"), sink.with_source("Server")];
            let mut seed = variant + 1;
            let mut cache = LogCache::default();
            let mut open = HashSet::new();
            for _ in 0..400 {
                let roll = next(&mut seed) % 100;
                if roll < 2 {
                    sink.clear();
                } else {
                    for _ in 0..next(&mut seed) % 9 {
                        let level = match next(&mut seed) % 6 {
                            0 => OutputLevel::Warning,
                            1 => OutputLevel::Error,
                            _ => OutputLevel::Info,
                        };
                        let message = ["a", "b", "ab"][(next(&mut seed) % 3) as usize];
                        sources[(next(&mut seed) % 3) as usize].push(level, message);
                    }
                }
                cache.refresh(&sink, &mut open);
                cache.regroup(key(variant));
                let mut fresh = LogCache::default();
                fresh.refresh(&sink, &mut HashSet::new());
                fresh.regroup(key(variant));
                assert_eq!(cache.groups, fresh.groups);
                assert_eq!(cache.heights.len(), cache.groups.len());
                assert_eq!((cache.tally.warnings, cache.tally.errors), (fresh.tally.warnings, fresh.tally.errors));
                assert_eq!(cache.tally.sources, fresh.tally.sources);
            }
        }
    }
}
