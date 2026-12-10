use std::sync::LazyLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use bevy::anti_alias::contrast_adaptive_sharpening::ContrastAdaptiveSharpening;
use bevy::anti_alias::fxaa::{Fxaa, Sensitivity};
use bevy::anti_alias::taa::TemporalAntiAliasing;
use bevy::camera::visibility::RenderLayers;
use bevy::camera::{ImageRenderTarget, RenderTarget};
use bevy::core_pipeline::prepass::{DeferredPrepass, DepthPrepass, MotionVectorPrepass, NormalPrepass};
use bevy::image::ImageSampler;
use bevy::pbr::{ScreenSpaceAmbientOcclusion, ScreenSpaceTransmission, ScreenSpaceTransmissionQuality};
use bevy::post_process::motion_blur::MotionBlur;
use bevy::prelude::*;
use bevy::render::camera::{MipBias, TemporalJitter};
use bevy::render::render_resource::TextureFormat;
use bevy::window::{MonitorSelection, PresentMode, PrimaryWindow, VideoModeSelection, WindowPosition};

use super::environment::Environment;
use super::{ActiveGame, GameCamera};
use crate::enums::{AntiAliasingMode, LightingTechnology, UpscaleFilter};
use crate::instance::classes::RunServiceState;

const FRAME_RATE_SMOOTHING: f32 = 0.1;
const SPIN_MARGIN: Duration = Duration::from_micros(1500);
const UPSCALE_LAYER: usize = 30;
const SCALE_EPSILON: f32 = 0.001;
const WINDOW_SETTLE_SECONDS: f32 = 0.5;

#[derive(Resource, Clone, Copy, Default)]
pub struct DisplayControl {
    pub window: bool,
}

#[derive(Default)]
struct WindowLook {
    default_title: String,
    title: String,
    default_icon: String,
    icon: String,
    revision: u64,
}

static WINDOW_LOOK: LazyLock<parking_lot::Mutex<WindowLook>> = LazyLock::new(Default::default);

pub fn set_window_defaults(title: impl Into<String>, icon: impl Into<String>) {
    let mut look = WINDOW_LOOK.lock();
    look.default_title = title.into();
    look.default_icon = icon.into();
    look.title.clear();
    look.icon.clear();
    look.revision += 1;
}

pub fn window_title() -> String {
    let look = WINDOW_LOOK.lock();
    if look.title.is_empty() { look.default_title.clone() } else { look.title.clone() }
}

pub fn set_window_title(title: String) {
    let mut look = WINDOW_LOOK.lock();
    look.title = title;
    look.revision += 1;
}

pub fn window_icon() -> String {
    let look = WINDOW_LOOK.lock();
    if look.icon.is_empty() { look.default_icon.clone() } else { look.icon.clone() }
}

pub fn set_window_icon(icon: String) {
    let mut look = WINDOW_LOOK.lock();
    look.icon = icon;
    look.revision += 1;
}

fn look_revision() -> u64 {
    WINDOW_LOOK.lock().revision
}

pub fn decode_icon(bytes: &[u8]) -> Option<(Vec<u8>, u32, u32)> {
    let image = image::load_from_memory(bytes).ok()?;
    let image = if image.width().max(image.height()) > 256 { image.thumbnail(256, 256) } else { image };
    let rgba = image.into_rgba8();
    let (width, height) = rgba.dimensions();
    Some((rgba.into_raw(), width, height))
}

type DecodedIcon = Option<(Vec<u8>, u32, u32)>;

#[derive(Default)]
pub struct LookState {
    revision: u64,
    window: Option<Entity>,
    applied: Option<(Entity, String)>,
    decoded: Option<(String, DecodedIcon)>,
    loading: Option<(String, crossbeam_channel::Receiver<DecodedIcon>)>,
}

