use super::class::ClassMeta;
use super::classes::{BASE_INSTANCE, read};
use super::props::{
    asset_property, bool_property, color_property, color_sequence_property, enum_property, instance_ref_property, int_property, number_property,
    number_sequence_property, readonly_property, rect_property, state_handle, text_property, tracked_fields, udim_property, udim2_property,
    vector2_property, vector3_property,
};
use super::{ClassDescriptor, Instance, PropertyDescriptor, PropertyKind, Variant, WeakInstance};
use crate::datatypes::{Color3, ColorSequence, NumberSequence, Rect, UDim, UDim2, Vector2, Vector3};
use crate::enums::{
    APPLY_STROKE_MODE, ASPECT_TYPE, AUTOMATIC_SIZE, ApplyStrokeMode, AspectType, AutomaticSize, BORDER_MODE, BORDER_STROKE_POSITION, BorderMode,
    BorderStrokePosition, DOMINANT_AXIS, DominantAxis, FILL_DIRECTION, FONT_STYLE, FONT_WEIGHT, FillDirection, FontStyle, FontWeight,
    HORIZONTAL_ALIGNMENT, HorizontalAlignment, ITEM_LINE_ALIGNMENT, ItemLineAlignment, LINE_JOIN_MODE, LineJoinMode, NORMAL_ID, NormalId,
    RESAMPLER_MODE, ResamplerMode, SCALE_TYPE, SCROLL_BAR_INSET, SCROLLING_DIRECTION, SIZE_CONSTRAINT, SORT_ORDER, START_CORNER,
    STROKE_SIZING_MODE, SURFACE_GUI_SIZING_MODE, ScaleType, ScrollBarInset, ScrollingDirection, SizeConstraint, SortOrder, StartCorner,
    StrokeSizingMode, SurfaceGuiSizingMode, TEXT_TRUNCATE, TEXT_X_ALIGNMENT, TEXT_Y_ALIGNMENT, TextTruncate, TextXAlignment, TextYAlignment,
    UI_FLEX_ALIGNMENT, UIFlexAlignment, VERTICAL_ALIGNMENT, VERTICAL_SCROLL_BAR_POSITION, VerticalAlignment, VerticalScrollBarPosition,
    Z_INDEX_BEHAVIOR, ZIndexBehavior,
};

pub const UNBOUNDED: f32 = 1.0e9;
pub const GUI_CATEGORY: &str = "GUI";
pub const MODIFIER_PARENTS: &[&str] = &["GuiBase2d"];
pub const OBJECT_PARENTS: &[&str] = &["GuiObject"];

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ComputedRect {
    pub position: Vector2,
    pub size: Vector2,
    pub rotation: f32,
}

macro_rules! gui_tracked {
    ($state:ty { $($field:ident => $name:literal),* $(,)? }) => {
        impl $crate::instance::TrackedState for $state {
            fn changed_properties(before: &Self, after: &Self) -> Vec<&'static str> {
                let mut changed = Vec::new();
                $(
                    if before.$field != after.$field {
                        changed.push($name);
                    }
                )*
                if before.computed.position != after.computed.position {
                    changed.push("AbsolutePosition");
                }
                if before.computed.size != after.computed.size {
                    changed.push("AbsoluteSize");
                }
                if before.computed.rotation != after.computed.rotation {
                    changed.push("AbsoluteRotation");
                }
                changed
            }
        }
    };
}

#[derive(Clone, Debug, PartialEq)]
pub struct LayerState {
    pub enabled: bool,
    pub z_index_behavior: ZIndexBehavior,
    pub display_order: i32,
    pub ignore_gui_inset: bool,
    pub adornee: WeakInstance,
    pub always_on_top: bool,
    pub brightness: f32,
    pub clips_descendants: bool,
    pub light_influence: f32,
    pub max_distance: f32,
    pub size: UDim2,
    pub size_offset: Vector2,
    pub studs_offset: Vector3,
    pub studs_offset_world_space: Vector3,
    pub extents_offset: Vector3,
    pub extents_offset_world_space: Vector3,
    pub distance_lower_limit: f32,
    pub distance_upper_limit: f32,
    pub distance_step: f32,
    pub current_distance: f32,
    pub face: NormalId,
    pub canvas_size: Vector2,
    pub pixels_per_stud: f32,
    pub sizing_mode: SurfaceGuiSizingMode,
    pub z_offset: f32,
    pub title: String,
    pub floating_size: Vector2,
    pub minimum_size: Vector2,
    pub resizable: bool,
    pub computed: ComputedRect,
}

impl Default for LayerState {
    fn default() -> Self {
        Self {
            enabled: true,
            z_index_behavior: ZIndexBehavior::Sibling,
            display_order: 0,
            ignore_gui_inset: false,
            adornee: WeakInstance::new(),
            always_on_top: false,
            brightness: 1.0,
            clips_descendants: false,
            light_influence: 0.0,
            max_distance: 0.0,
            size: UDim2::from_offset(200.0, 50.0),
            size_offset: Vector2::ZERO,
            studs_offset: Vector3::ZERO,
            studs_offset_world_space: Vector3::ZERO,
            extents_offset: Vector3::ZERO,
            extents_offset_world_space: Vector3::ZERO,
            distance_lower_limit: 0.0,
            distance_upper_limit: -1.0,
            distance_step: 0.0,
            current_distance: 0.0,
            face: NormalId::Front,
            canvas_size: Vector2::new(800.0, 600.0),
            pixels_per_stud: 50.0,
            sizing_mode: SurfaceGuiSizingMode::FixedSize,
            z_offset: 0.0,
            title: String::new(),
            floating_size: Vector2::new(320.0, 420.0),
            minimum_size: Vector2::new(160.0, 120.0),
            resizable: true,
            computed: ComputedRect::default(),
        }
    }
}

gui_tracked!(LayerState {
    enabled => "Enabled",
    z_index_behavior => "ZIndexBehavior",
    display_order => "DisplayOrder",
    ignore_gui_inset => "IgnoreGuiInset",
    adornee => "Adornee",
    always_on_top => "AlwaysOnTop",
    brightness => "Brightness",
    clips_descendants => "ClipsDescendants",
    light_influence => "LightInfluence",
    max_distance => "MaxDistance",
    size => "Size",
    size_offset => "SizeOffset",
    studs_offset => "StudsOffset",
    studs_offset_world_space => "StudsOffsetWorldSpace",
    extents_offset => "ExtentsOffset",
    extents_offset_world_space => "ExtentsOffsetWorldSpace",
    distance_lower_limit => "DistanceLowerLimit",
    distance_upper_limit => "DistanceUpperLimit",
    distance_step => "DistanceStep",
    current_distance => "CurrentDistance",
    face => "Face",
    canvas_size => "CanvasSize",
    pixels_per_stud => "PixelsPerStud",
    sizing_mode => "SizingMode",
    z_offset => "ZOffset",
    title => "Title",
    floating_size => "FloatingSize",
    minimum_size => "MinimumSize",
    resizable => "Resizable",
});

