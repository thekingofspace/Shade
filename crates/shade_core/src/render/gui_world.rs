use std::collections::{HashMap, HashSet};

use bevy::camera::visibility::RenderLayers;
use bevy::camera::{ImageRenderTarget, RenderTarget};
use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use bevy::render::render_resource::TextureFormat;

use super::{ActiveGame, GameCamera};
use crate::datatypes::CFrame;
use crate::enums::{NormalId, SurfaceGuiSizingMode};
use crate::instance::gui::LayerState;
use crate::instance::parts::BasePartState;
use crate::instance::{Instance, Model};

const TEXTURE_LAYER: usize = 29;
const TEXTURE_STEP: u32 = 32;
const MAX_TEXTURE: f32 = 2048.0;
const SURFACE_LIFT: f32 = 0.002;
const Z_OFFSET_STEP: f32 = 0.001;
pub const BILLBOARD_ORDER: i32 = -101;

#[derive(Clone)]
pub struct WorldJob {
    pub layer: Instance,
    pub size: Vec2,
    pub camera: Option<Entity>,
    pub origin: Vec2,
    pub order: i32,
    pub widget: bool,
    pub scale: Vec2,
}

const RELAYOUT_SHRINK: f32 = 0.8;
const RELAYOUT_GROW: f32 = 1.25;

#[derive(Resource, Default)]
pub struct WorldGuiJobs(pub Vec<WorldJob>);

#[derive(Resource, Default)]
pub struct WorldGuiChanges(pub HashSet<Entity>);

struct Surface {
    camera: Entity,
    image: Handle<Image>,
    shown: Handle<Image>,
    shown_uv: Vec2,
    texture: UVec2,
    scale: f32,
    quad: Entity,
    material: Handle<StandardMaterial>,
    look: Option<QuadLook>,
    fresh: bool,
    changed_at: Option<u64>,
    active: bool,
}

#[derive(Clone, PartialEq)]
struct QuadLook {
    transform: Transform,
    uv: Vec2,
    unlit: bool,
    brightness: f32,
    double_sided: bool,
}

struct WidgetSurface {
    camera: Entity,
    image: Handle<Image>,
    texture: UVec2,
}

#[derive(Resource, Default)]
pub struct WorldGuiRenderer {
    layouts: HashMap<usize, Vec2>,
    surfaces: HashMap<usize, Surface>,
    widgets: HashMap<usize, WidgetSurface>,
    mesh: Option<Handle<Mesh>>,
}

static WIDGET_TEXTURES: std::sync::LazyLock<parking_lot::RwLock<HashMap<usize, (Handle<Image>, Vec2)>>> =
    std::sync::LazyLock::new(|| parking_lot::RwLock::new(HashMap::new()));

pub fn widget_texture(widget: &Instance) -> Option<(Handle<Image>, Vec2)> {
    WIDGET_TEXTURES.read().get(&widget.ptr_id()).cloned()
}

fn stable_size(layouts: &mut HashMap<usize, Vec2>, key: usize, desired: Vec2) -> Vec2 {
    let desired = desired.max(Vec2::ONE);
    let current = layouts.entry(key).or_insert_with(|| desired.round().max(Vec2::ONE));
    let ratio = desired / *current;
    if ratio.min_element() < RELAYOUT_SHRINK || ratio.max_element() > RELAYOUT_GROW {
        *current = desired.round().max(Vec2::ONE);
    }
    *current
}

fn texture_camera(commands: &mut Commands, image: &Handle<Image>, scale: f32) -> Entity {
    commands
        .spawn((
            Camera2d,
            Camera { order: -10, clear_color: ClearColorConfig::Custom(Color::NONE), ..default() },
            RenderTarget::Image(ImageRenderTarget { handle: image.clone(), scale_factor: scale }),
            RenderLayers::layer(TEXTURE_LAYER),
        ))
        .id()
}

