use std::collections::HashMap;
use std::fmt;
use std::hash::{Hash, Hasher};
use std::sync::{Arc, LazyLock};

use parking_lot::RwLock;

mod connection;
mod lighting;
pub use connection::*;
pub use lighting::*;

#[derive(Debug)]
pub struct EnumDescriptor {
    pub name: &'static str,
    pub items: &'static [EnumItemDescriptor],
}

#[derive(Debug)]
pub struct EnumItemDescriptor {
    pub name: &'static str,
    pub value: u32,
}

#[derive(Clone, Copy)]
pub struct EnumItem {
    enum_type: &'static EnumDescriptor,
    index: usize,
}

impl EnumDescriptor {
    pub fn item(&'static self, index: usize) -> Option<EnumItem> {
        (index < self.items.len()).then_some(EnumItem { enum_type: self, index })
    }

    pub fn item_by_name(&'static self, name: &str) -> Option<EnumItem> {
        match self.items.iter().position(|item| item.name == name) {
            Some(index) => self.item(index),
            None => item_aliases(self).find(|(alias, _)| *alias == name).and_then(|(_, target)| self.items.iter().position(|item| item.name == target)).and_then(|index| self.item(index)),
        }
    }

    pub fn item_by_value(&'static self, value: u32) -> Option<EnumItem> {
        let index = self.items.iter().position(|item| item.value == value)?;
        self.item(index)
    }

    pub fn all_items(&'static self) -> impl Iterator<Item = EnumItem> {
        (0..self.items.len()).map(move |index| EnumItem { enum_type: self, index })
    }
}

impl EnumItem {
    pub fn enum_type(&self) -> &'static EnumDescriptor {
        self.enum_type
    }

    pub fn name(&self) -> &'static str {
        self.enum_type.items[self.index].name
    }

    pub fn value(&self) -> u32 {
        self.enum_type.items[self.index].value
    }

    pub fn descriptor(&self) -> &'static EnumItemDescriptor {
        &self.enum_type.items[self.index]
    }

    pub fn full_name(&self) -> String {
        format!("Enum.{}.{}", self.enum_type.name, self.name())
    }
}

impl PartialEq for EnumItem {
    fn eq(&self, other: &Self) -> bool {
        if std::ptr::eq(self.enum_type, other.enum_type) {
            return self.index == other.index;
        }
        self.enum_type.name == other.enum_type.name && self.name() == other.name()
    }
}

impl Eq for EnumItem {}

impl Hash for EnumItem {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.enum_type.name.hash(state);
        self.name().hash(state);
    }
}

impl fmt::Debug for EnumItem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.full_name())
    }
}

impl fmt::Display for EnumItem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.full_name())
    }
}

pub trait ShadeEnum: Copy + Sized + 'static {
    fn descriptor() -> &'static EnumDescriptor;
    fn value(self) -> u32;
    fn from_value(value: u32) -> Option<Self>;

    fn to_item(self) -> EnumItem {
        Self::descriptor()
            .item_by_value(self.value())
            .expect("enum descriptor is generated from the enum variants")
    }

    fn from_item(item: EnumItem) -> Option<Self> {
        if std::ptr::eq(item.enum_type(), Self::descriptor()) {
            Self::from_value(item.value())
        } else {
            None
        }
    }
}

#[macro_export]
macro_rules! shade_enum {
    ($vis:vis enum $name:ident : $descriptor:ident { $($variant:ident = $value:literal),+ $(,)? }) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        $vis enum $name {
            $($variant),+
        }

        $vis static $descriptor: $crate::enums::EnumDescriptor = $crate::enums::EnumDescriptor {
            name: stringify!($name),
            items: &[$($crate::enums::EnumItemDescriptor { name: stringify!($variant), value: $value }),+],
        };

        impl $crate::enums::ShadeEnum for $name {
            fn descriptor() -> &'static $crate::enums::EnumDescriptor {
                &$descriptor
            }

            fn value(self) -> u32 {
                match self {
                    $(Self::$variant => $value),+
                }
            }

            fn from_value(value: u32) -> Option<Self> {
                match value {
                    $($value => Some(Self::$variant),)+
                    _ => None,
                }
            }
        }
    };
}

