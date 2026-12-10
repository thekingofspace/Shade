use std::sync::Arc;

use bevy::math::{Affine2, Vec2};

use crate::datatypes::{UDim, UDim2, Vector2};
use crate::enums::{
    AspectType, AutomaticSize, DominantAxis, FillDirection, HorizontalAlignment, ItemLineAlignment, ScrollBarInset, ScrollingDirection,
    SizeConstraint, SortOrder, StartCorner, UIFlexAlignment, VerticalAlignment, ZIndexBehavior,
};
use crate::instance::gui::{
    ComputedRect, GuiObjectState, LayerState, UIAspectRatioConstraintState, UICornerState, UIGradientState, UIGridLayoutState,
    UIListLayoutState, UIPaddingState, UIScaleState, UISinkState, UISizeConstraintState, UIStrokeState, UITextSizeConstraintState,
};
use crate::instance::shadable::ShadableState;
use crate::instance::Instance;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ElementKind {
    Frame,
    Text,
    Image,
    Scrolling,
    Canvas,
    Viewport,
    Medium,
    Video,
}

impl ElementKind {
    pub fn of(class: &str) -> Option<Self> {
        Some(match class {
            "Frame" => Self::Frame,
            "TextLabel" => Self::Text,
            "ImageLabel" | "EditableImage" => Self::Image,
            "ScrollingFrame" => Self::Scrolling,
            "CanvasGroup" => Self::Canvas,
            "ViewportFrame" => Self::Viewport,
            "EffectMedium2D" => Self::Medium,
            "VideoFrame" => Self::Video,
            _ => return None,
        })
    }
}

#[derive(Clone, Debug, Default)]
pub struct Modifiers {
    pub stroke: Option<UIStrokeState>,
    pub corner: Option<UICornerState>,
    pub gradient: Option<UIGradientState>,
    pub padding: Option<UIPaddingState>,
    pub list: Option<(Instance, UIListLayoutState)>,
    pub grid: Option<(Instance, UIGridLayoutState)>,
    pub scale: Option<UIScaleState>,
    pub size_constraint: Option<UISizeConstraintState>,
    pub aspect: Option<UIAspectRatioConstraintState>,
    pub text_size: Option<UITextSizeConstraintState>,
    pub sink: Option<(Instance, UISinkState)>,
    pub shadables: Vec<(Instance, ShadableState)>,
    pub revision: u64,
}

const MODIFIER_CLASSES: [&str; 12] = [
    "UIStroke",
    "UICorner",
    "UIGradient",
    "UIPadding",
    "UIListLayout",
    "UIGridLayout",
    "UIScale",
    "UISizeConstraint",
    "UIAspectRatioConstraint",
    "UITextSizeConstraint",
    "UISink",
    "Shadable",
];

fn gather(instance: &Instance) -> Modifiers {
    let mut modifiers = Modifiers::default();
    for child in instance.children() {
        let class = child.class_name();
        if MODIFIER_CLASSES.contains(&class) {
            modifiers.revision = modifiers.revision.wrapping_add(child.revision()).wrapping_add(1);
        }
        match class {
            "UIStroke" if modifiers.stroke.is_none() => modifiers.stroke = child.with_state(|state: &UIStrokeState| state.clone()).filter(|state| state.enabled),
            "UICorner" if modifiers.corner.is_none() => modifiers.corner = child.with_state(|state: &UICornerState| state.clone()),
            "UIGradient" if modifiers.gradient.is_none() => {
                modifiers.gradient = child.with_state(|state: &UIGradientState| state.clone()).filter(|state| state.enabled)
            }
            "UIPadding" if modifiers.padding.is_none() => modifiers.padding = child.with_state(|state: &UIPaddingState| state.clone()),
            "UIListLayout" if modifiers.list.is_none() && modifiers.grid.is_none() => {
                modifiers.list = child.with_state(|state: &UIListLayoutState| state.clone()).map(|state| (child.clone(), state))
            }
            "UIGridLayout" if modifiers.list.is_none() && modifiers.grid.is_none() => {
                modifiers.grid = child.with_state(|state: &UIGridLayoutState| state.clone()).map(|state| (child.clone(), state))
            }
            "UIScale" if modifiers.scale.is_none() => modifiers.scale = child.with_state(|state: &UIScaleState| state.clone()),
            "UISizeConstraint" if modifiers.size_constraint.is_none() => {
                modifiers.size_constraint = child.with_state(|state: &UISizeConstraintState| state.clone())
            }
            "UIAspectRatioConstraint" if modifiers.aspect.is_none() => {
                modifiers.aspect = child.with_state(|state: &UIAspectRatioConstraintState| state.clone())
            }
            "UITextSizeConstraint" if modifiers.text_size.is_none() => {
                modifiers.text_size = child.with_state(|state: &UITextSizeConstraintState| state.clone())
            }
            "UISink" if modifiers.sink.is_none() => modifiers.sink = child.with_state(|state: &UISinkState| state.clone()).map(|state| (child.clone(), state)),
            "Shadable" => {
                if let Some(state) = child.with_state(|state: &ShadableState| state.clone()) {
                    modifiers.shadables.push((child.clone(), state));
                }
            }
            _ => {}
        }
    }
    modifiers
}

#[derive(Clone, Debug, PartialEq)]
pub struct ScrollInfo {
    pub canvas: Vec2,
    pub window: Vec2,
    pub position: Vec2,
    pub vertical_bar: bool,
    pub horizontal_bar: bool,
}

