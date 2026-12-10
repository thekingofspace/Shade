use bevy_egui::egui;
use shade_core::datatypes::{CFrame, Vector3};
use shade_core::instance::{AssetFilter, ClassExt, Instance, Model, PropertyDescriptor, PropertyKind, Variant};
use shade_core::shading::parameters::{self, ParameterKind, ShaderParameter};

use super::Action;
use crate::state::StudioState;

pub fn properties_panel(ui: &mut egui::Ui, state: &StudioState, actions: &mut Vec<Action>) {
    ui.heading("Properties");
    ui.separator();
    let Some(instance) = state.selection.clone().filter(|instance| !instance.is_destroyed()) else {
        ui.weak("Select an instance to see its properties.");
        ui.allocate_space(ui.available_size());
        return;
    };
    ui.horizontal(|ui| {
        super::icons::instance_icon(ui, &instance, 16.0);
        ui.label(egui::RichText::new(instance.class_name()).strong());
    });
    egui::ScrollArea::vertical().id_salt("properties_scroll").auto_shrink([false, false]).show(ui, |ui| {
        let is_script = instance.is_a("BaseScript");
        let has_behaviour = instance.behaviour().is_some();
        let denied = !shade_core::custom::behaviour_allowed(&instance);
        let properties: Vec<(&'static str, &'static PropertyDescriptor)> = instance
            .class()
            .all_properties()
            .into_iter()
            .filter(|property| instance.class().property_shown(&instance, property.name))
            .filter_map(|property| match property.name {
                "Behaviour" | "Awake" | "DenyExternalEditing" if denied => None,
                "Behaviour" | "Awake" if is_script => None,
                "DenyExternalEditing" if is_script => Some(("Expose", property)),
                "DenyExternalEditing" if !has_behaviour => None,
                _ => Some((property.category, property)),
            })
            .collect();
        let mut categories: Vec<&'static str> = Vec::new();
        for (category, _) in &properties {
            if !categories.contains(category) {
                categories.push(category);
            }
        }
        let expose_after = if is_script { "Expose" } else { "Behaviour" };
        let mut exposed = false;
        for category in categories.into_iter().filter(|category| *category != "Hidden") {
            egui::CollapsingHeader::new(category).default_open(true).show(ui, |ui| {
                egui::Grid::new(("properties", category)).num_columns(2).striped(true).spacing([12.0, 4.0]).show(ui, |ui| {
                    for property in properties.iter().filter(|(shown, _)| *shown == category).map(|(_, property)| *property) {
                        ui.label(property.name);
                        editor(ui, state, &instance, property, actions);
                        ui.end_row();
                    }
                });
            });
            if category == expose_after {
                super::expose_section::expose_section(ui, state, &instance, actions);
                exposed = true;
            }
        }
        shader_section(ui, state, &instance, actions);
        if instance.class_name() == "TerrainGenerator" {
            terrain_section(ui, state, &instance, actions);
        }
        if !exposed {
            super::expose_section::expose_section(ui, state, &instance, actions);
        }
        tags_section(ui, &instance, actions);
        attributes_section(ui, &instance, actions);
        if instance.is_a("BaseScript") && ui.button("Open Source File").clicked() {
            actions.push(Action::OpenScript(instance.clone()));
        }
    });
}

