use bevy_egui::egui;
use shade_core::environment::EnvironmentScope;

use super::Action;
use crate::settings::StudioSettings;
use crate::state::{SettingsTab, StudioState};

pub fn apply_appearance(ctx: &egui::Context, settings: &StudioSettings) {
    let scale = settings.ui_scale.clamp(0.5, 2.5);
    if (ctx.zoom_factor() - scale).abs() > f32::EPSILON {
        ctx.set_zoom_factor(scale);
    }
    let theme = if settings.dark_mode { egui::Theme::Dark } else { egui::Theme::Light };
    if ctx.theme() != theme {
        ctx.set_theme(theme);
    }
    if ctx.global_style().interaction.selectable_labels {
        ctx.all_styles_mut(|style| style.interaction.selectable_labels = false);
    }
}

pub fn settings_window(ctx: &egui::Context, state: &mut StudioState, settings: &mut StudioSettings, actions: &mut Vec<Action>) {
    if !state.settings.open {
        return;
    }
    let mut open = true;
    egui::Window::new("Settings").open(&mut open).default_width(520.0).collapsible(false).show(ctx, |ui| {
        ui.horizontal(|ui| {
            for (tab, label) in [
                (SettingsTab::Studio, "Studio"),
                (SettingsTab::Project, "Project"),
                (SettingsTab::Compile, "Compile"),
                (SettingsTab::Environment, "Environment"),
                (SettingsTab::Plugins, "Plugins"),
            ] {
                ui.selectable_value(&mut state.settings.tab, tab, label);
            }
        });
        ui.separator();
        match state.settings.tab {
            SettingsTab::Studio => studio_tab(ui, settings),
            SettingsTab::Project => project_tab(ui, state, actions),
            SettingsTab::Compile => compile_tab(ui, state, settings, actions),
            SettingsTab::Environment => environment_tab(ui, state, actions),
            SettingsTab::Plugins => plugins_tab(ui, state, actions),
        }
    });
    state.settings.open = open;
}

pub const SUPPORT_URL: &str = "https://www.patreon.com/cw/ShadeEngine";

pub fn support_window(ctx: &egui::Context, state: &mut StudioState, actions: &mut Vec<Action>) {
    if !state.settings.support {
        return;
    }
    let mut open = true;
    let mut chosen = false;
    let screen = ctx.content_rect();
    egui::Window::new("Support Shade")
        .id(egui::Id::new("support_shade"))
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .pivot(egui::Align2::CENTER_CENTER)
        .default_pos(screen.center())
        .default_width(400.0)
        .show(ctx, |ui| {
            ui.set_max_width(400.0);
            ui.add_space(4.0);
            ui.label(egui::RichText::new("Thanks for making games with Shade!").strong().size(16.0));
            ui.add_space(6.0);
            ui.add(egui::Label::new("Shade is free and made by a small team. If it's helping you, please consider supporting it on Patreon. Every bit helps us keep improving the engine.").wrap());
            ui.add_space(6.0);
            ui.weak("The splash screen is now off for this project. You can turn it back on any time in Settings > Project.");
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                let accent = ui.visuals().selection.bg_fill;
                if ui.add(egui::Button::new(egui::RichText::new("Support Shade on Patreon").color(egui::Color32::WHITE)).fill(accent)).on_hover_text(SUPPORT_URL).clicked() {
                    actions.push(Action::OpenUrl(SUPPORT_URL));
                    chosen = true;
                }
                if ui.button("Maybe later").clicked() {
                    chosen = true;
                }
            });
        });
    if !open || chosen {
        state.settings.support = false;
    }
}

fn plugins_tab(ui: &mut egui::Ui, state: &mut StudioState, actions: &mut Vec<Action>) {
    let folder = shade_core::plugin::plugins_dir(state.project.root());
    egui::Grid::new("plugin_settings").num_columns(2).spacing([16.0, 8.0]).show(ui, |ui| {
        ui.label("Plugins folder");
        ui.vertical(|ui| {
            ui.monospace(folder.display().to_string());
            ui.weak("Each plugin is a folder with a meta.json: {\"name\": \"My Plugin\", \"main\": \"Main.script.luau\"}");
        });
        ui.end_row();
    });
    ui.horizontal(|ui| {
        if ui.button("Open folder").clicked() {
            actions.push(Action::OpenPath(folder.clone()));
        }
        if ui.button("Reload plugins").clicked() {
            actions.push(Action::ReloadPlugins);
        }
    });
    ui.separator();
    if state.plugins.plugins.is_empty() {
        ui.weak("No plugins are loaded.");
    }
    for plugin in &state.plugins.plugins {
        ui.horizontal(|ui| {
            ui.strong(&plugin.name);
            if !plugin.description.is_empty() {
                ui.weak(&plugin.description);
            }
        });
    }
    for failure in &state.plugins.failures {
        ui.colored_label(egui::Color32::from_rgb(230, 120, 100), failure);
    }
}

