use std::borrow::Cow;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use bevy::prelude::Resource;
use bevy_egui::egui;
use crossbeam_channel::{Receiver, TryRecvError, bounded};
use egui::epaint::text::{FontData, FontDefinitions, FontFamily, FontTweak};
use egui::{Color32, Stroke, Theme, Visuals};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use shade_core::output::OutputSink;
use shade_core::tasks::spawn_blocking;

pub const MIN_FONT_SIZE: f32 = 0.75;
pub const MAX_FONT_SIZE: f32 = 1.5;
pub const INTERFACE_FONT: &str = "studio-interface";
pub const CODE_FONT: &str = "studio-code";
pub const DEFAULT_INTERFACE_FONT: &str = "Ubuntu-Light";
pub const DEFAULT_CODE_FONT: &str = "Hack";
pub const FONT_EXTENSIONS: [&str; 4] = ["ttf", "otf", "ttc", "otc"];
const MAX_FONT_BYTES: u64 = 64 * 1024 * 1024;
const PALETTE_ID: &str = "studio_palette";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Rgb(pub [u8; 3]);

impl Rgb {
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self([r, g, b])
    }

    pub const fn gray(value: u8) -> Self {
        Self([value, value, value])
    }

    pub fn color(self) -> Color32 {
        Color32::from_rgb(self.0[0], self.0[1], self.0[2])
    }

    pub fn from_color(color: Color32) -> Self {
        let [r, g, b, _] = color.to_srgba_unmultiplied();
        Self([r, g, b])
    }

    pub fn hex(self) -> String {
        format!("#{:02x}{:02x}{:02x}", self.0[0], self.0[1], self.0[2])
    }

    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        let digits = text.strip_prefix('#').unwrap_or(text);
        if digits.len() != 6 || !digits.is_ascii() {
            return None;
        }
        let channel = |index: usize| u8::from_str_radix(&digits[index * 2..index * 2 + 2], 16).ok();
        Some(Self([channel(0)?, channel(1)?, channel(2)?]))
    }

    pub fn luminance(self) -> f32 {
        luminance(self.color())
    }
}

impl Serialize for Rgb {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.hex())
    }
}

impl<'de> Deserialize<'de> for Rgb {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Rgb::parse(&text).ok_or_else(|| serde::de::Error::custom(format!("{text:?} is not a #rrggbb colour")))
    }
}

