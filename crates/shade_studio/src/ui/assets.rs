use bevy_egui::egui;

use shade_core::instance::AssetFilter;

use super::{Action, CodeTemplate};
use super::icons::{self, Icon};
use crate::state::{AssetNode, StudioState};

struct Picker<'a> {
    filter: AssetFilter,
    root: &'a std::path::Path,
    prefix: Option<String>,
}

impl Picker<'_> {
    fn relative(&self, path: &std::path::Path) -> String {
        let relative = path.strip_prefix(self.root).unwrap_or(path).to_string_lossy().replace('\\', "/");
        match &self.prefix {
            Some(prefix) => format!("{prefix}/{relative}"),
            None => relative,
        }
    }

    fn accepts(&self, name: &str) -> bool {
        self.filter.accepts(name) || (self.filter == AssetFilter::Animation && shade_core::mesh::is_model_path(name))
    }

    fn contains_match(&self, node: &AssetNode) -> bool {
        node.children.iter().any(|child| if child.is_dir { self.contains_match(child) } else { self.accepts(&child.name) })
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
        Picker { filter: *filter, root: &assets_root, prefix: None }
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
            directory(ui, &state.assets.assets, &assets_root, picker.as_ref(), true, actions);
        });
        response.header_response.context_menu(|ui| {
            if ui.button("New Shader Graph").clicked() {
                actions.push(Action::NewShader(assets_root.join("shaders")));
                ui.close();
            }
            if ui.button("New Code Shader").clicked() {
                actions.push(Action::NewCodeShader(assets_root.join("shaders"), CodeTemplate::Surface));
                ui.close();
            }
            if ui.button("New Medium Shader").clicked() {
                actions.push(Action::NewCodeShader(assets_root.join("shaders"), CodeTemplate::Medium));
                ui.close();
            }
            if ui.button("New Post Shader").clicked() {
                actions.push(Action::NewCodeShader(assets_root.join("shaders"), CodeTemplate::Post));
                ui.close();
            }
            if ui.button("New Sound Graph").clicked() {
                actions.push(Action::NewSoundGraph(assets_root.join("sounds")));
                ui.close();
            }
            terrain_graph_menu(ui, &assets_root.join("terrain"), actions);
            ui.separator();
            data_file_buttons(ui, &assets_root, actions);
        });
        if !state.assets.extension_assets.is_empty() {
            egui::CollapsingHeader::new("📁 Extension Assets").default_open(false).open(picker.as_ref().map(|_| true)).show(ui, |ui| {
                ui.weak("Read-only: each extension's assets/ folder, used as extensions/<crate>/...");
                for (name, node) in &state.assets.extension_assets {
                    let prefix = format!("{}/{name}", shade_core::project::EXTENSIONS_DIR);
                    let crate_picker = picker.as_ref().map(|picker| Picker { filter: picker.filter, root: &node.path, prefix: Some(prefix.clone()) });
                    let force_open = crate_picker.as_ref().filter(|picker| picker.contains_match(node)).map(|_| true);
                    egui::CollapsingHeader::new(format!("📁 {prefix}"))
                        .id_salt(("extension_assets", name))
                        .open(force_open)
                        .show(ui, |ui| read_only(ui, node, &node.path, &prefix, crate_picker.as_ref(), actions));
                }
            });
        }
        egui::CollapsingHeader::new("📜 Scripts").default_open(true).show(ui, |ui| {
            directory(ui, &state.assets.scripts, &assets_root, None, false, actions);
        });
        egui::CollapsingHeader::new("◆ Shade Script").default_open(true).show(ui, |ui| {
            directory(ui, &state.assets.classes, &assets_root, None, false, actions);
            ui.horizontal(|ui| {
                if ui.small_button("+ New Class").clicked() {
                    actions.push(Action::NewClass);
                }
                if ui.small_button("+ New Trait").clicked() {
                    actions.push(Action::NewTrait);
                }
                if ui.small_button("+ New Enum").clicked() {
                    actions.push(Action::NewEnum);
                }
                if ui.small_button("+ New Global").clicked() {
                    actions.push(Action::NewGlobal);
                }
            });
        });
        egui::CollapsingHeader::new("🔧 Extensions").default_open(false).show(ui, |ui| {
            directory(ui, &state.assets.extensions, &assets_root, None, false, actions);
            if ui.small_button("+ New Extension").clicked() {
                actions.push(Action::NewExtension);
            }
        });
    });
}