fn prepare_widgets(
    commands: &mut Commands,
    game: &Instance,
    renderer: &mut WorldGuiRenderer,
    jobs: &mut WorldGuiJobs,
    images: &mut Assets<Image>,
    targets: &mut Query<&mut RenderTarget>,
) {
    let widgets: Vec<Instance> = crate::instance::game::get_service(game, "PluginGUI")
        .map(|service| service.children().into_iter().filter(|child| child.class_name() == "PluginWidget").collect())
        .unwrap_or_default();
    let mut seen = HashSet::new();
    let mut textures = HashMap::new();
    for widget in widgets {
        let Some(state) = widget.with_state(|state: &LayerState| state.clone()) else {
            continue;
        };
        if !state.enabled {
            continue;
        }
        let size = crate::plugin::widget_size(&widget).unwrap_or(Vec2::new(state.floating_size.x, state.floating_size.y)).max(Vec2::ONE);
        let (texture, _) = quantize(size);
        let key = widget.ptr_id();
        seen.insert(key);
        let entry = renderer.widgets.entry(key).or_insert_with(|| {
            let image = images.add(Image::new_target_texture(texture.x, texture.y, TextureFormat::Rgba8UnormSrgb, None));
            let camera = texture_camera(commands, &image, 1.0);
            WidgetSurface { camera, image, texture }
        });
        if entry.texture != texture {
            let image = images.add(Image::new_target_texture(texture.x, texture.y, TextureFormat::Rgba8UnormSrgb, None));
            if let Ok(mut target) = targets.get_mut(entry.camera) {
                *target = RenderTarget::Image(ImageRenderTarget { handle: image.clone(), scale_factor: 1.0 });
            }
            images.remove(&entry.image);
            entry.image = image;
            entry.texture = texture;
        }
        textures.insert(key, (entry.image.clone(), size / texture.as_vec2()));
        jobs.0.push(WorldJob { layer: widget.clone(), size, camera: Some(entry.camera), origin: Vec2::ZERO, order: 0, widget: true, scale: Vec2::ONE });
    }
    let stale: Vec<usize> = renderer.widgets.keys().filter(|key| !seen.contains(key)).copied().collect();
    for key in stale {
        if let Some(widget) = renderer.widgets.remove(&key) {
            commands.entity(widget.camera).try_despawn();
            images.remove(&widget.image);
        }
    }
    *WIDGET_TEXTURES.write() = textures;
}

struct View {
    cframe: CFrame,
    tan_half: f32,
    viewport: Vec2,
}

impl View {
    fn pixels_per_stud(&self, distance: f32) -> f32 {
        self.viewport.y / (2.0 * distance.max(0.01) * self.tan_half.max(0.0001))
    }

    fn project(&self, point: Vec3) -> Option<Vec2> {
        let (screen, _) = crate::input::world_to_viewport(self.cframe, (self.tan_half.atan() * 2.0).to_degrees(), self.viewport, point);
        (screen.z > 0.0).then(|| Vec2::new(screen.x, screen.y))
    }
}

fn adornee_of(layer: &Instance, state: &LayerState) -> Option<Instance> {
    state
        .adornee
        .upgrade()
        .filter(|adornee| !adornee.is_destroyed())
        .or_else(|| layer.parent().filter(|parent| parent.is_a("BasePart")))
}

fn bounds(adornee: &Instance) -> Option<(CFrame, Vec3)> {
    if let Some(part) = adornee.with_state(|state: &BasePartState| (state.cframe, state.size.to_vec3())) {
        return Some(part);
    }
    let model = adornee.cast::<Model>()?;
    model.oriented_bounding_box().map(|(cframe, size)| (cframe, size.to_vec3()))
}

fn face_axes(face: NormalId) -> (Vec3, Vec3, Vec3) {
    match face {
        NormalId::Front => (Vec3::NEG_X, Vec3::Y, Vec3::NEG_Z),
        NormalId::Back => (Vec3::X, Vec3::Y, Vec3::Z),
        NormalId::Right => (Vec3::NEG_Z, Vec3::Y, Vec3::X),
        NormalId::Left => (Vec3::Z, Vec3::Y, Vec3::NEG_X),
        NormalId::Top => (Vec3::X, Vec3::NEG_Z, Vec3::Y),
        NormalId::Bottom => (Vec3::X, Vec3::Z, Vec3::NEG_Y),
    }
}