shade_enum! {
    pub enum CameraType: CAMERA_TYPE {
        Freecam = 0,
        Scriptable = 1,
    }
}

impl Default for CameraType {
    fn default() -> Self {
        Self::Freecam
    }
}

shade_enum! {
    pub enum LightingTechnology: LIGHTING_TECHNOLOGY {
        Soft = 0,
        Realistic = 1,
    }
}

shade_enum! {
    pub enum StreamMode: STREAM_MODE {
        Bidirectional = 0,
        ClientToServer = 1,
        ServerToClient = 2,
    }
}

shade_enum! {
    pub enum PartShape: PART_SHAPE {
        Block = 0,
        Ball = 1,
        Cylinder = 2,
        Wedge = 3,
    }
}

impl Default for PartShape {
    fn default() -> Self {
        Self::Block
    }
}

shade_enum! {
    pub enum VoxelShape: VOXEL_SHAPE {
        Block = 0,
        Ball = 1,
        Cylinder = 2,
        Wedge = 3,
        Terrain = 4,
    }
}

impl Default for VoxelShape {
    fn default() -> Self {
        Self::Block
    }
}

shade_enum! {
    pub enum TerrainMode: TERRAIN_MODE {
        Region = 0,
        Streaming = 1,
    }
}

impl Default for TerrainMode {
    fn default() -> Self {
        Self::Region
    }
}

shade_enum! {
    pub enum BladeStyle: BLADE_STYLE {
        Blade = 0,
        Flat = 1,
        Cross = 2,
    }
}

impl Default for BladeStyle {
    fn default() -> Self {
        Self::Blade
    }
}

shade_enum! {
    pub enum ImageCombineType: IMAGE_COMBINE_TYPE {
        BlendSourceOver = 0,
        Overwrite = 1,
        Add = 2,
        Multiply = 3,
    }
}

impl Default for ImageCombineType {
    fn default() -> Self {
        Self::BlendSourceOver
    }
}

shade_enum! {
    pub enum NormalId: NORMAL_ID {
        Right = 0,
        Top = 1,
        Back = 2,
        Left = 3,
        Bottom = 4,
        Front = 5,
    }
}

impl Default for NormalId {
    fn default() -> Self {
        Self::Front
    }
}

impl NormalId {
    pub fn local_direction(self) -> crate::datatypes::Vector3 {
        use crate::datatypes::Vector3;
        match self {
            Self::Right => Vector3::new(1.0, 0.0, 0.0),
            Self::Top => Vector3::new(0.0, 1.0, 0.0),
            Self::Back => Vector3::new(0.0, 0.0, 1.0),
            Self::Left => Vector3::new(-1.0, 0.0, 0.0),
            Self::Bottom => Vector3::new(0.0, -1.0, 0.0),
            Self::Front => Vector3::new(0.0, 0.0, -1.0),
        }
    }
}

