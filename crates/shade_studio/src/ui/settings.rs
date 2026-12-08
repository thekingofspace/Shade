use bevy_egui::egui;
use shade_core::environment::EnvironmentScope;

use super::Action;
use crate::appearance::{Appearance, AppearanceSettings, FontChoice, FontSlot, MAX_FONT_SIZE, MIN_FONT_SIZE, ThemeColors, ThemePreset};
use crate::settings::StudioSettings;
use crate::state::{SettingsTab, StudioState};

pub fn apply_appearance(ctx: &egui::Context, settings: &StudioSettings, appearance: &mut Appearance, output: &shade_core::output::OutputSink) {
    let scale = settings.ui_scale.clamp(0.5, 2.5);
    if (ctx.zoom_factor() - scale).abs() > f32::EPSILON {
        ctx.set_zoom_factor(scale);
    }
    appearance.apply(ctx, &settings.appearance, output);
    if ctx.global_style().interaction.selectable_labels {
        ctx.all_styles_mut(|style| style.interaction.selectable_labels = false);
    }
}

pub fn settings_window(ctx: &egui::Context, state: &mut StudioState, settings: &mut StudioSettings, appearance: &mut Appearance, actions: &mut Vec<Action>) {
    if !state.settings.open {
        return;
    }
    appearance.poll_pick(&mut settings.appearance);
    let mut open = true;
    egui::Window::new("Settings").open(&mut open).default_width(520.0).collapsible(false).show(ctx, |ui| {
        ui.horizontal(|ui| {
            for (tab, label) in [
                (SettingsTab::Studio, "Studio"),
                (SettingsTab::Appearance, "Appearance"),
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
            SettingsTab::Appearance => appearance_tab(ui, settings, appearance),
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
                if ui.add(egui::Button::new(egui::RichText::new("Support Shade on Patreon").color(crate::appearance::palette(ui.ctx()).on_accent)).fill(accent)).on_hover_text(SUPPORT_URL).clicked() {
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
        ui.colored_label(crate::appearance::palette(ui.ctx()).error, failure);
    }
}

fn studio_tab(ui: &mut egui::Ui, settings: &mut StudioSettings) {
    egui::Grid::new("studio_settings").num_columns(2).spacing([16.0, 8.0]).show(ui, |ui| {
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

const CARD_SIZE: egui::Vec2 = egui::vec2(88.0, 54.0);
const CARD_LABEL_HEIGHT: f32 = 20.0;
const PREVIEW_TEXT: &str = "The quick brown fox jumps over the lazy dog. 0123456789";
const PREVIEW_CODE: &str = "local part = workspace.Part -- O0 l1I {}";

fn appearance_tab(ui: &mut egui::Ui, settings: &mut StudioSettings, appearance: &mut Appearance) {
    ui.strong("Theme");
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        for preset in ThemePreset::ALL {
            let colors = match preset {
                ThemePreset::Custom => settings.appearance.custom.unwrap_or_else(|| settings.appearance.colors()),
                preset => ThemeColors::of(preset),
            };
            if theme_card(ui, preset, &colors, settings.appearance.theme == preset).clicked() {
                settings.appearance.choose(preset);
            }
        }
    });
    if settings.appearance.theme == ThemePreset::Custom {
        ui.add_space(6.0);
        custom_colors(ui, &mut settings.appearance);
    }
    ui.add_space(4.0);
    ui.separator();
    egui::Grid::new("appearance_settings").num_columns(2).spacing([16.0, 8.0]).show(ui, |ui| {
        ui.label("Interface scale");
        ui.add(egui::Slider::new(&mut settings.ui_scale, 0.75..=2.0).step_by(0.05));
        ui.end_row();
        for (slot, label) in [(FontSlot::Interface, "Interface font"), (FontSlot::Code, "Code font")] {
            ui.label(label);
            font_row(ui, slot, &mut settings.appearance, appearance);
            ui.end_row();
        }
        ui.label("Preview");
        font_preview(ui, appearance);
        ui.end_row();
    });
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        let defaults = AppearanceSettings::default();
        let colors_changed = settings.appearance.theme != defaults.theme || settings.appearance.custom.is_some();
        if ui.add_enabled(colors_changed, egui::Button::new("Reset colours")).on_hover_text("Back to the Dark theme, forgetting the custom colours").clicked() {
            settings.appearance.reset_colors();
        }
        let fonts_changed = settings.appearance.interface_font != defaults.interface_font || settings.appearance.code_font != defaults.code_font;
        if ui.add_enabled(fonts_changed, egui::Button::new("Reset fonts")).on_hover_text("Back to the default fonts at 100%").clicked() {
            settings.appearance.reset_fonts();
        }
    });
}

fn theme_card(ui: &mut egui::Ui, preset: ThemePreset, colors: &ThemeColors, selected: bool) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(CARD_SIZE.x, CARD_SIZE.y + CARD_LABEL_HEIGHT), egui::Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    if !ui.is_rect_visible(rect) {
        return response;
    }
    let preview = egui::Rect::from_min_size(rect.min, CARD_SIZE);
    let painter = ui.painter_at(rect.expand(3.0));
    let radius = egui::CornerRadius::same(6);
    painter.rect_filled(preview, radius, colors.background.color());
    let inner = preview.shrink(7.0);
    let bar = egui::Rect::from_min_size(inner.min, egui::vec2(inner.width(), 9.0));
    painter.rect_filled(bar, 2.0, colors.widget.color());
    painter.rect_filled(egui::Rect::from_min_size(bar.min + egui::vec2(3.0, 3.0), egui::vec2(18.0, 3.0)), 1.0, colors.text.color());
    painter.rect_filled(egui::Rect::from_min_size(bar.min + egui::vec2(25.0, 3.0), egui::vec2(14.0, 3.0)), 1.0, colors.weak_text.color());
    let line = |y: f32, width: f32, color: egui::Color32| painter.rect_filled(egui::Rect::from_min_size(egui::pos2(inner.left(), inner.top() + y), egui::vec2(width, 3.0)), 1.0, color);
    line(15.0, inner.width() * 0.62, colors.text.color());
    line(22.0, inner.width() * 0.44, colors.weak_text.color());
    let field = egui::Rect::from_min_max(egui::pos2(inner.left(), inner.bottom() - 10.0), egui::pos2(inner.right() - 26.0, inner.bottom()));
    painter.rect_filled(field, 2.0, colors.text_field.color());
    painter.rect_filled(egui::Rect::from_min_max(egui::pos2(field.right() + 4.0, field.top()), egui::pos2(inner.right(), field.bottom())), 2.0, colors.accent.color());
    painter.rect_filled(egui::Rect::from_min_size(egui::pos2(inner.right() - 22.0, inner.top() + 15.0), egui::vec2(22.0, 3.0)), 1.0, colors.hyperlink.color());
    let visuals = ui.visuals();
    let stroke = if selected {
        egui::Stroke::new(2.0, visuals.selection.stroke.color)
    } else if response.hovered() {
        visuals.widgets.hovered.bg_stroke
    } else {
        egui::Stroke::new(1.0, visuals.widgets.noninteractive.bg_stroke.color)
    };
    painter.rect_stroke(preview, radius, stroke, egui::StrokeKind::Outside);
    let text_color = if selected { visuals.strong_text_color() } else { visuals.text_color() };
    painter.text(egui::pos2(preview.center().x, preview.bottom() + CARD_LABEL_HEIGHT * 0.55), egui::Align2::CENTER_CENTER, preset.label(), egui::FontId::proportional(12.5), text_color);
    response
}

fn custom_colors(ui: &mut egui::Ui, appearance: &mut AppearanceSettings) {
    let mut colors = appearance.colors();
    ui.vertical(|ui| {
        egui::Grid::new("custom_colors").num_columns(4).spacing([10.0, 6.0]).show(ui, |ui| {
            for (index, (label, rgb)) in colors.fields_mut().into_iter().enumerate() {
                let hex = rgb.hex();
                ui.color_edit_button_srgb(&mut rgb.0).on_hover_text(hex);
                ui.label(label);
                if index % 2 == 1 {
                    ui.end_row();
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.weak("Start from");
            for preset in ThemePreset::BUILT_IN {
                if ui.small_button(preset.label()).clicked() {
                    colors = ThemeColors::of(preset);
                }
            }
        });
    });
    if colors != appearance.colors() {
        appearance.custom = Some(colors);
    }
}

fn font_row(ui: &mut egui::Ui, slot: FontSlot, settings: &mut AppearanceSettings, appearance: &mut Appearance) {
    ui.vertical(|ui| {
        ui.horizontal(|ui| {
            font_picker(ui, slot, settings, appearance);
            if ui.add_enabled(!appearance.is_picking(), egui::Button::new("File…")).on_hover_text("Use a .ttf or .otf file").clicked() {
                let start = match &settings.font(slot).font {
                    FontChoice::File(path) => path.parent().map(std::path::Path::to_path_buf),
                    _ => None,
                };
                appearance.pick_font_file(slot, start);
            }
            let setting = settings.font_mut(slot);
            ui.add(
                egui::Slider::new(&mut setting.size, MIN_FONT_SIZE..=MAX_FONT_SIZE)
                    .step_by(0.05)
                    .text("size")
                    .custom_formatter(|value, _| format!("{:.0}%", value * 100.0))
                    .custom_parser(|text| text.trim().trim_end_matches('%').trim().parse::<f64>().ok().map(|value| value / 100.0)),
            )
            .on_hover_text("Text size for this font. Interface scale zooms everything.");
        });
        let choice = &settings.font(slot).font;
        if let Some(error) = appearance.font_error(choice) {
            ui.colored_label(crate::appearance::palette(ui.ctx()).error, format!("Couldn't load {}: {error}. Using the default font.", choice.label(slot)));
        }
    });
}

fn font_picker(ui: &mut egui::Ui, slot: FontSlot, settings: &mut AppearanceSettings, appearance: &mut Appearance) {
    let current = settings.font(slot).font.clone();
    let fonts = appearance.system_fonts();
    let mut chosen = None;
    egui::ComboBox::from_id_salt(("font_picker", slot.index()))
        .selected_text(current.label(slot))
        .width(190.0)
        .height(440.0)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show_ui(ui, |ui| {
            ui.set_min_width(260.0);
            ui.add(egui::TextEdit::singleline(&mut appearance.search[slot.index()]).hint_text("Search installed fonts").desired_width(f32::INFINITY));
            for choice in [FontChoice::Default, FontChoice::NotoSans] {
                if ui.selectable_label(current == choice, choice.label(slot)).clicked() {
                    chosen = Some(choice);
                }
            }
            if matches!(current, FontChoice::File(_)) {
                let _ = ui.selectable_label(true, current.label(slot));
            }
            ui.separator();
            match &fonts {
                None => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.weak("Looking for installed fonts…");
                    });
                }
                Some(fonts) => {
                    let needle = appearance.search[slot.index()].trim().to_lowercase();
                    let monospace_only = slot == FontSlot::Code && !appearance.show_all_code_fonts;
                    let matches: Vec<&crate::appearance::SystemFamily> = fonts
                        .families
                        .iter()
                        .filter(|family| (!monospace_only || family.monospace) && (needle.is_empty() || family.name.to_lowercase().contains(&needle)))
                        .collect();
                    if matches.is_empty() {
                        ui.weak(if fonts.families.is_empty() { "No installed fonts were found." } else { "No installed fonts match." });
                    } else {
                        let row = ui.spacing().interact_size.y;
                        egui::ScrollArea::vertical().id_salt(("font_list", slot.index())).max_height(280.0).auto_shrink([false, true]).show_rows(ui, row, matches.len(), |ui, range| {
                            ui.with_layout(egui::Layout::top_down_justified(egui::Align::Min), |ui| {
                                for family in &matches[range] {
                                    let selected = matches!(&current, FontChoice::System(name) if name == &family.name);
                                    if ui.selectable_label(selected, family.name.as_str()).clicked() {
                                        chosen = Some(FontChoice::System(family.name.clone()));
                                    }
                                }
                            });
                        });
                    }
                }
            }
            ui.separator();
            ui.horizontal(|ui| {
                if slot == FontSlot::Code {
                    ui.checkbox(&mut appearance.show_all_code_fonts, "Show proportional fonts");
                }
                if ui.small_button("Refresh").on_hover_text("Look for newly installed fonts").clicked() {
                    appearance.scan_system_fonts(true);
                }
            });
            if chosen.is_some() {
                ui.close();
            }
        });
    if let Some(choice) = chosen {
        settings.font_mut(slot).font = choice;
    }
}

fn font_preview(ui: &mut egui::Ui, appearance: &Appearance) {
    ui.vertical(|ui| {
        egui::Frame::new().fill(ui.visuals().extreme_bg_color).corner_radius(4.0).inner_margin(egui::Margin::symmetric(10, 8)).show(ui, |ui| {
            ui.label(PREVIEW_TEXT);
            ui.label(egui::RichText::new(PREVIEW_CODE).monospace());
        });
        if appearance.is_loading_fonts() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.weak("Loading font…");
            });
        }
    });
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
        ui.label("Encryption key");
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut window.pack_secret)
                    .password(!window.show_pack_secret)
                    .hint_text("Empty: a random key for this project")
                    .desired_width(240.0),
            );
            ui.checkbox(&mut window.show_pack_secret, "Show");
        });
        ui.end_row();
    });
    ui.weak("The encryption key protects the game data (models, textures, scripts, scenes) in compiled builds. It is saved only on this computer, in .shade/pack-key.txt, never in project.shade. Leading and trailing spaces are ignored.");
    if crate::compile::pack_secret_variable().is_some() {
        ui.colored_label(ui.visuals().warn_fg_color, "SHADE_PACK_KEY is set in Studio's environment and is used instead of this field.");
    }
    if window.pack_secret.trim() != window.saved_pack_secret {
        ui.colored_label(ui.visuals().warn_fg_color, "Changing the key makes players download all game data again with the next update.");
    }
    ui.weak("Teammates who compile must enter the same key to produce identical game data. Without a key every computer uses its own random key.");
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
            actions.push(Action::SavePackSecret(window.pack_secret.clone()));
        }
        if ui.add_enabled(!state.compiling, egui::Button::new("Apply and Compile")).clicked() {
            actions.push(Action::SaveProjectSettings(window.project_name.trim().to_string(), window.draft.clone()));
            actions.push(Action::SavePackSecret(window.pack_secret.clone()));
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
        ui.colored_label(crate::appearance::palette(ui.ctx()).error, error);
    }
}
