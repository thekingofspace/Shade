use std::time::Duration;

use bevy_egui::egui;
use shade_core::output::OutputLevel;

use super::Action;
use super::icons::{self, Icon};
use crate::compile::{CompilePhase, CompileStatus};
use crate::state::StudioState;

const WIDTH: f32 = 430.0;
const LIST_HEIGHT: f32 = 150.0;
const STAGES: [(&str, CompilePhase); 3] = [("Prepare", CompilePhase::Preparing), ("Build", CompilePhase::Building), ("Package", CompilePhase::Packaging)];

pub fn clock(duration: Duration) -> String {
    let seconds = duration.as_secs();
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

fn accent(ui: &egui::Ui, status: &CompileStatus, cancelling: bool) -> egui::Color32 {
    let palette = crate::appearance::palette(ui.ctx());
    match status.phase {
        CompilePhase::Finished => palette.success,
        CompilePhase::Failed => palette.error,
        CompilePhase::Cancelled => ui.visuals().weak_text_color(),
        _ if cancelling => palette.warning,
        _ => ui.visuals().selection.bg_fill,
    }
}

fn title(status: &CompileStatus, cancelling: bool) -> String {
    match status.phase {
        CompilePhase::Finished => format!("{} is built", status.game),
        CompilePhase::Failed => format!("{} did not build", status.game),
        CompilePhase::Cancelled => String::from("Compile cancelled"),
        _ if cancelling => String::from("Cancelling…"),
        _ => format!("Compiling {}", status.game),
    }
}

fn stage_index(phase: CompilePhase) -> Option<usize> {
    STAGES.iter().position(|(_, stage)| *stage == phase)
}

fn stages(ui: &mut egui::Ui, status: &CompileStatus, color: egui::Color32) {
    let current = stage_index(status.phase);
    let finished = status.phase == CompilePhase::Finished;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        for (index, (label, _)) in STAGES.iter().enumerate() {
            let done = finished || current.is_some_and(|current| index < current);
            let active = current == Some(index);
            let galley = ui.painter().layout_no_wrap(label.to_string(), egui::FontId::proportional(11.5), egui::Color32::WHITE);
            let size = egui::vec2(galley.size().x + 22.0, 20.0);
            let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
            let painter = ui.painter();
            let weak = ui.visuals().weak_text_color();
            let (fill, stroke, text) = if done {
                (color.gamma_multiply(0.25), egui::Stroke::new(1.0, color), ui.visuals().strong_text_color())
            } else if active {
                (color.gamma_multiply(0.45), egui::Stroke::new(1.5, color), ui.visuals().strong_text_color())
            } else {
                (egui::Color32::TRANSPARENT, egui::Stroke::new(1.0, weak.gamma_multiply(0.6)), weak)
            };
            painter.rect(rect, 10.0, fill, stroke, egui::StrokeKind::Inside);
            let dot = egui::pos2(rect.left() + 10.0, rect.center().y);
            if done {
                painter.line(vec![dot + egui::vec2(-3.0, 0.0), dot + egui::vec2(-1.0, 2.5), dot + egui::vec2(3.0, -2.5)], egui::Stroke::new(1.5, text));
            } else {
                painter.circle_filled(dot, 2.5, if active { text } else { weak });
            }
            painter.galley(egui::pos2(rect.left() + 16.0, rect.center().y - galley.size().y / 2.0), galley, text);
            if index + 1 < STAGES.len() {
                let (line, _) = ui.allocate_exact_size(egui::vec2(14.0, 20.0), egui::Sense::hover());
                let tint = if done { color } else { weak.gamma_multiply(0.6) };
                ui.painter().line_segment([line.left_center(), line.right_center()], egui::Stroke::new(1.0, tint));
            }
        }
    });
}

fn chip(ui: &mut egui::Ui, count: usize, word: &str, color: egui::Color32) {
    egui::Frame::new().fill(color.gamma_multiply(0.18)).corner_radius(9.0).inner_margin(egui::Margin::symmetric(8, 2)).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 5.0;
            let (dot, _) = ui.allocate_exact_size(egui::vec2(8.0, 14.0), egui::Sense::hover());
            ui.painter().circle_filled(dot.center(), 3.5, color);
            ui.label(egui::RichText::new(format!("{count} {word}{}", if count == 1 { "" } else { "s" })).small().color(color));
        });
    });
}