#[derive(Clone, Debug, PartialEq)]
pub struct GuiObjectState {
    pub active: bool,
    pub anchor_point: Vector2,
    pub automatic_size: AutomaticSize,
    pub background_color: Color3,
    pub background_transparency: f32,
    pub border_color: Color3,
    pub border_mode: BorderMode,
    pub border_size: i32,
    pub clips_descendants: bool,
    pub layout_order: i32,
    pub position: UDim2,
    pub rotation: f32,
    pub size: UDim2,
    pub size_constraint: SizeConstraint,
    pub visible: bool,
    pub z_index: i32,
    pub text: String,
    pub font_face: String,
    pub font_weight: FontWeight,
    pub font_style: FontStyle,
    pub line_height: f32,
    pub max_visible_graphemes: i32,
    pub rich_text: bool,
    pub text_color: Color3,
    pub text_scaled: bool,
    pub text_size: f32,
    pub text_stroke_color: Color3,
    pub text_stroke_transparency: f32,
    pub text_transparency: f32,
    pub text_truncate: TextTruncate,
    pub text_wrapped: bool,
    pub text_x_alignment: TextXAlignment,
    pub text_y_alignment: TextYAlignment,
    pub text_bounds: Vector2,
    pub text_fits: bool,
    pub image: String,
    pub image_color: Color3,
    pub image_transparency: f32,
    pub image_rect_offset: Vector2,
    pub image_rect_size: Vector2,
    pub resample_mode: ResamplerMode,
    pub scale_type: ScaleType,
    pub slice_center: Rect,
    pub slice_scale: f32,
    pub tile_size: UDim2,
    pub is_loaded: bool,
    pub canvas_size: UDim2,
    pub canvas_position: Vector2,
    pub automatic_canvas_size: AutomaticSize,
    pub scroll_bar_color: Color3,
    pub scroll_bar_transparency: f32,
    pub scroll_bar_thickness: i32,
    pub scrolling_direction: ScrollingDirection,
    pub scrolling_enabled: bool,
    pub horizontal_scroll_bar_inset: ScrollBarInset,
    pub vertical_scroll_bar_inset: ScrollBarInset,
    pub vertical_scroll_bar_position: VerticalScrollBarPosition,
    pub absolute_canvas_size: Vector2,
    pub absolute_window_size: Vector2,
    pub group_color: Color3,
    pub group_transparency: f32,
    pub ambient: Color3,
    pub light_color: Color3,
    pub light_direction: Vector3,
    pub current_camera: WeakInstance,
    pub medium_shader: String,
    pub medium_color: Color3,
    pub medium_transparency: f32,
    pub medium_density: f32,
    pub medium_steps: i32,
    pub medium_depth: f32,
    pub unit_size: f32,
    pub video: String,
    pub video_playing: bool,
    pub video_looped: bool,
    pub video_volume: f32,
    pub video_speed: f32,
    pub video_time: f32,
    pub video_length: f32,
    pub video_resolution: Vector2,
    pub parameters: crate::shading::parameters::ShaderParameters,
    pub textures: crate::shading::parameters::ShaderTextures,
    pub computed: ComputedRect,
}

impl Default for GuiObjectState {
    fn default() -> Self {
        Self {
            active: false,
            anchor_point: Vector2::ZERO,
            automatic_size: AutomaticSize::None,
            background_color: Color3::WHITE,
            background_transparency: 0.0,
            border_color: Color3::from_rgb(27.0, 42.0, 53.0),
            border_mode: BorderMode::Outline,
            border_size: 0,
            clips_descendants: false,
            layout_order: 0,
            position: UDim2::ZERO,
            rotation: 0.0,
            size: UDim2::from_offset(100.0, 100.0),
            size_constraint: SizeConstraint::RelativeXY,
            visible: true,
            z_index: 1,
            text: String::new(),
            font_face: String::new(),
            font_weight: FontWeight::Regular,
            font_style: FontStyle::Normal,
            line_height: 1.0,
            max_visible_graphemes: -1,
            rich_text: false,
            text_color: Color3::BLACK,
            text_scaled: false,
            text_size: 14.0,
            text_stroke_color: Color3::BLACK,
            text_stroke_transparency: 1.0,
            text_transparency: 0.0,
            text_truncate: TextTruncate::None,
            text_wrapped: false,
            text_x_alignment: TextXAlignment::Center,
            text_y_alignment: TextYAlignment::Center,
            text_bounds: Vector2::ZERO,
            text_fits: true,
            image: String::new(),
            image_color: Color3::WHITE,
            image_transparency: 0.0,
            image_rect_offset: Vector2::ZERO,
            image_rect_size: Vector2::ZERO,
            resample_mode: ResamplerMode::Default,
            scale_type: ScaleType::Stretch,
            slice_center: Rect::ZERO,
            slice_scale: 1.0,
            tile_size: UDim2::from_scale(1.0, 1.0),
            is_loaded: false,
            canvas_size: UDim2::new(UDim::ZERO, UDim::new(2.0, 0.0)),
            canvas_position: Vector2::ZERO,
            automatic_canvas_size: AutomaticSize::None,
            scroll_bar_color: Color3::BLACK,
            scroll_bar_transparency: 0.0,
            scroll_bar_thickness: 12,
            scrolling_direction: ScrollingDirection::XY,
            scrolling_enabled: true,
            horizontal_scroll_bar_inset: ScrollBarInset::None,
            vertical_scroll_bar_inset: ScrollBarInset::None,
            vertical_scroll_bar_position: VerticalScrollBarPosition::Right,
            absolute_canvas_size: Vector2::ZERO,
            absolute_window_size: Vector2::ZERO,
            group_color: Color3::WHITE,
            group_transparency: 0.0,
            ambient: Color3::from_rgb(200.0, 200.0, 200.0),
            light_color: Color3::from_rgb(140.0, 140.0, 140.0),
            light_direction: Vector3::new(-1.0, -1.0, -1.0),
            current_camera: WeakInstance::new(),
            medium_shader: String::new(),
            medium_color: Color3::WHITE,
            medium_transparency: 0.0,
            medium_density: 1.0,
            medium_steps: 32,
            medium_depth: 0.0,
            unit_size: 20.0,
            video: String::new(),
            video_playing: false,
            video_looped: false,
            video_volume: 1.0,
            video_speed: 1.0,
            video_time: 0.0,
            video_length: 0.0,
            video_resolution: Vector2::ZERO,
            parameters: Default::default(),
            textures: Default::default(),
            computed: ComputedRect::default(),
        }
    }
}

