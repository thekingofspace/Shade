use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use bevy::math::{Affine2, Rot2};
use bevy::prelude::*;
use bevy::sprite::{BorderRect, SliceScaleMode, TextureSlicer};
use bevy::text::{FontSource, FontStyle as BevyFontStyle, FontWeight as BevyFontWeight, Justify, LineBreak, LineHeight, Strikethrough, TextLayoutInfo, Underline};
use bevy::ui::widget::NodeImageMode;
use bevy::ui::{BackgroundGradient, ColorStop, Gradient, InterpolationColorSpace, LinearGradient, OverflowAxis, UiTargetCamera};
use crossbeam_channel::{Receiver, Sender, unbounded};

use super::textures::{TextureCache, TextureKey};
use super::{ActiveGame, GameCamera};
use crate::datatypes::{Color3, UDim, Vector2};
use crate::enums::{
    ShadeEnum, ApplyStrokeMode, BorderMode, BorderStrokePosition, FontStyle, FontWeight, ResamplerMode, ScaleType, StrokeSizingMode, TextTruncate,
    TextXAlignment, TextYAlignment, VerticalScrollBarPosition, ZIndexBehavior,
};
use crate::gui::input::HitEntry;
use crate::gui::layout::{self, ElementKind, LayoutNode, LayoutTree};
use crate::gui::text::{TextRun, runs_for};
use crate::instance::Instance;
use crate::instance::gui::{GuiObjectState, LayerState, UIGradientState, UIStrokeState};
use crate::scene::{ActiveProject, SceneDirector};

const DECOR_Z: i32 = -2_000_000_000;
const OVERLAY_Z: i32 = 2_000_000_000;
const MAX_LOCAL_Z: i32 = 1_000_000;
const MAX_DISPLAY_ORDER: i32 = 100;
const DISPLAY_STEP: i32 = 10_000_000;
const TRANSITION_ORDER: i32 = 150;
const TEXT_SCALED_MAX: f32 = 100.0;
const ELLIPSIS: &str = "...";

#[derive(Component)]
pub struct GuiVisual;

enum FontSlot {
    Loading,
    Ready(Handle<Font>),
    Failed,
}

#[derive(Resource)]
pub struct GuiFonts {
    regular: Handle<Font>,
    bold: Handle<Font>,
    italic: Handle<Font>,
    bold_italic: Handle<Font>,
    custom: HashMap<PathBuf, FontSlot>,
    used: HashMap<PathBuf, u64>,
    frame: u64,
    revision: u64,
    sender: Sender<(PathBuf, Result<Vec<u8>, String>)>,
    receiver: Receiver<(PathBuf, Result<Vec<u8>, String>)>,
}

const FONT_EVICT_FRAMES: u64 = 1200;

impl FromWorld for GuiFonts {
    fn from_world(world: &mut World) -> Self {
        let mut fonts = world.resource_mut::<Assets<Font>>();
        let mut load = |bytes: &'static [u8]| fonts.add(Font::from_bytes(bytes.to_vec()));
        let regular = load(crate::gui::text::NOTO_SANS_REGULAR);
        let bold = load(crate::gui::text::NOTO_SANS_BOLD);
        let italic = load(include_bytes!("../../assets/fonts/NotoSans-Italic.ttf"));
        let bold_italic = load(include_bytes!("../../assets/fonts/NotoSans-BoldItalic.ttf"));
        let (sender, receiver) = unbounded();
        Self { regular, bold, italic, bold_italic, custom: HashMap::new(), used: HashMap::new(), frame: 0, revision: 0, sender, receiver }
    }
}

impl GuiFonts {
    fn sweep(&mut self) {
        self.frame += 1;
        if self.frame % 60 != 0 {
            return;
        }
        let frame = self.frame;
        let used = &mut self.used;
        used.retain(|_, last| frame.saturating_sub(*last) < FONT_EVICT_FRAMES);
        let before = self.custom.len();
        self.custom.retain(|path, slot| matches!(slot, FontSlot::Loading) || used.contains_key(path));
        if self.custom.len() != before {
            self.revision += 1;
        }
        crate::memory::shrink_map(&mut self.custom);
    }

    pub fn resident(&self) -> usize {
        self.custom.len()
    }

    fn poll(&mut self, assets: &mut Assets<Font>) {
        for (path, result) in self.receiver.try_iter().collect::<Vec<_>>() {
            let slot = match result {
                Ok(bytes) => FontSlot::Ready(assets.add(Font::from_bytes(bytes))),
                Err(message) => {
                    bevy::log::warn!("font failed to load: {message}");
                    FontSlot::Failed
                }
            };
            self.custom.insert(path, slot);
            self.revision += 1;
        }
    }

    pub(crate) fn default_face(&self, bold: bool, italic: bool) -> Handle<Font> {
        match (bold, italic) {
            (false, false) => self.regular.clone(),
            (true, false) => self.bold.clone(),
            (false, true) => self.italic.clone(),
            (true, true) => self.bold_italic.clone(),
        }
    }

    pub(crate) fn prepare(&mut self, root: Option<&Path>, face: &str) -> crate::preload::ItemState {
        let face = face.trim();
        if face.is_empty() {
            return crate::preload::ItemState::Ready;
        }
        let Some(root) = root else {
            return crate::preload::ItemState::Failed;
        };
        let _ = self.face(Some(root), face, false, false);
        match self.custom.get(&root.join(face)) {
            Some(FontSlot::Ready(_)) => crate::preload::ItemState::Ready,
            Some(FontSlot::Failed) => crate::preload::ItemState::Failed,
            _ => crate::preload::ItemState::Pending,
        }
    }

    fn face(&mut self, root: Option<&Path>, face: &str, bold: bool, italic: bool) -> Handle<Font> {
        let face = face.trim();
        let (Some(root), false) = (root, face.is_empty()) else {
            return self.default_face(bold, italic);
        };
        let path = root.join(face);
        match self.used.get_mut(&path) {
            Some(last) => *last = self.frame,
            None => {
                self.used.insert(path.clone(), self.frame);
            }
        }
        match self.custom.get(&path) {
            Some(FontSlot::Ready(handle)) => return handle.clone(),
            Some(FontSlot::Loading | FontSlot::Failed) => return self.default_face(bold, italic),
            None => {}
        }
        self.custom.insert(path.clone(), FontSlot::Loading);
        let sender = self.sender.clone();
        crate::tasks::spawn_blocking(move || {
            let result = crate::pack::read(&path).map_err(|error| format!("{}: {error}", path.display()));
            let _ = sender.send((path, result));
        });
        self.default_face(bold, italic)
    }
}

#[derive(Clone, Copy, PartialEq)]
struct Tint {
    color: Color3,
    alpha: f32,
}

impl Tint {
    const NONE: Self = Self { color: Color3::WHITE, alpha: 1.0 };

    fn apply(self, color: Color3, transparency: f32) -> Color {
        Color::srgba(color.r * self.color.r, color.g * self.color.g, color.b * self.color.b, ((1.0 - transparency) * self.alpha).clamp(0.0, 1.0))
    }

    fn then(self, color: Color3, transparency: f32) -> Self {
        Self {
            color: Color3::new(self.color.r * color.r, self.color.g * color.g, self.color.b * color.b),
            alpha: self.alpha * (1.0 - transparency).clamp(0.0, 1.0),
        }
    }
}

#[derive(Clone, PartialEq)]
struct ElementLook {
    node: Node,
    background: Color,
    gradient: Option<Vec<(Color, f32)>>,
    gradient_angle: f32,
    outline: Option<(f32, f32, Color)>,
    rotation: f32,
    local_z: Option<i32>,
    global_z: Option<i32>,
    visible: bool,
}

#[derive(Clone, PartialEq)]
struct RunLook {
    text: String,
    font: Handle<Font>,
    size: f32,
    color: Color,
    underline: bool,
    strikethrough: bool,
}

#[derive(Clone, PartialEq)]
struct TextLook {
    node: Node,
    runs: Vec<RunLook>,
    justify: Justify,
    linebreak: LineBreak,
    line_height: f32,
    weight: u16,
    italic: bool,
}

struct TextLayer {
    wrapper: Entity,
    text: Entity,
    spans: Vec<Entity>,
    look: Option<TextLook>,
}