fn editor(ui: &mut egui::Ui, state: &StudioState, instance: &Instance, property: &'static PropertyDescriptor, actions: &mut Vec<Action>) {
    let value = if property.name == "WorldPivot"
        && let Some(model) = instance.cast::<Model>()
    {
        Variant::CFrame(state.geometry.pivot(&model))
    } else {
        (property.get)(instance)
    };
    if !instance.is_property_writable(property) {
        ui.add(egui::Label::new(egui::RichText::new(value.display()).weak()).truncate());
        return;
    }
    let mut set = |value: Variant| actions.push(Action::SetProperty { instance: instance.clone(), property: property.name, value });
    if property.name == "CollisionGroup"
        && let Variant::String(current) = &value
    {
        let groups = shade_core::instance::collision::groups_of(&instance.root());
        let mut selected = current.clone();
        egui::ComboBox::from_id_salt(("collision_group", instance.uuid())).selected_text(current.as_str()).show_ui(ui, |ui| {
            for name in groups.names() {
                ui.selectable_value(&mut selected, name.clone(), name.as_str());
            }
        });
        if &selected != current {
            set(Variant::String(selected));
        }
        return;
    }
    match (property.kind, value) {
        (PropertyKind::Bool, Variant::Bool(mut flag)) => {
            if ui.checkbox(&mut flag, "").changed() {
                set(Variant::Bool(flag));
            }
        }
        (PropertyKind::Number, Variant::Number(mut number)) => {
            let changed = match shade_core::custom::property_range(instance, property.name) {
                Some((low, high)) if low.is_finite() && high.is_finite() => ui.add(egui::Slider::new(&mut number, low..=high)).changed(),
                Some((low, high)) => ui.add(egui::DragValue::new(&mut number).speed(0.1).range(low..=high)).changed(),
                None => ui.add(egui::DragValue::new(&mut number).speed(0.1)).changed(),
            };
            if changed {
                set(Variant::Number(number));
            }
        }
        (PropertyKind::String, Variant::String(text)) if matches!(property.name, "DefaultPath" | "SourcePath") => {
            let id = ui.make_persistent_id(("commit_on_enter", instance.uuid(), property.name));
            let mut draft = ui.data_mut(|data| data.get_temp::<String>(id)).unwrap_or_else(|| text.clone());
            let response = ui.add(egui::TextEdit::singleline(&mut draft).desired_width(f32::INFINITY)).on_hover_text("Press Enter to apply");
            if response.lost_focus() {
                if ui.input(|input| input.key_pressed(egui::Key::Enter)) && draft != text {
                    set(Variant::String(draft));
                }
                ui.data_mut(|data| data.remove::<String>(id));
            } else if response.has_focus() {
                ui.data_mut(|data| data.insert_temp(id, draft));
            } else {
                ui.data_mut(|data| data.remove::<String>(id));
            }
        }
        (PropertyKind::String, Variant::String(mut text)) => {
            if ui.add(egui::TextEdit::singleline(&mut text).desired_width(f32::INFINITY)).changed() {
                set(Variant::String(text));
            }
        }
        (PropertyKind::Color3, Variant::Color3(color)) => {
            let mut rgb = [color.r, color.g, color.b];
            ui.horizontal(|ui| {
                if ui.color_edit_button_rgb(&mut rgb).changed() {
                    set(Variant::Color3(shade_core::Color3::new(rgb[0], rgb[1], rgb[2])));
                }
                ui.weak(format!("#{}", color.to_hex()));
            });
        }
        (PropertyKind::Vector3, Variant::Vector3(vector)) => {
            if let Some(vector) = vector_editor(ui, vector) {
                set(Variant::Vector3(vector));
            }
        }
        (PropertyKind::Vector2, Variant::Vector2(vector)) => {
            if let Some([x, y]) = pair_editor(ui, ["X", "Y"], [vector.x, vector.y], 0.1) {
                set(Variant::Vector2(shade_core::datatypes::Vector2::new(x, y)));
            }
        }
        (PropertyKind::UDim, Variant::UDim(udim)) => {
            if let Some([scale, offset]) = pair_editor(ui, ["S", "O"], [udim.scale, udim.offset], 0.01) {
                set(Variant::UDim(shade_core::datatypes::UDim::new(scale, offset)));
            }
        }
        (PropertyKind::UDim2, Variant::UDim2(udim2)) => {
            ui.vertical(|ui| {
                let x = ui.horizontal(|ui| {
                    ui.add_sized([14.0, ui.spacing().interact_size.y], egui::Label::new(egui::RichText::new("X").weak()));
                    pair_editor(ui, ["S", "O"], [udim2.x.scale, udim2.x.offset], 0.01)
                });
                let y = ui.horizontal(|ui| {
                    ui.add_sized([14.0, ui.spacing().interact_size.y], egui::Label::new(egui::RichText::new("Y").weak()));
                    pair_editor(ui, ["S", "O"], [udim2.y.scale, udim2.y.offset], 0.01)
                });
                if x.inner.is_some() || y.inner.is_some() {
                    let [x_scale, x_offset] = x.inner.unwrap_or([udim2.x.scale, udim2.x.offset]);
                    let [y_scale, y_offset] = y.inner.unwrap_or([udim2.y.scale, udim2.y.offset]);
                    set(Variant::UDim2(shade_core::datatypes::UDim2::from_components(x_scale, x_offset, y_scale, y_offset)));
                }
            });
        }
        (PropertyKind::Rect, Variant::Rect(rect)) => {
            ui.vertical(|ui| {
                let min = ui.horizontal(|ui| {
                    ui.add_sized([26.0, ui.spacing().interact_size.y], egui::Label::new(egui::RichText::new("Min").weak()));
                    pair_editor(ui, ["X", "Y"], [rect.min.x, rect.min.y], 0.5)
                });
                let max = ui.horizontal(|ui| {
                    ui.add_sized([26.0, ui.spacing().interact_size.y], egui::Label::new(egui::RichText::new("Max").weak()));
                    pair_editor(ui, ["X", "Y"], [rect.max.x, rect.max.y], 0.5)
                });
                if min.inner.is_some() || max.inner.is_some() {
                    let [min_x, min_y] = min.inner.unwrap_or([rect.min.x, rect.min.y]);
                    let [max_x, max_y] = max.inner.unwrap_or([rect.max.x, rect.max.y]);
                    set(Variant::Rect(shade_core::datatypes::Rect::from_components(min_x, min_y, max_x, max_y)));
                }
            });
        }
        (PropertyKind::ColorSequence, Variant::ColorSequence(sequence)) => {
            if let Some(edited) = color_sequence_editor(ui, &sequence) {
                set(Variant::ColorSequence(edited));
            }
        }
        (PropertyKind::NumberSequence, Variant::NumberSequence(sequence)) => {
            if let Some(edited) = number_sequence_editor(ui, &sequence) {
                set(Variant::NumberSequence(edited));
            }
        }
        (PropertyKind::CFrame, Variant::CFrame(cframe)) => {
            ui.vertical(|ui| {
                let position = vector_row(ui, "Pos", cframe.position());
                let (rx, ry, rz) = cframe.to_orientation();
                let degrees = Vector3::new(rx.to_degrees(), ry.to_degrees(), rz.to_degrees());
                let rotation = vector_row(ui, "Rot", degrees);
                if position.is_some() || rotation.is_some() {
                    let position = position.unwrap_or(cframe.position());
                    let degrees = rotation.unwrap_or(degrees);
                    let rotated = CFrame::from_euler_angles_yxz(
                        degrees.x.to_radians(),
                        degrees.y.to_radians(),
                        degrees.z.to_radians(),
                    );
                    set(Variant::CFrame(rotated.with_position(position)));
                }
            });
        }
        (PropertyKind::Enum(descriptor), Variant::Enum(item)) => {
            let mut selected = item;
            egui::ComboBox::from_id_salt(("enum", instance.uuid(), property.name))
                .selected_text(item.name())
                .show_ui(ui, |ui| {
                    for option in descriptor.all_items() {
                        ui.selectable_value(&mut selected, option, option.name());
                    }
                });
            if selected != item {
                set(Variant::Enum(selected));
            }
        }
        (PropertyKind::Instance(class), Variant::Instance(current)) => {
            let picking = state
                .picking
                .as_ref()
                .is_some_and(|(target, name)| target == instance && *name == property.name);
            let label = match (&current, picking) {
                (_, true) => String::from("Click an instance…"),
                (Some(value), false) if value.is_data_model() => value.name(),
                (Some(value), false) => value.full_name(),
                (None, false) => String::from("nil"),
            };
            ui.horizontal(|ui| {
                let button = egui::Button::selectable(picking, format!("{} {label}", if picking { "🎯" } else { "⤴" }))
                    .truncate();
                let response = ui
                    .add_sized([ui.available_width() - 24.0, ui.spacing().interact_size.y], button)
                    .on_hover_text(format!("Click, then click a {class} in the Explorer"));
                if response.clicked() {
                    actions.push(if picking { Action::CancelPick } else { Action::BeginPick(instance.clone(), property.name) });
                }
                if property.name != "Parent" && current.is_some() && ui.small_button("×").on_hover_text("Set to nil").clicked() {
                    actions.push(Action::SetProperty { instance: instance.clone(), property: property.name, value: Variant::Instance(None) });
                }
            });
        }
        (PropertyKind::Asset(filter), Variant::String(current)) => asset_picker(ui, state, instance, property.name, filter, &current, actions),
        (_, other) => {
            ui.label(other.display());
        }
    }
}