#[derive(Clone, Debug)]
pub struct LayoutNode {
    pub clip_id: usize,
    pub clips: bool,
    pub instance: Instance,
    pub revision: u64,
    pub kind: ElementKind,
    pub state: Arc<GuiObjectState>,
    pub modifiers: Arc<Modifiers>,
    pub local: Vec2,
    pub size: Vec2,
    pub absolute: ComputedRect,
    pub scale: f32,
    pub transform: Affine2,
    pub clipped_by: Vec<usize>,
    pub scroll: Option<ScrollInfo>,
    pub children: Vec<LayoutNode>,
}

#[derive(Clone, Debug)]
pub struct LayoutTree {
    pub layer: Instance,
    pub state: LayerState,
    pub modifiers: Modifiers,
    pub size: Vec2,
    pub children: Vec<LayoutNode>,
}

struct Snapshot {
    revision: u64,
    state: Arc<GuiObjectState>,
    modifiers: Arc<Modifiers>,
    pass: u64,
}

#[derive(Default)]
pub struct Snapshots {
    entries: std::collections::HashMap<usize, Snapshot>,
    pass: u64,
}

impl Snapshots {
    fn begin(&mut self) {
        self.pass += 1;
    }

    fn finish(&mut self) {
        let pass = self.pass;
        self.entries.retain(|_, snapshot| snapshot.pass == pass);
        crate::memory::shrink_map(&mut self.entries);
    }

    fn read(&mut self, instance: &Instance) -> Option<(u64, Arc<GuiObjectState>, Arc<Modifiers>)> {
        let revision = instance.revision();
        let modifiers_revision = modifier_revision(instance);
        let pass = self.pass;
        if let Some(snapshot) = self.entries.get_mut(&instance.ptr_id())
            && snapshot.revision == revision
            && snapshot.modifiers.revision == modifiers_revision
        {
            snapshot.pass = pass;
            return Some((revision, snapshot.state.clone(), snapshot.modifiers.clone()));
        }
        let state = Arc::new(instance.with_state(|state: &GuiObjectState| state.clone())?);
        let modifiers = Arc::new(gather(instance));
        self.entries.insert(instance.ptr_id(), Snapshot { revision, state: state.clone(), modifiers: modifiers.clone(), pass });
        Some((revision, state, modifiers))
    }
}

fn modifier_revision(instance: &Instance) -> u64 {
    instance
        .children()
        .iter()
        .filter(|child| MODIFIER_CLASSES.contains(&child.class_name()))
        .fold(0u64, |total, child| total.wrapping_add(child.revision()).wrapping_add(1))
}

#[derive(Default)]
struct Context<'a> {
    snapshots: Option<&'a mut Snapshots>,
    clips: Vec<usize>,
    next_clip: usize,
    computed: std::collections::HashMap<usize, (Instance, ComputedRect)>,
    scrolls: std::collections::HashMap<usize, (Instance, Vector2, Vector2, Vector2)>,
    lists: std::collections::HashMap<usize, (Instance, Vector2)>,
    grids: std::collections::HashMap<usize, (Instance, Vector2, Vector2, Vector2)>,
}

fn write_if<T: crate::instance::TrackedState>(instance: &Instance, differs: impl FnOnce(&T) -> bool, write: impl FnOnce(&mut T)) -> u64 {
    if instance.with_state(differs).unwrap_or(false) {
        instance.update_state(write);
        1
    } else {
        0
    }
}

impl Context<'_> {
    fn apply(self) -> u64 {
        let mut writes = 0;
        for (_, (instance, rect)) in self.computed {
            writes += write_if(&instance, |state: &GuiObjectState| state.computed != rect, |state: &mut GuiObjectState| state.computed = rect);
        }
        for (_, (instance, canvas, window, position)) in self.scrolls {
            writes += write_if(
                &instance,
                |state: &GuiObjectState| state.absolute_canvas_size != canvas || state.absolute_window_size != window || state.canvas_position != position,
                |state: &mut GuiObjectState| {
                    if state.absolute_canvas_size != canvas {
                        state.absolute_canvas_size = canvas;
                    }
                    if state.absolute_window_size != window {
                        state.absolute_window_size = window;
                    }
                    if state.canvas_position != position {
                        state.canvas_position = position;
                    }
                },
            );
        }
        for (_, (instance, content)) in self.lists {
            writes += write_if(&instance, |state: &UIListLayoutState| state.absolute_content_size != content, |state: &mut UIListLayoutState| state.absolute_content_size = content);
        }
        for (_, (instance, cell, count, content)) in self.grids {
            writes += write_if(
                &instance,
                |state: &UIGridLayoutState| state.absolute_cell_size != cell || state.absolute_cell_count != count || state.absolute_content_size != content,
                |state: &mut UIGridLayoutState| {
                    if state.absolute_cell_size != cell {
                        state.absolute_cell_size = cell;
                    }
                    if state.absolute_cell_count != count {
                        state.absolute_cell_count = count;
                    }
                    if state.absolute_content_size != content {
                        state.absolute_content_size = content;
                    }
                },
            );
        }
        writes
    }
}

fn vec(value: Vector2) -> Vec2 {
    Vec2::new(value.x, value.y)
}

fn resolve(udim: UDim, length: f32, scale: f32) -> f32 {
    udim.scale * length + udim.offset * scale
}

