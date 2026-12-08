use bevy_egui::egui;
use crate::roblox::NoteKind;
use crate::state::StudioState;
use crate::ui::Action;

const KINDS: [NoteKind; 5] = [NoteKind::Script, NoteKind::Warning, NoteKind::Emptied, NoteKind::Replaced, NoteKind::Skipped];

pub fn report_window(ctx: &egui::Context, state: &StudioState, actions: &mut Vec<Action>) {
    let Some(report) = &state.roblox_report else {
        return;
    };
    let mut open = true;
    egui::Window::new(&report.title).open(&mut open).default_width(520.0).default_height(360.0).resizable(true).collapsible(false).show(ctx, |ui| {
        ui.label(&report.summary);
        if report.notes.is_empty() {
            ui.weak("Everything converted directly.");
        }
        egui::ScrollArea::vertical().auto_shrink([false, true]).show(ui, |ui| {
            for kind in KINDS {
                let notes: Vec<_> = report.notes.iter().filter(|note| note.kind == kind).collect();
                if notes.is_empty() {
                    continue;
                }
                let color = match kind {
                    NoteKind::Script | NoteKind::Emptied | NoteKind::Warning => ui.visuals().warn_fg_color,
                    NoteKind::Skipped => ui.visuals().error_fg_color,
                    NoteKind::Replaced => ui.visuals().text_color(),
                };
                egui::CollapsingHeader::new(egui::RichText::new(format!("{} ({})", kind.title(), notes.len())).color(color)).default_open(kind == NoteKind::Script || notes.len() <= 12).show(ui, |ui| {
                    for note in notes {
                        ui.horizontal_wrapped(|ui| {
                            ui.strong(&note.path);
                            ui.label(&note.message);
                        });
                    }
                });
            }
        });
        ui.add_space(6.0);
        if ui.button("Close").clicked() {
            actions.push(Action::CloseRobloxReport);
        }
    });
    if !open {
        actions.push(Action::CloseRobloxReport);
    }
}