shade_enum! {
    pub enum KeyCode: KEY_CODE {
        Unknown = 0,
        Backspace = 8,
        Tab = 9,
        Return = 13,
        Pause = 19,
        Escape = 27,
        Space = 32,
        Quote = 39,
        Comma = 44,
        Minus = 45,
        Period = 46,
        Slash = 47,
        Zero = 48,
        One = 49,
        Two = 50,
        Three = 51,
        Four = 52,
        Five = 53,
        Six = 54,
        Seven = 55,
        Eight = 56,
        Nine = 57,
        Semicolon = 59,
        Equals = 61,
        LeftBracket = 91,
        BackSlash = 92,
        RightBracket = 93,
        Backquote = 96,
        A = 97,
        B = 98,
        C = 99,
        D = 100,
        E = 101,
        F = 102,
        G = 103,
        H = 104,
        I = 105,
        J = 106,
        K = 107,
        L = 108,
        M = 109,
        N = 110,
        O = 111,
        P = 112,
        Q = 113,
        R = 114,
        S = 115,
        T = 116,
        U = 117,
        V = 118,
        W = 119,
        X = 120,
        Y = 121,
        Z = 122,
        Delete = 127,
        KeypadZero = 256,
        KeypadOne = 257,
        KeypadTwo = 258,
        KeypadThree = 259,
        KeypadFour = 260,
        KeypadFive = 261,
        KeypadSix = 262,
        KeypadSeven = 263,
        KeypadEight = 264,
        KeypadNine = 265,
        KeypadPeriod = 266,
        KeypadDivide = 267,
        KeypadMultiply = 268,
        KeypadMinus = 269,
        KeypadPlus = 270,
        KeypadEnter = 271,
        Up = 273,
        Down = 274,
        Right = 275,
        Left = 276,
        Insert = 277,
        Home = 278,
        End = 279,
        PageUp = 280,
        PageDown = 281,
        F1 = 282,
        F2 = 283,
        F3 = 284,
        F4 = 285,
        F5 = 286,
        F6 = 287,
        F7 = 288,
        F8 = 289,
        F9 = 290,
        F10 = 291,
        F11 = 292,
        F12 = 293,
        NumLock = 300,
        CapsLock = 301,
        ScrollLock = 302,
        RightShift = 303,
        LeftShift = 304,
        RightControl = 305,
        LeftControl = 306,
        RightAlt = 307,
        LeftAlt = 308,
        RightMeta = 309,
        LeftMeta = 310,
        Print = 316,
        Menu = 319,
        ButtonX = 1000,
        ButtonY = 1001,
        ButtonA = 1002,
        ButtonB = 1003,
        ButtonR1 = 1004,
        ButtonL1 = 1005,
        ButtonR2 = 1006,
        ButtonL2 = 1007,
        ButtonR3 = 1008,
        ButtonL3 = 1009,
        ButtonStart = 1010,
        ButtonSelect = 1011,
        DPadLeft = 1012,
        DPadRight = 1013,
        DPadUp = 1014,
        DPadDown = 1015,
        Thumbstick1 = 1016,
        Thumbstick2 = 1017,
    }
}

shade_enum! {
    pub enum UserInputType: USER_INPUT_TYPE {
        MouseButton1 = 0,
        MouseButton2 = 1,
        MouseButton3 = 2,
        MouseWheel = 3,
        MouseMovement = 4,
        Touch = 7,
        Keyboard = 8,
        Focus = 9,
        Gamepad1 = 12,
        Gamepad2 = 13,
        Gamepad3 = 14,
        Gamepad4 = 15,
        Gamepad5 = 16,
        Gamepad6 = 17,
        Gamepad7 = 18,
        Gamepad8 = 19,
        TextInput = 20,
        None = 22,
    }
}

impl UserInputType {
    pub fn gamepad(index: u8) -> Option<Self> {
        Self::from_value(11 + index as u32).filter(|kind| kind.gamepad_index().is_some())
    }

    pub fn gamepad_index(self) -> Option<u8> {
        let value = self.value();
        (12..=19).contains(&value).then(|| (value - 11) as u8)
    }
}

shade_enum! {
    pub enum UserInputState: USER_INPUT_STATE {
        Begin = 0,
        Change = 1,
        End = 2,
        Cancel = 3,
        None = 4,
    }
}

shade_enum! {
    pub enum MouseBehavior: MOUSE_BEHAVIOR {
        Default = 0,
        LockCenter = 1,
        LockCurrentPosition = 2,
    }
}

impl Default for MouseBehavior {
    fn default() -> Self {
        Self::Default
    }
}

shade_enum! {
    pub enum CursorType: CURSOR_TYPE {
        Default = 0,
        Arrow = 1,
        Pointer = 2,
        Text = 3,
        VerticalText = 4,
        Crosshair = 5,
        Move = 6,
        Grab = 7,
        Grabbing = 8,
        Wait = 9,
        Progress = 10,
        NotAllowed = 11,
        NoDrop = 12,
        Help = 13,
        ContextMenu = 14,
        Cell = 15,
        Alias = 16,
        Copy = 17,
        AllScroll = 18,
        ZoomIn = 19,
        ZoomOut = 20,
        EResize = 21,
        NResize = 22,
        NeResize = 23,
        NwResize = 24,
        SResize = 25,
        SeResize = 26,
        SwResize = 27,
        WResize = 28,
        EwResize = 29,
        NsResize = 30,
        NeswResize = 31,
        NwseResize = 32,
        ColResize = 33,
        RowResize = 34,
    }
}

