use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use bevy::asset::RenderAssetUsages;
use bevy::image::{CompressedImageFormats, ImageSampler, ImageType};
use bevy::input::touch::Touches;
use bevy::prelude::*;
use bevy::render::render_phase::ViewSortedRenderPhases;
use bevy::render::render_resource::PipelineCache;
use bevy::render::sync_world::MainEntity;
use bevy::render::view::window::ExtractedWindow;
use bevy::render::{Render, RenderApp, RenderSystems};
use bevy::text::{FontSize, FontSource, FontWeight};
use bevy::ui::UiTargetCamera;
use bevy::ui_render::TransparentUi;
use bevy::window::PrimaryWindow;
use crossbeam_channel::{Receiver, TryRecvError};

use super::GameCamera;
use super::gui::GuiFonts;
use crate::input::InputCapture;
use crate::project::Project;

static LOGO: &[u8] = include_bytes!("../../../shade_studio/assets/icon.png");

pub const LEAD: f32 = 0.4;
pub const FADE_IN: f32 = 0.6;
pub const HOLD: f32 = 1.7;
pub const FADE_OUT: f32 = 0.5;
pub const REVEAL: f32 = 0.4;
pub const SKIPPABLE_AFTER: f32 = LEAD + 0.75;
const SHOWN: f32 = LEAD + FADE_IN;
const HELD: f32 = SHOWN + HOLD;
const CONTENT_END: f32 = HELD + FADE_OUT;
pub const DURATION: f32 = CONTENT_END + REVEAL;
const MAX_STEP: f32 = 1.0 / 30.0;
const READY_FRAMES: u32 = 4;
const START_LIMIT: f32 = 8.0;
const RELEASE_WAIT: f32 = 1.0;
const NONE: u64 = u64::MAX;
const BACKDROP: Color = Color::srgb(18.0 / 255.0, 16.0 / 255.0, 30.0 / 255.0);
const INK: Color = Color::srgb(238.0 / 255.0, 234.0 / 255.0, 1.0);
const MUTED: Color = Color::srgb(150.0 / 255.0, 142.0 / 255.0, 196.0 / 255.0);

static ROOT: AtomicU64 = AtomicU64::new(NONE);
static WINDOW: AtomicU64 = AtomicU64::new(NONE);
static DRAWN: AtomicU32 = AtomicU32::new(0);

pub fn wanted(project: &Project) -> bool {
    project.settings().show_splash && crate::pack::is_packed(project.root())
}

fn ease(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

pub fn opacity(elapsed: f32) -> (f32, f32) {
    let content = if elapsed < SHOWN {
        ease((elapsed - LEAD) / FADE_IN)
    } else if elapsed < HELD {
        1.0
    } else {
        1.0 - ease((elapsed - HELD) / FADE_OUT)
    };
    (1.0 - ease((elapsed - CONTENT_END) / REVEAL), content)
}

pub fn skip(elapsed: f32) -> f32 {
    if elapsed >= SKIPPABLE_AFTER { elapsed.max(HELD) } else { elapsed }
}

pub struct SplashPlugin;

impl Plugin for SplashPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(SplashScreen::start())
            .add_systems(Update, run_splash.run_if(resource_exists::<SplashScreen>).before(crate::input::collect_input));
        if let Some(render) = app.get_sub_app_mut(RenderApp) {
            render.add_systems(Render, note_drawn.after(RenderSystems::PhaseSort).before(RenderSystems::Render));
        }
    }
}

fn note_drawn(phases: Option<Res<ViewSortedRenderPhases<TransparentUi>>>, cache: Res<PipelineCache>, windows: Query<(&MainEntity, &ExtractedWindow)>) {
    let root = ROOT.load(Ordering::Acquire);
    if root == NONE {
        return;
    }
    let window = WINDOW.load(Ordering::Acquire);
    if !windows.iter().any(|(entity, extracted)| entity.id().to_bits() == window && extracted.swap_chain_texture.is_some()) {
        return;
    }
    let drawn = phases.is_none_or(|phases| {
        phases.values().any(|phase| phase.items.values().any(|item| item.entity.1.id().to_bits() == root && cache.get_render_pipeline(item.pipeline).is_some()))
    });
    if drawn {
        DRAWN.fetch_add(1, Ordering::AcqRel);
    }
}