fn resolve2(udim: UDim2, container: Vec2, scale: f32) -> Vec2 {
    Vec2::new(resolve(udim.x, container.x, scale), resolve(udim.y, container.y, scale))
}

fn resolve_size(state: &GuiObjectState, container: Vec2, scale: f32) -> Vec2 {
    let basis = match state.size_constraint {
        SizeConstraint::RelativeXY => container,
        SizeConstraint::RelativeXX => Vec2::splat(container.x),
        SizeConstraint::RelativeYY => Vec2::splat(container.y),
    };
    resolve2(state.size, basis, scale)
}

fn constrain(mut size: Vec2, modifiers: &Modifiers) -> Vec2 {
    if let Some(constraint) = &modifiers.size_constraint {
        let min = vec(constraint.min_size);
        let max = vec(constraint.max_size).max(min);
        size = size.clamp(min, max);
    }
    if let Some(aspect) = &modifiers.aspect {
        let ratio = aspect.aspect_ratio.max(0.0001);
        size = match aspect.aspect_type {
            AspectType::FitWithinMaxSize => {
                if size.y <= 0.0 || size.x / size.y > ratio {
                    Vec2::new(size.y * ratio, size.y)
                } else {
                    Vec2::new(size.x, size.x / ratio)
                }
            }
            AspectType::ScaleWithParentSize => match aspect.dominant_axis {
                DominantAxis::Width => Vec2::new(size.x, size.x / ratio),
                DominantAxis::Height => Vec2::new(size.y * ratio, size.y),
            },
        };
    }
    size.max(Vec2::ZERO)
}

fn padding_rect(modifiers: &Modifiers, size: Vec2, scale: f32) -> (Vec2, Vec2) {
    match &modifiers.padding {
        Some(padding) => {
            let left = resolve(padding.left, size.x, scale);
            let right = resolve(padding.right, size.x, scale);
            let top = resolve(padding.top, size.y, scale);
            let bottom = resolve(padding.bottom, size.y, scale);
            (Vec2::new(left, top), (size - Vec2::new(left + right, top + bottom)).max(Vec2::ZERO))
        }
        None => (Vec2::ZERO, size),
    }
}

#[derive(Clone)]
struct Child {
    instance: Instance,
    revision: u64,
    kind: ElementKind,
    state: Arc<GuiObjectState>,
    modifiers: Arc<Modifiers>,
    order: usize,
}

fn children_of(instance: &Instance, context: &mut Context) -> Vec<Child> {
    instance
        .children()
        .into_iter()
        .enumerate()
        .filter_map(|(order, child)| {
            let kind = ElementKind::of(child.class_name())?;
            let (revision, state, modifiers) = match context.snapshots.as_deref_mut() {
                Some(snapshots) => snapshots.read(&child)?,
                None => {
                    let revision = child.revision();
                    let state = Arc::new(child.with_state(|state: &GuiObjectState| state.clone())?);
                    (revision, state, Arc::new(gather(&child)))
                }
            };
            Some(Child { instance: child, revision, kind, state, modifiers, order })
        })
        .collect()
}

