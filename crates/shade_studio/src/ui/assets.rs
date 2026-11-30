use bevy_egui::egui;

use shade_core::instance::AssetFilter;

use super::Action;
use crate::state::{AssetNode, StudioState};

struct Picker<'a> {
    filter: AssetFilter,
    root: &'a std::path::Path,
}

impl Picker<'_> {
    fn relative(&self, path: &std::path::Path) -> String {
        path.strip_prefix(self.root).unwrap_or(path).to_string_lossy().replace('\\', "/")
    }

    fn contains_match(&self, node: &AssetNode) -> bool {
        node.children.iter().any(|child| if child.is_dir { self.contains_match(child) } else { self.filter.accepts(&child.name) })
    }
}

pub fn asset_browser(ui: &mut egui::Ui, state: &StudioState, actions: &mut Vec<Action>) {
    ui.horizontal(|ui| {
        ui.heading("Assets");
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.small_button("⟳").on_hover_text("Refresh").clicked() {
                actions.push(Action::RefreshAssets);
            }
        });
    });
    let assets_root = state.project.assets_dir();
    let picker = state.asset_picking.as_ref().map(|(instance, property, filter)| {
        ui.colored_label(
            ui.visuals().warn_fg_color,
            format!("Picking {property} for {}: click a {} asset (Esc to cancel)", instance.name(), filter.name().to_lowercase()),
        );
        Picker { filter: *filter, root: &assets_root }
    });
    ui.separator();
    egui::ScrollArea::vertical().id_salt("asset_scroll").auto_shrink([false, false]).show(ui, |ui| {
        egui::CollapsingHeader::new("🎬 Scenes").default_open(true).show(ui, |ui| {
            for scene in &state.assets.scenes {
                let current = *scene == state.scene;
                let start = scene == state.project.start_scene();
                let label = format!("{}{}", scene, if start { "  ★" } else { "" });
                let response = ui.add(egui::Button::selectable(current, label));
                if response.double_clicked() {
                    actions.push(Action::OpenScene(scene.clone()));
                }
                response.on_hover_text(if start { "Start scene" } else { "Double-click to open" }).context_menu(|ui| {
                    if ui.button("Open").clicked() {
                        actions.push(Action::OpenScene(scene.clone()));
                        ui.close();
                    }
                    if ui.add_enabled(!start, egui::Button::new("Set as Start Scene")).clicked() {
                        actions.push(Action::SetStartScene(scene.clone()));
                        ui.close();
                    }
                });
            }
            if ui.small_button("+ New Scene").clicked() {
                actions.push(Action::NewScene);
            }
        });
        let response = egui::CollapsingHeader::new("🖼 Assets").default_open(true).open(picker.as_ref().map(|_| true)).show(ui, |ui| {
            directory(ui, &state.assets.assets, picker.as_ref(), true, actions);
        });
        response.header_response.context_menu(|ui| {
            if ui.button("New Shader Graph").clicked() {
                actions.push(Action::NewShader(assets_root.join("shaders")));
                ui.close();
            }
            if ui.button("New Code Shader").clicked() {
                actions.push(Action::NewCodeShader(assets_root.join("shaders"), false));
                ui.close();
            }
            if ui.button("New Medium Shader").clicked() {
                actions.push(Action::NewCodeShader(assets_root.join("shaders"), true));
                ui.close();
            }
            if ui.button("New Sound Graph").clicked() {
                actions.push(Action::NewSoundGraph(assets_root.join("sounds")));
                ui.close();
            }
        });
        egui::CollapsingHeader::new("📜 Scripts").default_open(true).show(ui, |ui| {
            directory(ui, &state.assets.scripts, None, false, actions);
        });
        egui::CollapsingHeader::new("🔧 Extensions").default_open(false).show(ui, |ui| {
            directory(ui, &state.assets.extensions, None, false, actions);
            if ui.small_button("+ New Extension").clicked() {
                actions.push(Action::NewExtension);
            }
        });
    });
}

fn pickable_file(ui: &mut egui::Ui, child: &AssetNode, picker: &Picker, actions: &mut Vec<Action>) {
    let accepted = picker.filter.accepts(&child.name);
    let label = format!("{} {}", icon_for(&child.name), child.name);
    if !accepted {
        ui.add_enabled(false, egui::Button::selectable(false, label));
        return;
    }
    let relative = picker.relative(&child.path);
    if picker.filter == AssetFilter::Mesh && shade_core::mesh::is_model_path(&child.name) {
        egui::CollapsingHeader::new(egui::RichText::new(label).color(ui.visuals().selection.stroke.color))
            .id_salt(("pick_meshes", &child.path))
            .default_open(true)
            .show(ui, |ui| match shade_core::mesh::request(&child.path) {
                Some(model) => {
                    for mesh in &model.meshes {
                        if ui.add(egui::Button::selectable(false, format!("🧩 {}", mesh.name))).on_hover_text("Click to use this mesh").clicked() {
                            actions.push(Action::FinishAssetPick(shade_core::mesh::mesh_id(&relative, &mesh.name)));
                        }
                    }
                }
                None => {
                    ui.weak(shade_core::mesh::failure(&child.path).unwrap_or_else(|| String::from("Reading meshes…")));
                }
            });
        return;
    }
    let text = egui::RichText::new(label).color(ui.visuals().selection.stroke.color);
    if ui.add(egui::Button::selectable(false, text)).on_hover_text(format!("Use {relative}")).clicked() {
        actions.push(Action::FinishAssetPick(relative));
    }
}