#[derive(Clone, PartialEq)]
struct ImageLook {
    node: Node,
    image: Handle<Image>,
    color: Color,
    rect: Option<Rect>,
    mode: NodeImageMode,
}

#[derive(Clone, PartialEq)]
struct BarLook {
    node: Node,
    color: Color,
    visible: bool,
}

#[derive(Clone, PartialEq)]
struct TextKey {
    runs: Vec<TextRun>,
    wrapped: bool,
    face: String,
    bounds: (i32, i32),
}

#[derive(Clone, Default, PartialEq)]
struct TextFitting {
    key: Option<TextKey>,
    area: Vec2,
    ceiling: f32,
    size: f32,
    low: f32,
    high: f32,
    settled: bool,
    truncated: Option<String>,
}

#[derive(Clone, PartialEq)]
struct OverlayLook {
    node: Node,
    shader: u64,
    uniform: super::shad::ShadUniform,
    textures: [Option<Handle<Image>>; 4],
    visible: bool,
}

struct Overlay {
    entity: Entity,
    material: Handle<super::shad::ShadUiMaterial>,
    look: Option<OverlayLook>,
}

#[derive(Clone, PartialEq)]
struct NodeKey {
    revision: u64,
    modifiers: u64,
    kind: ElementKind,
    local: Vec2,
    size: Vec2,
    scale: f32,
    clips: bool,
    scroll: Option<layout::ScrollInfo>,
    tint: Tint,
    zs: (Option<i32>, Option<i32>),
    parent: Entity,
    hidden: bool,
    measured: Option<Vec2>,
    textures: u64,
    fonts: u64,
    generation: u64,
}

struct Element {
    overlays: HashMap<usize, Overlay>,
    seen: u64,
    key: Option<NodeKey>,
    texture: Option<TextureKey>,
    font: Option<String>,
    pending: bool,
    entity: Entity,
    parent: Option<Entity>,
    look: Option<ElementLook>,
    image: Option<(Entity, Option<ImageLook>)>,
    texts: Vec<TextLayer>,
    fitting: TextFitting,
    bars: Option<([Entity; 2], [Option<BarLook>; 2])>,
}

struct Root {
    entity: Entity,
    look: Option<(Node, i32, Entity, UiTransform)>,
}

#[derive(Clone, Copy, PartialEq)]
struct Stamp {
    size: Vec2,
    subtree: u64,
    revisions: u64,
}

#[derive(Clone, Copy, PartialEq)]
struct SyncKey {
    display: i32,
    target: Entity,
    textures: u64,
    fonts: u64,
}

#[derive(Default)]
struct TreeCache {
    instances: Vec<Instance>,
    snapshots: layout::Snapshots,
    subtree: Option<u64>,
    stamp: Option<Stamp>,
    placement: Affine2,
    tree: Option<LayoutTree>,
    hits: Arc<Vec<HitEntry>>,
    synced: Option<SyncKey>,
    elements: Vec<usize>,
    texts: Vec<Entity>,
    textures: Vec<TextureKey>,
    fonts: Vec<String>,
    live: bool,
    pending: bool,
    seen: u64,
}

impl TreeCache {
    fn revisions(&self) -> u64 {
        self.instances.iter().fold(0u64, |total, instance| total.wrapping_add(instance.revision()))
    }