fn sort_children(children: &mut [&Child], order: SortOrder) {
    match order {
        SortOrder::LayoutOrder => children.sort_by_key(|child| (child.state.layout_order, child.order)),
        SortOrder::Name => children.sort_by(|a, b| a.instance.name().cmp(&b.instance.name()).then(a.order.cmp(&b.order))),
        SortOrder::Custom => children.sort_by_key(|child| child.order),
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EditBasis {
    pub area: Vec2,
    pub size_basis: Vec2,
    pub parent_scale: f32,
    pub own_scale: f32,
}

fn modifier_scale(instance: &Instance) -> f32 {
    gather(instance).scale.map(|scale| scale.scale.max(0.0)).unwrap_or(1.0)
}

pub fn edit_basis(instance: &Instance) -> EditBasis {
    let parent = instance.parent();
    let mut parent_scale = 1.0;
    let mut cursor = parent.clone();
    while let Some(node) = cursor {
        let layer = node.with_state(|_: &LayerState| ()).is_some();
        if !layer && ElementKind::of(node.class_name()).is_none() {
            break;
        }
        parent_scale *= modifier_scale(&node);
        if layer {
            break;
        }
        cursor = node.parent();
    }
    let area = parent
        .as_ref()
        .and_then(|parent| {
            let rect = crate::instance::gui::computed_rect(parent)?;
            Some(padding_rect(&gather(parent), Vec2::new(rect.size.x, rect.size.y), parent_scale).1)
        })
        .unwrap_or(Vec2::ONE);
    let size_basis = match instance.with_state(|state: &GuiObjectState| state.size_constraint).unwrap_or(SizeConstraint::RelativeXY) {
        SizeConstraint::RelativeXY => area,
        SizeConstraint::RelativeXX => Vec2::splat(area.x),
        SizeConstraint::RelativeYY => Vec2::splat(area.y),
    };
    EditBasis { area, size_basis, parent_scale, own_scale: modifier_scale(instance) }
}

fn own_scale(child: &Child) -> f32 {
    child.modifiers.scale.as_ref().map(|scale| scale.scale.max(0.0)).unwrap_or(1.0)
}

fn base_size(child: &Child, container: Vec2, scale: f32) -> Vec2 {
    constrain(resolve_size(&child.state, container, scale), &child.modifiers) * own_scale(child)
}

fn axis_alignment(alignment: f32, free: f32) -> f32 {
    free.max(0.0) * alignment
}

fn horizontal_factor(alignment: HorizontalAlignment) -> f32 {
    match alignment {
        HorizontalAlignment::Left => 0.0,
        HorizontalAlignment::Center => 0.5,
        HorizontalAlignment::Right => 1.0,
    }
}

fn vertical_factor(alignment: VerticalAlignment) -> f32 {
    match alignment {
        VerticalAlignment::Top => 0.0,
        VerticalAlignment::Center => 0.5,
        VerticalAlignment::Bottom => 1.0,
    }
}

struct Placement {
    position: Vec2,
    size: Vec2,
}

fn list_placements(children: &[&Child], list: &UIListLayoutState, area: Vec2, scale: f32, measure: &mut dyn FnMut(&Child, Vec2) -> Vec2) -> (Vec<Placement>, Vec2) {
    let vertical = list.fill_direction == FillDirection::Vertical;
    let main = |value: Vec2| if vertical { value.y } else { value.x };
    let cross = |value: Vec2| if vertical { value.x } else { value.y };
    let compose = |main: f32, cross: f32| if vertical { Vec2::new(cross, main) } else { Vec2::new(main, cross) };
    let gap = resolve(list.padding, main(area), scale);
    let area_main = main(area);
    let area_cross = cross(area);
    let sizes: Vec<Vec2> = children.iter().map(|child| measure(child, base_size(child, area, scale))).collect();
    let mut lines: Vec<Vec<usize>> = vec![Vec::new()];
    let mut used = 0.0;
    for (index, size) in sizes.iter().enumerate() {
        let line = lines.last_mut().expect("at least one line");
        let extra = if line.is_empty() { main(*size) } else { gap + main(*size) };
        if list.wraps && !line.is_empty() && used + extra > area_main + 0.01 {
            lines.push(vec![index]);
            used = main(*size);
        } else {
            line.push(index);
            used += extra;
        }
    }
    let (main_flex, cross_flex) = if vertical { (list.vertical_flex, list.horizontal_flex) } else { (list.horizontal_flex, list.vertical_flex) };
    let main_alignment = if vertical { vertical_factor(list.vertical_alignment) } else { horizontal_factor(list.horizontal_alignment) };
    let cross_alignment = if vertical { horizontal_factor(list.horizontal_alignment) } else { vertical_factor(list.vertical_alignment) };
    let line_alignment = match list.item_line_alignment {
        ItemLineAlignment::Automatic => None,
        ItemLineAlignment::Start => Some(0.0),
        ItemLineAlignment::Center => Some(0.5),
        ItemLineAlignment::End => Some(1.0),
        ItemLineAlignment::Stretch => Some(-1.0),
    };
    let mut placements: Vec<Option<Placement>> = (0..children.len()).map(|_| None).collect();
    let line_cross: Vec<f32> = lines.iter().map(|line| line.iter().map(|index| cross(sizes[*index])).fold(0.0, f32::max)).collect();
    let total_cross: f32 = line_cross.iter().sum::<f32>() + gap * (lines.len().saturating_sub(1)) as f32;
    let mut cross_cursor = if lines.len() > 1 || list.wraps { axis_alignment(cross_alignment, area_cross - total_cross) } else { 0.0 };
    let mut content = Vec2::ZERO;
    for (line_index, line) in lines.iter().enumerate() {
        let mut line_sizes: Vec<Vec2> = line.iter().map(|index| sizes[*index]).collect();
        let natural: f32 = line_sizes.iter().map(|size| main(*size)).sum::<f32>() + gap * line.len().saturating_sub(1) as f32;
        let free = area_main - natural;
        let mut spacing = gap;
        let mut start = 0.0;
        match main_flex {
            UIFlexAlignment::Fill if free > 0.0 && !line.is_empty() => {
                let grow = free / line.len() as f32;
                for size in &mut line_sizes {
                    *size = compose(main(*size) + grow, cross(*size));
                }
            }
            UIFlexAlignment::SpaceBetween if line.len() > 1 && free > 0.0 => spacing = gap + free / (line.len() - 1) as f32,
            UIFlexAlignment::SpaceAround if free > 0.0 && !line.is_empty() => {
                let share = free / line.len() as f32;
                spacing = gap + share;
                start = share / 2.0;
            }
            UIFlexAlignment::SpaceEvenly if free > 0.0 && !line.is_empty() => {
                let share = free / (line.len() + 1) as f32;
                spacing = gap + share;
                start = share;
            }
            _ => start = axis_alignment(main_alignment, free),
        }
        let this_cross = if lines.len() > 1 || list.wraps { line_cross[line_index] } else { area_cross };
        let mut cursor = start;
        for (slot, index) in line.iter().enumerate() {
            let mut size = line_sizes[slot];
            let stretch = cross_flex == UIFlexAlignment::Fill || line_alignment == Some(-1.0);
            if stretch {
                size = compose(main(size), this_cross);
            }
            let factor = match line_alignment {
                Some(value) if value >= 0.0 => value,
                _ => cross_alignment,
            };
            let offset = if stretch { 0.0 } else { axis_alignment(factor, this_cross - cross(size)) };
            let position = compose(cursor, cross_cursor + offset);
            content = content.max(position + size);
            placements[*index] = Some(Placement { position, size });
            cursor += main(size) + spacing;
        }
        cross_cursor += line_cross[line_index] + gap;
    }
    let absolute = compose(
        lines.iter().map(|line| line.iter().map(|index| main(sizes[*index])).sum::<f32>() + gap * line.len().saturating_sub(1) as f32).fold(0.0, f32::max),
        total_cross,
    );
    (placements.into_iter().map(|placement| placement.unwrap_or(Placement { position: Vec2::ZERO, size: Vec2::ZERO })).collect(), absolute.max(Vec2::ZERO))
}

fn grid_placements(children: &[&Child], grid: &UIGridLayoutState, area: Vec2, scale: f32) -> (Vec<Placement>, Vec2, Vec2, Vec2) {
    let cell = resolve2(grid.cell_size, area, scale).max(Vec2::ZERO);
    let gap = resolve2(grid.cell_padding, area, scale);
    let horizontal = grid.fill_direction == FillDirection::Horizontal;
    let along = if horizontal { area.x } else { area.y };
    let step = if horizontal { cell.x + gap.x } else { cell.y + gap.y };
    let fit = if step > 0.0 { ((along + if horizontal { gap.x } else { gap.y }) / step).floor().max(1.0) as usize } else { 1 };
    let per_line = if grid.fill_direction_max_cells > 0 { fit.min(grid.fill_direction_max_cells as usize).max(1) } else { fit };
    let count = children.len();
    let lines = count.div_ceil(per_line.max(1));
    let columns = if horizontal { per_line.min(count.max(1)) } else { lines.max(1) };
    let rows = if horizontal { lines.max(1) } else { per_line.min(count.max(1)) };
    let content = Vec2::new(
        columns as f32 * cell.x + columns.saturating_sub(1) as f32 * gap.x,
        rows as f32 * cell.y + rows.saturating_sub(1) as f32 * gap.y,
    );
    let origin = Vec2::new(
        axis_alignment(horizontal_factor(grid.horizontal_alignment), area.x - content.x),
        axis_alignment(vertical_factor(grid.vertical_alignment), area.y - content.y),
    );
    let placements = (0..count)
        .map(|index| {
            let (line, slot) = (index / per_line.max(1), index % per_line.max(1));
            let (mut column, mut row) = if horizontal { (slot, line) } else { (line, slot) };
            if matches!(grid.start_corner, StartCorner::TopRight | StartCorner::BottomRight) {
                column = columns.saturating_sub(1).saturating_sub(column);
            }
            if matches!(grid.start_corner, StartCorner::BottomLeft | StartCorner::BottomRight) {
                row = rows.saturating_sub(1).saturating_sub(row);
            }
            let position = origin + Vec2::new(column as f32 * (cell.x + gap.x), row as f32 * (cell.y + gap.y));
            Placement { position, size: constrain(cell, &children[index].modifiers) }
        })
        .collect();
    (placements, cell, Vec2::new(columns as f32, rows as f32), content)
}

fn place_transform(parent: Affine2, local: Vec2, size: Vec2, rotation: f32) -> Affine2 {
    parent * Affine2::from_translation(local + size / 2.0) * Affine2::from_angle(rotation.to_radians()) * Affine2::from_translation(-size / 2.0)
}

#[allow(clippy::too_many_arguments)]
fn layout_children(
    container: &Instance,
    container_modifiers: &Modifiers,
    container_absolute: Vec2,
    canvas_origin: Vec2,
    canvas_size: Vec2,
    rotation: f32,
    scale: f32,
    transform: Affine2,
    context: &mut Context,
) -> (Vec<LayoutNode>, Vec2) {
    let children = children_of(container, context);
    if children.is_empty() {
        return (Vec::new(), Vec2::ZERO);
    }
    let (padding_offset, area) = padding_rect(container_modifiers, canvas_size, scale);
    let area_origin = canvas_origin + padding_offset;
    let mut placements: Vec<Option<Placement>> = (0..children.len()).map(|_| None).collect();
    let mut layout_content = None;
    if let Some((layout, list)) = &container_modifiers.list {
        let mut visible: Vec<&Child> = children.iter().filter(|child| child.state.visible).collect();
        sort_children(&mut visible, list.sort_order);
        let mut measure = |child: &Child, size: Vec2| {
            if child.state.automatic_size == AutomaticSize::None {
                return size;
            }
            let mut scratch = Context { next_clip: context.next_clip, ..Context::default() };
            layout_element(child.clone(), Vec2::ZERO, size, Vec2::ZERO, rotation, scale * own_scale(child), transform, &mut scratch).size
        };
        let (found, content) = list_placements(&visible, list, area, scale, &mut measure);
        for (child, placement) in visible.iter().zip(found) {
            let index = children.iter().position(|candidate| std::ptr::eq(candidate, *child)).expect("child comes from the list");
            placements[index] = Some(placement);
        }
        context.lists.insert(layout.ptr_id(), (layout.clone(), Vector2::new(content.x, content.y)));
        layout_content = Some(content);
    } else if let Some((layout, grid)) = &container_modifiers.grid {
        let mut visible: Vec<&Child> = children.iter().filter(|child| child.state.visible).collect();
        sort_children(&mut visible, grid.sort_order);
        let (found, cell, count, content) = grid_placements(&visible, grid, area, scale);
        for (child, placement) in visible.iter().zip(found) {
            let index = children.iter().position(|candidate| std::ptr::eq(candidate, *child)).expect("child comes from the grid");
            placements[index] = Some(placement);
        }
        context.grids.insert(
            layout.ptr_id(),
            (layout.clone(), Vector2::new(cell.x, cell.y), Vector2::new(count.x, count.y), Vector2::new(content.x, content.y)),
        );
        layout_content = Some(content);
    }
    let mut nodes = Vec::with_capacity(children.len());
    let mut extent = layout_content.map(|content| padding_offset + content).unwrap_or(Vec2::ZERO);
    for (index, child) in children.into_iter().enumerate() {
        let (local_in_area, size) = match placements[index].take() {
            Some(placement) => (placement.position, placement.size),
            None => {
                let size = base_size(&child, area, scale);
                let position = resolve2(child.state.position, area, scale) - vec(child.state.anchor_point) * size;
                (position, size)
            }
        };
        let child_scale = scale * own_scale(&child);
        let node = layout_element(child, area_origin + local_in_area, size, container_absolute, rotation, child_scale, transform, context);
        if node.state.visible {
            let relative = node.local - canvas_origin;
            extent = extent.max(relative + node.size);
        }
        nodes.push(node);
    }
    (nodes, extent)
}

#[allow(clippy::too_many_arguments)]
fn layout_element(
    child: Child,
    local: Vec2,
    mut size: Vec2,
    parent_absolute: Vec2,
    parent_rotation: f32,
    scale: f32,
    parent_transform: Affine2,
    context: &mut Context,
) -> LayoutNode {
    let Child { instance, revision, kind, state, modifiers, .. } = child;
    let rotation = parent_rotation + state.rotation;
    let automatic = state.automatic_size;
    let mut grown = false;
    if automatic != AutomaticSize::None && kind == ElementKind::Text {
        let (_, inner) = padding_rect(&modifiers, size, scale);
        size = grow(size, vec(state.text_bounds) + (size - inner), automatic);
    }
    let mut result = layout_contents(&instance, kind, &state, &modifiers, local, size, parent_absolute, rotation, scale, parent_transform, context);
    if automatic != AutomaticSize::None && kind != ElementKind::Scrolling {
        let (_, inner) = padding_rect(&modifiers, size, scale);
        let needed = result.extent + (size - inner) - padding_rect(&modifiers, size, scale).0;
        let wanted = grow(size, needed.max(Vec2::ZERO), automatic);
        if wanted != size {
            size = wanted;
            grown = true;
        }
    }
    if grown {
        result = layout_contents(&instance, kind, &state, &modifiers, local, size, parent_absolute, rotation, scale, parent_transform, context);
    }
    let absolute = ComputedRect { position: Vector2::new(parent_absolute.x + local.x, parent_absolute.y + local.y), size: Vector2::new(size.x, size.y), rotation };
    context.computed.insert(instance.ptr_id(), (instance.clone(), absolute));
    LayoutNode {
        clip_id: result.clip_id,
        clips: result.clips,
        instance,
        revision,
        kind,
        state,
        modifiers,
        local,
        size,
        absolute,
        scale,
        transform: result.transform,
        clipped_by: result.clipped_by,
        scroll: result.scroll,
        children: result.children,
    }
}

fn grow(size: Vec2, needed: Vec2, automatic: AutomaticSize) -> Vec2 {
    match automatic {
        AutomaticSize::None => size,
        AutomaticSize::X => Vec2::new(size.x.max(needed.x), size.y),
        AutomaticSize::Y => Vec2::new(size.x, size.y.max(needed.y)),
        AutomaticSize::XY => size.max(needed),
    }
}

struct Contents {
    clip_id: usize,
    clips: bool,
    children: Vec<LayoutNode>,
    extent: Vec2,
    transform: Affine2,
    clipped_by: Vec<usize>,
    scroll: Option<ScrollInfo>,
}

#[allow(clippy::too_many_arguments)]
fn layout_contents(
    instance: &Instance,
    kind: ElementKind,
    state: &GuiObjectState,
    modifiers: &Modifiers,
    local: Vec2,
    size: Vec2,
    parent_absolute: Vec2,
    rotation: f32,
    scale: f32,
    parent_transform: Affine2,
    context: &mut Context,
) -> Contents {
    let absolute = parent_absolute + local;
    let transform = place_transform(parent_transform, local, size, state.rotation);
    let clipped_by = context.clips.clone();
    let clips = state.clips_descendants || matches!(kind, ElementKind::Scrolling | ElementKind::Canvas);
    let clip_id = context.next_clip;
    context.next_clip += 1;
    if clips {
        context.clips.push(clip_id);
    }
    let mut scroll = None;
    let (children, extent) = if kind == ElementKind::Scrolling {
        let thickness = state.scroll_bar_thickness as f32 * scale;
        let mut window = size;
        let mut canvas = resolve2(state.canvas_size, window, scale).max(Vec2::ZERO);
        let allows = |direction: ScrollingDirection, axis_x: bool| match direction {
            ScrollingDirection::XY => true,
            ScrollingDirection::X => axis_x,
            ScrollingDirection::Y => !axis_x,
        };
        let mut vertical_bar = canvas.y > window.y + 0.5 && allows(state.scrolling_direction, false);
        let mut horizontal_bar = canvas.x > window.x + 0.5 && allows(state.scrolling_direction, true);
        let inset = |mode: ScrollBarInset, shown: bool| match mode {
            ScrollBarInset::None => false,
            ScrollBarInset::ScrollBar => shown,
            ScrollBarInset::Always => true,
        };
        if inset(state.vertical_scroll_bar_inset, vertical_bar) {
            window.x = (window.x - thickness).max(0.0);
        }
        if inset(state.horizontal_scroll_bar_inset, horizontal_bar) {
            window.y = (window.y - thickness).max(0.0);
        }
        canvas = resolve2(state.canvas_size, window, scale).max(Vec2::ZERO);
        let first_position = vec(state.canvas_position);
        let (mut children, mut extent) =
            layout_children(instance, modifiers, absolute, -first_position, canvas.max(window), rotation, scale, transform, context);
        if state.automatic_canvas_size != AutomaticSize::None {
            let grown = grow(canvas, extent, state.automatic_canvas_size);
            if grown != canvas {
                canvas = grown;
            }
        }
        let max_position = (canvas - window).max(Vec2::ZERO);
        let position = first_position.clamp(Vec2::ZERO, max_position);
        vertical_bar = canvas.y > window.y + 0.5 && allows(state.scrolling_direction, false);
        horizontal_bar = canvas.x > window.x + 0.5 && allows(state.scrolling_direction, true);
        if position != first_position || state.automatic_canvas_size != AutomaticSize::None {
            context.next_clip = clip_id + 1;
            context.clips.truncate(clipped_by.len());
            if clips {
                context.clips.push(clip_id);
            }
            (children, extent) = layout_children(instance, modifiers, absolute, -position, canvas.max(window), rotation, scale, transform, context);
        }
        let canvas_v = Vector2::new(canvas.x, canvas.y);
        let window_v = Vector2::new(window.x, window.y);
        let position_v = Vector2::new(position.x, position.y);
        context.scrolls.insert(instance.ptr_id(), (instance.clone(), canvas_v, window_v, position_v));
        scroll = Some(ScrollInfo { canvas, window, position, vertical_bar, horizontal_bar });
        (children, extent)
    } else {
        layout_children(instance, modifiers, absolute, Vec2::ZERO, size, rotation, scale, transform, context)
    };
    if clips {
        context.clips.pop();
    }
    Contents { clip_id, clips, children, extent, transform, clipped_by, scroll }
}

pub fn layout_layer(layer: &Instance, size: Vec2, origin: Affine2) -> Option<LayoutTree> {
    layout_layer_counted(layer, size, origin, &mut Snapshots::default()).map(|(tree, _)| tree)
}

pub fn layout_layer_counted(layer: &Instance, size: Vec2, origin: Affine2, snapshots: &mut Snapshots) -> Option<(LayoutTree, u64)> {
    let state = layer.with_state(|state: &LayerState| state.clone())?;
    let modifiers = gather(layer);
    let scale = modifiers.scale.as_ref().map(|scale| scale.scale.max(0.0)).unwrap_or(1.0);
    snapshots.begin();
    let mut context = Context { snapshots: Some(&mut *snapshots), ..Context::default() };
    let (children, _) = layout_children(layer, &modifiers, Vec2::ZERO, Vec2::ZERO, size, 0.0, scale, origin, &mut context);
    context.snapshots = None;
    let mut writes = context.apply();
    snapshots.finish();
    let computed = ComputedRect { position: Vector2::ZERO, size: Vector2::new(size.x, size.y), rotation: 0.0 };
    if state.computed != computed {
        layer.update_state(|current: &mut LayerState| current.computed = computed);
        writes += 1;
    }
    Some((LayoutTree { layer: layer.clone(), state, modifiers, size, children }, writes))
}

pub fn retransform(nodes: &mut [LayoutNode], parent: Affine2) {
    for node in nodes {
        node.transform = place_transform(parent, node.local, node.size, node.state.rotation);
        let transform = node.transform;
        retransform(&mut node.children, transform);
    }
}

pub fn layout_detached(object: &Instance, size: Vec2) -> Option<LayoutTree> {
    let kind = ElementKind::of(object.class_name())?;
    let revision = object.revision();
    let state = Arc::new(object.with_state(|state: &GuiObjectState| state.clone())?);
    let child = Child { instance: object.clone(), revision, kind, state, modifiers: Arc::new(gather(object)), order: 0 };
    let mut context = Context::default();
    let base = base_size(&child, size, 1.0);
    let position = resolve2(child.state.position, size, 1.0) - vec(child.state.anchor_point) * base;
    let node = layout_element(child, position, base, Vec2::ZERO, 0.0, own_scale_detached(object), Affine2::IDENTITY, &mut context);
    context.apply();
    Some(LayoutTree { layer: object.clone(), state: LayerState::default(), modifiers: Modifiers::default(), size, children: vec![node] })
}

fn own_scale_detached(object: &Instance) -> f32 {
    gather(object).scale.map(|scale| scale.scale.max(0.0)).unwrap_or(1.0)
}

pub fn draw_order(tree: &LayoutTree) -> Vec<&LayoutNode> {
    let mut ordered = Vec::new();
    match tree.state.z_index_behavior {
        ZIndexBehavior::Sibling => {
            fn visit<'a>(nodes: &'a [LayoutNode], out: &mut Vec<&'a LayoutNode>) {
                let mut sorted: Vec<&LayoutNode> = nodes.iter().filter(|node| node.state.visible).collect();
                sorted.sort_by_key(|node| node.state.z_index);
                for node in sorted {
                    out.push(node);
                    visit(&node.children, out);
                }
            }
            visit(&tree.children, &mut ordered);
        }
        ZIndexBehavior::Global => {
            fn visit<'a>(nodes: &'a [LayoutNode], out: &mut Vec<&'a LayoutNode>) {
                for node in nodes.iter().filter(|node| node.state.visible) {
                    out.push(node);
                    visit(&node.children, out);
                }
            }
            visit(&tree.children, &mut ordered);
            ordered.sort_by_key(|node| node.state.z_index);
        }
    }
    ordered
}