gui_tracked!(GuiObjectState {
    active => "Active",
    anchor_point => "AnchorPoint",
    automatic_size => "AutomaticSize",
    background_color => "BackgroundColor3",
    background_transparency => "BackgroundTransparency",
    border_color => "BorderColor3",
    border_mode => "BorderMode",
    border_size => "BorderSizePixel",
    clips_descendants => "ClipsDescendants",
    layout_order => "LayoutOrder",
    position => "Position",
    rotation => "Rotation",
    size => "Size",
    size_constraint => "SizeConstraint",
    visible => "Visible",
    z_index => "ZIndex",
    text => "Text",
    font_face => "FontFace",
    font_weight => "FontWeight",
    font_style => "FontStyle",
    line_height => "LineHeight",
    max_visible_graphemes => "MaxVisibleGraphemes",
    rich_text => "RichText",
    text_color => "TextColor3",
    text_scaled => "TextScaled",
    text_size => "TextSize",
    text_stroke_color => "TextStrokeColor3",
    text_stroke_transparency => "TextStrokeTransparency",
    text_transparency => "TextTransparency",
    text_truncate => "TextTruncate",
    text_wrapped => "TextWrapped",
    text_x_alignment => "TextXAlignment",
    text_y_alignment => "TextYAlignment",
    text_bounds => "TextBounds",
    text_fits => "TextFits",
    image => "Image",
    image_color => "ImageColor3",
    image_transparency => "ImageTransparency",
    image_rect_offset => "ImageRectOffset",
    image_rect_size => "ImageRectSize",
    resample_mode => "ResampleMode",
    scale_type => "ScaleType",
    slice_center => "SliceCenter",
    slice_scale => "SliceScale",
    tile_size => "TileSize",
    is_loaded => "IsLoaded",
    canvas_size => "CanvasSize",
    canvas_position => "CanvasPosition",
    automatic_canvas_size => "AutomaticCanvasSize",
    scroll_bar_color => "ScrollBarImageColor3",
    scroll_bar_transparency => "ScrollBarImageTransparency",
    scroll_bar_thickness => "ScrollBarThickness",
    scrolling_direction => "ScrollingDirection",
    scrolling_enabled => "ScrollingEnabled",
    horizontal_scroll_bar_inset => "HorizontalScrollBarInset",
    vertical_scroll_bar_inset => "VerticalScrollBarInset",
    vertical_scroll_bar_position => "VerticalScrollBarPosition",
    absolute_canvas_size => "AbsoluteCanvasSize",
    absolute_window_size => "AbsoluteWindowSize",
    group_color => "GroupColor3",
    group_transparency => "GroupTransparency",
    ambient => "Ambient",
    light_color => "LightColor",
    light_direction => "LightDirection",
    current_camera => "CurrentCamera",
    medium_shader => "Shader",
    medium_color => "Color",
    medium_transparency => "Transparency",
    medium_density => "Density",
    medium_steps => "Steps",
    medium_depth => "Depth",
    unit_size => "UnitSize",
    video => "Video",
    video_playing => "Playing",
    video_looped => "Looped",
    video_volume => "Volume",
    video_speed => "PlaybackSpeed",
    video_length => "TimeLength",
    video_resolution => "Resolution",
});

#[derive(Clone, Debug, PartialEq)]
pub struct UIStrokeState {
    pub apply_stroke_mode: ApplyStrokeMode,
    pub border_offset: UDim,
    pub border_stroke_position: BorderStrokePosition,
    pub color: Color3,
    pub enabled: bool,
    pub line_join_mode: LineJoinMode,
    pub stroke_sizing_mode: StrokeSizingMode,
    pub thickness: f32,
    pub transparency: f32,
}

impl Default for UIStrokeState {
    fn default() -> Self {
        Self {
            apply_stroke_mode: ApplyStrokeMode::Contextual,
            border_offset: UDim::ZERO,
            border_stroke_position: BorderStrokePosition::Outer,
            color: Color3::BLACK,
            enabled: true,
            line_join_mode: LineJoinMode::Round,
            stroke_sizing_mode: StrokeSizingMode::FixedSize,
            thickness: 1.0,
            transparency: 0.0,
        }
    }
}

tracked_fields!(UIStrokeState {
    apply_stroke_mode => "ApplyStrokeMode",
    border_offset => "BorderOffset",
    border_stroke_position => "BorderStrokePosition",
    color => "Color",
    enabled => "Enabled",
    line_join_mode => "LineJoinMode",
    stroke_sizing_mode => "StrokeSizingMode",
    thickness => "Thickness",
    transparency => "Transparency",
});

#[derive(Clone, Debug, PartialEq)]
pub struct UICornerState {
    pub corner_radius: UDim,
}

impl Default for UICornerState {
    fn default() -> Self {
        Self { corner_radius: UDim::new(0.0, 8.0) }
    }
}

tracked_fields!(UICornerState { corner_radius => "CornerRadius" });

#[derive(Clone, Debug, Default, PartialEq)]
pub struct UIPaddingState {
    pub top: UDim,
    pub bottom: UDim,
    pub left: UDim,
    pub right: UDim,
}

tracked_fields!(UIPaddingState {
    top => "PaddingTop",
    bottom => "PaddingBottom",
    left => "PaddingLeft",
    right => "PaddingRight",
});

#[derive(Clone, Debug, PartialEq)]
pub struct UIListLayoutState {
    pub fill_direction: FillDirection,
    pub horizontal_alignment: HorizontalAlignment,
    pub vertical_alignment: VerticalAlignment,
    pub sort_order: SortOrder,
    pub padding: UDim,
    pub wraps: bool,
    pub horizontal_flex: UIFlexAlignment,
    pub vertical_flex: UIFlexAlignment,
    pub item_line_alignment: ItemLineAlignment,
    pub absolute_content_size: Vector2,
}

impl Default for UIListLayoutState {
    fn default() -> Self {
        Self {
            fill_direction: FillDirection::Vertical,
            horizontal_alignment: HorizontalAlignment::Left,
            vertical_alignment: VerticalAlignment::Top,
            sort_order: SortOrder::LayoutOrder,
            padding: UDim::ZERO,
            wraps: false,
            horizontal_flex: UIFlexAlignment::None,
            vertical_flex: UIFlexAlignment::None,
            item_line_alignment: ItemLineAlignment::Automatic,
            absolute_content_size: Vector2::ZERO,
        }
    }
}

tracked_fields!(UIListLayoutState {
    fill_direction => "FillDirection",
    horizontal_alignment => "HorizontalAlignment",
    vertical_alignment => "VerticalAlignment",
    sort_order => "SortOrder",
    padding => "Padding",
    wraps => "Wraps",
    horizontal_flex => "HorizontalFlex",
    vertical_flex => "VerticalFlex",
    item_line_alignment => "ItemLineAlignment",
    absolute_content_size => "AbsoluteContentSize",
});

#[derive(Clone, Debug, PartialEq)]
pub struct UIGridLayoutState {
    pub cell_size: UDim2,
    pub cell_padding: UDim2,
    pub fill_direction: FillDirection,
    pub fill_direction_max_cells: i32,
    pub start_corner: StartCorner,
    pub horizontal_alignment: HorizontalAlignment,
    pub vertical_alignment: VerticalAlignment,
    pub sort_order: SortOrder,
    pub absolute_cell_size: Vector2,
    pub absolute_cell_count: Vector2,
    pub absolute_content_size: Vector2,
}

impl Default for UIGridLayoutState {
    fn default() -> Self {
        Self {
            cell_size: UDim2::from_offset(100.0, 100.0),
            cell_padding: UDim2::from_offset(5.0, 5.0),
            fill_direction: FillDirection::Horizontal,
            fill_direction_max_cells: 0,
            start_corner: StartCorner::TopLeft,
            horizontal_alignment: HorizontalAlignment::Left,
            vertical_alignment: VerticalAlignment::Top,
            sort_order: SortOrder::LayoutOrder,
            absolute_cell_size: Vector2::ZERO,
            absolute_cell_count: Vector2::ZERO,
            absolute_content_size: Vector2::ZERO,
        }
    }
}

tracked_fields!(UIGridLayoutState {
    cell_size => "CellSize",
    cell_padding => "CellPadding",
    fill_direction => "FillDirection",
    fill_direction_max_cells => "FillDirectionMaxCells",
    start_corner => "StartCorner",
    horizontal_alignment => "HorizontalAlignment",
    vertical_alignment => "VerticalAlignment",
    sort_order => "SortOrder",
    absolute_cell_size => "AbsoluteCellSize",
    absolute_cell_count => "AbsoluteCellCount",
    absolute_content_size => "AbsoluteContentSize",
});

#[derive(Clone, Debug, PartialEq)]
pub struct UIScaleState {
    pub scale: f32,
}

impl Default for UIScaleState {
    fn default() -> Self {
        Self { scale: 1.0 }
    }
}