impl Default for CursorType {
    fn default() -> Self {
        Self::Default
    }
}

shade_enum! {
    pub enum RaycastFilterType: RAYCAST_FILTER_TYPE {
        Exclude = 0,
        Include = 1,
    }
}

impl Default for RaycastFilterType {
    fn default() -> Self {
        Self::Exclude
    }
}

shade_enum! {
    pub enum HttpContentType: HTTP_CONTENT_TYPE {
        ApplicationJson = 0,
        ApplicationXml = 1,
        ApplicationUrlEncoded = 2,
        TextPlain = 3,
        TextXml = 4,
    }
}

impl HttpContentType {
    pub fn mime(self) -> &'static str {
        match self {
            Self::ApplicationJson => "application/json",
            Self::ApplicationXml => "application/xml",
            Self::ApplicationUrlEncoded => "application/x-www-form-urlencoded",
            Self::TextPlain => "text/plain",
            Self::TextXml => "text/xml",
        }
    }
}

pub static ITEM_ALIASES: [(&EnumDescriptor, &str, &str); 2] = [(&RAYCAST_FILTER_TYPE, "Blacklist", "Exclude"), (&RAYCAST_FILTER_TYPE, "Whitelist", "Include")];

pub fn item_aliases(descriptor: &'static EnumDescriptor) -> impl Iterator<Item = (&'static str, &'static str)> {
    ITEM_ALIASES.iter().filter(move |(owner, _, _)| std::ptr::eq(*owner, descriptor)).map(|(_, alias, target)| (*alias, *target))
}

shade_enum! {
    pub enum HighlightDepthMode: HIGHLIGHT_DEPTH_MODE {
        AlwaysOnTop = 0,
        Occluded = 1,
    }
}

impl Default for HighlightDepthMode {
    fn default() -> Self {
        Self::AlwaysOnTop
    }
}

shade_enum! {
    pub enum TextureMapping: TEXTURE_MAPPING {
        Tiled = 0,
        Mesh = 1,
        Triplanar = 2,
    }
}

impl Default for TextureMapping {
    fn default() -> Self {
        Self::Tiled
    }
}

shade_enum! {
    pub enum TextureMode: TEXTURE_MODE {
        Stretch = 0,
        Wrap = 1,
        Static = 2,
    }
}

impl Default for TextureMode {
    fn default() -> Self {
        Self::Stretch
    }
}

shade_enum! {
    pub enum MaterialColorMode: MATERIAL_COLOR_MODE {
        Multiply = 0,
        Replace = 1,
    }
}

impl Default for MaterialColorMode {
    fn default() -> Self {
        Self::Multiply
    }
}

shade_enum! {
    pub enum MaterialPattern: MATERIAL_PATTERN {
        Regular = 0,
        Organic = 1,
    }
}

impl Default for MaterialPattern {
    fn default() -> Self {
        Self::Regular
    }
}

shade_enum! {
    pub enum SoundDampeningMode: SOUND_DAMPENING_MODE {
        None = 0,
        Room = 1,
        Bathroom = 2,
        Hallway = 3,
        StoneCorridor = 4,
        Cave = 5,
        Tunnel = 6,
        SewerPipe = 7,
        Hangar = 8,
        Arena = 9,
        ConcertHall = 10,
        Cathedral = 11,
        Forest = 12,
        Canyon = 13,
        City = 14,
        Underwater = 15,
        Muffled = 16,
        Radio = 17,
        Telephone = 18,
        Megaphone = 19,
    }
}

impl Default for SoundDampeningMode {
    fn default() -> Self {
        Self::None
    }
}