#[derive(Clone, Copy)]
struct Shown {
    root: Entity,
    logo: Entity,
    caption: Entity,
    title: Entity,
    has_logo: bool,
    started: bool,
    drawn: u32,
}

enum Stage {
    Waiting,
    Showing(Shown),
    Releasing(f32),
}

#[derive(Resource)]
pub struct SplashScreen {
    decoding: Option<Receiver<Option<Image>>>,
    logo: Option<Handle<Image>>,
    stage: Stage,
    elapsed: f32,
    waited: f32,
    input: bool,
}

impl SplashScreen {
    pub fn start() -> Self {
        let (sender, receiver) = crossbeam_channel::bounded(1);
        crate::tasks::spawn_blocking(move || {
            let image = Image::from_buffer(LOGO, ImageType::Extension("png"), CompressedImageFormats::NONE, true, ImageSampler::linear(), RenderAssetUsages::RENDER_WORLD).ok();
            let _ = sender.send(image);
        });
        Self { decoding: Some(receiver), logo: None, stage: Stage::Waiting, elapsed: 0.0, waited: 0.0, input: true }
    }
}

fn spawn(commands: &mut Commands, fonts: &GuiFonts, camera: Entity) -> Shown {
    let root = commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            BackgroundColor(BACKDROP),
            GlobalZIndex(i32::MAX),
            UiTargetCamera(camera),
            Name::new("Splash"),
        ))
        .id();
    let logo = commands
        .spawn((Node { width: Val::VMin(22.0), height: Val::VMin(22.0), margin: UiRect::bottom(Val::VMin(4.0)), ..default() }, ChildOf(root)))
        .id();
    let caption = commands
        .spawn((
            Text::new("Made with"),
            TextFont { font: FontSource::Handle(fonts.default_face(false, false)), font_size: FontSize::VMin(3.0), ..default() },
            TextColor(MUTED.with_alpha(0.0)),
            ChildOf(root),
        ))
        .id();
    let title = commands
        .spawn((
            Text::new("Shade"),
            TextFont { font: FontSource::Handle(fonts.default_face(true, false)), font_size: FontSize::VMin(8.5), weight: FontWeight::BOLD, ..default() },
            TextColor(INK.with_alpha(0.0)),
            ChildOf(root),
        ))
        .id();
    ROOT.store(root.to_bits(), Ordering::Release);
    Shown { root, logo, caption, title, has_logo: false, started: false, drawn: DRAWN.load(Ordering::Acquire) }
}

fn skip_pressed(keys: Option<&ButtonInput<KeyCode>>, buttons: Option<&ButtonInput<MouseButton>>, touches: Option<&Touches>, gamepads: &Query<&Gamepad>) -> bool {
    keys.is_some_and(|keys| keys.get_just_pressed().len() > 0)
        || buttons.is_some_and(|buttons| buttons.get_just_pressed().len() > 0)
        || touches.is_some_and(Touches::any_just_pressed)
        || gamepads.iter().any(|gamepad| gamepad.get_just_pressed().next().is_some())
}

fn input_held(keys: Option<&ButtonInput<KeyCode>>, buttons: Option<&ButtonInput<MouseButton>>, touches: Option<&Touches>, gamepads: &Query<&Gamepad>) -> bool {
    keys.is_some_and(|keys| keys.get_pressed().len() > 0)
        || buttons.is_some_and(|buttons| buttons.get_pressed().len() > 0)
        || touches.is_some_and(|touches| touches.iter().next().is_some())
        || gamepads.iter().any(|gamepad| gamepad.get_pressed().next().is_some())
}