fn asset_picker(
    ui: &mut egui::Ui,
    state: &StudioState,
    instance: &Instance,
    property: &'static str,
    filter: AssetFilter,
    current: &str,
    actions: &mut Vec<Action>,
) {
    let picking = state
        .asset_picking
        .as_ref()
        .is_some_and(|(target, name, _)| target == instance && *name == crate::state::PickTarget::Property(property));
    let label = match (picking, current.is_empty()) {
        (true, _) => String::from("Click an asset…"),
        (false, true) => String::from("None"),
        (false, false) => current.rsplit('/').next().unwrap_or(current).to_string(),
    };
    ui.horizontal(|ui| {
        let button = egui::Button::selectable(picking, format!("{} {label}", if picking { "🎯" } else { "🗁" })).truncate();
        let hint = if current.is_empty() {
            format!("Click, then click a {} asset in the Assets panel", filter.name().to_lowercase())
        } else {
            format!("{current}\nClick, then click a {} asset in the Assets panel", filter.name().to_lowercase())
        };
        let response = ui.add_sized([ui.available_width() - 24.0, ui.spacing().interact_size.y], button).on_hover_text(hint);
        if response.clicked() {
            actions.push(if picking { Action::CancelPick } else { Action::BeginAssetPick(instance.clone(), crate::state::PickTarget::Property(property), filter) });
        }
        if !current.is_empty() && ui.small_button("×").on_hover_text("Clear").clicked() {
            actions.push(Action::SetProperty { instance: instance.clone(), property, value: Variant::String(String::new()) });
        }
    });
}

const COMPONENT_WIDTH: f32 = 48.0;

fn vector_row(ui: &mut egui::Ui, label: &str, vector: Vector3) -> Option<Vector3> {
    ui.horizontal(|ui| {
        ui.add_sized([26.0, ui.spacing().interact_size.y], egui::Label::new(egui::RichText::new(label).weak()));
        vector_editor(ui, vector)
    })
    .inner
}

fn pair_editor(ui: &mut egui::Ui, labels: [&str; 2], values: [f32; 2], speed: f64) -> Option<[f32; 2]> {
    let mut edited = values;
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 3.0;
        let height = ui.spacing().interact_size.y;
        for (label, component) in labels.iter().zip(edited.iter_mut()) {
            let drag = egui::DragValue::new(component).speed(speed).max_decimals(3).prefix(format!("{label} "));
            changed |= ui.add_sized([COMPONENT_WIDTH + 12.0, height], drag).changed();
        }
    });
    changed.then_some(edited)
}