fn read_only(ui: &mut egui::Ui, node: &AssetNode, root: &std::path::Path, prefix: &str, picker: Option<&Picker>, actions: &mut Vec<Action>) {
    if node.children.is_empty() {
        ui.weak("Empty");
    }
    for child in &node.children {
        if child.is_dir {
            let force_open = picker.filter(|picker| picker.contains_match(child)).map(|_| true);
            egui::CollapsingHeader::new(format!("📁 {}", child.name))
                .id_salt(&child.path)
                .open(force_open)
                .show(ui, |ui| read_only(ui, child, root, prefix, picker, actions));
        } else if let Some(picker) = picker {
            pickable_file(ui, child, picker, actions);
        } else {
            let relative = format!("{prefix}/{}", child.path.strip_prefix(root).unwrap_or(&child.path).to_string_lossy().replace('\\', "/"));
            let response = icon_row(ui, file_icon(&child.name), child.name.clone(), true).on_hover_text(format!("{relative} (read-only)"));
            if response.double_clicked() {
                actions.push(Action::OpenPath(child.path.clone()));
            }
            response.context_menu(|ui| {
                if ui.button("Copy Asset Path").clicked() {
                    ui.ctx().copy_text(relative.clone());
                    ui.close();
                }
                if ui.button("Open").clicked() {
                    actions.push(Action::OpenPath(child.path.clone()));
                    ui.close();
                }
            });
        }
    }
}

fn data_file_buttons(ui: &mut egui::Ui, folder: &std::path::Path, actions: &mut Vec<Action>) {
    if ui.button("New Text File").clicked() {
        actions.push(Action::NewDataFile { folder: folder.to_path_buf(), extension: "txt" });
        ui.close();
    }
    if ui.button("New JSON File").clicked() {
        actions.push(Action::NewDataFile { folder: folder.to_path_buf(), extension: "json" });
        ui.close();
    }
    if ui.button("Import Files…").on_hover_text("Copy any files (JSON, text, CSV, data...) into this folder").clicked() {
        actions.push(Action::ImportFiles(folder.to_path_buf()));
        ui.close();
    }
}

fn icon_row(ui: &mut egui::Ui, icon: Icon, text: impl Into<egui::WidgetText>, enabled: bool) -> egui::Response {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let (rect, _) = ui.allocate_exact_size(egui::vec2(14.0, 14.0), egui::Sense::hover());
        let color = if enabled { icons::color_for(ui, icon) } else { ui.visuals().weak_text_color() };
        icons::paint(ui.painter(), rect, icon, color);
        ui.add_enabled(enabled, egui::Button::selectable(false, text))
    })
    .inner
}

fn expandable(ui: &mut egui::Ui, id: egui::Id, open: bool, header: impl FnOnce(&mut egui::Ui) -> egui::Response, body: impl FnOnce(&mut egui::Ui)) -> egui::Response {
    let state = egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, open);
    let (_, header, _) = state.show_header(ui, header).body(|ui| body(ui));
    if header.inner.clicked()
        && let Some(mut state) = egui::collapsing_header::CollapsingState::load(ui.ctx(), id)
    {
        state.toggle(ui);
        state.store(ui.ctx());
    }
    header.inner
}

fn model_status(ui: &mut egui::Ui, path: &std::path::Path, reading: &str) {
    ui.weak(shade_core::mesh::failure(path).unwrap_or_else(|| reading.to_string()));
}