pub fn luminance(color: Color32) -> f32 {
    let linear = |channel: u8| {
        let value = channel as f32 / 255.0;
        if value <= 0.04045 { value / 12.92 } else { ((value + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * linear(color.r()) + 0.7152 * linear(color.g()) + 0.0722 * linear(color.b())
}

pub fn contrast(a: Color32, b: Color32) -> f32 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

pub fn hex(color: Color32) -> String {
    Rgb::from_color(color).hex()
}

fn mix(from: Color32, to: Color32, amount: f32) -> Color32 {
    from.lerp_to_gamma(to, amount)
}

pub fn readable(visuals: &Visuals, color: Color32) -> Color32 {
    if visuals.dark_mode { color } else { mix(color, Color32::BLACK, 0.4) }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ThemePreset {
    #[default]
    Dark,
    Light,
    Midnight,
    HighContrast,
    Custom,
}

impl ThemePreset {
    pub const ALL: [ThemePreset; 5] = [ThemePreset::Dark, ThemePreset::Light, ThemePreset::Midnight, ThemePreset::HighContrast, ThemePreset::Custom];
    pub const BUILT_IN: [ThemePreset; 4] = [ThemePreset::Dark, ThemePreset::Light, ThemePreset::Midnight, ThemePreset::HighContrast];

    pub fn label(self) -> &'static str {
        match self {
            ThemePreset::Dark => "Dark",
            ThemePreset::Light => "Light",
            ThemePreset::Midnight => "Midnight",
            ThemePreset::HighContrast => "High contrast",
            ThemePreset::Custom => "Custom",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default)]
pub struct ThemeColors {
    pub background: Rgb,
    pub text_field: Rgb,
    pub text: Rgb,
    pub weak_text: Rgb,
    pub accent: Rgb,
    pub hyperlink: Rgb,
    pub warning: Rgb,
    pub error: Rgb,
    pub widget: Rgb,
    pub widget_hover: Rgb,
}

impl Default for ThemeColors {
    fn default() -> Self {
        Self::DARK
    }
}

impl ThemeColors {
    pub const DARK: ThemeColors = ThemeColors {
        background: Rgb::gray(27),
        text_field: Rgb::gray(10),
        text: Rgb::gray(140),
        weak_text: Rgb::gray(95),
        accent: Rgb::new(0, 92, 128),
        hyperlink: Rgb::new(90, 170, 255),
        warning: Rgb::new(240, 190, 70),
        error: Rgb::new(240, 90, 90),
        widget: Rgb::gray(60),
        widget_hover: Rgb::gray(70),
    };

    pub const LIGHT: ThemeColors = ThemeColors {
        background: Rgb::gray(248),
        text_field: Rgb::gray(255),
        text: Rgb::gray(80),
        weak_text: Rgb::gray(140),
        accent: Rgb::new(144, 209, 255),
        hyperlink: Rgb::new(0, 120, 210),
        warning: Rgb::new(176, 104, 0),
        error: Rgb::new(200, 40, 40),
        widget: Rgb::gray(230),
        widget_hover: Rgb::gray(220),
    };

    pub const MIDNIGHT: ThemeColors = ThemeColors {
        background: Rgb::new(21, 24, 36),
        text_field: Rgb::new(11, 13, 21),
        text: Rgb::new(164, 172, 198),
        weak_text: Rgb::new(100, 108, 134),
        accent: Rgb::new(44, 78, 156),
        hyperlink: Rgb::new(122, 162, 247),
        warning: Rgb::new(224, 175, 104),
        error: Rgb::new(247, 118, 142),
        widget: Rgb::new(38, 44, 64),
        widget_hover: Rgb::new(50, 58, 84),
    };

    pub const HIGH_CONTRAST: ThemeColors = ThemeColors {
        background: Rgb::gray(0),
        text_field: Rgb::gray(12),
        text: Rgb::gray(255),
        weak_text: Rgb::gray(200),
        accent: Rgb::new(31, 95, 209),
        hyperlink: Rgb::new(255, 255, 0),
        warning: Rgb::new(255, 200, 61),
        error: Rgb::new(255, 107, 107),
        widget: Rgb::gray(32),
        widget_hover: Rgb::gray(64),
    };

    pub const fn of(preset: ThemePreset) -> Self {
        match preset {
            ThemePreset::Dark | ThemePreset::Custom => Self::DARK,
            ThemePreset::Light => Self::LIGHT,
            ThemePreset::Midnight => Self::MIDNIGHT,
            ThemePreset::HighContrast => Self::HIGH_CONTRAST,
        }
    }

    pub fn is_dark(&self) -> bool {
        self.background.luminance() < 0.4
    }

    pub fn fields_mut(&mut self) -> [(&'static str, &mut Rgb); 10] {
        [
            ("Background", &mut self.background),
            ("Text fields", &mut self.text_field),
            ("Text", &mut self.text),
            ("Weak text", &mut self.weak_text),
            ("Accent", &mut self.accent),
            ("Links", &mut self.hyperlink),
            ("Warnings", &mut self.warning),
            ("Errors", &mut self.error),
            ("Buttons", &mut self.widget),
            ("Buttons (hover)", &mut self.widget_hover),
        ]
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FontChoice {
    #[default]
    Default,
    NotoSans,
    System(String),
    File(PathBuf),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FontSlot {
    Interface,
    Code,
}

impl FontSlot {
    pub fn index(self) -> usize {
        match self {
            FontSlot::Interface => 0,
            FontSlot::Code => 1,
        }
    }

    fn family(self) -> FontFamily {
        match self {
            FontSlot::Interface => FontFamily::Proportional,
            FontSlot::Code => FontFamily::Monospace,
        }
    }

    fn entry(self) -> &'static str {
        match self {
            FontSlot::Interface => INTERFACE_FONT,
            FontSlot::Code => CODE_FONT,
        }
    }

    fn default_font(self) -> &'static str {
        match self {
            FontSlot::Interface => DEFAULT_INTERFACE_FONT,
            FontSlot::Code => DEFAULT_CODE_FONT,
        }
    }
}

impl FontChoice {
    pub fn label(&self, slot: FontSlot) -> String {
        match self {
            FontChoice::Default => String::from(match slot {
                FontSlot::Interface => "Default (Ubuntu Light)",
                FontSlot::Code => "Default (Hack)",
            }),
            FontChoice::NotoSans => String::from("Noto Sans"),
            FontChoice::System(family) => family.clone(),
            FontChoice::File(path) => path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_else(|| path.display().to_string()),
        }
    }

    fn needs_loading(&self) -> bool {
        matches!(self, FontChoice::System(_) | FontChoice::File(_))
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FontSetting {
    pub font: FontChoice,
    pub size: f32,
}

impl Default for FontSetting {
    fn default() -> Self {
        Self { font: FontChoice::Default, size: 1.0 }
    }
}

impl FontSetting {
    fn normalized(&self) -> Self {
        let size = if self.size.is_finite() { self.size.clamp(MIN_FONT_SIZE, MAX_FONT_SIZE) } else { 1.0 };
        Self { font: self.font.clone(), size }
    }

    fn scaled(&self) -> bool {
        (self.size - 1.0).abs() > 0.001
    }

    pub fn is_default(&self) -> bool {
        self.font == FontChoice::Default && !self.scaled()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppearanceSettings {
    pub theme: ThemePreset,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub custom: Option<ThemeColors>,
    pub interface_font: FontSetting,
    pub code_font: FontSetting,
}

impl AppearanceSettings {
    pub fn colors(&self) -> ThemeColors {
        match self.theme {
            ThemePreset::Custom => self.custom.unwrap_or(ThemeColors::DARK),
            preset => ThemeColors::of(preset),
        }
    }

    pub fn choose(&mut self, preset: ThemePreset) {
        if preset == ThemePreset::Custom && self.custom.is_none() {
            self.custom = Some(self.colors());
        }
        self.theme = preset;
    }

    pub fn font(&self, slot: FontSlot) -> &FontSetting {
        match slot {
            FontSlot::Interface => &self.interface_font,
            FontSlot::Code => &self.code_font,
        }
    }

    pub fn font_mut(&mut self, slot: FontSlot) -> &mut FontSetting {
        match slot {
            FontSlot::Interface => &mut self.interface_font,
            FontSlot::Code => &mut self.code_font,
        }
    }

    pub fn reset_colors(&mut self) {
        self.theme = ThemePreset::Dark;
        self.custom = None;
    }

    pub fn reset_fonts(&mut self) {
        self.interface_font = FontSetting::default();
        self.code_font = FontSetting::default();
    }
}

pub fn visuals(appearance: &AppearanceSettings) -> Visuals {
    match appearance.theme {
        ThemePreset::Dark => Visuals::dark(),
        ThemePreset::Light => Visuals::light(),
        ThemePreset::HighContrast => high_contrast(themed(&ThemeColors::HIGH_CONTRAST)),
        ThemePreset::Midnight | ThemePreset::Custom => themed(&appearance.colors()),
    }
}

fn readable_on(color: Color32, dark: bool) -> Color32 {
    if dark { mix(color, Color32::WHITE, 0.75) } else { mix(color, Color32::BLACK, 0.65) }
}

pub fn themed(colors: &ThemeColors) -> Visuals {
    let dark = colors.is_dark();
    let mut visuals = if dark { Visuals::dark() } else { Visuals::light() };
    let background = colors.background.color();
    let text = colors.text.color();
    let widget = colors.widget.color();
    let hover = colors.widget_hover.color();
    let accent = colors.accent.color();
    let strong = if dark { Color32::WHITE } else { Color32::BLACK };
    let line = mix(background, text, 0.3);
    visuals.panel_fill = background;
    visuals.window_fill = background;
    visuals.window_stroke.color = line;
    visuals.extreme_bg_color = colors.text_field.color();
    visuals.text_edit_bg_color = None;
    visuals.code_bg_color = widget;
    visuals.hyperlink_color = colors.hyperlink.color();
    visuals.warn_fg_color = colors.warning.color();
    visuals.error_fg_color = colors.error.color();
    visuals.override_text_color = None;
    visuals.weak_text_color = Some(colors.weak_text.color());
    let widgets = &mut visuals.widgets;
    widgets.noninteractive.bg_fill = background;
    widgets.noninteractive.weak_bg_fill = background;
    widgets.noninteractive.bg_stroke.color = line;
    widgets.noninteractive.fg_stroke.color = text;
    widgets.inactive.bg_fill = widget;
    widgets.inactive.weak_bg_fill = widget;
    widgets.inactive.fg_stroke.color = mix(text, strong, 0.35);
    widgets.hovered.bg_fill = hover;
    widgets.hovered.weak_bg_fill = hover;
    widgets.hovered.bg_stroke.color = mix(text, strong, 0.1);
    widgets.hovered.fg_stroke.color = mix(text, strong, 0.85);
    let pressed = mix(hover, accent, 0.3);
    widgets.active.bg_fill = pressed;
    widgets.active.weak_bg_fill = pressed;
    widgets.active.bg_stroke.color = strong;
    widgets.active.fg_stroke.color = strong;
    widgets.open.weak_bg_fill = mix(background, widget, 0.55);
    widgets.open.bg_fill = background;
    widgets.open.bg_stroke.color = line;
    widgets.open.fg_stroke.color = mix(text, strong, 0.6);
    visuals.selection.bg_fill = accent;
    visuals.selection.stroke.color = readable_on(accent, colors.accent.luminance() < 0.4);
    visuals.text_cursor.stroke.color = readable_on(accent, dark);
    visuals
}

fn high_contrast(mut visuals: Visuals) -> Visuals {
    let outline = Color32::from_gray(200);
    visuals.window_stroke = Stroke::new(1.0, outline);
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, Color32::from_gray(150));
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, outline);
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.5, Color32::WHITE);
    visuals.widgets.open.bg_stroke = Stroke::new(1.0, outline);
    visuals.selection.stroke = Stroke::new(1.0, Color32::WHITE);
    visuals.text_cursor.stroke.color = Color32::WHITE;
    visuals
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    pub warning: Color32,
    pub error: Color32,
    pub success: Color32,
    pub saved: Color32,
    pub on_accent: Color32,
    pub client: Color32,
    pub server: Color32,
    pub command: Color32,
    pub thread: Color32,
    pub sources: [Color32; 6],
    pub string: Color32,
    pub number: Color32,
    pub keyword: Color32,
}

impl Default for Palette {
    fn default() -> Self {
        Self::DARK
    }
}

impl Palette {
    pub const DARK: Palette = Palette {
        warning: Color32::from_rgb(240, 190, 70),
        error: Color32::from_rgb(240, 90, 90),
        success: Color32::from_rgb(110, 200, 120),
        saved: Color32::from_rgb(123, 216, 143),
        on_accent: Color32::WHITE,
        client: Color32::from_rgb(110, 205, 160),
        server: Color32::from_rgb(235, 150, 90),
        command: Color32::from_rgb(185, 160, 235),
        thread: Color32::from_rgb(240, 180, 120),
        sources: [
            Color32::from_rgb(214, 160, 220),
            Color32::from_rgb(200, 200, 120),
            Color32::from_rgb(230, 140, 160),
            Color32::from_rgb(150, 200, 200),
            Color32::from_rgb(220, 180, 140),
            Color32::from_rgb(170, 210, 150),
        ],
        string: Color32::from_rgb(210, 165, 120),
        number: Color32::from_rgb(170, 210, 150),
        keyword: Color32::from_rgb(200, 150, 225),
    };

    pub const LIGHT: Palette = Palette {
        warning: Color32::from_rgb(176, 104, 0),
        error: Color32::from_rgb(200, 40, 40),
        success: Color32::from_rgb(30, 130, 60),
        saved: Color32::from_rgb(30, 130, 60),
        on_accent: Color32::from_gray(20),
        client: Color32::from_rgb(0, 128, 90),
        server: Color32::from_rgb(180, 84, 16),
        command: Color32::from_rgb(110, 70, 190),
        thread: Color32::from_rgb(160, 96, 24),
        sources: [
            Color32::from_rgb(150, 60, 160),
            Color32::from_rgb(120, 112, 0),
            Color32::from_rgb(180, 50, 90),
            Color32::from_rgb(0, 118, 128),
            Color32::from_rgb(150, 92, 36),
            Color32::from_rgb(60, 128, 40),
        ],
        string: Color32::from_rgb(160, 90, 30),
        number: Color32::from_rgb(40, 120, 40),
        keyword: Color32::from_rgb(130, 60, 170),
    };

    pub fn for_colors(colors: &ThemeColors) -> Self {
        let mut palette = if colors.is_dark() { Self::DARK } else { Self::LIGHT };
        palette.warning = colors.warning.color();
        palette.error = colors.error.color();
        let accent = colors.accent.color();
        let dark_text = Color32::from_gray(20);
        palette.on_accent = if contrast(Color32::WHITE, accent) >= contrast(dark_text, accent) { Color32::WHITE } else { dark_text };
        palette
    }
}

pub fn palette(ctx: &egui::Context) -> Palette {
    ctx.data(|data| data.get_temp::<Palette>(egui::Id::new(PALETTE_ID))).unwrap_or_default()
}

#[derive(Clone, Debug)]
pub enum FontBytes {
    Static(&'static [u8]),
    Shared(Arc<[u8]>),
}

impl FontBytes {
    fn to_cow(&self) -> Cow<'static, [u8]> {
        match self {
            FontBytes::Static(bytes) => Cow::Borrowed(bytes),
            FontBytes::Shared(bytes) => Cow::Owned(bytes.to_vec()),
        }
    }
}

#[derive(Clone, Debug)]
pub struct LoadedFont {
    pub bytes: FontBytes,
    pub index: u32,
}

pub fn validate_font(bytes: &[u8], index: u32) -> Result<(), String> {
    use skrifa::MetadataProvider;
    let font = skrifa::FontRef::from_index(bytes, index).map_err(|error| format!("it isn't a TrueType or OpenType font ({error})"))?;
    if font.outline_glyphs().format().is_none() {
        return Err(String::from("it has no outline glyphs (bitmap-only fonts can't be used)"));
    }
    if font.charmap().mappings().next().is_none() {
        return Err(String::from("it doesn't map any characters"));
    }
    Ok(())
}

pub fn font_definitions(settings: [&FontSetting; 2], fonts: [Option<&LoadedFont>; 2]) -> FontDefinitions {
    let mut definitions = FontDefinitions::default();
    for (slot, (setting, font)) in [FontSlot::Interface, FontSlot::Code].into_iter().zip(settings.into_iter().zip(fonts)) {
        let setting = setting.normalized();
        let tweak = FontTweak { scale: setting.size, ..FontTweak::default() };
        let data = match font {
            Some(font) => FontData { font: font.bytes.to_cow(), index: font.index, tweak },
            None if setting.scaled() => match definitions.font_data.get(slot.default_font()) {
                Some(base) => FontData { tweak, ..(**base).clone() },
                None => continue,
            },
            None => continue,
        };
        definitions.font_data.insert(slot.entry().to_owned(), Arc::new(data));
        definitions.families.entry(slot.family()).or_default().insert(0, slot.entry().to_owned());
    }
    definitions
}

fn read_font_file(path: &Path) -> Result<LoadedFont, String> {
    let size = std::fs::metadata(path).map_err(|error| error.to_string())?.len();
    if size > MAX_FONT_BYTES {
        return Err(format!("it is larger than {} MB", MAX_FONT_BYTES / (1024 * 1024)));
    }
    let bytes = std::fs::read(path).map_err(|error| error.to_string())?;
    validate_font(&bytes, 0)?;
    Ok(LoadedFont { bytes: FontBytes::Shared(Arc::from(bytes)), index: 0 })
}

static DATABASE: Mutex<Option<Arc<fontdb::Database>>> = Mutex::new(None);

fn system_database(refresh: bool) -> Arc<fontdb::Database> {
    let mut slot = DATABASE.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(database) = slot.as_ref().filter(|_| !refresh) {
        return database.clone();
    }
    let mut database = fontdb::Database::new();
    database.load_system_fonts();
    let database = Arc::new(database);
    *slot = Some(database.clone());
    database
}

fn read_system_font(family: &str) -> Result<LoadedFont, String> {
    let database = system_database(false);
    let query = fontdb::Query { families: &[fontdb::Family::Name(family)], ..fontdb::Query::default() };
    let id = database.query(&query).ok_or_else(|| String::from("it isn't installed"))?;
    let (bytes, index) = database.with_face_data(id, |data, index| (data.to_vec(), index)).ok_or_else(|| String::from("its file can't be read"))?;
    validate_font(&bytes, index)?;
    Ok(LoadedFont { bytes: FontBytes::Shared(Arc::from(bytes)), index })
}

pub fn load_font(choice: &FontChoice) -> Result<Option<LoadedFont>, String> {
    match choice {
        FontChoice::Default => Ok(None),
        FontChoice::NotoSans => Ok(Some(LoadedFont { bytes: FontBytes::Static(shade_core::gui::text::NOTO_SANS_REGULAR), index: 0 })),
        FontChoice::System(family) => read_system_font(family).map(Some),
        FontChoice::File(path) => read_font_file(path).map(Some),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SystemFamily {
    pub name: String,
    pub monospace: bool,
}

#[derive(Clone, Debug, Default)]
pub struct SystemFonts {
    pub families: Vec<SystemFamily>,
}

impl SystemFonts {
    pub fn from_database(database: &fontdb::Database) -> Self {
        let mut found: HashMap<String, SystemFamily> = HashMap::new();
        for face in database.faces() {
            let Some((name, _)) = face.families.first() else {
                continue;
            };
            let name = name.trim();
            if name.is_empty() || name.starts_with('.') {
                continue;
            }
            let entry = found.entry(name.to_lowercase()).or_insert_with(|| SystemFamily { name: name.to_string(), monospace: false });
            entry.monospace |= face.monospaced;
        }
        let mut families: Vec<SystemFamily> = found.into_values().collect();
        families.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then_with(|| a.name.cmp(&b.name)));
        Self { families }
    }
}

type Loaded = Vec<(FontChoice, Result<Option<LoadedFont>, String>)>;

#[derive(Default)]
enum SystemList {
    #[default]
    Idle,
    Loading(Receiver<SystemFonts>),
    Ready(Arc<SystemFonts>),
}

#[derive(Resource, Default)]
pub struct Appearance {
    theme: Option<(ThemePreset, ThemeColors)>,
    palette: Palette,
    fonts: Option<[FontSetting; 2]>,
    stale: bool,
    loaded: HashMap<FontChoice, Result<LoadedFont, String>>,
    loading: Option<(Vec<FontChoice>, Receiver<Loaded>)>,
    system: SystemList,
    pick: Option<(FontSlot, Receiver<Option<PathBuf>>)>,
    pub search: [String; 2],
    pub show_all_code_fonts: bool,
}

impl Appearance {
    pub fn palette(&self) -> Palette {
        self.palette
    }

    pub fn apply(&mut self, ctx: &egui::Context, settings: &AppearanceSettings, output: &OutputSink) {
        self.apply_theme(ctx, settings);
        self.apply_fonts(ctx, settings, output);
    }

    fn apply_theme(&mut self, ctx: &egui::Context, settings: &AppearanceSettings) {
        let colors = settings.colors();
        let key = (settings.theme, colors);
        let visuals = if self.theme == Some(key) { None } else { Some(visuals(settings)) };
        let theme = match &visuals {
            Some(visuals) => if visuals.dark_mode { Theme::Dark } else { Theme::Light },
            None => ctx.theme(),
        };
        if let Some(visuals) = visuals {
            ctx.set_visuals_of(theme, visuals);
            self.palette = Palette::for_colors(&colors);
            let palette = self.palette;
            ctx.data_mut(|data| data.insert_temp(egui::Id::new(PALETTE_ID), palette));
            self.theme = Some(key);
        }
        if ctx.theme() != theme {
            ctx.set_theme(theme);
        }
    }

    fn apply_fonts(&mut self, ctx: &egui::Context, settings: &AppearanceSettings, output: &OutputSink) {
        self.poll_loading(output);
        let wanted = [settings.interface_font.normalized(), settings.code_font.normalized()];
        let current = match &self.fonts {
            Some(fonts) => fonts == &wanted,
            None => wanted.iter().all(FontSetting::is_default),
        };
        if current && !self.stale {
            return;
        }
        if self.fonts.is_some() && ctx.input(|input| input.pointer.any_down()) {
            return;
        }
        let mut missing: Vec<FontChoice> = Vec::new();
        for setting in &wanted {
            if setting.font.needs_loading() && !self.loaded.contains_key(&setting.font) && !missing.contains(&setting.font) {
                missing.push(setting.font.clone());
            }
        }
        if !missing.is_empty() {
            if self.loading.as_ref().is_none_or(|(choices, _)| choices != &missing) {
                self.loading = Some((missing.clone(), spawn_loader(missing)));
            }
            return;
        }
        let resolved: Vec<Option<LoadedFont>> = wanted.iter().map(|setting| self.resolve(&setting.font)).collect();
        ctx.set_fonts(font_definitions([&wanted[0], &wanted[1]], [resolved[0].as_ref(), resolved[1].as_ref()]));
        self.loaded.retain(|choice, _| wanted.iter().any(|setting| &setting.font == choice));
        self.fonts = Some(wanted);
        self.stale = false;
    }

    fn resolve(&self, choice: &FontChoice) -> Option<LoadedFont> {
        match choice {
            FontChoice::Default => None,
            FontChoice::NotoSans => load_font(choice).ok().flatten(),
            other => self.loaded.get(other).and_then(|result| result.as_ref().ok()).cloned(),
        }
    }

    fn poll_loading(&mut self, output: &OutputSink) {
        let Some((choices, receiver)) = &self.loading else {
            return;
        };
        let results = match receiver.try_recv() {
            Ok(results) => results,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => choices.iter().map(|choice| (choice.clone(), Err(String::from("the font loader stopped")))).collect(),
        };
        self.loading = None;
        for (choice, result) in results {
            let result = match result {
                Ok(Some(font)) => Ok(font),
                Ok(None) => continue,
                Err(error) => {
                    output.warn(format!("Couldn't load the font {}: {error}. Using the default font instead.", describe(&choice)));
                    Err(error)
                }
            };
            self.loaded.insert(choice, result);
        }
    }

    pub fn is_loading_fonts(&self) -> bool {
        self.loading.is_some()
    }

    pub fn font_error(&self, choice: &FontChoice) -> Option<&str> {
        self.loaded.get(choice).and_then(|result| result.as_ref().err()).map(String::as_str)
    }

    pub fn system_fonts(&mut self) -> Option<Arc<SystemFonts>> {
        if let SystemList::Loading(receiver) = &self.system {
            match receiver.try_recv() {
                Ok(fonts) => self.system = SystemList::Ready(Arc::new(fonts)),
                Err(TryRecvError::Empty) => return None,
                Err(TryRecvError::Disconnected) => self.system = SystemList::Ready(Arc::default()),
            }
        }
        match &self.system {
            SystemList::Ready(fonts) => Some(fonts.clone()),
            SystemList::Loading(_) => None,
            SystemList::Idle => {
                self.scan_system_fonts(false);
                None
            }
        }
    }

    pub fn scan_system_fonts(&mut self, refresh: bool) {
        if matches!(self.system, SystemList::Loading(_)) {
            return;
        }
        let (sender, receiver) = bounded(1);
        spawn_blocking(move || {
            let database = system_database(refresh);
            let _ = sender.send(SystemFonts::from_database(&database));
        });
        self.system = SystemList::Loading(receiver);
        if refresh {
            self.loaded.retain(|choice, _| !choice.needs_loading());
            self.stale = true;
        }
    }

    pub fn pick_font_file(&mut self, slot: FontSlot, start: Option<PathBuf>) {
        let (sender, receiver) = bounded(1);
        std::thread::spawn(move || {
            let mut dialog = rfd::FileDialog::new().set_title("Choose a font file").add_filter("Fonts", &FONT_EXTENSIONS);
            if let Some(start) = start.filter(|start| start.is_dir()) {
                dialog = dialog.set_directory(start);
            }
            let _ = sender.send(dialog.pick_file());
        });
        self.pick = Some((slot, receiver));
    }

    pub fn is_picking(&self) -> bool {
        self.pick.is_some()
    }

    pub fn poll_pick(&mut self, settings: &mut AppearanceSettings) {
        let Some((slot, receiver)) = &self.pick else {
            return;
        };
        let slot = *slot;
        match receiver.try_recv() {
            Ok(Some(path)) => {
                let choice = FontChoice::File(path);
                self.loaded.remove(&choice);
                self.stale = true;
                settings.font_mut(slot).font = choice;
                self.pick = None;
            }
            Ok(None) | Err(TryRecvError::Disconnected) => self.pick = None,
            Err(TryRecvError::Empty) => {}
        }
    }
}

fn describe(choice: &FontChoice) -> String {
    match choice {
        FontChoice::File(path) => path.display().to_string(),
        other => format!("\"{}\"", other.label(FontSlot::Interface)),
    }
}

fn spawn_loader(choices: Vec<FontChoice>) -> Receiver<Loaded> {
    let (sender, receiver) = bounded(1);
    spawn_blocking(move || {
        let results: Loaded = choices.into_iter().map(|choice| {
            let result = load_font(&choice);
            (choice, result)
        }).collect();
        let _ = sender.send(results);
    });
    receiver
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::StudioSettings;
    use egui::epaint::text::{Fonts, LayoutJob, TextOptions};

    fn strings(list: &[String]) -> Vec<&str> {
        list.iter().map(String::as_str).collect()
    }

    fn noto() -> LoadedFont {
        load_font(&FontChoice::NotoSans).expect("bundled font").expect("bundled font bytes")
    }

    #[test]
    fn colors_round_trip_as_hex() {
        for rgb in [Rgb::new(0, 92, 128), Rgb::gray(255), Rgb::gray(0), Rgb::new(18, 52, 86)] {
            assert_eq!(Rgb::parse(&rgb.hex()), Some(rgb));
            assert_eq!(Rgb::from_color(rgb.color()), rgb);
        }
        assert_eq!(Rgb::parse("  #1B1b1B "), Some(Rgb::gray(27)));
        assert_eq!(Rgb::parse("1b1b1b"), Some(Rgb::gray(27)));
        for bad in ["", "#12345", "#1234567", "#gg0000", "#ééé"] {
            assert_eq!(Rgb::parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn settings_round_trip() {
        let mut settings = StudioSettings::default();
        settings.appearance.choose(ThemePreset::Custom);
        if let Some(custom) = settings.appearance.custom.as_mut() {
            custom.accent = Rgb::new(200, 30, 140);
            custom.background = Rgb::new(240, 236, 228);
        }
        settings.appearance.interface_font = FontSetting { font: FontChoice::System(String::from("Inter")), size: 1.1 };
        settings.appearance.code_font = FontSetting { font: FontChoice::File(PathBuf::from("fonts/Mono.ttf")), size: 0.9 };
        settings.ui_scale = 1.25;
        let bytes = serde_json::to_vec_pretty(&settings).expect("serialize");
        let text = String::from_utf8(bytes.clone()).expect("utf8");
        assert!(text.contains("\"accent\": \"#c81e8c\""), "{text}");
        assert!(text.contains("\"system\": \"Inter\""), "{text}");
        assert!(!text.contains("dark_mode"), "{text}");
        assert_eq!(StudioSettings::from_json(&bytes), Some(settings));
    }

    #[test]
    fn old_settings_files_still_load() {
        let old = br#"{"recent":[{"path":"/tmp/game","name":"Game","opened":5}],"ui_scale":1.5,"dark_mode":true,"engine_path":"","check_updates":false}"#;
        let settings = StudioSettings::from_json(old).expect("old file loads");
        assert_eq!(settings.appearance, AppearanceSettings::default());
        assert_eq!(settings.ui_scale, 1.5);
        assert!(!settings.check_updates);
        assert_eq!(settings.recent.len(), 1);
        let light = br#"{"ui_scale":1.0,"dark_mode":false}"#;
        assert_eq!(StudioSettings::from_json(light).expect("light file loads").appearance.theme, ThemePreset::Light);
        let explicit = br#"{"dark_mode":false,"appearance":{"theme":"Midnight"}}"#;
        assert_eq!(StudioSettings::from_json(explicit).expect("loads").appearance.theme, ThemePreset::Midnight);
    }

    #[test]
    fn broken_appearance_keeps_the_rest_of_the_settings() {
        let broken = br#"{"recent":[{"path":"/tmp/game","name":"Game","opened":5}],"ui_scale":1.25,"appearance":{"theme":"Neon","custom":{"accent":"pink"}}}"#;
        let settings = StudioSettings::from_json(broken).expect("loads without appearance");
        assert_eq!(settings.recent.len(), 1);
        assert_eq!(settings.ui_scale, 1.25);
        assert_eq!(settings.appearance, AppearanceSettings::default());
        let partial = br##"{"appearance":{"custom":{"accent":"#ff0000"},"theme":"Custom"}}"##;
        let settings = StudioSettings::from_json(partial).expect("partial custom colours load");
        let colors = settings.appearance.colors();
        assert_eq!(colors.accent, Rgb::new(255, 0, 0));
        assert_eq!(colors.background, ThemeColors::DARK.background);
    }

    #[test]
    fn built_in_themes_keep_egui_visuals() {
        let mut appearance = AppearanceSettings::default();
        assert_eq!(visuals(&appearance), Visuals::dark());
        appearance.theme = ThemePreset::Light;
        assert_eq!(visuals(&appearance), Visuals::light());
        assert_eq!(Palette::for_colors(&ThemeColors::DARK), Palette::DARK);
        assert_eq!(hex(Palette::DARK.saved), "#7bd88f");
    }

    #[test]
    fn custom_colors_map_to_visuals() {
        let colors = ThemeColors {
            background: Rgb::new(30, 20, 40),
            text_field: Rgb::new(5, 4, 9),
            text: Rgb::new(220, 210, 200),
            weak_text: Rgb::new(120, 110, 100),
            accent: Rgb::new(150, 40, 90),
            hyperlink: Rgb::new(80, 200, 250),
            warning: Rgb::new(250, 200, 0),
            error: Rgb::new(250, 40, 40),
            widget: Rgb::new(60, 50, 70),
            widget_hover: Rgb::new(80, 70, 90),
        };
        let appearance = AppearanceSettings { theme: ThemePreset::Custom, custom: Some(colors), ..AppearanceSettings::default() };
        let visuals = visuals(&appearance);
        assert!(visuals.dark_mode);
        assert_eq!(visuals.panel_fill, colors.background.color());
        assert_eq!(visuals.window_fill, colors.background.color());
        assert_eq!(visuals.widgets.noninteractive.bg_fill, colors.background.color());
        assert_eq!(visuals.extreme_bg_color, colors.text_field.color());
        assert_eq!(visuals.text_edit_bg_color(), colors.text_field.color());
        assert_eq!(visuals.text_color(), colors.text.color());
        assert_eq!(visuals.weak_text_color(), colors.weak_text.color());
        assert_eq!(visuals.selection.bg_fill, colors.accent.color());
        assert_eq!(visuals.hyperlink_color, colors.hyperlink.color());
        assert_eq!(visuals.warn_fg_color, colors.warning.color());
        assert_eq!(visuals.error_fg_color, colors.error.color());
        assert_eq!(visuals.widgets.inactive.bg_fill, colors.widget.color());
        assert_eq!(visuals.widgets.inactive.weak_bg_fill, colors.widget.color());
        assert_eq!(visuals.widgets.hovered.bg_fill, colors.widget_hover.color());
        assert_eq!(visuals.widgets.hovered.weak_bg_fill, colors.widget_hover.color());
        assert!(contrast(visuals.selection.stroke.color, visuals.selection.bg_fill) > 3.0);
        let palette = Palette::for_colors(&colors);
        assert_eq!(palette.warning, colors.warning.color());
        assert_eq!(palette.error, colors.error.color());
        let light = ThemeColors { background: Rgb::gray(240), text: Rgb::gray(30), ..colors };
        let light_visuals = themed(&light);
        assert!(!light_visuals.dark_mode);
        assert_eq!(light_visuals.panel_fill, Rgb::gray(240).color());
        assert_eq!(Palette::for_colors(&light).success, Palette::LIGHT.success);
    }

    #[test]
    fn every_theme_keeps_text_readable() {
        for preset in ThemePreset::BUILT_IN {
            let appearance = AppearanceSettings { theme: preset, ..AppearanceSettings::default() };
            let visuals = visuals(&appearance);
            let colors = ThemeColors::of(preset);
            let palette = Palette::for_colors(&colors);
            let background = visuals.panel_fill;
            assert_eq!(visuals.dark_mode, colors.is_dark(), "{preset:?}");
            assert!(contrast(visuals.text_color(), background) >= 4.0, "{preset:?} text");
            assert!(contrast(visuals.weak_text_color(), background) >= 2.0, "{preset:?} weak text");
            for (name, color) in [("warning", palette.warning), ("error", palette.error), ("success", palette.success), ("saved", palette.saved), ("client", palette.client), ("server", palette.server), ("string", palette.string)] {
                assert!(contrast(color, background) >= 3.0, "{preset:?} {name}: {}", contrast(color, background));
            }
            assert!(contrast(palette.on_accent, visuals.selection.bg_fill) >= 3.0, "{preset:?} on accent");
        }
        let high = visuals(&AppearanceSettings { theme: ThemePreset::HighContrast, ..AppearanceSettings::default() });
        assert!(high.widgets.inactive.bg_stroke.width > 0.0);
        assert!(contrast(high.text_color(), high.panel_fill) >= 15.0);
    }

    #[test]
    fn choosing_custom_starts_from_the_current_theme() {
        let mut appearance = AppearanceSettings { theme: ThemePreset::Midnight, ..AppearanceSettings::default() };
        appearance.choose(ThemePreset::Custom);
        assert_eq!(appearance.custom, Some(ThemeColors::MIDNIGHT));
        appearance.choose(ThemePreset::Light);
        appearance.choose(ThemePreset::Custom);
        assert_eq!(appearance.colors(), ThemeColors::MIDNIGHT, "edited custom colours are kept");
        appearance.reset_colors();
        assert_eq!(appearance, AppearanceSettings { interface_font: appearance.interface_font.clone(), code_font: appearance.code_font.clone(), ..AppearanceSettings::default() });
    }

    #[test]
    fn default_fonts_are_untouched() {
        let setting = FontSetting::default();
        assert_eq!(font_definitions([&setting, &setting], [None, None]), FontDefinitions::default());
    }

    #[test]
    fn chosen_fonts_come_first_with_bundled_fallbacks() {
        let defaults = FontDefinitions::default();
        let interface = FontSetting { font: FontChoice::NotoSans, size: 1.2 };
        let code = FontSetting { font: FontChoice::System(String::from("Mono")), size: 1.0 };
        let font = noto();
        let definitions = font_definitions([&interface, &code], [Some(&font), Some(&font)]);
        let proportional = &definitions.families[&FontFamily::Proportional];
        let monospace = &definitions.families[&FontFamily::Monospace];
        assert_eq!(proportional[0], INTERFACE_FONT);
        assert_eq!(&proportional[1..], &defaults.families[&FontFamily::Proportional][..]);
        assert_eq!(monospace[0], CODE_FONT);
        assert_eq!(&monospace[1..], &defaults.families[&FontFamily::Monospace][..]);
        assert_eq!(strings(monospace), vec![CODE_FONT, "Hack", "Ubuntu-Light", "NotoEmoji-Regular", "emoji-icon-font"]);
        assert_eq!(definitions.font_data[INTERFACE_FONT].tweak.scale, 1.2);
        assert_eq!(definitions.font_data[CODE_FONT].tweak.scale, 1.0);
        for name in defaults.font_data.keys() {
            assert_eq!(definitions.font_data[name], defaults.font_data[name], "{name} keeps its data and tweak");
        }
    }

    #[test]
    fn resized_default_fonts_keep_their_face() {
        let interface = FontSetting { font: FontChoice::Default, size: 1.15 };
        let code = FontSetting::default();
        let definitions = font_definitions([&interface, &code], [None, None]);
        let defaults = FontDefinitions::default();
        assert_eq!(definitions.families[&FontFamily::Proportional][0], INTERFACE_FONT);
        assert_eq!(definitions.families[&FontFamily::Monospace], defaults.families[&FontFamily::Monospace]);
        assert_eq!(definitions.font_data[INTERFACE_FONT].font, defaults.font_data[DEFAULT_INTERFACE_FONT].font);
        assert_eq!(definitions.font_data[INTERFACE_FONT].tweak.scale, 1.15);
        let huge = FontSetting { font: FontChoice::Default, size: 9.0 };
        assert_eq!(font_definitions([&huge, &code], [None, None]).font_data[INTERFACE_FONT].tweak.scale, MAX_FONT_SIZE);
    }

    #[test]
    fn fonts_with_a_custom_face_lay_out_and_fall_back() {
        let font = noto();
        let interface = FontSetting { font: FontChoice::NotoSans, size: 1.0 };
        let code = FontSetting { font: FontChoice::NotoSans, size: 1.1 };
        let definitions = font_definitions([&interface, &code], [Some(&font), Some(&font)]);
        let mut fonts = Fonts::new(TextOptions::default(), definitions);
        let mut view = fonts.with_pixels_per_point(1.0);
        let galley = view.layout_job(LayoutJob::simple_singleline(String::from("Explorer ✓ 🗑 → ∑"), egui::FontId::proportional(13.0), Color32::WHITE));
        assert!(galley.rect.width() > 50.0);
        let mono = view.layout_job(LayoutJob::simple_singleline(String::from("local x = 1"), egui::FontId::monospace(12.0), Color32::WHITE));
        assert!(mono.rect.width() > 40.0);
    }

    #[test]
    fn broken_font_files_are_refused() {
        assert!(validate_font(b"not a font at all", 0).is_err());
        assert!(validate_font(&[0; 4096], 0).is_err());
        assert!(validate_font(shade_core::gui::text::NOTO_SANS_REGULAR, 0).is_ok());
        assert!(validate_font(shade_core::gui::text::NOTO_SANS_REGULAR, 3).is_err());
        let folder = std::env::temp_dir().join(format!("shade-appearance-{}", std::process::id()));
        std::fs::create_dir_all(&folder).expect("temp folder");
        let broken = folder.join("Broken.ttf");
        std::fs::write(&broken, b"\x00\x01\x00\x00garbage").expect("write");
        assert!(load_font(&FontChoice::File(broken)).is_err());
        let good = folder.join("Good.ttf");
        std::fs::write(&good, shade_core::gui::text::NOTO_SANS_REGULAR).expect("write");
        assert!(load_font(&FontChoice::File(good)).expect("loads").is_some());
        assert!(load_font(&FontChoice::File(folder.join("Missing.ttf"))).is_err());
        let _ = std::fs::remove_dir_all(folder);
    }
}