fn gradient_preview(ui: &mut egui::Ui, sequence: &shade_core::datatypes::ColorSequence) {
    let width = ui.available_width().max(60.0);
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, 14.0), egui::Sense::hover());
    let mut mesh = egui::Mesh::default();
    let color = |time: f32| {
        let value = sequence.evaluate(time);
        egui::Color32::from_rgb((value.r.clamp(0.0, 1.0) * 255.0) as u8, (value.g.clamp(0.0, 1.0) * 255.0) as u8, (value.b.clamp(0.0, 1.0) * 255.0) as u8)
    };
    for keypoint in &sequence.keypoints {
        let x = rect.left() + rect.width() * keypoint.time;
        let base = mesh.vertices.len() as u32;
        mesh.colored_vertex(egui::pos2(x, rect.top()), color(keypoint.time));
        mesh.colored_vertex(egui::pos2(x, rect.bottom()), color(keypoint.time));
        if base >= 2 {
            mesh.add_triangle(base - 2, base - 1, base);
            mesh.add_triangle(base - 1, base + 1, base);
        }
    }
    ui.painter().add(egui::Shape::mesh(mesh));
    ui.painter().rect_stroke(rect, 2.0, egui::Stroke::new(1.0, ui.visuals().widgets.noninteractive.bg_stroke.color), egui::StrokeKind::Inside);
}

fn sorted_times<T>(keypoints: &mut [T], time: impl Fn(&mut T) -> &mut f32) {
    let last = keypoints.len().saturating_sub(1);
    for (index, keypoint) in keypoints.iter_mut().enumerate() {
        let value = time(keypoint);
        *value = if index == 0 { 0.0 } else if index == last { 1.0 } else { value.clamp(0.0, 1.0) };
    }
}

fn insert_time(times: &[f32]) -> (usize, f32) {
    let (index, _) = times.windows(2).enumerate().map(|(index, pair)| (index, pair[1] - pair[0])).fold((0, -1.0), |best, current| if current.1 > best.1 { current } else { best });
    (index + 1, (times[index] + times[index + 1]) / 2.0)
}

fn color_sequence_editor(ui: &mut egui::Ui, sequence: &shade_core::datatypes::ColorSequence) -> Option<shade_core::datatypes::ColorSequence> {
    let mut keypoints = sequence.keypoints.clone();
    let mut changed = false;
    let mut remove = None;
    ui.vertical(|ui| {
        gradient_preview(ui, sequence);
        let count = keypoints.len();
        for (index, keypoint) in keypoints.iter_mut().enumerate() {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 3.0;
                let fixed = index == 0 || index + 1 == count;
                let drag = egui::DragValue::new(&mut keypoint.time).speed(0.005).range(0.0..=1.0).max_decimals(3).prefix("T ");
                changed |= ui.add_enabled(!fixed, drag).changed();
                let mut rgb = [keypoint.value.r, keypoint.value.g, keypoint.value.b];
                if ui.color_edit_button_rgb(&mut rgb).changed() {
                    keypoint.value = shade_core::Color3::new(rgb[0], rgb[1], rgb[2]);
                    changed = true;
                }
                if !fixed && count > 2 && ui.small_button("×").on_hover_text("Remove keypoint").clicked() {
                    remove = Some(index);
                }
            });
        }
        if keypoints.len() < 20 && ui.small_button("+ Keypoint").clicked() {
            let times: Vec<f32> = keypoints.iter().map(|keypoint| keypoint.time).collect();
            let (index, time) = insert_time(&times);
            keypoints.insert(index, shade_core::datatypes::ColorSequenceKeypoint { time, value: sequence.evaluate(time) });
            changed = true;
        }
    });
    if let Some(index) = remove {
        keypoints.remove(index);
        changed = true;
    }
    if !changed {
        return None;
    }
    keypoints.sort_by(|a, b| a.time.total_cmp(&b.time));
    sorted_times(&mut keypoints, |keypoint| &mut keypoint.time);
    shade_core::datatypes::ColorSequence::from_keypoints(keypoints).ok()
}

fn number_sequence_editor(ui: &mut egui::Ui, sequence: &shade_core::datatypes::NumberSequence) -> Option<shade_core::datatypes::NumberSequence> {
    let mut keypoints = sequence.keypoints.clone();
    let mut changed = false;
    let mut remove = None;
    ui.vertical(|ui| {
        let count = keypoints.len();
        for (index, keypoint) in keypoints.iter_mut().enumerate() {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 3.0;
                let fixed = index == 0 || index + 1 == count;
                let drag = egui::DragValue::new(&mut keypoint.time).speed(0.005).range(0.0..=1.0).max_decimals(3).prefix("T ");
                changed |= ui.add_enabled(!fixed, drag).changed();
                changed |= ui.add(egui::DragValue::new(&mut keypoint.value).speed(0.01).max_decimals(3).prefix("V ")).changed();
                changed |= ui.add(egui::DragValue::new(&mut keypoint.envelope).speed(0.01).range(0.0..=f32::MAX).max_decimals(3).prefix("E ")).changed();
                if !fixed && count > 2 && ui.small_button("×").on_hover_text("Remove keypoint").clicked() {
                    remove = Some(index);
                }
            });
        }
        if keypoints.len() < 20 && ui.small_button("+ Keypoint").clicked() {
            let times: Vec<f32> = keypoints.iter().map(|keypoint| keypoint.time).collect();
            let (index, time) = insert_time(&times);
            keypoints.insert(index, shade_core::datatypes::NumberSequenceKeypoint { time, value: sequence.evaluate(time), envelope: 0.0 });
            changed = true;
        }
    });
    if let Some(index) = remove {
        keypoints.remove(index);
        changed = true;
    }
    if !changed {
        return None;
    }
    keypoints.sort_by(|a, b| a.time.total_cmp(&b.time));
    sorted_times(&mut keypoints, |keypoint| &mut keypoint.time);
    shade_core::datatypes::NumberSequence::from_keypoints(keypoints).ok()
}