struct Placement {
    size: Vec2,
    transform: Transform,
    double_sided: bool,
}

fn billboard(state: &LayerState, adornee: &Instance, view: &View) -> Option<(Placement, Vec3)> {
    let (cframe, size) = bounds(adornee)?;
    let camera_rotation = view.cframe.rotation;
    let half = size / 2.0;
    let offset = camera_rotation * (state.studs_offset.to_vec3() + state.extents_offset.to_vec3() * half)
        + state.studs_offset_world_space.to_vec3()
        + state.extents_offset_world_space.to_vec3() * half;
    let anchor = cframe.position + offset;
    let distance = (anchor - view.cframe.position).dot(camera_rotation * Vec3::NEG_Z);
    if distance <= 0.05 {
        return None;
    }
    let true_distance = (anchor - view.cframe.position).length();
    if state.max_distance > 0.0 && true_distance > state.max_distance {
        return None;
    }
    let mut scaled_distance = distance.max(state.distance_lower_limit);
    if state.distance_upper_limit > 0.0 {
        scaled_distance = scaled_distance.min(state.distance_upper_limit.max(state.distance_lower_limit));
    }
    if state.distance_step > 0.0 {
        scaled_distance = ((scaled_distance / state.distance_step).round() * state.distance_step).max(state.distance_step);
    }
    let ppu = view.pixels_per_stud(distance);
    let scaled_ppu = view.pixels_per_stud(scaled_distance);
    let pixels = Vec2::new(
        state.size.x.scale * scaled_ppu + state.size.x.offset,
        state.size.y.scale * scaled_ppu + state.size.y.offset,
    )
    .max(Vec2::ONE);
    let studs = pixels / ppu;
    let right = camera_rotation * Vec3::X;
    let up = camera_rotation * Vec3::Y;
    let center = anchor + right * (studs.x * state.size_offset.x) + up * (studs.y * state.size_offset.y);
    let transform = Transform { translation: center, rotation: Quat::from_mat3(&camera_rotation), scale: Vec3::new(studs.x, studs.y, 1.0) };
    Some((Placement { size: pixels, transform, double_sided: true }, center))
}

fn surface(state: &LayerState, adornee: &Instance) -> Option<Placement> {
    let (cframe, size) = adornee.with_state(|part: &BasePartState| (part.cframe, part.size.to_vec3()))?;
    let (right, up, normal) = face_axes(state.face);
    let width = (right * size).abs().max_element();
    let height = (up * size).abs().max_element();
    let depth = (normal * size).abs().max_element();
    let canvas = match state.sizing_mode {
        SurfaceGuiSizingMode::FixedSize => Vec2::new(state.canvas_size.x, state.canvas_size.y),
        SurfaceGuiSizingMode::PixelsPerStud => Vec2::new(width, height) * state.pixels_per_stud,
    }
    .max(Vec2::ONE);
    let local = normal * (depth / 2.0 + SURFACE_LIFT + state.z_offset * Z_OFFSET_STEP);
    let rotation = cframe.rotation * Mat3::from_cols(right, up, normal);
    let transform = Transform { translation: cframe.position + cframe.rotation * local, rotation: Quat::from_mat3(&rotation), scale: Vec3::new(width, height, 1.0) };
    Some(Placement { size: canvas, transform, double_sided: false })
}

fn collect(game: &Instance) -> Vec<Instance> {
    let mut layers = super::gui::collect_layers(game, "BillboardGui");
    layers.extend(super::gui::collect_layers(game, "SurfaceGui"));
    if let Some(workspace) = crate::instance::game::get_service(game, "Workspace") {
        layers.extend(
            workspace
                .cached_class_matching("world-guis", &["SurfaceGui", "BillboardGui"], |instance| matches!(instance.class_name(), "SurfaceGui" | "BillboardGui"))
                .iter()
                .filter(|instance| instance.parent().is_some_and(|parent| parent.is_a("BasePart")))
                .cloned(),
        );
    }
    layers
}