fn studio_tab(ui: &mut egui::Ui, settings: &mut StudioSettings) {
    egui::Grid::new("studio_settings").num_columns(2).spacing([16.0, 8.0]).show(ui, |ui| {
        ui.label("Interface scale");
        ui.add(egui::Slider::new(&mut settings.ui_scale, 0.75..=2.0).step_by(0.05));
        ui.end_row();
        ui.label("Dark theme");
        ui.checkbox(&mut settings.dark_mode, "");
        ui.end_row();
        ui.label("Engine source");
        ui.vertical(|ui| {
            let default_root = settings.engine_root().display().to_string();
            ui.add(egui::TextEdit::singleline(&mut settings.engine_path).hint_text(default_root));
            ui.weak("Used to compile games and extensions. Leave empty to use this Studio's own source.");
        });
        ui.end_row();
        ui.label("Updates");
        ui.vertical(|ui| {
            ui.checkbox(&mut settings.check_updates, "Check for updates on startup");
            ui.weak("Only tells you when a newer Shade is out. Nothing downloads until you choose Update. Help > Check for Updates checks now.");
        });
        ui.end_row();
        ui.label("Extensions");
        ui.vertical(|ui| {
            ui.checkbox(&mut settings.reload_extensions_on_change, "Reload extensions when their source changes");
            ui.weak("Rebuilds Studio in the background after an extension's Rust source, Cargo.toml or runtime files change, and restarts only when the build succeeds. Never during Play.");
        });
        ui.end_row();
        ui.label("Package index");
        ui.vertical(|ui| {
            ui.add(egui::TextEdit::singleline(&mut settings.packages_index).hint_text(shade_update::packages::DEFAULT_INDEX).desired_width(360.0));
            let overridden = std::env::var(shade_update::packages::ENV_INDEX).ok().filter(|value| !value.trim().is_empty());
            match overridden {
                Some(value) => ui.weak(format!("{} is set ({value}), so it is used instead.", shade_update::packages::ENV_INDEX)),
                None => ui.weak(format!("Where Project > Packages… looks: a URL or a local folder holding index.json. Leave empty for the official index. {} overrides it.", shade_update::packages::ENV_INDEX)),
            };
            if !settings.trusted_packages.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    ui.weak(format!("Trusted without asking: {}", settings.trusted_packages.join(", ")));
                    if ui.small_button("Ask again").clicked() {
                        settings.trusted_packages.clear();
                    }
                });
            }
        });
        ui.end_row();
    });
    if ui.button("Reset panel layout").clicked() {
        settings.layout = crate::settings::PanelLayout::default();
    }
}

fn project_tab(ui: &mut egui::Ui, state: &mut StudioState, actions: &mut Vec<Action>) {
    let scenes = state.assets.scenes.clone();
    let window = &mut state.settings;
    egui::Grid::new("project_settings").num_columns(2).spacing([16.0, 8.0]).show(ui, |ui| {
        ui.label("Project name");
        ui.text_edit_singleline(&mut window.project_name);
        ui.end_row();
        ui.label("Game name");
        ui.add(egui::TextEdit::singleline(&mut window.draft.game_name).hint_text("Executable name and window title"));
        ui.end_row();
        ui.label("Author");
        ui.text_edit_singleline(&mut window.draft.author);
        ui.end_row();
        ui.label("Version");
        ui.text_edit_singleline(&mut window.draft.version);
        ui.end_row();
        ui.label("Icon");
        ui.horizontal(|ui| {
            let picking = matches!(state.asset_picking.as_ref(), Some((_, crate::state::PickTarget::ProjectIcon, _)));
            let label = if window.draft.icon.is_empty() { String::from("None") } else { window.draft.icon.clone() };
            let button = egui::Button::selectable(picking, format!("{} {label}", if picking { "🎯" } else { "🗁" })).truncate();
            if ui.add_sized([220.0, ui.spacing().interact_size.y], button).on_hover_text("Click, then click an image in the Assets panel. Shown on the game window and the home screen.").clicked() {
                actions.push(if picking { Action::CancelPick } else { Action::BeginAssetPick(state.edit_game.clone(), crate::state::PickTarget::ProjectIcon, shade_core::instance::AssetFilter::Image) });
            }
            if !window.draft.icon.is_empty() && ui.small_button("×").on_hover_text("Clear").clicked() {
                window.draft.icon.clear();
            }
        });
        ui.end_row();
        ui.label("Splash screen");
        ui.vertical(|ui| {
            ui.checkbox(&mut window.draft.show_splash, "Show \"Made with Shade\" when the game starts");
            ui.weak("Compiled games only. It fades out after about three seconds while the game loads behind it, and players can skip it.");
        });
        ui.end_row();
        ui.label("Start scene");
        ui.label(state.project.start_scene());
        ui.end_row();
    });
    ui.weak(format!("Scenes: {}", scenes.join(", ")));
    ui.add_space(8.0);
    if ui.button("Apply").clicked() {
        actions.push(Action::SaveProjectSettings(window.project_name.trim().to_string(), window.draft.clone()));
    }
}