shade_enum! {
    pub enum EasingStyle: EASING_STYLE {
        Linear = 0,
        Sine = 1,
        Quad = 2,
        Cubic = 3,
        Quart = 4,
        Quint = 5,
        Exponential = 6,
        Circular = 7,
        Back = 8,
        Elastic = 9,
        Bounce = 10,
    }
}

impl Default for EasingStyle {
    fn default() -> Self {
        Self::Quad
    }
}

shade_enum! {
    pub enum EasingDirection: EASING_DIRECTION {
        In = 0,
        Out = 1,
        InOut = 2,
    }
}

impl Default for EasingDirection {
    fn default() -> Self {
        Self::Out
    }
}

shade_enum! {
    pub enum AntiAliasingMode: ANTI_ALIASING_MODE {
        Automatic = 0,
        None = 1,
        FXAA = 2,
        MSAA = 3,
        TAA = 4,
    }
}

impl Default for AntiAliasingMode {
    fn default() -> Self {
        Self::Automatic
    }
}

shade_enum! {
    pub enum GraphicsQuality: GRAPHICS_QUALITY {
        Automatic = 0,
        Low = 1,
        Medium = 2,
        High = 3,
        Ultra = 4,
    }
}

impl Default for GraphicsQuality {
    fn default() -> Self {
        Self::Automatic
    }
}

shade_enum! {
    pub enum WindowMode: WINDOW_MODE {
        Windowed = 0,
        BorderlessWindow = 1,
        BorderlessFullscreen = 2,
        Fullscreen = 3,
    }
}

impl Default for WindowMode {
    fn default() -> Self {
        Self::Windowed
    }
}

shade_enum! {
    pub enum UpscaleFilter: UPSCALE_FILTER {
        Linear = 0,
        Nearest = 1,
    }
}

impl Default for UpscaleFilter {
    fn default() -> Self {
        Self::Linear
    }
}

impl Default for LightingTechnology {
    fn default() -> Self {
        Self::Realistic
    }
}

shade_enum! {
    pub enum ZIndexBehavior: Z_INDEX_BEHAVIOR {
        Global = 0,
        Sibling = 1,
    }
}

impl Default for ZIndexBehavior {
    fn default() -> Self {
        Self::Sibling
    }
}

shade_enum! {
    pub enum ApplyStrokeMode: APPLY_STROKE_MODE {
        Contextual = 0,
        Border = 1,
    }
}

impl Default for ApplyStrokeMode {
    fn default() -> Self {
        Self::Contextual
    }
}

shade_enum! {
    pub enum LineJoinMode: LINE_JOIN_MODE {
        Round = 0,
        Bevel = 1,
        Miter = 2,
    }
}

impl Default for LineJoinMode {
    fn default() -> Self {
        Self::Round
    }
}

shade_enum! {
    pub enum StrokeSizingMode: STROKE_SIZING_MODE {
        FixedSize = 0,
        ScaledSize = 1,
    }
}

impl Default for StrokeSizingMode {
    fn default() -> Self {
        Self::FixedSize
    }
}

shade_enum! {
    pub enum BorderStrokePosition: BORDER_STROKE_POSITION {
        Outer = 0,
        Center = 1,
        Inner = 2,
    }
}

impl Default for BorderStrokePosition {
    fn default() -> Self {
        Self::Outer
    }
}

shade_enum! {
    pub enum BorderMode: BORDER_MODE {
        Outline = 0,
        Middle = 1,
        Inset = 2,
    }
}

impl Default for BorderMode {
    fn default() -> Self {
        Self::Outline
    }
}

shade_enum! {
    pub enum FillDirection: FILL_DIRECTION {
        Horizontal = 0,
        Vertical = 1,
    }
}

impl Default for FillDirection {
    fn default() -> Self {
        Self::Vertical
    }
}

shade_enum! {
    pub enum HorizontalAlignment: HORIZONTAL_ALIGNMENT {
        Center = 0,
        Left = 1,
        Right = 2,
    }
}

impl Default for HorizontalAlignment {
    fn default() -> Self {
        Self::Left
    }
}