fn short_path(shown: &str) -> String {
    let parts: Vec<&str> = shown.split(['/', '\\']).filter(|part| !part.is_empty()).collect();
    if !std::path::Path::new(shown).is_absolute() || parts.len() <= 3 {
        return shown.to_string();
    }
    format!("\u{2026}/{}", parts[parts.len() - 3..].join("/"))
}

fn diagnostics(ui: &mut egui::Ui, status: &CompileStatus, actions: &mut Vec<Action>) {
    let palette = crate::appearance::palette(ui.ctx());
    if status.errors + status.warnings == 0 {
        return;
    }
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        if status.errors > 0 {
            chip(ui, status.errors, "error", palette.error);
        }
        if status.warnings > 0 {
            chip(ui, status.warnings, "warning", palette.warning);
        }
    });
    if status.diagnostics.is_empty() {
        return;
    }
    ui.add_space(4.0);
    egui::Frame::new().fill(ui.visuals().extreme_bg_color).corner_radius(6.0).inner_margin(egui::Margin::same(6)).show(ui, |ui| {
        egui::ScrollArea::vertical().id_salt("compile_diagnostics").max_height(LIST_HEIGHT).auto_shrink([false, true]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 3.0;
            for diagnostic in status.diagnostics.iter().filter(|diagnostic| diagnostic.level == OutputLevel::Error).chain(status.diagnostics.iter().filter(|diagnostic| diagnostic.level != OutputLevel::Error)) {
                let color = if diagnostic.level == OutputLevel::Error { palette.error } else { palette.warning };
                ui.horizontal(|ui| {
                    let (dot, _) = ui.allocate_exact_size(egui::vec2(8.0, 14.0), egui::Sense::hover());
                    ui.painter().circle_filled(dot.center(), 3.0, color);
                    ui.vertical(|ui| {
                        ui.add(egui::Label::new(egui::RichText::new(&diagnostic.summary).small()).truncate());
                        if let (Some(file), Some(shown)) = (&diagnostic.file, &diagnostic.shown) {
                            let text = egui::RichText::new(format!("{}:{}", short_path(shown), diagnostic.line)).small().monospace().color(ui.visuals().hyperlink_color);
                            let link = ui.add(egui::Label::new(text).truncate().sense(egui::Sense::click()));
                            if link.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(format!("{}:{}\nOpen in the editor set in Output > Options", file.display(), diagnostic.line)).clicked() {
                                actions.push(Action::OpenSource { path: file.clone(), line: diagnostic.line });
                            }
                        }
                    });
                });
            }
        });
    });
}

fn progress(ui: &mut egui::Ui, status: &CompileStatus, color: egui::Color32) {
    let running = status.phase.running();
    let fraction = status.fraction().unwrap_or_else(|| if status.steps > 0 { status.step.saturating_sub(1) as f32 / status.steps as f32 } else { 0.0 });
    let text = match (status.phase, status.progress) {
        (CompilePhase::Building, Some((done, total))) => format!("{done} / {total} crates"),
        (CompilePhase::Finished, _) => String::from("Done"),
        (phase, _) => phase.label().to_string(),
    };
    let bar = egui::ProgressBar::new(if status.phase == CompilePhase::Finished { 1.0 } else { fraction })
        .text(egui::RichText::new(text).size(12.0))
        .fill(color)
        .corner_radius(5.0)
        .desired_height(18.0)
        .desired_width(ui.available_width())
        .animate(running && status.progress.is_none());
    ui.add(bar);
}