pub fn apply_window_look(
    _main_thread: bevy::ecs::system::NonSendMarker,
    control: Res<DisplayControl>,
    project: Option<Res<crate::scene::ActiveProject>>,
    mut windows: Query<(Entity, &mut Window), With<PrimaryWindow>>,
    mut state: Local<LookState>,
) {
    if !control.window {
        return;
    }
    let Ok((entity, mut window)) = windows.single_mut() else {
        return;
    };
    let revision = look_revision();
    if state.revision != revision || state.window != Some(entity) {
        state.revision = revision;
        state.window = Some(entity);
        let title = window_title();
        if !title.is_empty() && window.title != title {
            window.title = title;
        }
    }
    let icon = window_icon();
    if state.applied.as_ref().is_some_and(|(window, path)| *window == entity && *path == icon) {
        return;
    }
    if state.decoded.as_ref().is_none_or(|(path, _)| *path != icon) {
        if icon.is_empty() || project.is_none() {
            state.decoded = Some((icon.clone(), None));
        } else if state.loading.as_ref().is_none_or(|(path, _)| *path != icon) {
            let path = project.as_ref().map(|project| project.vfs.root().join(&icon)).unwrap_or_default();
            let (sender, receiver) = crossbeam_channel::bounded(1);
            crate::tasks::spawn_blocking(move || {
                let decoded = crate::pack::read(&path).ok().and_then(|bytes| decode_icon(&bytes));
                let _ = sender.send(decoded);
            });
            state.loading = Some((icon.clone(), receiver));
        }
        if let Some((path, receiver)) = &state.loading
            && let Ok(decoded) = receiver.try_recv()
        {
            state.decoded = Some((path.clone(), decoded));
            state.loading = None;
        }
    }
    let Some((path, decoded)) = state.decoded.clone().filter(|(path, _)| *path == icon) else {
        return;
    };
    let applied = bevy::winit::WINIT_WINDOWS.with_borrow(|windows| match windows.get_window(entity) {
        Some(window) => {
            let icon = decoded.and_then(|(rgba, width, height)| winit::window::Icon::from_rgba(rgba, width, height).ok());
            if icon.is_some() || state.applied.is_some() {
                window.set_window_icon(icon);
            }
            true
        }
        None => false,
    });
    if applied {
        state.applied = Some((entity, path));
    }
}

static CENTER_WINDOW: AtomicBool = AtomicBool::new(false);
static SCREEN_SIZE: parking_lot::RwLock<Vec2> = parking_lot::RwLock::new(Vec2::ZERO);

static REFRESH_RATE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

pub fn screen_size() -> Vec2 {
    *SCREEN_SIZE.read()
}

pub fn refresh_rate() -> f64 {
    REFRESH_RATE.load(std::sync::atomic::Ordering::Relaxed) as f64 / 1000.0
}

pub fn request_center_window() {
    CENTER_WINDOW.store(true, Ordering::Release);
}

fn run_service(game: &ActiveGame) -> Option<crate::instance::Instance> {
    crate::instance::game::get_service(game.0.as_ref()?, "RunService")
}

fn settings(game: &ActiveGame) -> RunServiceState {
    run_service(game).and_then(|service| service.with_state(|state: &RunServiceState| state.clone())).unwrap_or_default()
}

pub fn measure_frame_rate(game: Res<ActiveGame>, time: Res<Time>, mut smoothed: Local<f32>) {
    let delta = time.delta_secs();
    if delta <= 0.0 {
        return;
    }
    let current = 1.0 / delta;
    *smoothed = if *smoothed <= 0.0 { current } else { *smoothed + (current - *smoothed) * FRAME_RATE_SMOOTHING };
    if let Some(service) = run_service(&game) {
        let rate = smoothed.round();
        service.with_state_mut(|state: &mut RunServiceState| state.frame_rate = rate);
    }
}

pub fn limit_frame_rate(game: Res<ActiveGame>, mut last: Local<Option<Instant>>) {
    let cap = settings(&game).max_frame_rate;
    let now = Instant::now();
    if cap <= 0.0 || crate::clock::is_manual() {
        *last = Some(now);
        return;
    }
    let frame = Duration::from_secs_f64(1.0 / cap as f64);
    if let Some(previous) = *last {
        let deadline = previous + frame;
        if let Some(remaining) = deadline.checked_duration_since(now) {
            if remaining > SPIN_MARGIN {
                std::thread::sleep(remaining - SPIN_MARGIN);
            }
            while Instant::now() < deadline {
                std::hint::spin_loop();
            }
        }
        *last = Some(if now > deadline + frame { Instant::now() } else { deadline });
    } else {
        *last = Some(now);
    }
}

const TRANSMISSION_STEPS: usize = 2;

#[derive(Component, Clone, Copy, PartialEq)]
pub struct AppliedVisuals {
    occlusion: bool,
    occlusion_detail: super::quality::Detail,
    mode: AntiAliasingMode,
    sharpening: f32,
}

#[derive(Component, Clone, Copy, Default, PartialEq, Debug)]
pub struct AntiAliasingPrepasses {
    depth: bool,
    normal: bool,
    motion: bool,
}