shade_enum! {
    pub enum VerticalAlignment: VERTICAL_ALIGNMENT {
        Center = 0,
        Top = 1,
        Bottom = 2,
    }
}

impl Default for VerticalAlignment {
    fn default() -> Self {
        Self::Top
    }
}

shade_enum! {
    pub enum SortOrder: SORT_ORDER {
        Name = 0,
        Custom = 1,
        LayoutOrder = 2,
    }
}

impl Default for SortOrder {
    fn default() -> Self {
        Self::LayoutOrder
    }
}

shade_enum! {
    pub enum UIFlexAlignment: UI_FLEX_ALIGNMENT {
        None = 0,
        Fill = 1,
        SpaceAround = 2,
        SpaceBetween = 3,
        SpaceEvenly = 4,
    }
}

impl Default for UIFlexAlignment {
    fn default() -> Self {
        Self::None
    }
}

shade_enum! {
    pub enum ItemLineAlignment: ITEM_LINE_ALIGNMENT {
        Automatic = 0,
        Start = 1,
        Center = 2,
        End = 3,
        Stretch = 4,
    }
}

impl Default for ItemLineAlignment {
    fn default() -> Self {
        Self::Automatic
    }
}

shade_enum! {
    pub enum StartCorner: START_CORNER {
        TopLeft = 0,
        TopRight = 1,
        BottomLeft = 2,
        BottomRight = 3,
    }
}

impl Default for StartCorner {
    fn default() -> Self {
        Self::TopLeft
    }
}

shade_enum! {
    pub enum TextXAlignment: TEXT_X_ALIGNMENT {
        Left = 0,
        Right = 1,
        Center = 2,
    }
}

impl Default for TextXAlignment {
    fn default() -> Self {
        Self::Center
    }
}

shade_enum! {
    pub enum TextYAlignment: TEXT_Y_ALIGNMENT {
        Top = 0,
        Center = 1,
        Bottom = 2,
    }
}

impl Default for TextYAlignment {
    fn default() -> Self {
        Self::Center
    }
}

shade_enum! {
    pub enum TextTruncate: TEXT_TRUNCATE {
        None = 0,
        AtEnd = 1,
        SplitWord = 2,
    }
}

impl Default for TextTruncate {
    fn default() -> Self {
        Self::None
    }
}

shade_enum! {
    pub enum FontWeight: FONT_WEIGHT {
        Thin = 100,
        ExtraLight = 200,
        Light = 300,
        Regular = 400,
        Medium = 500,
        SemiBold = 600,
        Bold = 700,
        ExtraBold = 800,
        Heavy = 900,
    }
}

impl Default for FontWeight {
    fn default() -> Self {
        Self::Regular
    }
}

shade_enum! {
    pub enum FontStyle: FONT_STYLE {
        Normal = 0,
        Italic = 1,
    }
}

impl Default for FontStyle {
    fn default() -> Self {
        Self::Normal
    }
}

shade_enum! {
    pub enum ScaleType: SCALE_TYPE {
        Stretch = 0,
        Slice = 1,
        Tile = 2,
        Fit = 3,
        Crop = 4,
    }
}

impl Default for ScaleType {
    fn default() -> Self {
        Self::Stretch
    }
}

shade_enum! {
    pub enum ResamplerMode: RESAMPLER_MODE {
        Default = 0,
        Pixelated = 1,
    }
}

impl Default for ResamplerMode {
    fn default() -> Self {
        Self::Default
    }
}

shade_enum! {
    pub enum ScrollingDirection: SCROLLING_DIRECTION {
        X = 1,
        Y = 2,
        XY = 4,
    }
}

impl Default for ScrollingDirection {
    fn default() -> Self {
        Self::XY
    }
}

shade_enum! {
    pub enum ScrollBarInset: SCROLL_BAR_INSET {
        None = 0,
        ScrollBar = 1,
        Always = 2,
    }
}

impl Default for ScrollBarInset {
    fn default() -> Self {
        Self::None
    }
}