tracked_fields!(UIScaleState { scale => "Scale" });

#[derive(Clone, Debug, PartialEq)]
pub struct UISizeConstraintState {
    pub min_size: Vector2,
    pub max_size: Vector2,
}

impl Default for UISizeConstraintState {
    fn default() -> Self {
        Self { min_size: Vector2::ZERO, max_size: Vector2::new(UNBOUNDED, UNBOUNDED) }
    }
}

tracked_fields!(UISizeConstraintState { min_size => "MinSize", max_size => "MaxSize" });

#[derive(Clone, Debug, PartialEq)]
pub struct UIAspectRatioConstraintState {
    pub aspect_ratio: f32,
    pub aspect_type: AspectType,
    pub dominant_axis: DominantAxis,
}

impl Default for UIAspectRatioConstraintState {
    fn default() -> Self {
        Self { aspect_ratio: 1.0, aspect_type: AspectType::FitWithinMaxSize, dominant_axis: DominantAxis::Width }
    }
}

tracked_fields!(UIAspectRatioConstraintState {
    aspect_ratio => "AspectRatio",
    aspect_type => "AspectType",
    dominant_axis => "DominantAxis",
});

#[derive(Clone, Debug, PartialEq)]
pub struct UITextSizeConstraintState {
    pub min_text_size: i32,
    pub max_text_size: i32,
}

impl Default for UITextSizeConstraintState {
    fn default() -> Self {
        Self { min_text_size: 1, max_text_size: 100 }
    }
}

tracked_fields!(UITextSizeConstraintState { min_text_size => "MinTextSize", max_text_size => "MaxTextSize" });

#[derive(Clone, Debug, PartialEq)]
pub struct UIGradientState {
    pub color: ColorSequence,
    pub enabled: bool,
    pub offset: Vector2,
    pub rotation: f32,
    pub transparency: NumberSequence,
}

impl Default for UIGradientState {
    fn default() -> Self {
        Self { color: ColorSequence::default(), enabled: true, offset: Vector2::ZERO, rotation: 0.0, transparency: NumberSequence::default() }
    }
}

tracked_fields!(UIGradientState {
    color => "Color",
    enabled => "Enabled",
    offset => "Offset",
    rotation => "Rotation",
    transparency => "Transparency",
});

#[derive(Clone, Debug, PartialEq)]
pub struct UISinkState {
    pub interactable: bool,
    pub allow_focus: bool,
    pub sink_input: bool,
    pub hide_mouse_on_focus: bool,
    pub release_on_escape: bool,
    pub hover_cursor: crate::enums::CursorType,
    pub hovered: bool,
    pub pressed: bool,
    pub focused: bool,
}

impl Default for UISinkState {
    fn default() -> Self {
        Self {
            interactable: true,
            allow_focus: false,
            sink_input: true,
            hide_mouse_on_focus: true,
            release_on_escape: true,
            hover_cursor: crate::enums::CursorType::Default,
            hovered: false,
            pressed: false,
            focused: false,
        }
    }
}

tracked_fields!(UISinkState {
    interactable => "Interactable",
    allow_focus => "AllowFocus",
    sink_input => "SinkInput",
    hide_mouse_on_focus => "HideMouseOnFocus",
    release_on_escape => "ReleaseFocusOnEscape",
    hover_cursor => "HoverCursor",
    hovered => "Hovered",
    pressed => "Pressed",
    focused => "HasFocus",
});

pub fn computed_rect(instance: &Instance) -> Option<ComputedRect> {
    instance
        .with_state(|state: &GuiObjectState| state.computed)
        .or_else(|| instance.with_state(|state: &LayerState| state.computed))
}

fn computed_property(instance: &Instance, pick: fn(&ComputedRect) -> Variant) -> Variant {
    computed_rect(instance).map(|rect| pick(&rect)).unwrap_or(Variant::Nil)
}

pub static GUI_BASE_2D: ClassDescriptor = ClassDescriptor {
    name: "GuiBase2d",
    superclass: Some(&BASE_INSTANCE),
    is_abstract: true,
    meta: ClassMeta::new("▭"),
    properties: &[
        PropertyDescriptor {
            name: "AbsolutePosition",
            kind: PropertyKind::Vector2,
            category: "Layout",
            read_only: true,
            serialized: false,
            get: |instance| computed_property(instance, |rect| Variant::Vector2(rect.position)),
            set: None,
        },
        PropertyDescriptor {
            name: "AbsoluteSize",
            kind: PropertyKind::Vector2,
            category: "Layout",
            read_only: true,
            serialized: false,
            get: |instance| computed_property(instance, |rect| Variant::Vector2(rect.size)),
            set: None,
        },
        PropertyDescriptor {
            name: "AbsoluteRotation",
            kind: PropertyKind::Number,
            category: "Layout",
            read_only: true,
            serialized: false,
            get: |instance| computed_property(instance, |rect| Variant::Number(rect.rotation as f64)),
            set: None,
        },
    ],
    new_state: super::class::no_state,
};

pub static LAYER_COLLECTOR: ClassDescriptor = ClassDescriptor {
    name: "LayerCollector",
    superclass: Some(&GUI_BASE_2D),
    is_abstract: true,
    meta: ClassMeta::new("🖵"),
    properties: &[
        bool_property!(LayerState, "Enabled", "Behavior", enabled),
        enum_property!(LayerState, "ZIndexBehavior", "Behavior", z_index_behavior, ZIndexBehavior, Z_INDEX_BEHAVIOR),
    ],
    new_state: || Box::new(LayerState::default()),
};

pub static SCREEN_GUI: ClassDescriptor = ClassDescriptor {
    name: "ScreenGui",
    superclass: Some(&LAYER_COLLECTOR),
    is_abstract: false,
    meta: ClassMeta::new("🖵").creatable(GUI_CATEGORY),
    properties: &[
        int_property!(LayerState, "DisplayOrder", "Behavior", display_order, -2147483647, 2147483647),
        bool_property!(LayerState, "IgnoreGuiInset", "Behavior", ignore_gui_inset),
    ],
    new_state: || Box::new(LayerState::default()),
};

pub static BILLBOARD_GUI: ClassDescriptor = ClassDescriptor {
    name: "BillboardGui",
    superclass: Some(&LAYER_COLLECTOR),
    is_abstract: false,
    meta: ClassMeta::new("🪧").creatable(GUI_CATEGORY),
    properties: &[
        instance_ref_property!(LayerState, "Adornee", "Data", adornee, "BaseInstance"),
        bool_property!(LayerState, "AlwaysOnTop", "Behavior", always_on_top),
        number_property!(LayerState, "Brightness", "Appearance", brightness, 0.0, 1000.0),
        bool_property!(LayerState, "ClipsDescendants", "Behavior", clips_descendants),
        number_property!(LayerState, "LightInfluence", "Appearance", light_influence, 0.0, 1.0),
        number_property!(LayerState, "MaxDistance", "Behavior", max_distance, 0.0, f32::MAX),
        udim2_property!(LayerState, "Size", "Layout", size),
        vector2_property!(LayerState, "SizeOffset", "Layout", size_offset),
        vector3_property!(LayerState, "StudsOffset", "Layout", studs_offset),
        vector3_property!(LayerState, "StudsOffsetWorldSpace", "Layout", studs_offset_world_space),
        vector3_property!(LayerState, "ExtentsOffset", "Layout", extents_offset),
        vector3_property!(LayerState, "ExtentsOffsetWorldSpace", "Layout", extents_offset_world_space),
        number_property!(LayerState, "DistanceLowerLimit", "Layout", distance_lower_limit, 0.0, f32::MAX),
        number_property!(LayerState, "DistanceUpperLimit", "Layout", distance_upper_limit, -1.0, f32::MAX),
        number_property!(LayerState, "DistanceStep", "Layout", distance_step, 0.0, f32::MAX),
        readonly_property!(LayerState, "CurrentDistance", "Layout", Number, |state| Variant::Number(state.current_distance as f64)),
    ],
    new_state: || Box::new(LayerState::default()),
};

