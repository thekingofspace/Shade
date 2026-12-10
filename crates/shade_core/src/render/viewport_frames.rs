use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use bevy::camera::visibility::RenderLayers;
use bevy::camera::{ImageRenderTarget, RenderTarget};
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::light::{AmbientLight, DirectionalLight};
use bevy::prelude::*;
use bevy::render::render_resource::TextureFormat;
use parking_lot::RwLock;

use super::ActiveGame;
use crate::instance::Instance;
use crate::instance::classes::CameraState;
use crate::instance::gui::GuiObjectState;

pub const FIRST_LAYER: usize = 64;
const MAX_TEXTURE: f32 = 2048.0;
const TEXTURE_STEP: u32 = 1;
const LIGHT_LUX: f32 = 8_000.0;
const AMBIENT_BRIGHTNESS: f32 = 900.0;
const VIEWPORT_MSAA: Msaa = Msaa::Sample4;

static LAYERS: LazyLock<RwLock<HashMap<usize, usize>>> = LazyLock::new(|| RwLock::new(HashMap::new()));
static TEXTURES: LazyLock<RwLock<HashMap<usize, Handle<Image>>>> = LazyLock::new(|| RwLock::new(HashMap::new()));
static LAYERS_REVISION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static DRAWN: LazyLock<RwLock<HashSet<usize>>> = LazyLock::new(|| RwLock::new(HashSet::new()));

pub fn set_drawn(drawn: HashSet<usize>) {
    let mut current = DRAWN.write();
    if *current != drawn {
        *current = drawn;
    }
}

pub fn is_drawn(frame: &Instance) -> bool {
    DRAWN.read().contains(&frame.ptr_id())
}

pub fn has_layers() -> bool {
    !LAYERS.read().is_empty()
}

pub fn layers_revision() -> u64 {
    LAYERS_REVISION.load(std::sync::atomic::Ordering::Acquire)
}

pub fn layer_for(part: &Instance) -> Option<usize> {
    let layers = LAYERS.read();
    if layers.is_empty() {
        return None;
    }
    part.ancestors().find(|ancestor| ancestor.class_name() == "ViewportFrame").and_then(|frame| layers.get(&frame.ptr_id()).copied())
}

pub fn texture_for(frame: &Instance) -> Option<Handle<Image>> {
    TEXTURES.read().get(&frame.ptr_id()).cloned()
}

fn all_frames(game: &Instance) -> Vec<Instance> {
    let mut frames = Vec::new();
    for service in ["GameUI", "Workspace"] {
        if let Some(service) = crate::instance::game::get_service(game, service) {
            frames.extend(service.cached_class_matching("viewport-frames", &["ViewportFrame"], |instance| instance.class_name() == "ViewportFrame").iter().cloned());
        }
    }
    frames
}

pub fn viewport_parts(game: &Instance) -> Vec<Instance> {
    let Some(service) = crate::instance::game::get_service(game, "GameUI") else {
        return Vec::new();
    };
    service
        .cached_class_matching("viewport-frames", &["ViewportFrame"], |instance| instance.class_name() == "ViewportFrame")
        .iter()
        .flat_map(|frame| frame.cached_matching("parts", |instance| instance.is_a("BasePart")).to_vec())
        .collect()
}

struct Frame {
    layer: usize,
    camera: Entity,
    light: Entity,
    image: Handle<Image>,
    texture: UVec2,
    look: Option<FrameLook>,
    instances: Vec<Instance>,
    subtree: Option<u64>,
    content: Option<u64>,
    changed_at: Option<u64>,
    shown: bool,
    active: bool,
}

#[derive(Clone, PartialEq)]
struct FrameLook {
    transform: Transform,
    fov: f32,
    ambient: Color,
    light: Color,
    direction: Vec3,
}

impl Frame {
    fn content(&mut self, frame: &Instance) -> u64 {
        let subtree = frame.subtree_revision();
        if self.subtree != Some(subtree) {
            self.instances = frame.descendants();
            self.subtree = Some(subtree);
        }
        self.instances.iter().fold(subtree, |total, instance| total.wrapping_add(instance.revision()))
    }
}

#[derive(Resource, Default)]
pub struct ViewportRenderer {
    frames: HashMap<usize, Frame>,
    free: Vec<usize>,
    next: usize,
    textures: u64,
}