shade_enum! {
    pub enum VerticalScrollBarPosition: VERTICAL_SCROLL_BAR_POSITION {
        Right = 0,
        Left = 1,
    }
}

impl Default for VerticalScrollBarPosition {
    fn default() -> Self {
        Self::Right
    }
}

shade_enum! {
    pub enum AutomaticSize: AUTOMATIC_SIZE {
        None = 0,
        X = 1,
        Y = 2,
        XY = 3,
    }
}

impl Default for AutomaticSize {
    fn default() -> Self {
        Self::None
    }
}

shade_enum! {
    pub enum SizeConstraint: SIZE_CONSTRAINT {
        RelativeXY = 0,
        RelativeXX = 1,
        RelativeYY = 2,
    }
}

impl Default for SizeConstraint {
    fn default() -> Self {
        Self::RelativeXY
    }
}

shade_enum! {
    pub enum AspectType: ASPECT_TYPE {
        FitWithinMaxSize = 0,
        ScaleWithParentSize = 1,
    }
}

impl Default for AspectType {
    fn default() -> Self {
        Self::FitWithinMaxSize
    }
}

shade_enum! {
    pub enum DominantAxis: DOMINANT_AXIS {
        Width = 0,
        Height = 1,
    }
}

impl Default for DominantAxis {
    fn default() -> Self {
        Self::Width
    }
}

shade_enum! {
    pub enum SurfaceGuiSizingMode: SURFACE_GUI_SIZING_MODE {
        FixedSize = 0,
        PixelsPerStud = 1,
    }
}

impl Default for SurfaceGuiSizingMode {
    fn default() -> Self {
        Self::FixedSize
    }
}

shade_enum! {
    pub enum QualityFalloff: QUALITY_FALLOFF {
        Linear = 0,
        Smooth = 1,
        Exponential = 2,
        Custom = 3,
    }
}

impl Default for QualityFalloff {
    fn default() -> Self {
        Self::Smooth
    }
}

shade_enum! {
    pub enum CloudQuality: CLOUD_QUALITY {
        Low = 0,
        Medium = 1,
        High = 2,
    }
}

impl Default for CloudQuality {
    fn default() -> Self {
        Self::Medium
    }
}

shade_enum! {
    pub enum LayerShape: LAYER_SHAPE {
        Box = 0,
        Sphere = 1,
        Cylinder = 2,
    }
}

impl Default for LayerShape {
    fn default() -> Self {
        Self::Box
    }
}

shade_enum! {
    pub enum Allocation: ALLOCATION {
        Number = 0,
        F64 = 1,
        F32 = 2,
        I8 = 3,
        I16 = 4,
        I32 = 5,
        U8 = 6,
        U16 = 7,
        U32 = 8,
        Boolean = 9,
        Vector2 = 10,
        Vector3 = 11,
        Color3 = 12,
        CFrame = 13,
        UDim = 14,
        UDim2 = 15,
        Rect = 16,
        Ray = 17,
    }
}

pub struct EnumRegistry {
    ordered: Vec<&'static EnumDescriptor>,
    by_name: HashMap<&'static str, &'static EnumDescriptor>,
}

impl EnumRegistry {
    fn new(descriptors: Vec<&'static EnumDescriptor>) -> Self {
        let mut ordered: Vec<&'static EnumDescriptor> = Vec::new();
        for descriptor in descriptors {
            if !ordered.iter().any(|existing| existing.name == descriptor.name) {
                ordered.push(descriptor);
            }
        }
        let by_name = ordered.iter().map(|descriptor| (descriptor.name, *descriptor)).collect();
        Self { ordered, by_name }
    }

    pub fn get(&self, name: &str) -> Option<&'static EnumDescriptor> {
        self.by_name.get(name).copied()
    }

    pub fn all(&self) -> &[&'static EnumDescriptor] {
        &self.ordered
    }
}

struct Registries {
    base: Vec<&'static EnumDescriptor>,
    custom: Vec<&'static EnumDescriptor>,
    current: Arc<EnumRegistry>,
}

