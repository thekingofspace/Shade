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

const FIRST_LAYER: usize = 64;
const MAX_TEXTURE: f32 = 2048.0;
const TEXTURE_STEP: u32 = 1;
const LIGHT_LUX: f32 = 8_000.0;
const AMBIENT_BRIGHTNESS: f32 = 900.0;

static LAYERS: LazyLock<RwLock<HashMap<usize, usize>>> = LazyLock::new(|| RwLock::new(HashMap::new()));
static TEXTURES: LazyLock<RwLock<HashMap<usize, Handle<Image>>>> = LazyLock::new(|| RwLock::new(HashMap::new()));
static LAYERS_REVISION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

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
}

#[derive(Clone, PartialEq)]
struct FrameLook {
    transform: Transform,
    fov: f32,
    ambient: Color,
    light: Color,
    direction: Vec3,
    active: bool,
}

#[derive(Resource, Default)]
pub struct ViewportRenderer {
    frames: HashMap<usize, Frame>,
    free: Vec<usize>,
    next: usize,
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

fn texture_size(size: Vec2, scale: f32) -> UVec2 {
    let physical = (size * scale).min(Vec2::splat(MAX_TEXTURE)).max(Vec2::ONE).ceil().as_uvec2();
    UVec2::new(physical.x.div_ceil(TEXTURE_STEP) * TEXTURE_STEP, physical.y.div_ceil(TEXTURE_STEP) * TEXTURE_STEP)
}

#[allow(clippy::too_many_arguments)]
pub fn prepare_viewport_frames(
    mut commands: Commands,
    game: Res<ActiveGame>,
    mut renderer: ResMut<ViewportRenderer>,
    mut images: ResMut<Assets<Image>>,
    windows: Query<&Window, With<bevy::window::PrimaryWindow>>,
    mut targets: Query<&mut RenderTarget>,
    mut projections: Query<&mut Projection>,
) {
    let scale = windows.single().map(|window| window.scale_factor()).unwrap_or(1.0);
    let frames: Vec<Instance> = game
        .0
        .as_ref()
        .and_then(|game| crate::instance::game::get_service(game, "GameUI"))
        .map(|service| service.cached_class_matching("viewport-frames", &["ViewportFrame"], |instance| instance.class_name() == "ViewportFrame").to_vec())
        .unwrap_or_default();
    let mut seen = HashSet::new();
    let renderer = &mut *renderer;
    for frame in frames {
        let Some(state) = frame.with_state(|state: &GuiObjectState| state.clone()) else {
            continue;
        };
        let key = frame.ptr_id();
        seen.insert(key);
        let size = Vec2::new(state.computed.size.x, state.computed.size.y);
        let texture = texture_size(size, scale);
        if !renderer.frames.contains_key(&key) {
            let layer = renderer.allocate();
            let image = images.add(Image::new_target_texture(texture.x, texture.y, TextureFormat::Rgba8UnormSrgb, None));
            let layers = RenderLayers::from_layers(&[layer]);
            let camera = commands
                .spawn((
                    Camera3d::default(),
                    Camera { order: -20, clear_color: ClearColorConfig::Custom(Color::NONE), ..default() },
                    RenderTarget::Image(ImageRenderTarget { handle: image.clone(), scale_factor: 1.0 }),
                    Projection::Perspective(PerspectiveProjection::default()),
                    Tonemapping::TonyMcMapface,
                    AmbientLight::default(),
                    Msaa::Sample4,
                    Transform::default(),
                    layers.clone(),
                ))
                .id();
            let light = commands.spawn((DirectionalLight { illuminance: LIGHT_LUX, shadow_maps_enabled: false, ..default() }, Transform::default(), layers)).id();
            renderer.frames.insert(key, Frame { layer, camera, light, image, texture, look: None });
        }
        let entry = renderer.frames.get_mut(&key).expect("frame inserted above");
        if entry.texture != texture {
            let image = images.add(Image::new_target_texture(texture.x, texture.y, TextureFormat::Rgba8UnormSrgb, None));
            if let Ok(mut target) = targets.get_mut(entry.camera) {
                *target = RenderTarget::Image(ImageRenderTarget { handle: image.clone(), scale_factor: 1.0 });
            }
            images.remove(&entry.image);
            entry.image = image;
            entry.texture = texture;
        }
        let camera = state.current_camera.upgrade().filter(|camera| !camera.is_destroyed());
        let (cframe, fov) = camera
            .as_ref()
            .and_then(|camera| camera.with_state(|camera: &CameraState| (camera.cframe, camera.field_of_view)))
            .unwrap_or((crate::datatypes::CFrame::IDENTITY, 70.0));
        let direction = state.light_direction.to_vec3();
        let direction = if direction.length_squared() > 1e-6 { direction.normalize() } else { Vec3::NEG_Y };
        let look = FrameLook {
            transform: cframe.to_transform(),
            fov,
            ambient: state.ambient.to_bevy(),
            light: state.light_color.to_bevy(),
            direction,
            active: camera.is_some() && state.visible && size.x >= 1.0 && size.y >= 1.0,
        };
        if entry.look.as_ref() != Some(&look) {
            commands.entity(entry.camera).insert((
                look.transform,
                Camera { order: -20, clear_color: ClearColorConfig::Custom(Color::NONE), is_active: look.active, ..default() },
                AmbientLight { color: look.ambient, brightness: AMBIENT_BRIGHTNESS, ..default() },
            ));
            if let Ok(mut projection) = projections.get_mut(entry.camera) {
                *projection = Projection::Perspective(PerspectiveProjection { fov: look.fov.to_radians(), ..default() });
            }
            let light_transform = Transform::default().looking_to(look.direction, if look.direction.y.abs() > 0.99 { Vec3::Z } else { Vec3::Y });
            commands.entity(entry.light).insert((light_transform, DirectionalLight { illuminance: LIGHT_LUX, color: look.light, shadow_maps_enabled: false, ..default() }));
            entry.look = Some(look);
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