fn body(ui: &mut egui::Ui, status: &CompileStatus, cancelling: bool, actions: &mut Vec<Action>) {
    let palette = crate::appearance::palette(ui.ctx());
    ui.set_width(WIDTH);
    let color = accent(ui, status, cancelling);
    let running = status.phase.running();
    ui.horizontal(|ui| {
        let (glyph, _) = ui.allocate_exact_size(egui::vec2(26.0, 26.0), egui::Sense::hover());
        ui.painter().circle_filled(glyph.center(), 13.0, color.gamma_multiply(0.22));
        icons::paint(ui.painter(), glyph.shrink(5.0), Icon::Package, color);
        ui.vertical(|ui| {
            ui.label(egui::RichText::new(title(status, cancelling)).strong().size(15.0));
            let step = if status.steps > 0 && running { format!(" · step {} of {}", status.step.max(1), status.steps) } else { String::new() };
            ui.label(egui::RichText::new(format!("{}{step}", status.detail)).weak());
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if running {
                ui.spinner();
            }
            ui.label(egui::RichText::new(clock(status.elapsed())).monospace().weak());
        });
    });
    ui.add_space(6.0);
    stages(ui, status, color);
    ui.add_space(6.0);
    progress(ui, status, color);
    if running && !status.crates.is_empty() {
        ui.add(egui::Label::new(egui::RichText::new(format!("compiling {}", status.crates)).small().monospace().weak()).truncate());
    }
    if let Some(message) = status.message.as_ref().filter(|_| status.phase == CompilePhase::Failed) {
        ui.add_space(6.0);
        egui::Frame::new().fill(palette.error.gamma_multiply(0.15)).stroke(egui::Stroke::new(1.0, palette.error.gamma_multiply(0.6))).corner_radius(6.0).inner_margin(egui::Margin::same(8)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(egui::RichText::new(message).color(palette.error));
        });
    }
    diagnostics(ui, status, actions);
    if status.phase == CompilePhase::Finished && !status.folders.is_empty() {
        ui.add_space(6.0);
        for folder in &status.folders {
            ui.horizontal(|ui| {
                let (dot, _) = ui.allocate_exact_size(egui::vec2(8.0, 14.0), egui::Sense::hover());
                ui.painter().circle_filled(dot.center(), 3.0, palette.success);
                let name = folder.file_name().map(|name| name.to_string_lossy().to_string()).unwrap_or_default();
                let platform = folder.parent().and_then(|parent| parent.file_name()).map(|name| name.to_string_lossy().to_string()).unwrap_or_default();
                if ui.link(egui::RichText::new(format!("{platform}/{name}")).small()).on_hover_text(folder.display().to_string()).clicked() {
                    actions.push(Action::OpenPath(folder.clone()));
                }
            });
        }
    }
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if running {
                let cancel = egui::Button::new(egui::RichText::new(if cancelling { "Cancelling…" } else { "Cancel" }).color(palette.error)).stroke(egui::Stroke::new(1.0, palette.error.gamma_multiply(0.7)));
                if ui.add_enabled(!cancelling, cancel).on_hover_text("Stop cargo and everything it started. The previous build stays where it was.").clicked() {
                    actions.push(Action::CancelCompile);
                }
                if ui.button("Hide").on_hover_text("The compile keeps going; the Compile button on the Home tab shows this again").clicked() {
                    actions.push(Action::ShowCompile(false));
                }
            } else {
                if ui.button("Close").clicked() {
                    actions.push(Action::ShowCompile(false));
                }
                if ui.button("Compile Again").clicked() {
                    actions.push(Action::Compile);
                }
                if ui.button("Open Build Folder").clicked() {
                    actions.push(Action::OpenPath(status.output.clone()));
                }
            }
        });
    });
}

pub fn compile_window(ctx: &egui::Context, state: &StudioState, viewport: egui::Rect, actions: &mut Vec<Action>) {
    let Some(job) = &state.compile_job else {
        return;
    };
    if !state.compile_window {
        return;
    }
    let status = job.snapshot();
    if status.phase.running() {
        ctx.request_repaint_after(Duration::from_millis(150));
    }
    egui::Window::new("Compile")
        .id(egui::Id::new("compile_window"))
        .title_bar(false)
        .resizable(false)
        .collapsible(false)
        .default_pos(egui::pos2((viewport.right() - WIDTH - 36.0).max(viewport.left() + 8.0), viewport.top() + 16.0))
        .show(ctx, |ui| body(ui, &status, job.is_cancelled() && status.phase.running(), actions));
}