pub static SURFACE_GUI: ClassDescriptor = ClassDescriptor {
    name: "SurfaceGui",
    superclass: Some(&LAYER_COLLECTOR),
    is_abstract: false,
    meta: ClassMeta::new("🖼").creatable(GUI_CATEGORY),
    properties: &[
        instance_ref_property!(LayerState, "Adornee", "Data", adornee, "BaseInstance"),
        bool_property!(LayerState, "AlwaysOnTop", "Behavior", always_on_top),
        number_property!(LayerState, "Brightness", "Appearance", brightness, 0.0, 1000.0),
        bool_property!(LayerState, "ClipsDescendants", "Behavior", clips_descendants),
        enum_property!(LayerState, "Face", "Data", face, NormalId, NORMAL_ID),
        number_property!(LayerState, "LightInfluence", "Appearance", light_influence, 0.0, 1.0),
        number_property!(LayerState, "MaxDistance", "Behavior", max_distance, 0.0, f32::MAX),
        vector2_property!(LayerState, "CanvasSize", "Layout", canvas_size),
        number_property!(LayerState, "PixelsPerStud", "Layout", pixels_per_stud, 1.0, 1000.0),
        enum_property!(LayerState, "SizingMode", "Layout", sizing_mode, SurfaceGuiSizingMode, SURFACE_GUI_SIZING_MODE),
        number_property!(LayerState, "ZOffset", "Layout", z_offset, -1000.0, 1000.0),
    ],
    new_state: || Box::new(LayerState { light_influence: 1.0, ..LayerState::default() }),
};

pub static GUI_OBJECT: ClassDescriptor = ClassDescriptor {
    name: "GuiObject",
    superclass: Some(&GUI_BASE_2D),
    is_abstract: true,
    meta: ClassMeta::new("▭"),
    properties: &[
        bool_property!(GuiObjectState, "Active", "Behavior", active),
        vector2_property!(GuiObjectState, "AnchorPoint", "Layout", anchor_point),
        enum_property!(GuiObjectState, "AutomaticSize", "Layout", automatic_size, AutomaticSize, AUTOMATIC_SIZE),
        color_property!(GuiObjectState, "BackgroundColor3", "Appearance", background_color),
        number_property!(GuiObjectState, "BackgroundTransparency", "Appearance", background_transparency, 0.0, 1.0),
        color_property!(GuiObjectState, "BorderColor3", "Appearance", border_color),
        enum_property!(GuiObjectState, "BorderMode", "Appearance", border_mode, BorderMode, BORDER_MODE),
        int_property!(GuiObjectState, "BorderSizePixel", "Appearance", border_size, 0, 1000),
        bool_property!(GuiObjectState, "ClipsDescendants", "Behavior", clips_descendants),
        int_property!(GuiObjectState, "LayoutOrder", "Layout", layout_order, -2147483647, 2147483647),
        udim2_property!(GuiObjectState, "Position", "Layout", position),
        number_property!(GuiObjectState, "Rotation", "Layout", rotation, -1.0e6, 1.0e6),
        udim2_property!(GuiObjectState, "Size", "Layout", size),
        enum_property!(GuiObjectState, "SizeConstraint", "Layout", size_constraint, SizeConstraint, SIZE_CONSTRAINT),
        bool_property!(GuiObjectState, "Visible", "Appearance", visible),
        int_property!(GuiObjectState, "ZIndex", "Appearance", z_index, -2147483647, 2147483647),
    ],
    new_state: || Box::new(GuiObjectState::default()),
};

pub static FRAME: ClassDescriptor = ClassDescriptor {
    name: "Frame",
    superclass: Some(&GUI_OBJECT),
    is_abstract: false,
    meta: ClassMeta::new("▭").creatable(GUI_CATEGORY),
    properties: &[],
    new_state: || Box::new(GuiObjectState::default()),
};

pub static TEXT_LABEL: ClassDescriptor = ClassDescriptor {
    name: "TextLabel",
    superclass: Some(&GUI_OBJECT),
    is_abstract: false,
    meta: ClassMeta::new("🔤").creatable(GUI_CATEGORY),
    properties: &[
        text_property!(GuiObjectState, "Text", "Text", text),
        asset_property!(GuiObjectState, "FontFace", "Text", font_face, Font),
        enum_property!(GuiObjectState, "FontWeight", "Text", font_weight, FontWeight, FONT_WEIGHT),
        enum_property!(GuiObjectState, "FontStyle", "Text", font_style, FontStyle, FONT_STYLE),
        number_property!(GuiObjectState, "LineHeight", "Text", line_height, 0.1, 10.0),
        int_property!(GuiObjectState, "MaxVisibleGraphemes", "Text", max_visible_graphemes, -1, 2147483647),
        bool_property!(GuiObjectState, "RichText", "Text", rich_text),
        color_property!(GuiObjectState, "TextColor3", "Text", text_color),
        bool_property!(GuiObjectState, "TextScaled", "Text", text_scaled),
        number_property!(GuiObjectState, "TextSize", "Text", text_size, 1.0, 1000.0),
        color_property!(GuiObjectState, "TextStrokeColor3", "Text", text_stroke_color),
        number_property!(GuiObjectState, "TextStrokeTransparency", "Text", text_stroke_transparency, 0.0, 1.0),
        number_property!(GuiObjectState, "TextTransparency", "Text", text_transparency, 0.0, 1.0),
        enum_property!(GuiObjectState, "TextTruncate", "Text", text_truncate, TextTruncate, TEXT_TRUNCATE),
        bool_property!(GuiObjectState, "TextWrapped", "Text", text_wrapped),
        enum_property!(GuiObjectState, "TextXAlignment", "Text", text_x_alignment, TextXAlignment, TEXT_X_ALIGNMENT),
        enum_property!(GuiObjectState, "TextYAlignment", "Text", text_y_alignment, TextYAlignment, TEXT_Y_ALIGNMENT),
        readonly_property!(GuiObjectState, "TextBounds", "Text", Vector2, |state| Variant::Vector2(state.text_bounds)),
        readonly_property!(GuiObjectState, "TextFits", "Text", Bool, |state| Variant::Bool(state.text_fits)),
        readonly_property!(GuiObjectState, "ContentText", "Text", String, |state| Variant::String(crate::gui::text::content_text(&state.text, state.rich_text))),
    ],
    new_state: || {
        Box::new(GuiObjectState { text: String::from("Label"), size: UDim2::from_offset(200.0, 50.0), ..GuiObjectState::default() })
    },
};