type AntiAliasingCamera<'a> = (
    Entity,
    Option<&'a AppliedVisuals>,
    Option<&'a AntiAliasingPrepasses>,
    Has<DepthPrepass>,
    Has<NormalPrepass>,
    Has<MotionVectorPrepass>,
    Has<DeferredPrepass>,
    Has<MotionBlur>,
);

pub fn apply_anti_aliasing(
    mut commands: Commands,
    game: Res<ActiveGame>,
    environment: Res<Environment>,
    cameras: Query<AntiAliasingCamera, super::hooks::GameViews>,
    media: Query<(), With<super::medium::MediumVisual>>,
    highlights: Query<(), With<super::highlight::HighlightComposite>>,
) {
    let settings = settings(&game);
    let realistic = environment.technology == LightingTechnology::Realistic;
    let mode = match settings.anti_aliasing {
        AntiAliasingMode::Automatic if realistic => AntiAliasingMode::FXAA,
        AntiAliasingMode::Automatic => AntiAliasingMode::MSAA,
        other => other,
    };
    let reflections = super::post_extras::reflections_enabled(environment.post.as_ref());
    let mode = if mode == AntiAliasingMode::MSAA && reflections { AntiAliasingMode::FXAA } else { mode };
    let desired = AppliedVisuals {
        occlusion: realistic && mode != AntiAliasingMode::MSAA && environment.quality.ambient_occlusion,
        occlusion_detail: environment.quality.occlusion_detail,
        mode,
        sharpening: settings.sharpening,
    };
    let temporal = mode == AntiAliasingMode::TAA;
    let depth_wanted_elsewhere = reflections || !media.is_empty() || !highlights.is_empty();
    let motion_wanted_elsewhere = environment.post.as_ref().is_some_and(|post| post.motion_blur);
    for (camera, applied, added, has_depth, has_normal, has_motion, deferred, blur) in &cameras {
        if applied == Some(&desired) {
            continue;
        }
        let mut added = added.copied().unwrap_or_default();
        if desired.occlusion || temporal {
            added.depth |= !has_depth;
        }
        added.normal |= desired.occlusion && !has_normal;
        added.motion |= temporal && !has_motion;
        let mut entity = commands.entity(camera);
        if added.normal && !desired.occlusion {
            entity.remove::<NormalPrepass>();
            added.normal = false;
        }
        if added.motion && !temporal && !blur && !motion_wanted_elsewhere {
            entity.remove::<MotionVectorPrepass>();
            added.motion = false;
        }
        if added.depth && !desired.occlusion && !temporal && !deferred && !depth_wanted_elsewhere {
            entity.remove::<DepthPrepass>();
            added.depth = false;
        }
        entity.insert(added);
        entity.remove::<(ScreenSpaceAmbientOcclusion, Fxaa, TemporalAntiAliasing, TemporalJitter, MipBias, ContrastAdaptiveSharpening)>();
        entity.insert(if mode == AntiAliasingMode::MSAA { Msaa::Sample4 } else { Msaa::Off });
        entity.insert(ScreenSpaceTransmission {
            steps: TRANSMISSION_STEPS,
            quality: if mode == AntiAliasingMode::TAA { ScreenSpaceTransmissionQuality::High } else { ScreenSpaceTransmissionQuality::Medium },
        });
        if desired.occlusion {
            entity.insert(ScreenSpaceAmbientOcclusion { quality_level: super::quality::occlusion_quality(desired.occlusion_detail), ..default() });
        }
        match mode {
            AntiAliasingMode::FXAA => {
                entity.insert(Fxaa { enabled: true, edge_threshold: Sensitivity::Extreme, edge_threshold_min: Sensitivity::Extreme });
            }
            AntiAliasingMode::TAA => {
                entity.insert(TemporalAntiAliasing::default());
            }
            _ => {}
        }
        if desired.sharpening > 0.0 {
            entity.insert(ContrastAdaptiveSharpening { enabled: true, sharpening_strength: desired.sharpening.clamp(0.0, 1.0), denoise: false });
        }
        entity.insert(desired);
    }
}

#[derive(Default, PartialEq, Clone)]
pub struct AppliedWindow {
    vsync: Option<bool>,
    mode: Option<crate::enums::WindowMode>,
    size: Option<crate::datatypes::Vector2>,
    position: Option<crate::datatypes::Vector2>,
    resizable: Option<bool>,
}