    fn refresh(&mut self, layer: &Instance, size: Vec2, placement: Affine2, cached: bool) -> Option<bool> {
        let subtree = layer.subtree_revision();
        if self.subtree != Some(subtree) {
            self.instances.clear();
            self.instances.push(layer.clone());
            self.instances.extend(layer.descendants());
            self.subtree = Some(subtree);
        }
        let stamp = Stamp { size, subtree, revisions: self.revisions() };
        if cached && self.stamp == Some(stamp) {
            let tree = self.tree.as_mut()?;
            if self.placement != placement {
                layout::retransform(&mut tree.children, placement);
                self.placement = placement;
                self.hits = Arc::new(crate::gui::input::entries_for(tree));
            }
            return Some(false);
        }
        let Some((tree, writes)) = layout::layout_layer_counted(layer, size, placement, &mut self.snapshots) else {
            self.tree = None;
            self.stamp = None;
            return None;
        };
        let after = Stamp { size, subtree: layer.subtree_revision(), revisions: self.revisions() };
        let settled = after.subtree == subtree && after.revisions == stamp.revisions.wrapping_add(writes);
        self.stamp = Some(if settled { after } else { stamp });
        self.placement = placement;
        self.hits = Arc::new(crate::gui::input::entries_for(&tree));
        self.tree = Some(tree);
        Some(true)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct TreeKey(usize, u32);

#[derive(Resource, Default)]
pub struct GuiRenderer {
    roots: HashMap<usize, Root>,
    elements: HashMap<usize, Element>,
    trees: HashMap<TreeKey, TreeCache>,
    texts: HashMap<Entity, TreeKey>,
    root: Option<PathBuf>,
    frame: u64,
    generation: u64,
}

impl GuiRenderer {
    pub fn element_count(&self) -> usize {
        self.elements.len()
    }
}

fn px(value: f32) -> Val {
    Val::Px(value)
}

fn absolute(left: f32, top: f32, width: f32, height: f32) -> Node {
    Node { position_type: PositionType::Absolute, left: px(left), top: px(top), width: px(width.max(0.0)), height: px(height.max(0.0)), ..default() }
}

fn resolve(udim: UDim, length: f32, scale: f32) -> f32 {
    udim.scale * length + udim.offset * scale
}

fn padding(node: &LayoutNode) -> (Vec2, Vec2) {
    match &node.modifiers.padding {
        Some(padding) => (
            Vec2::new(resolve(padding.left, node.size.x, node.scale), resolve(padding.top, node.size.y, node.scale)),
            Vec2::new(resolve(padding.right, node.size.x, node.scale), resolve(padding.bottom, node.size.y, node.scale)),
        ),
        None => (Vec2::ZERO, Vec2::ZERO),
    }
}

fn stroke_thickness(stroke: &UIStrokeState, size: Vec2, scale: f32) -> f32 {
    match stroke.stroke_sizing_mode {
        StrokeSizingMode::FixedSize => stroke.thickness * scale,
        StrokeSizingMode::ScaledSize => stroke.thickness * size.min_element(),
    }
}

fn gradient_stops(gradient: &UIGradientState, base: Color3, transparency: f32, tint: Tint) -> Vec<(Color, f32)> {
    let mut times: Vec<f32> = gradient
        .color
        .keypoints
        .iter()
        .map(|keypoint| keypoint.time)
        .chain(gradient.transparency.keypoints.iter().map(|keypoint| keypoint.time))
        .collect();
    times.sort_by(f32::total_cmp);
    times.dedup_by(|a, b| (*a - *b).abs() < 1e-4);
    let radians = gradient.rotation.to_radians();
    let shift = gradient.offset.x * radians.cos() + gradient.offset.y * radians.sin();
    times
        .into_iter()
        .map(|time| {
            let color = gradient.color.evaluate(time);
            let alpha = 1.0 - gradient.transparency.evaluate(time).clamp(0.0, 1.0);
            let mixed = Color3::new(color.r * base.r, color.g * base.g, color.b * base.b);
            let combined = 1.0 - (1.0 - transparency) * alpha;
            (tint.apply(mixed, combined), time + shift)
        })
        .collect()
}

fn element_look(node: &LayoutNode, tint: Tint, z: (Option<i32>, Option<i32>)) -> ElementLook {
    let state = &node.state;
    let clips = node.clips;
    let radius = node.modifiers.corner.as_ref().map(|corner| resolve(corner.corner_radius, node.size.min_element(), node.scale).max(0.0)).unwrap_or(0.0);
    let mut bevy_node = absolute(node.local.x, node.local.y, node.size.x, node.size.y);
    if clips {
        bevy_node.overflow = Overflow { x: OverflowAxis::Clip, y: OverflowAxis::Clip };
    }
    bevy_node.border_radius = BorderRadius::all(px(radius));
    let background = tint.apply(state.background_color, state.background_transparency);
    let gradient = node.modifiers.gradient.as_ref().map(|gradient| gradient_stops(gradient, state.background_color, state.background_transparency, tint));
    let gradient_angle = node.modifiers.gradient.as_ref().map(|gradient| std::f32::consts::FRAC_PI_2 + gradient.rotation.to_radians()).unwrap_or(0.0);
    let border_stroke = node.modifiers.stroke.as_ref().filter(|stroke| stroke.apply_stroke_mode == ApplyStrokeMode::Border || node.kind != ElementKind::Text);
    let outline = match border_stroke {
        Some(stroke) => {
            let width = stroke_thickness(stroke, node.size, node.scale);
            let extra = resolve(stroke.border_offset, node.size.min_element(), node.scale);
            let offset = match stroke.border_stroke_position {
                BorderStrokePosition::Outer => 0.0,
                BorderStrokePosition::Center => -width / 2.0,
                BorderStrokePosition::Inner => -width,
            } + extra;
            (width > 0.0 && stroke.transparency < 1.0).then(|| (width, offset, tint.apply(stroke.color, stroke.transparency)))
        }
        None if state.border_size > 0 => {
            let width = state.border_size as f32 * node.scale;
            let offset = match state.border_mode {
                BorderMode::Outline => 0.0,
                BorderMode::Middle => -width / 2.0,
                BorderMode::Inset => -width,
            };
            Some((width, offset, tint.apply(state.border_color, state.background_transparency)))
        }
        None => None,
    };
    ElementLook {
        node: bevy_node,
        background: if gradient.is_some() { Color::NONE } else { background },
        gradient,
        gradient_angle,
        outline,
        rotation: state.rotation,
        local_z: z.0,
        global_z: z.1,
        visible: state.visible,
    }
}

fn apply_element(commands: &mut Commands, entity: Entity, look: &ElementLook) {
    let mut entity = commands.entity(entity);
    entity.insert((
        look.node.clone(),
        BackgroundColor(look.background),
        UiTransform::from_rotation(Rot2::degrees(look.rotation)),
        if look.visible { Visibility::Inherited } else { Visibility::Hidden },
    ));
    match &look.gradient {
        Some(stops) => {
            let stops = stops.iter().map(|(color, point)| ColorStop::new(*color, Val::Percent(point * 100.0))).collect();
            let gradient = LinearGradient { color_space: InterpolationColorSpace::Srgba, angle: look.gradient_angle, stops };
            entity.insert(BackgroundGradient(vec![Gradient::Linear(gradient)]));
        }
        None => {
            entity.remove::<BackgroundGradient>();
        }
    }
    match look.outline {
        Some((width, offset, color)) => {
            entity.insert(Outline::new(px(width), px(offset), color));
        }
        None => {
            entity.remove::<Outline>();
        }
    }
    match (look.local_z, look.global_z) {
        (_, Some(global)) => {
            entity.insert(GlobalZIndex(global)).remove::<ZIndex>();
        }
        (Some(local), None) => {
            entity.insert(ZIndex(local)).remove::<GlobalZIndex>();
        }
        (None, None) => {
            entity.remove::<(ZIndex, GlobalZIndex)>();
        }
    }
}

fn spawn_child(commands: &mut Commands, parent: Entity) -> Entity {
    commands.spawn((GuiVisual, Node::default(), ChildOf(parent))).id()
}

struct SyncContext<'a, 'w, 's> {
    commands: Commands<'w, 's>,
    elements: &'a mut HashMap<usize, Element>,
    fonts: &'a mut GuiFonts,
    textures: &'a mut TextureCache,
    root: Option<PathBuf>,
    measure: &'a dyn Fn(Entity) -> Option<Vec2>,
    graphs: &'a mut super::shad::ShaderGraphs,
    shaders: &'a mut Assets<bevy::shader::Shader>,
    materials: &'a mut Assets<super::shad::ShadUiMaterial>,
    frame: u64,
    generation: u64,
    texture_revision: u64,
    font_revision: u64,
    seen: Vec<usize>,
    texts: Vec<Entity>,
    used_textures: Vec<TextureKey>,
    used_fonts: Vec<String>,
    live: bool,
    pending: bool,
    clips: Vec<[Vec2; 4]>,
    drawn: HashSet<usize>,
    hidden: usize,
    behavior: ZIndexBehavior,
    display: i32,
    order: i32,
}

fn sync_nodes(context: &mut SyncContext, nodes: &[LayoutNode], parent: Entity, tint: Tint) {
    for (index, node) in nodes.iter().enumerate() {
        context.order += 1;
        let z = node.state.z_index.clamp(-MAX_LOCAL_Z, MAX_LOCAL_Z);
        let zs = match context.behavior {
            ZIndexBehavior::Sibling => (Some(z * 1000 + index.min(999) as i32), None),
            ZIndexBehavior::Global => {
                let local = (z.clamp(-4999, 4999) * 1000 + context.order.min(999)).clamp(-DISPLAY_STEP / 2 + 1, DISPLAY_STEP / 2 - 1);
                (None, Some(context.display * DISPLAY_STEP + local))
            }
        };
        let key = node.instance.ptr_id();
        context.seen.push(key);
        let element = context.elements.entry(key).or_insert_with(|| {
            let entity = context.commands.spawn((GuiVisual, Node::default(), ChildOf(parent))).id();
            Element {
                overlays: HashMap::new(),
                seen: 0,
                key: None,
                texture: None,
                font: None,
                pending: false,
                entity,
                parent: Some(parent),
                look: None,
                image: None,
                texts: Vec::new(),
                fitting: TextFitting::default(),
                bars: None,
            }
        });
        element.seen = context.frame;
        if element.parent != Some(parent) {
            context.commands.entity(element.entity).insert(ChildOf(parent));
            element.parent = Some(parent);
        }
        let child_tint = if node.kind == ElementKind::Canvas { tint.then(node.state.group_color, node.state.group_transparency) } else { tint };
        let entity = element.entity;
        let live = matches!(node.kind, ElementKind::Video | ElementKind::Viewport | ElementKind::Medium)
            || !node.modifiers.shadables.is_empty()
            || (node.kind == ElementKind::Image && node.state.image.starts_with(crate::editable::image::PREFIX));
        let measured = if node.kind == ElementKind::Text { element.texts.last().and_then(|layer| (context.measure)(layer.text)) } else { None };
        let node_key = NodeKey {
            revision: node.revision,
            modifiers: node.modifiers.revision,
            kind: node.kind,
            local: node.local,
            size: node.size,
            scale: node.scale,
            clips: node.clips,
            scroll: node.scroll.clone(),
            tint,
            zs,
            parent,
            hidden: context.hidden > 0,
            measured,
            textures: if element.texture.is_some() { context.texture_revision } else { 0 },
            fonts: if element.font.is_some() { context.font_revision } else { 0 },
            generation: context.generation,
        };
        if !live && !element.pending && element.key.as_ref() == Some(&node_key) {
            if let Some(texture) = &element.texture
                && !context.used_textures.contains(texture)
            {
                context.used_textures.push(texture.clone());
            }
            if let Some(face) = &element.font
                && !context.used_fonts.contains(face)
            {
                context.used_fonts.push(face.clone());
            }
            if let Some(layer) = element.texts.last() {
                context.texts.push(layer.text);
            }
        } else {
            let look = element_look(node, child_tint, zs);
            if element.look.as_ref() != Some(&look) {
                apply_element(&mut context.commands, element.entity, &look);
                element.look = Some(look);
            }
            element.texture = None;
            element.font = None;
            element.pending = false;
            context.live |= live;
            match node.kind {
                ElementKind::Image | ElementKind::Video => sync_image(context, node, child_tint),
                ElementKind::Text => sync_text(context, node, child_tint),
                ElementKind::Scrolling => sync_bars(context, node, child_tint),
                ElementKind::Viewport => sync_viewport(context, node, child_tint),
                _ => {}
            }
            sync_shadables(context, node, child_tint);
            if let Some(element) = context.elements.get_mut(&key) {
                let textures = if element.texture.is_some() { context.texture_revision } else { 0 };
                let fonts = if element.font.is_some() { context.font_revision } else { 0 };
                let measured = if node.kind == ElementKind::Text { element.texts.last().and_then(|layer| (context.measure)(layer.text)) } else { None };
                element.key = Some(NodeKey { textures, fonts, measured, ..node_key });
            }
        }
        let hides = !node.state.visible;
        context.hidden += hides as usize;
        if node.clips {
            context.clips.push(corners(&node.transform, node.size));
        }
        sync_nodes(context, &node.children, entity, child_tint);
        if node.clips {
            context.clips.pop();
        }
        context.hidden -= hides as usize;
    }
}

fn image_mode(state: &GuiObjectState, image_size: Option<UVec2>, element: Vec2) -> NodeImageMode {
    match state.scale_type {
        ScaleType::Slice => {
            let Some(size) = image_size else {
                return NodeImageMode::Stretch;
            };
            let center = state.slice_center;
            let size = size.as_vec2();
            let border = BorderRect {
                min_inset: Vec2::new(center.min.x.max(0.0), center.min.y.max(0.0)),
                max_inset: Vec2::new((size.x - center.max.x).max(0.0), (size.y - center.max.y).max(0.0)),
            };
            NodeImageMode::Sliced(TextureSlicer {
                border,
                center_scale_mode: SliceScaleMode::Stretch,
                sides_scale_mode: SliceScaleMode::Stretch,
                max_corner_scale: state.slice_scale.max(0.01),
            })
        }
        ScaleType::Tile => {
            let Some(size) = image_size else {
                return NodeImageMode::Stretch;
            };
            let tile = Vec2::new(resolve(state.tile_size.x, element.x, 1.0), resolve(state.tile_size.y, element.y, 1.0)).max(Vec2::ONE);
            let stretch = (tile.x / size.x.max(1) as f32).max(0.01);
            NodeImageMode::Tiled { tile_x: true, tile_y: true, stretch_value: stretch }
        }
        _ => NodeImageMode::Stretch,
    }
}

fn sync_image(context: &mut SyncContext, node: &LayoutNode, tint: Tint) {
    let state = &node.state;
    let element = context.elements.get_mut(&node.instance.ptr_id()).expect("element was just synced");
    if context.hidden > 0 || !state.visible {
        if let Some((entity, look)) = &mut element.image
            && look.is_some()
        {
            context.commands.entity(*entity).insert((Visibility::Hidden, ImageNode::default()));
            *look = None;
        }
        return;
    }
    let video = node.kind == ElementKind::Video;
    let (handle, image_size) = if video {
        crate::video::mark_drawn(&node.instance);
        match super::videos::lookup(&node.instance) {
            Some((handle, size)) => (Some(handle), Some(size)),
            None => (None, None),
        }
    } else {
        let editable_path = state.image.starts_with(crate::editable::image::PREFIX);
        context.live |= editable_path;
        let editable = editable_path.then(|| super::editable_images::lookup(&state.image)).flatten();
        let key = context.root.as_deref().filter(|_| !state.image.trim().is_empty() && !state.image.starts_with(crate::editable::image::PREFIX)).map(|root| TextureKey::Ui {
            path: root.join(state.image.trim()),
            pixelated: state.resample_mode == ResamplerMode::Pixelated,
        });
        let handle = match &editable {
            Some((handle, _)) => Some(handle.clone()),
            None => key.clone().and_then(|key| {
                if !context.used_textures.contains(&key) {
                    context.used_textures.push(key.clone());
                }
                element.texture = Some(key.clone());
                context.textures.get(key)
            }),
        };
        let image_size = match &editable {
            Some((_, size)) => Some(*size),
            None => key.as_ref().and_then(|key| context.textures.size(key)),
        };
        let loaded = handle.is_some();
        if state.is_loaded != loaded {
            node.instance.update_state(|current: &mut GuiObjectState| current.is_loaded = loaded);
        }
        (handle, image_size)
    };
    let Some(handle) = handle else {
        if let Some((entity, look)) = &mut element.image
            && look.is_some()
        {
            context.commands.entity(*entity).insert((Visibility::Hidden, ImageNode::default()));
            *look = None;
        }
        return;
    };
    let source = image_size.map(|size| size.as_vec2()).unwrap_or(Vec2::ONE);
    let mut rect = (state.image_rect_size.x > 0.0 && state.image_rect_size.y > 0.0).then(|| {
        let min = Vec2::new(state.image_rect_offset.x, state.image_rect_offset.y);
        Rect::from_corners(min, min + Vec2::new(state.image_rect_size.x, state.image_rect_size.y))
    });
    let region = rect.map(|rect| rect.size()).unwrap_or(source);
    let mut placement = (Vec2::ZERO, node.size);
    match state.scale_type {
        ScaleType::Fit if region.x > 0.0 && region.y > 0.0 => {
            let scale = (node.size.x / region.x).min(node.size.y / region.y);
            let fitted = region * scale;
            placement = ((node.size - fitted) / 2.0, fitted);
        }
        ScaleType::Crop if region.x > 0.0 && region.y > 0.0 && node.size.x > 0.0 && node.size.y > 0.0 => {
            let base = rect.unwrap_or(Rect::from_corners(Vec2::ZERO, source));
            let wanted = node.size.x / node.size.y;
            let current = region.x / region.y;
            let cropped = if current > wanted { Vec2::new(region.y * wanted, region.y) } else { Vec2::new(region.x, region.x / wanted) };
            let min = base.min + (region - cropped) / 2.0;
            rect = Some(Rect::from_corners(min, min + cropped));
        }
        _ => {}
    }
    let mut image_node = absolute(placement.0.x, placement.0.y, placement.1.x, placement.1.y);
    if let Some(corner) = &node.modifiers.corner {
        image_node.border_radius = BorderRadius::all(px(resolve(corner.corner_radius, node.size.min_element(), node.scale).max(0.0)));
    }
    let look = ImageLook {
        node: image_node,
        image: handle,
        color: tint.apply(state.image_color, state.image_transparency),
        rect,
        mode: image_mode(state, image_size, node.size),
    };
    let entity = match &element.image {
        Some((entity, _)) => *entity,
        None => {
            let entity = spawn_child(&mut context.commands, element.entity);
            element.image = Some((entity, None));
            entity
        }
    };
    let slot = element.image.as_mut().expect("image entity exists");
    if slot.1.as_ref() != Some(&look) {
        context.commands.entity(entity).insert((
            look.node.clone(),
            ImageNode { image: look.image.clone(), color: look.color, rect: look.rect, image_mode: look.mode.clone(), ..default() },
            ZIndex(DECOR_Z),
            Visibility::Inherited,
        ));
        slot.1 = Some(look);
    }
}

fn corners(transform: &Affine2, size: Vec2) -> [Vec2; 4] {
    [Vec2::ZERO, Vec2::new(size.x, 0.0), size, Vec2::new(0.0, size.y)].map(|corner| transform.transform_point2(corner))
}

fn sync_viewport(context: &mut SyncContext, node: &LayoutNode, tint: Tint) {
    let state = &node.state;
    if context.hidden == 0 && state.visible && node.size.x >= 1.0 && node.size.y >= 1.0 {
        let shape = corners(&node.transform, node.size);
        if context.clips.iter().all(|clip| crate::overlap::rectangles_overlap(shape, *clip)) {
            context.drawn.insert(node.instance.ptr_id());
        }
    }
    let element = context.elements.get_mut(&node.instance.ptr_id()).expect("element was just synced");
    let Some(handle) = super::viewport_frames::texture_for(&node.instance) else {
        return;
    };
    let mut image_node = absolute(0.0, 0.0, node.size.x, node.size.y);
    if let Some(corner) = &node.modifiers.corner {
        image_node.border_radius = BorderRadius::all(px(resolve(corner.corner_radius, node.size.min_element(), node.scale).max(0.0)));
    }
    let look = ImageLook { node: image_node, image: handle, color: tint.apply(state.image_color, state.image_transparency), rect: None, mode: NodeImageMode::Stretch };
    let entity = match &element.image {
        Some((entity, _)) => *entity,
        None => {
            let entity = spawn_child(&mut context.commands, element.entity);
            element.image = Some((entity, None));
            entity
        }
    };
    let slot = element.image.as_mut().expect("image entity exists");
    if slot.1.as_ref() != Some(&look) {
        context.commands.entity(entity).insert((
            look.node.clone(),
            ImageNode { image: look.image.clone(), color: look.color, image_mode: look.mode.clone(), ..default() },
            ZIndex(DECOR_Z),
            Visibility::Inherited,
        ));
        slot.1 = Some(look);
    }
}

fn sync_shadables(context: &mut SyncContext, node: &LayoutNode, tint: Tint) {
    let key = node.instance.ptr_id();
    let root = context.root.clone();
    let mut wanted = Vec::new();
    if node.kind == ElementKind::Medium {
        let state = &node.state;
        let compiled = root
            .as_deref()
            .and_then(|root| super::parts::map_path(root, &state.medium_shader))
            .and_then(|path| context.graphs.get(&path, root.as_deref(), context.shaders))
            .filter(|compiled| !compiled.medium_ui_source.is_empty());
        if let (Some(compiled), Some(root)) = (compiled, root.as_deref()) {
            let color = Color3::new(state.medium_color.r * tint.color.r, state.medium_color.g * tint.color.g, state.medium_color.b * tint.color.b).to_bevy().to_linear();
            let unit = state.unit_size.max(0.01);
            let width = node.size.x / unit;
            let height = node.size.y / unit;
            let depth = if state.medium_depth > 0.0 { state.medium_depth } else { width.min(height) };
            let images = super::parts::shader_textures(&compiled, Some(&state.textures), context.textures, root);
            let uniform = super::shad::ShadUniform {
                color: Vec4::new(color.red, color.green, color.blue, (1.0 - state.medium_transparency).clamp(0.0, 1.0) * tint.alpha),
                surface: Vec4::new(state.medium_steps.clamp(1, 256) as f32, state.medium_density.max(0.0), 0.0, super::parts::texture_mask(&images)),
                emissive: Vec4::new(width, height, depth, 0.0),
                extra: Vec4::ZERO,
                params: super::parts::shader_parameters(&compiled, Some(&state.parameters)),
            };
            let mut overlay_node = absolute(0.0, 0.0, node.size.x, node.size.y);
            if let Some(corner) = &node.modifiers.corner {
                overlay_node.border_radius = BorderRadius::all(px(resolve(corner.corner_radius, node.size.min_element(), node.scale).max(0.0)));
            }
            let look = OverlayLook {
                node: overlay_node,
                shader: compiled.id ^ super::shad::MEDIUM_UI_KEY,
                uniform,
                textures: images,
                visible: state.medium_transparency < 1.0,
            };
            wanted.push((key, look));
        }
    }
    for (instance, shadable) in &node.modifiers.shadables {
        let compiled = root
            .as_deref()
            .and_then(|root| super::parts::map_path(root, &shadable.shader))
            .and_then(|path| context.graphs.get(&path, root.as_deref(), context.shaders));
        let (Some(compiled), Some(root)) = (compiled, root.as_deref()) else {
            continue;
        };
        let color = Color3::new(shadable.color.r * tint.color.r, shadable.color.g * tint.color.g, shadable.color.b * tint.color.b).to_bevy().to_linear();
        let images = super::parts::shader_textures(&compiled, Some(&shadable.textures), context.textures, root);
        let uniform = super::shad::ShadUniform {
            color: Vec4::new(color.red, color.green, color.blue, (1.0 - shadable.transparency).clamp(0.0, 1.0) * tint.alpha),
            surface: Vec4::new(0.5, 0.0, 0.0, super::parts::texture_mask(&images)),
            emissive: Vec4::ZERO,
            extra: Vec4::ZERO,
            params: super::parts::shader_parameters(&compiled, Some(&shadable.parameters)),
        };
        let mut overlay_node = absolute(0.0, 0.0, node.size.x, node.size.y);
        if let Some(corner) = &node.modifiers.corner {
            overlay_node.border_radius = BorderRadius::all(px(resolve(corner.corner_radius, node.size.min_element(), node.scale).max(0.0)));
        }
        let look = OverlayLook {
            node: overlay_node,
            shader: compiled.id,
            uniform,
            textures: images,
            visible: shadable.enabled && shadable.transparency < 1.0,
        };
        wanted.push((instance.ptr_id(), look));
    }
    let element = context.elements.get_mut(&key).expect("element was just synced");
    let keep: HashSet<usize> = wanted.iter().map(|(id, _)| *id).collect();
    element.overlays.retain(|id, overlay| {
        let stays = keep.contains(id);
        if !stays {
            context.commands.entity(overlay.entity).try_despawn();
            context.materials.remove(&overlay.material);
        }
        stays
    });
    for (index, (id, look)) in wanted.into_iter().enumerate() {
        let overlay = element.overlays.entry(id).or_insert_with(|| {
            let material = context.materials.add(super::shad::ShadUiMaterial::new(look.shader, look.uniform, look.textures.clone()));
            let entity = context.commands.spawn((GuiVisual, Node::default(), bevy::ui_render::prelude::MaterialNode(material.clone()), ChildOf(element.entity))).id();
            Overlay { entity, material, look: None }
        });
        if overlay.look.as_ref() == Some(&look) {
            continue;
        }
        if let Some(mut material) = context.materials.get_mut(&overlay.material) {
            *material = super::shad::ShadUiMaterial::new(look.shader, look.uniform, look.textures.clone());
        }
        context.commands.entity(overlay.entity).insert((
            look.node.clone(),
            ZIndex(DECOR_Z + 1000 + index as i32),
            if look.visible { Visibility::Inherited } else { Visibility::Hidden },
        ));
        overlay.look = Some(look);
    }
}

fn justify(alignment: TextXAlignment) -> Justify {
    match alignment {
        TextXAlignment::Left => Justify::Left,
        TextXAlignment::Center => Justify::Center,
        TextXAlignment::Right => Justify::Right,
    }
}

fn horizontal(alignment: TextXAlignment) -> AlignItems {
    match alignment {
        TextXAlignment::Left => AlignItems::FlexStart,
        TextXAlignment::Center => AlignItems::Center,
        TextXAlignment::Right => AlignItems::FlexEnd,
    }
}

fn vertical(alignment: TextYAlignment) -> JustifyContent {
    match alignment {
        TextYAlignment::Top => JustifyContent::FlexStart,
        TextYAlignment::Center => JustifyContent::Center,
        TextYAlignment::Bottom => JustifyContent::FlexEnd,
    }
}

fn stroke_offsets(thickness: f32) -> Vec<Vec2> {
    if thickness <= 0.0 {
        return Vec::new();
    }
    let count = if thickness <= 2.0 { 8 } else { 16 };
    (0..count)
        .map(|index| {
            let angle = index as f32 / count as f32 * std::f32::consts::TAU;
            Vec2::new(angle.cos(), angle.sin()) * thickness
        })
        .collect()
}

fn text_size_limits(node: &LayoutNode) -> (f32, f32) {
    match &node.modifiers.text_size {
        Some(limits) => {
            let min = limits.min_text_size.max(1) as f32;
            (min, (limits.max_text_size as f32).max(min))
        }
        None => (1.0, TEXT_SCALED_MAX),
    }
}

fn fit_text(fitting: &mut TextFitting, measured: Option<Vec2>, area: Vec2, wrapped: bool, limits: (f32, f32)) -> f32 {
    let (min, max) = limits;
    if fitting.size <= 0.0 {
        fitting.size = max.min(area.y.max(min)).floor().max(min);
        fitting.low = min;
        fitting.high = max;
        fitting.settled = false;
        fitting.area = area;
        fitting.ceiling = f32::INFINITY;
        return fitting.size;
    }
    if (area - fitting.area).abs().max_element() > 0.5 {
        let ratio = (area.x / fitting.area.x.max(1.0)).min(area.y / fitting.area.y.max(1.0));
        fitting.area = area;
        fitting.ceiling = f32::INFINITY;
        if wrapped {
            fitting.low = (fitting.low * ratio).floor().clamp(min, max);
            fitting.high = (fitting.high * ratio).ceil().clamp(fitting.low, max);
            fitting.settled = false;
        }
    }
    let Some(measured) = measured.filter(|measured| measured.x > 0.0 && measured.y > 0.0) else {
        return fitting.size;
    };
    let fits = measured.x <= area.x + 0.5 && measured.y <= area.y + 0.5;
    if !wrapped {
        let ratio = (area.x / measured.x).min(area.y / measured.y);
        let estimate = (fitting.size * ratio).floor().clamp(min, max);
        if !fits {
            fitting.ceiling = fitting.ceiling.min(fitting.size);
            fitting.size = estimate.min(fitting.size - 1.0).max(min);
        } else if estimate > fitting.size {
            fitting.size = estimate.min(fitting.ceiling - 1.0).max(fitting.size);
        }
        return fitting.size;
    }
    if fitting.settled {
        return fitting.size;
    }
    if fits {
        fitting.low = fitting.size;
    } else {
        fitting.high = (fitting.size - 1.0).max(min);
    }
    if fitting.high - fitting.low < 1.0 {
        fitting.size = fitting.low.max(min);
        fitting.settled = true;
    } else {
        fitting.size = ((fitting.low + fitting.high + 1.0) / 2.0).floor();
    }
    fitting.size
}

fn sync_text(context: &mut SyncContext, node: &LayoutNode, tint: Tint) {
    let state = &node.state;
    let key = node.instance.ptr_id();
    let (lead, trail) = padding(node);
    let area = (node.size - lead - trail).max(Vec2::ZERO);
    let base_runs = runs_for(&state.text, state.rich_text, state.max_visible_graphemes);
    let limits = text_size_limits(node);
    let measured = context.elements.get(&key).and_then(|element| element.texts.last()).and_then(|layer| (context.measure)(layer.text));
    let root = context.root.clone();
    let face = state.font_face.trim();
    let custom_face = (root.is_some() && !face.is_empty()).then(|| face.to_string());
    if let Some(face) = &custom_face
        && !context.used_fonts.contains(face)
    {
        context.used_fonts.push(face.clone());
    }
    let element = context.elements.get_mut(&key).expect("element was just synced");
    element.font = custom_face;
    let fitting_before = element.fitting.clone();
    let text_key = TextKey {
        runs: base_runs.clone(),
        wrapped: state.text_wrapped,
        face: format!("{}|{:?}|{:?}|{}", state.font_face, state.font_weight, state.font_style, state.text_scaled),
        bounds: (limits.0 as i32, limits.1 as i32),
    };
    if element.fitting.key.as_ref() != Some(&text_key) {
        element.fitting = TextFitting { key: Some(text_key), ..TextFitting::default() };
    }
    if !state.text_scaled && (area - element.fitting.area).abs().max_element() > 0.5 {
        element.fitting.area = area;
        element.fitting.truncated = None;
    }
    let base_size = if state.text_scaled {
        fit_text(&mut element.fitting, measured, area, state.text_wrapped, limits)
    } else {
        (state.text_size * node.scale).max(1.0)
    };
    let truncated = element.fitting.truncated.clone();
    let mut runs = base_runs;
    let mut new_truncation = None;
    if state.text_truncate != TextTruncate::None && !state.text_wrapped && !state.text_scaled {
        match (&truncated, measured) {
            (Some(truncated), _) => runs = vec![TextRun { text: truncated.clone(), ..runs.first().cloned().unwrap_or_default() }],
            (None, Some(size)) if size.x > area.x + 0.5 && size.x > 0.0 => {
                let plain: String = runs.iter().map(|run| run.text.as_str()).collect();
                let count = plain.chars().count();
                let keep = ((count as f32 * area.x / size.x).floor() as usize).saturating_sub(ELLIPSIS.len());
                let mut cut: String = plain.chars().take(keep).collect();
                if state.text_truncate == TextTruncate::AtEnd
                    && let Some(space) = cut.rfind(' ')
                    && space > 0
                {
                    cut.truncate(space);
                }
                cut.push_str(ELLIPSIS);
                new_truncation = Some(cut.clone());
                runs = vec![TextRun { text: cut, ..runs.first().cloned().unwrap_or_default() }];
            }
            _ => {}
        }
    }
    if let Some(size) = measured {
        let bounds = Vector2::new(size.x.round(), size.y.round());
        let fits = size.x <= area.x + 0.5 && size.y <= area.y + 0.5;
        if state.text_bounds != bounds || state.text_fits != fits {
            node.instance.update_state(|current: &mut GuiObjectState| {
                current.text_bounds = bounds;
                current.text_fits = fits;
            });
        }
    }
    if new_truncation.is_some() {
        context.elements.get_mut(&key).expect("element was just synced").fitting.truncated = new_truncation;
    }
    if let Some(element) = context.elements.get_mut(&key)
        && element.fitting != fitting_before
    {
        element.pending = true;
        context.pending = true;
    }
    let bold = state.font_weight.value() >= FontWeight::SemiBold.value();
    let italic = state.font_style == FontStyle::Italic;
    let scale_ratio = if state.text_scaled { base_size / (state.text_size.max(1.0)) } else { node.scale };
    let main_runs: Vec<RunLook> = runs
        .iter()
        .map(|run| RunLook {
            text: run.text.clone(),
            font: context.fonts.face(root.as_deref(), &state.font_face, bold || run.bold, italic || run.italic),
            size: match run.size {
                Some(size) => (size * scale_ratio).max(1.0),
                None => base_size,
            },
            color: tint.apply(run.color.unwrap_or(state.text_color), run.transparency.unwrap_or(state.text_transparency)),
            underline: run.underline,
            strikethrough: run.strikethrough,
        })
        .collect();
    let contextual = node.modifiers.stroke.as_ref().filter(|stroke| stroke.apply_stroke_mode == ApplyStrokeMode::Contextual);
    let (stroke_offsets_list, stroke_color) = match contextual {
        Some(stroke) => (stroke_offsets(stroke_thickness(stroke, node.size, node.scale)), Some((stroke.color, stroke.transparency))),
        None if state.text_stroke_transparency < 1.0 => (stroke_offsets(node.scale.max(1.0)), Some((state.text_stroke_color, state.text_stroke_transparency))),
        None => (Vec::new(), None),
    };
    let linebreak = if state.text_wrapped { LineBreak::WordBoundary } else { LineBreak::NoWrap };
    let mut layers: Vec<(Vec2, Vec<RunLook>)> = Vec::new();
    if let Some((color, transparency)) = stroke_color {
        for offset in &stroke_offsets_list {
            let runs = main_runs
                .iter()
                .map(|run| {
                    let base = run.color.alpha();
                    let stroke = tint.apply(color, transparency);
                    RunLook { color: stroke.with_alpha(stroke.alpha() * base), ..run.clone() }
                })
                .collect();
            layers.push((*offset, runs));
        }
    }
    layers.push((Vec2::ZERO, main_runs));
    let element = context.elements.get_mut(&key).expect("element was just synced");
    while element.texts.len() > layers.len() {
        if let Some(layer) = element.texts.first().map(|layer| layer.wrapper) {
            context.commands.entity(layer).try_despawn();
        }
        element.texts.remove(0);
    }
    while element.texts.len() < layers.len() {
        let wrapper = spawn_child(&mut context.commands, element.entity);
        let text = context.commands.spawn((GuiVisual, Text::new(""), ChildOf(wrapper))).id();
        element.texts.insert(0, TextLayer { wrapper, text, spans: Vec::new(), look: None });
    }
    for (index, ((offset, runs), layer)) in layers.into_iter().zip(element.texts.iter_mut()).enumerate() {
        let mut wrapper = Node {
            position_type: PositionType::Absolute,
            left: px(lead.x + offset.x),
            top: px(lead.y + offset.y),
            width: px(area.x),
            height: px(area.y),
            display: Display::Flex,
            flex_direction: FlexDirection::Column,
            justify_content: vertical(state.text_y_alignment),
            align_items: horizontal(state.text_x_alignment),
            ..default()
        };
        wrapper.overflow = Overflow::visible();
        let look = TextLook {
            node: wrapper,
            runs,
            justify: justify(state.text_x_alignment),
            linebreak,
            line_height: state.line_height,
            weight: state.font_weight.value() as u16,
            italic,
        };
        if layer.look.as_ref() == Some(&look) {
            continue;
        }
        context.commands.entity(layer.wrapper).insert((look.node.clone(), ZIndex(DECOR_Z + 1 + index as i32), Visibility::Inherited));
        for span in layer.spans.drain(..) {
            context.commands.entity(span).try_despawn();
        }
        let first = look.runs.first();
        let font_of = |run: &RunLook| TextFont {
            font: FontSource::Handle(run.font.clone()),
            font_size: bevy::text::FontSize::Px(run.size),
            weight: BevyFontWeight(look.weight),
            style: if look.italic { BevyFontStyle::Italic } else { BevyFontStyle::Normal },
            ..default()
        };
        let mut text = context.commands.entity(layer.text);
        text.insert((
            Text::new(first.map(|run| run.text.clone()).unwrap_or_default()),
            TextLayout::new(look.justify, look.linebreak),
            LineHeight::RelativeToFont(look.line_height * 1.2),
            Node { flex_shrink: 0.0, max_width: Val::Percent(100.0), ..default() },
        ));
        if let Some(first) = first {
            text.insert((font_of(first), TextColor(first.color)));
            if first.underline {
                text.insert(Underline);
            } else {
                text.remove::<Underline>();
            }
            if first.strikethrough {
                text.insert(Strikethrough);
            } else {
                text.remove::<Strikethrough>();
            }
        }
        for run in look.runs.iter().skip(1) {
            let mut span = context.commands.spawn((GuiVisual, TextSpan::new(run.text.clone()), font_of(run), TextColor(run.color), ChildOf(layer.text)));
            if run.underline {
                span.insert(Underline);
            }
            if run.strikethrough {
                span.insert(Strikethrough);
            }
            layer.spans.push(span.id());
        }
        layer.look = Some(look);
    }
    if let Some(layer) = element.texts.last() {
        context.texts.push(layer.text);
    }
}

fn sync_bars(context: &mut SyncContext, node: &LayoutNode, tint: Tint) {
    let Some(scroll) = &node.scroll else {
        return;
    };
    let state = &node.state;
    let thickness = state.scroll_bar_thickness as f32 * node.scale;
    let color = tint.apply(state.scroll_bar_color, state.scroll_bar_transparency);
    let element = context.elements.get_mut(&node.instance.ptr_id()).expect("element was just synced");
    let entities = match &element.bars {
        Some((entities, _)) => *entities,
        None => {
            let entities = [spawn_child(&mut context.commands, element.entity), spawn_child(&mut context.commands, element.entity)];
            element.bars = Some((entities, [None, None]));
            entities
        }
    };
    let travel = (scroll.canvas - scroll.window).max(Vec2::splat(0.0001));
    let vertical_left = state.vertical_scroll_bar_position == VerticalScrollBarPosition::Left;
    let vertical = {
        let track = scroll.window.y;
        let length = (track * scroll.window.y / scroll.canvas.y.max(1.0)).clamp(thickness.min(track), track);
        let top = (track - length) * (scroll.position.y / travel.y).clamp(0.0, 1.0);
        let left = if vertical_left { 0.0 } else { node.size.x - thickness };
        BarLook { node: absolute(left, top, thickness, length), color, visible: scroll.vertical_bar && thickness > 0.0 }
    };
    let horizontal = {
        let track = scroll.window.x;
        let length = (track * scroll.window.x / scroll.canvas.x.max(1.0)).clamp(thickness.min(track), track);
        let left = (track - length) * (scroll.position.x / travel.x).clamp(0.0, 1.0) + if vertical_left && scroll.vertical_bar { thickness } else { 0.0 };
        BarLook { node: absolute(left, node.size.y - thickness, length, thickness), color, visible: scroll.horizontal_bar && thickness > 0.0 }
    };
    let looks = &mut element.bars.as_mut().expect("bars exist").1;
    for (slot, (entity, look)) in [(0, (entities[0], vertical)), (1, (entities[1], horizontal))] {
        if looks[slot].as_ref() != Some(&look) {
            context.commands.entity(entity).insert((
                look.node.clone(),
                BackgroundColor(look.color),
                ZIndex(OVERLAY_Z),
                if look.visible { Visibility::Inherited } else { Visibility::Hidden },
            ));
            looks[slot] = Some(look);
        }
    }
}

fn visit_layers(container: &Instance, class: &str, layers: &mut Vec<Instance>) {
    for child in container.children() {
        if child.class_name() == class {
            layers.push(child);
            continue;
        }
        if crate::instance::gui::is_layer(&child) || crate::instance::gui::is_gui_object(&child) {
            continue;
        }
        visit_layers(&child, class, layers);
    }
}

pub fn collect_layers(game: &Instance, class: &str) -> Vec<Instance> {
    let mut layers = Vec::new();
    for service in ["GameUI", "PluginGUI"] {
        if let Some(service) = crate::instance::game::get_service(game, service) {
            visit_layers(&service, class, &mut layers);
        }
    }
    layers
}

pub fn ui_camera(cameras: &Query<Entity, With<GameCamera>>) -> Option<Entity> {
    cameras.iter().next()
}

struct Job {
    key: TreeKey,
    layer: Instance,
    size: Vec2,
    placement: Affine2,
    order: i32,
    target: Entity,
    origin: Vec2,
    scale: Vec2,
    widget: bool,
    detached: bool,
}

const TRANSITION_TREE: u32 = u32::MAX;

fn tree_key(occurrences: &mut HashMap<usize, u32>, layer: &Instance) -> TreeKey {
    let count = occurrences.entry(layer.ptr_id()).or_insert(0);
    let key = TreeKey(layer.ptr_id(), *count);
    *count += 1;
    key
}

#[allow(clippy::too_many_arguments)]
pub fn render_gui(
    commands: Commands,
    game: Res<ActiveGame>,
    project: Option<Res<ActiveProject>>,
    director: Res<SceneDirector>,
    mut renderer: ResMut<GuiRenderer>,
    mut fonts: ResMut<GuiFonts>,
    mut font_assets: ResMut<Assets<Font>>,
    mut textures: ResMut<TextureCache>,
    world_jobs: Res<super::gui_world::WorldGuiJobs>,
    mut world_changes: ResMut<super::gui_world::WorldGuiChanges>,
    mut graphs: ResMut<super::shad::ShaderGraphs>,
    mut shaders: ResMut<Assets<bevy::shader::Shader>>,
    mut materials: ResMut<Assets<super::shad::ShadUiMaterial>>,
    cameras: Query<Entity, With<GameCamera>>,
    measurements: Query<(&'static TextLayoutInfo, &'static ComputedNode)>,
    remeasured: Query<Entity, (With<Text>, Or<(Changed<TextLayoutInfo>, Changed<ComputedNode>)>)>,
) {
    fonts.sweep();
    fonts.poll(&mut font_assets);
    let Some(camera) = ui_camera(&cameras) else {
        return;
    };
    let GuiRenderer { roots, elements, trees, texts, root: known_root, frame, generation } = &mut *renderer;
    *frame += 1;
    let frame = *frame;
    let root = project.as_ref().map(|project| project.vfs.root().to_path_buf());
    if *known_root != root {
        known_root.clone_from(&root);
        *generation += 1;
        for tree in trees.values_mut() {
            tree.synced = None;
        }
    }
    for entity in &remeasured {
        if let Some(key) = texts.get(&entity)
            && let Some(tree) = trees.get_mut(key)
        {
            tree.synced = None;
        }
    }
    let viewport = crate::input::snapshot().viewport_size.max(Vec2::ONE);
    let mut occurrences = HashMap::new();
    let mut jobs: Vec<Job> = Vec::new();
    if let Some(game) = &game.0 {
        for layer in collect_layers(game, "ScreenGui") {
            let Some((enabled, display_order)) = layer.with_state(|state: &LayerState| (state.enabled, state.display_order)) else {
                continue;
            };
            if !enabled {
                continue;
            }
            jobs.push(Job {
                key: tree_key(&mut occurrences, &layer),
                layer,
                size: viewport,
                placement: Affine2::IDENTITY,
                order: display_order.clamp(-MAX_DISPLAY_ORDER, MAX_DISPLAY_ORDER),
                target: camera,
                origin: Vec2::ZERO,
                scale: Vec2::ONE,
                widget: false,
                detached: false,
            });
        }
    }
    for job in &world_jobs.0 {
        let Some(target) = job.camera else {
            continue;
        };
        let half = job.size / 2.0;
        let placement = Affine2::from_translation(job.origin + half) * Affine2::from_scale(job.scale) * Affine2::from_translation(-half);
        jobs.push(Job {
            key: tree_key(&mut occurrences, &job.layer),
            layer: job.layer.clone(),
            size: job.size,
            placement,
            order: job.order,
            target,
            origin: job.origin,
            scale: job.scale,
            widget: job.widget,
            detached: false,
        });
    }
    if director.is_switching()
        && let Some(gui) = director.transition_gui()
        && !gui.is_destroyed()
    {
        let detached = !crate::instance::gui::is_layer(&gui);
        jobs.push(Job {
            key: TreeKey(gui.ptr_id(), TRANSITION_TREE),
            layer: gui,
            size: viewport,
            placement: Affine2::IDENTITY,
            order: TRANSITION_ORDER,
            target: camera,
            origin: Vec2::ZERO,
            scale: Vec2::ONE,
            widget: false,
            detached,
        });
    }
    let mut laid: Vec<(Job, bool)> = Vec::with_capacity(jobs.len());
    for job in jobs {
        let cache = trees.entry(job.key).or_default();
        let relaid = if job.detached {
            layout::layout_detached(&job.layer, job.size).map(|tree| {
                cache.hits = Arc::new(crate::gui::input::entries_for(&tree));
                cache.tree = Some(tree);
                cache.stamp = None;
                true
            })
        } else {
            cache.refresh(&job.layer, job.size, job.placement, job.key.1 != TRANSITION_TREE)
        };
        let Some(relaid) = relaid else {
            continue;
        };
        cache.seen = frame;
        laid.push((job, relaid));
    }
    crate::gui::input::publish_widget_entries(
        laid.iter().filter(|(job, _)| job.widget).filter_map(|(job, _)| Some((job.layer.ptr_id(), trees.get(&job.key)?.hits.clone()))).collect(),
    );
    laid.sort_by_key(|(job, _)| job.order);
    crate::gui::input::publish_entries(
        laid.iter().filter(|(job, _)| job.target == camera).filter_map(|(job, _)| Some(trees.get(&job.key)?.hits.clone())).collect(),
    );
    let measure = |entity: Entity| measurements.get(entity).ok().map(|(info, computed)| info.size * computed.inverse_scale_factor);
    let texture_revision = textures.revision();
    let font_revision = fonts.revision;
    let mut context = SyncContext {
        commands,
        elements,
        fonts: &mut fonts,
        textures: &mut textures,
        root: root.clone(),
        measure: &measure,
        graphs: &mut graphs,
        shaders: &mut shaders,
        materials: &mut materials,
        frame,
        generation: *generation,
        texture_revision,
        font_revision,
        seen: Vec::new(),
        texts: Vec::new(),
        used_textures: Vec::new(),
        used_fonts: Vec::new(),
        live: false,
        pending: false,
        clips: Vec::new(),
        drawn: HashSet::new(),
        hidden: 0,
        behavior: ZIndexBehavior::Sibling,
        display: 0,
        order: 0,
    };
    let mut seen_roots = HashSet::new();
    let mut stale: Vec<Vec<usize>> = Vec::new();
    for (job, relaid) in &laid {
        let Some(cache) = trees.get_mut(&job.key) else {
            continue;
        };
        let Some(tree) = cache.tree.as_ref() else {
            continue;
        };
        let key = tree.layer.ptr_id();
        seen_roots.insert(key);
        let entry = roots.entry(key).or_insert_with(|| Root { entity: context.commands.spawn((GuiVisual, Node::default())).id(), look: None });
        let scaled = job.scale != Vec2::ONE || job.origin != Vec2::ZERO;
        let mut node = absolute(0.0, 0.0, tree.size.x, tree.size.y);
        if tree.state.clips_descendants && tree.layer.class_name() != "ScreenGui" {
            node.overflow = Overflow::clip();
        }
        let transform = if scaled {
            UiTransform { translation: bevy::ui::Val2::px(job.origin.x, job.origin.y), scale: job.scale, rotation: Rot2::IDENTITY }
        } else {
            UiTransform::IDENTITY
        };
        let look = (node, job.order * DISPLAY_STEP, job.target, transform);
        if entry.look.as_ref() != Some(&look) {
            context.commands.entity(entry.entity).insert((look.0.clone(), GlobalZIndex(look.1), UiTargetCamera(look.2), look.3, Visibility::Inherited));
            entry.look = Some(look);
            world_changes.0.insert(job.target);
        }
        let parent = entry.entity;
        let wanted = |cache: &TreeCache| SyncKey {
            display: job.order,
            target: job.target,
            textures: if cache.textures.is_empty() { 0 } else { texture_revision },
            fonts: if cache.fonts.is_empty() { 0 } else { font_revision },
        };
        if !relaid && !cache.live && !cache.pending && cache.synced == Some(wanted(&*cache)) {
            for texture in &cache.textures {
                let _ = context.textures.get(texture.clone());
            }
            for face in &cache.fonts {
                let _ = context.fonts.face(root.as_deref(), face, false, false);
            }
            continue;
        }
        world_changes.0.insert(job.target);
        context.behavior = tree.state.z_index_behavior;
        context.display = job.order;
        context.order = 0;
        context.hidden = 0;
        context.live = false;
        context.pending = false;
        context.clips.clear();
        context.clips.push(corners(&cache.placement, tree.size));
        sync_nodes(&mut context, &tree.children, parent, Tint::NONE);
        stale.push(std::mem::replace(&mut cache.elements, std::mem::take(&mut context.seen)));
        for entity in cache.texts.drain(..) {
            if texts.get(&entity) == Some(&job.key) {
                texts.remove(&entity);
            }
        }
        cache.texts = std::mem::take(&mut context.texts);
        for entity in &cache.texts {
            texts.insert(*entity, job.key);
        }
        cache.textures = std::mem::take(&mut context.used_textures);
        cache.fonts = std::mem::take(&mut context.used_fonts);
        cache.live = context.live;
        cache.pending = context.pending;
        cache.synced = Some(wanted(&*cache));
    }
    let SyncContext { mut commands, elements, materials, drawn, .. } = context;
    super::viewport_frames::set_drawn(drawn);
    let vanished: Vec<TreeKey> = trees.iter().filter(|(_, cache)| cache.seen != frame).map(|(key, _)| *key).collect();
    for key in vanished {
        if let Some(cache) = trees.remove(&key) {
            for entity in &cache.texts {
                if texts.get(entity) == Some(&key) {
                    texts.remove(entity);
                }
            }
            stale.push(cache.elements);
        }
    }
    for list in stale {
        for key in list {
            if elements.get(&key).is_some_and(|element| element.seen != frame)
                && let Some(element) = elements.remove(&key)
            {
                commands.entity(element.entity).try_despawn();
                for overlay in element.overlays.values() {
                    materials.remove(&overlay.material);
                }
            }
        }
    }
    roots.retain(|key, root| {
        let keep = seen_roots.contains(key);
        if !keep {
            commands.entity(root.entity).try_despawn();
        }
        keep
    });
    crate::memory::shrink_map(elements);
    crate::memory::shrink_map(roots);
    crate::memory::shrink_map(trees);
    crate::memory::shrink_map(texts);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn measure(size: f32) -> Vec2 {
        let width = size * 10.3 + if size as i32 % 2 == 0 { 3.0 } else { -3.0 };
        Vec2::new(width, size * 1.2)
    }

    #[test]
    fn scaled_text_settles_without_flickering() {
        let mut fitting = TextFitting::default();
        let area = Vec2::new(200.0, 60.0);
        let mut sizes = Vec::new();
        let mut measured = None;
        for _ in 0..30 {
            let size = fit_text(&mut fitting, measured, area, false, (1.0, 100.0));
            measured = Some(measure(size));
            sizes.push(size);
        }
        let tail = &sizes[20..];
        assert!(tail.iter().all(|size| *size == tail[0]), "{sizes:?}");
        assert!(measure(tail[0]).x <= area.x + 0.5);
        let resized = Vec2::new(150.0, 60.0);
        for _ in 0..30 {
            let size = fit_text(&mut fitting, measured, resized, false, (1.0, 100.0));
            measured = Some(measure(size));
        }
        assert!(measured.unwrap().x <= resized.x + 0.5);
    }
}