impl ViewportRenderer {
    fn allocate(&mut self) -> usize {
        self.free.pop().unwrap_or_else(|| {
            let layer = FIRST_LAYER + self.next;
            self.next += 1;
            layer
        })
    }
}

pub fn prune_light_cascades(views: Query<Option<&RenderLayers>, With<Camera>>, mut lights: Query<(&mut bevy::light::cascade::Cascades, Option<&RenderLayers>), With<DirectionalLight>>) {
    for (mut cascades, light_layers) in &mut lights {
        let light_layers = light_layers.cloned().unwrap_or_default();
        let lit = |view: &Entity| views.get(*view).map(|layers| layers.cloned().unwrap_or_default().intersects(&light_layers)).unwrap_or(true);
        if cascades.cascades.keys().all(lit) {
            continue;
        }
        cascades.cascades.retain(|view, _| lit(view));
    }
}

fn camera_bundle(active: bool) -> Camera {
    Camera { order: -20, clear_color: ClearColorConfig::Custom(Color::NONE), is_active: active, ..default() }
}

fn texture_size(size: Vec2, scale: f32) -> UVec2 {
    let physical = (size * scale).min(Vec2::splat(MAX_TEXTURE)).max(Vec2::ONE).ceil().as_uvec2();
    UVec2::new(physical.x.div_ceil(TEXTURE_STEP) * TEXTURE_STEP, physical.y.div_ceil(TEXTURE_STEP) * TEXTURE_STEP)
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn prepare_viewport_frames(
    mut commands: Commands,
    game: Res<ActiveGame>,
    mut renderer: ResMut<ViewportRenderer>,
    mut images: ResMut<Assets<Image>>,
    textures: Res<super::textures::TextureCache>,
    windows: Query<&Window, With<bevy::window::PrimaryWindow>>,
    mut targets: Query<&mut RenderTarget>,
    mut projections: Query<&mut Projection>,
    mut cameras: Query<&mut Camera>,
    moved: Query<
        &RenderLayers,
        Or<(
            Changed<Mesh3d>,
            Changed<GlobalTransform>,
            Changed<Visibility>,
            Changed<RenderLayers>,
            Changed<MeshMaterial3d<super::shadow_dither::PartMaterial>>,
            Changed<MeshMaterial3d<super::shad::ShadMaterial>>,
        )>,
    >,
    shaded: Query<&RenderLayers, With<MeshMaterial3d<super::shad::ShadMaterial>>>,
    mut image_events: MessageReader<AssetEvent<Image>>,
    mut mesh_events: MessageReader<AssetEvent<Mesh>>,
) {
    let scale = windows.single().map(|window| window.scale_factor()).unwrap_or(1.0);
    let frames = game.0.as_ref().map(all_frames).unwrap_or_default();
    let renderer = &mut *renderer;
    let images_modified = image_events.read().fold(false, |modified, event| modified || matches!(event, AssetEvent::Modified { .. }));
    let meshes_modified = mesh_events.read().fold(false, |modified, event| modified || matches!(event, AssetEvent::Modified { .. }));
    let textures_loaded = std::mem::replace(&mut renderer.textures, textures.revision()) != textures.revision();
    let assets_changed = images_modified || meshes_modified || textures_loaded;
    let mut touched: HashSet<usize> = HashSet::new();
    let mut live: HashSet<usize> = HashSet::new();
    if !renderer.frames.is_empty() {
        for layers in &moved {
            touched.extend(layers.iter().filter(|layer| *layer >= FIRST_LAYER));
        }
        for layers in &shaded {
            live.extend(layers.iter().filter(|layer| *layer >= FIRST_LAYER));
        }
    }
    let rendered = super::view_gate::rendered_frames();
    let mut seen = HashSet::new();
    for frame in frames {
        let Some(state) = frame.with_state(|state: &GuiObjectState| (state.computed.size, state.current_camera.clone(), state.ambient, state.light_color, state.light_direction)) else {
            continue;
        };
        let (computed_size, current_camera, ambient, light_color, light_direction) = state;
        let key = frame.ptr_id();
        seen.insert(key);
        let size = Vec2::new(computed_size.x, computed_size.y);
        let texture = texture_size(size, scale);
        if !renderer.frames.contains_key(&key) {
            let layer = renderer.allocate();
            let image = images.add(Image::new_target_texture(texture.x, texture.y, TextureFormat::Rgba8UnormSrgb, None));
            let layers = RenderLayers::from_layers(&[layer]);
            let camera = commands
                .spawn((
                    Camera3d::default(),
                    camera_bundle(false),
                    RenderTarget::Image(ImageRenderTarget { handle: image.clone(), scale_factor: 1.0 }),
                    Projection::Perspective(PerspectiveProjection::default()),
                    Tonemapping::TonyMcMapface,
                    AmbientLight::default(),
                    VIEWPORT_MSAA,
                    Transform::default(),
                    layers.clone(),
                ))
                .id();
            let light = commands.spawn((DirectionalLight { illuminance: LIGHT_LUX, shadow_maps_enabled: false, ..default() }, Transform::default(), layers)).id();
            renderer.frames.insert(
                key,
                Frame { layer, camera, light, image, texture, look: None, instances: Vec::new(), subtree: None, content: None, changed_at: None, shown: false, active: false },
            );
        }
        let entry = renderer.frames.get_mut(&key).expect("frame inserted above");
        let mut changed = assets_changed || touched.contains(&entry.layer);
        if entry.texture != texture {
            let image = images.add(Image::new_target_texture(texture.x, texture.y, TextureFormat::Rgba8UnormSrgb, None));
            if let Ok(mut target) = targets.get_mut(entry.camera) {
                *target = RenderTarget::Image(ImageRenderTarget { handle: image.clone(), scale_factor: 1.0 });
            }
            images.remove(&entry.image);
            entry.image = image;
            entry.texture = texture;
            changed = true;
        }
        let camera = current_camera.upgrade().filter(|camera| !camera.is_destroyed());
        let (cframe, fov) = camera
            .as_ref()
            .and_then(|camera| camera.with_state(|camera: &CameraState| (camera.cframe, camera.field_of_view)))
            .unwrap_or((crate::datatypes::CFrame::IDENTITY, 70.0));
        let direction = light_direction.to_vec3();
        let direction = if direction.length_squared() > 1e-6 { direction.normalize() } else { Vec3::NEG_Y };
        let look = FrameLook { transform: cframe.to_transform(), fov, ambient: ambient.to_bevy(), light: light_color.to_bevy(), direction };
        if entry.look.as_ref() != Some(&look)
            && let Ok(mut projection) = projections.get_mut(entry.camera)
        {
            commands.entity(entry.camera).insert((look.transform, AmbientLight { color: look.ambient, brightness: AMBIENT_BRIGHTNESS, ..default() }));
            *projection = Projection::Perspective(PerspectiveProjection { fov: look.fov.to_radians(), ..default() });
            let light_transform = Transform::default().looking_to(look.direction, if look.direction.y.abs() > 0.99 { Vec3::Z } else { Vec3::Y });
            commands.entity(entry.light).insert((light_transform, DirectionalLight { illuminance: LIGHT_LUX, color: look.light, shadow_maps_enabled: false, ..default() }));
            entry.look = Some(look);
            changed = true;
        }
        let content = entry.content(&frame);
        if entry.content != Some(content) {
            entry.content = Some(content);
            changed = true;
        }
        let shown = is_drawn(&frame) && camera.is_some() && size.x >= 1.0 && size.y >= 1.0;
        changed |= shown && !entry.shown;
        entry.shown = shown;
        if changed {
            entry.changed_at = Some(rendered);
        }
        let pending = entry.changed_at.is_some_and(|at| !super::view_gate::ready(at));
        if !pending {
            entry.changed_at = None;
        }
        let active = shown && (pending || live.contains(&entry.layer));
        if active != entry.active
            && let Ok(mut camera) = cameras.get_mut(entry.camera)
        {
            camera.is_active = active;
            entry.active = active;
        }
    }
    let stale: Vec<usize> = renderer.frames.keys().filter(|key| !seen.contains(key)).copied().collect();
    for key in stale {
        if let Some(frame) = renderer.frames.remove(&key) {
            commands.entity(frame.camera).try_despawn();
            commands.entity(frame.light).try_despawn();
            images.remove(&frame.image);
            renderer.free.push(frame.layer);
        }
    }
    let layers: HashMap<usize, usize> = renderer.frames.iter().map(|(key, frame)| (*key, frame.layer)).collect();
    let mut published = LAYERS.write();
    if *published != layers {
        *published = layers;
        LAYERS_REVISION.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
    }
    drop(published);
    *TEXTURES.write() = renderer.frames.iter().map(|(key, frame)| (*key, frame.image.clone())).collect();
}