pub fn contains(node: &LayoutNode, point: Vec2) -> bool {
    let local = node.transform.inverse().transform_point2(point);
    local.x >= 0.0 && local.y >= 0.0 && local.x <= node.size.x && local.y <= node.size.y
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::datatypes::UDim2;
    use crate::instance::Variant;

    fn frame(parent: &Instance, size: UDim2) -> Instance {
        let frame = Instance::new("Frame").unwrap();
        frame.set_property("Size", Variant::UDim2(size)).unwrap();
        frame.set_parent(Some(parent)).unwrap();
        frame
    }

    #[test]
    fn layout_resolves_udims_anchor_padding_and_lists() {
        let gui = Instance::new("ScreenGui").unwrap();
        let panel = frame(&gui, UDim2::from_components(0.5, 0.0, 0.0, 200.0));
        panel.set_property("Position", Variant::UDim2(UDim2::from_scale(0.5, 0.5))).unwrap();
        panel.set_property("AnchorPoint", Variant::Vector2(Vector2::new(0.5, 0.5))).unwrap();
        let padding = Instance::new("UIPadding").unwrap();
        padding.set_property("PaddingLeft", Variant::UDim(UDim::new(0.0, 10.0))).unwrap();
        padding.set_property("PaddingTop", Variant::UDim(UDim::new(0.0, 10.0))).unwrap();
        padding.set_parent(Some(&panel)).unwrap();
        let list = Instance::new("UIListLayout").unwrap();
        list.set_property("Padding", Variant::UDim(UDim::new(0.0, 5.0))).unwrap();
        list.set_parent(Some(&panel)).unwrap();
        let first = frame(&panel, UDim2::from_offset(50.0, 20.0));
        let second = frame(&panel, UDim2::from_offset(60.0, 30.0));
        first.set_property("LayoutOrder", Variant::Number(2.0)).unwrap();
        let tree = layout_layer(&gui, Vec2::new(800.0, 600.0), Affine2::IDENTITY).unwrap();
        assert_eq!(tree.children.len(), 1);
        assert_eq!(panel.get_property("AbsoluteSize").unwrap(), Variant::Vector2(Vector2::new(400.0, 200.0)));
        assert_eq!(panel.get_property("AbsolutePosition").unwrap(), Variant::Vector2(Vector2::new(200.0, 200.0)));
        assert_eq!(second.get_property("AbsolutePosition").unwrap(), Variant::Vector2(Vector2::new(210.0, 210.0)));
        assert_eq!(first.get_property("AbsolutePosition").unwrap(), Variant::Vector2(Vector2::new(210.0, 245.0)));
        assert_eq!(list.get_property("AbsoluteContentSize").unwrap(), Variant::Vector2(Vector2::new(60.0, 55.0)));
        let order = draw_order(&tree);
        assert_eq!(order.len(), 3);
        assert!(contains(order[0], Vec2::new(300.0, 300.0)));
        assert!(!contains(order[0], Vec2::new(100.0, 300.0)));
    }

    #[test]
    fn layout_writes_back_only_changed_absolute_values() {
        let gui = Instance::new("ScreenGui").unwrap();
        let holder = frame(&gui, UDim2::from_offset(300.0, 200.0));
        holder.set_property("Visible", Variant::Bool(false)).unwrap();
        let inner = frame(&holder, UDim2::from_offset(40.0, 20.0));
        let mut snapshots = Snapshots::default();
        let size = Vec2::new(800.0, 600.0);
        let (_, first) = layout_layer_counted(&gui, size, Affine2::IDENTITY, &mut snapshots).unwrap();
        assert!(first >= 2);
        assert_eq!(inner.get_property("AbsoluteSize").unwrap(), Variant::Vector2(Vector2::new(40.0, 20.0)), "hidden subtrees keep their Absolute values");
        let revisions = (holder.revision(), inner.revision());
        let (_, again) = layout_layer_counted(&gui, size, Affine2::IDENTITY, &mut snapshots).unwrap();
        assert_eq!(again, 0);
        assert_eq!((holder.revision(), inner.revision()), revisions, "unchanged values are not written again");
        holder.set_property("Position", Variant::UDim2(UDim2::from_offset(10.0, 5.0))).unwrap();
        let (tree, moved) = layout_layer_counted(&gui, size, Affine2::IDENTITY, &mut snapshots).unwrap();
        assert_eq!(moved, 2);
        assert_eq!(inner.get_property("AbsolutePosition").unwrap(), Variant::Vector2(Vector2::new(10.0, 5.0)));
        assert_eq!(tree.children[0].children[0].absolute.position, Vector2::new(10.0, 5.0));
        holder.set_property("Visible", Variant::Bool(true)).unwrap();
        let (tree, shown) = layout_layer_counted(&gui, size, Affine2::IDENTITY, &mut snapshots).unwrap();
        assert_eq!(shown, 0);
        assert!(tree.children[0].state.visible);
    }
}
