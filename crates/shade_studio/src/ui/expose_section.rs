use bevy_egui::egui;
use shade_core::instance::Instance;
use shade_core::scripting::expose;
use shade_core::scripting::expose_source::{ColorStyle, ExposeValue};

use crate::state::StudioState;
use crate::ui::Action;

fn released(ui: &egui::Ui, response: &egui::Response) -> bool {
    response.drag_stopped() || response.lost_focus() || (response.changed() && !ui.input(|input| input.pointer.any_down()))
}

fn numbers(ui: &mut egui::Ui, values: &mut [f64], labels: &[&str], speed: f64) -> (bool, bool) {
    let mut changed = false;
    let mut done = false;
    ui.horizontal(|ui| {
        for (value, label) in values.iter_mut().zip(labels) {
            let response = ui.add(egui::DragValue::new(value).speed(speed).max_decimals(3).prefix(*label));
            changed |= response.changed();
            done |= released(ui, &response);
        }
    });
    (changed, done)
}

fn value_editor(ui: &mut egui::Ui, value: &mut ExposeValue) -> (bool, bool) {
    match value {
        ExposeValue::Number(number) => {
            let response = ui.add(egui::DragValue::new(number).speed(0.1).max_decimals(4));
            (response.changed(), released(ui, &response))
        }
        ExposeValue::String(text) => {
            let response = ui.add(egui::TextEdit::singleline(text).desired_width(160.0));
            (response.changed(), response.lost_focus())
        }
        ExposeValue::Bool(flag) => {
            let response = ui.checkbox(flag, "");
            (response.changed(), response.changed())
        }
        ExposeValue::Vector3(values) => numbers(ui, values, &["X ", "Y ", "Z "], 0.1),
        ExposeValue::Vector2(values) => numbers(ui, values, &["X ", "Y "], 0.1),
        ExposeValue::UDim2(values) => numbers(ui, values, &["XS ", "XO ", "YS ", "YO "], 0.01),
        ExposeValue::Color3(rgb, _) => {
            let mut color = [rgb[0] as f32, rgb[1] as f32, rgb[2] as f32];
            let response = egui::color_picker::color_edit_button_rgb(ui, &mut color);
            if response.changed() {
                *rgb = [color[0] as f64, color[1] as f64, color[2] as f64];
            }
            (response.changed(), released(ui, &response) || (response.changed() && !ui.input(|input| input.pointer.any_down())))
        }
        ExposeValue::Enum(kind, item) => {
            let mut changed = false;
            if let Some(descriptor) = shade_core::enums::registry().get(kind.as_str()) {
                egui::ComboBox::from_id_salt(("expose_enum", kind.clone(), item.clone())).selected_text(item.as_str()).show_ui(ui, |ui| {
                    for option in descriptor.items {
                        if ui.selectable_label(option.name == item.as_str(), option.name).clicked() && option.name != item.as_str() {
                            *item = option.name.to_string();
                            changed = true;
                        }
                    }
                });
            } else {
                ui.label(format!("Enum.{kind}.{item}"));
            }
            (changed, changed)
        }
        ExposeValue::Other(text) => {
            ui.add(egui::Label::new(egui::RichText::new(text.as_str()).monospace().weak()).truncate()).on_hover_text("Computed in the script; edit it in the source file");
            (false, false)
        }
        ExposeValue::Instance(_) => (false, false),
    }
}