pub fn apply_window_settings(
    control: Res<DisplayControl>,
    game: Res<ActiveGame>,
    mut windows: Query<&mut Window, With<PrimaryWindow>>,
    monitors: Query<(&bevy::window::Monitor, Has<bevy::window::PrimaryMonitor>)>,
    time: Res<Time>,
    mut settled: Local<f32>,
    mut applied: Local<AppliedWindow>,
) {
    if let Some((monitor, _)) = monitors.iter().find(|(_, primary)| *primary).or_else(|| monitors.iter().next()) {
        let scale = monitor.scale_factor.max(0.1) as f32;
        let size = Vec2::new(monitor.physical_width as f32, monitor.physical_height as f32) / scale;
        if *SCREEN_SIZE.read() != size {
            *SCREEN_SIZE.write() = size;
        }
        REFRESH_RATE.store(monitor.refresh_rate_millihertz.unwrap_or(0), std::sync::atomic::Ordering::Relaxed);
    }
    if !control.window {
        return;
    }
    let Ok(mut window) = windows.single_mut() else {
        return;
    };
    if *settled < WINDOW_SETTLE_SECONDS {
        *settled += time.delta_secs();
        return;
    }
    let settings = settings(&game);
    if applied.vsync != Some(settings.vsync) {
        window.present_mode = if settings.vsync { PresentMode::AutoVsync } else { PresentMode::AutoNoVsync };
        applied.vsync = Some(settings.vsync);
    }
    if applied.mode != Some(settings.window_mode) {
        use crate::enums::WindowMode as Mode;
        window.mode = match settings.window_mode {
            Mode::Windowed | Mode::BorderlessWindow => bevy::window::WindowMode::Windowed,
            Mode::BorderlessFullscreen => bevy::window::WindowMode::BorderlessFullscreen(MonitorSelection::Current),
            Mode::Fullscreen => bevy::window::WindowMode::Fullscreen(MonitorSelection::Current, VideoModeSelection::Current),
        };
        window.decorations = settings.window_mode == Mode::Windowed;
        applied.mode = Some(settings.window_mode);
    }
    if applied.resizable != Some(settings.resizable) {
        window.resizable = settings.resizable;
        applied.resizable = Some(settings.resizable);
    }
    if applied.size != Some(settings.window_size) {
        if settings.window_size.x >= 1.0 && settings.window_size.y >= 1.0 {
            window.resolution.set(settings.window_size.x, settings.window_size.y);
        }
        applied.size = Some(settings.window_size);
    }
    if applied.position != Some(settings.window_position) {
        if settings.window_position.x >= 0.0 && settings.window_position.y >= 0.0 {
            window.position = WindowPosition::At(IVec2::new(settings.window_position.x as i32, settings.window_position.y as i32));
        }
        applied.position = Some(settings.window_position);
    }
    if CENTER_WINDOW.swap(false, Ordering::AcqRel) {
        window.position = WindowPosition::Centered(MonitorSelection::Current);
    }
}

#[derive(Default)]
pub struct Scaler {
    image: Option<Handle<Image>>,
    key: Option<(UVec2, UpscaleFilter)>,
    camera: Option<Entity>,
    sprite: Option<Entity>,
}

pub fn apply_render_scale(
    mut commands: Commands,
    control: Res<DisplayControl>,
    game: Res<ActiveGame>,
    windows: Query<&Window, With<PrimaryWindow>>,
    mut images: ResMut<Assets<Image>>,
    mut targets: Query<&mut RenderTarget, With<GameCamera>>,
    mut sprites: Query<&mut Sprite>,
    mut scaler: Local<Scaler>,
) {
    let settings = settings(&game);
    let scale = settings.render_scale.clamp(0.25, 2.0);
    let Ok(window) = windows.single() else {
        return;
    };
    if !control.window || (scale - 1.0).abs() < SCALE_EPSILON {
        if scaler.image.take().is_some() {
            for mut target in &mut targets {
                *target = RenderTarget::default();
            }
            for entity in [scaler.camera.take(), scaler.sprite.take()].into_iter().flatten() {
                commands.entity(entity).despawn();
            }
            scaler.key = None;
        }
        return;
    }
    let physical = UVec2::new(window.physical_width().max(1), window.physical_height().max(1));
    let size = (physical.as_vec2() * scale).round().as_uvec2().max(UVec2::ONE);
    let key = (size, settings.upscale_filter);
    if scaler.key != Some(key) {
        let mut image = Image::new_target_texture(size.x, size.y, TextureFormat::Bgra8UnormSrgb, None);
        image.sampler = if settings.upscale_filter == UpscaleFilter::Nearest { ImageSampler::nearest() } else { ImageSampler::linear() };
        let handle = images.add(image);
        if let Some(previous) = scaler.image.replace(handle.clone()) {
            images.remove(&previous);
        }
        for mut target in &mut targets {
            *target = RenderTarget::Image(ImageRenderTarget { handle: handle.clone(), scale_factor: scale });
        }
        match scaler.sprite.and_then(|entity| sprites.get_mut(entity).ok()) {
            Some(mut sprite) => sprite.image = handle,
            None => {
                let layer = RenderLayers::layer(UPSCALE_LAYER);
                scaler.camera = Some(commands.spawn((Camera2d, Camera { order: 1, ..default() }, layer.clone())).id());
                scaler.sprite = Some(commands.spawn((Sprite { image: handle, ..default() }, layer)).id());
            }
        }
        scaler.key = Some(key);
    }
    if let Some(mut sprite) = scaler.sprite.and_then(|entity| sprites.get_mut(entity).ok()) {
        let wanted = Some(Vec2::new(window.width(), window.height()));
        if sprite.custom_size != wanted {
            sprite.custom_size = wanted;
        }
    }
}