pub static IMAGE_LABEL: ClassDescriptor = ClassDescriptor {
    name: "ImageLabel",
    superclass: Some(&GUI_OBJECT),
    is_abstract: false,
    meta: ClassMeta::new("🖼").creatable(GUI_CATEGORY),
    properties: &[
        asset_property!(GuiObjectState, "Image", "Image", image, Image),
        color_property!(GuiObjectState, "ImageColor3", "Image", image_color),
        number_property!(GuiObjectState, "ImageTransparency", "Image", image_transparency, 0.0, 1.0),
        vector2_property!(GuiObjectState, "ImageRectOffset", "Image", image_rect_offset),
        vector2_property!(GuiObjectState, "ImageRectSize", "Image", image_rect_size),
        enum_property!(GuiObjectState, "ResampleMode", "Image", resample_mode, ResamplerMode, RESAMPLER_MODE),
        enum_property!(GuiObjectState, "ScaleType", "Image", scale_type, ScaleType, SCALE_TYPE),
        rect_property!(GuiObjectState, "SliceCenter", "Image", slice_center),
        number_property!(GuiObjectState, "SliceScale", "Image", slice_scale, 0.01, 100.0),
        udim2_property!(GuiObjectState, "TileSize", "Image", tile_size),
        readonly_property!(GuiObjectState, "IsLoaded", "Image", Bool, |state| Variant::Bool(state.is_loaded)),
    ],
    new_state: || Box::new(GuiObjectState::default()),
};

pub static SCROLLING_FRAME: ClassDescriptor = ClassDescriptor {
    name: "ScrollingFrame",
    superclass: Some(&GUI_OBJECT),
    is_abstract: false,
    meta: ClassMeta::new("📜").creatable(GUI_CATEGORY),
    properties: &[
        udim2_property!(GuiObjectState, "CanvasSize", "Scrolling", canvas_size),
        vector2_property!(GuiObjectState, "CanvasPosition", "Scrolling", canvas_position),
        enum_property!(GuiObjectState, "AutomaticCanvasSize", "Scrolling", automatic_canvas_size, AutomaticSize, AUTOMATIC_SIZE),
        color_property!(GuiObjectState, "ScrollBarImageColor3", "Scrolling", scroll_bar_color),
        number_property!(GuiObjectState, "ScrollBarImageTransparency", "Scrolling", scroll_bar_transparency, 0.0, 1.0),
        int_property!(GuiObjectState, "ScrollBarThickness", "Scrolling", scroll_bar_thickness, 0, 1000),
        enum_property!(GuiObjectState, "ScrollingDirection", "Scrolling", scrolling_direction, ScrollingDirection, SCROLLING_DIRECTION),
        bool_property!(GuiObjectState, "ScrollingEnabled", "Scrolling", scrolling_enabled),
        enum_property!(GuiObjectState, "HorizontalScrollBarInset", "Scrolling", horizontal_scroll_bar_inset, ScrollBarInset, SCROLL_BAR_INSET),
        enum_property!(GuiObjectState, "VerticalScrollBarInset", "Scrolling", vertical_scroll_bar_inset, ScrollBarInset, SCROLL_BAR_INSET),
        enum_property!(
            GuiObjectState,
            "VerticalScrollBarPosition",
            "Scrolling",
            vertical_scroll_bar_position,
            VerticalScrollBarPosition,
            VERTICAL_SCROLL_BAR_POSITION
        ),
        readonly_property!(GuiObjectState, "AbsoluteCanvasSize", "Scrolling", Vector2, |state| Variant::Vector2(state.absolute_canvas_size)),
        readonly_property!(GuiObjectState, "AbsoluteWindowSize", "Scrolling", Vector2, |state| Variant::Vector2(state.absolute_window_size)),
    ],
    new_state: || Box::new(GuiObjectState { clips_descendants: true, active: true, ..GuiObjectState::default() }),
};

pub static CANVAS_GROUP: ClassDescriptor = ClassDescriptor {
    name: "CanvasGroup",
    superclass: Some(&GUI_OBJECT),
    is_abstract: false,
    meta: ClassMeta::new("🗗").creatable(GUI_CATEGORY),
    properties: &[
        color_property!(GuiObjectState, "GroupColor3", "Appearance", group_color),
        number_property!(GuiObjectState, "GroupTransparency", "Appearance", group_transparency, 0.0, 1.0),
    ],
    new_state: || Box::new(GuiObjectState { clips_descendants: true, ..GuiObjectState::default() }),
};

pub static VIEWPORT_FRAME: ClassDescriptor = ClassDescriptor {
    name: "ViewportFrame",
    superclass: Some(&GUI_OBJECT),
    is_abstract: false,
    meta: ClassMeta::new("🎥").creatable(GUI_CATEGORY),
    properties: &[
        color_property!(GuiObjectState, "Ambient", "Lighting", ambient),
        color_property!(GuiObjectState, "LightColor", "Lighting", light_color),
        vector3_property!(GuiObjectState, "LightDirection", "Lighting", light_direction),
        instance_ref_property!(GuiObjectState, "CurrentCamera", "Camera", current_camera, "Camera"),
        color_property!(GuiObjectState, "ImageColor3", "Image", image_color),
        number_property!(GuiObjectState, "ImageTransparency", "Image", image_transparency, 0.0, 1.0),
    ],
    new_state: || Box::new(GuiObjectState::default()),
};

pub static EFFECT_MEDIUM_2D: ClassDescriptor = ClassDescriptor {
    name: "EffectMedium2D",
    superclass: Some(&GUI_OBJECT),
    is_abstract: false,
    meta: ClassMeta::new("🌫").creatable(GUI_CATEGORY),
    properties: &[
        asset_property!(GuiObjectState, "Shader", "Shader", medium_shader, Shader),
        color_property!(GuiObjectState, "Color", "Shader", medium_color),
        number_property!(GuiObjectState, "Transparency", "Shader", medium_transparency, 0.0, 1.0),
        number_property!(GuiObjectState, "Density", "Shader", medium_density, 0.0, 1000.0),
        int_property!(GuiObjectState, "Steps", "Shader", medium_steps, 1, 256),
        number_property!(GuiObjectState, "Depth", "Shader", medium_depth, 0.0, 100000.0),
        number_property!(GuiObjectState, "UnitSize", "Shader", unit_size, 0.01, 100000.0),
    ],
    new_state: || {
        Box::new(GuiObjectState {
            background_transparency: 1.0,
            size: UDim2::from_offset(200.0, 200.0),
            ..GuiObjectState::default()
        })
    },
};

pub static VIDEO_FRAME: ClassDescriptor = ClassDescriptor {
    name: "VideoFrame",
    superclass: Some(&GUI_OBJECT),
    is_abstract: false,
    meta: ClassMeta::new("🎞").creatable(GUI_CATEGORY),
    properties: &[
        asset_property!(GuiObjectState, "Video", "Video", video, Video),
        bool_property!(GuiObjectState, "Playing", "Video", video_playing),
        bool_property!(GuiObjectState, "Looped", "Video", video_looped),
        number_property!(GuiObjectState, "Volume", "Video", video_volume, 0.0, 10.0),
        number_property!(GuiObjectState, "PlaybackSpeed", "Video", video_speed, 0.1, 4.0),
        PropertyDescriptor {
            name: "TimePosition",
            kind: PropertyKind::Number,
            category: "Video",
            read_only: false,
            serialized: false,
            get: |instance| Variant::Number(read(instance, |state: &GuiObjectState| state.video_time) as f64),
            set: Some(|instance, value| {
                let time = value.number_value()?;
                let time = if time.is_finite() { time.max(0.0) as f32 } else { 0.0 };
                crate::video::seek(instance, time);
                super::classes::write(instance, |state: &mut GuiObjectState| state.video_time = time)
            }),
        },
        readonly_property!(GuiObjectState, "TimeLength", "Video", Number, |state| Variant::Number(state.video_length as f64)),
        readonly_property!(GuiObjectState, "Resolution", "Video", Vector2, |state| Variant::Vector2(state.video_resolution)),
        readonly_property!(GuiObjectState, "IsLoaded", "Video", Bool, |state| Variant::Bool(state.is_loaded)),
        color_property!(GuiObjectState, "ImageColor3", "Image", image_color),
        number_property!(GuiObjectState, "ImageTransparency", "Image", image_transparency, 0.0, 1.0),
        enum_property!(GuiObjectState, "ResampleMode", "Image", resample_mode, ResamplerMode, RESAMPLER_MODE),
        enum_property!(GuiObjectState, "ScaleType", "Image", scale_type, ScaleType, SCALE_TYPE),
    ],
    new_state: || {
        Box::new(GuiObjectState {
            background_color: Color3::BLACK,
            size: UDim2::from_offset(320.0, 180.0),
            scale_type: ScaleType::Fit,
            ..GuiObjectState::default()
        })
    },
};