fn vector_editor(ui: &mut egui::Ui, vector: Vector3) -> Option<Vector3> {
    let mut edited = vector;
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 3.0;
        let height = ui.spacing().interact_size.y;
        for (axis, component) in [("X", &mut edited.x), ("Y", &mut edited.y), ("Z", &mut edited.z)] {
            let drag = egui::DragValue::new(component).speed(0.1).max_decimals(2).prefix(format!("{axis} "));
            changed |= ui.add_sized([COMPONENT_WIDTH, height], drag).changed();
        }
    });
    changed.then_some(edited)
}

const ATTRIBUTE_TYPES: [&str; 6] = ["Boolean", "Number", "String", "Vector3", "Color3", "CFrame"];

fn default_attribute(kind: usize) -> Variant {
    match kind {
        0 => Variant::Bool(false),
        1 => Variant::Number(0.0),
        2 => Variant::String(String::new()),
        3 => Variant::Vector3(Vector3::ZERO),
        4 => Variant::Color3(shade_core::Color3::WHITE),
        _ => Variant::CFrame(CFrame::IDENTITY),
    }
}

fn attribute_editor(ui: &mut egui::Ui, value: &Variant) -> Option<Variant> {
    match value {
        Variant::Bool(flag) => {
            let mut flag = *flag;
            ui.checkbox(&mut flag, "").changed().then_some(Variant::Bool(flag))
        }
        Variant::Number(number) => {
            let mut number = *number;
            ui.add(egui::DragValue::new(&mut number).speed(0.1)).changed().then_some(Variant::Number(number))
        }
        Variant::String(text) => {
            let mut text = text.clone();
            ui.add(egui::TextEdit::singleline(&mut text).desired_width(f32::INFINITY)).changed().then_some(Variant::String(text))
        }
        Variant::Vector3(vector) => vector_editor(ui, *vector).map(Variant::Vector3),
        Variant::Color3(color) => {
            let mut rgb = [color.r, color.g, color.b];
            ui.horizontal(|ui| {
                let changed = ui.color_edit_button_rgb(&mut rgb).changed();
                ui.weak(format!("#{}", color.to_hex()));
                changed
            })
            .inner
            .then(|| Variant::Color3(shade_core::Color3::new(rgb[0], rgb[1], rgb[2])))
        }
        Variant::CFrame(cframe) => {
            let cframe = *cframe;
            ui.vertical(|ui| {
                let position = vector_row(ui, "Pos", cframe.position());
                let (rx, ry, rz) = cframe.to_orientation();
                let degrees = Vector3::new(rx.to_degrees(), ry.to_degrees(), rz.to_degrees());
                let rotation = vector_row(ui, "Rot", degrees);
                (position.is_some() || rotation.is_some()).then(|| {
                    let position = position.unwrap_or(cframe.position());
                    let degrees = rotation.unwrap_or(degrees);
                    let rotated = CFrame::from_euler_angles_yxz(degrees.x.to_radians(), degrees.y.to_radians(), degrees.z.to_radians());
                    Variant::CFrame(rotated.with_position(position))
                })
            })
            .inner
        }
        other => {
            ui.label(other.display());
            None
        }
    }
}

fn tags_section(ui: &mut egui::Ui, instance: &Instance, actions: &mut Vec<Action>) {
    egui::CollapsingHeader::new("Tags").default_open(true).show(ui, |ui| {
        let tags = instance.tags();
        if tags.is_empty() {
            ui.weak("No tags yet. CollectionService:GetTagged finds instances by tag.");
        }
        ui.horizontal_wrapped(|ui| {
            for tag in &tags {
                egui::Frame::new().fill(ui.visuals().faint_bg_color).corner_radius(10.0).inner_margin(egui::Margin::symmetric(8, 2)).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(tag);
                        if ui.small_button("×").on_hover_text("Remove this tag").clicked() {
                            actions.push(Action::SetTag { instance: instance.clone(), tag: tag.clone(), present: false });
                        }
                    });
                });
            }
        });
        let form_id = egui::Id::new(("new_tag", instance.uuid()));
        let mut name: String = ui.data_mut(|data| data.get_temp(form_id)).unwrap_or_default();
        ui.horizontal(|ui| {
            let response = ui.add(egui::TextEdit::singleline(&mut name).hint_text("Tag").desired_width(150.0));
            let trimmed = name.trim().to_string();
            let error = shade_core::instance::collection::validate_tag(&trimmed).err().map(|error| error.to_string());
            let taken = instance.has_tag(&trimmed);
            let hint = match (&error, taken) {
                (_, true) => String::from("This instance already has that tag"),
                (Some(error), _) if !trimmed.is_empty() => error.clone(),
                _ => String::from("Add a tag to this instance"),
            };
            let submitted = response.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
            let can_add = error.is_none() && !taken;
            if ui.add_enabled(can_add, egui::Button::new("+ Add")).on_hover_text(hint).clicked() || submitted && can_add {
                actions.push(Action::SetTag { instance: instance.clone(), tag: trimmed, present: true });
                name.clear();
            }
        });
        ui.data_mut(|data| data.insert_temp(form_id, name));
    });
}