pub fn expose_section(ui: &mut egui::Ui, state: &StudioState, instance: &Instance, actions: &mut Vec<Action>) {
    let Some(panel) = state.expose_panel.as_ref().filter(|panel| panel.target == *instance) else {
        return;
    };
    let behaviour = !instance.is_a("BaseScript");
    let title = if behaviour { format!("Behaviour: {}", panel.script.name()) } else { String::from("Exposed") };
    egui::CollapsingHeader::new(title).id_salt("expose_section").default_open(true).show(ui, |ui| {
        let fields = match &panel.result {
            Err(message) => {
                ui.colored_label(ui.visuals().error_fg_color, message);
                return;
            }
            Ok(None) if panel.loading => {
                ui.weak("Loading…");
                return;
            }
            Ok(None) => {
                ui.weak("This script has no script.Expose = { ... } table.");
                return;
            }
            Ok(Some(fields)) => fields,
        };
        if behaviour {
            ui.weak("Values here belong to this instance. Reset a value to use the behaviour's default.");
        }
        let overrides = if behaviour { expose::overrides(instance) } else { Default::default() };
        let references = expose::references(&panel.script);
        egui::Grid::new(("expose_fields", instance.uuid())).num_columns(2).striped(true).spacing([12.0, 4.0]).show(ui, |ui| {
            let mut shown_tables: Vec<String> = Vec::new();
            for field in fields {
                for depth in 0..field.path.len().saturating_sub(1) {
                    let table = field.path[..=depth].join("/");
                    if !shown_tables.contains(&table) {
                        ui.label(egui::RichText::new(format!("{}{}", "    ".repeat(depth), field.path[depth])).strong());
                        ui.label("");
                        ui.end_row();
                        shown_tables.push(table);
                    }
                }
                let key = field.key();
                let overridden = overrides.get(&key);
                ui.horizontal(|ui| {
                    ui.label(format!("{}{}", "    ".repeat(field.path.len() - 1), field.path.last().cloned().unwrap_or_default())).on_hover_text(field.dotted());
                    if overridden.is_some() && ui.small_button("↺").on_hover_text("Reset to the behaviour's value").clicked() {
                        actions.push(Action::SetExposeOverride { instance: instance.clone(), key: key.clone(), literal: None });
                    }
                });
                let draft_key = format!("{}:{key}", instance.uuid());
                let base = overridden.and_then(|literal| crate::expose_panel::override_value(literal)).unwrap_or_else(|| field.value.clone());
                if let ExposeValue::Instance(kind) = &field.value {
                    let assigned = if behaviour {
                        overridden.and_then(|literal| literal.strip_prefix('@').map(str::to_string)).or_else(|| references.get(&field.dotted()).cloned())
                    } else {
                        references.get(&field.dotted()).cloned()
                    };
                    ui.horizontal(|ui| {
                        let picking = state.expose_pick_key.as_deref() == Some(key.as_str());
                        let short = assigned.as_ref().map(|path| path.rsplit('.').next().unwrap_or(path).to_string());
                        let label = if picking {
                            String::from("Click an instance…")
                        } else {
                            short.clone().unwrap_or_else(|| format!("None ({})", kind.as_deref().unwrap_or("Instance")))
                        };
                        let hint = match &assigned {
                            Some(path) => format!("{path}\nClick, then click an instance in the Explorer or the viewport"),
                            None => String::from("Click, then click an instance in the Explorer or the viewport"),
                        };
                        let target = if behaviour { instance.clone() } else { panel.script.clone() };
                        let clear_width = if assigned.is_some() { 26.0 } else { 0.0 };
                        let width = (ui.available_width() - clear_width).max(40.0);
                        let button = egui::Button::selectable(picking, label).truncate();
                        if ui.add_sized([width, ui.spacing().interact_size.y], button).on_hover_text(hint).clicked() {
                            actions.push(if picking { Action::CancelPick } else { Action::BeginExposePick { target: target.clone(), key: key.clone() } });
                        }
                        if assigned.is_some() && ui.small_button("×").on_hover_text("Clear").clicked() {
                            actions.push(Action::ClearExposeInstance { target, key: key.clone() });
                        }
                    });
                    ui.end_row();
                    continue;
                }
                let mut value = state.expose_drafts.get(&draft_key).cloned().unwrap_or(base);
                let (changed, done) = value_editor(ui, &mut value);
                if changed || done {
                    actions.push(Action::ExposeDraft { key: draft_key.clone(), value: if done && behaviour { None } else { Some(value.clone()) } });
                }
                if done {
                    if let ExposeValue::Color3(_, style) = &mut value
                        && !matches!(field.value, ExposeValue::Color3(_, ColorStyle::New))
                    {
                        *style = ColorStyle::Rgb;
                    }
                    actions.push(if behaviour {
                        Action::SetExposeOverride { instance: instance.clone(), key: key.clone(), literal: Some(shade_core::scripting::expose_source::format_value(&value)) }
                    } else {
                        Action::SetExposeLiteral { script: panel.script.clone(), key: key.clone(), value }
                    });
                }
                ui.end_row();
            }
        });
    });
}