pub static UI_COMPONENT: ClassDescriptor = ClassDescriptor {
    name: "UIComponent",
    superclass: Some(&BASE_INSTANCE),
    is_abstract: true,
    meta: ClassMeta::new("◇"),
    properties: &[],
    new_state: super::class::no_state,
};

pub static UI_STROKE: ClassDescriptor = ClassDescriptor {
    name: "UIStroke",
    superclass: Some(&UI_COMPONENT),
    is_abstract: false,
    meta: ClassMeta::new("◻").creatable(GUI_CATEGORY).parents(OBJECT_PARENTS),
    properties: &[
        enum_property!(UIStrokeState, "ApplyStrokeMode", "Appearance", apply_stroke_mode, ApplyStrokeMode, APPLY_STROKE_MODE),
        udim_property!(UIStrokeState, "BorderOffset", "Appearance", border_offset),
        enum_property!(UIStrokeState, "BorderStrokePosition", "Appearance", border_stroke_position, BorderStrokePosition, BORDER_STROKE_POSITION),
        color_property!(UIStrokeState, "Color", "Appearance", color),
        bool_property!(UIStrokeState, "Enabled", "Appearance", enabled),
        enum_property!(UIStrokeState, "LineJoinMode", "Appearance", line_join_mode, LineJoinMode, LINE_JOIN_MODE),
        enum_property!(UIStrokeState, "StrokeSizingMode", "Appearance", stroke_sizing_mode, StrokeSizingMode, STROKE_SIZING_MODE),
        number_property!(UIStrokeState, "Thickness", "Appearance", thickness, 0.0, 1000.0),
        number_property!(UIStrokeState, "Transparency", "Appearance", transparency, 0.0, 1.0),
    ],
    new_state: || Box::new(UIStrokeState::default()),
};

pub static UI_CORNER: ClassDescriptor = ClassDescriptor {
    name: "UICorner",
    superclass: Some(&UI_COMPONENT),
    is_abstract: false,
    meta: ClassMeta::new("◜").creatable(GUI_CATEGORY).parents(OBJECT_PARENTS),
    properties: &[udim_property!(UICornerState, "CornerRadius", "Appearance", corner_radius)],
    new_state: || Box::new(UICornerState::default()),
};

pub static UI_GRADIENT: ClassDescriptor = ClassDescriptor {
    name: "UIGradient",
    superclass: Some(&UI_COMPONENT),
    is_abstract: false,
    meta: ClassMeta::new("🌈").creatable(GUI_CATEGORY).parents(OBJECT_PARENTS),
    properties: &[
        color_sequence_property!(UIGradientState, "Color", "Appearance", color),
        bool_property!(UIGradientState, "Enabled", "Appearance", enabled),
        vector2_property!(UIGradientState, "Offset", "Appearance", offset),
        number_property!(UIGradientState, "Rotation", "Appearance", rotation, -1.0e6, 1.0e6),
        number_sequence_property!(UIGradientState, "Transparency", "Appearance", transparency),
    ],
    new_state: || Box::new(UIGradientState::default()),
};

pub static UI_PADDING: ClassDescriptor = ClassDescriptor {
    name: "UIPadding",
    superclass: Some(&UI_COMPONENT),
    is_abstract: false,
    meta: ClassMeta::new("⬚").creatable(GUI_CATEGORY).parents(MODIFIER_PARENTS),
    properties: &[
        udim_property!(UIPaddingState, "PaddingTop", "Layout", top),
        udim_property!(UIPaddingState, "PaddingBottom", "Layout", bottom),
        udim_property!(UIPaddingState, "PaddingLeft", "Layout", left),
        udim_property!(UIPaddingState, "PaddingRight", "Layout", right),
    ],
    new_state: || Box::new(UIPaddingState::default()),
};

pub static UI_LAYOUT: ClassDescriptor = ClassDescriptor {
    name: "UILayout",
    superclass: Some(&UI_COMPONENT),
    is_abstract: true,
    meta: ClassMeta::new("☰"),
    properties: &[],
    new_state: super::class::no_state,
};

pub static UI_LIST_LAYOUT: ClassDescriptor = ClassDescriptor {
    name: "UIListLayout",
    superclass: Some(&UI_LAYOUT),
    is_abstract: false,
    meta: ClassMeta::new("☰").creatable(GUI_CATEGORY).parents(MODIFIER_PARENTS),
    properties: &[
        enum_property!(UIListLayoutState, "FillDirection", "Layout", fill_direction, FillDirection, FILL_DIRECTION),
        enum_property!(UIListLayoutState, "HorizontalAlignment", "Layout", horizontal_alignment, HorizontalAlignment, HORIZONTAL_ALIGNMENT),
        enum_property!(UIListLayoutState, "VerticalAlignment", "Layout", vertical_alignment, VerticalAlignment, VERTICAL_ALIGNMENT),
        enum_property!(UIListLayoutState, "SortOrder", "Layout", sort_order, SortOrder, SORT_ORDER),
        udim_property!(UIListLayoutState, "Padding", "Layout", padding),
        bool_property!(UIListLayoutState, "Wraps", "Layout", wraps),
        enum_property!(UIListLayoutState, "HorizontalFlex", "Layout", horizontal_flex, UIFlexAlignment, UI_FLEX_ALIGNMENT),
        enum_property!(UIListLayoutState, "VerticalFlex", "Layout", vertical_flex, UIFlexAlignment, UI_FLEX_ALIGNMENT),
        enum_property!(UIListLayoutState, "ItemLineAlignment", "Layout", item_line_alignment, ItemLineAlignment, ITEM_LINE_ALIGNMENT),
        readonly_property!(UIListLayoutState, "AbsoluteContentSize", "Layout", Vector2, |state| Variant::Vector2(state.absolute_content_size)),
    ],
    new_state: || Box::new(UIListLayoutState::default()),
};