#[allow(clippy::too_many_arguments)]
pub fn run_splash(
    mut commands: Commands,
    mut splash: ResMut<SplashScreen>,
    windows: Query<(Entity, &Window), With<PrimaryWindow>>,
    cameras: Query<Entity, With<GameCamera>>,
    time: Res<Time>,
    keys: Option<Res<ButtonInput<KeyCode>>>,
    buttons: Option<Res<ButtonInput<MouseButton>>>,
    touches: Option<Res<Touches>>,
    gamepads: Query<&Gamepad>,
    fonts: Res<GuiFonts>,
    mut images: ResMut<Assets<Image>>,
    mut capture: ResMut<InputCapture>,
    mut backgrounds: Query<&mut BackgroundColor>,
    mut text_colors: Query<&mut TextColor>,
    mut image_nodes: Query<&mut ImageNode>,
) {
    let splash = &mut *splash;
    if let Some(receiver) = &splash.decoding {
        match receiver.try_recv() {
            Ok(image) => {
                splash.logo = image.map(|image| images.add(image));
                splash.decoding = None;
            }
            Err(TryRecvError::Disconnected) => splash.decoding = None,
            Err(TryRecvError::Empty) => {}
        }
    }
    let (keys, buttons, touches) = (keys.as_deref(), buttons.as_deref(), touches.as_deref());
    let step = time.delta_secs().clamp(0.0, MAX_STEP);
    let mut shown = match splash.stage {
        Stage::Waiting => {
            if let Ok((window, primary)) = windows.single()
                && primary.visible
                && let Some(camera) = cameras.iter().next()
            {
                WINDOW.store(window.to_bits(), Ordering::Release);
                splash.input = capture.enabled;
                capture.enabled = false;
                splash.stage = Stage::Showing(spawn(&mut commands, &fonts, camera));
            }
            return;
        }
        Stage::Releasing(waited) => {
            let waited = waited + step;
            if waited >= RELEASE_WAIT || !input_held(keys, buttons, touches, &gamepads) {
                capture.enabled = splash.input;
                commands.remove_resource::<SplashScreen>();
            } else {
                splash.stage = Stage::Releasing(waited);
            }
            return;
        }
        Stage::Showing(shown) => shown,
    };
    if !shown.has_logo
        && let Some(image) = splash.logo.clone()
    {
        commands.entity(shown.logo).insert(ImageNode { image, color: Color::WHITE.with_alpha(0.0), ..default() });
        shown.has_logo = true;
    }
    if !shown.started {
        splash.waited += time.delta_secs();
        let drawn = DRAWN.load(Ordering::Acquire).wrapping_sub(shown.drawn);
        let logo_settled = shown.has_logo || splash.decoding.is_none();
        if (drawn < READY_FRAMES || !logo_settled) && splash.waited < START_LIMIT {
            splash.stage = Stage::Showing(shown);
            return;
        }
        shown.started = true;
    }
    if skip_pressed(keys, buttons, touches, &gamepads) {
        splash.elapsed = skip(splash.elapsed);
    }
    splash.elapsed += step;
    if splash.elapsed >= DURATION {
        ROOT.store(NONE, Ordering::Release);
        commands.entity(shown.root).despawn();
        splash.logo = None;
        splash.stage = Stage::Releasing(0.0);
        return;
    }
    let (backdrop, content) = opacity(splash.elapsed);
    if let Ok(mut background) = backgrounds.get_mut(shown.root) {
        background.0 = BACKDROP.with_alpha(backdrop);
    }
    if let Ok(mut logo) = image_nodes.get_mut(shown.logo) {
        logo.color = Color::WHITE.with_alpha(content);
    }
    for (entity, color) in [(shown.caption, MUTED), (shown.title, INK)] {
        if let Ok(mut text) = text_colors.get_mut(entity) {
            text.0 = color.with_alpha(content);
        }
    }
    splash.stage = Stage::Showing(shown);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fades_in_holds_and_reveals_the_game() {
        assert_eq!(opacity(0.0), (1.0, 0.0));
        assert_eq!(opacity(LEAD), (1.0, 0.0));
        let (backdrop, content) = opacity(LEAD + FADE_IN * 0.5);
        assert_eq!(backdrop, 1.0);
        assert!(content > 0.0 && content < 1.0);
        assert_eq!(opacity(SHOWN + HOLD * 0.5), (1.0, 1.0));
        let (backdrop, content) = opacity(HELD + FADE_OUT * 0.5);
        assert_eq!(backdrop, 1.0);
        assert!(content > 0.0 && content < 1.0);
        let (backdrop, content) = opacity(CONTENT_END + REVEAL * 0.5);
        assert!(backdrop > 0.0 && backdrop < 1.0);
        assert_eq!(content, 0.0);
        assert_eq!(opacity(DURATION), (0.0, 0.0));
        assert!((1.5..=2.0).contains(&HOLD));
    }

    #[test]
    fn skipping_waits_for_the_minimum_then_starts_the_fade_out() {
        assert_eq!(skip(0.2), 0.2);
        assert_eq!(skip(SKIPPABLE_AFTER), HELD);
        assert_eq!(skip(HELD + 0.3), HELD + 0.3);
        assert_eq!(opacity(skip(SKIPPABLE_AFTER)).1, 1.0);
    }
}