static REGISTRY: LazyLock<RwLock<Registries>> = LazyLock::new(|| {
    let base: Vec<&'static EnumDescriptor> = vec![&CAMERA_TYPE, &LIGHTING_TECHNOLOGY, &STREAM_MODE, &PART_SHAPE, &VOXEL_SHAPE, &BLADE_STYLE, &TERRAIN_MODE, &IMAGE_COMBINE_TYPE, &NORMAL_ID, &KEY_CODE, &USER_INPUT_TYPE, &USER_INPUT_STATE, &MOUSE_BEHAVIOR, &HIGHLIGHT_DEPTH_MODE, &TEXTURE_MAPPING, &TEXTURE_MODE, &MATERIAL_COLOR_MODE, &MATERIAL_PATTERN, &SOUND_DAMPENING_MODE, &EASING_STYLE, &EASING_DIRECTION, &ANTI_ALIASING_MODE, &WINDOW_MODE, &UPSCALE_FILTER, &Z_INDEX_BEHAVIOR, &APPLY_STROKE_MODE, &LINE_JOIN_MODE, &STROKE_SIZING_MODE, &BORDER_STROKE_POSITION, &BORDER_MODE, &FILL_DIRECTION, &HORIZONTAL_ALIGNMENT, &VERTICAL_ALIGNMENT, &SORT_ORDER, &UI_FLEX_ALIGNMENT, &ITEM_LINE_ALIGNMENT, &START_CORNER, &TEXT_X_ALIGNMENT, &TEXT_Y_ALIGNMENT, &TEXT_TRUNCATE, &FONT_WEIGHT, &FONT_STYLE, &SCALE_TYPE, &RESAMPLER_MODE, &SCROLLING_DIRECTION, &SCROLL_BAR_INSET, &VERTICAL_SCROLL_BAR_POSITION, &AUTOMATIC_SIZE, &SIZE_CONSTRAINT, &ASPECT_TYPE, &DOMINANT_AXIS, &SURFACE_GUI_SIZING_MODE, &QUALITY_FALLOFF, &LAYER_SHAPE, &ALLOCATION, &CLOUD_QUALITY, &GRAPHICS_QUALITY, &CURSOR_TYPE, &RAYCAST_FILTER_TYPE, &HTTP_CONTENT_TYPE];
    let base: Vec<&'static EnumDescriptor> = base.into_iter().chain(LIGHTING_ENUMS.iter().copied()).chain(CONNECTION_ENUMS.iter().copied()).collect();
    let current = Arc::new(EnumRegistry::new(base.clone()));
    RwLock::new(Registries { base, custom: Vec::new(), current })
});

pub fn registry() -> Arc<EnumRegistry> {
    REGISTRY.read().current.clone()
}

pub fn register_enums(descriptors: &[&'static EnumDescriptor]) {
    if descriptors.is_empty() {
        return;
    }
    let mut registry = REGISTRY.write();
    registry.base.extend_from_slice(descriptors);
    let all: Vec<&'static EnumDescriptor> = registry.base.iter().chain(registry.custom.iter()).copied().collect();
    registry.current = Arc::new(EnumRegistry::new(all));
}

pub fn set_custom_enums(custom: Vec<&'static EnumDescriptor>) {
    let mut registry = REGISTRY.write();
    let all: Vec<&'static EnumDescriptor> = registry.base.iter().chain(custom.iter()).copied().collect();
    registry.current = Arc::new(EnumRegistry::new(all));
    registry.custom = custom;
}

pub fn is_builtin_enum(name: &str) -> bool {
    REGISTRY.read().base.iter().any(|descriptor| descriptor.name == name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_round_trips_items() {
        let camera_type = registry().get("CameraType").unwrap();
        let item = camera_type.item_by_name("Scriptable").unwrap();
        assert_eq!(item.value(), 1);
        assert_eq!(item.full_name(), "Enum.CameraType.Scriptable");
        assert_eq!(CameraType::from_item(item), Some(CameraType::Scriptable));
        assert_eq!(CameraType::Freecam.to_item(), camera_type.item_by_value(0).unwrap());
    }
}