fn pickable_file(ui: &mut egui::Ui, child: &AssetNode, picker: &Picker, actions: &mut Vec<Action>) {
    let icon = file_icon(&child.name);
    if !picker.accepts(&child.name) {
        icon_row(ui, icon, child.name.clone(), false);
        return;
    }
    let relative = picker.relative(&child.path);
    let text = egui::RichText::new(&child.name).color(ui.visuals().selection.stroke.color);
    if shade_core::mesh::is_model_path(&child.name) && matches!(picker.filter, AssetFilter::Animation | AssetFilter::Mesh) {
        let clips = picker.filter == AssetFilter::Animation;
        let id = ui.make_persistent_id((if clips { "pick_clips" } else { "pick_meshes" }, &child.path));
        expandable(ui, id, true, |ui| icon_row(ui, icon, text, true), |ui| match shade_core::mesh::request(&child.path) {
            Some(model) if clips && model.animations.is_empty() => {
                ui.weak("No animations");
            }
            Some(model) if clips => {
                for clip in &model.animations {
                    if icon_row(ui, Icon::Animation, clip.name.clone(), true).on_hover_text("Click to use this animation").clicked() {
                        actions.push(Action::FinishAssetPick(shade_core::animation::clip_id(&relative, &clip.name)));
                    }
                }
            }
            Some(model) => {
                for mesh in &model.meshes {
                    if icon_row(ui, Icon::Mesh, mesh.name.clone(), true).on_hover_text("Click to use this mesh").clicked() {
                        actions.push(Action::FinishAssetPick(shade_core::mesh::mesh_id(&relative, &mesh.name)));
                    }
                }
            }
            None => model_status(ui, &child.path, if clips { "Reading animations…" } else { "Reading meshes…" }),
        });
        return;
    }
    if icon_row(ui, icon, text, true).on_hover_text(format!("Use {relative}")).clicked() {
        actions.push(Action::FinishAssetPick(relative));
    }
}

fn model_file(ui: &mut egui::Ui, child: &AssetNode, root: &std::path::Path, actions: &mut Vec<Action>) -> egui::Response {
    let id = ui.make_persistent_id(("model_file", &child.path));
    expandable(ui, id, false, |ui| icon_row(ui, Icon::ModelFile, child.name.clone(), true), |ui| match shade_core::mesh::request(&child.path) {
        Some(model) => {
            for mesh in &model.meshes {
                let response = icon_row(ui, Icon::Mesh, mesh.name.clone(), true).on_hover_text("Double-click to insert this part");
                let insert = || Action::InsertModel { path: child.path.clone(), mesh: Some(mesh.name.clone()) };
                if response.double_clicked() {
                    actions.push(insert());
                }
                response.context_menu(|ui| {
                    if ui.button("Insert Part").clicked() {
                        actions.push(insert());
                        ui.close();
                    }
                });
            }
            let relative = child.path.strip_prefix(root).unwrap_or(&child.path).to_string_lossy().replace('\\', "/");
            for clip in &model.animations {
                let clip_id = shade_core::animation::clip_id(&relative, &clip.name);
                icon_row(ui, Icon::Animation, clip.name.clone(), true).on_hover_text(format!("AnimationId {clip_id}")).context_menu(|ui| {
                    if ui.button("Copy AnimationId").clicked() {
                        ui.ctx().copy_text(clip_id.clone());
                        ui.close();
                    }
                });
            }
            if model.meshes.is_empty() && model.animations.is_empty() {
                ui.weak("No meshes or animations");
            }
        }
        None => model_status(ui, &child.path, "Reading the file…"),
    })
}