fn directory(ui: &mut egui::Ui, node: &AssetNode, picker: Option<&Picker>, deletable: bool, actions: &mut Vec<Action>) {
    if node.children.is_empty() {
        ui.weak("Empty");
    }
    for child in &node.children {
        if child.is_dir {
            let force_open = picker.filter(|picker| picker.contains_match(child)).map(|_| true);
            let response = egui::CollapsingHeader::new(format!("📁 {}", child.name))
                .id_salt(&child.path)
                .open(force_open)
                .show(ui, |ui| directory(ui, child, picker, deletable, actions));
            response.header_response.context_menu(|ui| {
                if ui.button("New Shader Graph").clicked() {
                    actions.push(Action::NewShader(child.path.clone()));
                    ui.close();
                }
                if ui.button("New Code Shader").clicked() {
                    actions.push(Action::NewCodeShader(child.path.clone(), false));
                    ui.close();
                }
                if ui.button("New Medium Shader").clicked() {
                    actions.push(Action::NewCodeShader(child.path.clone(), true));
                    ui.close();
                }
                if ui.button("New Sound Graph").clicked() {
                    actions.push(Action::NewSoundGraph(child.path.clone()));
                    ui.close();
                }
                if deletable {
                    ui.separator();
                    if ui.button("Delete Folder").clicked() {
                        actions.push(Action::RequestDeleteAsset(child.path.clone()));
                        ui.close();
                    }
                }
            });
        } else if let Some(picker) = picker {
            pickable_file(ui, child, picker, actions);
        } else {
            let shader = child.name.ends_with(".shad");
            let sound_graph = child.name.ends_with(&format!(".{}", shade_core::sound::graph::SOUND_GRAPH_EXTENSION));
            let model = shade_core::mesh::is_model_path(&child.name);
            let animation = child.name.ends_with(&format!(".{}", shade_core::animation::ANIMATION_EXTENSION));
            let open = || {
                if shader {
                    Action::OpenShader(child.path.clone())
                } else if sound_graph {
                    Action::OpenSoundGraph(child.path.clone())
                } else if animation {
                    Action::OpenAnimationEditor(Some(child.path.clone()))
                } else if model {
                    Action::InsertModel { path: child.path.clone(), mesh: None }
                } else {
                    Action::OpenPath(child.path.clone())
                }
            };
            let response = ui.add(egui::Button::selectable(false, format!("{} {}", icon_for(&child.name), child.name)));
            if response.double_clicked() {
                actions.push(open());
            }
            response.context_menu(|ui| {
                if ui.button(if shader || sound_graph { "Edit Graph" } else if animation { "Edit Animation" } else { "Open" }).clicked() {
                    actions.push(open());
                    ui.close();
                }
                if model {
                    if ui.button("Insert LoadModel").clicked() {
                        actions.push(Action::InsertModel { path: child.path.clone(), mesh: None });
                        ui.close();
                    }
                    match shade_core::mesh::request(&child.path) {
                        Some(loaded) => {
                            ui.menu_button("Insert Part", |ui| {
                                for mesh in &loaded.meshes {
                                    if ui.button(&mesh.name).clicked() {
                                        actions.push(Action::InsertModel { path: child.path.clone(), mesh: Some(mesh.name.clone()) });
                                        ui.close();
                                    }
                                }
                            });
                            if !loaded.animations.is_empty() {
                                ui.weak(format!("{} animation(s)", loaded.animations.len()));
                            }
                        }
                        None => {
                            ui.weak(shade_core::mesh::failure(&child.path).unwrap_or_else(|| String::from("Reading parts…")));
                        }
                    }
                }
                if shader && ui.button("Open as Text").clicked() {
                    actions.push(Action::OpenPath(child.path.clone()));
                    ui.close();
                }
                if ui.button("Show in Folder").clicked() {
                    if let Some(parent) = child.path.parent() {
                        actions.push(Action::OpenPath(parent.to_path_buf()));
                    }
                    ui.close();
                }
                if deletable {
                    ui.separator();
                    if ui.button("Delete").clicked() {
                        actions.push(Action::RequestDeleteAsset(child.path.clone()));
                        ui.close();
                    }
                }
            });
        }
    }
}

fn icon_for(name: &str) -> &'static str {
    match name.rsplit('.').next().unwrap_or_default() {
        "luau" | "lua" => "📜",
        "shademodel" => "📦",
        "png" | "jpg" | "jpeg" | "webp" => "🖼",
        "wav" | "ogg" | "mp3" | "flac" => "🔊",
        "glb" | "gltf" | "obj" | "fbx" => "🧊",
        "shad" | "shadnode" | "shadcode" => "✨",
        "shadanim" => "🎞",
        "shadsg" => "🎵",
        _ => "🗎",
    }
}
