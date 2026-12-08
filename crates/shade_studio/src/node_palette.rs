use bevy_egui::egui;
use egui_snarl::{InPinId, OutPinId};

const WIDTH: f32 = 220.0;
const HEIGHT: f32 = 360.0;

#[derive(Clone, Debug)]
pub enum WireSource {
    Out(Vec<OutPinId>),
    In(Vec<InPinId>),
}

pub struct PaletteEntry {
    pub category: String,
    pub name: String,
    pub description: String,
}

pub enum PaletteResult {
    Open,
    Closed,
    Chosen(String),
    Comment,
}

pub struct NodePalette {
    pub graph_pos: egui::Pos2,
    pub source: Option<WireSource>,
    screen_pos: egui::Pos2,
    search: String,
    fresh: bool,
}

impl NodePalette {
    pub fn new(graph_pos: egui::Pos2, screen_pos: egui::Pos2, source: Option<WireSource>) -> Self {
        Self { graph_pos, source, screen_pos, search: String::new(), fresh: true }
    }

    pub fn show(&mut self, ctx: &egui::Context, id: egui::Id, entries: &[PaletteEntry]) -> PaletteResult {
        let mut result = PaletteResult::Open;
        let query = self.search.trim().to_lowercase();
        let matches: Vec<&PaletteEntry> = entries
            .iter()
            .filter(|entry| query.is_empty() || entry.name.to_lowercase().contains(&query) || entry.category.to_lowercase().contains(&query))
            .collect();
        let area = egui::Area::new(id).order(egui::Order::Foreground).fixed_pos(self.screen_pos).constrain(true).show(ctx, |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.set_width(WIDTH);
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("Add Node").strong());
                    if self.source.is_none() {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button("Comment").on_hover_text("Add a comment box here, or around the selected nodes (C)").clicked() {
                                result = PaletteResult::Comment;
                            }
                        });
                    }
                });
                let field = ui.add(egui::TextEdit::singleline(&mut self.search).hint_text("Search nodes").desired_width(f32::INFINITY));
                if self.fresh {
                    field.request_focus();
                }
                if (field.has_focus() || field.lost_focus()) && ui.input(|input| input.key_pressed(egui::Key::Enter))
                    && let Some(first) = matches.first()
                {
                    result = PaletteResult::Chosen(first.name.clone());
                }
                ui.separator();
                egui::ScrollArea::vertical().max_height(HEIGHT).auto_shrink([false, true]).show(ui, |ui| {
                    let mut pick = |ui: &mut egui::Ui, entry: &PaletteEntry| {
                        let mut button = ui.add(egui::Button::new(&entry.name).frame(false));
                        if !entry.description.is_empty() {
                            button = button.on_hover_text(&entry.description);
                        }
                        if button.clicked() {
                            result = PaletteResult::Chosen(entry.name.clone());
                        }
                    };
                    if query.is_empty() {
                        let mut categories: Vec<&str> = Vec::new();
                        for entry in entries {
                            if !categories.contains(&entry.category.as_str()) {
                                categories.push(&entry.category);
                            }
                        }
                        for category in categories {
                            egui::CollapsingHeader::new(category).id_salt((id, category)).show(ui, |ui| {
                                for entry in entries.iter().filter(|entry| entry.category == category) {
                                    pick(ui, entry);
                                }
                            });
                        }
                    } else if matches.is_empty() {
                        ui.weak("No matching nodes");
                    } else {
                        for entry in &matches {
                            pick(ui, entry);
                        }
                    }
                });
            });
        });
        let clicked_outside = !self.fresh && ctx.input(|input| input.pointer.any_pressed()) && !area.response.contains_pointer();
        if clicked_outside || ctx.input(|input| input.key_pressed(egui::Key::Escape)) {
            result = PaletteResult::Closed;
        }
        self.fresh = false;
        result
    }
}