fn directory(ui: &mut egui::Ui, node: &AssetNode, root: &std::path::Path, picker: Option<&Picker>, deletable: bool, actions: &mut Vec<Action>) {
    if node.children.is_empty() {
        ui.weak("Empty");
    }
    for child in &node.children {
        if child.is_dir {
            let force_open = picker.filter(|picker| picker.contains_match(child)).map(|_| true);
            let response = egui::CollapsingHeader::new(format!("📁 {}", child.name))
                .id_salt(&child.path)
                .open(force_open)
                .show(ui, |ui| directory(ui, child, root, picker, deletable, actions));
            response.header_response.context_menu(|ui| {
                if ui.button("New Shader Graph").clicked() {
                    actions.push(Action::NewShader(child.path.clone()));
                    ui.close();
                }
                if ui.button("New Code Shader").clicked() {
                    actions.push(Action::NewCodeShader(child.path.clone(), CodeTemplate::Surface));
                    ui.close();
                }
                if ui.button("New Medium Shader").clicked() {
                    actions.push(Action::NewCodeShader(child.path.clone(), CodeTemplate::Medium));
                    ui.close();
                }
                if ui.button("New Post Shader").clicked() {
                    actions.push(Action::NewCodeShader(child.path.clone(), CodeTemplate::Post));
                    ui.close();
                }
                if ui.button("New Sound Graph").clicked() {
                    actions.push(Action::NewSoundGraph(child.path.clone()));
                    ui.close();
                }
                terrain_graph_menu(ui, &child.path, actions);
                if deletable {
                    ui.separator();
                    data_file_buttons(ui, &child.path, actions);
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
            let terrain_graph = child.name.ends_with(&format!(".{}", shade_core::voxel::terrain::TERRAIN_GRAPH_EXTENSION));
            let model = shade_core::mesh::is_model_path(&child.name);
            let animation = child.name.ends_with(&format!(".{}", shade_core::animation::ANIMATION_EXTENSION));
            let open = || {
                if shader {
                    Action::OpenShader(child.path.clone())
                } else if sound_graph {
                    Action::OpenSoundGraph(child.path.clone())
                } else if terrain_graph {
                    Action::OpenTerrainGraph(child.path.clone())
                } else if animation {
                    Action::OpenAnimationEditor(Some(child.path.clone()))
                } else if model {
                    Action::InsertModel { path: child.path.clone(), mesh: None }
                } else {
                    Action::OpenPath(child.path.clone())
                }
            };
            let response = if model { model_file(ui, child, root, actions) } else { icon_row(ui, file_icon(&child.name), child.name.clone(), true) };
            if response.double_clicked() {
                actions.push(open());
            }
            response.context_menu(|ui| {
                if ui.button(if shader || sound_graph || terrain_graph { "Edit Graph" } else if animation { "Edit Animation" } else { "Open" }).clicked() {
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
                                    if icon_row(ui, Icon::Mesh, mesh.name.clone(), true).clicked() {
                                        actions.push(Action::InsertModel { path: child.path.clone(), mesh: Some(mesh.name.clone()) });
                                        ui.close();
                                    }
                                }
                            });
                            if !loaded.animations.is_empty() {
                                let relative = child.path.strip_prefix(root).unwrap_or(&child.path).to_string_lossy().replace('\\', "/");
                                ui.menu_button("Copy AnimationId", |ui| {
                                    for clip in &loaded.animations {
                                        if icon_row(ui, Icon::Animation, clip.name.clone(), true).clicked() {
                                            ui.ctx().copy_text(shade_core::animation::clip_id(&relative, &clip.name));
                                            ui.close();
                                        }
                                    }
                                });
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

fn terrain_graph_menu(ui: &mut egui::Ui, folder: &std::path::Path, actions: &mut Vec<Action>) {
    ui.menu_button("New Terrain Graph", |ui| {
        for (name, description) in shade_core::voxel::terrain::templates::TEMPLATES {
            if ui.button(*name).on_hover_text(*description).clicked() {
                actions.push(Action::NewTerrainGraph(folder.to_path_buf(), name.to_string()));
                ui.close();
            }
        }
    });
}

fn file_icon(name: &str) -> Icon {
    let extension = name.rsplit_once('.').map(|(_, extension)| extension.to_ascii_lowercase()).unwrap_or_default();
    match extension.as_str() {
        "luau" | "lua" => Icon::Script,
        "shademodel" | "class" => Icon::Package,
        "enum" => Icon::GuiList,
        "trait" => Icon::Tag,
        "global" => Icon::Globe,
        "png" | "jpg" | "jpeg" | "webp" | "bmp" | "tga" | "gif" | "hdr" | "exr" => Icon::Image,
        "wav" | "ogg" | "mp3" | "flac" => Icon::Speaker,
        "webm" | "mkv" => Icon::GuiVideo,
        "glb" | "gltf" | "obj" | "fbx" => Icon::ModelFile,
        "shad" | "shadnode" | "shadcode" => Icon::Shadable,
        "shadanim" => Icon::Animation,
        "shadsg" => Icon::Wire,
        "shadterrain" => Icon::Terrain,
        _ => Icon::File,
    }
}