fn quantize(size: Vec2) -> (UVec2, f32) {
    let largest = size.max_element();
    let scale = if largest > MAX_TEXTURE { MAX_TEXTURE / largest } else { 1.0 };
    let physical = (size * scale).ceil().as_uvec2().max(UVec2::ONE);
    let stepped = UVec2::new(physical.x.div_ceil(TEXTURE_STEP) * TEXTURE_STEP, physical.y.div_ceil(TEXTURE_STEP) * TEXTURE_STEP);
    (stepped, scale)
}

#[allow(clippy::too_many_arguments)]
pub fn prepare_world_gui(
    mut commands: Commands,
    game: Res<ActiveGame>,
    mut renderer: ResMut<WorldGuiRenderer>,
    mut jobs: ResMut<WorldGuiJobs>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut meshes: ResMut<Assets<Mesh>>,
    cameras: Query<Entity, With<GameCamera>>,
    mut targets: Query<&mut RenderTarget>,
) {
    jobs.0.clear();
    let renderer = &mut *renderer;
    let mesh = renderer.mesh.get_or_insert_with(|| meshes.add(Rectangle::new(1.0, 1.0))).clone();
    let mut seen = HashSet::new();
    let view = game.current_camera().map(|camera| {
        let (cframe, field_of_view) = camera.read(|state| (state.cframe, state.field_of_view));
        View { cframe, tan_half: (field_of_view.to_radians() * 0.5).tan(), viewport: crate::input::snapshot().viewport_size.max(Vec2::ONE) }
    });
    let (Some(game), Some(view)) = (&game.0, view) else {
        for (_, surface) in renderer.surfaces.drain() {
            despawn(&mut commands, &mut images, &mut materials, surface);
        }
        return;
    };
    let screen_camera = cameras.iter().next();
    let mut seen_layouts = HashSet::new();
    prepare_widgets(&mut commands, game, renderer, &mut jobs, &mut images, &mut targets);
    for layer in collect(game) {
        let Some(state) = layer.with_state(|state: &LayerState| state.clone()) else {
            continue;
        };
        if !state.enabled {
            continue;
        }
        let Some(adornee) = adornee_of(&layer, &state) else {
            continue;
        };
        let is_billboard = layer.class_name() == "BillboardGui";
        if is_billboard && state.always_on_top {
            let Some((placement, center)) = billboard(&state, &adornee, &view) else {
                continue;
            };
            let Some(screen) = view.project(center) else {
                continue;
            };
            let key = layer.ptr_id();
            seen_layouts.insert(key);
            let size = stable_size(&mut renderer.layouts, key, placement.size);
            jobs.0.push(WorldJob { layer: layer.clone(), size, camera: screen_camera, origin: screen - size / 2.0, order: BILLBOARD_ORDER, widget: false, scale: placement.size / size });
            continue;
        }
        let placement = if is_billboard { billboard(&state, &adornee, &view).map(|(placement, _)| placement) } else { surface(&state, &adornee) };
        let Some(placement) = placement else {
            continue;
        };
        let key = layer.ptr_id();
        seen.insert(key);
        seen_layouts.insert(key);
        let layout_size = if is_billboard { stable_size(&mut renderer.layouts, key, placement.size) } else { placement.size };
        let (texture, scale) = quantize(layout_size);
        let entry = renderer.surfaces.entry(key).or_insert_with(|| {
            let image = images.add(Image::new_target_texture(texture.x, texture.y, TextureFormat::Rgba8UnormSrgb, None));
            let camera = texture_camera(&mut commands, &image, scale);
            let material = materials.add(StandardMaterial { base_color_texture: Some(image.clone()), alpha_mode: AlphaMode::Premultiplied, fog_enabled: false, ..default() });
            let quad = commands.spawn((Mesh3d(mesh.clone()), MeshMaterial3d(material.clone()), Transform::default(), NotShadowCaster)).id();
            Surface { camera, shown: image.clone(), image, shown_uv: Vec2::ONE, texture, scale, quad, material, look: None, fresh: true, changed_at: None, active: true }
        });
        let used = layout_size * scale / texture.as_vec2();
        let resized = entry.texture != texture || (entry.scale - scale).abs() > 1e-4;
        if resized {
            let image = images.add(Image::new_target_texture(texture.x, texture.y, TextureFormat::Rgba8UnormSrgb, None));
            if let Ok(mut target) = targets.get_mut(entry.camera) {
                *target = RenderTarget::Image(ImageRenderTarget { handle: image.clone(), scale_factor: scale });
            }
            if entry.image != entry.shown {
                images.remove(&entry.image);
            }
            entry.image = image;
            entry.texture = texture;
            entry.scale = scale;
            entry.fresh = true;
        } else if entry.shown != entry.image {
            if let Some(mut material) = materials.get_mut(&entry.material) {
                material.base_color_texture = Some(entry.image.clone());
            }
            images.remove(&entry.shown);
            entry.shown = entry.image.clone();
            entry.look = None;
        }
        if entry.shown == entry.image {
            entry.shown_uv = used;
        }
        let look = QuadLook {
            transform: placement.transform,
            uv: entry.shown_uv,
            unlit: state.light_influence <= 0.0,
            brightness: state.brightness,
            double_sided: placement.double_sided,
        };
        if entry.look.as_ref() != Some(&look) {
            commands.entity(entry.quad).insert((look.transform, Visibility::Inherited));
            if let Some(mut material) = materials.get_mut(&entry.material) {
                material.uv_transform = bevy::math::Affine2::from_scale(look.uv);
                material.unlit = look.unlit;
                material.base_color = Color::linear_rgb(look.brightness, look.brightness, look.brightness);
                material.double_sided = look.double_sided;
                material.cull_mode = if look.double_sided { None } else { Some(bevy::render::render_resource::Face::Back) };
            }
            entry.look = Some(look);
        }
        jobs.0.push(WorldJob { layer: layer.clone(), size: layout_size, camera: Some(entry.camera), origin: Vec2::ZERO, order: 0, widget: false, scale: Vec2::ONE });
    }
    renderer.layouts.retain(|key, _| seen_layouts.contains(key));
    let stale: Vec<usize> = renderer.surfaces.keys().filter(|key| !seen.contains(key)).copied().collect();
    for key in stale {
        if let Some(surface) = renderer.surfaces.remove(&key) {
            despawn(&mut commands, &mut images, &mut materials, surface);
        }
    }
}