static OPEN_WINDOW: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn request_open_window() {
    OPEN_WINDOW.store(true, std::sync::atomic::Ordering::Release);
}

#[derive(Resource, Default)]
pub struct DeferredWindow(pub Option<Window>);

pub fn open_window_when_requested(mut commands: Commands, deferred: Option<ResMut<DeferredWindow>>, mut windows: Query<&mut Window, With<PrimaryWindow>>) {
    if !OPEN_WINDOW.swap(false, std::sync::atomic::Ordering::AcqRel) {
        return;
    }
    if let Some(mut deferred) = deferred
        && let Some(window) = deferred.0.take()
    {
        commands.spawn((window, PrimaryWindow));
        return;
    }
    for mut window in &mut windows {
        if !window.visible {
            window.visible = true;
        }
    }
}

pub fn exit_after_primary_closed(windows: Query<(), With<PrimaryWindow>>, mut opened: Local<bool>, mut commands: Commands) {
    if !windows.is_empty() {
        *opened = true;
    } else if *opened {
        commands.write_message(bevy::app::AppExit::Success);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn prepasses(app: &App, camera: Entity) -> (bool, bool, bool) {
        let entity = app.world().entity(camera);
        (entity.contains::<DepthPrepass>(), entity.contains::<NormalPrepass>(), entity.contains::<ScreenSpaceAmbientOcclusion>())
    }

    fn set_technology(app: &mut App, technology: LightingTechnology) {
        app.world_mut().resource_mut::<Environment>().technology = technology;
        app.update();
    }

    fn app() -> App {
        let mut app = App::new();
        app.init_resource::<ActiveGame>().init_resource::<Environment>().add_systems(Update, apply_anti_aliasing);
        app
    }

    #[test]
    fn prepasses_added_for_ambient_occlusion_leave_with_it() {
        let mut app = app();
        let camera = app.world_mut().spawn(GameCamera).id();
        set_technology(&mut app, LightingTechnology::Realistic);
        assert_eq!(prepasses(&app, camera), (true, true, true));
        set_technology(&mut app, LightingTechnology::Soft);
        assert_eq!(prepasses(&app, camera), (false, false, false), "Soft drops the prepasses SSAO brought");
        set_technology(&mut app, LightingTechnology::Realistic);
        assert_eq!(prepasses(&app, camera), (true, true, true));
        let medium = app.world_mut().spawn(super::super::medium::MediumVisual).id();
        set_technology(&mut app, LightingTechnology::Soft);
        assert_eq!(prepasses(&app, camera), (true, false, false), "an effect medium still reads the depth prepass");
        app.world_mut().despawn(medium);
        set_technology(&mut app, LightingTechnology::Realistic);
        set_technology(&mut app, LightingTechnology::Soft);
        assert_eq!(prepasses(&app, camera), (false, false, false));
    }

    #[test]
    fn prepasses_that_were_already_there_stay() {
        let mut app = app();
        let camera = app.world_mut().spawn((GameCamera, DepthPrepass)).id();
        set_technology(&mut app, LightingTechnology::Realistic);
        set_technology(&mut app, LightingTechnology::Soft);
        assert_eq!(prepasses(&app, camera), (true, false, false));
    }
}