fn compile_tab(ui: &mut egui::Ui, state: &mut StudioState, settings: &StudioSettings, actions: &mut Vec<Action>) {
    let window = &mut state.settings;
    let compile = &mut window.draft.compile;
    egui::Grid::new("compile_settings").num_columns(2).spacing([16.0, 8.0]).show(ui, |ui| {
        ui.label("Platforms");
        ui.horizontal(|ui| {
            ui.checkbox(&mut compile.windows, "Windows");
            ui.checkbox(&mut compile.linux, "Linux");
        });
        ui.end_row();
        ui.label("Optimized release build");
        ui.checkbox(&mut compile.release, "");
        ui.end_row();
        ui.label("Also build the server");
        ui.checkbox(&mut compile.include_server, "");
        ui.end_row();
        ui.label("Ship environment key with server");
        ui.checkbox(&mut compile.include_environment_key, "");
        ui.end_row();
        ui.label("Output folder");
        ui.text_edit_singleline(&mut compile.output_directory);
        ui.end_row();
        for (label, method, id) in [("Game build", &mut compile.game_build, "game_build"), ("Server build", &mut compile.server_build, "server_build")] {
            ui.label(label);
            egui::ComboBox::from_id_salt(id).selected_text(method.label()).width(260.0).show_ui(ui, |ui| {
                for option in shade_core::project::BuildMethod::ALL {
                    ui.selectable_value(method, option, option.label());
                }
            });
            ui.end_row();
        }
    });
    if compile.game_build == shade_core::project::BuildMethod::SharedLibrary || compile.server_build == shade_core::project::BuildMethod::SharedLibrary {
        ui.weak("Shared library builds produce a .dll (Windows) or .so (Linux) that a C#, JavaScript or Python program loads and runs. Each build folder gets a host/ folder with shade.h and starter host programs. Scripts talk to the host through BuildService.");
    }
    if compile.include_environment_key {
        ui.colored_label(ui.visuals().warn_fg_color, "Anyone with the server build can decrypt its environment values. Prefer setting SHADE_ENVIRONMENT_KEY on the host.");
    }
    ui.weak(format!(
        "Games are built with cargo from {} and include {} extension crate(s) from the project's extensions folder.",
        settings.engine_root().display(),
        state.project.extension_crates().len()
    ));
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        if ui.button("Apply").clicked() {
            actions.push(Action::SaveProjectSettings(window.project_name.trim().to_string(), window.draft.clone()));
        }
        if ui.add_enabled(!state.compiling, egui::Button::new("Apply and Compile")).clicked() {
            actions.push(Action::SaveProjectSettings(window.project_name.trim().to_string(), window.draft.clone()));
            actions.push(Action::Compile);
        }
    });
}

fn scope_picker(ui: &mut egui::Ui, id: impl std::hash::Hash + std::fmt::Debug, scope: &mut EnvironmentScope) -> bool {
    let before = *scope;
    egui::ComboBox::from_id_salt(id).selected_text(scope.name()).show_ui(ui, |ui| {
        for option in EnvironmentScope::ALL {
            ui.selectable_value(scope, option, option.name());
        }
    });
    *scope != before
}

fn environment_tab(ui: &mut egui::Ui, state: &mut StudioState, actions: &mut Vec<Action>) {
    ui.label("Values are encrypted with the project key and only decrypted when a script calls EnvironmentService:GetAsync.");
    if !state.environment.has_key() {
        ui.weak("A key will be created in .shade/environment.key (git-ignored) when you add the first value.");
    }
    ui.add_space(6.0);
    egui::Grid::new("environment_entries").num_columns(4).striped(true).spacing([12.0, 6.0]).show(ui, |ui| {
        for (name, scope) in state.environment.entries() {
            ui.monospace(&name);
            ui.weak("••••••");
            let mut chosen = scope;
            if scope_picker(ui, ("scope", &name), &mut chosen) {
                actions.push(Action::SetEnvironmentScope(name.clone(), chosen));
            }
            if ui.small_button("🗑").on_hover_text("Remove").clicked() {
                actions.push(Action::RemoveEnvironment(name.clone()));
            }
            ui.end_row();
        }
    });
    ui.separator();
    let draft = &mut state.settings.environment;
    ui.horizontal(|ui| {
        ui.add(egui::TextEdit::singleline(&mut draft.name).hint_text("NAME").desired_width(140.0));
        ui.add(egui::TextEdit::singleline(&mut draft.value).hint_text("value").password(true).desired_width(160.0));
        scope_picker(ui, "new_scope", &mut draft.scope);
        if ui.button("Set").clicked() && !draft.name.trim().is_empty() {
            actions.push(Action::SetEnvironment {
                name: draft.name.trim().to_string(),
                value: draft.value.clone(),
                scope: draft.scope,
            });
        }
    });
    if let Some(error) = &draft.error {
        ui.colored_label(egui::Color32::LIGHT_RED, error);
    }
}