fn attributes_section(ui: &mut egui::Ui, instance: &Instance, actions: &mut Vec<Action>) {
    egui::CollapsingHeader::new("Attributes").default_open(true).show(ui, |ui| {
        let attributes = instance.attributes();
        if attributes.is_empty() {
            ui.weak("No attributes yet. Scripts use SetAttribute and GetAttribute.");
        }
        egui::Grid::new(("attributes", instance.uuid())).num_columns(2).striped(true).spacing([12.0, 4.0]).show(ui, |ui| {
            for (name, value) in attributes {
                ui.horizontal(|ui| {
                    if ui.small_button("×").on_hover_text("Remove this attribute").clicked() {
                        actions.push(Action::SetAttribute { instance: instance.clone(), name: name.clone(), value: None });
                    }
                    ui.label(&name).on_hover_text(value.type_name());
                });
                if let Some(edited) = attribute_editor(ui, &value) {
                    actions.push(Action::SetAttribute { instance: instance.clone(), name: name.clone(), value: Some(edited) });
                }
                ui.end_row();
            }
        });
        let form_id = egui::Id::new(("new_attribute", instance.uuid()));
        let (mut name, mut kind): (String, usize) = ui.data_mut(|data| data.get_temp(form_id)).unwrap_or_default();
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut name).hint_text("Attribute name").desired_width(110.0));
            egui::ComboBox::from_id_salt(form_id.with("type")).selected_text(ATTRIBUTE_TYPES[kind.min(ATTRIBUTE_TYPES.len() - 1)]).width(80.0).show_ui(ui, |ui| {
                for (index, label) in ATTRIBUTE_TYPES.iter().enumerate() {
                    ui.selectable_value(&mut kind, index, *label);
                }
            });
            let trimmed = name.trim().to_string();
            let error = shade_core::instance::validate_attribute_name(&trimmed).err().map(|error| error.to_string());
            let taken = instance.attribute(&trimmed).is_some();
            let hint = match (&error, taken) {
                (_, true) => String::from("That attribute already exists"),
                (Some(error), _) if !trimmed.is_empty() => error.clone(),
                _ => String::from("Add an attribute to this instance"),
            };
            if ui.add_enabled(error.is_none() && !taken, egui::Button::new("+ Add")).on_hover_text(hint).on_disabled_hover_text("Type a name using letters, digits or _").clicked() {
                actions.push(Action::SetAttribute { instance: instance.clone(), name: trimmed, value: Some(default_attribute(kind)) });
                name.clear();
            }
        });
        ui.data_mut(|data| data.insert_temp(form_id, (name, kind)));
    });
}

pub fn refresh_shader_panel(state: &mut StudioState, graphs: &mut shade_core::render::shad::ShaderGraphs, root: &std::path::Path) {
    let Some(instance) = state.selection.clone().filter(|instance| !instance.is_destroyed() && parameters::has_shader_data(instance) && instance.class_name() != "TerrainGenerator") else {
        state.shader_panel = None;
        return;
    };
    let path = parameters::shader_path(&instance).unwrap_or_default();
    let previous = state.shader_panel.take().filter(|panel| panel.instance == instance && panel.path == path).and_then(|panel| panel.compiled);
    let (compiled, error) = if path.is_empty() {
        (None, None)
    } else {
        let full = root.join(&path);
        match graphs.compiled(&full, Some(root)) {
            Some(compiled) => (Some(compiled), None),
            None => match graphs.error_for(&full) {
                Some(error) => (None, Some(error)),
                None => (previous, None),
            },
        }
    };
    state.shader_panel = Some(crate::state::ShaderPanel { instance, path, compiled, error });
}

fn parameter_editor(ui: &mut egui::Ui, kind: ParameterKind, value: [f32; 4]) -> Option<[f32; 4]> {
    let [x, y, z, w] = value;
    match kind {
        ParameterKind::Number => {
            let mut number = x;
            ui.add(egui::DragValue::new(&mut number).speed(0.01).max_decimals(3)).changed().then_some([number, 0.0, 0.0, 0.0])
        }
        ParameterKind::Bool => {
            let mut on = x > 0.5;
            ui.checkbox(&mut on, "").changed().then_some([if on { 1.0 } else { 0.0 }, 0.0, 0.0, 0.0])
        }
        ParameterKind::Vector2 => pair_editor(ui, ["X", "Y"], [x, y], 0.01).map(|[x, y]| [x, y, 0.0, 0.0]),
        ParameterKind::Vector3 => vector_editor(ui, Vector3::new(x, y, z)).map(|vector| [vector.x, vector.y, vector.z, w]),
        ParameterKind::Color3 => {
            let mut rgb = [x.clamp(0.0, 1.0), y.clamp(0.0, 1.0), z.clamp(0.0, 1.0)];
            ui.horizontal(|ui| {
                let changed = ui.color_edit_button_rgb(&mut rgb).changed();
                ui.weak(format!("#{}", shade_core::Color3::new(rgb[0], rgb[1], rgb[2]).to_hex()));
                changed
            })
            .inner
            .then_some([rgb[0], rgb[1], rgb[2], 1.0])
        }
    }
}

