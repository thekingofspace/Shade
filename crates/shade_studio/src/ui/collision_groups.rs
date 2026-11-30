use bevy_egui::egui;
use shade_core::instance::collision::{CollisionGroups, DEFAULT_GROUP, MAX_GROUPS, validate_group_name};
use shade_core::instance::parts::BasePartState;
use shade_core::instance::{Instance, game};

use super::Action;
use crate::state::StudioState;

const NAME_COLUMN: f32 = 110.0;

fn parts_in_group(game: &Instance, group: &str) -> Vec<Instance> {
    game.descendants()
        .into_iter()
        .filter(|instance| instance.is_a("BasePart") && instance.with_state(|state: &BasePartState| state.collision_group == group).unwrap_or(false))
        .collect()
}

fn retag(game: &Instance, from: &str, to: &str) -> Vec<(Instance, String)> {
    parts_in_group(game, from).into_iter().map(|part| (part, to.to_string())).collect()
}

pub fn collision_groups_window(ctx: &egui::Context, state: &StudioState, actions: &mut Vec<Action>) {
    if !state.collision_groups_open {
        return;
    }
    let game = state.displayed_game();
    let service = game::get_service(&game, "PhysicsService");
    let groups = service.as_ref().and_then(|service| service.with_state(|groups: &CollisionGroups| groups.clone())).unwrap_or_default();
    let selected: Vec<Instance> = state.selected_instances().into_iter().filter(|instance| instance.is_a("BasePart")).collect();
    let mut counts: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for instance in game.descendants() {
        if let Some(group) = instance.with_state(|state: &BasePartState| state.collision_group.clone()) {
            *counts.entry(group).or_default() += 1;
        }
    }
    let mut open = true;
    egui::Window::new("Collision Groups").open(&mut open).default_width(440.0).resizable(true).show(ctx, |ui| {
        let Some(service) = service else {
            ui.label("This scene has no PhysicsService yet.");
            if ui.button("Create PhysicsService").clicked() {
                actions.push(Action::EnsurePhysicsService);
            }
            return;
        };
        let edit = |groups: CollisionGroups, retag: Vec<(Instance, String)>| Action::EditCollisionGroups { service: service.clone(), groups, retag };
        ui.label(egui::RichText::new("Groups").strong());
        let form_id = egui::Id::new("collision_group_new");
        let mut name: String = ui.data_mut(|data| data.get_temp(form_id)).unwrap_or_default();
        ui.horizontal(|ui| {
            let field = ui.add(egui::TextEdit::singleline(&mut name).hint_text("New group name").desired_width(160.0));
            let trimmed = name.trim().to_string();
            let valid = validate_group_name(&trimmed).is_ok() && !groups.contains(&trimmed) && groups.names().len() < MAX_GROUPS;
            let submit = field.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
            if ui.add_enabled(valid, egui::Button::new("+ Add Group")).clicked() || (submit && valid) {
                let mut next = groups.clone();
                if next.register(&trimmed).is_ok() {
                    actions.push(edit(next, Vec::new()));
                    name.clear();
                }
            }
        });
        ui.data_mut(|data| data.insert_temp(form_id, name));
        ui.add_space(4.0);
        egui::Grid::new("collision_group_rows").num_columns(4).striped(true).spacing([8.0, 4.0]).show(ui, |ui| {
            for group in groups.names().to_vec() {
                let default = group == DEFAULT_GROUP;
                let height = ui.spacing().interact_size.y;
                if default {
                    ui.add_sized([NAME_COLUMN, height], egui::Label::new(egui::RichText::new(&group).strong()));
                } else {
                    let rename_id = egui::Id::new(("collision_group_rename", &group));
                    let mut text: String = ui.data_mut(|data| data.get_temp(rename_id)).unwrap_or_else(|| group.clone());
                    let field = ui.add_sized([NAME_COLUMN, height], egui::TextEdit::singleline(&mut text));
                    if field.lost_focus() {
                        let wanted = text.trim().to_string();
                        if wanted != group {
                            let mut next = groups.clone();
                            if next.rename(&group, &wanted).is_ok() {
                                actions.push(edit(next, retag(&game, &group, &wanted)));
                            }
                        }
                        ui.data_mut(|data| data.remove::<String>(rename_id));
                    } else if field.has_focus() {
                        ui.data_mut(|data| data.insert_temp(rename_id, text));
                    }
                }
                let count = counts.get(group.as_str()).copied().unwrap_or(0);
                ui.weak(format!("{count} part{}", if count == 1 { "" } else { "s" }));
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(!selected.is_empty(), egui::Button::new("Assign"))
                        .on_hover_text("Put the selected parts in this group")
                        .on_disabled_hover_text("Select parts first")
                        .clicked()
                    {
                        actions.push(Action::AssignCollisionGroup { parts: selected.clone(), group: group.clone() });
                    }
                    if ui.add_enabled(count > 0, egui::Button::new("Select")).on_hover_text("Select every part in this group").clicked() {
                        actions.push(Action::SelectMany(parts_in_group(&game, &group), false));
                    }
                });
                if default {
                    ui.label("");
                } else if ui.small_button("×").on_hover_text("Delete the group; its parts go back to Default").clicked() {
                    let mut next = groups.clone();
                    if next.unregister(&group).is_ok() {
                        actions.push(edit(next, retag(&game, &group, DEFAULT_GROUP)));
                    }
                }
                ui.end_row();
            }
        });
        ui.add_space(8.0);
        ui.label(egui::RichText::new("Which groups collide").strong());
        ui.weak("Unticked pairs pass through each other.");
        egui::ScrollArea::both().max_height(320.0).show(ui, |ui| {
            egui::Grid::new("collision_group_matrix").spacing([6.0, 4.0]).show(ui, |ui| {
                ui.label("");
                for column in groups.names() {
                    ui.label(egui::RichText::new(column).small()).on_hover_text(column);
                }
                ui.end_row();
                let names = groups.names().to_vec();
                for (row_index, row) in names.iter().enumerate() {
                    ui.label(row);
                    for (column_index, column) in names.iter().enumerate() {
                        if column_index < row_index {
                            ui.label("");
                            continue;
                        }
                        let mut collidable = groups.collidable(row, column);
                        if ui.checkbox(&mut collidable, "").on_hover_text(format!("{row} and {column}")).changed() {
                            let mut next = groups.clone();
                            if next.set_collidable(row, column, collidable).is_ok() {
                                actions.push(edit(next, Vec::new()));
                            }
                        }
                    }
                    ui.end_row();
                }
            });
        });
    });
    if !open {
        actions.push(Action::ToggleCollisionGroups);
    }
}