pub static UI_GRID_LAYOUT: ClassDescriptor = ClassDescriptor {
    name: "UIGridLayout",
    superclass: Some(&UI_LAYOUT),
    is_abstract: false,
    meta: ClassMeta::new("▦").creatable(GUI_CATEGORY).parents(MODIFIER_PARENTS),
    properties: &[
        udim2_property!(UIGridLayoutState, "CellSize", "Layout", cell_size),
        udim2_property!(UIGridLayoutState, "CellPadding", "Layout", cell_padding),
        enum_property!(UIGridLayoutState, "FillDirection", "Layout", fill_direction, FillDirection, FILL_DIRECTION),
        int_property!(UIGridLayoutState, "FillDirectionMaxCells", "Layout", fill_direction_max_cells, 0, 100000),
        enum_property!(UIGridLayoutState, "StartCorner", "Layout", start_corner, StartCorner, START_CORNER),
        enum_property!(UIGridLayoutState, "HorizontalAlignment", "Layout", horizontal_alignment, HorizontalAlignment, HORIZONTAL_ALIGNMENT),
        enum_property!(UIGridLayoutState, "VerticalAlignment", "Layout", vertical_alignment, VerticalAlignment, VERTICAL_ALIGNMENT),
        enum_property!(UIGridLayoutState, "SortOrder", "Layout", sort_order, SortOrder, SORT_ORDER),
        readonly_property!(UIGridLayoutState, "AbsoluteCellSize", "Layout", Vector2, |state| Variant::Vector2(state.absolute_cell_size)),
        readonly_property!(UIGridLayoutState, "AbsoluteCellCount", "Layout", Vector2, |state| Variant::Vector2(state.absolute_cell_count)),
        readonly_property!(UIGridLayoutState, "AbsoluteContentSize", "Layout", Vector2, |state| Variant::Vector2(state.absolute_content_size)),
    ],
    new_state: || Box::new(UIGridLayoutState::default()),
};

pub static UI_SCALE: ClassDescriptor = ClassDescriptor {
    name: "UIScale",
    superclass: Some(&UI_COMPONENT),
    is_abstract: false,
    meta: ClassMeta::new("⤢").creatable(GUI_CATEGORY).parents(MODIFIER_PARENTS),
    properties: &[number_property!(UIScaleState, "Scale", "Layout", scale, 0.0, 1000.0)],
    new_state: || Box::new(UIScaleState::default()),
};

pub static UI_SIZE_CONSTRAINT: ClassDescriptor = ClassDescriptor {
    name: "UISizeConstraint",
    superclass: Some(&UI_COMPONENT),
    is_abstract: false,
    meta: ClassMeta::new("⇲").creatable(GUI_CATEGORY).parents(OBJECT_PARENTS),
    properties: &[
        vector2_property!(UISizeConstraintState, "MinSize", "Layout", min_size),
        vector2_property!(UISizeConstraintState, "MaxSize", "Layout", max_size),
    ],
    new_state: || Box::new(UISizeConstraintState::default()),
};

pub static UI_ASPECT_RATIO_CONSTRAINT: ClassDescriptor = ClassDescriptor {
    name: "UIAspectRatioConstraint",
    superclass: Some(&UI_COMPONENT),
    is_abstract: false,
    meta: ClassMeta::new("◫").creatable(GUI_CATEGORY).parents(OBJECT_PARENTS),
    properties: &[
        number_property!(UIAspectRatioConstraintState, "AspectRatio", "Layout", aspect_ratio, 0.0001, 10000.0),
        enum_property!(UIAspectRatioConstraintState, "AspectType", "Layout", aspect_type, AspectType, ASPECT_TYPE),
        enum_property!(UIAspectRatioConstraintState, "DominantAxis", "Layout", dominant_axis, DominantAxis, DOMINANT_AXIS),
    ],
    new_state: || Box::new(UIAspectRatioConstraintState::default()),
};

pub static UI_TEXT_SIZE_CONSTRAINT: ClassDescriptor = ClassDescriptor {
    name: "UITextSizeConstraint",
    superclass: Some(&UI_COMPONENT),
    is_abstract: false,
    meta: ClassMeta::new("Aa").creatable(GUI_CATEGORY).parents(OBJECT_PARENTS),
    properties: &[
        int_property!(UITextSizeConstraintState, "MinTextSize", "Text", min_text_size, 1, 1000),
        int_property!(UITextSizeConstraintState, "MaxTextSize", "Text", max_text_size, 1, 1000),
    ],
    new_state: || Box::new(UITextSizeConstraintState::default()),
};

pub static UI_SINK: ClassDescriptor = ClassDescriptor {
    name: "UISink",
    superclass: Some(&UI_COMPONENT),
    is_abstract: false,
    meta: ClassMeta::new("☝").creatable(GUI_CATEGORY).parents(OBJECT_PARENTS),
    properties: &[
        bool_property!(UISinkState, "Interactable", "Behavior", interactable),
        bool_property!(UISinkState, "AllowFocus", "Behavior", allow_focus),
        bool_property!(UISinkState, "SinkInput", "Behavior", sink_input),
        bool_property!(UISinkState, "HideMouseOnFocus", "Behavior", hide_mouse_on_focus),
        bool_property!(UISinkState, "ReleaseFocusOnEscape", "Behavior", release_on_escape),
        super::props::enum_property!(UISinkState, "HoverCursor", "Behavior", hover_cursor, crate::enums::CursorType, crate::enums::CURSOR_TYPE),
        readonly_property!(UISinkState, "Hovered", "State", Bool, |state| Variant::Bool(state.hovered)),
        readonly_property!(UISinkState, "Pressed", "State", Bool, |state| Variant::Bool(state.pressed)),
        readonly_property!(UISinkState, "HasFocus", "State", Bool, |state| Variant::Bool(state.focused)),
    ],
    new_state: || Box::new(UISinkState::default()),
};

state_handle!(GuiObject: Instance => GUI_OBJECT, GuiObjectState);
state_handle!(LayerCollector: Instance => LAYER_COLLECTOR, LayerState);

pub fn is_gui_object(instance: &Instance) -> bool {
    instance.is_a(GUI_OBJECT.name)
}

pub fn is_layer(instance: &Instance) -> bool {
    instance.is_a(LAYER_COLLECTOR.name)
}

pub fn gui_state(instance: &Instance) -> Option<GuiObjectState> {
    instance.with_state(|state: &GuiObjectState| state.clone())
}

pub fn layer_state(instance: &Instance) -> Option<LayerState> {
    instance.with_state(|state: &LayerState| state.clone())
}

pub fn modifier<T: Clone + 'static>(instance: &Instance, class: &str) -> Option<T> {
    instance
        .children()
        .into_iter()
        .filter(|child| child.class_name() == class)
        .find_map(|child| child.with_state(|state: &T| state.clone()))
}

pub fn read_gui<R>(instance: &Instance, reader: impl FnOnce(&GuiObjectState) -> R) -> R {
    read(instance, reader)
}

pub static GUI_CLASSES: [&ClassDescriptor; 27] = [
    &GUI_BASE_2D,
    &LAYER_COLLECTOR,
    &SCREEN_GUI,
    &BILLBOARD_GUI,
    &SURFACE_GUI,
    &GUI_OBJECT,
    &FRAME,
    &TEXT_LABEL,
    &IMAGE_LABEL,
    &SCROLLING_FRAME,
    &CANVAS_GROUP,
    &VIEWPORT_FRAME,
    &EFFECT_MEDIUM_2D,
    &VIDEO_FRAME,
    &UI_COMPONENT,
    &UI_STROKE,
    &UI_CORNER,
    &UI_GRADIENT,
    &UI_PADDING,
    &UI_LAYOUT,
    &UI_LIST_LAYOUT,
    &UI_GRID_LAYOUT,
    &UI_SCALE,
    &UI_SIZE_CONSTRAINT,
    &UI_ASPECT_RATIO_CONSTRAINT,
    &UI_TEXT_SIZE_CONSTRAINT,
    &UI_SINK,
];