fn terrain_section(ui: &mut egui::Ui, state: &StudioState, instance: &Instance, actions: &mut Vec<Action>) {
    use shade_core::voxel::terrain::plan::ParamKind;
    use shade_core::voxel::terrain::plans::{PlanState, request};
    let Some(terrain) = instance.with_state(|state: &shade_core::instance::voxel::TerrainGeneratorState| state.clone()) else {
        return;
    };
    egui::CollapsingHeader::new("Terrain Parameters").id_salt(("terrain_section", instance.uuid())).default_open(true).show(ui, |ui| {
        if terrain.graph.trim().is_empty() {
            ui.weak("Set Graph to a .shadterrain asset to list its parameters.");
            return;
        }
        let path = state.vfs.root().join(&terrain.graph);
        let plan = match request(&path) {
            PlanState::Loading => {
                ui.weak("Compiling terrain graph…");
                return;
            }
            PlanState::Failed(error, _) => {
                ui.colored_label(ui.visuals().error_fg_color, format!("Graph error: {}", error.message));
                return;
            }
            PlanState::Ready(plan, _) => plan,
        };
        ui.horizontal(|ui| {
            if ui.button("⟳ Generate").on_hover_text("Regenerate this terrain now").clicked() {
                shade_core::render::terrain::request_regenerate(instance);
            }
            if ui.button("Clear").on_hover_text("Remove this generator's terrain").clicked() {
                shade_core::render::terrain::clear_generator(instance);
            }
            if ui.button("Edit Graph").clicked() {
                actions.push(Action::OpenTerrainGraph(path.clone()));
            }
        });
        if plan.parameters.is_empty() {
            ui.weak("This graph has no Parameter nodes.");
            return;
        }
        egui::Grid::new(("terrain_parameters", instance.uuid())).num_columns(2).striped(true).spacing([12.0, 4.0]).show(ui, |ui| {
            for parameter in &plan.parameters {
                let stored = terrain.parameters.get(&parameter.name).copied();
                let material = terrain.textures.get(&parameter.name).and_then(|value| value.strip_prefix(shade_core::scripting::terrain_api::MATERIAL_PREFIX)).map(str::to_string);
                ui.horizontal(|ui| {
                    let set = stored.is_some() || material.is_some();
                    let label = if set { egui::RichText::new(&parameter.name).strong() } else { egui::RichText::new(&parameter.name) };
                    ui.label(label).on_hover_text(format!("{} parameter", parameter.kind.name()));
                    if set && ui.small_button("↺").on_hover_text("Use the graph's default").clicked() {
                        actions.push(Action::SetShaderParameter { instance: instance.clone(), name: parameter.name.clone(), value: None });
                        actions.push(Action::SetShaderTexture { instance: instance.clone(), name: parameter.name.clone(), path: None });
                    }
                });
                let default = parameter.default.map(|value| if value.is_finite() { value } else { 0.0 });
                let current = stored.map(|value| value.value).unwrap_or([default[0], default[1], default[2], 1.0]);
                match parameter.kind {
                    ParamKind::Material => {
                        let mut name = material.clone().unwrap_or_default();
                        let response = ui.add(egui::TextEdit::singleline(&mut name).hint_text(parameter.default_material.clone().unwrap_or_else(|| String::from("Material name"))).desired_width(140.0));
                        if response.lost_focus() && Some(&name) != material.as_ref() {
                            let path = (!name.trim().is_empty()).then(|| format!("{}{}", shade_core::scripting::terrain_api::MATERIAL_PREFIX, name.trim()));
                            actions.push(Action::SetShaderTexture { instance: instance.clone(), name: parameter.name.clone(), path });
                        }
                    }
                    kind => {
                        let shader_kind = match kind {
                            ParamKind::Bool => ParameterKind::Bool,
                            ParamKind::Vector => ParameterKind::Vector3,
                            ParamKind::Color => ParameterKind::Color3,
                            _ => ParameterKind::Number,
                        };
                        if let Some(edited) = parameter_editor(ui, shader_kind, current) {
                            actions.push(Action::SetShaderParameter { instance: instance.clone(), name: parameter.name.clone(), value: Some(ShaderParameter::new(shader_kind, edited)) });
                        }
                    }
                }
                ui.end_row();
            }
        });
    });
}