pub fn settle_world_gui(
    mut renderer: ResMut<WorldGuiRenderer>,
    mut changes: ResMut<WorldGuiChanges>,
    mut cameras: Query<&mut Camera>,
    mut image_events: MessageReader<AssetEvent<Image>>,
    mut font_events: MessageReader<AssetEvent<Font>>,
) {
    let rendered = super::view_gate::rendered_frames();
    let changes = std::mem::take(&mut changes.0);
    let images = image_events.read().fold(false, |seen, event| seen || matches!(event, AssetEvent::Added { .. } | AssetEvent::Modified { .. }));
    let fonts = font_events.read().fold(false, |seen, event| seen || matches!(event, AssetEvent::Added { .. } | AssetEvent::Modified { .. } | AssetEvent::LoadedWithDependencies { .. }));
    let assets = images || fonts;
    for surface in renderer.surfaces.values_mut() {
        if std::mem::take(&mut surface.fresh) || assets || changes.contains(&surface.camera) {
            surface.changed_at = Some(rendered);
        }
        let pending = surface.changed_at.is_some_and(|at| !super::view_gate::ready(at));
        if !pending {
            surface.changed_at = None;
        }
        if surface.active != pending
            && let Ok(mut camera) = cameras.get_mut(surface.camera)
        {
            camera.is_active = pending;
            surface.active = pending;
        }
    }
}

fn despawn(commands: &mut Commands, images: &mut Assets<Image>, materials: &mut Assets<StandardMaterial>, surface: Surface) {
    commands.entity(surface.camera).try_despawn();
    commands.entity(surface.quad).try_despawn();
    images.remove(&surface.image);
    images.remove(&surface.shown);
    materials.remove(&surface.material);
}