fn shader_section(ui: &mut egui::Ui, state: &StudioState, instance: &Instance, actions: &mut Vec<Action>) {
    let Some(panel) = state.shader_panel.as_ref().filter(|panel| &panel.instance == instance) else {
        return;
    };
    let (stored, overrides) = parameters::read_shader_data(instance, |parameters, textures| (parameters.clone(), textures.clone())).unwrap_or_default();
    egui::CollapsingHeader::new("Shader Parameters").id_salt(("shader_section", instance.uuid())).default_open(true).show(ui, |ui| {
        if panel.path.is_empty() {
            ui.weak("Set Shader to list its parameters and textures.");
            return;
        }
        if let Some(error) = &panel.error {
            ui.colored_label(ui.visuals().error_fg_color, format!("Shader error: {error}"));
            return;
        }
        let Some(compiled) = &panel.compiled else {
            ui.weak("Compiling shader…");
            return;
        };
        let declared: Vec<&str> = compiled.parameters.iter().map(|(name, _)| name.as_str()).collect();
        if compiled.parameters.is_empty() && compiled.texture_names.iter().all(String::is_empty) {
            ui.weak("This shader has no parameters or named textures.");
        }
        egui::Grid::new(("shader_parameters", instance.uuid())).num_columns(2).striped(true).spacing([12.0, 4.0]).show(ui, |ui| {
            for (index, (name, default)) in compiled.parameters.iter().enumerate() {
                let kind = compiled.parameter_kinds.get(index).copied().unwrap_or(ParameterKind::Number);
                let set = stored.get(name);
                let value = set.map(|parameter| parameter.value).unwrap_or(*default);
                ui.horizontal(|ui| {
                    let label = if set.is_some() { egui::RichText::new(name).strong() } else { egui::RichText::new(name) };
                    ui.label(label).on_hover_text(format!("{} parameter\nDefault: {}", kind.name(), describe(kind, *default)));
                    if set.is_some() && ui.small_button("↺").on_hover_text("Use the shader's default").clicked() {
                        actions.push(Action::SetShaderParameter { instance: instance.clone(), name: name.clone(), value: None });
                    }
                });
                if let Some(edited) = parameter_editor(ui, kind, value) {
                    actions.push(Action::SetShaderParameter { instance: instance.clone(), name: name.clone(), value: Some(ShaderParameter::new(kind, edited)) });
                }
                ui.end_row();
            }
            for (slot, name) in compiled.texture_names.iter().enumerate().filter(|(_, name)| !name.is_empty()) {
                let default = compiled.textures.get(slot).cloned().unwrap_or_default();
                let current = overrides.get(name).cloned();
                ui.horizontal(|ui| {
                    let label = if current.is_some() { egui::RichText::new(name).strong() } else { egui::RichText::new(name) };
                    let hint = if default.is_empty() {
                        format!("Image parameter, slot {slot}\nNo default image: samples white until set")
                    } else {
                        format!("Image parameter, slot {slot}\nDefault: {default}")
                    };
                    ui.label(label).on_hover_text(hint);
                });
                shader_texture_picker(ui, state, instance, name, current.as_deref(), &default, actions);
                ui.end_row();
            }
        });
        let unused: Vec<&String> = stored.keys().filter(|name| !declared.contains(&name.as_str())).collect();
        let unused_textures: Vec<&String> = overrides.keys().filter(|name| !compiled.texture_names.contains(name)).collect();
        if !unused.is_empty() || !unused_textures.is_empty() {
            ui.add_space(4.0);
            ui.weak("Set but not used by this shader:");
            for name in unused {
                ui.horizontal(|ui| {
                    if ui.small_button("×").on_hover_text("Remove this value").clicked() {
                        actions.push(Action::SetShaderParameter { instance: instance.clone(), name: name.clone(), value: None });
                    }
                    ui.weak(name);
                });
            }
            for name in unused_textures {
                ui.horizontal(|ui| {
                    if ui.small_button("×").on_hover_text("Remove this texture").clicked() {
                        actions.push(Action::SetShaderTexture { instance: instance.clone(), name: name.clone(), path: None });
                    }
                    ui.weak(format!("{name} (texture)"));
                });
            }
        }
    });
}

fn describe(kind: ParameterKind, value: [f32; 4]) -> String {
    let [x, y, z, _] = value;
    match kind {
        ParameterKind::Number => format!("{x}"),
        ParameterKind::Bool => format!("{}", x > 0.5),
        ParameterKind::Vector2 => format!("{x}, {y}"),
        ParameterKind::Vector3 | ParameterKind::Color3 => format!("{x}, {y}, {z}"),
    }
}

fn shader_texture_picker(ui: &mut egui::Ui, state: &StudioState, instance: &Instance, name: &str, current: Option<&str>, default: &str, actions: &mut Vec<Action>) {
    let target = crate::state::PickTarget::ShaderTexture(name.to_string());
    let picking = state.asset_picking.as_ref().is_some_and(|(picked, picked_target, _)| picked == instance && *picked_target == target);
    let shown = current.unwrap_or(default);
    let label = match (picking, shown.is_empty()) {
        (true, _) => String::from("Click an asset…"),
        (false, true) => String::from("None"),
        (false, false) => {
            let file = if shown.starts_with(shade_core::editable::image::PREFIX) { String::from("EditableImage") } else { shown.rsplit('/').next().unwrap_or(shown).to_string() };
            if current.is_some() { file } else { format!("{file} (default)") }
        }
    };
    ui.horizontal(|ui| {
        let button = egui::Button::selectable(picking, format!("{} {label}", if picking { "🎯" } else { "🗁" })).truncate();
        let response = ui.add_sized([ui.available_width() - 24.0, ui.spacing().interact_size.y], button).on_hover_text("Click, then click an image in the Assets panel");
        if response.clicked() {
            actions.push(if picking { Action::CancelPick } else { Action::BeginAssetPick(instance.clone(), target, AssetFilter::Image) });
        }
        if current.is_some() && ui.small_button("×").on_hover_text("Use the shader's own image").clicked() {
            actions.push(Action::SetShaderTexture { instance: instance.clone(), name: name.to_string(), path: None });
        }
    });
}
